//! 天气联动服务:抓两个数据源的原始报文 → 归一化(在 kf-core)→ 交给脑 → 托盘状态行。
//!
//! 纪律不变(v1.5.0 B):默认关,开启才发第一个请求;失败 / 断网 / Key 无效一律**静默降级**——
//! 不弹窗、不轰炸重试,状态只标在设置窗与托盘(状态可见)。成功 30 分钟刷一次,失败 5 分钟自愈。
//!
//! 逻辑部分是纯的:抓取走一个可替换的函数(`fetch`),测试喂现成的报文;真正联网的抓取器在文件末尾。

use kf_core::weather::{main_from_open_meteo, main_from_qweather, qw_is_new_api, temp_flags, WeatherKind};

use super::prefs;
use std::io::Read;

fn numeric(value: &serde_json::Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok()).filter(|x| x.is_finite())
}

fn integer(value: &serde_json::Value) -> Option<i64> {
    let n = numeric(value)?;
    (n.fract() == 0.0 && n >= i32::MIN as f64 && n <= i32::MAX as f64).then_some(n as i64)
}

/// 归一化后的当前天气
#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub main: WeatherKind,
    pub hot: bool,
    pub cold: bool,
    pub temp_c: Option<f64>,
    /// 排障用的原始摘要(日志 / 设置窗)
    pub raw: String,
}

/// 生效中的预警(和风源专属)
#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub id: String,
    pub type_name: String,
    pub level: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// 没开
    Off,
    Ok,
    /// 查询失败:静默降级,不干预行为
    Unavailable,
}

/// 一次抓取:URL + 请求头 → 解析好的 JSON(None = 网络失败或非 2xx,抓取器自己记日志)
pub type Fetcher<'a> = dyn FnMut(&str, &[(&str, &str)]) -> Option<serde_json::Value> + 'a;

/// 给脑的快照(和 Mac 的 `WeatherSnap` 同构)
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub now: Now,
    pub alerts: Vec<Alert>,
}

pub struct Weather {
    pub status: Status,
    pub now: Option<Now>,
    pub alerts: Vec<Alert>,
    /// 城市解析缓存(键 = 源 + 城市):城市不变不重查,省掉三分之一的和风请求量
    city_geo: Option<(String, String, f64, f64)>,
}

impl Default for Weather {
    fn default() -> Weather {
        Weather { status: Status::Off, now: None, alerts: Vec::new(), city_geo: None }
    }
}

impl Weather {
    /// 关掉:清系数、清状态(换源 / 换城市后缓存作废)
    pub fn stop(&mut self) {
        self.status = Status::Off;
        self.now = None;
        self.alerts.clear();
        self.city_geo = None;
    }

    /// 刷新一次。返回有没有可交给脑的快照(None = 关着或不可用)。
    pub fn refresh(&mut self, cfg: &prefs::WeatherCfg, log: &mut dyn FnMut(&str), fetch: &mut Fetcher) -> Option<Snapshot> {
        if !cfg.on {
            self.stop();
            return None;
        }
        let r = if cfg.provider == "qweather" { self.refresh_qweather(cfg, log, fetch) } else { self.refresh_open_meteo(cfg, log, fetch) };
        match r {
            Ok(()) => {
                self.status = Status::Ok;
                let raw = self.now.as_ref().map(|n| n.raw.clone()).unwrap_or_default();
                log(&format!("weather: ok {raw} 预警={}", self.alerts.len()));
                Some(Snapshot { now: self.now.clone()?, alerts: self.alerts.clone() })
            }
            Err(why) => {
                self.now = None;
                self.alerts.clear();
                self.status = Status::Unavailable;
                log(&format!("weather: 降级({why})"));
                None
            }
        }
    }

    /// 下一次刷新隔多久:成功 30 分钟,失败 5 分钟
    pub fn next_interval_ms(&self) -> i64 {
        kf_core::weather::next_interval_ms(self.status == Status::Ok)
    }

