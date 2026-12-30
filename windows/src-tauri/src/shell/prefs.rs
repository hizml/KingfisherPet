//! 状态持久化:`%APPDATA%\KingfisherPet\settings.json`。
//!
//! 终态里所有跨窗口、跨重启的状态都在这一份文件里(设置、位置、成长、天气配置、串门冷却、测试用的时刻)。
//! 以前它们散在主窗 WebView 的 localStorage 里——两个 WebView 的 localStorage 互不相通,设置窗要靠主窗
//! "推"才能看到真值,状态被迫搬到 Rust 又只搬了一半。现在 WebView 不再持有任何权威状态。
//!
//! 文件是一个 JSON 对象:老版本的扁平字符串键(`lang` / `lan_cfg` / `autostart_init` / `tray_tip_done_any`)
//! 原样保留(老版本回滚下来还读得懂),新状态收在 `state` 一个键下。
//!
//! 纯逻辑:给一段文本就能读写,测试用独立样例打;真正落盘在 `crate::prefs`。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub const THEMES: [&str; 6] = ["flat", "clay", "pixel", "neon", "ink", "watercolor"];

/// 用户设置(与设置窗、托盘菜单一一对应)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Ui {
    pub theme: String,
    /// 活跃度 0–1
    pub activity: f64,
    /// 动画速度 0.5–1.5
    pub speed: f64,
    pub sound: bool,
    /// 啄屏开关(关掉后不再自发啄裂屏幕)
    pub peck: bool,
    /// 参与局域网对唱
    pub lan_duet: bool,
}

impl Default for Ui {
    fn default() -> Ui {
        Ui { theme: "flat".into(), activity: 0.5, speed: 1.0, sound: true, peck: true, lan_duet: true }
    }
}

/// 天气联动配置(默认关 = 明示纪律:开启才发第一个请求)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WeatherCfg {
    pub on: bool,
    /// 城市必填,空 = 北京
    pub city: String,
    /// "open-meteo" | "qweather"
    pub provider: String,
    pub key: String,
    pub host: String,
}

impl Default for WeatherCfg {
    fn default() -> WeatherCfg {
        WeatherCfg { on: false, city: "北京".into(), provider: "open-meteo".into(), key: String::new(), host: "devapi.qweather.com".into() }
    }
}

/// 成长状态(kf-core 的 `GrowthState` 的持久化形态;规则的真身还是核心那份)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Growth {
    pub intimacy: i64,
    pub hatch_count: i64,
    pub last_feed_ms: Option<i64>,
    pub last_pet_ms: Option<i64>,
    /// 本地日期序号(自 1970-01-01 起的天数)
    pub day: i64,
    pub day_gain: i64,
}

/// 新状态的全体(`state` 键下的内容)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct State {
    pub ui: Ui,
    pub weather: WeatherCfg,
    /// 上次记住的鸟窗位置(物理像素);None = 没记过
    pub pos: Option<(i64, i64)>,
    pub growth: Growth,
    /// 邻居名 → 上次去它家串门的时刻(毫秒);每对邻居 30 分钟一次
    pub lan_visits: HashMap<String, i64>,
    /// 开发测试:把时刻钉在某个小时
    pub hour_override: Option<u8>,
    /// 老版本的 localStorage 已经搬过来过了
    pub migrated_v2: bool,
}

impl Default for State {
    fn default() -> State {
        State {
            ui: Ui::default(),
            weather: WeatherCfg::default(),
            pos: None,
            growth: Growth::default(),
            lan_visits: HashMap::new(),
            hour_override: None,
            migrated_v2: false,
        }
    }
}

