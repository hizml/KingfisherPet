//! 脑的无头模拟测试。
//!
//! 三类:
//! 1. 长时程不变量:多个种子各跑若干虚拟小时,断言不出屏、不停摆、特效不堆积、成长不越界。
//! 2. 动作覆盖:每个动作都能被触发、能完整走完、走完后回到 idle 并排下一个 think。
//! 3. 契约细节:时长随动画速度缩放、被点击打断、栖窗跟随与飞走、查询超时兜底、确定性。

use std::collections::BTreeSet;

use kf_core::brain::sim::Sim;
use kf_core::brain::{
    clamp_val, Anim, Cue, DevAction, Event, MenuAction, Point, Rect, Screen, Settings, WeatherKind, WeatherNow,
    FEET_FROM_TOP, SIZE,
};

fn sim(seed: u64) -> Sim {
    Sim::new(seed, Sim::typical_screen(), 33)
}

/// 跑到条件满足为止;超时返回 false
fn until(sim: &mut Sim, cond: impl Fn(&Sim) -> bool, max_ms: i64) -> bool {
    let end = sim.now + max_ms;
    while sim.now < end {
        if cond(sim) {
            return true;
        }
        sim.step();
    }
    cond(sim)
}

/// 等脑闲下来(回到 idle 且不忙、不移动)
fn settle(sim: &mut Sim, max_ms: i64) -> bool {
    until(sim, |s| !s.brain.is_busy() && !s.brain.is_moving(), max_ms)
}

fn asserts_clean(s: &Sim, what: &str) {
    assert_eq!(s.stats.out_of_bounds, 0, "{what}:鸟出屏");
    assert_eq!(s.stats.growth_violations, 0, "{what}:成长状态越界");
    assert!(s.stats.max_effects_in_flight < 8, "{what}:同时在场的特效 {} 个", s.stats.max_effects_in_flight);
    assert_eq!(s.stats.idle_tick_side_effects, 0, "{what}:说好不用节拍的那一拍却干了活(壳已停表,命令会丢)");
    assert_eq!(s.stats.frozen_while_visible, 0, "{what}:鸟显示着却不要节拍(壳已停表,鸟会冻住)");
}

// ───────── 1. 长时程不变量 ─────────

#[test]
fn long_run_keeps_invariants_across_seeds() {
    for seed in 1..=6u64 {
        let mut s = sim(seed);
        s.launch(None);
        s.run(2 * 3600 * 1000);
        asserts_clean(&s, &format!("seed {seed}"));
        // 闲着却没有任何待办:每拍最多一个 tick 的空档
        assert!(s.stats.max_stall_ms <= 100, "seed {seed}:停摆 {} ms", s.stats.max_stall_ms);
        // 两小时里主要动作都该出现过
        for a in [Anim::Fly, Anim::Sing, Anim::Watch, Anim::Sun, Anim::Sleep, Anim::Walk, Anim::Poop, Anim::Happy] {
            assert!(s.entered(a) > 0, "seed {seed}:{} 一次都没出现", a.name());
        }
        assert!(s.stats.poops > 0, "seed {seed}:没拉过屎");
        assert!(s.stats.flights > 0);
    }
}

#[test]
fn same_seed_same_behaviour() {
    let script = |seed| {
        let mut s = sim(seed);
        s.launch(None);
        s.run(60_000);
        s.send(Event::Dev(DevAction::Fish));
        s.run(30_000);
        s.set_cursor(Point::new(200.0, 100.0));
        s.send(Event::Menu(MenuAction::CallOver));
        s.run(30_000);
        (s.stats.clone(), s.log.clone(), s.origin())
    };
    assert_eq!(script(99), script(99));
    assert_ne!(script(99), script(100));
}

#[test]
fn deep_night_sleeps_more_than_daytime() {
    // 一小时里睡着的时间占比
    let asleep_ms = |hour| {
        let mut s = sim(5);
        s.world.hour = hour;
        s.launch(None);
        let end = s.now + 3600 * 1000;
        let mut asleep = 0i64;
        while s.now < end {
            s.step();
            if s.brain.anim() == Anim::Sleep {
                asleep += s.step_ms;
            }
        }
        asserts_clean(&s, "昼夜");
        asleep
    };
    assert!(asleep_ms(3) > asleep_ms(12) * 3, "深夜睡着的时间应远多于白天");
}

#[test]
fn tiny_screen_does_not_panic_or_escape() {
    // 工作区比鸟窗还窄:所有随机区间都倒挂
    let tiny = Screen { w: 120.0, h: 90.0, visible: Rect::new(0.0, 10.0, 120.0, 70.0) };
    let mut s = Sim::new(3, tiny, 33);
    s.launch(None);
    s.run(10 * 60_000);
    asserts_clean(&s, "小屏");
    assert!(s.stats.max_stall_ms <= 100);
}

// ───────── 2. 动作覆盖 ─────────

#[test]
fn launch_hatches_and_starts_thinking() {
    let mut s = sim(1);
    s.launch(None);
    assert_eq!(s.stats.cues_hatch, 1);
    assert!(s.brain.is_on_screen());
    assert_eq!(s.brain.anim(), Anim::Egg);
    // 破壳 1.4 秒后回 idle 并开始自主活动
    assert!(settle(&mut s, 3000));
    assert_eq!(s.brain.anim(), Anim::Idle);
    // 右下角:脚踩 Dock 顶
    let g = s.world.screen.ground();
    assert!((s.origin().y - (g - FEET_FROM_TOP)).abs() < 0.5);
    asserts_clean(&s, "启动");
}

