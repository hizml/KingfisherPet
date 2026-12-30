//! (模块级)非 Windows 平台上这里全是空实现,没人调用是正常的。
#![cfg_attr(not(windows), allow(dead_code))]

// Win32 栖窗:找最前面那个普通窗口,返回 (上沿中点 x, 上沿 y),物理坐标。
// mac/linux 走 stub(None)。对应 macOS WindowTracker.frontPerch(CGWindowList)。


/// "普通应用窗口"判定(front_perch 与 surfaces_below 共用):
/// 类名黑名单(桌面/任务栏/托盘弹层)+ TOOLWINDOW(系统弹层宿主)+ DWM 隐身。
/// 幽灵栖窗事故:任务栏"显示隐藏的图标"弹层(TopLevelWindowForOverflowXamlIsland)
/// 菜单关了仍以"可见"窗口存在 → 枚举把它当最顶合格窗 → 鸟停托盘区角落。
#[cfg(windows)]
unsafe fn shell_junk_or_cloaked(hwnd: windows::Win32::Foundation::HWND) -> bool {
    excluded_window(hwnd, false)
}

#[cfg(any(windows,test))]
fn exclude_styles(tool: bool, topmost: bool, checking_playback: bool) -> bool {
    tool || (topmost && !checking_playback)
}

#[test]
fn topmost_players_remain_candidates_for_fullscreen_but_never_for_perches() {
    assert!(exclude_styles(false,true,false));
    assert!(!exclude_styles(false,true,true));
    assert!(exclude_styles(true,true,true));
    assert!(exclude_styles(true,false,true));
    assert!(!exclude_styles(false,false,false));
}

#[cfg(windows)]
unsafe fn excluded_window(hwnd: windows::Win32::Foundation::HWND, checking_playback: bool) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST};
    const BAD: [&str; 9] = [
        "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd",
        "NotifyIconOverflowWindow", "TrayNotifyWnd", "TopLevelWindowForOverflowXamlIsland",
        "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow",
    ];
    let mut cls = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut cls).max(0) as usize;
    let name = String::from_utf16_lossy(&cls[..n.min(cls.len())]);
    if BAD.contains(&name.as_str()) { return true; }
    // 工具窗 + 置顶窗:系统弹层/托盘宿主是 TOOLWINDOW;悬浮/系统常驻层是 TOPMOST——
    // macOS 只认 layer-0 普通窗口,两者对齐(幽灵停靠疑凶多为置顶系统窗)
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    // In fullscreen playback mode players can use an always-on-top surface.
    // Keep ordinary tooltips and overlays excluded for both purposes.
    if exclude_styles(ex & WS_EX_TOOLWINDOW.0 as isize != 0,
                      ex & WS_EX_TOPMOST.0 as isize != 0, checking_playback) { return true; }
    // DWM 隐身(UWP 挂起等:窗口在、IsWindowVisible 真、视觉上不在)
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut core::ffi::c_void, 4).is_ok() {
        if cloaked != 0 { return true; }
    }
    false
}

/// 窗口【可见】矩形(物理)。GetWindowRect 对最大化窗口返回含隐形调整边框的
/// 矩形(典型上/左/右各多 7-8px),鸟停上去脚下悬空;DWM 扩展边框才是真可见区。
/// DWM 查询失败(极少数窗口)退回 GetWindowRect。
#[cfg(windows)]
unsafe fn visible_rect(hwnd: windows::Win32::Foundation::HWND) -> Option<windows::Win32::Foundation::RECT> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut r = RECT::default();
    let ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut r as *mut RECT as *mut core::ffi::c_void,
        std::mem::size_of::<RECT>() as u32,
    );
    if ok.is_ok() && r.right > r.left && r.bottom > r.top { return Some(r); }
    if GetWindowRect(hwnd, &mut r).is_ok() { Some(r) } else { None }
}