    fn refresh_open_meteo(&mut self, cfg: &prefs::WeatherCfg, log: &mut dyn FnMut(&str), fetch: &mut Fetcher) -> Result<(), String> {
        let (lat, lon) = self.locate(cfg, log, fetch)?;
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=weather_code,temperature_2m,wind_speed_10m&windspeed_unit=ms&timezone=auto",
            lat, lon
        );
        let cur = fetch(&url, &[]).ok_or("请求失败")?.get("current").cloned().ok_or("响应缺 current")?;
        let code = cur.get("weather_code").and_then(integer).ok_or("响应缺 weather_code")?;
        let temp = cur.get("temperature_2m").and_then(numeric);
        let wind = cur.get("wind_speed_10m").and_then(numeric).unwrap_or(0.0);
        let main = main_from_open_meteo(code, wind).ok_or_else(|| format!("未知码 {code}"))?;
        let (hot, cold) = temp_flags(temp);
        self.now = Some(Now {
            main,
            hot,
            cold,
            temp_c: temp,
            raw: format!("OM#{code} v{}m/s t{}°", wind.round(), temp.map(|t| format!("{}", t.round())).unwrap_or_else(|| "?".into())),
        });
        self.alerts.clear();
        Ok(())
    }

    fn refresh_qweather(&mut self, cfg: &prefs::WeatherCfg, log: &mut dyn FnMut(&str), fetch: &mut Fetcher) -> Result<(), String> {
        let mut clean = cfg.clone();
        clean.key.retain(|c| !c.is_whitespace());
        let cfg = &mut clean;
        if cfg.key.is_empty() {
            return Err("和风未填 Key".into());
        }
        // Keep the API key on the same provider domains permitted by the
        // settings WebView, including when an old configuration was edited by hand.
        cfg.host = weather_host(&cfg.host.to_ascii_lowercase()).ok_or("和风 Host 不合法")?;
        let (lat, lon) = self.locate(cfg, log, fetch)?;
        let loc = format!("{lon:.2},{lat:.2}");   // 和风 location = 经,纬
        let host = cfg.host.as_str();
        let key = cfg.key.as_str();
        let wobj = qw_get(host, "/v7/weather/now", &loc, key, fetch).ok_or("请求失败")?;
        if wobj.get("code").and_then(integer) != Some(200) {
            return Err("和风天气不可用(code/key)".into());
        }
        let n = wobj.get("now").cloned().unwrap_or_default();
        // 新版 API 把 now.code 换成 icon(同码表)
        let code = n.get("icon").and_then(integer).or_else(|| n.get("code").and_then(integer))
            .ok_or("响应缺 code/icon")?;
        let temp = n.get("temp").and_then(numeric);
        let wind_scale = n.get("windScale").and_then(integer).unwrap_or(0);
        let main = main_from_qweather(code, wind_scale).ok_or_else(|| format!("未知码 {code}"))?;
        let (hot, cold) = match code {
            900 => (true, false),
            901 => (false, true),
            _ => temp_flags(temp),
        };
        // 预警同一周期同查(和风口子专属福利);预警失败不拖垮天气本身
        let mut alerts = Vec::new();
        let mut seen = std::collections::HashSet::new();
        if let Some(aobj) = qw_get(host, "/v7/warning/now", &loc, key, fetch) {
            if aobj.get("code").and_then(integer) == Some(200) {
                if let Some(list) = aobj.get("warning").and_then(|w| w.as_array()) {
                    for w in list {
                        let id = w.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        if id.is_empty() || w.get("status").and_then(|v| v.as_str()) == Some("cancel") || !seen.insert(id) {
                            continue;
                        }
                        alerts.push(Alert {
                            id: id.to_string(),
                            type_name: w.get("typeName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            level: w.get("level").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
                                .or_else(|| w.get("severityColor").and_then(|v| v.as_str())).unwrap_or("").to_string(),
                        });
                    }
                }
            }
        }
        self.now = Some(Now {
            main,
            hot,
            cold,
            temp_c: temp,
            raw: format!("QW#{code} wind{wind_scale} t{}°", temp.map(|t| format!("{}", t.round())).unwrap_or_else(|| "?".into())),
        });
        self.alerts = alerts;
        Ok(())
    }

    /// 城市解析:城市 → 各源 geocoding。城市必填(空 = 北京,不搞 IP 定位)。
    fn locate(&mut self, cfg: &prefs::WeatherCfg, log: &mut dyn FnMut(&str), fetch: &mut Fetcher) -> Result<(f64, f64), String> {
        let city = if cfg.city.trim().is_empty() { "北京" } else { cfg.city.trim() };
        if let Some((p, c, lat, lon)) = &self.city_geo {
            if p == &cfg.provider && c == city {
                return Ok((*lat, *lon));
            }
        }
        let (lat, lon, name, adm) = if cfg.provider == "qweather" {
            let is_new = qw_is_new_api(&cfg.host);
            let host = if is_new { cfg.host.as_str() } else { "geoapi.qweather.com" };
            let path = if is_new { "/geo/v2/city/lookup" } else { "/v2/city/lookup" };
            let obj = qw_get(host, path, city, &cfg.key, fetch).ok_or("请求失败")?;
            let first = obj.get("location").and_then(|l| l.as_array()).and_then(|l| l.first()).cloned().unwrap_or_default();
            let lat = first.get("lat").and_then(|v| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()));
            let lon = first.get("lon").and_then(|v| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()));
            match (lat, lon) {
                (Some(lat), Some(lon)) if lat.is_finite() && lon.is_finite() && obj.get("code").and_then(integer) == Some(200) => {}
                _ => return Err("和风城市查找失败(名字/Key)".into()),
            }
            let name = first.get("name").and_then(|v| v.as_str()).unwrap_or("?").to_string();
            let adm = first.get("adm1").and_then(|v| v.as_str()).unwrap_or("").to_string();
            (lat.unwrap(), lon.unwrap(), name, adm)
        } else {
            let url = format!(
                "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=zh&format=json",
                url_encode(city)
            );
            let obj = fetch(&url, &[]).ok_or("请求失败")?;
            let first = obj.get("results").and_then(|r| r.as_array()).and_then(|r| r.first()).cloned().ok_or("Open-Meteo 城市查找失败(名字?)")?;
            let lat = first.get("latitude").and_then(|v| v.as_f64()).ok_or("Open-Meteo 城市查找失败(名字?)")?;
            let lon = first.get("longitude").and_then(|v| v.as_f64()).ok_or("Open-Meteo 城市查找失败(名字?)")?;
            let name = first.get("name").and_then(|v| v.as_str()).unwrap_or("?").to_string();
            let adm = first.get("adm1").or_else(|| first.get("admin1")).and_then(|v| v.as_str()).unwrap_or("").to_string();
            (lat, lon, name, adm)
        };
        if lat.abs() > 90.0 || lon.abs() > 180.0 { return Err("城市坐标无效".into()); }
        self.city_geo = Some((cfg.provider.clone(), city.to_string(), lat, lon));
        // 重名地名首条可能不符预期(如「朝阳」),解析结果写日志可查
        let place = if !adm.is_empty() && adm != name { format!("{name}({adm})") } else { name };
        log(&format!("weather: 定位 {city} → {place}"));
        Ok((lat, lon))
    }

    /// 托盘状态行(None = 隐藏这一行):预警优先,其次当前天气与温度
    pub fn tray_title(&self, zh: bool) -> Option<String> {
        match self.status {
            Status::Off => None,
            Status::Unavailable => Some(if zh { "🌧 天气源不可用" } else { "🌧 Weather unavailable" }.into()),
            Status::Ok => {
                let now = self.now.as_ref()?;
                let top = self.alerts.iter().max_by_key(|a| alert_rank(&a.level));
                if let Some(top) = top {
                    // level 自带「色」("黄色"),直接拼会成「黄色色预警」——按等级重建
                    let rk = alert_rank(&top.level);
                    let suffix = if rk > 0 { format!("{}预警", RANK_NAME[rk as usize]) } else { top.level.clone() };
                    return Some(if zh { format!("⚠️ {}{} · 鸟躲起来了", top.type_name, suffix) } else { format!("⚠️ {} {} · hiding", top.type_name, suffix) });
                }
                let name = if zh { zh_name(now.main) } else { en_name(now.main) };
                Some(match now.temp_c {
                    Some(t) => format!("{} {name} · {}°", now.main.emoji(), t.round()),
                    None => format!("{} {name}", now.main.emoji()),
                })
            }
        }
    }
}

