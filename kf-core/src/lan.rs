//! 局域网小鸟的协议与判定(纯函数)。发现与连接(Bonjour / mDNS、TCP)是壳的事。
//!
//! 纪律:
//! - 隐私红线:广播只有随机代号和主题,不含主机名、IP;机器指纹只以不可逆哈希出现。
//! - 防灌包:单行上限 1 KB(按字节),超限在编 / 解码两侧都拒绝。
//! - 防冒名:每机一个随机令牌,PAIR 首次交换落账(first-wins),之后令牌不符整条丢弃。
//!   传输是明文——只挡冒名,不防窃听,界面与文档如实说明。
//! - 时钟回拨不锁死:所有冷却在 `now < last` 时放行。

/// 协议版本(消息里的 `v`)。
pub const LAN_PROTO_V: i64 = 1;
/// 单行上限(字节,含结尾换行)。
pub const LAN_MAX_LINE: usize = 1024;
/// 串门冷却:每对邻居 30 分钟(双侧各记对方名,天然对称)。【可调】
pub const LAN_VISIT_COOLDOWN_MS: i64 = 30 * 60 * 1000;
/// 对唱应答冷却:每个邻居 10 秒(恶意刷叫的轻量防线)。
pub const LAN_ANSWER_COOLDOWN_MS: i64 = 10_000;

/// 消息类型白名单。PAIR / UNPAIR 是双向配对的状态同步(v1.7.20 起)——
/// Windows 侧的旧前端白名单曾漏掉这两种(两端各写一份的漂移),以本表为准。
pub const LAN_TYPES: [&str; 10] =
    ["HELLO", "PING", "PONG", "PEEP", "VISIT", "FISH", "BUSY", "BYE", "PAIR", "UNPAIR"];

/// 访客皮肤白名单。未知 / 恶意值回退本机主题。
pub const LAN_THEMES: [&str; 1] = ["fluff"];

/// 一条协议消息。`mid` / `theme` 只有 HELLO 携带。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LanMsg {
    /// 消息类型(`t`)
    pub kind: String,
    /// 对方代号(`name`)
    pub name: String,
    /// 机器指纹哈希(仅 HELLO)
    pub mid: String,
    /// 身份令牌
    pub token: String,
    /// 对方皮肤主题(仅 HELLO)
    pub theme: String,
}

pub fn type_known(kind: &str) -> bool {
    LAN_TYPES.contains(&kind)
}

/// 随机代号:翠鸟-XXXX(4 位大写十六进制),取 `n` 的低 16 位。不暴露主机名 / IP。
pub fn codename(n: u32) -> String {
    format!("翠鸟-{:04X}", n & 0xFFFF)
}

/// 编码:JSON + 换行。类型不在白名单或超 1 KB → None。
/// 中文明文输出(不做 \\u 转义),与两端旧实现线兼容。
pub fn encode(msg: &LanMsg) -> Option<String> {
    if !type_known(&msg.kind) {
        return None;
    }
    let mut obj = serde_json::Map::new();
    obj.insert("t".into(), serde_json::Value::String(msg.kind.clone()));
    obj.insert("v".into(), serde_json::Value::from(LAN_PROTO_V));
    obj.insert("name".into(), serde_json::Value::String(msg.name.clone()));
    obj.insert("token".into(), serde_json::Value::String(msg.token.clone()));
    if !msg.mid.is_empty() {
        obj.insert("mid".into(), serde_json::Value::String(msg.mid.clone()));
    }
    if !msg.theme.is_empty() {
        obj.insert("theme".into(), serde_json::Value::String(msg.theme.clone()));
    }
    let s = serde_json::to_string(&serde_json::Value::Object(obj)).ok()?;
    encode_line(&s)
}

/// 一行 JSON 加上结尾换行;超限拒发。
fn encode_line(json: &str) -> Option<String> {
    if json.len().saturating_add(1) > LAN_MAX_LINE {
        return None;
    }
    Some(format!("{json}\n"))
}

/// 解码一行(不含结尾换行):超长 / 坏 JSON / 版本不符 / 类型不在白名单 → None。
pub fn decode(line: &str) -> Option<LanMsg> {
    if line.len() > LAN_MAX_LINE {
        return None;
    }
    let obj = match serde_json::from_str::<serde_json::Value>(line) {
        Ok(serde_json::Value::Object(o)) => o,
        _ => return None,
    };
    if obj.get("v").and_then(|v| v.as_i64()) != Some(LAN_PROTO_V) {
        return None;
    }
    let kind = string_field(&obj, "t")?;
    if !type_known(&kind) {
        return None;
    }
    Some(LanMsg {
        kind,
        name: string_field(&obj, "name").unwrap_or_default(),
        mid: string_field(&obj, "mid").unwrap_or_default(),
        token: string_field(&obj, "token").unwrap_or_default(),
        theme: string_field(&obj, "theme").unwrap_or_default(),
    })
}

fn string_field(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    obj.get(key)?.as_str().map(str::to_string)
}

