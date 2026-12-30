//! (模块级)非 Windows 平台上这里全是空实现,没人调用是正常的。
#![cfg_attr(not(windows), allow(dead_code))]

// Windows 睡眠 / 锁屏 / 勿扰 / 会话探测。一个后台线程(2 秒一跳),探到什么就报给壳线程:
// 1) 系统睡眠:开机总时长与清醒时长的增量差确认挂起→ 睡眠(壳清空脑的待办)、3 秒后唤醒;
// 2) 锁屏(不睡眠的场景):OpenInputDesktop 探测——锁屏时输入桌面切到 winlogon,普通进程打不开
//    ⇒ 判定已锁。锁 → 睡;解锁 → 醒。
//    没有它,锁屏走人机器不睡时鸟会整天空转,纯耗电。
// 3) 勿扰:全屏应用 → 鸟隐身 + 静音;系统在放声音 → 鸟不叫。
// 4) RDP 会话:断连 / 后台化 → 恢复时叫渲染器重载自愈。
//
// 这个线程不做任何决定:它只把"系统层面发生了什么"翻译成脑认识的事件。

const POLL_MS: u64 = 2_000;
const RESUME_DELAY_MS: u64 = 3_000;

#[derive(Clone, Copy, Debug)]
struct ClockSample {
    before: u64,
    after: u64,
    active_ms: u64,
}

// 两次 tick 夹住清醒时钟。读取中被抢占或挂起时重取，不把卡在两个 API
// 之间的时间误算成睡眠。QueryUnbiasedInterruptTime 的单位是 100 ns。
fn read_clocks(mut tick: impl FnMut() -> u64, mut active: impl FnMut() -> Option<u64>) -> Option<ClockSample> {
    for _ in 0..3 {
        let before = tick();
        let active_ms = active()? / 10_000;
        let after = tick();
        if matches!(after.checked_sub(before), Some(0..=100)) {
            return Some(ClockSample { before, after, active_ms });
        }
    }
    None
}

// 两个时钟纪元可以不同，只比较相邻有效样本的增量。取保守下界并留出
// 一秒容差，排除读数分辨率、取整和小偏差。轮询间隔长本身不能证明睡眠。
fn suspended_ms(previous: Option<ClockSample>, current: Option<ClockSample>) -> Option<u64> {
    let (a, b) = (previous?, current?);
    let elapsed = b.before.checked_sub(a.after)?;
    let awake = b.active_ms.checked_sub(a.active_ms)?;
    let stopped = elapsed.checked_sub(awake)?;
    (elapsed > 15_000 && stopped > 1_000).then_some(stopped)
}

#[derive(Debug, PartialEq)]
enum PowerChange {
    Suspended(u64),
    Locked,
    Back,
}

#[derive(Default)]
struct PowerState {
    last: Option<ClockSample>,
    locked: bool,
    resume_at: Option<u64>,
}

impl PowerState {
    fn wait_ms(&self, now: u64) -> u64 {
        match self.resume_at {
            Some(due) if !self.locked => due.saturating_sub(now).min(POLL_MS),
            _ => POLL_MS,
        }
    }

    fn observe(&mut self, sample: Option<ClockSample>, now: u64, locked: bool) -> Option<PowerChange> {
        let previous = std::mem::replace(&mut self.last, sample);
        let was_locked = std::mem::replace(&mut self.locked, locked);
        if let Some(ms) = suspended_ms(previous, sample) {
            // 再睡一次只推迟已有的恢复，不再发一轮 sleep/wake。
            let old = self.resume_at.replace(now.saturating_add(RESUME_DELAY_MS));
            return old.is_none().then_some(PowerChange::Suspended(ms));
        }
        if let Some(due) = self.resume_at {
            // 等待稳定与实际解锁两个条件都满足，避免延迟线程与解锁各唤醒一次。
            if locked || now < due { return None; }
            self.resume_at = None;
            return Some(PowerChange::Back);
        }
        if locked == was_locked { return None; }
        Some(if locked { PowerChange::Locked } else { PowerChange::Back })
    }
}

#[cfg(windows)]
fn power_clocks() -> Option<ClockSample> {
    use windows::Win32::System::{SystemInformation::GetTickCount64, WindowsProgramming::QueryUnbiasedInterruptTime};
    read_clocks(|| unsafe { GetTickCount64() }, || {
        let mut time = 0;
        unsafe { QueryUnbiasedInterruptTime(&mut time) }.as_bool().then_some(time)
    })
}