#[cfg(windows)]
pub fn front_perch(bird_w: f64) -> Option<(f64, f64, isize)> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, EnumWindows, GetWindowRect, GetClassNameW, IsWindowVisible};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use std::cell::{Cell, RefCell};

    // extern fn 不能捕获 → 参数走 thread_local(命令单线程,安全)
    thread_local! {
        static MY_PID: Cell<u32> = Cell::new(0);
        static BIRD_W: Cell<u64> = Cell::new(0);
        static FG: Cell<usize> = Cell::new(0);
        static CAND: RefCell<Option<(f64, f64, isize)>> = RefCell::new(None);
    }

    unsafe fn suitable(hwnd: HWND, my_pid: u32, bird_w: f64) -> Option<(f64, f64, isize)> {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == my_pid { return None; }
        if shell_junk_or_cloaked(hwnd) { return None; }   // 统一"普通应用窗口"判定
        if !IsWindowVisible(hwnd).as_bool() { return None; }   // 评审 R2:隐藏普通窗口(非最小化)不再当选
        // 最小化窗口粗滤(位置 -32000;IsWindowVisible 对最小化窗口仍为真,
        // 不滤的话 Z 序兜底会选中它的陈旧矩形 → "虚空停靠")。surfaces_below 早有此滤,这里漏了。
        let mut raw = RECT::default();
        if GetWindowRect(hwnd, &mut raw).is_err() { return None; }
        if raw.left <= -20000 || raw.top <= -20000 { return None; }
        let r: RECT = visible_rect(hwnd)?;
        if (r.right - r.left) < 260 || (r.bottom - r.top) < 160 { return None; }
        Some(((r.left + r.right) as f64 / 2.0 - bird_w / 2.0, r.top as f64, hwnd.0 as isize))
    }

    unsafe extern "system" fn proc(hwnd: HWND, _l: LPARAM) -> windows::core::BOOL {
        unsafe {
            let my_pid = MY_PID.with(|c| c.get());
            let bird_w = f64::from_bits(BIRD_W.with(|c| c.get()));
            let fg = HWND(FG.with(|c| c.get()) as *mut _);
            if hwnd == fg { return windows::core::BOOL(1); }   // 前台已试过(不合格才到这)
            if let Some(hit) = suitable(hwnd, my_pid, bird_w) {
                CAND.with(|c| *c.borrow_mut() = Some(hit));
                return windows::core::BOOL(0);   // 找到首个(Z 序最顶)即停
            }
            windows::core::BOOL(1)
        }
    }

    unsafe {
        let my_pid = GetCurrentProcessId();
        // 1) 前台窗口。托盘菜单点击后前台常是任务栏(高度不够)/桌面(Progman),
        //    之前直接 None → "停到窗口上"点完没反应
        let fg = GetForegroundWindow();
        if !fg.0.is_null() {
            if let Some(hit) = suitable(fg, my_pid, bird_w) { return Some(hit); }
        }
        // 2) 兜底:Z 序从顶到底第一个合格窗口
        MY_PID.with(|c| c.set(my_pid));
        BIRD_W.with(|c| c.set(bird_w.to_bits()));
        FG.with(|c| c.set(fg.0 as usize));
        CAND.with(|c| *c.borrow_mut() = None);
        let _ = EnumWindows(Some(proc), LPARAM(0));
        let hit = CAND.with(|c| *c.borrow());
        if let Some((_, top, h)) = &hit {
            // 兜底选中打日志:下次诊断直接点名幽灵窗是谁(类名+位置)
            let mut cls = [0u16; 64];
            let n = GetClassNameW(HWND(*h as *mut _), &mut cls).max(0) as usize;
            let name = String::from_utf16_lossy(&cls[..n.min(cls.len())]);
            crate::kflog::kflog(&format!("perch: 兜底选中 hwnd={:?} class={} top={}", h, name, *top as i64));
        }
        hit
    }
}

#[cfg(not(windows))]
pub fn front_perch(_bird_w: f64) -> Option<(f64, f64, isize)> {
    None   // mac/linux dev:无栖窗
}

/// 按 HWND 查窗口矩形(物理像素),栖窗增量跟随用。窗口不存在返回 None。
#[cfg(windows)]
pub fn window_rect(hwnd_val: isize) -> Option<(f64, f64, f64, f64)> {
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    use windows::Win32::Foundation::HWND;
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if !IsWindow(Some(hwnd)).as_bool() { return None; }
        let r = visible_rect(hwnd)?;
        Some((r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64))
    }
}