#[test]
fn launch_restores_saved_position_only_if_valid() {
    let mut a = sim(1);
    a.launch(Some(Point::new(300.0, 400.0)));
    assert!((a.origin().x - 300.0).abs() < 0.5);
    // 屏外的旧位置:先钳回可见区,钳完的中点还在屏内就用它(与原实现一致)
    let mut b = sim(1);
    b.launch(Some(Point::new(5000.0, -900.0)));
    assert!((b.origin().x - (1440.0 - SIZE)).abs() < 0.5, "{:?}", b.origin());
    assert!((b.origin().y - 25.0).abs() < 0.5, "{:?}", b.origin());
}

#[test]
fn click_is_shy_then_resumes() {
    let mut s = sim(2);
    s.launch(None);
    settle(&mut s, 3000);
    let before = s.stats.sounds;
    s.send(Event::Click);
    assert_eq!(s.brain.anim(), Anim::Happy);
    assert_eq!(s.stats.sounds, before + 1);
    // 抚摸计分(+1,60 秒冷却)
    assert_eq!(s.brain.growth().intimacy, 1);
    s.send(Event::Click);
    assert_eq!(s.brain.growth().intimacy, 1, "冷却内的点击不计分");
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Idle && !s.brain.is_busy(), 1500));
    asserts_clean(&s, "点击");
}

#[test]
fn fishing_dives_splashes_eats_and_poops() {
    let mut s = sim(3);
    s.launch(None);
    settle(&mut s, 3000);
    // 25% 变成觅食:多试几次把两条路都走到
    let mut tries = 0;
    let mut meals_pooped = 0;
    let mut meals_cancelled = 0;
    let mut idle_without_poop = 0;
    while (s.stats.splashes == 0 || s.entered(Anim::Forage) == 0 || meals_pooped < 3) && tries < 60 {
        let dives0 = s.entered(Anim::Dive);
        s.send(Event::Dev(DevAction::Fish));
        assert!(until(&mut s, |s| s.brain.anim() == Anim::Dive || s.brain.anim() == Anim::Forage, 3000));
        let was_fishing = s.entered(Anim::Dive) > dives0;
        assert!(settle(&mut s, 8000));
        tries += 1;
        if !was_fishing {
            continue; // 觅食(叼虫)不排屎,只有捕鱼才排
        }
        // 饭吃完后有两种结局(与原实现一致):排下的那坨屎在 4–7 秒后落地;
        // 或者在此之前 think 选了个动作,把它取消掉(发呆不取消)。
        let t0 = s.now;
        let poops0 = s.stats.poops;
        let mut stayed_idle = true;
        while s.now - t0 < 8000 {
            s.step();
            if s.stats.poops > poops0 {
                break;
            }
            if s.brain.anim() != Anim::Idle && s.brain.anim() != Anim::Poop {
                stayed_idle = false;
                break;
            }
        }
        if s.stats.poops > poops0 {
            meals_pooped += 1;
        } else if stayed_idle {
            idle_without_poop += 1; // 一直发呆了 8 秒还没拉:排屎丢了
        } else {
            meals_cancelled += 1;
        }
        if s.stats.poops > poops0 || !stayed_idle {
            settle(&mut s, 5000);
        }
    }
    assert!(s.stats.splashes > 0, "没捕到鱼");
    assert!(s.entered(Anim::Forage) > 0, "没走过觅食");
    assert!(s.entered(Anim::Hover) > 0 && s.entered(Anim::FlyFish) > 0 && s.entered(Anim::Eat) > 0);
    assert_eq!(idle_without_poop, 0, "有 {} 顿饭吃完一直发呆却没拉屎", idle_without_poop);
    assert!(meals_pooped >= 3, "吃完 fish 后从没拉过({} 次被下一个动作取消)", meals_cancelled);
    // 自发捕鱼 +1
    assert!(s.brain.growth().intimacy >= 1);
    asserts_clean(&s, "捕鱼");
}

#[test]
fn feeding_scores_only_after_cooldown() {
    let mut s = sim(4);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Dev(DevAction::Feed));
    assert_eq!(s.brain.anim(), Anim::Eat);
    assert_eq!(s.brain.growth().intimacy, kf_core::growth::FEED_GAIN);
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Happy, 2000));
    assert!(settle(&mut s, 2000));
    s.send(Event::Dev(DevAction::Feed));
    assert_eq!(s.brain.growth().intimacy, kf_core::growth::FEED_GAIN, "冷却内只播吃不给分");
    assert_eq!(s.brain.anim(), Anim::Eat);
    asserts_clean(&s, "喂鱼");
}

#[test]
fn simple_stage_actions_complete() {
    let mut s = sim(5);
    s.launch(None);
    settle(&mut s, 3000);
    let cases: [(DevAction, Anim); 6] = [
        (DevAction::Sleep, Anim::Sleep),
        (DevAction::Sun, Anim::Sun),
        (DevAction::Puff, Anim::Puff),
        (DevAction::Shiver, Anim::Shiver),
        (DevAction::Poop, Anim::Poop),
        (DevAction::Visit, Anim::Fly),
    ];
    for (act, anim) in cases {
        s.send(Event::Dev(act));
        assert_eq!(s.brain.anim(), anim, "{act:?}");
        assert!(settle(&mut s, 12_000), "{act:?} 没走完");
        assert_eq!(s.brain.anim(), Anim::Idle, "{act:?}");
    }
    assert!(s.stats.zzs > 0, "打盹没飘 zzz");
    assert!(s.stats.suns > 0);
    assert!(s.stats.poops > 0);
    assert!(s.stats.moods >= 2);
    assert!(s.entered(Anim::Watch) > 0, "主动来访要停下来看你一眼");
    asserts_clean(&s, "原地动作");
}