#[cfg(windows)]
pub fn setup_power(app: tauri::AppHandle) {
    use tauri::{Emitter, Manager};
    std::thread::spawn(move || {
        use windows::Win32::System::SystemInformation::GetTickCount64;
        let mut power = PowerState { last: power_clocks(), ..Default::default() };
        // 勿扰检测(去抖计数):全屏应用 → dnd(鸟隐身+静音);系统在放声音 → media(不叫)
        let mut fs_on = 0u32; let mut fs_off = 0u32; let mut dnd = false;
        let mut au_on = 0u32; let mut au_off = 0u32; let mut media = false;
        let mut wts_tick = 0u32; let mut last_wts = -1i32;   // RDP 会话状态(轮询;隐藏消息窗方案不可靠)
        let mut bg_tick = 0u32;   // RDP 后台化(切走/最小化,无断连事件)检测——独立计数,别和 wts_tick 复用一个 += (双计数复用读不出真实周期)
        let mut bg = false; let mut bg_ticks = 0u32;   // RDP 后台化(切走/最小化,无断连事件)检测
        let mut main_vis = true;   // 主窗可见性监视:翻转即记日志(抓"无声隐藏者")
        let tell = |ev: kf_core::brain::Event| crate::tell(ev);
        loop {
            let delay = power.wait_ms(unsafe { GetTickCount64() });
            std::thread::sleep(std::time::Duration::from_millis(delay));
            let locked = is_locked_here();
            let sample = power_clocks();
            let now = unsafe { GetTickCount64() };
            match power.observe(sample, now, locked) {
                Some(PowerChange::Suspended(ms)) => {
                    crate::kflog::kflog(&format!("power: 系统睡眠唤醒(挂起 {}ms)，解锁且稳定 3s 后恢复", ms));
                    tell(kf_core::brain::Event::UserAway { system_sleep: true });
                    continue;
                }
                Some(PowerChange::Locked) => {
                    crate::kflog::kflog("power: 锁屏 → sleep");
                    tell(kf_core::brain::Event::UserAway { system_sleep: false });
                }
                Some(PowerChange::Back) => {
                    crate::kflog::kflog("power: 已解锁 → wake");
                    tell(kf_core::brain::Event::UserBack);
                }
                None => {}
            }

            // Do not enumerate windows/audio, disturb z order or count missed
            // foreground samples while the input desktop is locked.
            if locked || power.resume_at.is_some() {
                bg_ticks = 0;
                fs_on = 0; fs_off = 0; au_on = 0; au_off = 0;
                continue;
            }
            // --- 勿扰:全屏应用(视频/游戏全屏,鸟不能盖上去也不能叫) ---
            let bird_hwnd = app.get_webview_window("main")
                .and_then(|w| w.hwnd().ok())
                .map(|h| h.0 as isize)
                .unwrap_or(0);
            let full = crate::windows::fullscreen_app_present(bird_hwnd);
            let fs = full || crate::windows::meeting_active();
            if fs { fs_on += 1; fs_off = 0; } else { fs_off += 1; fs_on = 0; }
            if !dnd && fs_on >= 2 {
                dnd = true;
                crate::kflog::kflog(if full { "dnd: 全屏应用,进入勿扰" } else { "dnd: 会议中,进入勿扰" });
                tell(kf_core::brain::Event::Dnd { on: true, active: true });
            } else if dnd && fs_off >= 2 {
                dnd = false;
                crate::kflog::kflog("dnd: 结束勿扰,恢复");
                // 鸟隐藏着 / 睡着时退出勿扰 = 只清标志,不把它拉出来(否则会盖在全屏应用上)
                let s = crate::snapshot();
                tell(kf_core::brain::Event::Dnd { on: false, active: s.visible && !s.sleeping });
            }
            // --- 勿扰:系统在放声音(听歌/看片,鸟不叫) ---
            let au = crate::windows::audio_active();
            if au { au_on += 1; au_off = 0; } else { au_off += 1; au_on = 0; }
            if !media && au_on >= 3 {
                media = true;
                crate::kflog::kflog("media: 检测到放音,鸟静音");
                crate::tell_media(true);
            } else if media && au_off >= 3 {
                media = false;
                crate::kflog::kflog("media: 放音结束,恢复叫声");
                crate::tell_media(false);
            }

            // Z 序兜底:鸟窗自己移动已不动层级,但系统 / 其他置顶窗仍可能打乱三窗的次序
            crate::assert_z(&app);

            // --- 主窗可见性监视:任何隐藏者(含系统/wry 内部)都会在此留下时间点 ---
            if let Some(w) = app.get_webview_window("main") {
                let v = w.is_visible().unwrap_or(true);
                if v != main_vis {
                    main_vis = v;
                    crate::kflog::kflog(&format!("winvis: 主窗 → {}", if v { "可见" } else { "隐藏(!)" }));
                }
            }

            // --- RDP 会话状态(断开/重连):ConnectState 变化 → 恢复时渲染器重载自愈 ---
            wts_tick += 1;
            if wts_tick % 2 == 0 {
                let st = wts_connect_state();
                if last_wts == -1 {
                    last_wts = st;   // 首次只记基线(初始 -1 若触发会把"首查 Active"误判成恢复 → 启动 8s 后误 reload 重新破壳)
                } else if st != last_wts {
                    crate::kflog::kflog(&format!("wts: 会话状态 {last_wts} → {st}"));
                    last_wts = st;
                    if st == 0 {   // WTSActive:从断开/连接中恢复 → 合成器可能已丢,渲染器重载贴图自愈
                        let _ = app.emit_to("main", "session-change", ());
                    }
                }
            }

            // --- RDP 后台化检测:RDP 窗口切走/最小化时会话无前台窗口(且未锁屏)---
            // 恢复前台 → 渲染器重载自愈(贴图消失第二场景:会话一直 Active,断连检测抓不到)
            bg_tick += 1;
            if bg_tick % 5 == 0 && !locked {
                let main_visible = app.get_webview_window("main")
                    .map(|w| w.is_visible().unwrap_or(false))
                    .unwrap_or(false);
                if main_visible {   // 全屏游戏/勿扰时主窗隐藏,跳过(避免独占游戏误判)
                    let fg_null = unsafe {
                        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                        GetForegroundWindow().0.is_null()
                    };
                    if fg_null {
                        bg_ticks += 1;
                        if bg_ticks >= 3 && !bg {
                            bg = true;
                            crate::kflog::kflog("session: 会话转入后台(RDP 切走/最小化)");
                        }
                    } else if bg {
                        bg = false; bg_ticks = 0;
                        crate::kflog::kflog("session: 会话回前台,渲染器重载自愈");
                        let _ = app.emit_to("main", "session-change", ());
                    } else {
                        bg_ticks = 0;
                    }
                }
            }

        }
    });
}