use kf_core::weather::qweather_host as weather_host;

/// 和风请求:新版专属 Host(*.qweatherapi.com)走 `X-QW-Api-Key` 请求头 + /geo/v2;老版走 `?key=` + /v2
fn qw_get(host: &str, path: &str, loc: &str, key: &str, fetch: &mut Fetcher) -> Option<serde_json::Value> {
    let clean = weather_host(host)?;
    let host = clean.as_str();
    let base = format!("https://{host}{path}?location={}", url_encode(loc));
    if qw_is_new_api(host) {
        fetch(&base, &[("X-QW-Api-Key", key)])
    } else {
        fetch(&format!("{base}&key={}", url_encode(key)), &[])
    }
}

const RANK_NAME: [&str; 6] = ["", "白色", "蓝色", "黄色", "橙色", "红色"];

fn alert_rank(level: &str) -> u8 {
    match level.to_ascii_lowercase().as_str() {
        "red" => return 5, "orange" => return 4, "yellow" => return 3,
        "blue" => return 2, "white" => return 1, _ => {}
    }
    if level.contains('红') {
        5
    } else if level.contains('橙') {
        4
    } else if level.contains('黄') {
        3
    } else if level.contains('蓝') {
        2
    } else if level.contains('白') {
        1
    } else {
        0
    }
}

