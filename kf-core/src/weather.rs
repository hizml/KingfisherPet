//! 天气归一化与权重映射(纯函数)。抓请求是壳的事,这里只做"原始码 → 档位 → 权重"。
//!
//! 两个数据源:Open-Meteo(默认免 key,WMO 天气码)与和风(用户自填 Key,和风码表)。
//! 都归一到 11 档;主档互斥取最恶劣,温度副档(hot / cold)叠乘。

/// 归一化天气档(11;hot / cold 为温度副档,不作为主档出现)。
///
/// 壳通过 [`WeatherKind::code`] / [`WeatherKind::from_code`] 与本枚举互转(C ABI 只传整数)。
/// **顺序就是协议**:新增档位只能追加在末尾。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Sunny,
    Overcast,
    RainLight,
    RainHeavy,
    Thunder,
    SnowLight,
    SnowHeavy,
    Fog,
    Wind,
    Hot,
    Cold,
}

/// C ABI 里"没有主档"的哨兵值。
pub const WEATHER_NONE: i32 = -1;

const KINDS: [WeatherKind; 11] = [
    WeatherKind::Sunny,
    WeatherKind::Overcast,
    WeatherKind::RainLight,
    WeatherKind::RainHeavy,
    WeatherKind::Thunder,
    WeatherKind::SnowLight,
    WeatherKind::SnowHeavy,
    WeatherKind::Fog,
    WeatherKind::Wind,
    WeatherKind::Hot,
    WeatherKind::Cold,
];

impl WeatherKind {
    pub const ALL: [WeatherKind; 11] = KINDS;

    /// 稳定的整数编码(与声明顺序一致,从 0 起)。
    pub fn code(self) -> i32 {
        KINDS.iter().position(|k| *k == self).map(|i| i as i32).unwrap_or(WEATHER_NONE)
    }

    pub fn from_code(code: i32) -> Option<WeatherKind> {
        if code < 0 {
            return None;
        }
        KINDS.get(code as usize).copied()
    }

    /// 档位名(与各端 sprites / 语言键 `weather.kind.<name>` 同名)。
    pub fn as_str(self) -> &'static str {
        match self {
            WeatherKind::Sunny => "sunny",
            WeatherKind::Overcast => "overcast",
            WeatherKind::RainLight => "rainLight",
            WeatherKind::RainHeavy => "rainHeavy",
            WeatherKind::Thunder => "thunder",
            WeatherKind::SnowLight => "snowLight",
            WeatherKind::SnowHeavy => "snowHeavy",
            WeatherKind::Fog => "fog",
            WeatherKind::Wind => "wind",
            WeatherKind::Hot => "hot",
            WeatherKind::Cold => "cold",
        }
    }

    /// 托盘状态行用的符号(状态符号化纪律:一眼可读是哪种天气)。
    pub fn emoji(self) -> &'static str {
        match self {
            WeatherKind::Sunny => "\u{2600}\u{FE0F}",
            WeatherKind::Overcast => "\u{2601}\u{FE0F}",
            WeatherKind::RainLight => "\u{1F326}\u{FE0F}",
            WeatherKind::RainHeavy => "\u{1F327}\u{FE0F}",
            WeatherKind::Thunder => "\u{26C8}\u{FE0F}",
            WeatherKind::SnowLight => "\u{1F328}\u{FE0F}",
            WeatherKind::SnowHeavy => "\u{2744}\u{FE0F}",
            WeatherKind::Fog => "\u{1F32B}\u{FE0F}",
            WeatherKind::Wind => "\u{1F4A8}",
            WeatherKind::Hot => "\u{1F975}",
            WeatherKind::Cold => "\u{1F976}",
        }
    }
}

/// 恶劣度:thunder > rainHeavy > wind > snowHeavy > rainLight > snowLight > fog > overcast > sunny;
/// 副档不参与主档排序(防御)。
pub fn severity(kind: WeatherKind) -> i32 {
    match kind {
        WeatherKind::Thunder => 9,
        WeatherKind::RainHeavy => 8,
        WeatherKind::Wind => 7,
        WeatherKind::SnowHeavy => 6,
        WeatherKind::RainLight => 5,
        WeatherKind::SnowLight => 4,
        WeatherKind::Fog => 3,
        WeatherKind::Overcast => 2,
        WeatherKind::Sunny => 1,
        WeatherKind::Hot | WeatherKind::Cold => 0,
    }
}

/// 主档互斥取最恶劣。
pub fn merge_main(a: Option<WeatherKind>, b: Option<WeatherKind>) -> Option<WeatherKind> {
    match (a, b) {
        (None, None) => None,
        (Some(x), None) | (None, Some(x)) => Some(x),
        (Some(x), Some(y)) => Some(if severity(x) >= severity(y) { x } else { y }),
    }
}