#[cfg(not(windows))]
pub fn setup_power(_app: tauri::AppHandle) {
    // mac:用原生 Swift 版,Tauri mac 端不需要
}


/// WTS 当前会话连接状态(WTSActive=0 / WTSConnected=1 / WTSDisconnected=4)。
/// RDP 断开时变 Disconnected,重连回 Active——比隐藏消息窗方案可靠(实测触发)。
#[cfg(windows)]
fn wts_connect_state() -> i32 {
    use windows::Win32::System::RemoteDesktop::{WTSQuerySessionInformationW, WTSConnectState, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION};
    use windows::Win32::System::RemoteDesktop::{WTSFreeMemory, WTS_CONNECTSTATE_CLASS};
    unsafe {
        let mut buf: windows::core::PWSTR = windows::core::PWSTR::null();
        let mut len: u32 = 0;
        let ok = WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE), WTS_CURRENT_SESSION, WTSConnectState,
            &mut buf, &mut len).is_ok();
        if !ok || buf.is_null() { return -1; }
        // The query returns a WTS_CONNECTSTATE_CLASS buffer owned by WTS.
        let v = if (len as usize) >= std::mem::size_of::<WTS_CONNECTSTATE_CLASS>() {
            buf.as_ptr().cast::<WTS_CONNECTSTATE_CLASS>().read_unaligned().0
        } else { -1 };
        WTSFreeMemory(buf.as_ptr().cast());
        v
    }
}

#[cfg(not(windows))]
fn wts_connect_state() -> i32 { -1 }