/// 串门冷却判定(true = 可串)。回拨不锁死。
pub fn visit_allowed(now_ms: i64, last_ms: Option<i64>) -> bool {
    match last_ms {
        None => true,
        Some(last) => now_ms < last || now_ms.saturating_sub(last) >= LAN_VISIT_COOLDOWN_MS,
    }
}

/// 串门冷却剩余分钟(0 = 可串 / 过期;剩不足 1 分按 1 计)。
///
/// 曾用 `max(1, …)`:过期后菜单永远挂着「冷却 1 分」,从未串过的也显示 1(两端同款病)。
/// `last_ms` 缺失、非正值视为从未串过。
pub fn visit_cd_min(now_ms: i64, last_ms: Option<i64>) -> u32 {
    let Some(last) = last_ms.filter(|l| *l > 0) else { return 0 };
    let remain = last.saturating_add(LAN_VISIT_COOLDOWN_MS).saturating_sub(now_ms);
    if remain <= 0 {
        return 0;
    }
    ((remain + 59_999) / 60_000).max(1) as u32
}

/// 串门冷却剩余分钟(按"已过秒数"的口径,Mac 旧接口)。
pub fn visit_cd_min_from_elapsed(elapsed_s: f64) -> u32 {
    if !elapsed_s.is_finite() {
        return 0;
    }
    let remain_s = (LAN_VISIT_COOLDOWN_MS / 1000) as f64 - elapsed_s;
    if remain_s <= 0.0 {
        return 0;
    }
    (remain_s / 60.0).ceil().max(1.0) as u32
}

/// 对唱应答冷却判定(true = 可以应答)。回拨不锁死(旧实现缺这条,回拨后要等到时钟追上才恢复)。
pub fn answer_cd_ok(now_ms: i64, last_ms: Option<i64>) -> bool {
    match last_ms {
        None => true,
        Some(last) => now_ms < last || now_ms.saturating_sub(last) >= LAN_ANSWER_COOLDOWN_MS,
    }
}

/// 主题是否在白名单内(非空)。
pub fn theme_valid(theme: &str) -> bool {
    !theme.is_empty() && LAN_THEMES.contains(&theme)
}

/// 访客皮肤:候选在白名单内用它,否则回退本机主题。大小写敏感。
pub fn visitor_theme(candidate: &str, local: &str) -> String {
    if theme_valid(candidate) { candidate.to_string() }
    else if theme_valid(local) { local.to_string() }
    else { LAN_THEMES[0].into() }
}

/// 皮肤主题消毒:去首尾空白 + 限 32 字符(IPC 面不信任前端载荷,与代号校验同纪律)。
pub fn clean_theme(theme: &str) -> String {
    theme.trim().chars().take(32).collect()
}

/// mDNS 主机名派生:`kf-<指纹前 8 位>.local.`。
/// mdns-sd 的 `register()` 强制要求 `.local.` 后缀(v1.7.0–v1.7.18 Windows 端传裸计算机名一直被拒,
/// 错误又被吞掉,服务从未注册成功过的真凶)。指纹过短也不能 panic,所以用 `chars().take`。
pub fn hostname_from_mid(mid: &str) -> String {
    format!("kf-{}.local.", mid.chars().take(8).collect::<String>())
}