/// Open-Meteo 的 WMO 码表(官方 weather codes,逐项核对过):
/// 0–2 晴 / 3 阴 / 45,48 雾 / 51,53,56,57,61,80 小雨 / 55,63,65,66,67,81,82 大雨 /
/// 95,96,99 雷暴 / 71,77,85 小雪 / 73,75,86 大雪;未知码 None(静默不干预)。
/// 风速 >10.8 m/s(6 级)→ wind,按恶劣度与码位主档取更凶。
pub fn main_from_open_meteo(code: i64, wind_speed: f64) -> Option<WeatherKind> {
    let by_code = match code {
        0..=2 => Some(WeatherKind::Sunny),
        3 => Some(WeatherKind::Overcast),
        45 | 48 => Some(WeatherKind::Fog),
        51 | 53 | 56 | 57 | 61 | 80 => Some(WeatherKind::RainLight),
        55 | 63 | 65 | 66 | 67 | 81 | 82 => Some(WeatherKind::RainHeavy),
        95 | 96 | 99 => Some(WeatherKind::Thunder),
        71 | 77 | 85 => Some(WeatherKind::SnowLight),
        73 | 75 | 86 => Some(WeatherKind::SnowHeavy),
        _ => None,
    };
    let by_wind = if wind_speed > 10.8 { Some(WeatherKind::Wind) } else { None };
    merge_main(by_code, by_wind)
}

/// 和风码表(v7 官方对照,逐项核对过;302–304 才是雷阵雨,313 是冻雨):
/// 100–103,150–153 晴 / 104 阴 / 500–515 雾霾沙尘(能见度类 → fog)/
/// 300,301,305,306,309,350,351 小雨 / 307,308,310–312,313–318 大雨 / 302,303,304 雷暴 /
/// 400,401,404–408,457 小雪 / 402,403,409,410,456 大雪 /
/// 399 / 499 未知强度雨雪 → 保守归轻档 / 900 热 901 冷(主档归晴 / 阴)。
/// windScale ≥ 6 → wind,取更凶。
pub fn main_from_qweather(code: i64, wind_scale: i64) -> Option<WeatherKind> {
    let by_code = match code {
        100..=103 | 150..=153 => Some(WeatherKind::Sunny),
        104 => Some(WeatherKind::Overcast),
        500..=515 => Some(WeatherKind::Fog),
        300 | 301 | 305 | 306 | 309 | 350 | 351 => Some(WeatherKind::RainLight),
        307 | 308 | 310 | 311 | 312 | 313 | 314..=318 => Some(WeatherKind::RainHeavy),
        302..=304 => Some(WeatherKind::Thunder),
        400 | 401 | 404 | 405 | 406 | 407 | 408 | 457 => Some(WeatherKind::SnowLight),
        402 | 403 | 409 | 410 | 456 => Some(WeatherKind::SnowHeavy),
        399 => Some(WeatherKind::RainLight),
        499 => Some(WeatherKind::SnowLight),
        900 => Some(WeatherKind::Sunny),
        901 => Some(WeatherKind::Overcast),
        _ => None,
    };
    let by_wind = if wind_scale >= 6 { Some(WeatherKind::Wind) } else { None };
    merge_main(by_code, by_wind)
}

/// 温度副档:>32°C 热 / <5°C 冷(双源同规则;没有温度或非有限值一律双 false)。
pub fn temp_flags(temp_c: Option<f64>) -> (bool, bool) {
    match temp_c {
        Some(t) if t.is_finite() => (t > 32.0, t < 5.0),
        _ => (false, false),
    }
}

/// 天气权重系数(全 1 = 不干预)。乘进 think 的动作带,机制与昼夜节律同构。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherFactors {
    pub overall: f64, // 整体活跃(雷暴 ×0.3 → sleep 兜底自然放大)
    pub fly: f64,
    pub fish: f64,
    pub sing: f64,
    pub dart: f64,
    pub watch: f64,
    pub sun: f64,
    pub perch: f64, // 栖窗
    pub walk: f64,
}

impl WeatherFactors {
    pub const NEUTRAL: WeatherFactors = WeatherFactors {
        overall: 1.0,
        fly: 1.0,
        fish: 1.0,
        sing: 1.0,
        dart: 1.0,
        watch: 1.0,
        sun: 1.0,
        perch: 1.0,
        walk: 1.0,
    };
}