/// 当前是否锁屏(OpenInputDesktop 打不开 = winlogon 桌面)。后台化检测需要排除锁屏。
#[cfg(windows)]
fn is_locked_here() -> bool {
    use windows::Win32::System::StationsAndDesktops::{OpenInputDesktop, CloseDesktop, DESKTOP_READOBJECTS, DESKTOP_CONTROL_FLAGS};
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) {
            Ok(h) => { let _ = CloseDesktop(h); false }
            Err(_) => true,
        }
    }
}

#[cfg(not(windows))]
fn is_locked_here() -> bool { false }

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(tick: u64, awake: u64) -> Option<ClockSample> {
        read_clocks(|| tick, || Some(awake * 10_000))
    }

    #[test]
    fn scheduler_stall_and_clock_skew_are_not_sleep() {
        let a = sample(90_000, 20_000);
        // 44 秒未被调度，两路时间却都在走。
        for delta in [43_952, 44_000, 44_048] {
            assert_eq!(suspended_ms(a, sample(134_000, 20_000 + delta)), None);
        }
        assert_eq!(suspended_ms(a, sample(134_000, 22_000)), Some(42_000));
        assert_eq!(suspended_ms(a, sample(105_000, 21_000)), None);
        assert_eq!(suspended_ms(a, sample(89_000, 22_000)), None);
        assert_eq!(suspended_ms(a, sample(134_000, 19_000)), None);
    }

    #[test]
    fn blocking_between_clock_reads_retries_or_discards_the_sample() {
        let mut times = [90_000, 134_000, 134_001, 134_017].into_iter();
        let mut active = [20_000, 64_000].into_iter();
        let b = read_clocks(|| times.next().unwrap(), || active.next().map(|ms| ms * 10_000));
        assert_eq!(b.unwrap().active_ms, 64_000);
        assert_eq!(suspended_ms(sample(89_000, 19_000), b), None);
        assert_eq!(suspended_ms(b, sample(180_000, 110_000)), None);
        let mut times = [1, 1010, 2020, 3030, 4040, 5050].into_iter();
        assert!(read_clocks(|| times.next().unwrap(), || Some(1)).is_none());
        assert!(read_clocks(|| 50_000, || None).is_none());
    }

    #[test]
    fn unavailable_clock_rebases_without_guessing_and_locks_still_work() {
        let mut state = PowerState::default();
        assert_eq!(state.observe(sample(10_000, 1000), 10_000, false), None);
        assert_eq!(state.observe(None, 54_000, true), Some(PowerChange::Locked));
        assert_eq!(state.observe(None, 56_000, true), None);
        assert_eq!(state.observe(sample(58_000, 3000), 58_000, false), Some(PowerChange::Back));
        assert_eq!(state.observe(sample(60_000, 5000), 60_000, false), None);
    }

    #[test]
    fn lock_and_another_suspend_defer_the_single_resume() {
        let mut state = PowerState::default();
        state.observe(sample(10_000, 1000), 10_000, false);
        assert_eq!(state.observe(sample(12_000, 3000), 12_000, true), Some(PowerChange::Locked));
        assert_eq!(state.observe(sample(56_000, 5000), 56_000, true), Some(PowerChange::Suspended(42_000)));
        assert_eq!(state.observe(sample(58_000, 7000), 58_000, false), None);
        assert_eq!(state.wait_ms(58_000), 1000);
        assert_eq!(state.observe(sample(98_000, 8000), 98_000, false), None);
        assert_eq!(state.observe(sample(100_000, 10_000), 100_000, false), None);
        assert_eq!(state.observe(sample(101_000, 11_000), 101_000, true), None);
        assert_eq!(state.observe(sample(103_000, 13_000), 103_000, false), Some(PowerChange::Back));
        assert_eq!(state.observe(sample(105_000, 15_000), 105_000, false), None);
    }

    #[test]
    fn unlocked_resume_waits_three_seconds_then_fires_once() {
        let mut state = PowerState::default();
        state.observe(sample(10_000, 1000), 10_000, false);
        assert_eq!(state.observe(sample(54_000, 3000), 54_000, false), Some(PowerChange::Suspended(42_000)));
        assert_eq!(state.observe(sample(56_000, 5000), 56_000, false), None);
        assert_eq!(state.wait_ms(56_000), 1000);
        assert_eq!(state.observe(sample(57_000, 6000), 57_000, false), Some(PowerChange::Back));
        assert_eq!(state.observe(sample(59_000, 8000), 59_000, false), None);
    }
}