#[test]
fn hide_and_shake_are_the_weather_reactions() {
    let mut s = sim(6);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Dev(DevAction::Hide));
    // 先问壳"最前面的窗口"再决定去哪:下一拍才进 hide
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Hide, 2000), "没躲雨");
    assert_eq!(s.stats.rains, 1, "躲雨时天上要有雨");
    assert!(settle(&mut s, 12_000));
    s.send(Event::Dev(DevAction::Shake));
    assert_eq!(s.brain.anim(), Anim::Shake);
    assert_eq!(s.stats.droplets, 1);
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Happy, 2000));
    asserts_clean(&s, "躲雨抖水");
}

#[test]
fn visitor_pass_makes_bird_answer_with_a_song() {
    let mut s = sim(7);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Dev(DevAction::Visitor));
    assert_eq!(s.stats.visitor_passes, 1);
    // 停稳之前不唱
    assert_eq!(s.entered(Anim::Sing), 0);
    assert!(until(&mut s, |s| s.entered(Anim::Sing) > 0, 6000), "访客停稳后本鸟没应答");
    assert!(settle(&mut s, 4000));
    asserts_clean(&s, "访客");
}

#[test]
fn hatch_event_lays_egg_then_child_flies() {
    let mut s = sim(8);
    s.launch(None);
    settle(&mut s, 3000);
    let mut g = s.brain.growth().clone();
    g.intimacy = 100;
    s.brain.override_growth(g);
    s.send(Event::Dev(DevAction::Hatch));
    // 结算:计数 +1、亲密度回落「熟悉」40
    assert_eq!(s.brain.growth().hatch_count, 1);
    assert_eq!(s.brain.growth().intimacy, kf_core::growth::HATCH_RESET_TO);
    assert_eq!(s.brain.anim(), Anim::Poop, "先蹲姿");
    assert!(until(&mut s, |s| s.stats.egg_wobbles == 1, 3000), "没下蛋");
    assert_eq!(s.brain.anim(), Anim::Watch, "盯着蛋");
    assert!(until(&mut s, |s| s.stats.child_flights == 1, 5000), "小鸟没破壳");
    assert!(settle(&mut s, 4000));
    asserts_clean(&s, "孵化");
}

#[test]
fn think_triggers_hatch_when_growth_is_full() {
    let mut s = sim(9);
    s.launch(None);
    settle(&mut s, 3000);
    let mut g = s.brain.growth().clone();
    g.intimacy = 100;
    s.brain.override_growth(g);
    assert!(until(&mut s, |s| s.stats.child_flights == 1, 15_000), "满级后 think 没触发孵化");
}

#[test]
fn peck_bursts_and_can_crack() {
    let mut s = sim(10);
    s.launch(None);
    settle(&mut s, 3000);
    let mut tries = 0;
    while s.stats.cracks == 0 && tries < 60 {
        let pecks = s.entered(Anim::Peck);
        s.send(Event::Menu(MenuAction::Peck));
        assert!(until(&mut s, |s| s.brain.anim() == Anim::Peck, 1000));
        assert!(s.entered(Anim::Peck) > pecks);
        assert!(settle(&mut s, 5000));
        tries += 1;
    }
    assert!(s.stats.cracks > 0, "啄了 {tries} 次都没裂(概率 12%)");
    // 关掉啄屏开关:think 不再选啄
    s.world.settings.peck_screen = false;
    let before = s.entered(Anim::Peck);
    s.run(10 * 60_000);
    assert_eq!(s.entered(Anim::Peck), before);
    asserts_clean(&s, "啄屏");
}

#[test]
fn walk_happens_on_the_ground_and_leaves_other_actions_alone() {
    let mut s = sim(11);
    s.launch(None);
    settle(&mut s, 3000);
    assert!(until(&mut s, |s| s.entered(Anim::Walk) > 0, 600_000), "在地上十分钟都没走一步");
    // 走路时高度不变
    asserts_clean(&s, "走路");
}

#[test]
fn show_hide_round_trip() {
    let mut s = sim(12);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Menu(MenuAction::ToggleVisibility));
    assert_eq!(s.brain.anim(), Anim::Dead);
    assert!(until(&mut s, |s| s.brain.is_moving(), 1000), "死掉后没往下掉");
    assert!(until(&mut s, |s| s.stats.cues_hidden == 1, 3000), "死掉后没掉出屏幕");
    assert!(!s.brain.is_on_screen());
    // 隐藏期间不响应动作
    s.send(Event::Menu(MenuAction::CallOver));
    assert_eq!(s.brain.anim(), Anim::Dead);
    // 隐藏期间不空转:一分钟内零特效零移动
    let (e, m) = (s.stats.effects, s.stats.moves);
    s.run(60_000);
    assert_eq!((s.stats.effects, s.stats.moves), (e, m));
    s.send(Event::Menu(MenuAction::ToggleVisibility));
    assert_eq!(s.stats.cues_hatch, 2);
    assert!(s.brain.is_on_screen());
    assert!(settle(&mut s, 3000));
    asserts_clean(&s, "显示隐藏");
}