/// 机器指纹哈希(FNV-1a 64 位,16 位十六进制)。输入由壳提供(平台相关的稳定标识),不广播原文。
pub fn machine_hash(source: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in source.bytes() {
        h = (h ^ (b as u64)).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// 令牌判定:未落账 = 首见放行(调用方随 PAIR first-wins 落账);已落账必须严格相等。
/// 空串对已落账邻居 = 冒名,拒绝(代号本身不是身份)。
pub fn token_ok(stored: Option<&str>, received: &str) -> bool {
    match stored {
        None => true,
        Some(s) => s == received,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(kind: &str, name: &str) -> LanMsg {
        LanMsg { kind: kind.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn round_trip_keeps_chinese_as_plain_utf8() {
        let line = encode(&msg("PEEP", "翠鸟-3F2A")).unwrap();
        assert!(line.ends_with('\n'));
        assert!(line.contains("翠鸟-3F2A"));
        assert!(!line.contains("\\u"));
        let back = decode(line.trim_end()).unwrap();
        assert_eq!(back.kind, "PEEP");
        assert_eq!(back.name, "翠鸟-3F2A");
    }

    #[test]
    fn hello_carries_mid_and_theme_other_types_do_not() {
        let mut h = msg("HELLO", "翠鸟-0001");
        h.mid = "abcdef0123456789".into();
        h.theme = "ink".into();
        let back = decode(encode(&h).unwrap().trim_end()).unwrap();
        assert_eq!((back.mid.as_str(), back.theme.as_str()), ("abcdef0123456789", "ink"));
        let p = decode(encode(&msg("PING", "x")).unwrap().trim_end()).unwrap();
        assert_eq!((p.mid, p.theme), (String::new(), String::new()));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(decode("{\"t\":\"PWN\",\"v\":1}").is_none());
        assert!(decode("{\"t\":\"PEEP\",\"v\":2}").is_none());
        assert!(decode("{\"t\":\"PEEP\",\"v\":\"1\"}").is_none());
        assert!(decode("{oops").is_none());
        assert!(decode("[1,2]").is_none());
        assert!(decode("").is_none());
        assert!(encode(&msg("PWN", "x")).is_none());
        assert!(decode(&format!("{{\"t\":\"PEEP\",\"v\":1,\"x\":\"{}\"}}", "a".repeat(2000))).is_none());
        assert!(encode(&msg("PEEP", &"a".repeat(2000))).is_none());
    }

    #[test]
    fn line_limit_counts_bytes_not_characters() {
        // 400 个汉字 = 1200 字节:按字符数没超 1024,按字节超了,必须拒
        let long = "翠".repeat(400);
        assert!(encode(&msg("PEEP", &long)).is_none());
        assert!(decode(&format!("{{\"t\":\"PEEP\",\"v\":1,\"name\":\"{long}\"}}")).is_none());
    }

    #[test]
    fn cooldowns_do_not_lock_after_clock_rollback() {
        assert!(visit_allowed(1_000_000, None));
        assert!(!visit_allowed(1_000_000 + 29 * 60_000, Some(1_000_000)));
        assert!(visit_allowed(1_000_000 + LAN_VISIT_COOLDOWN_MS, Some(1_000_000)));
        assert!(visit_allowed(1_000_000 - 3_600_000, Some(1_000_000)));
        assert!(answer_cd_ok(5_000_000, None));
        assert!(!answer_cd_ok(5_009_999, Some(5_000_000)));
        assert!(answer_cd_ok(5_010_000, Some(5_000_000)));
        assert!(answer_cd_ok(4_000_000, Some(5_000_000)));
    }

    #[test]
    fn visit_cd_minutes_boundaries() {
        let t0 = 1_000_000;
        assert_eq!(visit_cd_min(t0, None), 0);
        assert_eq!(visit_cd_min(t0, Some(0)), 0);
        assert_eq!(visit_cd_min(t0, Some(t0)), 30);
        assert_eq!(visit_cd_min(t0 + 29 * 60_000 + 1, Some(t0)), 1);
        assert_eq!(visit_cd_min(t0 + 30 * 60_000, Some(t0)), 0);
        assert_eq!(visit_cd_min(t0 + 31 * 60_000, Some(t0)), 0);
        assert_eq!(visit_cd_min_from_elapsed(0.0), 30);
        assert_eq!(visit_cd_min_from_elapsed(29.0 * 60.0 + 1.0), 1);
        assert_eq!(visit_cd_min_from_elapsed(30.0 * 60.0), 0);
        assert_eq!(visit_cd_min_from_elapsed(6.4e9), 0);
    }

    #[test]
    fn theme_whitelist_is_case_sensitive_and_exact() {
        assert_eq!(visitor_theme("fluff", "flat"), "fluff");
        assert_eq!(visitor_theme("Fluff", "flat"), "fluff");
        for t in LAN_THEMES {
            assert_eq!(visitor_theme(t, "flat"), t);
        }
        assert_eq!(visitor_theme("../../../etc", "flat"), "fluff");
        assert_eq!(visitor_theme("", "ink"), "fluff");
        assert_eq!(visitor_theme("FLAT", "ink"), "fluff");
        assert_eq!(visitor_theme("fla", "ink"), "fluff");
        assert!(!theme_valid(""));
        for retired in ["clay","neon","flat","ink","pixel","watercolor"] {
            assert!(!theme_valid(retired));
            assert_eq!(visitor_theme(retired,retired),"fluff");
        }
        assert_eq!(clean_theme("  neon "), "neon");
        assert_eq!(clean_theme(&"x".repeat(40)).chars().count(), 32);
    }

    #[test]
    fn hostname_and_token_rules() {
        assert_eq!(hostname_from_mid("abcdef0123456789"), "kf-abcdef01.local.");
        assert_eq!(hostname_from_mid("ab"), "kf-ab.local.");
        assert_eq!(hostname_from_mid(""), "kf-.local.");
        assert!(token_ok(None, "anything"));
        assert!(token_ok(Some("deadbeef"), "deadbeef"));
        assert!(!token_ok(Some("deadbeef"), "baadf00d"));
        assert!(!token_ok(Some("deadbeef"), ""));
    }

    #[test]
    fn machine_hash_matches_both_old_implementations() {
        // 两端旧实现同为 FNV-1a 64(输入分别是 Mac 的 IOPlatformUUID、Win 的 COMPUTERNAME);
        // 已落账的令牌 / 指纹不能因为换实现而变,所以用 FNV 的标准测试向量锁死算法
        assert_eq!(machine_hash(""), "cbf29ce484222325");
        assert_eq!(machine_hash("a"), "af63dc4c8601ec8c");
    }
}