#[cfg(not(windows))]
pub fn window_rect(_hwnd_val: isize) -> Option<(f64, f64, f64, f64)> {
    None
}

/// 枚举水平覆盖 x 的普通可见窗口,返回 (left, top, width, hwnd) 物理坐标。
/// 拖拽松手"吸附最近表面(窗口上沿/任务栏)"用。对应 macOS nearestSurface。
#[cfg(windows)]
pub fn surfaces_below(x: f64) -> Vec<(f64, f64, f64, isize)> {
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible, GetWindowThreadProcessId};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use std::cell::RefCell;
    thread_local! {
        static OUT: RefCell<Vec<(f64, f64, f64, isize)>> = RefCell::new(Vec::new());
    }
    unsafe extern "system" fn proc(hwnd: HWND, _lparam: LPARAM) -> windows::core::BOOL {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() { return windows::core::BOOL(1); }   // 排除自己
        if !IsWindowVisible(hwnd).as_bool() { return windows::core::BOOL(1); }
        if shell_junk_or_cloaked(hwnd) { return windows::core::BOOL(1); }   // 托盘弹层/工具窗/UWP 隐身窗不当表面
        // 最小化窗口位置在 (-32000,-32000),先粗滤掉再进 DWM 查询
        let mut raw = RECT::default();
        if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut raw).is_err() { return windows::core::BOOL(1); }
        if raw.left <= -20000 || raw.top <= -20000 { return windows::core::BOOL(1); }
        let Some(r) = visible_rect(hwnd) else { return windows::core::BOOL(1); };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w < 200 || h < 120 { return windows::core::BOOL(1); }   // 只要普通尺寸窗口
        // WS_EX_TOOLWINDOW(9?) 不查了:用可见+尺寸过滤已够
        OUT.with(|o| o.borrow_mut().push((r.left as f64, r.top as f64, w as f64, hwnd.0 as isize)));
        windows::core::BOOL(1)
    }
    unsafe {
        OUT.with(|o| o.borrow_mut().clear());
        let _ = EnumWindows(Some(proc), LPARAM(0));
        let mut v: Vec<(f64, f64, f64, isize)> = OUT.with(|o| o.borrow_mut().clone());
        // 水平覆盖 x 的才留
        v.retain(|s| x >= s.0 && x <= s.0 + s.2);
        v
    }
}

#[cfg(not(windows))]
pub fn surfaces_below(_x: f64) -> Vec<(f64, f64, f64, isize)> {
    Vec::new()
}

/// 主窗恢复要与 w.hide() 成对。仅 SWP_SHOWWINDOW 会让 tao 仍记作隐藏，
/// 下次 hide() 因标记没变而跳过，改穿透样式时也会把刚恢复的鸟藏掉。
/// main 在 tauri.conf.json 设为不可聚焦，再用原生调用同步层级及实际可见性。
pub fn show_bird(w: &tauri::WebviewWindow) {
    if let Err(e) = w.show() {
        crate::kflog::kflog(&format!("main: show failed: {e}"));
    }
    show_no_activate(w);
}

/// 显示窗口但不激活(SetWindowPos SHOWWINDOW|NOACTIVATE),防 show() 抢前台焦点。
#[cfg(windows)]
pub fn show_no_activate(w: &tauri::WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_SHOWWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
    use windows::Win32::Foundation::HWND;
    if let Ok(h) = w.hwnd() {
        unsafe {
            let _ = SetWindowPos(HWND(h.0 as _), Some(HWND_TOPMOST), 0, 0, 0, 0,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
    }
}

/// tao 0.35 默认窗口类带 CS_OWNDC，Win32 不允许这种类使用 WS_EX_LAYERED。
/// 只为两个穿透舞台注册本进程的独立窗口类。沿用 tao 的初始化过程和窗口过程，
/// 不修改主窗、弹窗或已注册的类。必须在建窗的 UI 线程上调用。
#[cfg(windows)]
pub fn stage_class(main: &tauri::WebviewWindow) -> Result<&'static str, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HINSTANCE;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetClassInfoExW, GetWindowLongPtrW, RegisterClassExW,
        CS_CLASSDC, CS_OWNDC, GWLP_HINSTANCE, WNDCLASSEXW,
    };
    const NAME: &str = "KingfisherPet.Effects";
    static REGISTERED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if REGISTERED.get().is_some() { return Ok(NAME); }
    let h = main.hwnd().map_err(|e| e.to_string())?;
    let mut source = [0u16; 256];
    let name: Vec<u16> = NAME.encode_utf16().chain([0]).collect();
    unsafe {
        if GetClassNameW(h, &mut source) <= 0 { return Err(windows::core::Error::from_win32().to_string()); }
        let instance = HINSTANCE(GetWindowLongPtrW(h, GWLP_HINSTANCE) as _);
        let mut class = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, ..Default::default() };
        GetClassInfoExW(Some(instance), PCWSTR(source.as_ptr()), &mut class).map_err(|e| e.to_string())?;
        class.style &= !(CS_CLASSDC | CS_OWNDC);
        class.lpszClassName = PCWSTR(name.as_ptr());
        if RegisterClassExW(&class) == 0 { return Err(windows::core::Error::from_win32().to_string()); }
    }
    let _ = REGISTERED.set(());
    Ok(NAME)
}