#[test]
fn call_over_flies_to_the_cursor() {
    let mut s = sim(13);
    s.launch(None);
    settle(&mut s, 3000);
    s.set_cursor(Point::new(400.0, 300.0));
    s.send(Event::Menu(MenuAction::CallOver));
    assert_eq!(s.brain.anim(), Anim::Fly);
    assert!(settle(&mut s, 2500));
    // 目标 x = 光标 x − 半个鸟窗;y 是工作区 55% 高
    let g = s.world.screen.ground();
    let ty = g - s.world.screen.visible.h * 0.55 - SIZE;
    assert!((s.origin().x - (400.0 - SIZE / 2.0)).abs() < 1.0, "{:?}", s.origin());
    assert!((s.origin().y - ty).abs() < 1.0, "{:?} vs {ty}", s.origin());
    asserts_clean(&s, "召唤");
}

#[test]
fn user_sing_does_not_broadcast_but_spontaneous_does() {
    let mut s = sim(14);
    s.world.settings.lan_enabled = true;
    s.world.settings.lan_duet = true;
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Menu(MenuAction::Sing));
    assert_eq!(s.brain.anim(), Anim::Sing);
    assert_eq!(s.stats.lan_peeps, 0, "用户点唱不联动邻居");
    assert!(settle(&mut s, 3000));
    // think 自己选的唱才广播;关掉对唱后又不广播
    assert!(until(&mut s, |s| s.stats.lan_peeps > 0, 10 * 60_000), "自发鸣唱没广播");
    s.world.settings.lan_duet = false;
    let n = s.stats.lan_peeps;
    assert!(until(&mut s, |s| s.entered(Anim::Sing) > 3, 10 * 60_000));
    assert_eq!(s.stats.lan_peeps, n, "关掉对唱后仍广播");
}

#[test]
fn lan_events_answer_visit_and_gift() {
    let mut s = sim(15);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::LanPeep);
    assert_eq!(s.stats.notes, 1, "对唱应答要出音符");
    s.send(Event::LanVisit { name: "翠鸟-ABCD".into(), theme: "ink".into() });
    assert_eq!(s.stats.toasts, 1);
    assert_eq!(s.stats.visitor_passes, 1);
    // 访客停稳 → 本鸟应答一声
    assert!(until(&mut s, |s| s.stats.notes >= 2, 6000));
    let intimacy = s.brain.growth().intimacy;
    s.send(Event::LanFish { name: "翠鸟-ABCD".into() });
    assert_eq!(s.brain.anim(), Anim::Eat);
    assert_eq!(s.brain.growth().intimacy, intimacy + 2);
    assert_eq!(s.stats.toasts, 2);
    assert!(settle(&mut s, 4000));
    asserts_clean(&s, "局域网");
}

#[test]
fn lan_depart_flies_out_and_returns_to_you() {
    let mut s = sim(16);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::LanDepart);
    assert_eq!(s.brain.anim(), Anim::Fly);
    assert!(until(&mut s, |s| s.stats.cues_away == 1, 2000));
    assert!(!s.brain.is_on_screen());
    // 离家期间菜单不响应
    s.send(Event::Menu(MenuAction::Sing));
    assert!(!s.brain.is_on_screen());
    assert!(until(&mut s, |s| s.stats.cues_return == 1, 10_000), "4 秒后没回家");
    assert!(s.brain.is_on_screen());
    assert_eq!(s.brain.anim(), Anim::Fly, "回来直接飞到你身边");
    assert!(settle(&mut s, 3000));
    asserts_clean(&s, "串门");
}

#[test]
fn lan_depart_waits_while_dnd_then_returns() {
    let mut s = sim(17);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::LanDepart);
    assert!(until(&mut s, |s| s.stats.cues_away == 1, 2000));
    // 离家期间进了全屏:回家要等
    s.send(Event::Dnd { on: true, active: false });
    s.run(10_000);
    assert_eq!(s.stats.cues_return, 0, "勿扰中不该回家");
    s.send(Event::Dnd { on: false, active: false });
    assert!(until(&mut s, |s| s.stats.cues_return == 1, 5000), "勿扰解除后没回家");
    asserts_clean(&s, "串门遇勿扰");
}

#[test]
fn dnd_hides_everything_and_restores() {
    let mut s = sim(18);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Dev(DevAction::Sleep));
    assert!(s.brain.is_busy());
    s.send(Event::Dnd { on: true, active: true });
    assert!(s.brain.is_dnd());
    assert_eq!(s.stats.cues_dnd_enter, 1);
    assert!(!s.brain.is_busy(), "勿扰中动作要清空");
    // 勿扰期间不产生任何可见演出
    let (e, m, sfx) = (s.stats.effects, s.stats.moves, s.stats.sounds);
    s.run(30_000);
    assert_eq!((s.stats.effects, s.stats.moves, s.stats.sounds), (e, m, sfx));
    s.send(Event::Menu(MenuAction::CallOver));
    assert_eq!(s.stats.moves, m, "勿扰中菜单不响应");
    s.send(Event::Dnd { on: false, active: true });
    assert_eq!(s.stats.cues_dnd_exit, 1);
    assert!(!s.brain.is_dnd());
    assert!(s.brain.is_on_screen());
    assert!(settle(&mut s, 2000));
    // 之后恢复自主活动
    assert!(until(&mut s, |s| s.stats.moves > m, 60_000));
    asserts_clean(&s, "勿扰");
}

