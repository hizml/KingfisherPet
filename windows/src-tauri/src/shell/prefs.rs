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

pub const DEFAULT_THEME: &str = "fluff";
pub const THEMES: [&str; 1] = [DEFAULT_THEME];

/// 用户设置(与设置窗、托盘菜单一一对应)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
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
        Ui { theme: DEFAULT_THEME.into(), activity: 0.5, speed: 1.0, sound: true, peck: true, lan_duet: true }
    }
}

/// 天气联动配置(默认关 = 明示纪律:开启才发第一个请求)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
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
#[serde(default)]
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
    /// First local day of each milestone. No screenshots, peer IDs or window data.
    pub album: HashMap<String,i64>,
    /// 邻居名 → 上次去它家串门的时刻(毫秒);每对邻居 30 分钟一次
    pub lan_visits: HashMap<String, i64>,
    /// 开发测试:把时刻钉在某个小时
    pub hour_override: Option<u8>,
    /// 老版本的 localStorage 已经搬过来过了
    pub migrated_v2: bool,
    /// 独立于旧存储迁移。1.x 的 JSON 缺这个键时按 false 读，首次保存后即为 true。
    #[serde(default)]
    pub has_seen_fluff: bool,
    pub previous_theme: Option<String>,
}

impl Default for State {
    fn default() -> State {
        State {
            ui: Ui::default(),
            weather: WeatherCfg::default(),
            pos: None,
            growth: Growth::default(),
            album: HashMap::new(),
            lan_visits: HashMap::new(),
            hour_override: None,
            migrated_v2: false,
            has_seen_fluff: true,
            previous_theme: None,
        }
    }
}

impl State {
    pub fn remember(&mut self, key:&str, day:i64) {
        if matches!(key, "fish"|"visit"|"hatch"|"sing"|"forage") && (1..=2_932_896).contains(&day) {
            self.album.entry(key.to_owned()).or_insert(day);
        }
    }

