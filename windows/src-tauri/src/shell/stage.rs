//! 舞台窗的建立与握手(`poop` 画阴影 / 树枝 / 屎 / 特效 / 访客,`crack` 画裂纹)。
//!
//! 顺序是踩出来的,别改:
//! 1. 窗口建在屏幕外 30000 像素处(可见但看不见):WebView2 对隐藏窗不保证加载页面,建在屏外两头兼得
//!    ——页面必加载,白闪 / 尺寸动画全程不可见;
//! 2. 等子页面报 `child-ready`(它的监听挂好了;3 秒兜底放行)——这之前发过去的事件会丢;
//! 3. 设成点击穿透(全屏置顶窗不穿透会吞掉整屏点击;失败重试 3 次);
//! 4. 发 `stage-origin`(页面靠它把 body 平移回虚拟桌面原点)——必须等握手后发,早发会被还没注册的监听丢掉;
//! 5. 归位(一次移动),显示不抢焦点,收敛层级。
//!
/// 包围盒是纯函数(任何平台可测);建窗那一段只在 Windows 上存在。

use super::geom::PRect;

/// 舞台包围盒:逻辑量(建窗 API 只收逻辑量)+ 物理原点(归位要用物理,免 DPI 漂移)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub px: i32,
    pub py: i32,
}

/// 所有显示器【工作区】的并集。用工作区而不是整屏:整屏覆盖的置顶窗会被 Windows 当成全屏应用
/// (任务栏被压到最低层级、建窗时闪白、舞台自己被卷到普通窗口后面)。逻辑量按第一块显示器的缩放算。
/// `mons`:(整屏, 工作区, DPI)。
pub fn bbox_from(mons: &[(PRect, PRect, u32)]) -> BBox {
    let Some((_, work0, dpi0)) = mons.first() else {
        return BBox { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0, px: 0, py: 0 };
    };
    let sc = super::geom::scale_safe(*dpi0 as f64 / 96.0);
    let mut x0 = work0.x;
    let mut y0 = work0.y;
    let mut x1 = work0.right();
    let mut y1 = work0.bottom();
    for (_, w, _) in mons.iter().skip(1) {
        x0 = x0.min(w.x);
        y0 = y0.min(w.y);
        x1 = x1.max(w.right());
        y1 = y1.max(w.bottom());
    }
    BBox { x: x0 / sc, y: y0 / sc, w: (x1 - x0) / sc, h: (y1 - y0) / sc, px: x0.round() as i32, py: y0.round() as i32 }
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

    use super::bbox_from;

    /// 一个舞台窗的状态
    struct Stage {
        /// 窗口已经建出来了
        exists: AtomicBool,
        /// 建窗请求已发出(主线程还没回)
        creating: AtomicBool,
        /// 子页面报了 child-ready(监听挂好了)
        listening: AtomicBool,
        /// 握手全部走完:此后发它的事件不会丢
        ready: AtomicBool,
    }

    impl Stage {
        const fn new() -> Stage {
            Stage { exists: AtomicBool::new(false), creating: AtomicBool::new(false), listening: AtomicBool::new(false), ready: AtomicBool::new(false) }
        }
    }

    static POOP: Stage = Stage::new();
    static CRACK: Stage = Stage::new();
    static LISTEN: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

    fn stage(label: &str) -> &'static Stage {
        if label == "crack" {
            &CRACK
        } else {
            &POOP
        }
    }

    fn bbox() -> super::BBox {
        bbox_from(&crate::windows::monitors())
    }

    /// 确保舞台建好、页面在听。false = 还没好,此刻发给它的事件会丢(调用方自己决定要不要补)。
    /// 可以从任何线程调:建窗在主线程做,这里只发请求。
    pub fn ensure(app: &AppHandle, label: &str) -> bool {
        let st = stage(label);
        if st.ready.load(Ordering::Relaxed) {
            return true;
        }
        if st.creating.swap(true, Ordering::Relaxed) {
            return false;
        }
        let label: &'static str = if label == "crack" { "crack" } else { "poop" };
        let app2 = app.clone();
        let run = move || create(&app2, label);
        if app.run_on_main_thread(run).is_err() {
            st.creating.store(false, Ordering::Relaxed);
        }
        false
    }

    /// 显示 / 隐藏。显示必须走 tauri 的 `show()`(wry 会恢复 WebView2 控制器可见性 = 恢复渲染),
    /// 随后 NOACTIVATE + TOPMOST 补位(不二次抢焦点)。
    pub fn set_visible(app: &AppHandle, label: &str, show: bool) {
        if let Some(w) = app.get_webview_window(label) {
            if show {
                let _ = w.show();
                crate::windows::show_no_activate(&w);
                crate::assert_z(app);
            } else {
                let _ = w.hide();
            }
        }
    }

    /// 子页面报了 child-ready(setup 里的事件监听调)
    pub fn child_ready(label: &str) {
        stage(label).listening.store(true, Ordering::Relaxed);
        let _ = LISTEN.0.lock().map(|_g| LISTEN.1.notify_all());
    }

    /// 主线程:建窗(或者窗口本来就在,直接握手)
    fn create(app: &AppHandle, label: &'static str) {
        let st = stage(label);
        let is_new = app.get_webview_window(label).is_none();
        if is_new {
            let b = bbox();
            let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("{label}.html").into()))
                .transparent(true)
                .decorations(false)
                .always_on_top(true)
                .resizable(false)
                .skip_taskbar(true)
                .focused(false)
                .shadow(false)
                .inner_size(b.w.max(1.0), b.h.max(1.0))
                .position(b.x - 30_000.0, b.y)
                .build();
            match built {
                Ok(_) => crate::kflog::kflog(&format!("stage: {label} 已建在屏外({:.0}×{:.0}),等页面握手", b.w, b.h)),
                Err(e) => {
                    // 失败留痕 + 复位允许下次重试(舞台丢了 = 树枝 / 阴影 / 屎全灭,不能静默)
                    crate::kflog::kflog(&format!("stage: 建 {label} 失败:{e}"));
                    st.creating.store(false, Ordering::Relaxed);
                    return;
                }
            }
        }
        st.exists.store(true, Ordering::Relaxed);
        st.creating.store(false, Ordering::Relaxed);
        handshake(app, label);
    }

    /// 握手在后台线程走:主线程不能等
    fn handshake(app: &AppHandle, label: &'static str) {
        let app = app.clone();
        std::thread::spawn(move || {
            let st = stage(label);
            let deadline = Instant::now() + Duration::from_secs(3);
            while !st.listening.load(Ordering::Relaxed) {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    crate::kflog::kflog(&format!("stage: {label} 页面 3 秒没报 child-ready,放行(页面晚到也能工作)"));
                    break;
                }
                let _ = LISTEN.0.lock().map(|g| LISTEN.1.wait_timeout(g, left.min(Duration::from_millis(200)))).map(|_| ());
            }
            let Some(w) = app.get_webview_window(label) else {
                crate::kflog::kflog(&format!("stage: {label} 窗口不见了"));
                return;
            };
            for i in 0..3 {
                if w.set_ignore_cursor_events(true).is_ok() {
                    break;
                }
                if i == 2 {
                    crate::kflog::kflog(&format!("stage: {label} 设穿透失败 3 次(会吞点击!)"));
                }
                std::thread::sleep(Duration::from_millis(400));
            }
            let b = bbox();
            // 只发给这一个舞台:两个舞台各自握手,广播会让先就绪的那个被后者的原点改写
            let _ = app.emit_to(label, "stage-origin", serde_json::json!({ "x": b.x, "y": b.y }));
            let _ = w.set_position(tauri::PhysicalPosition::new(b.px, b.py));
            // 页面监听已经挂好:把当前主题告诉它(页面自己不存主题;不等到下次切换才对)
            let _ = app.emit_to(label, "theme", crate::prefs::load().ui.theme);
            set_visible(&app, label, true);
            st.ready.store(true, Ordering::Relaxed);
            crate::kflog::kflog(&format!("stage: {label} 就绪"));
        });
    }
}