#[cfg(windows)]
pub fn stage_style(w: &tauri::WebviewWindow) -> String {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassLongPtrW, GetWindowLongPtrW, GCL_STYLE, GWL_EXSTYLE};
    let h = match w.hwnd() {
        Ok(h) => h,
        // 动态 WebView2 建窗失败时 Tauri 仍可能只返回逻辑窗口。和读回样式失败分开排查。
        Err(e) => return format!("missing-hwnd {e:?}"),
    };
    unsafe {
        format!("class={:#x} ex={:#x} through={}", GetClassLongPtrW(h, GCL_STYLE),
            GetWindowLongPtrW(h, GWL_EXSTYLE), click_through_on(h.0 as isize))
    }
}

/// 窗口此刻是不是真的点击穿透。tao 的 `set_ignore_cursor_events` 把穿透落在 WS_EX_TRANSPARENT | WS_EX_LAYERED
/// 两位上,读回来两位都在才算数——那条设置路从别的线程调只是把消息投给主线程、返回值恒为 Ok,
/// 舞台窗归位之前只能靠这个确认(全屏置顶窗不穿透 = 吞掉整屏点击)
#[cfg(windows)]
pub fn click_through_on(hwnd_val: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_TRANSPARENT};
    let want = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
    unsafe { (GetWindowLongPtrW(HWND(hwnd_val as _), GWL_EXSTYLE) as u32 & want) == want }
}

#[cfg(not(windows))]
pub fn show_no_activate(w: &tauri::WebviewWindow) {
    let _ = w.show();   // 非 Windows 退化为普通显示
}

/// 鸟所在显示器的【工作区】(物理像素,已扣任务栏;任务栏在任意边都对)。
/// MonitorFromWindow(最近的显示器) + GetMonitorInfoW.rcWork。
/// 返回 (x, y, w, h)。屏幕坐标统一物理化的基石。
#[cfg(windows)]
pub fn work_area(hwnd_val: isize) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::Foundation::{HWND, RECT};
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if mon.is_invalid() { return None; }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() { return None; }
        let RECT { left, top, right, bottom, .. } = mi.rcWork;
        Some((left, top, right - left, bottom - top))
    }
}

/// 找回小鸟(Rust 侧自愈,不经过 webview——鸟窗隐藏/前端状态废掉时 TS 指令不可靠):
/// 光标所在显示器的工作区右下角,脚踩任务栏顶,原子地 移动+显示+置顶+不抢焦点。
/// 返回落点物理坐标(日志/前端缓存用)。
#[cfg(windows)]
pub fn recall_show(w: &tauri::WebviewWindow) -> Option<(i32, i32)> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowRect, SetWindowPos, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_SHOWWINDOW, SWP_NOSIZE,
    };
    let hwnd = w.hwnd().ok()?;
    unsafe {
        // 光标所在显示器(用户正看着的那块);查不到光标就主屏原点
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() { pt = POINT { x: 0, y: 0 }; }
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if mon.is_invalid() { return None; }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() { return None; }
        let RECT { right, bottom, .. } = mi.rcWork;
        // 鸟窗物理尺寸实测;脚在窗底上方 26/160、右边距 30/160(比例 DPI 无关)
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() { return None; }
        let wpx = (wr.right - wr.left).max(1);
        let hpx = (wr.bottom - wr.top).max(1);
        let x = right - wpx - wpx * 30 / 160;
        let y = bottom - hpx + hpx * 26 / 160;   // 窗底越过工作区底 26/160 → 脚正好踩任务栏顶
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, 0, 0,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE);
        Some((x, y))
    }
}