impl State {
    /// 把脏数据钳回合法范围(NaN / 越界 / 不认识的主题名回默认)。存储值也是外部数据。
    pub fn sanitize(&mut self) {
        let ui = &mut self.ui;
        ui.activity = num(ui.activity, 0.5, 0.0, 1.0);
        ui.speed = num(ui.speed, 1.0, 0.5, 1.5);
        if !THEMES.contains(&ui.theme.as_str()) {
            ui.theme = "flat".into();
        }
        let w = &mut self.weather;
        if w.provider != "qweather" {
            w.provider = "open-meteo".into();
        }
        w.city = w.city.trim().to_string();
        if w.city.is_empty() {
            w.city = "北京".into();
        }
        w.key = w.key.chars().filter(|c| !c.is_whitespace()).collect();
        w.host = w.host.trim().to_string();
        if w.host.is_empty() {
            w.host = "devapi.qweather.com".into();
        }
        let g = &mut self.growth;
        g.intimacy = g.intimacy.clamp(0, 100);
        g.hatch_count = g.hatch_count.max(0);
        g.day_gain = g.day_gain.max(0);
        if let Some(h) = self.hour_override {
            if h > 23 {
                self.hour_override = None;
            }
        }
    }
}

fn num(v: f64, def: f64, lo: f64, hi: f64) -> f64 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        def
    }
}

// ───────── 读 / 写 ─────────

/// 从文件文本读状态;解析不了按全新安装处理(不 panic、不丢老键)
pub fn load(text: &str) -> (State, serde_json::Value) {
    let mut root: serde_json::Value = serde_json::from_str(text).unwrap_or_else(|_| serde_json::json!({}));
    if !root.is_object() {
        root = serde_json::json!({});
    }
    let mut state: State = root
        .get("state")
        .and_then(|s| serde_json::from_value::<State>(s.clone()).ok())
        .unwrap_or_default();
    state.sanitize();
    (state, root)
}

/// 写回:只动 `state` 一个键,其余键(老版本的扁平字符串键)原样留着
pub fn save(root: &serde_json::Value, state: &State) -> String {
    let mut root = root.clone();
    if let Some(obj) = root.as_object_mut() {
        obj.insert("state".into(), serde_json::to_value(state).unwrap_or(serde_json::Value::Null));
    }
    serde_json::to_string_pretty(&root).unwrap_or_else(|_| "{}".into())
}