#[test]
fn dnd_exit_while_hidden_keeps_bird_hidden() {
    let mut s = sim(19);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Menu(MenuAction::ToggleVisibility));
    assert!(until(&mut s, |s| !s.brain.is_on_screen(), 3000));
    s.send(Event::Dnd { on: true, active: false });
    s.send(Event::Dnd { on: false, active: false });
    assert!(!s.brain.is_dnd());
    assert!(!s.brain.is_on_screen(), "本来就隐藏着,勿扰退出不该把鸟拉出来");
    let m = s.stats.moves;
    s.run(30_000);
    assert_eq!(s.stats.moves, m, "隐藏的鸟不空转");
}

#[test]
fn lock_and_unlock_with_a_lie_in() {
    let mut s = sim(20);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::UserAway { system_sleep: false });
    assert!(s.brain.is_user_sleeping());
    assert_eq!(s.brain.anim(), Anim::Sleep);
    // 锁屏期间不飘 zzz、不排 think
    let (z, m) = (s.stats.zzs, s.stats.moves);
    s.run(20_000);
    assert_eq!((s.stats.zzs, s.stats.moves), (z, m));
    s.send(Event::UserBack);
    assert!(until(&mut s, |s| s.stats.cues_resume_frames == 1, 500));
    // 赖床 2–4 秒(有 zzz),然后醒来恢复活动
    assert!(until(&mut s, |s| s.stats.zzs > z, 2000), "唤醒后该飘 zzz");
    assert!(until(&mut s, |s| !s.brain.is_user_sleeping(), 6000));
    assert!(until(&mut s, |s| s.stats.moves > m, 60_000));
    asserts_clean(&s, "锁屏");
}

#[test]
fn system_sleep_suspends_everything_until_wake() {
    let mut s = sim(21);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Dev(DevAction::Fish));
    s.run(500); // 飞到一半
    s.send(Event::UserAway { system_sleep: true });
    assert!(s.brain.is_user_sleeping());
    // 系统睡眠期间时间照走也不许有任何动作(没有待处理定时器可补发)
    let (e, m, sfx) = (s.stats.effects, s.stats.moves, s.stats.sounds);
    s.run(3600 * 1000);
    assert_eq!((s.stats.effects, s.stats.moves, s.stats.sounds), (e, m, sfx));
    s.send(Event::UserBack);
    assert!(until(&mut s, |s| !s.brain.is_user_sleeping(), 6000));
    assert!(until(&mut s, |s| s.stats.moves > m, 60_000), "唤醒后没恢复活动");
    asserts_clean(&s, "系统睡眠");
}

#[test]
fn click_during_a_flight_interrupts_it() {
    let mut s = sim(22);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Dev(DevAction::Visit));
    assert!(s.brain.is_moving());
    s.run(300);
    s.send(Event::Click);
    assert_eq!(s.brain.anim(), Anim::Happy);
    assert!(!s.brain.is_moving(), "点击要打断飞行");
    assert!(settle(&mut s, 2000));
    asserts_clean(&s, "打断");
}

#[test]
fn force_idle_recovers_from_anything() {
    let mut s = sim(23);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::UserAway { system_sleep: true });
    s.send(Event::ForceIdle);
    assert!(!s.brain.is_user_sleeping());
    assert_eq!(s.brain.anim(), Anim::Idle);
    assert!(!s.brain.is_busy());
    let m = s.stats.moves;
    assert!(until(&mut s, |s| s.stats.moves > m, 60_000));
    asserts_clean(&s, "熔断");
}

#[test]
fn screen_change_clamps_bird_back() {
    let mut s = sim(24);
    s.launch(None);
    settle(&mut s, 3000);
    s.world.origin = Point::new(1300.0, 700.0);
    s.world.screen = Screen { w: 800.0, h: 600.0, visible: Rect::new(0.0, 25.0, 800.0, 530.0) };
    s.send(Event::ScreenChanged);
    assert!(s.origin().x <= 800.0 - SIZE + 0.5, "{:?}", s.origin());
    assert!(s.origin().y <= s.world.screen.ground() - FEET_FROM_TOP + 0.5);
    asserts_clean(&s, "换屏");
}

#[test]
fn landing_outside_a_changed_screen_is_clamped_back() {
    let mut s = sim(28);
    s.launch(None);
    settle(&mut s, 3000);
    // 召唤到最右边,飞到一半屏幕从 1440 宽变成 800 宽:原落点(1280)在屏外
    s.set_cursor(Point::new(1400.0, 500.0));
    s.send(Event::Menu(MenuAction::CallOver));
    assert!(s.brain.is_moving());
    s.run(300);
    let screen = Screen { w: 800.0, h: 600.0, visible: Rect::new(0.0, 25.0, 800.0, 530.0) };
    s.world.screen = screen;
    assert!(until(&mut s, |s| !s.brain.is_moving(), 3000), "飞行没结束");
    assert!(s.origin().x <= screen.visible.x + screen.visible.w - SIZE + 0.5, "落在屏外了:{:?}", s.origin());
    assert!(s.origin().y <= screen.ground() - FEET_FROM_TOP + 0.5, "{:?}", s.origin());
    // 之后按新屏幕的尺寸继续活动
    assert!(until(&mut s, |s| s.stats.moves >= 2, 60_000));
    asserts_clean(&s, "换屏途中落地");
}