#[cfg(not(windows))]
pub fn recall_show(w: &tauri::WebviewWindow) -> Option<(i32, i32)> {
    let _ = w.show();
    None
}

// ── 诊断(坐标问题定位):Win32 侧地面真值 ──

/// 进程 DPI 感知级别(0=unaware / 1=system / 2=per-monitor)。
/// 非 per-monitor 时 Win32 坐标被虚拟化,和 WebView 的物理坐标错位——整类 bug 的判据。
#[cfg(windows)]
pub fn dpi_awareness() -> i32 {
    use windows::Win32::UI::HiDpi::{
        GetThreadDpiAwarenessContext, GetAwarenessFromDpiAwarenessContext,
    };
    unsafe {
        let ctx = GetThreadDpiAwarenessContext();
        GetAwarenessFromDpiAwarenessContext(ctx).0
    }
}

#[cfg(not(windows))]
pub fn dpi_awareness() -> i32 { -1 }

/// 每台显示器:rcMonitor(l,t,r,b) + rcWork(l,t,r,b) 物理 + 有效 DPI。
#[cfg(windows)]
pub fn diag_monitors() -> Vec<(i32, i32, i32, i32, i32, i32, i32, i32, u32)> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MONITORINFO, HDC};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use std::cell::RefCell;
    thread_local! {
        static OUT: RefCell<Vec<(i32, i32, i32, i32, i32, i32, i32, i32, u32)>> =
            RefCell::new(Vec::new());
    }
    unsafe extern "system" fn proc(mon: windows::Win32::Graphics::Gdi::HMONITOR, _dc: HDC, _r: *mut RECT, _l: LPARAM) -> windows::core::BOOL {
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let (mut dx, mut dy) = (0u32, 0u32);
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let RECT { left: ml, top: mt, right: mr, bottom: mb, .. } = mi.rcMonitor;
            let RECT { left: wl, top: wt, right: wr, bottom: wb, .. } = mi.rcWork;
            OUT.with(|o| o.borrow_mut().push((ml, mt, mr, mb, wl, wt, wr, wb, dx)));
        }
        windows::core::BOOL(1)
    }
    unsafe {
        OUT.with(|o| o.borrow_mut().clear());
        let _ = EnumDisplayMonitors(None, None, Some(proc), LPARAM(0));
        OUT.with(|o| o.borrow_mut().clone())
    }
}

#[cfg(not(windows))]
pub fn diag_monitors() -> Vec<(i32, i32, i32, i32, i32, i32, i32, i32, u32)> { Vec::new() }

/// 鸟窗实测:GetWindowRect(物理)+ 窗口 DPI。诊断"窗口实际在哪/多大"。
#[cfg(windows)]
pub fn diag_main_window(w: &tauri::WebviewWindow) -> Option<(i32, i32, i32, i32, u32)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    let hwnd = w.hwnd().ok()?;
    unsafe {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() { return None; }
        Some((r.left, r.top, r.right, r.bottom, GetDpiForWindow(hwnd)))
    }
}

#[cfg(not(windows))]
pub fn diag_main_window(_w: &tauri::WebviewWindow) -> Option<(i32, i32, i32, i32, u32)> { None }

