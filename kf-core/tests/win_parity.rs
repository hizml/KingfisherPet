//! Windows 侧旧 node 测试(`windows/tests/*.test.mjs`)的逐条搬迁。
//!
//! 来源:version / dayrhythm / weather / growth / lan 五个文件,断言原样保留,
//! 分文件与原测试函数对应,方便日后对照。原文件随 WebView 逻辑层一起删除(见 PLAN-kf-core §10)。
//! 唯一改动:`LAN_TYPES` 的条数从 8 改成 10——旧前端白名单漏了 PAIR / UNPAIR,以核心为准。

use kf_core::growth::{self, GrowthState};
use kf_core::lan;
use kf_core::rhythm::{day_factors, nap_seconds, think_bands, DayFactors, BAND_DART, BAND_FISH, BAND_FLY, BAND_PERCH, BAND_SING, BAND_SUN};
use kf_core::version::is_newer;
use kf_core::weather::{factors, main_from_open_meteo, main_from_qweather, merge_main, next_interval_ms, qw_is_new_api, temp_flags, WeatherKind::*};

// ── version.test.mjs ─────────────────────────────────────────────

#[test]
fn version_basic_compare() {
    assert!(is_newer("v1.4.64", "1.4.63"));
    assert!(is_newer("v1.5.0", "1.4.99"));
    assert!(!is_newer("v1.4.63", "1.4.63"));
}

#[test]
fn version_local_newer_than_remote_does_not_misreport() {
    // N5105 实锤场景
    assert!(!is_newer("v1.4.59", "1.4.63"));
    assert!(!is_newer("v1.4.0", "1.4.63"));
}

#[test]
fn version_numeric_not_lexicographic_and_short_tags() {
    assert!(is_newer("v1.4.10", "1.4.9"));
    assert!(is_newer("v2.0", "1.9.9"));
}

#[test]
fn version_malformed_input_is_conservative() {
    assert!(!is_newer("garbage", "1.4.63"));
    assert!(!is_newer("", "1.4.63"));
    assert!(!is_newer("undefined", "1.4.63"));
}

// ── dayrhythm.test.mjs ───────────────────────────────────────────

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn rhythm_daytime_baseline() {
    let day = think_bands(0.5, 12, None);
    assert_eq!(day.idle_band, 11);
    assert_eq!(day.walk_end, 21);
    assert!(close(day.k, 73.0 / 62.0));
    // 带宽和 61(非 62),/62 余量进 sleep 兜底 ≈7.2
    assert!(close(day.sleep_share, 100.0 - 21.0 - 61.0 * 73.0 / 62.0));
}

#[test]
fn rhythm_deep_night_zeroes_sing_fish_dart_and_amplifies_sleep() {
    let day = think_bands(0.5, 12, None);
    let deep = think_bands(0.5, 3, None);
    assert_eq!(&deep.widths[1..4], &[0.0, 0.0, 0.0]);
    assert!(close(deep.k, day.k * 0.35));
    assert!(deep.sleep_share > 50.0);
}

#[test]
fn rhythm_dawn_morning_song() {
    let dawn = think_bands(0.5, 7, None);
    assert!(close(dawn.widths[BAND_SING], 7.0 * 1.5));
}

#[test]
fn rhythm_dusk_sunbath() {
    let day = think_bands(0.5, 12, None);
    let dusk = think_bands(0.5, 19, None);
    assert!(close(dusk.k, day.k * 0.85));
    assert!(close(dusk.widths[BAND_SUN], 7.0 * 1.3));
}

#[test]
fn rhythm_night_22_24() {
    let day = think_bands(0.5, 12, None);
    let n23 = think_bands(0.5, 23, None);
    assert!(close(n23.k, day.k * 0.5));
}

#[test]
fn rhythm_hour_boundaries() {
    let base = DayFactors::BASE;
    assert_eq!(day_factors(5).overall, 0.35);
    assert_eq!(day_factors(6).sing, 1.5);
    assert_eq!(day_factors(8).sing, 1.5);
    assert_eq!(day_factors(9), base);
    assert_eq!(day_factors(16), base);
    assert_eq!(day_factors(17).overall, 0.85);
    assert_eq!(day_factors(21).overall, 0.85);
    assert_eq!(day_factors(22).overall, 0.5);
    assert_eq!(day_factors(23).overall, 0.5);
}