#[test]
fn wants_tick_tells_the_shell_when_it_can_stop_its_timer() {
    let mut s = sim(29);
    assert!(!s.brain.wants_tick(), "没启动:不用节拍");
    s.launch(None);
    assert!(s.brain.wants_tick(), "破壳中");
    settle(&mut s, 3000);
    assert!(s.brain.wants_tick(), "闲着也要节拍:下一个动作靠它到点");

    // 拖拽中:什么都没排,不用节拍;松手才重新开始
    s.send(Event::DragBegin);
    assert!(!s.brain.wants_tick(), "拖拽中不该空转");
    s.drop_at(s.origin());
    assert!(s.brain.wants_tick());

    // 勿扰:全停;退出后恢复
    s.send(Event::Dnd { on: true, active: true });
    assert!(!s.brain.wants_tick());
    s.send(Event::Dnd { on: false, active: true });
    assert!(s.brain.wants_tick());

    // 锁屏:全停;用户回来后要节拍走赖床那 2–4 秒
    s.send(Event::UserAway { system_sleep: false });
    assert!(!s.brain.wants_tick(), "锁屏期间不该空转");
    s.send(Event::UserBack);
    assert!(s.brain.wants_tick(), "赖床计时");
    assert!(until(&mut s, |s| !s.brain.is_user_sleeping(), 6000));
    assert!(s.brain.wants_tick());

    // 系统睡眠:全停
    s.send(Event::UserAway { system_sleep: true });
    assert!(!s.brain.wants_tick());
    s.send(Event::UserBack);
    assert!(until(&mut s, |s| !s.brain.is_user_sleeping(), 6000));

    // 隐藏:全停
    s.send(Event::Menu(MenuAction::ToggleVisibility));
    assert!(until(&mut s, |s| !s.brain.is_on_screen(), 3000));
    assert!(!s.brain.wants_tick(), "隐藏的鸟不该空转");
    s.send(Event::Menu(MenuAction::ToggleVisibility));
    assert!(s.brain.wants_tick());

    // 串门离家:鸟不在屏上,但回家计时必须一直走
    settle(&mut s, 3000);
    s.send(Event::LanDepart);
    assert!(until(&mut s, |s| s.stats.cues_away == 1, 2000));
    assert!(!s.brain.is_on_screen());
    assert!(s.brain.wants_tick(), "离家期间停表 = 鸟永远回不了家");
    assert!(until(&mut s, |s| s.stats.cues_return == 1, 10_000));
    asserts_clean(&s, "节拍开关");
}

#[test]
fn lan_depart_waits_for_the_user_to_come_back() {
    let mut s = sim(30);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::LanDepart);
    assert!(until(&mut s, |s| s.stats.cues_away == 1, 2000));
    // 离家期间用户锁屏走了:黑屏上不放鸟、不出声、不解除静音
    s.send(Event::UserAway { system_sleep: false });
    assert!(s.brain.is_user_sleeping());
    assert!(s.brain.wants_tick(), "串门的计时还要走");
    let before = (s.stats.cues_return, s.stats.sounds, s.stats.mutes_off);
    s.run(30_000);
    assert_eq!(
        (s.stats.cues_return, s.stats.sounds, s.stats.mutes_off),
        before,
        "锁屏期间不该回家 / 出声 / 解除静音"
    );
    assert!(!s.brain.is_on_screen());
    s.send(Event::UserBack);
    assert!(until(&mut s, |s| s.stats.cues_return == 1, 10_000), "用户回来后没回家");
    assert!(s.brain.is_on_screen());
    assert!(settle(&mut s, 3000));
    asserts_clean(&s, "锁屏期间串门");
}

// ───────── 栖窗 ─────────

#[test]
fn drop_snaps_onto_window_and_follows_it() {
    let mut s = sim(25);
    s.launch(None);
    settle(&mut s, 3000);
    let win = s.add_window(Rect::new(300.0, 200.0, 500.0, 400.0));
    s.send(Event::DragBegin);
    assert!(s.brain.is_dragging());
    s.send(Event::DragMove { origin: Point::new(470.0, 60.0) });
    s.drop_at(Point::new(470.0, 60.0));
    assert!(!s.brain.is_dragging());
    assert!(s.brain.on_window(), "窗口上沿 ±70 内松手要吸附");
    assert!((s.origin().y - (200.0 - FEET_FROM_TOP)).abs() < 0.5, "脚要精确踩在窗台上");
    // 窗口被拖动:鸟按位移增量跟着走
    s.move_window(win, Rect::new(360.0, 200.0, 500.0, 400.0));
    assert!(until(&mut s, |s| (s.origin().x - 530.0).abs() < 0.5, 500), "鸟没跟着窗口走:{:?}", s.origin());
    // 窗口停了 0.6 秒后恢复正常思考(跟随期间 think 推迟)
    assert!(until(&mut s, |s| s.stats.moves > 0, 15_000), "窗口停下后没恢复自主活动");
    asserts_clean(&s, "吸附跟随");
}

#[test]
fn bird_flies_away_when_perched_window_disappears() {
    let mut s = sim(26);
    s.launch(None);
    settle(&mut s, 3000);
    let win = s.add_window(Rect::new(300.0, 200.0, 500.0, 400.0));
    s.send(Event::DragBegin);
    s.drop_at(Point::new(470.0, 60.0));
    assert!(s.brain.on_window());
    s.run(1000);
    s.remove_window(win);
    assert!(until(&mut s, |s| !s.brain.on_window(), 1500), "窗口没了鸟还赖着");
    assert!(until(&mut s, |s| s.stats.flights > 0, 1000), "窗口没了要飞走");
    assert!(settle(&mut s, 4000));
    asserts_clean(&s, "栖窗消失");
}