/// 屏幕物理坐标 (x,y) 处最顶层的【普通应用窗口】hwnd;没有返回 None。
/// 栖窗遮挡检测用(对应 macOS WindowTracker.frontWindowAt)。
#[cfg(windows)]
pub fn window_at_point(x: f64, y: f64) -> Option<isize> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use std::cell::Cell;
    thread_local! {
        static HIT: Cell<isize> = Cell::new(0);
        static PT: Cell<(f64, f64)> = Cell::new((0.0, 0.0));
        static MY: Cell<u32> = Cell::new(0);
    }
    unsafe extern "system" fn proc(hwnd: HWND, _l: LPARAM) -> windows::core::BOOL {
        unsafe {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == MY.with(|m| m.get()) { return windows::core::BOOL(1); }
            if crate::windows::shell_junk_or_cloaked(hwnd) { return windows::core::BOOL(1); }
            if !windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool() { return windows::core::BOOL(1); }   // 评审 R2:隐藏窗口不算遮挡
            // DWM 可见矩形(与 front_perch/surfaces_below 同口径):GetWindowRect 对最大化
            // 窗口多出 7-8px 隐形调整边框,会把"贴边悬停"误判成遮挡
            let Some(r) = visible_rect(hwnd) else { return windows::core::BOOL(1); };
            let (px, py) = PT.with(|p| p.get());
            if px >= r.left as f64 && px <= r.right as f64 && py >= r.top as f64 && py <= r.bottom as f64 {
                HIT.with(|h| h.set(hwnd.0 as isize));
                return windows::core::BOOL(0);   // Z 序最顶命中即停
            }
            windows::core::BOOL(1)
        }
    }
    unsafe {
        HIT.with(|h| h.set(0));
        PT.with(|p| p.set((x, y)));
        MY.with(|m| m.set(GetCurrentProcessId()));
        let _ = EnumWindows(Some(proc), LPARAM(0));
        let hit = HIT.with(|h| h.get());
        if hit == 0 { None } else { Some(hit) }
    }
}

#[cfg(not(windows))]
pub fn window_at_point(_x: f64, _y: f64) -> Option<isize> { None }


/// z 序断言:main → poop → crack 依次提到置顶带(不显示、不激活)。
/// 舞台(树枝/阴影)必须稳定在鸟之上(用户要求:树枝层级比鸟高;
/// 各处单独 SetWindowPos 会互相翻转,统一收敛)。
#[cfg(windows)]
pub fn raise_no_show(w: &tauri::WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOOWNERZORDER};
    if let Ok(h) = w.hwnd() {
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER);
        }
    }
}

#[cfg(not(windows))]
pub fn raise_no_show(w: &tauri::WebviewWindow) { let _ = w; }

/// 全屏应用检测:前台窗是【普通应用窗口】且矩形与所在显示器的整屏矩形
/// 完全一致(最大化窗口只盖工作区,不会命中)。视频/游戏全屏 → 勿扰。
#[cfg(windows)]
pub fn fullscreen_app_present(bird_hwnd_val: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowPlacement, GetWindowThreadProcessId, WINDOWPLACEMENT, SW_SHOWMAXIMIZED};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() { return false; }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == GetCurrentProcessId() { return false; }
        if excluded_window(fg,true) { return false; }
        let Some(r) = visible_rect(fg) else { return false; };
        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if fg_mon.is_invalid() { return false; }
        // 只看【鸟所在显示器】的全屏:多屏时副屏看片,主屏的鸟不该跟着消失
        // (macOS 版即查鸟所在屏,此处对齐)
        let bird_mon = MonitorFromWindow(HWND(bird_hwnd_val as *mut _), MONITOR_DEFAULTTONEAREST);
        if !bird_mon.is_invalid() && bird_mon != fg_mon { return false; }
        // 评审 M15:任务栏「自动隐藏」时工作区=整屏,最大化窗口矩形同样盖满 → 被误判
        // 全屏(用户浏览器最大化=鸟随机消失)。排除法:最大化状态(SW_SHOWMAXIMIZED)的
        // 窗口不算全屏——真全屏(视频/游戏/F11)不走 maximize 状态。
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(fg, &mut wp).is_ok() && wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(fg_mon, &mut mi).as_bool() { return false; }
        let m = mi.rcMonitor;
        same_display_bounds([r.left,r.top,r.right,r.bottom],[m.left,m.top,m.right,m.bottom])
    }
}

#[cfg(not(windows))]
pub fn fullscreen_app_present(_bird_hwnd_val: isize) -> bool { false }