#[test]
fn rhythm_sleep_share_ordering() {
    let seg = |h| think_bands(0.5, h, None).sleep_share;
    assert!(seg(3) > seg(23) && seg(23) > seg(19) && seg(19) > seg(12));
    assert!(seg(7) < seg(12));
}

#[test]
fn rhythm_layout_conserves() {
    for h in 0..=23 {
        for a in [0.2, 0.5, 0.8] {
            let p = think_bands(a, h, None);
            let total = p.walk_end as f64 + p.widths.iter().sum::<f64>() * p.k + p.sleep_share;
            assert!((total - 100.0).abs() <= 0.01, "h={h} a={a} total={total}");
        }
    }
}

#[test]
fn rhythm_nap_seconds_grow_toward_night() {
    assert_eq!(nap_seconds(12), (5.0, 9.0));
    assert_eq!(nap_seconds(3), (40.0, 80.0));
    assert_eq!(nap_seconds(7), (8.0, 14.0));
    assert_eq!(nap_seconds(19), (7.0, 12.0));
    assert_eq!(nap_seconds(23), (25.0, 50.0));
    assert_eq!(nap_seconds(5), (40.0, 80.0));
    assert_eq!(nap_seconds(6), (8.0, 14.0));
    assert_eq!(nap_seconds(17), (7.0, 12.0));
    assert_eq!(nap_seconds(22), (25.0, 50.0));
}

// ── weather.test.mjs ─────────────────────────────────────────────

#[test]
fn weather_open_meteo_codes() {
    for c in [0, 1, 2] {
        assert_eq!(main_from_open_meteo(c, 0.0), Some(Sunny));
    }
    assert_eq!(main_from_open_meteo(3, 0.0), Some(Overcast));
    for c in [45, 48] {
        assert_eq!(main_from_open_meteo(c, 0.0), Some(Fog));
    }
    for c in [51, 53, 56, 57, 61, 80] {
        assert_eq!(main_from_open_meteo(c, 0.0), Some(RainLight));
    }
    for c in [55, 63, 65, 66, 67, 81, 82] {
        assert_eq!(main_from_open_meteo(c, 0.0), Some(RainHeavy));
    }
    for c in [95, 96, 99] {
        assert_eq!(main_from_open_meteo(c, 0.0), Some(Thunder));
    }
    for c in [71, 77, 85] {
        assert_eq!(main_from_open_meteo(c, 0.0), Some(SnowLight));
    }
    for c in [73, 75, 86] {
        assert_eq!(main_from_open_meteo(c, 0.0), Some(SnowHeavy));
    }
    assert_eq!(main_from_open_meteo(42, 0.0), None);
}

#[test]
fn weather_open_meteo_wind() {
    assert_eq!(main_from_open_meteo(0, 10.9), Some(Wind));
    assert_eq!(main_from_open_meteo(0, 10.8), Some(Sunny));
    assert_eq!(main_from_open_meteo(95, 30.0), Some(Thunder));
    assert_eq!(main_from_open_meteo(63, 20.0), Some(RainHeavy));
    assert_eq!(main_from_open_meteo(3, 15.0), Some(Wind));
}

#[test]
fn weather_qweather_codes() {
    for c in (100..=103).chain(150..=153) {
        assert_eq!(main_from_qweather(c, 0), Some(Sunny));
    }
    assert_eq!(main_from_qweather(104, 0), Some(Overcast));
    for c in [502, 507, 515] {
        assert_eq!(main_from_qweather(c, 0), Some(Fog));
    }
    for c in [300, 301, 305, 306, 309, 350, 351] {
        assert_eq!(main_from_qweather(c, 0), Some(RainLight));
    }
    for c in [307, 308, 310, 311, 312, 313, 314, 316, 318] {
        assert_eq!(main_from_qweather(c, 0), Some(RainHeavy));
    }
    for c in [302, 303, 304] {
        assert_eq!(main_from_qweather(c, 0), Some(Thunder));
    }
    for c in [400, 401, 404, 405, 406, 407, 408, 457] {
        assert_eq!(main_from_qweather(c, 0), Some(SnowLight));
    }
    for c in [402, 403, 409, 410, 456] {
        assert_eq!(main_from_qweather(c, 0), Some(SnowHeavy));
    }
    assert_eq!(main_from_qweather(399, 0), Some(RainLight));
    assert_eq!(main_from_qweather(499, 0), Some(SnowLight));
    assert_eq!(main_from_qweather(900, 0), Some(Sunny));
    assert_eq!(main_from_qweather(901, 0), Some(Overcast));
}

