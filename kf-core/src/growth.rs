//! 成长系统(轻量版):亲密度 0–100、六档、喂鱼 / 抚摸冷却、每日获取上限、满级孵化(可重复)。
//!
//! 经济口径(2026-09-13 重调,实测"几小时就满"之后):点击 +1 / 60 秒冷却、喂鱼 +5 / 30 分钟冷却、
//! 召唤 +1、自发捕鱼 +1,每日获取上限 30(约 3–4 天满)。孵化后计数 +1 并回落「熟悉」40。
//! 亲密度不改行为权重带,只经档位影响主动来访的概率。
//! 标了【可调】的常量是产品参数,改这里两端同时生效。

/// 每日获取上限(所有来源合计;跨自然日清零)。【可调】
pub const DAILY_CAP: i64 = 30;
/// 喂鱼冷却 30 分钟。【可调】(原 10 分钟太快)
pub const FEED_COOLDOWN_MS: i64 = 30 * 60 * 1000;
/// 每次喂鱼 +5。【可调】
pub const FEED_GAIN: i64 = 5;
/// 抚摸(点击)冷却 60 秒。【可调】(防狂点秒满)
pub const PET_COOLDOWN_MS: i64 = 60 * 1000;
/// 孵化后亲密度回落到「熟悉」40。
pub const HATCH_RESET_TO: i64 = 40;

pub const STAGE_ZH: [&str; 6] = ["陌生", "相识", "熟悉", "亲近", "亲密", "缘定一生"];
pub const STAGE_EN: [&str; 6] = ["Stranger", "Acquainted", "Familiar", "Close", "Intimate", "Bonded"];

/// 档位换算:0–19 陌生 / 20–39 相识 / 40–59 熟悉 / 60–79 亲近 / 80–99 亲密 / 100 缘定一生。
pub fn stage_of(intimacy: i64) -> u8 {
    match intimacy {
        i if i < 20 => 0,
        20..=39 => 1,
        40..=59 => 2,
        60..=79 => 3,
        80..=99 => 4,
        _ => 5,
    }
}

/// 主动来访概率(think 每拍):档位越高,鸟越会自己飞来看你一眼。
pub fn affection_chance(stage: u8) -> f64 {
    match stage {
        1 => 0.004,
        2 => 0.008,
        3 => 0.012,
        4 => 0.018,
        5 => 0.025,
        _ => 0.0,
    }
}

/// 每日上限生效分:当日已得 `day_gain`,本次申请 `n` → 实际生效(0 = 今日已满或申请无效)。
pub fn cap_effective(n: i64, day_gain: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    n.min((DAILY_CAP - day_gain).max(0))
}

/// 喂鱼冷却判定(true = 可喂)。时钟回拨(`now` 早于 `last`)不进冷却——否则回拨多久锁多久。
pub fn feed_allowed(now_ms: i64, last_ms: Option<i64>) -> bool {
    match last_ms {
        None => true,
        Some(last) => now_ms < last || now_ms.saturating_sub(last) >= FEED_COOLDOWN_MS,
    }
}

/// 抚摸冷却判定(true = 本次点击计分)。回拨规则同上。
pub fn pet_allowed(now_ms: i64, last_ms: Option<i64>) -> bool {
    match last_ms {
        None => true,
        Some(last) => now_ms < last || now_ms.saturating_sub(last) >= PET_COOLDOWN_MS,
    }
}

/// 菜单状态行(状态可见纪律)。`zh` 为假时英文;孵化过则带已孵化次数后缀。
pub fn menu_title(intimacy: i64, hatch_count: i64, zh: bool) -> String {
    let stage = (stage_of(intimacy) as usize).min(5);
    let name = if zh { STAGE_ZH[stage] } else { STAGE_EN[stage] };
    let suffix = if hatch_count > 0 {
        if zh { format!("(已孵化×{hatch_count})") } else { format!(" (hatched ×{hatch_count})") }
    } else {
        String::new()
    };
    // 满级:有孵化后缀时只显示后缀(孵化后亲密度回落,"100/100"已不成立)
    if stage == 5 && !suffix.is_empty() {
        return format!("❤️ {name}{suffix}");
    }
    let score = if stage == 5 { "100/100".to_string() } else { format!("{intimacy}/100") };
    if suffix.is_empty() {
        format!("❤️ {name} · {score}")
    } else {
        format!("❤️ {name} · {score} {suffix}")
    }
}