// WebView2 renders sound in a descendant process. Do not mute our own
// soundtrack, and bound traversal in case Windows has already reused a PID.
#[cfg(any(windows, test))]
fn own_channel(mut pid: u32, root: u32, parents: &std::collections::HashMap<u32,u32>) -> bool {
    for _ in 0..32 {
        if pid == root { return true; }
        if pid == 0 { break; }
        let Some(parent) = parents.get(&pid) else { break };
        pid = *parent;
    }
    false
}

#[cfg(test)]
#[test]
fn audio_excludes_only_our_windows_and_webview_children() {
    let p = std::collections::HashMap::from([(2,1), (3,2), (4,1), (5,6), (6,5)]);
    assert!(own_channel(2,2,&p));
    assert!(own_channel(3,2,&p));
    for pid in [0,1,4,5,6,7] { assert!(!own_channel(pid,2,&p)); }
}

#[cfg(windows)]
fn process_parents() -> Option<std::collections::HashMap<u32, u32>> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut map = std::collections::HashMap::new();
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut item = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default()
        };
        let mut ok = Process32FirstW(handle,&mut item);
        while ok.is_ok() {
            map.insert(item.th32ProcessID, item.th32ParentProcessID);
            ok = Process32NextW(handle,&mut item);
        }
        let _ = CloseHandle(handle);
    }
    (!map.is_empty()).then_some(map)
}

/// Inspect individual sessions. An unavailable meter should never silence Fei.
#[cfg(windows)]
pub fn audio_active() -> bool {
    use windows::Win32::Media::Audio::{IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eRender, eConsole, IAudioSessionControl2};
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let need_uninit = hr.is_ok();
        let result = (|| -> Option<f32> {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let manager = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok()?;
            let sessions = manager.GetSessionEnumerator().ok()?;
            let mut parents = None;
            for i in 0..sessions.GetCount().ok()? {
                let Ok(session) = sessions.GetSession(i) else { continue };
                let Ok(meter) = session.cast::<IAudioMeterInformation>() else { continue };
                let Ok(peak) = meter.GetPeakValue() else { continue };
                if peak <= 0.001 { continue; }
                let Ok(control) = session.cast::<IAudioSessionControl2>() else { continue };
                let Ok(pid) = control.GetProcessId() else { continue };
                if pid == std::process::id() { continue; }
                let tree = parents.get_or_insert_with(process_parents).as_ref()?;
                if !own_channel(pid, std::process::id(), tree) { return Some(peak); }
            }
            Some(0.)
        })();
        if need_uninit { CoUninitialize(); }
        result.unwrap_or(0.0) > 0.001
    }
}

#[cfg(not(windows))]
pub fn audio_active() -> bool { false }

/// 拖动跨屏以光标所在显示器为准。旧 HWND 仍在上一个屏幕，不能用它的 DPI。
#[cfg(windows)]
pub fn drag_area((x, y): (f64, f64)) -> Option<(crate::shell::geom::PRect, f64)> {
    use crate::shell::geom::PRect;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mon = MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if mon.is_invalid() || !GetMonitorInfoW(mon, &mut mi).as_bool() { return None; }
        let w = mi.rcWork;
        let mut dx = 0;
        let mut dy = 0;
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).ok()?;
        Some((PRect::new(w.left as f64, w.top as f64, (w.right - w.left) as f64, (w.bottom - w.top) as f64),
            dx as f64 / 96.0))
    }
}

/// 鸟窗的平台事实:所在显示器的整屏与工作区、窗口的可见矩形、缩放、全局光标。全是物理像素。
/// 壳每一拍取一次;脑的 `World` 由它翻出来。
#[cfg(windows)]
pub fn bird_facts(hwnd_val: isize) -> crate::shell::geom::Facts {
    use crate::shell::geom::{Facts, PRect};
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let (m, w) = if mon.is_invalid() || !GetMonitorInfoW(mon, &mut mi).as_bool() {
            (RECT::default(), RECT::default())
        } else {
            (mi.rcMonitor, mi.rcWork)
        };
        let r = visible_rect(hwnd).unwrap_or_default();
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        Facts {
            monitor: PRect::new(m.left as f64, m.top as f64, (m.right - m.left) as f64, (m.bottom - m.top) as f64),
            work: PRect::new(w.left as f64, w.top as f64, (w.right - w.left) as f64, (w.bottom - w.top) as f64),
            origin: (r.left as f64, r.top as f64),
            scale: GetDpiForWindow(hwnd) as f64 / 96.0,
            cursor: (p.x as f64, p.y as f64),
        }
    }
}