#[test]
fn weather_qweather_wind() {
    assert_eq!(main_from_qweather(100, 6), Some(Wind));
    assert_eq!(main_from_qweather(100, 5), Some(Sunny));
    assert_eq!(main_from_qweather(304, 9), Some(Thunder));
}

#[test]
fn weather_temp_flags_boundaries() {
    assert_eq!(temp_flags(Some(33.0)), (true, false));
    assert_eq!(temp_flags(Some(32.0)).0, false);
    assert_eq!(temp_flags(Some(4.0)), (false, true));
    assert_eq!(temp_flags(Some(5.0)).1, false);
    assert_eq!(temp_flags(None), (false, false));
}

#[test]
fn weather_severity_and_merge() {
    assert!(kf_core::weather::severity(Thunder) > kf_core::weather::severity(RainHeavy));
    assert!(kf_core::weather::severity(RainHeavy) > kf_core::weather::severity(Wind));
    assert!(kf_core::weather::severity(Wind) > kf_core::weather::severity(SnowHeavy));
    assert_eq!(merge_main(Some(Sunny), Some(Wind)), Some(Wind));
    assert_eq!(merge_main(None, Some(Fog)), Some(Fog));
    assert_eq!(merge_main(Some(Thunder), Some(Wind)), Some(Thunder));
}

#[test]
fn weather_factor_table() {
    let f0 = factors(Sunny, false, false);
    assert_eq!(f0.sun, 1.6);
    assert_eq!(f0.watch, 1.2);
    assert_eq!(f0.overall, 1.0);
    assert_eq!(factors(Overcast, false, false), kf_core::weather::WeatherFactors::NEUTRAL);
    let f1 = factors(RainLight, false, false);
    assert_eq!((f1.fly, f1.fish, f1.dart, f1.perch), (0.7, 0.7, 0.7, 1.3));
    let f2 = factors(RainHeavy, false, false);
    assert_eq!((f2.fly, f2.perch), (0.3, 1.6));
    let f3 = factors(Thunder, false, false);
    assert_eq!((f3.overall, f3.fly, f3.fish, f3.dart), (0.3, 0.0, 0.0, 0.0));
    assert_eq!(f3.watch, 1.0); // 雷惊探头保留
    let f4 = factors(SnowLight, false, false);
    assert_eq!((f4.walk, f4.watch), (0.8, 1.5));
    let f5 = factors(SnowHeavy, false, false);
    assert_eq!((f5.fly, f5.perch, f5.watch), (0.4, 1.5, 1.5));
    let f6 = factors(Fog, false, false);
    assert_eq!((f6.fly, f6.watch), (0.5, 1.5));
    let f7 = factors(Wind, false, false);
    assert_eq!((f7.fly, f7.perch), (0.3, 1.5));
    let h = factors(Sunny, true, false);
    assert!(close(h.sun, 0.8) && close(h.fish, 1.2));
    let c = factors(Sunny, false, true);
    assert!(close(c.sun, 2.56) && close(c.fly, 0.8));
}