/// 老键读写(语言、局域网配置、首启标记……老格式是"值一律存字符串")
pub fn legacy_str(root: &serde_json::Value, key: &str) -> Option<String> {
    root.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

pub fn legacy_set(root: &mut serde_json::Value, key: &str, val: &str) {
    if let Some(obj) = root.as_object_mut() {
        obj.insert(key.to_string(), serde_json::json!(val));
    }
}

// ───────── 从老版本的 localStorage 迁移 ─────────

/// 把主窗 localStorage 的全量内容搬进状态。只搬一次(`migrated_v2` 落账),返回是否有改动。
/// 缺的键保持默认;老版本存的数值一律按老代码的防御口径钳过。
pub fn migrate_from_local_storage(state: &mut State, dump: &serde_json::Map<String, serde_json::Value>) -> bool {
    if state.migrated_v2 {
        return false;
    }
    state.migrated_v2 = true;
    let s = |k: &str| dump.get(k).and_then(|v| v.as_str());
    if let Some(v) = s("kf_activity").and_then(|v| v.parse::<f64>().ok()) {
        state.ui.activity = num(v, 0.5, 0.0, 1.0);
    }
    if let Some(v) = s("kf_speed").and_then(|v| v.parse::<f64>().ok()) {
        state.ui.speed = num(v, 1.0, 0.5, 1.5);
    }
    if let Some(t) = s("kf_theme") {
        state.ui.theme = t.to_string();
    }
    state.ui.sound = s("kf_sound") != Some("0");
    state.ui.peck = s("kf_peck") != Some("0");
    state.ui.lan_duet = s("kf_lan_duet") != Some("0");
    let w = &mut state.weather;
    w.on = s("kf_weather_on") == Some("1");
    if let Some(c) = s("kf_weather_city") {
        w.city = c.trim().to_string();
    }
    w.provider = if s("kf_weather_provider") == Some("qweather") { "qweather".into() } else { "open-meteo".into() };
    if let Some(k) = s("kf_weather_key") {
        w.key = k.to_string();
    }
    if let Some(h) = s("kf_weather_host") {
        w.host = if h.is_empty() { "devapi.qweather.com".into() } else { h.to_string() };
    }
    if let (Some(x), Some(y)) = (s("kf_x").and_then(|v| v.parse::<i64>().ok()), s("kf_y").and_then(|v| v.parse::<i64>().ok())) {
        state.pos = Some((x, y));
    }
    let n = |k: &str| s(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
    let g = &mut state.growth;
    g.intimacy = n("kf_intimacy").map(|v| v.trunc() as i64).unwrap_or(0).clamp(0, 100);
    g.hatch_count = match n("kf_hatchcount") {
        Some(v) if v >= 0.0 => v.trunc() as i64,
        _ if s("kf_hatched") == Some("1") => 1,   // 更老的一次性标志
        _ => 0,
    };
    g.last_feed_ms = n("kf_lastfeed").map(|v| v as i64);
    g.last_pet_ms = n("kf_lastpet").map(|v| v as i64);
    g.day = s("kf_daystamp").and_then(|d| day_number_from_stamp(d)).unwrap_or(0);
    g.day_gain = n("kf_daygain").filter(|v| *v > 0.0).map(|v| v.trunc() as i64).unwrap_or(0);
    for (k, v) in dump {
        if let Some(name) = k.strip_prefix("kf_lan_visit_") {
            if let Some(ms) = v.as_str().and_then(|x| x.parse::<i64>().ok()).filter(|ms| *ms > 0) {
                state.lan_visits.insert(name.to_string(), ms);
            }
        }
    }
    if let Some(h) = s("kf_hour_override").and_then(|v| v.parse::<u8>().ok()).filter(|h| *h <= 23) {
        state.hour_override = Some(h);
    }
    state.sanitize();
    true
}

/// "YYYY-MM-DD" → 本地日期序号(公历,按日历算不按 86400 秒算;解析不了返回 None)
pub fn day_number_from_stamp(stamp: &str) -> Option<i64> {
    let mut it = stamp.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

/// 公历日期 → 自 1970-01-01 起的天数 Howard Hinnant 的算法
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(pairs: &[(&str, &str)]) -> serde_json::Map<String, serde_json::Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect()
    }

    #[test]
    fn round_trip_keeps_legacy_keys_and_state() {
        let old = r#"{"lang":"zh","lan_cfg":"{\"on\":true}","autostart_init":"1"}"#;
        let (mut st, root) = load(old);
        assert!(!st.migrated_v2 && st.ui.activity == 0.5);
        st.ui.theme = "ink".into();
        st.pos = Some((1730, 906));
        st.lan_visits.insert("翠鸟-A001".into(), 1_700_000_000_000);
        let text = save(&root, &st);
        let (back, root2) = load(&text);
        assert_eq!(back, st);
        assert_eq!(legacy_str(&root2, "lang").as_deref(), Some("zh"));
        assert_eq!(legacy_str(&root2, "lan_cfg").as_deref(), Some(r#"{"on":true}"#));
    }

    #[test]
    fn broken_file_starts_fresh_without_panicking() {
        let (st, root) = load("not json at all");
        assert_eq!(st, State::default());
        assert!(root.is_object());
        let (st, _) = load("[1,2,3]");
        assert_eq!(st, State::default());
        let (_, _) = load("");
    }

    #[test]
    fn dirty_values_are_clamped() {
        let (_, root) = load("");
        let mut st = State::default();
        st.ui.activity = f64::NAN;
        st.ui.speed = 9.0;
        st.ui.theme = "hacker".into();
        st.weather.city = "  ".into();
        st.weather.provider = "nope".into();
        st.weather.key = "ab cd\n".into();
        st.weather.host = "".into();
        st.growth.intimacy = 999;
        st.growth.hatch_count = -3;
        st.growth.day_gain = -1;
        st.hour_override = Some(99);
        st.sanitize();
        assert_eq!(st.ui.activity, 0.5);
        assert_eq!(st.ui.speed, 1.5);
        assert_eq!(st.ui.theme, "flat");
        assert_eq!(st.weather.city, "北京");
        assert_eq!(st.weather.provider, "open-meteo");
        assert_eq!(st.weather.key, "abcd");
        assert_eq!(st.weather.host, "devapi.qweather.com");
        assert_eq!((st.growth.intimacy, st.growth.hatch_count, st.growth.day_gain), (100, 0, 0));
        assert_eq!(st.hour_override, None);
        let _ = root;
    }

    #[test]
    fn migration_moves_every_legacy_key_once() {
        let d = dump(&[
            ("kf_activity", "0.8"), ("kf_speed", "1.25"), ("kf_theme", "pixel"), ("kf_sound", "0"), ("kf_peck", "0"),
            ("kf_lan_duet", "0"), ("kf_weather_on", "1"), ("kf_weather_city", "顺义"), ("kf_weather_provider", "qweather"),
            ("kf_weather_key", "ab c"), ("kf_weather_host", "devapi.qweather.com"), ("kf_x", "1730"), ("kf_y", "906"),
            ("kf_intimacy", "63.7"), ("kf_hatchcount", "2"), ("kf_lastfeed", "1700000000000"), ("kf_lastpet", "1700000500000"),
            ("kf_daystamp", "2026-12-24"), ("kf_daygain", "12"), ("kf_lan_visit_翠鸟-A001", "1700000000000"),
            ("kf_hour_override", "3"),
        ]);
        let mut st = State::default();
        assert!(migrate_from_local_storage(&mut st, &d));
        assert_eq!(st.ui, Ui { theme: "pixel".into(), activity: 0.8, speed: 1.25, sound: false, peck: false, lan_duet: false });
        assert_eq!(st.weather, WeatherCfg { on: true, city: "顺义".into(), provider: "qweather".into(), key: "abc".into(),
                                            host: "devapi.qweather.com".into() });
        assert_eq!(st.pos, Some((1730, 906)));
        assert_eq!(st.growth, Growth { intimacy: 63, hatch_count: 2, last_feed_ms: Some(1_700_000_000_000),
                                       last_pet_ms: Some(1_700_000_500_000), day: 20_811, day_gain: 12 });
        assert_eq!(st.lan_visits.get("翠鸟-A001"), Some(&1_700_000_000_000));
        assert_eq!(st.hour_override, Some(3));
        // 只搬一次:第二次调用不改动、返回 false
        st.ui.activity = 0.1;
        assert!(!migrate_from_local_storage(&mut st, &d));
        assert_eq!(st.ui.activity, 0.1);
    }

    #[test]
    fn migration_tolerates_junk_and_the_oldest_hatch_flag() {
        let d = dump(&[
            ("kf_activity", "NaN"), ("kf_speed", "abc"), ("kf_theme", ""), ("kf_intimacy", "-5"), ("kf_hatched", "1"),
            ("kf_daystamp", "garbage"), ("kf_daygain", "0"), ("kf_x", "1"), ("kf_lan_visit_x", "0"), ("kf_hour_override", "77"),
        ]);
        let mut st = State::default();
        assert!(migrate_from_local_storage(&mut st, &d));
        assert_eq!(st.ui.activity, 0.5);
        assert_eq!(st.ui.speed, 1.0);
        assert_eq!(st.ui.theme, "flat");
        assert_eq!((st.growth.intimacy, st.growth.hatch_count, st.growth.day, st.growth.day_gain), (0, 1, 0, 0));
        assert_eq!(st.pos, None, "只有 x 没有 y 不算记过位置");
        assert!(st.lan_visits.is_empty());
        assert_eq!(st.hour_override, None);
    }

    #[test]
    fn civil_days_match_calendar() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 24), 20_811);
        assert_eq!(days_from_civil(2024, 2, 29), 19_782, "闰日");
        assert_eq!(days_from_civil(2024, 3, 1), 19_783);
        assert_eq!(days_from_civil(2000, 3, 1) - days_from_civil(2000, 2, 28), 2, "2000 是闰年");
        assert_eq!(days_from_civil(1900, 3, 1) - days_from_civil(1900, 2, 28), 1, "1900 不是闰年");
        assert_eq!(day_number_from_stamp("2026-12-24"), Some(20_811));
        assert_eq!(day_number_from_stamp("2026-13-01"), None);
        assert_eq!(day_number_from_stamp("abc"), None);
    }
}