fn zh_name(k: WeatherKind) -> &'static str {
    match k {
        WeatherKind::Sunny => "晴",
        WeatherKind::Overcast => "阴",
        WeatherKind::RainLight => "小雨",
        WeatherKind::RainHeavy => "大雨",
        WeatherKind::Thunder => "雷暴",
        WeatherKind::SnowLight => "小雪",
        WeatherKind::SnowHeavy => "大雪",
        WeatherKind::Fog => "雾",
        WeatherKind::Wind => "大风",
        WeatherKind::Hot => "炎热",
        WeatherKind::Cold => "寒冷",
    }
}

fn en_name(k: WeatherKind) -> &'static str {
    match k {
        WeatherKind::Sunny => "Sunny",
        WeatherKind::Overcast => "Overcast",
        WeatherKind::RainLight => "Light rain",
        WeatherKind::RainHeavy => "Heavy rain",
        WeatherKind::Thunder => "Thunderstorm",
        WeatherKind::SnowLight => "Light snow",
        WeatherKind::SnowHeavy => "Heavy snow",
        WeatherKind::Fog => "Fog",
        WeatherKind::Wind => "Windy",
        WeatherKind::Hot => "Hot",
        WeatherKind::Cold => "Cold",
    }
}

/// 百分号编码(UTF-8;字母数字与 `-_.~` 保留)。城市名是中文,必须编
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ───────── 真正联网的抓取器 ─────────

const MAX_WEATHER_BYTES: usize = 1024 * 1024;

fn bounded_body(body: impl Read) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    body.take(MAX_WEATHER_BYTES as u64 + 1).read_to_end(&mut data).ok()?;
    (data.len() <= MAX_WEATHER_BYTES).then_some(data)
}

// QWeather sends gzip even if the client has no automatic decompressor.
// Inspect the bytes rather than trusting proxy-rewritten Content-Encoding.
fn weather_json(body: impl Read) -> Option<serde_json::Value> {
    let mut data = bounded_body(body)?;
    if data.starts_with(&[0x1f, 0x8b]) {
        data = bounded_body(flate2::read::GzDecoder::new(&data[..]))?;
    }
    serde_json::from_slice(&data).ok()
}