#[test]
fn weather_times_rhythm_composition() {
    let plain = think_bands(0.5, 12, None);
    let thunder = think_bands(0.5, 12, Some(factors(Thunder, false, false)));
    assert!(close(thunder.k, plain.k * 0.3));
    assert_eq!(thunder.widths[BAND_FLY], 0.0);
    assert_eq!(thunder.widths[BAND_FISH], 0.0);
    assert_eq!(thunder.widths[BAND_DART], 0.0);
    assert!(thunder.sleep_share > 50.0);
    let rain = think_bands(0.5, 12, Some(factors(RainLight, false, false)));
    assert!(close(rain.widths[BAND_FLY], 7.0 * 0.7));
    assert!(close(rain.widths[BAND_PERCH], 6.0 * 1.3));
    let snow = think_bands(0.5, 12, Some(factors(SnowLight, false, false)));
    assert_eq!(snow.walk_end, 19); // walk×0.8:21→19
    for h in [3, 8, 12, 19, 23] {
        for m in [Sunny, RainHeavy, Thunder, SnowLight, Wind, Fog] {
            let f = factors(m, m == Sunny, false);
            let p = think_bands(0.5, h, Some(f));
            let total = p.walk_end as f64 + p.widths.iter().sum::<f64>() * p.k + p.sleep_share;
            assert!((total - 100.0).abs() <= 0.01 || (p.sleep_share == 0.0 && total >= 100.0), "h={h} total={total}");
        }
    }
}

#[test]
fn weather_qw_is_new_api_cases() {
    assert!(qw_is_new_api("p663yvpkgn.re.qweatherapi.com"));
    assert!(qw_is_new_api("ABC.re.qweatherapi.com"));
    assert!(!qw_is_new_api("devapi.qweather.com"));
    assert!(!qw_is_new_api("geoapi.qweather.com"));
    assert!(!qw_is_new_api("qweatherapi.com"));
    assert!(!qw_is_new_api(""));
    assert!(!qw_is_new_api(""));
}

#[test]
fn weather_next_interval_contract() {
    // v1.7.18:失败 5 分钟重试契约(v1.7.13 曾只交了死变量,提交说明与实现脱节——锁死防回归)
    assert_eq!(next_interval_ms(true), 30 * 60 * 1000);
    assert_eq!(next_interval_ms(false), 5 * 60 * 1000);
}

// ── growth.test.mjs ──────────────────────────────────────────────

#[test]
fn growth_stage_boundaries() {
    assert_eq!(growth::stage_of(19), 0);
    assert_eq!(growth::stage_of(20), 1);
    assert_eq!(growth::stage_of(39), 1);
    assert_eq!(growth::stage_of(40), 2);
    assert_eq!(growth::stage_of(59), 2);
    assert_eq!(growth::stage_of(60), 3);
    assert_eq!(growth::stage_of(79), 3);
    assert_eq!(growth::stage_of(80), 4);
    assert_eq!(growth::stage_of(99), 4);
    assert_eq!(growth::stage_of(100), 5);
}

#[test]
fn growth_stage_out_of_range() {
    assert_eq!(growth::stage_of(-1), 0);
    assert_eq!(growth::stage_of(999), 5);
}

#[test]
fn growth_affection_chance_monotonic() {
    let ps: Vec<f64> = (0u8..=5).map(growth::affection_chance).collect();
    assert_eq!(ps[0], 0.0);
    for i in 1..ps.len() {
        assert!(ps[i] >= ps[i - 1]);
    }
    assert!(ps[5] <= 0.05);
}

#[test]
fn growth_menu_title_zh_en_and_hatch_suffix() {
    assert!(growth::menu_title(37, 0, true).contains("相识"));
    assert!(growth::menu_title(37, 0, true).contains("37/100"));
    assert!(growth::menu_title(37, 0, false).contains("37/100"));
    assert!(growth::menu_title(100, 0, true).contains("100/100"));
    assert!(growth::menu_title(100, 2, true).contains("已孵化×2"));
    assert!(growth::menu_title(40, 1, true).contains("已孵化×1"));
    assert!(growth::menu_title(40, 1, true).contains("熟悉"));
    assert!(!growth::menu_title(99, 0, true).contains("已孵化"));
}

#[test]
fn growth_feed_clock_rollback_does_not_lock() {
    let t0 = 2_000_000;
    assert!(growth::feed_allowed(t0, None));
    assert!(!growth::feed_allowed(t0 + 9 * 60_000, Some(t0)));
    assert!(growth::feed_allowed(t0 - 3_600_000, Some(t0)));
}

#[test]
fn growth_feed_cooldown_30_minutes() {
    assert_eq!(growth::FEED_COOLDOWN_MS, 30 * 60_000);
    let t0 = 1_000_000;
    assert!(growth::feed_allowed(t0, None));
    assert!(!growth::feed_allowed(t0 + 29 * 60_000, Some(t0)));
    assert!(growth::feed_allowed(t0 + growth::FEED_COOLDOWN_MS + 1000, Some(t0)));
}