/// 主档系数表 + 温度副档叠乘(权重映射为拍板版,见历史计划稿)。
pub fn factors(main: WeatherKind, hot: bool, cold: bool) -> WeatherFactors {
    let mut f = WeatherFactors::NEUTRAL;
    match main {
        WeatherKind::Sunny => {
            f.sun = 1.6;
            f.watch = 1.2;
        }
        WeatherKind::Overcast => {}
        WeatherKind::RainLight => {
            f.fly = 0.7;
            f.fish = 0.7;
            f.dart = 0.7;
            f.perch = 1.3;
        }
        WeatherKind::RainHeavy => {
            f.fly = 0.3;
            f.fish = 0.3;
            f.dart = 0.3;
            f.perch = 1.6;
        }
        WeatherKind::Thunder => {
            // watch 保留(雷惊探头)
            f.overall = 0.3;
            f.fly = 0.0;
            f.fish = 0.0;
            f.dart = 0.0;
        }
        WeatherKind::SnowLight => {
            f.walk = 0.8;
            f.watch = 1.5;
        }
        WeatherKind::SnowHeavy => {
            f.fly = 0.4;
            f.fish = 0.4;
            f.dart = 0.4;
            f.perch = 1.5;
            f.watch = 1.5;
        }
        WeatherKind::Fog => {
            f.fly = 0.5;
            f.watch = 1.5;
        }
        WeatherKind::Wind => {
            f.fly = 0.3;
            f.perch = 1.5;
        }
        // 副档不作主档(防御)
        WeatherKind::Hot | WeatherKind::Cold => {}
    }
    if hot {
        // 热:少晒太阳,戏水降温
        f.sun *= 0.5;
        f.fish *= 1.2;
    }
    if cold {
        // 冷:取暖,少飞
        f.sun *= 1.6;
        f.fly *= 0.8;
    }
    f
}

/// 和风新版 API(2025+,专属 `*.qweatherapi.com`):请求头 `X-QW-Api-Key` 鉴权、geo 走 `/geo/v2`。
/// 老版域名(devapi 等)= query key + `/v2`。裸域不算(必须是子域)。
pub fn qw_is_new_api(host: &str) -> bool {
    host.to_lowercase().ends_with(".qweatherapi.com")
}

/// 和风 Host 清洗:剥误粘的协议前缀 / 空白;清洗后仍非法返回 None(调用方静默降级)。
/// 合法字符 = 字母、数字、`.`、`-`。
pub fn sanitized_host(raw: &str) -> Option<String> {
    let mut h = raw.trim();
    for prefix in ["https://", "http://"] {
        if let Some(rest) = h.strip_prefix(prefix) {
            h = rest;
        }
    }
    h = h.trim();
    if h.is_empty() {
        return None;
    }
    let ok = h.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-');
    if ok {
        Some(h.to_string())
    } else {
        None
    }
}

/// 两端在携带 API Key 发起请求前统一使用这个入口，也适用于从旧配置恢复的域名。
pub fn qweather_host(raw: &str) -> Option<String> {
    let host = sanitized_host(raw)?.to_ascii_lowercase();
    if host.len() > 253 || !host.is_ascii()
        || !(host.ends_with(".qweather.com") || host.ends_with(".qweatherapi.com"))
        || !host.split('.').all(|s| (1..=63).contains(&s.len()) && !s.starts_with('-') && !s.ends_with('-'))
    {
        return None;
    }
    Some(host)
}

/// 天气刷新周期:成功 30 分钟,失败 5 分钟。
///
/// v1.7.13 的提交说明承诺过"失败 5 分钟重试"但从未实现(固定 30 分钟)——用纯函数把这个契约锁死。
pub fn next_interval_ms(succeeded: bool) -> i64 {
    if succeeded {
        30 * 60 * 1000
    } else {
        5 * 60 * 1000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: i32) -> Option<WeatherKind> {
        WeatherKind::from_code(code)
    }

    #[test]
    fn kind_codes_round_trip_in_declaration_order() {
        let names: Vec<&str> = WeatherKind::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(
            names,
            ["sunny", "overcast", "rainLight", "rainHeavy", "thunder",
             "snowLight", "snowHeavy", "fog", "wind", "hot", "cold"]
        );
        for kind in WeatherKind::ALL {
            assert_eq!(k(kind.code()), Some(kind));
        }
        assert_eq!(k(WEATHER_NONE), None);
        assert_eq!(k(11), None);
    }

    #[test]
    fn provider_hosts_are_checked_before_attaching_keys() {
        assert_eq!(qweather_host("  https://TeSt-1.re.QWeatherApi.com  ").as_deref(), Some("test-1.re.qweatherapi.com"));
        assert_eq!(qweather_host("devapi.qweather.com").as_deref(), Some("devapi.qweather.com"));
        for raw in ["", "invalid.example", "qweather.com.example", "-x.qweather.com", "a..qweather.com", "天气.qweather.com", "a.qweather.com/", "a.qweatherapi.com:88"] {
            assert!(qweather_host(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn sanitized_host_tolerates_unicode_letters_like_the_old_mac_impl() {
        // 旧 Mac 实现用 isLetter / isNumber(Unicode 感知);保持同口径
        assert_eq!(sanitized_host("天气.qweather.com").as_deref(), Some("天气.qweather.com"));
        assert_eq!(sanitized_host("a b.com"), None);
    }
}
