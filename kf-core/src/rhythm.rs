//! 昼夜节律:按本地小时给行为的动作权重带乘系数。纯本地,零网络。
//!
//! 分段(初版参数,可调;历史计划稿 docs/history/PLAN-v1.5.0-batch1.md):
//! 深夜 0–6 活跃 ×0.35 且唱 / 捕鱼 / 掠飞 = 0;清晨 6–9 晨鸣 ×1.5;白天 9–17 基准;
//! 黄昏 17–22 ×0.85 且日光浴 ×1.3;夜 22–24 ×0.5。

use crate::weather::WeatherFactors;

/// 各动作桶的昼夜系数(1 = 不干预)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayFactors {
    pub overall: f64,
    pub sing: f64,
    pub fish: f64,
    pub dart: f64,
    pub sun: f64,
}

impl DayFactors {
    pub const BASE: DayFactors = DayFactors {
        overall: 1.0,
        sing: 1.0,
        fish: 1.0,
        dart: 1.0,
        sun: 1.0,
    };
}

pub fn day_factors(hour: i32) -> DayFactors {
    let mut f = DayFactors::BASE;
    match hour {
        0..=5 => {
            f.overall = 0.35;
            f.sing = 0.0;
            f.fish = 0.0;
            f.dart = 0.0;
        }
        6..=8 => f.sing = 1.5,
        17..=21 => {
            f.overall = 0.85;
            f.sun = 1.3;
        }
        22..=23 => f.overall = 0.5,
        _ => {}
    }
    f
}

/// 动作带宽在 [`ThinkBands::widths`] 里的下标。
pub const BAND_FLY: usize = 0;
pub const BAND_FISH: usize = 1;
pub const BAND_SING: usize = 2;
pub const BAND_DART: usize = 3;
pub const BAND_WATCH: usize = 4;
pub const BAND_SUN: usize = 5;
pub const BAND_PECK: usize = 6;
pub const BAND_PERCH: usize = 7;
pub const BAND_POOP: usize = 8;

/// think 的权重带布局:0..idle_band 走 idle,idle_band..walk_end 走 walk,
/// 之后的动作带按 `widths × k` 依次铺开,铺剩下的归 sleep 兜底(`sleep_share` ≥ 0)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThinkBands {
    pub idle_band: i32,
    pub walk_end: i32,
    pub k: f64,
    pub widths: [f64; 9],
    pub sleep_share: f64,
}

const BAND_BASE: [f64; 9] = [7.0, 8.0, 7.0, 7.0, 7.0, 7.0, 6.0, 6.0, 6.0];

/// 权重带布局:活跃度 × 昼夜 × 天气,三层在唯一合成点相乘。
///
/// `activity` 取 0–1(NaN 按 0);`weather` 为 None 即不干预。
/// `overall < 1` 时动作带变窄,余量自然落进 sleep 兜底——"超界进 sleep"的语义不变。
pub fn think_bands(activity: f64, hour: i32, weather: Option<WeatherFactors>) -> ThinkBands {
    let f = day_factors(hour);
    let w = weather.unwrap_or(WeatherFactors::NEUTRAL);
    let a = if activity.is_nan() { 0.0 } else { activity.clamp(0.0, 1.0) };

    let idle_band = round_to_i32((1.0 - a) * 22.0);
    let walk_extra = round_to_i32((1.0 - a) * 20.0).max(1);
    let walk_end = idle_band + round_to_i32(walk_extra as f64 * w.walk).max(1);
    let k = ((100.0 - walk_end as f64 - 6.0) / 62.0).max(0.5) * f.overall * w.overall;

    let mul = [
        w.fly,
        f.fish * w.fish,
        f.sing * w.sing,
        f.dart * w.dart,
        w.watch,
        f.sun * w.sun,
        1.0,
        w.perch,
        1.0,
    ];
    let mut widths = [0.0f64; 9];
    let mut sum = 0.0f64;
    for i in 0..9 {
        widths[i] = BAND_BASE[i] * mul[i];
        sum += widths[i];
    }
    // 晴天晨鸣等加成叠乘后可能超过预算。同比缩小动作带，保留原设计的 6% 打盹下限。
    let budget = (94.0 - walk_end as f64).max(0.0);
    let k = if sum > 0.0 { k.min(budget / sum) } else { k };
    let sleep_share = (100.0 - walk_end as f64 - sum * k).max(0.0);
    ThinkBands { idle_band, walk_end, k, widths, sleep_share }
}

/// 打盹时长区间(秒,闭区间):白天小盹,越夜越长。
///
/// 此前全天 5–9——深夜"打盹 7 秒就醒"导致鸟整夜 idle 睁眼发呆,看着就是睁眼睡觉。
pub fn nap_seconds(hour: i32) -> (f64, f64) {
    match hour {
        0..=5 => (40.0, 80.0),
        6..=8 => (8.0, 14.0),
        17..=21 => (7.0, 12.0),
        22..=23 => (25.0, 50.0),
        _ => (5.0, 9.0),
    }
}

/// 四舍五入到整数(非有限值按 0,不 panic)。
fn round_to_i32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    x.round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_conserves_to_100_across_day_and_activity() {
        for hour in 0..=23 {
            for a in [0.0, 0.2, 0.5, 0.8, 1.0] {
                let p = think_bands(a, hour, None);
                let total = p.walk_end as f64 + p.widths.iter().sum::<f64>() * p.k + p.sleep_share;
                assert!((total - 100.0).abs() <= 0.01, "hour={hour} a={a} total={total}");
                assert!(p.idle_band >= 0 && p.walk_end > p.idle_band);
            }
        }
    }

    #[test]
    fn nan_activity_falls_back_to_zero_not_panic() {
        let p = think_bands(f64::NAN, 12, None);
        assert_eq!(p.idle_band, think_bands(0.0, 12, None).idle_band);
    }
}