#[test]
fn growth_pet_cooldown_60_seconds() {
    assert_eq!(growth::PET_COOLDOWN_MS, 60_000);
    let t0 = 1_000_000;
    assert!(growth::pet_allowed(t0, None));
    assert!(!growth::pet_allowed(t0 + 59_000, Some(t0)));
    assert!(growth::pet_allowed(t0 + 61_000, Some(t0)));
    assert!(growth::pet_allowed(t0 - 3_600_000, Some(t0)));
}

#[test]
fn growth_daily_cap() {
    assert_eq!(growth::cap_effective(5, 0), 5);
    assert_eq!(growth::cap_effective(25, growth::DAILY_CAP - 25), 25);
    assert_eq!(growth::cap_effective(5, growth::DAILY_CAP - 3), 3);
    assert_eq!(growth::cap_effective(5, growth::DAILY_CAP), 0);
    assert_eq!(growth::cap_effective(0, 0), 0);
}

#[test]
fn growth_hatch_resets_to_familiar() {
    assert_eq!(growth::HATCH_RESET_TO, 40);
    assert_eq!(growth::stage_of(growth::HATCH_RESET_TO), 2);
}

// ── lan.test.mjs ─────────────────────────────────────────────────

fn msg(kind: &str, name: &str) -> lan::LanMsg {
    lan::LanMsg { kind: kind.into(), name: name.into(), ..Default::default() }
}

#[test]
fn lan_round_trip_with_newline() {
    let s = lan::encode(&msg("PEEP", "翠鸟-3F2A")).unwrap();
    assert!(s.ends_with('\n'));
    let m = lan::decode(s.trim_end()).unwrap();
    assert_eq!(m.kind, "PEEP");
    assert_eq!(m.name, "翠鸟-3F2A");
}

#[test]
fn lan_rejects_bad_lines() {
    assert!(lan::decode("{\"t\":\"PWN\",\"v\":1}").is_none());
    assert!(lan::decode("{\"t\":\"PEEP\",\"v\":2}").is_none());
    assert!(lan::decode("{oops").is_none());
    assert!(lan::decode(&format!("{{\"t\":\"PEEP\",\"v\":1,\"x\":\"{}\"}}", "a".repeat(2000))).is_none());
    assert!(lan::encode(&msg("PEEP", &"a".repeat(2000))).is_none());
}

#[test]
fn lan_codename_format() {
    for i in 0..30u32 {
        let c = lan::codename(i * 4242);
        let hex = c.strip_prefix("翠鸟-").unwrap();
        assert_eq!(hex.len(), 4);
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase()));
    }
}

#[test]
fn lan_visit_cooldown_30_minutes() {
    assert!(lan::visit_allowed(1_000_000, None));
    assert!(!lan::visit_allowed(1_000_000 + 29 * 60_000, Some(1_000_000)));
    assert!(lan::visit_allowed(1_000_000 + 30 * 60_000 + 1, Some(1_000_000)));
    assert!(lan::visit_allowed(1_000_000 - 3_600_000, Some(1_000_000)));
}

#[test]
fn lan_types_whitelist() {
    // 旧前端断言的是 8 种——那是漏了 PAIR / UNPAIR 的漂移;Mac 侧一直是 10
    assert_eq!(lan::LAN_TYPES.len(), 10);
}

#[test]
fn lan_visit_cd_minutes_boundaries() {
    let t0 = 1_000_000;
    assert_eq!(lan::visit_cd_min(t0, None), 0);
    assert_eq!(lan::visit_cd_min(t0, Some(t0)), 30);
    assert_eq!(lan::visit_cd_min(t0 + 29 * 60_000 + 1, Some(t0)), 1);
    assert_eq!(lan::visit_cd_min(t0 + 29 * 60_000 + 1, Some(t0)), 1);
    assert_eq!(lan::visit_cd_min(t0 + 30 * 60_000, Some(t0)), 0);
    assert_eq!(lan::visit_cd_min(t0 + 31 * 60_000, Some(t0)), 0);
    // 脏存储(JS 的 NaN 落到 i64 时间戳上就是 0):按从未串过处理
    assert_eq!(lan::visit_cd_min(t0, Some(0)), 0);
}