/// 成长状态(持久化由壳负责;这里只做状态转移)。
///
/// `day_stamp` 是本地日期 `YYYY-MM-DD`,由壳按本地时区提供——核心不看系统时钟,测试里可任意指定。
#[derive(Debug, Clone, PartialEq)]
pub struct GrowthState {
    /// 亲密度 0–100(钳制)
    pub intimacy: i64,
    /// 孵化次数(彩蛋可重复)
    pub hatch_count: i64,
    pub last_feed_ms: Option<i64>,
    pub last_pet_ms: Option<i64>,
    pub day_stamp: String,
    pub day_gain: i64,
}

impl GrowthState {
    pub fn new(
        intimacy: i64,
        hatch_count: i64,
        last_feed_ms: Option<i64>,
        last_pet_ms: Option<i64>,
        day_stamp: impl Into<String>,
        day_gain: i64,
    ) -> GrowthState {
        GrowthState {
            intimacy: intimacy.clamp(0, 100),
            hatch_count: hatch_count.max(0),
            last_feed_ms,
            last_pet_ms,
            day_stamp: day_stamp.into(),
            day_gain: day_gain.max(0),
        }
    }

    pub fn stage(&self) -> u8 {
        stage_of(self.intimacy)
    }

    /// 满级孵化待演(孵化后亲密度回落,自然转 false)
    pub fn should_hatch(&self) -> bool {
        self.intimacy >= 100
    }

    /// 孵化演出结算:计数 +1、亲密度回落「熟悉」(40)。彩蛋因此可重复,但每次都要重新养。
    pub fn mark_hatched(&mut self) {
        self.hatch_count = self.hatch_count.saturating_add(1);
        self.intimacy = HATCH_RESET_TO;
    }

    /// 加分(统一入口)。返回实际生效分(0 = 被每日上限挡住或申请无效)。
    pub fn add(&mut self, n: i64, bypass_daily_cap: bool, today: &str) -> i64 {
        if n <= 0 {
            return 0;
        }
        let before = self.intimacy;
        let effective = if bypass_daily_cap {
            n
        } else {
            if today != self.day_stamp {
                self.day_stamp = today.to_string();
                self.day_gain = 0;
            }
            let e = cap_effective(n, self.day_gain);
            self.day_gain += e;
            e
        };
        self.intimacy = before.saturating_add(effective).min(100);
        self.intimacy - before
    }

    /// true = 本次可喂(并占下冷却时刻);false = 冷却中。
    pub fn feed_allowed(&mut self, now_ms: i64) -> bool {
        if feed_allowed(now_ms, self.last_feed_ms) {
            self.last_feed_ms = Some(now_ms);
            true
        } else {
            false
        }
    }

    /// true = 本次点击计分(并占下冷却时刻);false = 冷却中。
    pub fn pet_allowed(&mut self, now_ms: i64) -> bool {
        if pet_allowed(now_ms, self.last_pet_ms) {
            self.last_pet_ms = Some(now_ms);
            true
        } else {
            false
        }
    }

    pub fn menu_title(&self, zh: bool) -> String {
        menu_title(self.intimacy, self.hatch_count, zh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_life_cycle_from_stranger_to_hatch() {
        let mut g = GrowthState::new(0, 0, None, None, "2026-12-23", 0);
        assert_eq!(g.stage(), 0);
        // 当日最多 30
        assert_eq!(g.add(100, false, "2026-12-23"), 30);
        assert_eq!(g.intimacy, 30);
        assert_eq!(g.add(1, false, "2026-12-23"), 0);
        // 第二天继续
        assert_eq!(g.add(100, false, "2026-12-24"), 30);
        // 喂鱼冷却
        assert!(g.feed_allowed(1_000_000));
        assert!(!g.feed_allowed(1_000_000 + 29 * 60_000));
        assert!(g.feed_allowed(1_000_000 + FEED_COOLDOWN_MS));
        // 测试菜单绕过日限直接拉满
        g.add(1000, true, "2026-12-24");
        assert_eq!(g.intimacy, 100);
        assert!(g.should_hatch());
        g.mark_hatched();
        assert_eq!((g.intimacy, g.hatch_count, g.should_hatch()), (HATCH_RESET_TO, 1, false));
        assert_eq!(g.stage(), 2);
        assert!(g.menu_title(true).contains("已孵化×1"));
    }
}
