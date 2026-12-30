//! 天气服务线程:按设置开关、按周期刷新,把快照交给脑,把状态行推给托盘与设置窗。
//!
//! 等待不用轮询:条件变量等到点,或者被"设置变了"叫醒。
//!
//! 设置随时可能变(切城 / 换源 / 开关 / 老版本配置迁进来)。每一轮固定按这个次序走,**次序本身就是防线**:
//! 版本 → 读配置 → 复核 → 请求 → 复核 → 核对并发布 → 等待。版本取在读配置之前,读完再核一次,配置与版本才是同一次
//! 设置的;请求在途变了,结果就作废;发布是"核对版本 + 入队"一个动作(拿着唤醒锁),变更插不进"核对完、发布前";
//! 等待以刚核对过的版本为基线,变更插不进"发布完、进等前"。只靠条件变量的通知会丢:叫醒发生在等之前同样算数。
//! 失败和关闭都把脑里的天气清掉(`Event::Weather(None)`):上一轮的雨 / 预警不能在查不到之后还管着鸟。

use std::sync::{Condvar, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

use super::weather::{http_client, http_get_json, Snapshot, Status, Weather};
use super::runtime::ShellHandle;
use super::prefs;
use super::{Msg, TrayLine};
use kf_core::brain::{Event, WeatherNow};

/// 代际:每改一次设置 +1。服务线程拿它判断"配置与结果是不是同一次设置的"和"该不该接着等"
static WAKE: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
/// 最近一次的状态(设置窗的状态行读它)
static STATUS: Mutex<Status> = Mutex::new(Status::Off);

/// 关着的时候等多久(其实是"一直睡到设置变了")
const OFF_WAIT_MS: u64 = 24 * 3600 * 1000;

fn generation() -> u64 {
    *WAKE.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// 设置变了(开关 / 源 / 城市 / Key / Host;老版本的配置迁进来也算):叫醒服务线程,按新设置立刻刷一次
pub fn invalidate(app: &AppHandle) {
    // Clear accepted weather immediately, even if a slow request is still running.
    // The old generation can no longer publish a tray label or settings indicator.
    settings_changed(|| {
        crate::tell(Event::Weather(None));
        *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Status::Off;
        crate::set_tray_line(app, TrayLine::Weather, None);
    });
}

fn settings_changed(clear: impl FnOnce()) {
    let mut g = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    *g = g.wrapping_add(1);
    clear();
    WAKE.1.notify_all();
}

/// 等到点,或者设置变了。`since` = 刚核对过的代际:进等之前它就已经变了,那就不等
fn wait_unless_changed(ms: u64, since: u64) {
    let g = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    if *g != since {
        return;
    }
    let _ = WAKE.1.wait_timeout_while(g, Duration::from_millis(ms), |v| *v == since).map(|_| ());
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

/// 一轮做完让线程做的事
#[derive(Debug, PartialEq)]
enum Action {
    /// 立刻重来(读配置的当口 / 请求在途 / 发布之前设置变了)
    Again,
    /// 发布完了:更新状态行与托盘,然后等 `ms`;`gen` 是等待的基线(进等之前变了就不等)
    Wait { ms: u64, gen: u64 },
}

/// 服务线程的一轮(纯逻辑;读配置、联网、发布都由调用方给,测试喂现成的)。
/// `publish(g, 给脑的天气)` 返回 false = 发布的当口版本已经不是 `g`:这一轮作废。
fn step(
    weather: &mut Weather,
    brain_has: &mut bool,
    gen: impl Fn() -> u64,
    load_cfg: impl FnOnce() -> prefs::WeatherCfg,
    refresh: impl FnOnce(u64, &mut Weather, &prefs::WeatherCfg) -> Option<Snapshot>,
    publish: impl FnOnce(u64, Option<WeatherNow>) -> bool,
) -> Action {
    // 版本在前、配置在后,读完复核:这份配置与这个版本才是同一次设置的。
    // (反过来先读配置再取版本,中间开了天气 / 迁了配置,就会拿旧的"关"配上新的版本去睡 24 小时)
    let g0 = gen();
    let cfg = load_cfg();
    if gen() != g0 {
        return Action::Again;
    }
    let (ms, next) = if !cfg.on {
        // 关掉:清系数,行为回到从前
        weather.stop();
        (OFF_WAIT_MS, None)
    } else {
        // 开着才发请求(默认关,开启才发第一个请求)
        let snap = refresh(g0, weather, &cfg);
        // 请求后复核:在途时变了,这一轮的结果对不上现行设置,作废。脑里那份由下一轮按现行设置处理——关了就清,换了就重新查
        if gen() != g0 {
            return Action::Again;
        }
        (weather.next_interval_ms().max(1000) as u64, snap.as_ref().map(to_brain))
    };
    // 只记已真正入队的状态。清空若被版本复核拒绝，下一轮还得再清一次。
    let has_next = next.is_some();
    if has_next || *brain_has {
        if !publish(g0, next) {
            return Action::Again;
        }
        *brain_has = has_next;
    }
    Action::Wait { ms, gen: g0 }
}

/// 发布给脑:核对版本与入队是一个动作——拿着 WAKE 的锁做,`settings_changed()` 也要这把锁,
/// 变更插不进"核对完、发布前"。入队只是推一下壳的队列,不等主线程,拿着锁也安全
fn if_current(gen: u64, publish: impl FnOnce()) -> bool {
    let g = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    if *g != gen {
        return false;
    }
    publish();
    true
}

fn publish(shell: &ShellHandle, gen: u64, brain: Option<WeatherNow>) -> bool {
    if_current(gen, || shell.send(Msg::Event(Event::Weather(brain))))
}

/// 真正联网刷一次。客户端进程里建一次,建不起来就当这轮失败
fn refresh(expected: u64, weather: &mut Weather, cfg: &prefs::WeatherCfg, client: &mut Option<reqwest::blocking::Client>) -> Option<Snapshot> {
    if client.is_none() {
        *client = http_client();
        if client.is_none() {
            crate::kflog::kflog("weather: HTTP 客户端建不起来");
        }
    }
    let Some(c) = client.as_ref() else {
        weather.status = Status::Unavailable;
        return None;
    };
    let log = |line: &str| crate::kflog::kflog(line);
    let mut log2 = log;
    let mut request = http_get_json(c, &log);
    let mut fetch = |url: &str, headers: &[(&str, &str)]| {
        // Changing cities or switching off during lookup must not issue the
        // remainder of this generation's forecast and warning requests.
        if generation() != expected { return None; }
        request(url, headers)
    };
    weather.refresh(cfg, &mut log2, &mut fetch)
}

pub fn spawn(app: AppHandle, shell: ShellHandle) {
    let run = move || {
        let mut weather = Weather::default();
        let mut client = None;
        let mut brain_has = false;
        loop {
            let action = step(
                &mut weather,
                &mut brain_has,
                generation,
                || crate::prefs::load().weather,
                |g, w, c| refresh(g, w, c, &mut client),
                |g, ev| publish(&shell, g, ev),
            );
            match action {
                Action::Again => continue,
                Action::Wait { ms, gen } => {
                    let title = weather.tray_title(crate::ui_lang_zh());
                    if !if_current(gen, || {
                        set_status(&app, weather.status);
                        crate::set_tray_line(&app, TrayLine::Weather, title);
                    }) { continue; }
                    // 开着:等到下次刷新(成功 30 分钟 / 失败 5 分钟);关着:一直睡,直到设置变了
                    wait_unless_changed(ms, gen);
                }
            }
        }
    };
    let _ = std::thread::Builder::new().name("weather".into()).spawn(run);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::weather::WeatherKind;

    use std::cell::Cell;

    use super::super::weather::Now;

    fn on_cfg(city: &str) -> prefs::WeatherCfg {
        prefs::WeatherCfg { on: true, city: city.into(), ..Default::default() }
    }

    fn off_cfg() -> prefs::WeatherCfg {
        prefs::WeatherCfg::default()
    }

    fn snap(main: WeatherKind) -> Snapshot {
        Snapshot { now: Now { main, hot: false, cold: false, temp_c: Some(20.0), raw: String::new() }, alerts: Vec::new() }
    }

    fn brain_snap(main: WeatherKind) -> Option<WeatherNow> {
        Some(WeatherNow { main, hot: false, cold: false, alert_ids: vec![] })
    }

    /// 真联网那一层的替身:按 URL 给报文(Open-Meteo 的定位 + 当前天气)
    fn fake_fetch() -> impl FnMut(&str, &[(&str, &str)]) -> Option<serde_json::Value> {
        |url: &str, _| {
            if url.contains("geocoding-api.open-meteo.com") {
                Some(serde_json::json!({ "results": [ { "latitude": 40.13, "longitude": 116.65, "name": "顺义", "adm1": "北京" } ] }))
            } else if url.contains("api.open-meteo.com") {
                Some(serde_json::json!({ "current": { "weather_code": 61, "temperature_2m": 12.3, "wind_speed_10m": 2.4 } }))
            } else {
                None
            }
        }
    }

    /// 断网:哪个地址都取不到
    fn dead_fetch() -> impl FnMut(&str, &[(&str, &str)]) -> Option<serde_json::Value> {
        |_, _| None
    }

    /// 记账的发布:返回 false 的那些 = 发布当口版本已经不是核对过的那个
    fn recorder<'a>(published: &'a mut Vec<(u64, Option<WeatherNow>)>, rejected: &'a Cell<bool>) -> impl FnOnce(u64, Option<WeatherNow>) -> bool + 'a {
        move |g, ev| {
            published.push((g, ev));
            !rejected.get()
        }
    }

    // ───────── 版本与配置的次序(时间窗口)─────────

    #[test]
    fn a_change_between_the_config_read_and_the_version_read_cannot_pair_old_off_with_a_new_version() {
        // 老版本的配置迁进来 / 用户开了天气,恰好落在"读完配置、还没取版本"的窗口里:
        // 读到的是旧的"关",取到的却是新的版本。不能拿这一对去睡 24 小时
        let g = Cell::new(1u64);
        let mut weather = Weather::default();
        let mut brain_has = false;
        let mut published = Vec::new();
        let no = Cell::new(false);
        let a = step(&mut weather, &mut brain_has, || g.get(), || {
            let cfg = off_cfg();
            g.set(2);   // settings_changed 就在这一下
            cfg
        }, |_, _, _| panic!("关着不许发请求"), recorder(&mut published, &no));
        assert_eq!(a, Action::Again, "配置与版本对不上:重来,不是 Wait(24 小时)");
        assert!(published.is_empty());
        // 紧接着一轮读到"开":立刻查,结果绑着新版本发布,等的是 30 分钟
        let mut fetch = fake_fetch();
        let a = step(&mut weather, &mut brain_has, || g.get(), || on_cfg("顺义"), |_, w, c| w.refresh(c, &mut |_| {}, &mut fetch), recorder(&mut published, &no));
        assert_eq!(a, Action::Wait { ms: 30 * 60 * 1000, gen: 2 });
        assert_eq!(published.len(), 1);
        assert_eq!(published, vec![(2, brain_snap(WeatherKind::RainLight))]);
        assert!(brain_has);
    }

    #[test]
    fn a_change_while_switching_city_or_provider_in_the_same_window_is_dropped_the_same_way() {
        // 换源 / 切城落在同一个窗口:读到的城市是旧的,同样对不上版本,作废重来
        for old in [on_cfg("顺义"), prefs::WeatherCfg { provider: "qweather".into(), key: "k".into(), ..on_cfg("顺义") }] {
            let g = Cell::new(7u64);
            let mut weather = Weather::default();
            let mut brain_has = false;
            let mut seen = Vec::new();
            let mut published = Vec::new();
            let no = Cell::new(false);
            let a = step(&mut weather, &mut brain_has, || g.get(), || {
                g.set(8);
                old.clone()
            }, |_, _, cfg| {
                seen.push(cfg.city.clone());
                Some(snap(WeatherKind::Sunny))
            }, recorder(&mut published, &no));
            assert_eq!(a, Action::Again, "{old:?}");
            assert!(seen.is_empty() && published.is_empty(), "对不上版本的配置连请求都不发");
        }
    }

    #[test]
    fn two_consecutive_changes_each_get_a_fresh_round_until_one_sticks() {
        let g = Cell::new(1u64);
        let mut weather = Weather::default();
        let mut brain_has = false;
        let mut seen = Vec::new();
        let mut published = Vec::new();
        let no = Cell::new(false);
        // 第一轮:读配置的当口切了城(版本 1 → 2)——作废,不发请求
        let a = step(&mut weather, &mut brain_has, || g.get(), || {
            let c = on_cfg("顺义");
            g.set(2);
            c
        }, |_, _, cfg| {
            seen.push(cfg.city.clone());
            Some(snap(WeatherKind::Sunny))
        }, recorder(&mut published, &no));
        assert_eq!(a, Action::Again);
        assert!(seen.is_empty() && published.is_empty());
        // 第二轮:请求在途又切了城(版本 2 → 3)——旧城市的请求发了,结果作废、不发布
        let a = step(&mut weather, &mut brain_has, || g.get(), || on_cfg("北京"), |_, _, cfg| {
            seen.push(cfg.city.clone());
            g.set(3);
            Some(snap(WeatherKind::RainHeavy))
        }, recorder(&mut published, &no));
        assert_eq!(a, Action::Again);
        assert_eq!(seen, vec!["北京"]);
        assert!(published.is_empty() && !brain_has);
        // 第三轮:没再变——现行城市的结果绑着版本 3 发布,等 30 分钟
        let a = step(&mut weather, &mut brain_has, || g.get(), || on_cfg("上海"), |_, w, cfg| {
            seen.push(cfg.city.clone());
            w.status = Status::Ok;   // 与真刷新一致:成功 → 30 分钟节奏
            Some(snap(WeatherKind::SnowLight))
        }, recorder(&mut published, &no));
        assert_eq!(a, Action::Wait { ms: 30 * 60 * 1000, gen: 3 });
        assert_eq!(seen, vec!["北京", "上海"]);
        assert_eq!(published, vec![(3, brain_snap(WeatherKind::SnowLight))]);
    }

    #[test]
    fn a_change_sneaking_in_before_publish_is_rejected_not_published() {
        let g = Cell::new(1u64);
        let mut weather = Weather::default();
        let mut brain_has = false;
        let mut fetch = fake_fetch();
        let a = step(&mut weather, &mut brain_has, || g.get(), || on_cfg("顺义"), |_, w, c| w.refresh(c, &mut |_| {}, &mut fetch), |gen, _| {
            assert_eq!(gen, 1);
            g.set(2);   // 核对完、发布前的这一下
            false
        });
        assert_eq!(a, Action::Again, "发布没成:不能带着旧结果去等 30 分钟");
        assert!(!brain_has, "发布被拒绝，不能假定脑已收到天气");
    }

    #[test]
    fn an_interrupted_clear_is_retried_until_the_brain_receives_it() {
        let mut weather = Weather::default();
        let mut brain_has = true;
        let mut published = Vec::new();
        for gen in [1, 2] {
            let action = step(&mut weather, &mut brain_has, || gen, off_cfg, |_, _, _| panic!("关闭时不联网"), |g, ev| {
                assert!(ev.is_none());
                if g == 1 { return false; }
                published.push(g);
                true
            });
            assert_eq!(brain_has, gen == 1);
            assert_eq!(action, if gen == 1 { Action::Again } else { Action::Wait { ms: OFF_WAIT_MS, gen } });
        }
        assert_eq!(published, vec![2]);
    }

    #[test]
    fn the_real_publish_accepts_the_current_version_and_rejects_a_stale_one() {
        let shell = ShellHandle::new();
        let now = generation();
        assert!(!if_current(now.wrapping_add(1), || panic!("stale label reached UI")));
        assert!(publish(&shell, now, brain_snap(WeatherKind::Sunny)));
        assert!(!publish(&shell, now.wrapping_add(1), brain_snap(WeatherKind::Sunny)), "版本对不上就不入队");
    }

    // ───────── 结果与清理 ─────────

    #[test]
    fn closing_during_a_request_clears_the_brain_right_away_instead_of_waiting_half_an_hour() {
        let g = Cell::new(1u64);
        let mut weather = Weather::default();
        let mut brain_has = false;
        let no = Cell::new(false);
        // 先成功一轮:脑里有雨,30 分钟后再刷
        let mut fetch = fake_fetch();
        let a = step(&mut weather, &mut brain_has, || g.get(), || on_cfg("顺义"), |_, w, c| w.refresh(c, &mut |_| {}, &mut fetch), |_, ev| {
            assert_eq!(ev.as_ref().map(|w| w.main), Some(WeatherKind::RainLight));
            true
        });
        assert_eq!(a, Action::Wait { ms: 30 * 60 * 1000, gen: 1 });
        // 下一轮请求在途时用户关了天气:这轮作废、不等
        let a = step(&mut weather, &mut brain_has, || g.get(), || on_cfg("顺义"), |_, _, _| {
            g.set(2);
            Some(snap(WeatherKind::RainHeavy))
        }, |_, _| panic!("作废的一轮不发布"));
        assert_eq!(a, Action::Again);
        // 紧接着的一轮读到"关":立刻清脑、清状态,不带着旧雨等 30 分钟
        let mut published = Vec::new();
        let a = step(&mut weather, &mut brain_has, || g.get(), || off_cfg(), |_, _, _| panic!("关着不许发请求"), recorder(&mut published, &no));
        assert_eq!(a, Action::Wait { ms: OFF_WAIT_MS, gen: 2 });
        assert_eq!(published, vec![(2, None)], "给脑的是\"清空\"");
        assert!(!brain_has && weather.status == Status::Off);
    }

    #[test]
    fn a_failed_refresh_clears_the_brains_weather_and_retries_in_five_minutes() {
        let g = Cell::new(1u64);
        let mut weather = Weather::default();
        let mut brain_has = false;
        let mut published = Vec::new();
        let no = Cell::new(false);
        // 从没成功过就失败(客户端都建不起来那种):脑里本来就空,不发;5 分钟后再试
        let a = step(&mut weather, &mut brain_has, || g.get(), || on_cfg("顺义"), |_, w, _| {
            w.status = Status::Unavailable;
            None
        }, recorder(&mut published, &no));
        assert_eq!(a, Action::Wait { ms: 5 * 60 * 1000, gen: 1 });
        assert!(published.is_empty());
        // 真实路径:先成功,再断网
        let cfg = on_cfg("顺义");
        let mut fetch = fake_fetch();
        step(&mut weather, &mut brain_has, || g.get(), || cfg.clone(), |_, w, c| w.refresh(c, &mut |_| {}, &mut fetch), recorder(&mut published, &no));
        assert!(brain_has);
        let mut dead = dead_fetch();
        let a = step(&mut weather, &mut brain_has, || g.get(), || cfg.clone(), |_, w, c| w.refresh(c, &mut |_| {}, &mut dead), recorder(&mut published, &no));
        assert_eq!(published.last(), Some(&(1, None)), "查不到:脑里的雨要清掉");
        assert!(!brain_has);
        assert_eq!(a, Action::Wait { ms: 5 * 60 * 1000, gen: 1 });
        assert_eq!(weather.status, Status::Unavailable);
        assert!(weather.now.is_none() && weather.alerts.is_empty());
        assert!(weather.tray_title(true).unwrap().contains("天气源不可用"));
        // 接着再失败:脑里已经空了,不重复发
        let before = published.len();
        step(&mut weather, &mut brain_has, || g.get(), || cfg, |_, w, c| w.refresh(c, &mut |_| {}, &mut dead), recorder(&mut published, &no));
        assert_eq!(published.len(), before);
    }

    #[test]
    fn a_successful_refresh_feeds_the_brain_and_keeps_the_thirty_minute_schedule() {
        let g = Cell::new(9u64);
        let mut weather = Weather::default();
        let mut brain_has = false;
        let mut published = Vec::new();
        let no = Cell::new(false);
        let mut fetch = fake_fetch();
        let cfg = on_cfg("顺义");
        let a = step(&mut weather, &mut brain_has, || g.get(), || cfg.clone(), |_, w, c| w.refresh(c, &mut |_| {}, &mut fetch), recorder(&mut published, &no));
        assert!(brain_has);
        assert_eq!(a, Action::Wait { ms: 30 * 60 * 1000, gen: 9 });
        assert_eq!(published, vec![(9, brain_snap(WeatherKind::RainLight))]);
        assert_eq!(weather.status, Status::Ok);
        assert!(weather.tray_title(true).unwrap().contains("小雨 · 12°"));
        // 再成功一轮:照常再发一份新快照
        step(&mut weather, &mut brain_has, || g.get(), || cfg, |_, w, c| w.refresh(c, &mut |_| {}, &mut fetch), recorder(&mut published, &no));
        assert_eq!(published.len(), 2);
    }

    #[test]
    fn turning_weather_off_when_the_brain_already_has_nothing_sends_nothing() {
        let mut weather = Weather::default();
        let mut brain_has = false;
        let a = step(&mut weather, &mut brain_has, || 0, || off_cfg(), |_, _, _| panic!("关着不许发请求"), |_, _| panic!("没什么可发的"));
        assert_eq!(a, Action::Wait { ms: OFF_WAIT_MS, gen: 0 });
    }

    #[test]
    fn a_change_before_the_wait_starts_is_not_lost() {
        // 代际核对完之后、进等之前设置变了:不等,立刻回去按新设置来
        let t = std::time::Instant::now();
        wait_unless_changed(60_000, generation().wrapping_add(1_000_000));
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "代际对不上就不该等");
        let before = generation();
        settings_changed(|| {});
        assert_ne!(generation(), before, "设置变了要能叫醒(代际 +1)");
    }
}