/// 联网抓取:15 秒超时;非 2xx / 网络失败 / 解析失败都记一行日志并返回 None。
/// 走系统代理设置(reqwest 的 `system-proxy`:读注册表里的静态代理;自动配置脚本 PAC 不在覆盖范围内——
/// 查更新因此留了"页面网络栈兜底"那条路,见 `lib.rs` 的 `update_check`)。
pub fn http_get_json<'a>(
    client: &'a reqwest::blocking::Client,
    log: &'a dyn Fn(&str),
) -> impl FnMut(&str, &[(&str, &str)]) -> Option<serde_json::Value> + 'a {
    move |url: &str, headers: &[(&str, &str)]| {
        // 和风旧版的 Key 在查询串里。只取主机名，解析失败也不能回退到原始 URL。
        let endpoint = reqwest::Url::parse(url).ok();
        let host = endpoint.as_ref().and_then(|u| u.host_str()).unwrap_or("unknown");
        let mut req = client.get(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        match req.send() {
            Ok(r) if !r.status().is_success() => {
                log(&format!("weather: HTTP {} {host}", r.status().as_u16()));
                None
            }
            Ok(r) => weather_json(r).or_else(|| {
                log(&format!("weather: 响应无效或过大 {host}"));
                None
            }),
            Err(e) => {
                // reqwest 的错误文本可能附带完整 URL，诊断日志只记录固定类别。
                let reason = if e.is_timeout() {
                    "超时"
                } else if e.is_connect() {
                    "连接失败"
                } else if e.is_builder() {
                    "请求配置错误"
                } else {
                    "网络错误"
                };
                log(&format!("weather: 请求失败 {host} {reason}"));
                None
            }
        }
    }
}