    /// 把脏数据钳回合法范围(NaN / 越界 / 不认识的主题名回默认)。存储值也是外部数据。
    pub fn sanitize(&mut self) {
        self.album.retain(|k,d| matches!(k.as_str(),"fish"|"visit"|"hatch"|"sing"|"forage") && (1..=2_932_896).contains(d));
        let ui = &mut self.ui;
        ui.activity = num(ui.activity, 0.5, 0.0, 1.0);
        ui.speed = num(ui.speed, 1.0, 0.5, 1.5);
        if !THEMES.contains(&ui.theme.as_str()) {
            // 仅保留历史标识给旧版本回读，不允许从配置拼出任何文件路径。
            if !ui.theme.is_empty() && ui.theme.len() <= 32 && ui.theme.bytes().all(|b| b.is_ascii_lowercase()) {
                self.previous_theme = Some(ui.theme.clone());
            }
            ui.theme = DEFAULT_THEME.into();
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
        .and_then(|s| serde_json::from_value::<State>(s.clone()).ok().or_else(|| salvage(s)))
        .unwrap_or_default();
    state.sanitize();
    state.has_seen_fluff = true;
    (state, root)
}

// Older builds can have a single malformed UI field. Recover fields independently
// only on parse failure. Never let that reset a valid growth history.
fn salvage(input: &serde_json::Value) -> Option<State> {
    use serde_json::{json, Value};
    let mut valid = json!({});
    for (key, value) in input.as_object()? {
        if matches!(key.as_str(), "ui" | "weather" | "growth" | "lan_visits" | "album") {
            if let Some(fields) = value.as_object() {
                valid[key] = json!({});
                for (field, item) in fields {
                    if serde_json::from_value::<State>(json!({(key):{(field):item}})).is_ok() {
                        valid[key][field] = item.clone();
                    }
                }
            }
        } else if serde_json::from_value::<State>(json!({(key):value})).is_ok() {
            valid[key] = Value::clone(value);
        }
    }
    serde_json::from_value(valid).ok()
}

// Keep unknown keys from newer versions. Maps of peers and milestones are replaced,
// never merged, so deleting entries cannot resurrect them on the next launch.
pub fn save(root: &serde_json::Value, state: &State) -> String {
    let mut root = root.clone();
    if let Some(obj) = root.as_object_mut() {
        let mut next = serde_json::to_value(state).unwrap_or_default();
        if let Some(old) = obj.get("state").and_then(|v|v.as_object()) {
            for (key,value) in old {
                if next.get(key).is_none() { next[key]=value.clone(); }
                else if matches!(key.as_str(),"ui"|"weather"|"growth") {
                    if let Some(fields)=value.as_object() {
                        for (k,v) in fields {
                            if next[key].get(k).is_none() { next[key][k]=v.clone(); }
                        }
                    }
                }
            }
        }
        obj.insert("state".into(), next);
    }
    serde_json::to_string_pretty(&root).unwrap_or_else(|_| "{}".into())
}

/// 老键读写(语言、局域网配置、首启标记……老格式是"值一律存字符串")
#[cfg(test)]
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
    if let Some(t) = s("kf_theme").filter(|t| !t.is_empty() && t.len() <= 32 && t.bytes().all(|c| c.is_ascii_lowercase()) && *t != DEFAULT_THEME) {
        // 直接从 1.x WebView 升级也先展示小毛团，保留原主题名，不覆盖二代里的手动选择。
        state.previous_theme.get_or_insert_with(|| t.to_string());
    }
    if let Some(v) = s("kf_sound") { state.ui.sound = v != "0"; }
    if let Some(v) = s("kf_peck") { state.ui.peck = v != "0"; }
    if let Some(v) = s("kf_lan_duet") { state.ui.lan_duet = v != "0"; }
    let w = &mut state.weather;
    if let Some(v) = s("kf_weather_on") { w.on = v == "1"; }
    if let Some(c) = s("kf_weather_city") {
        w.city = c.trim().to_string();
    }
    if let Some(v) = s("kf_weather_provider") { w.provider = v.to_string(); }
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
    if let Some(v) = n("kf_intimacy") { g.intimacy = v.trunc() as i64; }
    g.hatch_count = match n("kf_hatchcount") {
        Some(v) if v >= 0.0 => v.trunc() as i64,
        _ if s("kf_hatched") == Some("1") => g.hatch_count.max(1),   // 更老的一次性标志
        _ => g.hatch_count,
    };
    if let Some(v) = n("kf_lastfeed") { g.last_feed_ms = Some(v as i64); }
    if let Some(v) = n("kf_lastpet") { g.last_pet_ms = Some(v as i64); }
    if let Some(day) = s("kf_daystamp").and_then(day_number_from_stamp) { g.day = day; }
    if let Some(v) = n("kf_daygain") { g.day_gain = v.trunc() as i64; }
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
        st.ui.theme = DEFAULT_THEME.into();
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
    fn fluff_is_the_default_and_the_one_time_upgrade_only_changes_theme() {
        let (fresh, _) = load("");
        assert_eq!(fresh.ui.theme, "fluff");
        assert!(fresh.previous_theme.is_none());
        let old = r#"{
            "lang":"en", "lan_cfg":"private",
            "state":{"migrated_v2":true, "ui":{"theme":"watercolor","sound":false,"speed":1.4},
              "weather":{"provider":"qweather","city":"顺义","on":true}, "pos":[987,654],
              "growth":{"intimacy":80,"hatch_count":3,"last_feed_ms":1700000000000,"day_gain":12},
              "lan_visits":{"friend":1700000000000}}
        }"#;
        let (mut st, root) = load(old);
        assert_eq!(st.ui.theme, "fluff");
        assert!(st.has_seen_fluff && st.migrated_v2 && !st.ui.sound && st.weather.on);
        assert_eq!(st.previous_theme.as_deref(), Some("watercolor"));
        assert_eq!(st.ui.speed, 1.4);
        assert_eq!(st.pos, Some((987, 654)));
        assert_eq!(st.lan_visits.get("friend"), Some(&1_700_000_000_000));
        assert_eq!((st.growth.intimacy, st.growth.hatch_count, st.growth.day_gain), (80, 3, 12));
        assert_eq!(st.growth.last_feed_ms, Some(1_700_000_000_000));
        assert_eq!(st.weather.provider, "qweather");
        assert_eq!(st.weather.city, "顺义");
        for theme in THEMES {
            st.ui.theme = theme.into();
            let (mut back, saved) = load(&save(&root, &st));
            assert!(!migrate_from_local_storage(&mut back, &dump(&[("kf_theme", "flat"), ("kf_intimacy", "1")])));
            assert_eq!(back, st, "重启后保留手动选择 {theme}");
            assert_eq!(saved["lang"], "en");
            assert_eq!(saved["lan_cfg"], "private");
        }
    }