#[cfg(windows)]
pub use imp::{child_ready, ensure, set_visible};

/// 非 Windows:没有舞台窗
#[cfg(not(windows))]
pub fn child_ready(_label: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbox_is_the_union_of_work_areas_in_the_first_monitors_scale() {
        let m = |x: f64, y: f64, w: f64, h: f64, t: f64| (PRect::new(x, y, w, h), PRect::new(x, y + t, w, h - t - 40.0), 96u32);
        // 主屏 1920×1080(任务栏 40)+ 右边一块 1080p
        let b = bbox_from(&[m(0.0, 0.0, 1920.0, 1080.0, 0.0), m(1920.0, 0.0, 1920.0, 1080.0, 0.0)]);
        assert_eq!(b, BBox { x: 0.0, y: 0.0, w: 3840.0, h: 1040.0, px: 0, py: 0 });
    }

    #[test]
    fn bbox_uses_the_first_monitors_scale_for_logical_sizes() {
        let mons = [
            (PRect::new(0.0, 0.0, 2560.0, 1440.0), PRect::new(0.0, 0.0, 2560.0, 1400.0), 144u32),
            (PRect::new(2560.0, 0.0, 1920.0, 1080.0), PRect::new(2560.0, 0.0, 1920.0, 1040.0), 96u32),
        ];
        let b = bbox_from(&mons);
        // 逻辑量按第一块(150%)算;物理原点照实
        assert_eq!(b, BBox { x: 0.0, y: 0.0, w: 4480.0 / 1.5, h: 1400.0 / 1.5, px: 0, py: 0 });
    }

    #[test]
    fn bbox_extends_to_negative_origins_and_survives_bad_dpi() {
        // 左边一块副屏(负坐标)
        let mons = [
            (PRect::new(0.0, 0.0, 1920.0, 1080.0), PRect::new(0.0, 0.0, 1920.0, 1040.0), 96u32),
            (PRect::new(-1280.0, 100.0, 1280.0, 1024.0), PRect::new(-1280.0, 100.0, 1280.0, 984.0), 96u32),
        ];
        let b = bbox_from(&mons);
        assert_eq!(b, BBox { x: -1280.0, y: 0.0, w: 3200.0, h: 1084.0, px: -1280, py: 0 });
        // DPI 读成 0:按 100% 算,不出 NaN
        let b = bbox_from(&[(PRect::new(0.0, 0.0, 1280.0, 720.0), PRect::new(0.0, 0.0, 1280.0, 680.0), 0u32)]);
        assert_eq!(b, BBox { x: 0.0, y: 0.0, w: 1280.0, h: 680.0, px: 0, py: 0 });
    }

    #[test]
    fn no_monitors_falls_back_to_a_sane_default() {
        let b = bbox_from(&[]);
        assert!(b.w > 0.0 && b.h > 0.0 && b.px == 0 && b.py == 0);
    }
}