/// 服务用的 HTTP 客户端(进程里建一次)
pub fn http_client() -> Option<reqwest::blocking::Client> {
    // rustls 在没人装过加密提供方时要自己装(ring;与更新插件同款,装过了会返回 Err,忽略即可)
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::blocking::Client::builder()
        // 连接阶段单列一个短超时:连不上(代理没认出来、节点死了)要尽快失败,别把 15 秒整个耗在握手上
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(15))
        .user_agent(concat!("KingfisherPet/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 在抓取器外面再记一笔:每个请求的路径(不含 query)与请求头
    fn recording<'a>(
        mut base: impl FnMut(&str, &[(&str, &str)]) -> Option<serde_json::Value> + 'a,
        heads: &'a mut Vec<(String, Vec<(String, String)>)>,
    ) -> impl FnMut(&str, &[(&str, &str)]) -> Option<serde_json::Value> + 'a {
        move |url: &str, h: &[(&str, &str)]| {
            heads.push((url.split('?').next().unwrap_or("").to_string(), h.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()));
            base(url, h)
        }
    }

    /// 假抓取器:按 URL 前缀给报文,并记下每一个请求过的 URL
    struct FakeFetch {
        routes: Vec<(&'static str, serde_json::Value)>,
        urls: Vec<String>,
    }
    impl FakeFetch {
        fn new(routes: Vec<(&'static str, serde_json::Value)>) -> FakeFetch {
            FakeFetch { routes, urls: Vec::new() }
        }
        fn fetch(&mut self) -> impl FnMut(&str, &[(&str, &str)]) -> Option<serde_json::Value> + '_ {
            move |url: &str, _| {
                self.urls.push(url.to_string());
                self.routes.iter().find(|(p, _)| url.contains(p)).map(|(_, v)| v.clone())
            }
        }
    }

    fn om_routes() -> Vec<(&'static str, serde_json::Value)> {
        vec![
            ("geocoding-api.open-meteo.com", json!({ "results": [ { "latitude": 40.13, "longitude": 116.65, "name": "顺义", "adm1": "北京" } ] })),
            ("api.open-meteo.com", json!({ "current": { "weather_code": 61, "temperature_2m": 12.3, "wind_speed_10m": 2.4 } })),
        ]
    }

    #[test]
    fn open_meteo_happy_path_maps_geocoding_and_weather() {
        let mut ff = FakeFetch::new(om_routes());
        let mut logs = Vec::new();
        let mut w = Weather::default();
        let cfg = prefs::WeatherCfg { on: true, city: "顺义".into(), ..Default::default() };
        let snap = w.refresh(&cfg, &mut |l| logs.push(l.to_string()), &mut ff.fetch()).expect("应当成功");
        assert_eq!(w.status, Status::Ok);
        assert_eq!(snap.now.main, WeatherKind::RainLight);
        assert_eq!((snap.now.hot, snap.now.cold), (false, false));
        assert_eq!(snap.now.temp_c, Some(12.3));
        assert!(snap.alerts.is_empty());
        assert!(w.tray_title(true).unwrap().contains("小雨 · 12°"), "{:?}", w.tray_title(true));
        assert!(w.tray_title(false).unwrap().contains("Light rain · 12°"));
        assert_eq!(w.next_interval_ms(), 30 * 60 * 1000);
        // 请求顺序:先定位,后天气;城市名编了码
        assert!(ff.urls[0].contains("geocoding-api.open-meteo.com/v1/search?name=%E9%A1%BA%E4%B9%89"));
        assert!(ff.urls[1].contains("latitude=40.1300&longitude=116.6500") && ff.urls[1].contains("windspeed_unit=ms"));
        assert!(logs.iter().any(|l| l.contains("定位 顺义 → 顺义(北京)")), "{logs:?}");
        // 城市没变:再刷一次不再查定位
        w.refresh(&cfg, &mut |_| {}, &mut ff.fetch()).unwrap();
        assert_eq!(ff.urls.len(), 3, "{:?}", ff.urls);
        // 换城市才重查
        let cfg2 = prefs::WeatherCfg { city: "北京".into(), ..cfg };
        w.refresh(&cfg2, &mut |_| {}, &mut ff.fetch()).unwrap();
        assert!(ff.urls[3].contains("geocoding-api"), "{:?}", ff.urls);
    }

    #[test]
    fn provider_key_stays_on_expected_hosts() {
        assert_eq!(weather_host("https://devapi.qweather.com").as_deref(),Some("devapi.qweather.com"));
        for host in ["", "invalid.example", "devapi.qweather.com.example", "unused..qweatherapi.com"] {
            let cfg = prefs::WeatherCfg { on:true, key:"example".into(), provider:"qweather".into(), host:host.into(), ..Default::default() };
            let mut weather=Weather::default();
            assert!(weather.refresh(&cfg, &mut |_|{}, &mut |_,_| panic!("must not contact invalid provider")).is_none());
        }
    }

    #[test]
    fn qweather_new_api_uses_header_auth_and_collects_alerts() {
        let ff_routes = vec![
            ("weather/now", json!({ "code": "200", "now": { "icon": "305", "temp": "3.4", "windScale": "2" } })),
            ("warning/now", json!({ "code": "200", "warning": [
                { "id": "A1", "typeName": "大风", "level": "蓝色", "irrelevant": 1 },
                { "id": "A2", "typeName": "暴雪", "level": "橙色" },
                { "typeName": "没 id 的不算" },
            ] })),
            ("city/lookup", json!({ "code": "200", "location": [ { "lat": "39.90", "lon": "116.41", "name": "北京", "adm1": "北京" } ] })),
        ];
        let mut ff = FakeFetch::new(ff_routes);
        let mut w = Weather::default();
        let cfg = prefs::WeatherCfg { on: true, city: "北京".into(), provider: "qweather".into(), key: "abc".into(), host: "abc123.re.qweatherapi.com".into() };
        let mut heads: Vec<(String, Vec<(String, String)>)> = Vec::new();
        {
            let mut fetch = recording(ff.fetch(), &mut heads);
            let snap = w.refresh(&cfg, &mut |_| {}, &mut fetch).expect("应当成功");
            assert_eq!(snap.now.main, WeatherKind::RainLight, "和风 305 按码表归一为小雨");
            assert_eq!(snap.now.temp_c, Some(3.4));
            assert_eq!((snap.now.hot, snap.now.cold), (false, true), "3.4 度 → 寒冷副档");
            assert_eq!(snap.alerts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["A1", "A2"]);
        }
        // 新版 API:全部走请求头鉴权,geo 也走专属 Host
        for (path, h) in &heads {
            assert!(h.contains(&("X-QW-Api-Key".to_string(), "abc".to_string())), "{path} {h:?}");
            assert!(!path.contains("key="), "{path}");
        }
        assert!(heads.iter().any(|(p, _)| p.contains("abc123.re.qweatherapi.com/geo/v2/city/lookup")), "{heads:?}");
        // 预警优先、按最高等级;等级名重建(不出现「橙色色」)
        let title = w.tray_title(true).unwrap();
        assert!(title.contains("暴雪橙色预警 · 鸟躲起来了"), "{title}");
        assert!(!title.contains("色色"));
    }

    #[test]
    fn qweather_old_api_uses_query_key() {
        let routes = vec![
            ("weather/now", json!({ "code": "200", "now": { "code": "100", "temp": "30", "windScale": "1" } })),
            ("warning/now", json!({ "code": "200" })),
            ("city/lookup", json!({ "code": "200", "location": [ { "lat": "39.90", "lon": "116.41" } ] })),
        ];
        let mut ff = FakeFetch::new(routes);
        let mut w = Weather::default();
        let cfg = prefs::WeatherCfg { on: true, city: "北京".into(), provider: "qweather".into(), key: "k1".into(), host: "devapi.qweather.com".into() };
        let snap = w.refresh(&cfg, &mut |_| {}, &mut ff.fetch()).expect("应当成功");
        assert_eq!(snap.now.main, WeatherKind::Sunny);
        assert_eq!((snap.now.hot, snap.now.cold), (false, false), "30 度不到炎热线(32)");
        // 老版:geo 走公共 geoapi,key 在 query 里
        assert!(ff.urls.iter().any(|u| u.starts_with("https://geoapi.qweather.com/v2/city/lookup?location=")), "{:?}", ff.urls);
        assert!(ff.urls.iter().any(|u| u.contains("/v7/weather/now?location=116.41%2C39.90&key=k1")), "{:?}", ff.urls);
        assert!(w.tray_title(true).unwrap().contains("晴 · 30°"));
    }

    #[test]
    fn failures_degrade_silently_and_retry_sooner() {
        let mut w = Weather::default();
        // 没填 Key
        let cfg = prefs::WeatherCfg { on: true, city: "北京".into(), provider: "qweather".into(), key: "".into(), host: "devapi.qweather.com".into() };
        let mut logs = Vec::new();
        let mut ff = FakeFetch::new(vec![]);
        assert!(w.refresh(&cfg, &mut |l| logs.push(l.to_string()), &mut ff.fetch()).is_none());
        assert_eq!(w.status, Status::Unavailable);
        assert!(logs.iter().any(|l| l.contains("未填 Key")));
        assert_eq!(w.next_interval_ms(), 5 * 60 * 1000);
        assert!(w.tray_title(false).unwrap().contains("unavailable"));
        // Key 错(code 非 200)
        let mut ff = FakeFetch::new(vec![
            ("city/lookup", json!({ "code": "200", "location": [ { "lat": "39.90", "lon": "116.41" } ] })),
            ("weather/now", json!({ "code": "401" })),
        ]);
        let cfg = prefs::WeatherCfg { key: "bad".into(), ..cfg };
        assert!(w.refresh(&cfg, &mut |_| {}, &mut ff.fetch()).is_none());
        assert_eq!(w.status, Status::Unavailable);
        assert!(w.now.is_none() && w.alerts.is_empty());
        // 网络全断
        let mut ff = FakeFetch::new(vec![]);
        let cfg = prefs::WeatherCfg { provider: "open-meteo".into(), ..cfg };
        assert!(w.refresh(&cfg, &mut |_| {}, &mut ff.fetch()).is_none());
        // 城市查不到
        let mut ff = FakeFetch::new(vec![("geocoding-api", json!({ "results": [] }))]);
        assert!(w.refresh(&cfg, &mut |_| {}, &mut ff.fetch()).is_none());
    }

    #[test]
    fn missing_key_makes_title_fall_back_to_level_text() {
        let mut w = Weather::default();
        w.status = Status::Ok;
        w.now = Some(Now { main: WeatherKind::Sunny, hot: false, cold: false, temp_c: None, raw: String::new() });
        w.alerts = vec![Alert { id: "x".into(), type_name: "道路结冰".into(), level: "III".into() }];
        assert!(w.tray_title(true).unwrap().contains("⚠️ 道路结冰III · 鸟躲起来了"));
        w.alerts.clear();
        assert!(w.tray_title(true).unwrap().contains("☀️ 晴"));
    }

    #[test]
    fn stop_clears_everything_and_hides_the_tray_line() {
        let mut ff = FakeFetch::new(om_routes());
        let mut w = Weather::default();
        let cfg = prefs::WeatherCfg { on: true, city: "北京".into(), ..Default::default() };
        w.refresh(&cfg, &mut |_| {}, &mut ff.fetch()).unwrap();
        w.stop();
        assert_eq!(w.status, Status::Off);
        assert!(w.now.is_none() && w.city_geo.is_none());
        assert_eq!(w.tray_title(true), None);
    }

    #[test]
    fn url_encode_keeps_unreserved_and_escapes_utf8() {
        assert_eq!(url_encode("beijing-1_2.3~4"), "beijing-1_2.3~4");
        assert_eq!(url_encode("北京"), "%E5%8C%97%E4%BA%AC");
        assert_eq!(url_encode("116.41,39.90"), "116.41%2C39.90");
        assert_eq!(url_encode("a b&c=d"), "a%20b%26c%3Dd");
    }

    #[test]
    fn weather_payload_supports_plain_and_gzip_but_is_bounded() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let raw = br#"{"code":"200"}"#;
        gz.write_all(raw).unwrap();
        let body = gz.finish().unwrap();
        assert_eq!(weather_json(&raw[..]), Some(json!({"code":"200"})));
        assert_eq!(weather_json(&body[..]), weather_json(&raw[..]));
        assert!(weather_json(&body[..body.len()-2]).is_none());
        assert!(weather_json(std::io::repeat(b' ')).is_none());
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&vec![b' '; MAX_WEATHER_BYTES + 1]).unwrap();
        gz.write_all(raw).unwrap();
        assert!(weather_json(&gz.finish().unwrap()[..]).is_none());
    }

    #[test]
    fn disabled_never_calls_fetch_and_invalid_coordinates_are_not_cached() {
        let mut weather = Weather::default();
        assert!(weather.refresh(&Default::default(), &mut |_| {}, &mut |_,_| panic!("off")).is_none());
        let cfg = prefs::WeatherCfg { on:true, city:" ".into(), ..Default::default() };
        let mut ff = FakeFetch::new(vec![("geocoding-api.",json!({"results":[{"latitude":91,"longitude":30}]}))]);
        assert!(weather.refresh(&cfg, &mut |_| {}, &mut ff.fetch()).is_none());
        assert!(weather.city_geo.is_none());
        assert!(ff.urls[0].contains("%E5%8C%97%E4%BA%AC"));
    }

    #[test]
    fn modern_host_normalized_before_geo_and_explicit_extremes_preserved() {
        for code in [900,901] {
            let mut weather = Weather::default();
            let cfg = prefs::WeatherCfg {on:true, key:" abc ".into(), city:"北京".into(), provider:"qweather".into(),host:" HTTPS://Example.RE.QWeatherAPI.com ".into()};
            let mut ff = FakeFetch::new(vec![
                ("city/lookup",json!({"code":200,"location":[{"lat":39.90,"lon":116.41}]})),
                ("weather/now",json!({"code":200,"now":{"code":"","icon":code}})),
                ("warning/now",json!({"code":200,"warning":[{"id":"1","severityColor":"Red"},{"id":"1"},{"id":"2","status":"cancel"}]})),
            ]);
            let mut headers = Vec::new();
            let snap = weather.refresh(&cfg, &mut |_| {}, &mut recording(ff.fetch(), &mut headers)).unwrap();
            assert_eq!((snap.now.hot,snap.now.cold),(code==900,code==901));
            assert_eq!(snap.alerts.len(),1);
            assert_eq!(alert_rank(&snap.alerts[0].level),5);
            assert!(headers.iter().all(|(u,h)|u.starts_with("https://example.re.qweatherapi.com/") && h[0].1=="abc"));
        }
    }
}