    #[test]
    fn partial_local_storage_does_not_reset_the_existing_bird_or_settings() {
        let (mut st, root) = load(r#"{"state":{"ui":{"sound":false,"peck":false,"lan_duet":false},
            "weather":{"on":true,"provider":"qweather"},
            "growth":{"intimacy":75,"hatch_count":4,"last_pet_ms":1700000000000,"day":20811,"day_gain":13}}}"#);
        let old = st.clone();
        assert!(migrate_from_local_storage(&mut st, &dump(&[("kf_theme", "ink")])));
        assert_eq!(st.growth, old.growth);
        assert_eq!(st.ui, old.ui);
        assert_eq!(st.weather, old.weather);
        assert_eq!(st.previous_theme.as_deref(), Some("ink"));
        st.ui.theme = "ink".into();
        let back = load(&save(&root, &st)).0;
        assert_eq!(back.ui.theme, DEFAULT_THEME);
        assert_eq!(back.growth, st.growth);
        assert_eq!(back.ui.sound, st.ui.sound);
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
        assert_eq!(st.ui.theme, "fluff");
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
        assert_eq!(st.ui, Ui { theme: "fluff".into(), activity: 0.8, speed: 1.25, sound: false, peck: false, lan_duet: false });
        assert_eq!(st.previous_theme.as_deref(), Some("pixel"));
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
        assert_eq!(st.ui.theme, "fluff");
        assert_eq!((st.growth.intimacy, st.growth.hatch_count, st.growth.day, st.growth.day_gain), (0, 1, 0, 0));
        assert_eq!(st.pos, None, "只有 x 没有 y 不算记过位置");
        assert!(st.lan_visits.is_empty());
        assert_eq!(st.hour_override, None);
    }

    #[test]
    fn growth_of_an_old_bird_migrates_as_is_and_only_once() {
        let d = dump(&[
            ("kf_intimacy", "80"), ("kf_hatchcount", "3"), ("kf_lastfeed", "1700000000000"), ("kf_lastpet", "1700000500000"),
            ("kf_daystamp", "2026-12-24"), ("kf_daygain", "12"),
        ]);
        let mut st = State::default();
        assert!(migrate_from_local_storage(&mut st, &d));
        assert_eq!(st.growth, Growth { intimacy: 80, hatch_count: 3, last_feed_ms: Some(1_700_000_000_000),
                                       last_pet_ms: Some(1_700_000_500_000), day: 20_811, day_gain: 12 });
        // 迁完之后鸟被点了一下;页面重载再交一次同样的 localStorage:不改动、返回 false
        // (调用方据此不碰壳——再灌一次就把那一下点没了)
        st.growth.intimacy = 81;
        st.growth.day_gain = 13;
        assert!(!migrate_from_local_storage(&mut st, &d));
        assert_eq!((st.growth.intimacy, st.growth.hatch_count, st.growth.day_gain), (81, 3, 13));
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

#[test]
fn one_bad_field_does_not_reset_the_bird_or_destroy_newer_fields() {
    let (s, root) = load(r#"{"lang":"en","state":{"future":42,"ui":{"speed":"?","sound":false,"future":3},"growth":{"intimacy":81,"hatch_count":2},"migrated_v2":true}}"#);
    assert_eq!(s.growth.intimacy,81);
    assert!(!s.ui.sound && s.migrated_v2);
    assert_eq!(s.ui.speed,1.);
    let (_, back) = load(&save(&root,&s));
    assert_eq!(back["state"]["future"],42);
    assert_eq!(back["state"]["ui"]["future"],3);
}

#[test]
fn memories_are_local_firsts_and_do_not_store_names() {
    let (mut s,root)=load("{}");
    s.remember("visit",21_000);
    s.remember("visit",21_001);
    s.remember("some neighbour",21_003);
    s.remember("fish",21_004);
    let (s,_)=load(&save(&root,&s));
    assert_eq!(s.album.len(),2);
    assert_eq!(s.album["visit"],21_000);
    assert_eq!(s.album["fish"],21_004);
}