#[test]
fn lan_answer_cooldown_10s() {
    assert_eq!(lan::LAN_ANSWER_COOLDOWN_MS, 10_000);
    let t0 = 5_000_000;
    assert!(lan::answer_cd_ok(t0, None));
    assert!(!lan::answer_cd_ok(t0 + 9_999, Some(t0)));
    assert!(lan::answer_cd_ok(t0 + 10_000, Some(t0)));
}

#[test]
fn lan_visitor_theme_fallback() {
    for t in lan::LAN_THEMES {
        assert_eq!(lan::visitor_theme(t, "flat"), t);
    }
    assert_eq!(lan::visitor_theme("../../../etc", "flat"), "flat");
    assert_eq!(lan::visitor_theme("", "ink"), "ink");
    assert_eq!(lan::visitor_theme("FLAT", "ink"), "ink");
}

// ── Windows lan.rs 里搬过来的纯函数测试(adapter_is_virtual 留在 lan.rs,它是 Windows 专属概念)──

#[test]
fn win_lan_hostname_from_mid() {
    assert_eq!(lan::hostname_from_mid("abcdef0123456789"), "kf-abcdef01.local.");
    // 曾用 &mid[..8] 切片:指纹过短会越界 panic;chars().take 任意输入安全
    assert_eq!(lan::hostname_from_mid("ab"), "kf-ab.local.");
    assert_eq!(lan::hostname_from_mid(""), "kf-.local.");
}

#[test]
fn win_lan_token_rules() {
    assert!(lan::token_ok(None, "anything"));
    assert!(lan::token_ok(Some("deadbeef"), "deadbeef"));
    assert!(!lan::token_ok(Some("deadbeef"), "baadf00d"));
    assert!(!lan::token_ok(Some("deadbeef"), ""));
}

#[test]
fn win_lan_clean_theme() {
    assert_eq!(lan::clean_theme("  neon "), "neon");
    assert_eq!(lan::clean_theme(&"x".repeat(40)).chars().count(), 32);
    assert_eq!(lan::clean_theme(""), "");
}

// ── 成长状态机(GrowthState)的口径:日期是本地日期序号,由壳给,核心不看系统时钟 ──

#[test]
fn mac_growth_state_machine() {
    let today = 20_741; // 2026-12-23(自 1970-01-01 起的天数)
    let tomorrow = today + 1;
    let mut g = GrowthState::new(95, 0, None, None, today, 0);
    assert_eq!(g.add(8, true, today), 5); // 95+8 钳到 100,生效 5;绕过日限的不计入每日获取量
    assert_eq!((g.intimacy, g.day_gain), (100, 0));
    assert!(g.should_hatch());
    g.mark_hatched();
    assert_eq!((g.intimacy, g.hatch_count, g.should_hatch()), (40, 1, false));
    g.intimacy = 10;
    assert_eq!(g.add(30, false, today), 30);
    assert_eq!(g.intimacy, 40);
    assert_eq!(g.add(5, false, today), 0);
    assert_eq!(g.day_gain, 30, "当日获取量要记在账上");
    assert_eq!(g.add(5, false, tomorrow), 5, "跨天后每日上限重置");
    assert_eq!(g.day_gain, 5);
    assert_eq!(g.day, tomorrow, "跨天的第一次加分把日期翻到今天");
    assert_eq!(g.intimacy, 45);
    assert!(g.feed_allowed(1_000_000));                       // 首喂
    assert!(!g.feed_allowed(1_000_000 + 29 * 60_000));        // t+29min 拒绝
    assert!(g.feed_allowed(1_000_000 + 30 * 60_000 + 1000));  // t+30min01s 放行
    assert!(g.pet_allowed(2_000_000));
    assert!(!g.pet_allowed(2_000_000 + 59_000));
    assert!(g.pet_allowed(2_000_000 + 61_000));
    let t0b = 3_000_000_000;   // 远在上一轮喂鱼冷却之后
    assert!(g.feed_allowed(t0b));
    assert!(g.feed_allowed(t0b - 3_600_000));
}