#[test]
fn bird_flies_away_when_covered_by_another_window() {
    let mut s = sim(27);
    s.launch(None);
    settle(&mut s, 3000);
    let win = s.add_window(Rect::new(300.0, 200.0, 500.0, 400.0));
    s.send(Event::DragBegin);
    s.drop_at(Point::new(470.0, 60.0));
    assert!(s.brain.on_window());
    s.run(300);
    // 没被盖住:一直在
    s.run(3000);
    assert!(s.brain.on_window(), "没被盖住却飞走了");
    // 另一个窗口盖到脚上(放在最前面)
    let cover = s.add_window(Rect::new(450.0, 150.0, 300.0, 300.0));
    let flights = s.stats.flights;
    assert!(until(&mut s, |s| !s.brain.on_window(), 4000), "被盖住了还赖着");
    assert!(s.stats.flights > flights, "被盖住要飞走");
    assert!(settle(&mut s, 4000));
    s.remove_window(cover);
    s.remove_window(win);
    asserts_clean(&s, "栖窗被盖");
}

#[test]
fn perch_window_lands_on_front_window() {
    let mut s = sim(28);
    s.launch(None);
    settle(&mut s, 3000);
    s.add_window(Rect::new(200.0, 300.0, 600.0, 400.0));
    s.send(Event::Menu(MenuAction::Perch));
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Fly, 1000), "没起飞");
    assert!(until(&mut s, |s| s.brain.on_window(), 3000), "没停到窗口上");
    let r = Rect::new(200.0, 300.0, 600.0, 400.0);
    assert!((s.origin().x - (r.mid_x() - SIZE / 2.0)).abs() < 1.0, "{:?}", s.origin());
    assert!((s.origin().y - (r.y - FEET_FROM_TOP)).abs() < 1.0, "{:?}", s.origin());
    assert!(settle(&mut s, 2000));
    asserts_clean(&s, "停窗");
}

#[test]
fn too_tall_window_is_skipped() {
    let mut s = sim(29);
    s.launch(None);
    settle(&mut s, 3000);
    // 窗口上沿离屏顶只有 20:脚踩上去头会出屏
    s.add_window(Rect::new(200.0, 20.0, 600.0, 400.0));
    s.send(Event::Menu(MenuAction::Perch));
    assert!(until(&mut s, |s| s.stats.flights > 0, 1000), "太高的窗口不该停,该飞走");
    assert!(settle(&mut s, 4000));
    assert!(!s.brain.on_window());
    asserts_clean(&s, "过高窗口");
}

#[test]
fn queries_without_answer_do_not_strand_the_bird() {
    let mut s = sim(30);
    s.answer_queries = false;
    s.launch(None);
    settle(&mut s, 3000);
    s.add_window(Rect::new(200.0, 300.0, 600.0, 400.0));
    // 没人回答"最前面的窗口":按没有处理,照常想下一个动作
    s.send(Event::Menu(MenuAction::Perch));
    s.run(5000);
    assert!(s.stats.max_stall_ms <= 1500, "查询没回答后鸟停摆了 {} ms", s.stats.max_stall_ms);
    let m = s.stats.moves;
    assert!(until(&mut s, |s| s.stats.moves > m, 60_000));
    // 躲雨同理:没有可栖窗口就原地上方躲
    s.send(Event::Dev(DevAction::Hide));
    assert!(until(&mut s, |s| s.stats.rains > 0, 3000), "查询没回答就不躲雨了");
    asserts_clean(&s, "查询超时");
}

// ───────── 天气 ─────────

fn weather(main: WeatherKind, alerts: &[u64]) -> Event {
    Event::Weather(Some(WeatherNow { main, hot: false, cold: false, alert_ids: alerts.to_vec() }))
}

#[test]
fn weather_transitions_fire_each_easter_egg_once() {
    let mut s = sim(31);
    s.launch(None);
    settle(&mut s, 3000);
    // 雨 → 晴:抖水出关
    s.send(weather(WeatherKind::RainHeavy, &[]));
    s.send(weather(WeatherKind::Sunny, &[]));
    assert_eq!(s.stats.droplets, 1);
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Happy, 2000));
    // 同一次迁移再报一遍:不重复触发
    settle(&mut s, 2000);
    s.send(weather(WeatherKind::RainHeavy, &[]));
    s.send(weather(WeatherKind::Overcast, &[]));
    assert_eq!(s.stats.droplets, 1, "2 小时冷却内不该连发");
    // → 初雪:好奇张望
    s.send(weather(WeatherKind::SnowLight, &[]));
    assert_eq!(s.brain.anim(), Anim::Watch);
    assert!(settle(&mut s, 4000));
    // → 雷暴:飞去躲雨
    s.send(weather(WeatherKind::Thunder, &[]));
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Hide, 3000), "雷暴没躲雨");
    assert!(settle(&mut s, 12_000));
    // 预警首现 → 躲;全部解除 → 抖水
    s.send(weather(WeatherKind::Thunder, &[11]));
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Hide, 3000), "预警首现没躲");
    assert!(settle(&mut s, 12_000));
    s.send(weather(WeatherKind::Thunder, &[]));
    assert_eq!(s.stats.droplets, 2, "预警解除没抖水");
    asserts_clean(&s, "天气迁移");
}

