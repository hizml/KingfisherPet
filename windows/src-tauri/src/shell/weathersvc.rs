//! 天气服务线程:按设置开关、按周期刷新,把快照交给脑,把状态行推给托盘与设置窗。
//!
//! 等待不用轮询:条件变量等到点,或者被"设置变了"叫醒。

use std::sync::{Condvar, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

use super::weather::{http_client, http_get_json, Snapshot, Status, Weather};
use super::runtime::ShellHandle;
use super::{Msg, TrayLine};
use kf_core::brain::{Event, WeatherNow};

/// 代际:每改一次设置 +1,服务线程据此立刻重刷
static WAKE: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
/// 最近一次的状态(设置窗的状态行读它)
static STATUS: Mutex<Status> = Mutex::new(Status::Off);

/// 设置变了(开关 / 源 / 城市 / Key / Host):叫醒服务线程,按新设置立刻刷一次
pub fn settings_changed() {
    if let Ok(mut g) = WAKE.0.lock() {
        *g = g.wrapping_add(1);
        WAKE.1.notify_all();
    }
}

/// 最近一次的状态:"off" / "ok" / "unavailable"
pub fn status_text() -> &'static str {
    match *STATUS.lock().unwrap_or_else(|e| e.into_inner()) {
        Status::Off => "off",
        Status::Ok => "ok",
        Status::Unavailable => "unavailable",
    }
}

/// 给脑的快照:预警只留 ID 的哈希(脑只拿它判断首现 / 全部解除;与 Mac 同一口径)
fn to_brain(s: &Snapshot) -> WeatherNow {
    WeatherNow {
        main: s.now.main,
        hot: s.now.hot,
        cold: s.now.cold,
        alert_ids: s.alerts.iter().filter_map(|a| u64::from_str_radix(&kf_core::lan::machine_hash(&a.id), 16).ok()).collect(),
    }
}

fn set_status(app: &AppHandle, status: Status) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = status;
    let _ = app.emit_to("settings", "wx-state", serde_json::json!({ "status": status_text() }));   // 只有设置窗的状态标注听它
}

pub fn spawn(app: AppHandle, shell: ShellHandle) {
    let run = move || {
        let mut weather = Weather::default();
        let mut client = None;
        let mut was_on = false;
        loop {
            let state = crate::prefs::load();
            let on = state.weather.on;
            if on {
                if client.is_none() {
                    client = http_client();
                    if client.is_none() {
                        crate::kflog::kflog("weather: HTTP 客户端建不起来");
                    }
                }
                let log = |line: &str| crate::kflog::kflog(line);
                match &client {
                    Some(c) => {
                        let mut fetch = http_get_json(c, &log);
                        let mut log2 = log;
                        let snap = weather.refresh(&state.weather, &mut log2, &mut fetch);
                        if let Some(s) = snap {
                            shell.send(Msg::Event(Event::Weather(Some(to_brain(&s)))));
                        }
                    }
                    None => weather.status = Status::Unavailable,
                }
            } else if was_on {
                // 刚关掉:清系数,行为回到从前
                weather.stop();
                shell.send(Msg::Event(Event::Weather(None)));
            }
            was_on = on;
            set_status(&app, weather.status);
            crate::set_tray_line(&app, TrayLine::Weather, weather.tray_title(crate::ui_lang_zh()));
            // 开着:等到下次刷新(成功 30 分钟 / 失败 5 分钟);关着:一直睡,直到设置变了
            let wait = if on { weather.next_interval_ms().max(1000) as u64 } else { 24 * 3600 * 1000 };
            let before = *WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
            let (guard, _) = WAKE
                .1
                .wait_timeout(WAKE.0.lock().unwrap_or_else(|e| e.into_inner()), Duration::from_millis(wait))
                .unwrap_or_else(|e| e.into_inner());
            if *guard != before {
                continue;   // 设置变了:立刻按新设置来
            }
        }
    };
    let _ = std::thread::Builder::new().name("weather".into()).spawn(run);
}