/// 每台显示器:(整屏, 工作区, DPI),都是物理像素。舞台窗的包围盒用它算。
#[cfg(windows)]
pub fn monitors() -> Vec<(crate::shell::geom::PRect, crate::shell::geom::PRect, u32)> {
    use crate::shell::geom::PRect;
    diag_monitors()
        .into_iter()
        .map(|(ml, mt, mr, mb, wl, wt, wr, wb, dpi)| {
            (PRect::new(ml as f64, mt as f64, (mr - ml) as f64, (mb - mt) as f64),
             PRect::new(wl as f64, wt as f64, (wr - wl) as f64, (wb - wt) as f64), dpi)
        })
        .collect()
}

#[cfg(any(windows,test))]
fn same_display_bounds(window: [i32;4], display: [i32;4]) -> bool {
    // Fractional scaling and DWM frame rounding can shift a boundary by one pixel.
    display[2] > display[0] && display[3] > display[1] &&
        window.into_iter().zip(display).all(|(a,b)|a.abs_diff(b)<=1)
}

#[cfg(any(windows,test))]
fn conference_client(name:&str)->bool {
    matches!(name.to_ascii_lowercase().as_str(),
        "zoom.exe"|"ms-teams.exe"|"teams.exe"|"wemeetapp.exe"|"wemeet.exe"|
        "voovmeeting.exe"|"webex.exe"|"webexmta.exe"|"feishu.exe"|"lark.exe"|"dingtalk.exe")
}

#[test]
fn meetings_and_mixed_dpi_fullscreen_are_conservative() {
    assert!(conference_client("WeMeetApp.exe"));
    assert!(!conference_client("myzoom.exe") && !conference_client("chrome.exe"));
    let left=[-3840,-200,0,1960];
    assert!(same_display_bounds([-3839,-201,0,1960],left));
    assert!(!same_display_bounds([-3840,-200,0,1900],left));
    assert!(!same_display_bounds([0,0,1920,1080],left));
}

/// Only session state and a local executable name. No capture client, recording,
/// endpoint volume change, titles or names in logs. Unknown clients fail open.
#[cfg(windows)]
pub fn meeting_active() -> bool {
    use windows::Win32::Media::Audio::{IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
        eCapture, eCommunications, AudioSessionStateActive, IAudioSessionControl2};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::Foundation::CloseHandle;
    use windows::core::Interface;
    unsafe {
        let init=CoInitializeEx(None,COINIT_MULTITHREADED);
        let result=(|| -> Option<bool> {
            let devs:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).ok()?;
            let dev=devs.GetDefaultAudioEndpoint(eCapture,eCommunications).ok()?;
            let manager=dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL,None).ok()?;
            let sessions=manager.GetSessionEnumerator().ok()?;
            let mut clients=Vec::new();
            for i in 0..sessions.GetCount().ok()? {
                let Ok(session)=sessions.GetSession(i) else {continue};
                if session.GetState().ok()!=Some(AudioSessionStateActive) {continue;}
                let Ok(control)=session.cast::<IAudioSessionControl2>() else {continue};
                if let Ok(pid)=control.GetProcessId(){ if pid!=0 {clients.push(pid);} }
            }
            if clients.is_empty(){return Some(false)}
            let h=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0).ok()?;
            let mut item=PROCESSENTRY32W{dwSize:std::mem::size_of::<PROCESSENTRY32W>() as u32,..Default::default()};
            let mut ok=Process32FirstW(h,&mut item);
            let mut found=false;
            while ok.is_ok() {
                if clients.contains(&item.th32ProcessID) {
                    let name=item.szExeFile.split(|c|*c==0).next().unwrap_or_default();
                    if conference_client(&String::from_utf16_lossy(name)) {found=true;break;}
                }
                ok=Process32NextW(h,&mut item);
            }
            let _=CloseHandle(h);
            Some(found)
        })();
        if init.is_ok(){CoUninitialize();}
        result.unwrap_or(false)
    }
}