#[test]
fn weather_loss_resets_factors_without_fire() {
    let mut s = sim(32);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(weather(WeatherKind::RainHeavy, &[]));
    s.send(Event::Weather(None)); // 查询失败:静默降级
    assert_eq!(s.stats.droplets, 0, "丢失天气不该算成'雨停'");
    // 恢复后不从旧档算迁移
    s.send(weather(WeatherKind::Sunny, &[]));
    assert_eq!(s.stats.droplets, 0);
    asserts_clean(&s, "天气丢失");
}

#[test]
fn cold_weather_makes_bird_shiver() {
    let mut s = sim(33);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Weather(Some(WeatherNow { main: WeatherKind::SnowHeavy, hot: false, cold: true, alert_ids: vec![] })));
    let moods = s.stats.moods;
    assert!(until(&mut s, |s| s.stats.moods > moods && s.brain.anim() == Anim::Shiver, 10 * 60_000), "冷天不寒颤");
    assert!(s.stats.snows > 0, "雪天寒颤要飘雪幕");
    asserts_clean(&s, "寒颤");
}

// ───────── 3. 契约细节 ─────────

#[test]
fn durations_shrink_with_animation_speed() {
    let elapsed = |speed| {
        let mut s = sim(34);
        s.world.settings.speed = speed;
        s.launch(None);
        settle(&mut s, 5000);
        s.world.settings.speed = speed;
        let t0 = s.now;
        s.send(Event::Dev(DevAction::Puff)); // 炸毛 0.9 秒
        until(&mut s, |s| !s.brain.is_busy(), 5000);
        s.now - t0
    };
    let slow = elapsed(0.5);
    let normal = elapsed(1.0);
    let fast = elapsed(1.5);
    assert!((normal - 900).abs() <= 70, "1.0× 炸毛约 0.9 秒,实测 {normal}");
    assert!((slow - 1800).abs() <= 120, "0.5× 约 1.8 秒,实测 {slow}");
    assert!((fast - 600).abs() <= 70, "1.5× 约 0.6 秒,实测 {fast}");
}

#[test]
fn flight_reaches_its_exact_destination() {
    let mut s = sim(35);
    s.launch(None);
    settle(&mut s, 3000);
    s.set_cursor(Point::new(300.0, 100.0));
    s.send(Event::Menu(MenuAction::CallOver));
    // 脑发出的 Move:起点是当时位置,轨迹是飞行
    s.run(10);
    let dest = s.world.cursor;
    assert!(s.brain.is_moving());
    assert!(settle(&mut s, 3000));
    assert!((s.origin().x - (dest.x - SIZE / 2.0)).abs() < 0.01, "{:?}", s.origin());
    asserts_clean(&s, "飞行终点");
}

#[test]
fn walk_keeps_height_and_takes_distance_based_time() {
    let mut s = sim(36);
    s.launch(None);
    settle(&mut s, 3000);
    let y = s.origin().y;
    assert!(until(&mut s, |s| s.brain.anim() == Anim::Walk, 600_000));
    let x0 = s.origin().x;
    until(&mut s, |s| s.brain.anim() != Anim::Walk || !s.brain.is_busy(), 5000);
    assert!((s.origin().y - y).abs() < 0.01, "行走时高度不该变");
    assert!((s.origin().x - x0).abs() <= 200.0 + 0.01);
    asserts_clean(&s, "行走");
}

#[test]
fn every_stage_cue_is_emitted_by_some_path() {
    // 把两端的舞台指令都点一遍名,免得新增后某一端漏实现
    let all: BTreeSet<Cue> = [Cue::Hatch, Cue::Return, Cue::Hidden, Cue::Away, Cue::DndEnter, Cue::DndExit, Cue::ResumeFrames]
        .into_iter()
        .collect();
    assert_eq!(all.len(), 7);
    let mut s = sim(37);
    s.launch(None);
    settle(&mut s, 3000);
    s.send(Event::Menu(MenuAction::ToggleVisibility));
    until(&mut s, |s| !s.brain.is_on_screen(), 3000);
    s.send(Event::Menu(MenuAction::ToggleVisibility));
    settle(&mut s, 3000);
    s.send(Event::LanDepart);
    until(&mut s, |s| s.stats.cues_return == 1, 12_000);
    settle(&mut s, 3000);
    s.send(Event::UserAway { system_sleep: false });
    s.send(Event::UserBack);
    until(&mut s, |s| !s.brain.is_user_sleeping(), 6000);
    s.send(Event::Dnd { on: true, active: true });
    s.send(Event::Dnd { on: false, active: true });
    assert_eq!(s.stats.cues_hatch, 2);
    assert_eq!(s.stats.cues_return, 1);
    assert_eq!(s.stats.cues_hidden, 1);
    assert_eq!(s.stats.cues_away, 1);
    assert_eq!(s.stats.cues_dnd_enter, 1);
    assert_eq!(s.stats.cues_dnd_exit, 1);
    assert_eq!(s.stats.cues_resume_frames, 1);
}

#[test]
fn settings_defaults_match_the_old_behaviour() {
    let d = Settings::default();
    assert_eq!((d.activity, d.speed, d.peck_screen, d.lan_enabled, d.lan_duet), (0.5, 1.0, true, false, true));
    assert_eq!(clamp_val(5.0, 0.0, 1.0), 1.0);
}
