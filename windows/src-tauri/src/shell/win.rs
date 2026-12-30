//! `Platform` 的 Windows 实现,以及壳线程的启动。
//!
//! 非 Windows 平台只有一个空的 [`start`](本机跑 `cargo test`、编 lib 用)。
//!
//! 这一层薄到只能靠交叉编译检查,所以里面**没有任何判断**:取事实、调 Win32、转发,完事。
//! 两条值得记住的纪律:
//! - 移窗用 `SetWindowPos(SWP_NOZORDER | SWP_NOACTIVATE)`:不动层级、不抢焦点。以前每次移动都经 tauri 的
//!   `setPosition`,窗口每动一次就把自己提到置顶带最顶,要靠周期性的 Z 序收敛补救;
//! - 壳线程独占 `Shell`。别的线程一律经 `ShellHandle` 发消息。

#[cfg(windows)]
mod imp {
    use std::hash::{BuildHasher, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};

    use tauri::{AppHandle, Manager};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER};

    use crate::shell::clock::SmoothClock;
    use crate::shell::geom::{Facts, PRect, SIZE};
    use crate::shell::prefs;
    use crate::shell::runtime::{run_loop, CondvarWaiter, ShellHandle};
    use crate::shell::{Brain, HitMasks, Platform, Settings, Shell, TrayLine};

    pub struct Win {
        app: AppHandle,
        hwnd: isize,
        clock: SmoothClock,
    }

    impl Win {
        fn new(app: AppHandle, hwnd: isize) -> Win {
            Win { app, hwnd, clock: SmoothClock::new() }
        }

        fn main(&self) -> Option<tauri::WebviewWindow> {
            self.app.get_webview_window("main")
        }
    }

    fn rect(r: (f64, f64, f64, f64)) -> PRect {
        PRect::new(r.0, r.1, r.2, r.3)
    }

    fn real_now_ms() -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
    }

    impl Platform for Win {
        fn facts(&mut self) -> Facts {
            crate::windows::bird_facts(self.hwnd)
        }

        fn now_ms(&mut self) -> i64 {
            let real = unsafe { GetTickCount64() } as i64;
            self.clock.now(real)
        }

        fn wall_clock(&mut self) -> (i64, i64) {
            (real_now_ms(), crate::kflog::utc_offset_secs())
        }

        fn move_window(&mut self, x: i32, y: i32) {
            unsafe {
                let _ = SetWindowPos(HWND(self.hwnd as _), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }

        fn set_click_through(&mut self, through: bool) {
            if let Some(w) = self.main() {
                let _ = w.set_ignore_cursor_events(through);
            }
        }

        fn emit_to(&mut self, label: &str, event: &str, payload: serde_json::Value) {
            use tauri::Emitter;
            let _ = self.app.emit_to(label, event, payload);
        }

        fn show_main(&mut self, show: bool) {
            if let Some(w) = self.main() {
                if show {
                    // 原生的 SHOWWINDOW + NOACTIVATE:不抢用户前台焦点。它会把鸟窗提到置顶带最顶,
                    // 紧跟着收敛一次层级(树枝 / 阴影要在鸟之上,裂纹在鸟之下),不留两秒的错位
                    crate::windows::show_no_activate(&w);
                    crate::assert_z(&self.app);
                } else {
                    let _ = w.hide();
                }
            }
        }

        fn show_stage(&mut self, label: &str, show: bool) {
            crate::shell::stage::set_visible(&self.app, label, show);
        }

        fn ensure_stage(&mut self, label: &str) -> bool {
            crate::shell::stage::ensure(&self.app, label)
        }

        fn front_perch(&mut self) -> Option<(u64, PRect)> {
            let bird_w = SIZE * self.facts().scale();
            let (_, _, h) = crate::windows::front_perch(bird_w)?;
            Some((h as u64, rect(crate::windows::window_rect(h)?)))
        }

        fn window_rect(&mut self, id: u64) -> Option<PRect> {
            crate::windows::window_rect(id as isize).map(rect)
        }

        fn window_at(&mut self, x: f64, y: f64) -> Option<u64> {
            crate::windows::window_at_point(x, y).map(|h| h as u64)
        }

        fn surfaces(&mut self, x: f64) -> Vec<(PRect, u64)> {
            crate::windows::surfaces_below(x)
                .into_iter()
                .filter_map(|(left, top, w, h)| {
                    let height = crate::windows::window_rect(h).map(|r| r.3).unwrap_or(0.0);
                    Some((PRect::new(left, top, w, height), h as u64))
                })
                .collect()
        }

        fn left_button_down(&mut self) -> bool {
            unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
        }

        fn lan_send(&mut self, kind: &str, target: Option<&str>) -> Option<String> {
            crate::lan::lan_send(kind.to_string(), target.map(str::to_string)).ok().flatten()
        }

        fn tray_line(&mut self, line: TrayLine, text: Option<String>) {
            crate::set_tray_line(&self.app, line, text);
        }

        fn save_growth(&mut self, g: &prefs::Growth) {
            crate::prefs::update(|s, _| s.growth = g.clone());
        }

        fn save_pos(&mut self, x: i64, y: i64) {
            crate::prefs::update(|s, _| s.pos = Some((x, y)));
        }

        fn log(&mut self, line: &str) {
            crate::kflog::kflog(line);
        }

        fn hit_masks(&mut self, theme: &str) -> Option<&'static HitMasks> {
            crate::shell::masks::get(theme)
        }
    }

    /// 随机种子(进程私有,不落盘):同样的种子 + 同样的事件 = 同样的行为链,所以只给复现用
    fn seed() -> u64 {
        std::collections::hash_map::RandomState::new().build_hasher().finish()
    }

    /// 起壳线程。立即返回句柄;壳在后台把持久化的状态灌给脑、破壳,然后按脑的节拍跑。
    pub fn start(app: AppHandle) -> ShellHandle {
        let handle = ShellHandle::new();
        let h = handle.clone();
        let a = app.clone();
        let spawned = std::thread::Builder::new().name("shell".into()).spawn(move || {
            let Some(w) = a.get_webview_window("main") else {
                crate::kflog::kflog("shell: 找不到主窗,壳不起");
                return;
            };
            let hwnd = match w.hwnd() {
                Ok(h) => h.0 as isize,
                Err(e) => {
                    crate::kflog::kflog(&format!("shell: 取不到主窗句柄({e}),壳不起"));
                    return;
                }
            };
            let state = crate::prefs::load();
            let masks = crate::shell::masks::get(&state.ui.theme);
            let brain = Brain::new(seed());
            let settings = Settings {
                theme: state.ui.theme.clone(),
                activity: state.ui.activity,
                speed: state.ui.speed,
                sound: state.ui.sound,
                peck_screen: state.ui.peck,
                lan_enabled: crate::lan_cfg_load().on,
                lan_duet: state.ui.lan_duet,
                zh: crate::ui_lang_zh(),
            };
            let mut shell = Shell::new(Win::new(a.clone(), hwnd), brain, masks, settings, state.growth.clone());
            shell.set_trace(std::env::var_os("KF_TRACE").is_some());
            shell.set_hour_override(state.hour_override);
            shell.launch(state.pos);
            let mut waiter = CondvarWaiter::new(&h);
            run_loop(&mut shell, &h, &mut waiter, real_now_ms, &mut |_| {});
        });
        if spawned.is_err() {
            crate::kflog::kflog("shell: 壳线程起不来");
        }
        handle
    }
}

#[cfg(windows)]
pub use imp::start;

/// 非 Windows:壳不起(本机只编 lib、跑单测)
#[cfg(not(windows))]
pub fn start(_app: tauri::AppHandle) -> super::runtime::ShellHandle {
    super::runtime::ShellHandle::new()
}
