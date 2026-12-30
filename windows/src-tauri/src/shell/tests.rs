//! 执行器的单测:在 Mac / Linux 上用假平台把 Windows 壳的逻辑跑一遍。
//!
//! 这里验的是"脑的命令 → 壳的动作"这一层:落点换算、命中与拖拽、舞台事件、显隐与节拍。

use super::test_support::*;
use super::*;
use kf_core::brain::{DevAction, MenuAction};

// ───────── 用例 ─────────

#[test]
fn local_time_crosses_midnight_in_its_own_zone() {
    assert_eq!(local_time(20_811 * 86_400_000 + 4 * 3_600_000, 8 * 3600), (20_811, 12));
    // UTC 还是 23 点,北京已经是第二天早上 7 点
    assert_eq!(local_time(20_811 * 86_400_000 - 3_600_000, 8 * 3600), (20_811, 7));
    // 西半球:UTC 03 点 = 纽约前一天 22 点
    assert_eq!(local_time(20_811 * 86_400_000 + 3 * 3_600_000, -5 * 3600), (20_810, 22));
}

#[test]
fn stage_events_go_to_their_stage_and_renderer_events_to_main() {
    // 舞台在启动时就该去建(阴影是第一个发往舞台的事件,不能等它触发建窗)
    let mut fresh = shell(fake());
    fresh.launch(None);
    assert!(fresh.platform().calls.iter().any(|c| c == "ensure poop"), "{:?}", fresh.platform().calls);

    let mut s = hatched();
    s.platform().targets.clear();
    s.platform().facts.origin = (900.0, 400.0);   // 挪一下:阴影变了才会发
    ev(&mut s, Event::Click);
    ev(&mut s, Event::Dev(DevAction::Shiver));
    run(&mut s, 1500);
    s.platform().windows = vec![(9, PRect::new(400.0, 400.0, 800.0, 400.0))];
    ev(&mut s, Event::Dev(DevAction::Poop));
    run(&mut s, 1500);
    let t = &s.platform().targets;
    let to = |event: &str| t.iter().filter(|(_, e)| e == event).map(|(l, _)| l.as_str()).collect::<std::collections::HashSet<_>>();
    let only = |l: &'static str| std::collections::HashSet::from([l]);
    assert_eq!(to("shadow"), only("poop"), "阴影只发舞台");
    assert_eq!(to("fx"), only("poop"), "特效只发舞台");
    assert_eq!(to("poop-drop"), only("poop"));
    for e in ["anim", "sound", "mood"] {
        let _ = e;
    }
    for e in ["anim", "sound"] {
        assert_eq!(to(e), only("main"), "{e} 只发主窗渲染器");
    }
    // 这个流程里没有任何广播:每一条 emit 都是定向的(广播会落到设置窗 / 弹窗里)
    let emits = s.platform().calls.iter().filter(|c| c.starts_with("emit ")).count();
    assert_eq!(emits, s.platform().targets.len(), "{:?}", s.platform().calls);
    // 树枝显示期间鸟不动就只发一次(以前每拍都发)
    let mut b = hatched();
    b.platform().facts.origin = (900.0, 300.0);   // 半空歇着 → 出枝
    run(&mut b, 1500);
    assert!(b.platform().count_of("emit branch") >= 1);
    b.platform().calls.clear();
    run(&mut b, 1000);
    assert_eq!(b.platform().count_of("emit branch"), 0, "鸟没动:不重复发:{:?}", b.platform().calls);
    b.platform().facts.origin = (920.0, 300.0);
    run(&mut b, 400);
    assert_eq!(b.platform().count_of("emit branch"), 1, "鸟动了才跟一次");
}

#[test]
fn the_shadow_is_only_sent_when_it_changes() {
    // hatched() 收尾时清过日志:阴影在破壳那一下已经发过一次(缓存里有了)
    let mut s = hatched();
    run(&mut s, 2000);
    assert_eq!(s.platform().count_of("emit shadow"), 0, "闲着不动:一个阴影事件都不发:{:?}", s.platform().calls);
    // 窗口被挪走(拖拽 / 系统):阴影跟着变,才再发
    s.platform().facts.origin = (900.0, 400.0);
    run(&mut s, 200);
    assert_eq!(s.platform().count_of("emit shadow"), 1);
    // 再闲着:又没了
    s.platform().calls.clear();
    run(&mut s, 1000);
    assert_eq!(s.platform().count_of("emit shadow"), 0);
}

#[test]
fn the_shadow_is_not_cached_while_the_stage_is_still_loading() {
    // 真机上舞台是异步建的:启动那一拍它一定还没在听。这时发出去的阴影会丢,不能记进"已发"的缓存
    let mut f = fake();
    f.stage_ready = false;
    let mut s = Shell::new(f, Brain::new(7), Some(solid_masks()), Settings::default(), prefs::Growth::default());
    s.launch(None);
    assert!(!s.platform().has("emit shadow "), "舞台没在听:不发(发了也是丢):{:?}", s.platform().calls);
    run(&mut s, 1600);
    // 舞台这才会听了:鸟一动不动,阴影也要补上,而且只补一次
    s.platform().stage_ready = true;
    s.platform().calls.clear();
    run(&mut s, 200);
    assert_eq!(s.platform().count_of("emit shadow"), 1, "{:?}", s.platform().calls);
    assert!(s.platform().has(r#""show":true"#));
    s.platform().calls.clear();
    run(&mut s, 1000);
    assert_eq!(s.platform().count_of("emit shadow"), 0, "补上之后就按“没变不发”走");
}

#[test]
fn launch_lands_bottom_right_hatches_and_keeps_ticking() {
    let mut s = shell(fake());
    s.launch(None);
    let f = s.platform();
    // 右下角:右边距 30,脚踩任务栏顶
    assert_eq!(f.moves(), vec![(1730, 906)], "{:?}", f.calls);
    assert!(f.has(r#"emit anim "egg""#));
    assert!(f.has("stage poop 1") && f.has("main 1"), "破壳要显示鸟窗与舞台");
    assert!(f.has("emit shadow ") && f.has(r#""show":true"#));
    assert_eq!(f.tray.last(), Some(&(TrayLine::Growth, Some("❤️ 陌生 · 0/100".into()))));
    assert!(s.brain().is_on_screen());
    assert_eq!(s.next_tick(), Tick::Slow, "破壳计时中,30Hz");
    run(&mut s, 1600);
    assert!(s.platform().has(r#"emit anim "idle""#));
    assert_eq!(s.next_tick(), Tick::Slow, "闲着也要节拍:下一个动作靠它到点,光标轮询也靠它");
}

#[test]
fn saved_position_is_restored_only_when_feet_are_near_the_ground() {
    let mut s = shell(fake());
    s.launch(Some((900, 906)));
    assert_eq!(s.platform().moves(), vec![(900, 906)]);
    let mut s = shell(fake());
    s.launch(Some((900, 890)));
    assert_eq!(s.platform().moves(), vec![(900, 906)], "脚离地 16 点:恢复 X,Y 精确贴地");
    let mut s = shell(fake());
    s.launch(Some((900, 930)));
    assert_eq!(s.platform().moves(), vec![(1730, 906)], "脚在任务栏底下(窗口被挤下去过):不恢复");
    let mut s = shell(fake());
    s.launch(Some((900, 300)));
    assert_eq!(s.platform().moves(), vec![(1730, 906)], "悬空的位置不恢复,出生右下角");
    let mut s = shell(fake());
    s.launch(Some((5000, 906)));
    assert_eq!(s.platform().moves(), vec![(1730, 906)], "屏外的不恢复");
}

#[test]
fn a_late_legacy_position_is_applied_once_and_cannot_steal_an_interaction() {
    let mut early = shell(fake());
    early.launch(None);
    run(&mut early, 240);
    early.handle(Msg::PositionRestore((900, 890)));
    early.handle(Msg::PositionRestore((500, 890)));
    run(&mut early, 1360);
    assert_eq!(early.platform().poses.last(), Some(&(900, 906)), "启动后的定时保存不能把旧档落点覆盖为默认坐标");

    let mut late = hatched();
    late.handle(Msg::PositionRestore((810, 906)));
    assert_eq!(late.platform().moves(), vec![(810, 906)]);
    for pos in [(5000, 906), (40, 200)] {
        let mut s = hatched();
        s.handle(Msg::PositionRestore(pos));
        assert!(s.platform().moves().is_empty(), "非法旧落点 {pos:?} 不恢复");
    }
    let mut held = hatched();
    held.platform().down = true;
    held.handle(Msg::PositionRestore((800, 906)));
    assert!(held.platform().moves().is_empty());
    let mut touched = hatched();
    ev(&mut touched, Event::Click);
    run(&mut touched, 1600);
    touched.handle(Msg::PositionRestore((800, 906)));
    assert!(touched.platform().moves().is_empty());
}

#[test]
fn click_chirps_blushes_and_persists_growth() {
    let mut s = hatched();
    ev(&mut s, Event::Click);
    let f = s.platform();
    assert!(f.has("emit sound null") && f.has(r#"emit anim "happy""#));
    assert_eq!(f.growths.last().unwrap().intimacy, 1);
    assert!(f.tray.last().unwrap().1.as_deref().unwrap_or("").contains("1/100"), "{:?}", f.tray);
    assert!(f.has("emit mute null") == false, "点击不该碰静音");
}

/// 老版本(v1.7.29)养过的鸟:80 分、孵化 3 次、今天已得 12 分(假桌面的"今天"是 2026-12-24)
fn old_bird() -> prefs::Growth {
    prefs::Growth { intimacy: 80, hatch_count: 3, last_feed_ms: None, last_pet_ms: None, day: 20_811, day_gain: 12 }
}

// ───────── 升级:老版本的 localStorage 迁进成长状态 ─────────

#[test]
fn growth_migrated_after_the_shell_started_reaches_the_running_brain() {
    // 壳线程比迁移先起来:它从磁盘读到的是迁移前的空值(上面那条测试里首击 +1 就是从 0 起算的)
    let mut s = hatched();
    assert_eq!((s.growth().intimacy, s.growth().hatch_count), (0, 0));
    let old = old_bird();
    s.handle(Msg::GrowthRestore(old.clone()));
    // 脑与壳里的副本整份都是老鸟的了;不等下一次互动就落盘,托盘状态行跟上
    assert_eq!(*s.brain().growth(), growth_state(&old));
    assert_eq!(s.growth(), &old);
    assert_eq!(s.platform().growths.last(), Some(&old));
    let title = s.platform().tray.last().and_then(|(_, t)| t.clone()).unwrap_or_default();
    assert!(title.contains("80/100") && title.contains("已孵化×3"), "{title}");
    // 首击:81 分、孵化仍是 3 次、每日获取量接着老鸟的账记;落盘的是 81,不是 1
    ev(&mut s, Event::Click);
    assert_eq!((s.growth().intimacy, s.growth().hatch_count, s.growth().day_gain), (81, 3, 13));
    assert_eq!((s.brain().growth().intimacy, s.brain().growth().hatch_count), (81, 3));
    assert_eq!(s.platform().growths.last().unwrap().intimacy, 81);
}

#[test]
fn growth_migrated_before_the_shell_started_is_not_disturbed_by_the_late_restore() {
    // 迁移比壳先落盘:壳从磁盘读到的已经是老鸟;迁移随后补发的那条消息只是把同一份再灌一遍
    let old = old_bird();
    let mut s = Shell::new(fake(), Brain::new(7), Some(solid_masks()), Settings::default(), old.clone());
    s.launch(None);
    run(&mut s, 1600);
    assert_eq!(*s.brain().growth(), growth_state(&old));
    s.handle(Msg::GrowthRestore(old.clone()));
    assert_eq!(*s.brain().growth(), growth_state(&old));
    assert_eq!(s.growth(), &old);
    ev(&mut s, Event::Click);
    assert_eq!((s.growth().intimacy, s.growth().hatch_count), (81, 3));
}

#[test]
fn a_state_reload_after_the_migration_does_not_roll_growth_back() {
    let mut s = hatched();
    s.handle(Msg::GrowthRestore(old_bird()));
    ev(&mut s, Event::Click);
    assert_eq!(s.growth().intimacy, 81);
    // 之后改设置 / 换主题(on_state_reloaded 只送这两样,成长不走那条):再点是接着 81 往前,
    // 不是退回老鸟的 80 再 +1
    s.handle(Msg::Theme("ink".into()));
    s.handle(Msg::Settings(Settings { theme: "ink".into(), speed: 1.5, ..Settings::default() }));
    s.platform().wall.0 += 61_000;   // 过了点击冷却
    ev(&mut s, Event::Click);
    assert_eq!((s.growth().intimacy, s.growth().hatch_count, s.growth().day_gain), (82, 3, 14));
}

#[test]
fn migrated_cooldowns_and_daily_cap_still_bind_the_brain() {
    // 冷却原样迁来:老鸟一分钟内刚被点过,首击只害羞不计分;过了一分钟再点才计
    let mut s = hatched();
    let now = s.platform().wall.0;
    let old = prefs::Growth { last_pet_ms: Some(now - 600), ..old_bird() };
    s.handle(Msg::GrowthRestore(old.clone()));
    ev(&mut s, Event::Click);
    assert_eq!((s.growth().intimacy, s.growth().hatch_count, s.growth().day_gain), (80, 3, 12));
    s.platform().wall.0 += 61_000;
    ev(&mut s, Event::Click);
    assert_eq!((s.growth().intimacy, s.growth().day_gain), (81, 13));
    // 每日上限原样迁来:今天的 30 分已经拿满,首击不计分;到了第二天从头记
    let mut s = hatched();
    let old = prefs::Growth { day_gain: 30, ..old_bird() };
    s.handle(Msg::GrowthRestore(old.clone()));
    ev(&mut s, Event::Click);
    assert_eq!((s.growth().intimacy, s.growth().day, s.growth().day_gain), (80, 20_811, 30));
    s.platform().wall.0 += 61_000;
    s.platform().wall = (s.platform().wall.0 + 86_400_000, s.platform().wall.1);
    ev(&mut s, Event::Click);
    assert_eq!((s.growth().intimacy, s.growth().day, s.growth().day_gain), (81, 20_812, 1));
}

#[test]
fn hide_falls_off_screen_then_hides_the_window_and_stops_ticking() {
    let mut s = hatched();
    ev(&mut s, Event::Menu(MenuAction::ToggleVisibility));
    assert_eq!(s.brain().anim(), Anim::Dead);
    run(&mut s, 320);
    assert_eq!(s.next_tick(), Tick::Fast, "掉落中 60Hz");
    run(&mut s, 880);
    assert!(!s.brain().is_on_screen());
    let f = s.platform();
    assert_eq!(f.moves().last(), Some(&(1730, 1440)), "掉到屏幕下沿 400 点处");
    assert!(!f.has("main 0"), "先给合成器两帧时间画蛋,不立刻藏");
    run(&mut s, 200);
    let f = s.platform();
    assert!(f.has("emit pre-hide null"), "隐藏前换成静态蛋，不重播破壳声");
    assert!(f.has("main 0") && f.has(r#"emit shadow {"show":false}"#));
    assert_eq!(s.next_tick(), Tick::Stop, "隐藏的鸟一个定时器都不留");
    // 再显示:瞬移回右下角、破壳
    ev(&mut s, Event::Menu(MenuAction::ToggleVisibility));
    let f = s.platform();
    assert_eq!(f.moves().last(), Some(&(1730, 906)));
    assert!(f.has("main 1") && f.has("stage poop 1"));
    assert_eq!(s.next_tick(), Tick::Slow);
}

#[test]
fn moves_follow_one_continuous_path_and_switch_to_60hz() {
    let mut s = hatched();
    s.platform().facts.cursor = (500.0, 600.0);
    ev(&mut s, Event::Menu(MenuAction::CallOver));
    assert_eq!(s.next_tick(), Tick::Fast, "移动中 60Hz");
    run(&mut s, 1200);
    let f = s.platform();
    let m = f.moves();
    assert!(m.len() > 20, "逐帧插值:{:?}", f.calls);
    assert_eq!(m[0], (1730, 906), "从当前位置起步");
    assert_eq!(*m.last().unwrap(), (420, 308), "终点 = 光标下方、屏高 45% 处(事实要在事件到来时现取)");
    // 起飞前树枝先到落点
    assert!(f.has(r#""show":true,"theme":"fluff","x":500.0,"y":442.0}"#), "{:?}", f.calls);
    // 停稳 1 秒后记住位置
    run(&mut s, 1200);
    let f = s.platform();
    assert_eq!(f.poses.last(), Some(&(420, 308)), "{:?}", f.poses);
}

#[test]
fn cursor_over_the_bird_makes_it_clickable_elsewhere_click_through() {
    let mut s = hatched();
    s.platform().facts.cursor = (1810.0, 986.0);
    run(&mut s, 100);
    assert!(!s.click_through(), "光标在鸟身上:可点");
    s.platform().calls.clear();
    s.platform().facts.cursor = (3.0, 3.0);
    run(&mut s, 100);
    assert!(s.click_through(), "光标在远处:穿透");
    s.platform().calls.clear();
    run(&mut s, 200);
    assert_eq!(s.platform().calls.iter().filter(|c| c.starts_with("through")).count(), 0, "状态没变不重复调系统");
    s.platform().facts.cursor = (1810.0, 986.0);
    run(&mut s, 100);
    assert!(!s.click_through());
}

#[test]
fn press_and_release_without_moving_is_a_click() {
    let mut s = hatched();
    s.platform().facts.cursor = (1810.0, 986.0);
    run(&mut s, 100);
    s.platform().calls.clear();
    s.platform().down = true;
    run(&mut s, 100);
    assert!(s.platform().calls.iter().all(|c| !c.starts_with("emit sound")), "按下本身不出声");
    s.platform().down = false;
    run(&mut s, 100);
    assert!(s.platform().has("emit sound null") && s.platform().has(r#"emit anim "happy""#));
    assert!(!s.brain().is_dragging());
}

#[test]
fn waking_accepts_a_new_body_click_after_a_scale_change() {
    for system_sleep in [false, true] {
        let mut s = hatched();
        s.set_masks(masks::get("fluff"));
        s.platform().facts.scale = 3.0;
        ev(&mut s, Event::UserAway { system_sleep });
        let (x, y) = s.platform().facts.origin;
        s.platform().facts.scale = 2.0;
        s.platform().facts.cursor = (x + 160.0, y + 200.0);
        s.platform().down = true;
        ev(&mut s, Event::UserBack);
        run(&mut s, 80);
        s.platform().down = false;
        run(&mut s, 48);
        assert!(s.brain().is_waking(), "解锁前按住的鼠标不能触发点击");
        assert!(!s.click_through());
        assert!(!s.platform().has("log input:"));
        s.platform().down = true;
        run(&mut s, 96);
        s.platform().down = false;
        run(&mut s, 48);
        assert_eq!(s.brain().anim(), Anim::Happy);
        assert_eq!(s.growth().intimacy, 1);
        assert!(!s.brain().is_user_sleeping());
        assert_eq!(s.platform().count_of("log input: click"), 1);
    }
}

#[test]
fn pointer_remains_blocked_while_away_hidden_or_in_dnd() {
    for event in [
        Event::UserAway { system_sleep: false },
        Event::UserAway { system_sleep: true },
        Event::Dnd { on: true, active: true },
        Event::Menu(MenuAction::ToggleVisibility),
    ] {
        let mut s = hatched();
        ev(&mut s, event);
        run(&mut s, 1600);
        let (x, y) = s.platform().facts.origin;
        s.platform().facts.cursor = (x + 80.0, y + 100.0);
        for down in [true, false] {
            s.platform().down = down;
            s.refresh_facts();
            s.poll_input();
            assert!(s.click_through());
        }
        assert_eq!(s.growth().intimacy, 0);
        assert!(!s.platform().has("log input:"));
    }
}

#[test]
fn drag_follows_the_cursor_is_clamped_to_the_work_area_and_snaps_on_release() {
    let mut s = hatched();
    // 把鸟挪到屏幕右缘,好试钳制
    s.platform().facts.origin = (1760.0, 600.0);
    s.platform().facts.cursor = (1840.0, 680.0);   // 鸟正中
    run(&mut s, 100);
    s.platform().calls.clear();
    s.platform().down = true;
    run(&mut s, 50);
    // 往右下拖 300 点:窗口被钳在工作区里(X ≤ 1760,Y ≤ 906)
    s.platform().facts.cursor = (2140.0, 980.0);
    run(&mut s, 100);
    assert!(s.brain().is_dragging());
    assert_eq!(s.platform().count_of("log input: drag-start"), 1);
    assert!(!s.platform().has("log input: click"));
    assert_eq!(s.platform().moves().last(), Some(&(1760, 900)), "{:?}", s.platform().calls);
    assert_eq!(s.next_tick(), Tick::Fast, "拖拽中 60Hz");
    // 松手:脚离任务栏顶 6 点(70 点以内)→ 吸上去,脚精确踩在任务栏顶
    s.platform().down = false;
    run(&mut s, 100);
    assert!(!s.brain().is_dragging());
    assert_eq!(s.platform().moves().last(), Some(&(1760, 906)));
    assert_eq!(s.brain().anim(), Anim::Idle);
    // 再试一次:从左上角往左上拖
    s.platform().facts.origin = (100.0, 100.0);
    s.platform().facts.cursor = (180.0, 180.0);
    run(&mut s, 100);
    s.platform().down = true;
    run(&mut s, 50);
    s.platform().facts.cursor = (20.0, 20.0);
    run(&mut s, 100);
    assert_eq!(s.platform().moves().last(), Some(&(0, 0)), "钳到工作区左上角");
    s.platform().down = false;
    run(&mut s, 200);
}

#[test]
fn drag_switches_displays_without_losing_the_grab_point_or_the_destination_ground() {
    let mut s = hatched();
    let primary = s.platform().facts;
    let left = PRect::new(-3840., 0., 3840., 2160.);
    let left_work = PRect::new(-3840., 0., 3840., 2040.);
    s.platform().displays = vec![(primary.monitor, primary.work, 1.), (left, left_work, 3.)];
    s.platform().facts.origin = (900., 300.);
    s.platform().facts.cursor = (980., 380.);
    run(&mut s, 64);
    s.platform().down = true;
    run(&mut s, 48);
    // 第一次移动直接进副屏，80 逻辑点的抓取偏移应放大为 240 物理像素。
    s.platform().facts.cursor = (-620., 380.);
    run(&mut s, 48);
    assert_eq!(s.platform().facts.origin, (-860., 140.));
    assert!(s.platform().has("resize 480"));
    // 移动第二次，不能沿用原先的 80 物理像素偏移。
    s.platform().facts.cursor = (-500., 500.);
    run(&mut s, 48);
    assert_eq!(s.platform().facts.origin, (-740., 260.));
    s.platform().facts.cursor = (0., 500.);
    run(&mut s, 48);
    assert_eq!(s.platform().facts.origin, (0., 420.));
    assert!(s.platform().has("resize 160"));
    // 松手时指针跨回副屏右下方，按副屏任务栏和 DPI 吸附。
    s.platform().facts.cursor = (-1., 2130.);
    s.platform().down = false;
    run(&mut s, 96);
    assert!(!s.brain().is_dragging());
    assert_eq!(s.platform().facts.origin, (-480., 1638.));
    assert_eq!(s.platform().facts.monitor, left);
    assert_eq!(s.brain().anim(), Anim::Idle);
}

#[test]
fn unplug_transient_keeps_last_valid_screen_and_narrow_shadows_have_a_center() {
    let mut s = hatched();
    let old = s.platform().facts;
    let empty = PRect::new(0., 0., 0., 0.);
    s.platform().facts.monitor = empty;
    s.platform().facts.work = empty;
    ev(&mut s, Event::ScreenChanged);
    run(&mut s, 100);
    assert_eq!(s.facts.monitor, old.monitor);
    assert_eq!(s.facts.work, old.work);
    assert_eq!(geom::shadow(&s.platform().facts).x, 0.);
    let narrow = PRect::new(-120., 0., 120., 1000.);
    let f = Facts { monitor: narrow, work: narrow, scale: 3., ..old };
    assert_eq!(geom::shadow(&f).x, -60.);
    s.platform().facts = Facts { monitor: PRect::new(0., 0., 1280., 720.),
        work: PRect::new(0., 0., 1280., 680.), scale: 1.25, ..old };
    ev(&mut s, Event::ScreenChanged);
    run(&mut s, 100);
    assert_eq!(s.facts.work, PRect::new(0., 0., 1280., 680.));
    assert!(s.facts.origin.0 + 160. * 1.25 <= 1280.5);
    assert!(s.facts.origin.1 + 134. * 1.25 <= 680.5);
}

#[test]
fn cold_or_waking_display_recovers_without_a_second_launch_or_native_notification() {
    let mut initial = fake();
    let empty = PRect::new(0., 0., 0., 0.);
    initial.facts.monitor = empty;
    initial.facts.work = empty;
    let mut s = shell(initial);
    let mut waits = vec![];
    s.wait_for_display(|p, delay| {
        waits.push(delay);
        if waits.len() == 7 { p.facts = fake().facts; }
    });
    assert_eq!(waits, [100, 200, 400, 800, 1600, 2000, 2000]);
    s.launch(None);
    run(&mut s, 1600);
    assert!(s.brain().is_on_screen());
    ev(&mut s, Event::UserAway { system_sleep: true });
    s.platform().facts.work = empty;
    s.platform().facts.monitor = empty;
    ev(&mut s, Event::UserBack);
    run(&mut s, 100);
    s.platform().facts.monitor = PRect::new(0., 0., 1280., 720.);
    s.platform().facts.work = PRect::new(0., 0., 1280., 680.);
    s.platform().facts.scale = 1.25;
    run(&mut s, 5000);
    assert!(!s.brain().is_user_sleeping());
    assert!(s.facts.origin.0 + 160. * 1.25 <= 1280.5);
    assert!(s.facts.origin.1 + 134. * 1.25 <= 680.5);
    // 再次缩小工作区，依靠每拍本来就有的快照纠正，无需等待看门狗。
    s.platform().facts.work = PRect::new(0., 0., 950., 600.);
    run(&mut s, 100);
    assert!(s.facts.origin.0 + 160. * 1.25 <= 950.5);
    assert!(s.facts.origin.1 + 134. * 1.25 <= 600.5);
}

#[test]
fn drag_released_in_mid_air_makes_the_bird_fly_somewhere() {
    let mut s = hatched();
    s.platform().facts.origin = (900.0, 300.0);
    s.platform().facts.cursor = (980.0, 380.0);
    run(&mut s, 60);
    s.platform().down = true;
    run(&mut s, 40);
    s.platform().facts.cursor = (990.0, 380.0);
    run(&mut s, 60);
    s.platform().down = false;
    run(&mut s, 200);
    // 空中松手:飞远(目标离原地至少 300 点),不会停在原地
    assert!(!s.brain().is_dragging());
    let m = s.platform().moves();
    let (last_x, last_y) = *m.last().unwrap();
    assert!((last_x - 910).pow(2) + (last_y - 300).pow(2) >= 299_i32.pow(2) || s.brain().is_moving(), "{m:?}");
}

#[test]
fn drag_end_reports_the_nearest_surface_for_snapping() {
    let mut s = hatched();
    // 一个窗口上沿在 y=600、横跨鸟所在的位置
    s.platform().windows = vec![(7, PRect::new(700.0, 600.0, 600.0, 300.0))];
    s.platform().facts.origin = (900.0, 440.0);   // 脚在 574,离窗沿 26 点(70 点以内 → 吸附)
    s.platform().facts.cursor = (980.0, 520.0);
    run(&mut s, 60);
    s.platform().down = true;
    run(&mut s, 40);
    s.platform().facts.cursor = (985.0, 520.0);
    run(&mut s, 60);
    s.platform().down = false;
    run(&mut s, 200);
    assert!(s.brain().on_window(), "窗口上沿 70 点内松手要吸附");
    assert_eq!(s.platform().moves().last(), Some(&(905, 466)), "脚精确踩窗沿(600 − 134)");
}

#[test]
fn perching_flies_to_the_front_window_and_follows_it() {
    let mut s = hatched();
    s.platform().windows = vec![(7, PRect::new(300.0, 200.0, 600.0, 400.0))];
    ev(&mut s, Event::Menu(MenuAction::Perch));
    run(&mut s, 1300);
    assert!(s.brain().on_window(), "{:?}", s.platform().calls);
    assert_eq!(s.platform().moves().last(), Some(&(520, 66)), "窗沿中点上方,脚踩窗沿");
    assert_eq!(s.next_tick(), Tick::Fast, "栖在窗口上 60Hz(跟随每 50ms 一查)");
    // 窗口被拖走 60 点:鸟按位移增量跟着走
    s.platform().windows[0].1.x = 360.0;
    run(&mut s, 200);
    assert_eq!(s.platform().moves().last(), Some(&(580, 66)));
}

#[test]
fn dnd_hides_everything_and_restores_afterwards() {
    let mut s = hatched();
    s.platform().facts.cursor = (1810.0, 986.0);
    run(&mut s, 100);
    assert!(!s.click_through());
    s.platform().calls.clear();
    ev(&mut s, Event::Dnd { on: true, active: true });
    let f = s.platform();
    assert!(f.has("main 0") && f.has("stage poop 0") && f.has("stage crack 0"), "{:?}", f.calls);
    assert!(f.has("emit mute true") && f.has("emit stop-sounds null"));
    assert!(f.has("through 1"), "隐藏的鸟必须穿透");
    assert_eq!(s.next_tick(), Tick::Stop, "勿扰中一个定时器都不留");
    // 退出:舞台与鸟回来,解除静音
    ev(&mut s, Event::Dnd { on: false, active: true });
    let f = s.platform();
    assert!(f.has("stage poop 1") && f.has("stage crack 1") && f.has("main 1") && f.has("emit mute false"));
    assert_eq!(s.next_tick(), Tick::Slow);
}

#[test]
fn dnd_exit_while_hidden_keeps_the_bird_hidden() {
    let mut s = hatched();
    ev(&mut s, Event::Menu(MenuAction::ToggleVisibility));
    run(&mut s, 1500);
    ev(&mut s, Event::Dnd { on: true, active: false });
    ev(&mut s, Event::Dnd { on: false, active: false });
    assert!(!s.brain().is_on_screen(), "本来就隐藏着,勿扰退出不该把鸟拉出来");
    assert_eq!(s.next_tick(), Tick::Stop);
}

#[test]
fn lock_sleeps_silently_and_waking_has_a_lie_in() {
    let mut s = hatched();
    s.platform().calls.clear();
    ev(&mut s, Event::UserAway { system_sleep: false });
    let f = s.platform();
    assert!(f.has(r#"emit sleeping true"#) && f.has("emit mute true") && f.has("stage poop 0"), "{:?}", f.calls);
    assert_eq!(s.next_tick(), Tick::Stop, "锁屏期间零空转");
    ev(&mut s, Event::UserBack);
    assert_eq!(s.next_tick(), Tick::Slow, "赖床计时中");
    let f = s.platform();
    assert!(f.has("stage poop 1"), "回来:舞台恢复(坐屎的 3 秒宽限记在壳的监测器里,不再发给页面)");
    assert!(f.has(r#""kind":"zzz""#), "赖床要飘 zzz:{:?}", f.calls);
    assert!(f.has(r#"emit sleeping true"#) && !f.has(r#"emit sleeping false"#), "赖床期间渲染仍按睡着处理");
    run(&mut s, 5000);
    let f = s.platform();
    assert!(f.has(r#"emit sleeping false"#) && f.has("emit mute false"));
    assert!(!s.brain().is_user_sleeping());
}

#[test]
fn system_sleep_clears_everything_until_the_user_is_back() {
    let mut s = hatched();
    ev(&mut s, Event::Dev(DevAction::Fish));
    run(&mut s, 500);
    ev(&mut s, Event::UserAway { system_sleep: true });
    assert_eq!(s.next_tick(), Tick::Stop);
    run(&mut s, 60_000);
    let before = s.platform().calls.len();
    s.platform().now += 3_600_000;
    assert_eq!(s.next_tick(), Tick::Stop, "系统睡眠期间一小时也不会醒");
    let _ = before;
    ev(&mut s, Event::UserBack);
    assert_eq!(s.next_tick(), Tick::Slow);
    run(&mut s, 6000);
    assert!(!s.brain().is_user_sleeping());
}

#[test]
fn poop_falls_onto_the_nearest_surface_below() {
    let mut s = hatched();
    // 一扇窗的上沿在 1024(在屎的起点 1008 下方、任务栏顶 1040 之上)
    s.platform().windows = vec![(7, PRect::new(1700.0, 1024.0, 200.0, 10.0))];
    ev(&mut s, Event::Dev(DevAction::Poop));
    assert_eq!(s.brain().anim(), Anim::Poop);
    run(&mut s, 700);
    let f = s.platform();
    assert!(f.has(r#""fallSec":0.15,"id":1,"landingY":1024.0,"sitMs":"#), "{:?}", f.calls);
    assert!(f.has(r#""spd":1.0,"x":1860.0,"y":1008.0}"#), "从屁股出:朝左时在中线右侧 50、离窗顶 102");
    assert!(!f.has("hwnd"), "承载窗口不再交给页面去盯:盯的人在壳里");
    // 没有窗口:落到任务栏顶
    let mut s = hatched();
    ev(&mut s, Event::Dev(DevAction::Poop));
    run(&mut s, 700);
    let f = s.platform();
    assert!(f.has(r#""fallSec":0.15,"id":1,"landingY":1040.0,"#), "{:?}", f.calls);
}

#[test]
fn a_poop_whose_window_vanishes_redrops_to_the_next_surface() {
    let mut s = hatched();
    // 鸟在半空(下一拍脑会按壳报告的位置对齐),屁股下 60 点处有一扇窗的上沿
    s.platform().facts.origin = (900.0, 600.0);
    s.platform().windows = vec![(7, PRect::new(800.0, 760.0, 400.0, 200.0))];
    run(&mut s, 100);
    ev(&mut s, Event::Dev(DevAction::Poop));
    run(&mut s, 700);
    assert!(s.platform().has(r#""landingY":760.0"#), "{:?}", s.platform().calls);
    // 窗口关了:落定后每秒看一眼,连续 3 次不在才重落到任务栏顶
    s.platform().windows.clear();
    s.platform().calls.clear();
    run(&mut s, 2500);
    assert!(!s.platform().has("poop-redrop"), "3 次之前不动:{:?}", s.platform().calls);
    run(&mut s, 2000);
    let f = s.platform();
    assert!(f.has(r#"emit poop-redrop {"fallSec":1.2727272727272727,"from":760.0,"id":1,"spd":1.0,"to":1040.0,"x":1030.0}"#), "{:?}", f.calls);
    assert_eq!(f.count_of("poop-redrop"), 1, "只重落一次");
}

#[test]
fn hatch_uses_one_egg_position_and_same_speed_as_the_core() {
    for speed in [0.5, 1.5] {
        let mut s = hatched();
        s.handle(Msg::Settings(Settings { speed, ..Settings::default() }));
        ev(&mut s, Event::Dev(DevAction::Hatch));
        run(&mut s, (1400. / speed) as i64);
        let (ex, ey) = s.egg_at.expect("egg on stage");
        assert_eq!(s.growth().intimacy, 40);
        assert_eq!(s.growth().hatch_count, 1);
        s.platform().facts.origin.0 -= 200.;
        run(&mut s, (2600. / speed) as i64);
        assert!(s.egg_at.is_none());
        let cues: Vec<serde_json::Value> = s.platform().calls.iter()
            .filter_map(|c| c.strip_prefix("emit fx "))
            .map(|raw| serde_json::from_str(raw).unwrap()).collect();
        let egg = cues.iter().find(|e| e["kind"]=="egg").unwrap();
        let child = cues.iter().find(|e| e["kind"]=="child").unwrap();
        assert_eq!(egg["dur"], 2.6);
        assert_eq!(egg["spd"], speed);
        assert_eq!(child["ex"], ex);
        assert_eq!(child["ey"], ey);
        assert_eq!(child["spd"], speed);
    }
}

#[test]
fn interrupted_hatch_clears_egg_instead_of_leaving_an_orphan() {
    let mut s = hatched();
    ev(&mut s, Event::Dev(DevAction::Hatch));
    run(&mut s, 1400);
    assert!(s.egg_at.is_some());
    ev(&mut s, Event::Click);
    run(&mut s, 3000);
    assert_eq!(s.platform().count_of(r#""kind":"egg_clear""#), 1);
    assert!(!s.platform().has(r#""kind":"child""#));
}

#[test]
fn after_rain_droplets_and_weather_curtains_respect_focus_mode() {
    let mut s = hatched();
    ev(&mut s, Event::Dev(DevAction::Shake));
    assert_eq!(s.brain().anim(), Anim::Shake);
    assert!(s.platform().has(r#""kind":"droplets""#));
    ev(&mut s, Event::Dnd { on:true, active:true });
    s.platform().calls.clear();
    for name in ["rain", "snow"] { s.handle(Msg::Fx(name.into())); }
    assert!(!s.platform().has("emit fx "));
}

fn visitor_token(s: &mut Shell<Fake>) -> u32 {
    let msg = s.platform().calls.iter().rev().find(|c| c.contains(r#""kind":"visitor""#)).unwrap();
    let data: serde_json::Value = serde_json::from_str(msg.strip_prefix("emit fx ").unwrap()).unwrap();
    data["token"].as_u64().unwrap() as u32
}

#[test]
fn visitor_landing_records_one_memory_for_actual_lan_only() {
    let mut s = hatched();
    ev(&mut s, Event::LanVisit { name: "访客".into(), theme: "fluff".into() });
    let token = visitor_token(&mut s);
    run(&mut s, 3200);
    assert!(!s.platform().has("memory visit"));
    ev(&mut s, Event::VisitorSettled { token: token + 1, tagged: true });
    assert!(!s.platform().has("memory visit"));
    for _ in 0..2 {
        ev(&mut s, Event::VisitorSettled { token, tagged: true });
    }
    assert_eq!(s.platform().count_of("memory visit"), 1);
    assert_eq!(s.platform().count_of(r#""kind":"notes""#), 1);
}

#[test]
fn visitor_pass_gets_answered_when_it_settles() {
    let mut s = hatched();
    ev(&mut s, Event::Dev(DevAction::Visitor));
    let f = s.platform();
    assert!(f.has(r#""kind":"visitor""#) && f.has(r#""x":1810.0,"y":986.0"#), "访客从鸟正中起飞(跟着鸟的位置):{:?}", f.calls);
    assert!(!f.has(r#"emit anim "sing""#), "访客还没停稳,先不唱");
    let token = visitor_token(&mut s);
    run(&mut s, 3600);
    assert!(!s.platform().has(r#"emit anim "sing""#), "仅经过预计飞行时间不能应答");
    ev(&mut s, Event::VisitorSettled { token, tagged: false });
    let f = s.platform();
    assert!(!f.has("memory visit"));
    assert!(f.has(r#"emit anim "sing""#) && f.has(r#""kind":"notes""#), "停稳后对一句:{:?}", f.calls);
    // 音符从头侧出:离鸟窗左边 50、离顶 34(鸟朝左)
    assert!(f.has(r#""kind":"notes","spd":1.0,"x":1780.0,"y":940.0"#), "{:?}", f.calls);
}

#[test]
fn settings_feed_the_brain_and_the_stage_payloads() {
    let mut s = hatched();
    let mut st = Settings::default();
    st.theme = "ink".into();
    st.activity = 1.0;
    st.speed = 1.5;
    s.handle(Msg::Settings(st));
    ev(&mut s, Event::Dev(DevAction::Sun));
    run(&mut s, 100);
    assert_eq!(s.settings.theme,"fluff");
    let f = s.platform();
    assert!(f.has(r#""spd":1.5"#), "{:?}", f.calls);
    // 1.5 倍速:日光浴 3–5 秒缩成 2–3.3 秒
    run(&mut s, 3600);
    assert_eq!(s.brain().anim(), Anim::Idle);
}

#[test]
fn hour_override_pins_the_brains_clock() {
    let mut s = hatched();
    s.handle(Msg::Hour(Some(3)));
    ev(&mut s, Event::Dev(DevAction::Sleep));
    // 深夜:打盹 40–80 秒,远长于白天 5–9 秒的小盹
    run(&mut s, 20_000);
    assert_eq!(s.brain().anim(), Anim::Sleep, "钉在 3 点 = 深夜长睡");
    assert!(s.platform().has(r#""kind":"zzz""#), "打盹要飘 zzz");
}

#[test]
fn a_stalled_stage_does_not_strand_the_brain() {
    let mut f = fake();
    f.stage_ready = false;
    let mut s = Shell::new(f, Brain::new(7), Some(solid_masks()), Settings::default(), prefs::Growth::default());
    s.launch(None);
    run(&mut s, 1600);
    ev(&mut s, Event::Dev(DevAction::Visitor));
    run(&mut s, 2000);
    assert!(!s.platform().has(r#"emit anim "sing""#), "舞台未就绪不能模拟访客落地");
    assert_eq!(s.next_tick(), Tick::Slow);
    assert!(!s.platform().has("emit fx "), "舞台没就绪时不发舞台事件");
}

#[test]
fn a_redropped_poop_is_addressed_to_the_stage_too() {
    // 重落是壳里的监测逻辑发的,不经 execute:容易漏成广播(广播会落到设置窗 / 弹窗里)
    let mut s = hatched();
    // 鸟在右下角(屁股 1860, 1008):脚下垫一个上沿在 1030 的窗口,屎落在它上面
    s.platform().windows = vec![(9, PRect::new(1600.0, 1030.0, 300.0, 300.0))];
    ev(&mut s, Event::Dev(DevAction::Poop));
    run(&mut s, 2500);
    assert_eq!(s.poop.tracked(), 1, "落在窗口 9 的上沿,要跟踪:{:?}", s.platform().calls);
    assert!(!s.platform().has("emit poop-redrop"), "窗口还在:不重落:{:?}", s.platform().calls);
    // 窗口关了:每秒看一眼,连续 3 次不在才重落到任务栏顶
    s.platform().windows.clear();
    s.platform().calls.clear();
    s.platform().targets.clear();
    run(&mut s, 5000);
    let f = s.platform();
    assert_eq!(f.count_of("emit poop-redrop"), 1, "{:?}", f.calls);
    let to: Vec<&str> = f.targets.iter().filter(|(_, e)| e == "poop-redrop").map(|(l, _)| l.as_str()).collect();
    assert_eq!(to, vec!["poop"], "只发舞台");
    assert!(f.has(r#""to":1040.0"#) && f.has(r#""fallSec":"#), "{:?}", f.calls);
    assert_eq!(s.poop.tracked(), 0, "只重落一次");
}

#[test]
fn stage_reload_repaints_static_footing_once_and_stays_quiet_in_dnd() {
    let mut s = hatched();
    s.platform().facts.origin = (910.0, 310.0);
    run(&mut s, 500);
    assert!(s.platform().has("emit branch"));
    s.platform().calls.clear();
    s.handle(Msg::StageRepaint);
    run(&mut s, 150);
    assert_eq!(s.platform().count_of("emit branch"), 1);
    assert_eq!(s.platform().count_of("emit shadow"), 1);
    assert!(!s.platform().has("emit sound"));
    ev(&mut s, Event::Dnd { on: true, active: true });
    s.platform().calls.clear();
    s.handle(Msg::StageRepaint);
    assert!(s.platform().calls.is_empty());
    assert_eq!(s.next_tick(), Tick::Stop);
}

#[test]
fn repair_drops_old_cracks_and_reapplies_clear_before_new_marks() {
    let mut s = hatched();
    s.platform().stage_ready = false;
    s.stage_or_queue("crack", "crack-at", json!({"x": 10}));
    s.platform().calls.clear();
    s.handle(Msg::RepairCrack);
    assert!(s.pending.is_empty());
    assert!(!s.platform().has("ensure crack"));
    s.handle(Msg::CrackReady);
    assert_eq!(s.platform().count_of("emit crack-clear"), 2);
    s.stage_or_queue("crack", "crack-at", json!({"x": 20}));
    ev(&mut s, Event::Dnd { on: true, active: true });
    assert_eq!(s.next_tick(), Tick::Stop);
    s.platform().stage_ready = true;
    s.handle(Msg::CrackReady);
    assert!(!s.platform().has("emit crack-at"));
    s.platform().calls.clear();
    ev(&mut s, Event::Dnd { on: false, active: true });
    s.stage_or_queue("crack", "crack-at", json!({"x": 30}));
    s.handle(Msg::CrackReady);
    let sent: Vec<_> = s.platform().calls.iter().filter(|c| c.starts_with("emit crack")).map(String::as_str).collect();
    assert_eq!(sent, ["emit crack-clear null", r#"emit crack-at {"x":20}"#, r#"emit crack-at {"x":30}"#]);
}

#[test]
fn a_crack_waits_for_its_stage_instead_of_being_lost() {
    // 裂纹舞台是第一次啄裂时才建的(异步):不记下来,第一次啄裂必然丢 = 裂纹晚一次啄击才出现
    let mut s = hatched();
    s.platform().stage_ready = false;
    s.platform().calls.clear();
    s.platform().targets.clear();
    s.stage_or_queue("crack", "crack-at", json!({ "x": 100.0, "y": 200.0 }));
    s.stage_or_queue("crack", "crack-at", json!({ "x": 110.0, "y": 200.0 }));
    assert!(!s.platform().has("emit crack-at"), "舞台没在听:先不发");
    // 舞台这才会听了:按序补发,只发裂纹舞台
    s.platform().stage_ready = true;
    run(&mut s, 100);
    let cracks: Vec<String> = s.platform().calls.iter().filter(|c| c.starts_with("emit crack-at")).cloned().collect();
    assert_eq!(cracks, vec![r#"emit crack-at {"x":100.0,"y":200.0}"#, r#"emit crack-at {"x":110.0,"y":200.0}"#], "{:?}", s.platform().calls);
    assert!(s.pending.is_empty());
    let to: Vec<&str> = s.platform().targets.iter().filter(|(_, e)| e == "crack-at").map(|(l, _)| l.as_str()).collect();
    assert_eq!(to, vec!["crack", "crack"]);
    // 舞台在听:直接发,不留尾巴
    s.platform().calls.clear();
    s.stage_or_queue("crack", "crack-at", json!({ "x": 120.0, "y": 200.0 }));
    assert_eq!(s.platform().count_of("emit crack-at"), 1);
    assert!(s.pending.is_empty());
    // 舞台永远起不来:最多攒 32 条,再多的挤掉最早的
    s.platform().stage_ready = false;
    for i in 0..40 {
        s.stage_or_queue("crack", "crack-at", json!({ "x": i, "y": 200.0 }));
    }
    assert_eq!(s.pending.len(), PENDING_MAX);
    assert_eq!(s.pending[0].payload["x"], 8.0);
}

#[test]
fn trace_lines_match_the_mac_vocabulary() {
    let mut s = hatched();
    s.set_trace(true);
    ev(&mut s, Event::Click);
    let f = s.platform();
    assert!(f.has("log ev click") && f.has("log cmd sound"), "{:?}", f.calls);
    assert!(f.has("log cmd anim happy"), "{:?}", f.calls);
    assert!(f.has("log cmd growth 1/100 ×0"), "{:?}", f.calls);
}

#[test]
fn without_hit_masks_the_bird_is_always_click_through() {
    let mut s = shell(fake());
    s.set_masks(None);
    s.launch(None);
    run(&mut s, 1600);
    s.platform().facts.cursor = (1810.0, 986.0);
    run(&mut s, 100);
    assert!(s.click_through(), "没有掩码:光标在鸟身上也穿透");
}

#[test]
fn fishing_pond_tracks_the_beak_at_300_percent_on_the_left_display() {
    let mut s = hatched();
    s.platform().facts = Facts {
        monitor: PRect::new(-3840., 0., 3840., 2160.),
        work: PRect::new(-3840., 0., 3840., 2016.),
        origin: (-3150., 480.), scale: 3., cursor: (0., 0.),
    };
    run(&mut s, 380);
    let branch = s.platform().calls.iter().find_map(|c| c.strip_prefix("emit branch ")).unwrap();
    let branch: serde_json::Value = serde_json::from_str(branch).unwrap();
    assert_eq!(branch["x"], -3150. + 80.*3.);
    assert_eq!(branch["y"], 480. + FEET_FROM_TOP*3.);
    assert_eq!(branch["scale"], 3.);
    ev(&mut s, Event::Menu(MenuAction::Fish));
    run(&mut s, 1100);
    assert_eq!(s.brain().anim(), Anim::Hover);
    let dx = if s.brain().facing_right() {120.} else {40.};
    let x = s.platform().facts.origin.0 + dx*3.;
    let y = 2016.-19.*3.;
    assert_eq!(s.pond, Some((x, y, 3.)));
    run(&mut s, 710);
    assert_eq!(s.brain().anim(), Anim::Dive);
    for _ in 0..32 {
        if !s.brain().is_moving() { break; }
        run(&mut s, 16);
    }
    assert_eq!(s.brain().anim(), Anim::Dive);
    assert!(!s.brain().is_moving());
    let (left, top) = s.platform().facts.origin;
    assert!((left + dx * 3. - x).abs() <= 1.);
    assert!((top + 122. * 3. - y).abs() <= 1.);
    assert_eq!(s.pond, Some((x, y, 3.)));
    run(&mut s, 100);
    assert_eq!(s.brain().anim(), Anim::FlyFish);
    assert_eq!(s.pond, None);
    let events: Vec<serde_json::Value> = s.platform().calls.iter()
        .filter_map(|c| c.strip_prefix("emit fx "))
        .map(|raw| serde_json::from_str(raw).unwrap()).collect();
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0]["kind"], "pond");
    assert_eq!(events[1]["kind"], "splash");
    for payload in events {
        assert_eq!(payload["x"], x);
        assert_eq!(payload["y"], y);
        assert_eq!(payload["scale"], 3.);
    }
}

#[test]
fn fishing_pond_catches_up_after_handshake_and_clears_on_interruption() {
    let mut s = hatched();
    s.platform().stage_ready = false;
    ev(&mut s, Event::Menu(MenuAction::Fish));
    run(&mut s, 1800);
    assert_eq!(s.brain().anim(), Anim::Dive);
    assert!(s.pond.is_none());
    s.platform().stage_ready = true;
    run(&mut s, 60);
    assert!(s.pond.is_some());
    ev(&mut s, Event::UserAway { system_sleep: false });
    assert!(s.pond.is_none());
    assert_eq!(s.platform().count_of(r#""kind":"pond""#), 1);
    assert_eq!(s.platform().count_of(r#""kind":"pond_clear""#), 1);
    assert!(!s.platform().has(r#""kind":"splash""#));
}

#[test]
fn fishing_mishap_plays_once_without_resetting_growth_or_the_selected_theme() {
    let mut s = hatched();
    s.handle(Msg::Settings(Settings { theme: "legacy".into(), ..Settings::default() }));
    let growth = s.growth().clone();
    ev(&mut s, Event::Menu(MenuAction::Miss));
    assert_eq!(s.brain().anim(), Anim::Miss);
    assert!(s.platform().has(r#"emit anim "miss""#));
    run(&mut s, 3210);
    ev(&mut s, Event::Menu(MenuAction::Miss));
    run(&mut s, 3270);
    assert_eq!(s.brain().anim(), Anim::Miss);
    run(&mut s, 160);
    assert_eq!(s.brain().anim(), Anim::Idle);
    assert_eq!(s.settings.theme, "fluff");
    assert_eq!(s.growth(), &growth);
    assert_eq!(s.platform().calls.iter().filter(|c| c.contains(r#"emit anim "miss""#)).count(), 1);
}

#[test]
fn review_relaunch_cooldown() {
    let mut s = hatched();
    s.platform().now = 600_000;
    let wall = s.platform().wall;
    ev(&mut s, Event::Menu(MenuAction::Feed));
    let save = s.platform().growths.last().unwrap().clone();
    assert_eq!(save.intimacy, 5);
    let mut f = fake();
    f.now = 0;
    f.wall.0 = wall.0 + 10_000;
    let mut relaunch = Shell::new(
        f,
        Brain::new(7),
        Some(solid_masks()),
        Settings::default(),
        save,
    );
    relaunch.launch(None);
    run(&mut relaunch, 1600);
    ev(&mut relaunch, Event::Menu(MenuAction::Feed));
    // 跨过半小时的真实时间，进程时钟不前进，仍应允许喂鱼。
    assert_eq!(relaunch.growth().last_feed_ms, Some(wall.0));
    assert_eq!(relaunch.growth().intimacy, 5);
    relaunch.platform().wall.0 = wall.0 + 1_800_000;
    ev(&mut relaunch, Event::Menu(MenuAction::Feed));
    assert_eq!(relaunch.growth().intimacy, 10);
}

#[test]
fn review_right_facing_hit() {
    let mut s = hatched();
    let mask = masks::get("fluff").unwrap();
    s.masks = Some(mask);
    s.platform().facts.cursor = (1919.0, 20.0);
    ev(&mut s, Event::Menu(MenuAction::CallOver));
    run(&mut s, 1190);
    assert!(s.brain().facing_right());
    assert_eq!(s.brain().anim(), Anim::Idle);
    let (x0, y0) = s.platform().facts.origin;
    let (mut missed, mut extra) = (0, 0);
    for ix in 0..80 {
        for iy in 0..80 {
            let x = (2 * ix + 1) as f64;
            let y = (2 * iy + 1) as f64;
            let rendered = mask.hit_at(Anim::Idle, s.anim_elapsed_ms(s.last_now), 160.0 - x, y, false);
            s.facts.cursor = (x0 + x, y0 + y);
            s.poll_input();
            let clickable = !s.click_through();
            if rendered && !clickable {
                missed += 1;
            }
            if !rendered && clickable {
                extra += 1;
            }
        }
    }
    assert_eq!((missed, extra), (0, 0), "missed and extra cells");
}
#[test]
fn review_synthetic_weather_log() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    // 拒绝 HTTP，构造本地错误。使用保留地址和虚构占位符，不发网络请求。
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .https_only(true)
        .build()
        .unwrap();
    let logs = std::cell::RefCell::new(Vec::new());
    let logger = |line: &str| logs.borrow_mut().push(line.to_owned());
    let mut fetch = weather::http_get_json(&client, &logger);
    assert!(fetch("http://example.invalid/now?key=DEMO_VALUE_438", &[]).is_none());
    let lines = logs.borrow();
    assert!(!lines.is_empty());
    assert!(lines.iter().any(|s| s.contains("example.invalid")));
    assert!(!lines.iter().any(|s| s.contains("DEMO_VALUE_438")));
}

#[test]
fn sprite_phase_survives_speed_changes_and_negative_monitor_positions() {
    let mut s = hatched();
    let t = s.anim_elapsed_ms(s.last_now);
    assert!(t > 0.);
    s.handle(Msg::Settings(Settings { speed: 1.5, ..Settings::default() }));
    assert_eq!(s.anim_elapsed_ms(s.last_now),t);
    assert_eq!(s.anim_elapsed_ms(s.last_now + 100), t + 150.);
    let mask = masks::get("fluff").unwrap();
    s.masks = Some(mask);
    for scale in [1.,1.25,1.5,1.75,2.] {
        s.facts.scale = scale;
        s.facts.origin = (-2218.,-124.);
        for (x,y) in [(3.,3.), (80.,100.), (160.,80.), (0.,-1.)] {
            s.facts.cursor = (-2218. + x*scale, -124. + y*scale);
            s.poll_input();
            assert_eq!(!s.click_through(),mask.hit_at(Anim::Idle,t,x,y,s.brain().facing_right()));
        }
    }
}

#[test]
fn hidden_or_interrupted_visitors_do_not_sing_after_recovery() {
    for action in [Event::Dnd{on:true,active:true}, Event::UserAway{system_sleep:true}, Event::Menu(MenuAction::ToggleVisibility)] {
        let mut s=hatched();
        ev(&mut s,Event::Dev(DevAction::Visitor));
        let token = visitor_token(&mut s);
        ev(&mut s,action);
        assert!(s.platform().has(&format!("emit visitor-dismiss {token}")));
        ev(&mut s, Event::VisitorSettled { token, tagged: false });
        assert!(!s.platform().has(r#"emit anim "sing""#));
        assert!(s.platform().has("emit visitors-clear"));
    }
}
#[test]
fn repeated_songs_emit_cues_but_repeated_mishaps_do_not_reset_the_track() {
    let mut s=hatched();
    for _ in 0..2 {ev(&mut s,Event::Menu(MenuAction::Sing)); run(&mut s,160);}
    assert_eq!(s.platform().count_of("emit sound null"),2);
    ev(&mut s,Event::Menu(MenuAction::Miss)); run(&mut s,300);
    let elapsed=s.brain().miss_elapsed_ms();
    assert!(elapsed>0);
    ev(&mut s,Event::Menu(MenuAction::Miss));
    assert_eq!(s.brain().miss_elapsed_ms(),elapsed);
    assert_eq!(s.platform().count_of(r#"emit anim "miss""#),1);
}

#[test]
fn repeated_one_shot_commands_restart_but_idle_keeps_the_same_phase() {
    let mut s=hatched();
    for anim in [Anim::Egg, Anim::Eat, Anim::Forage, Anim::Shake, Anim::Puff, Anim::Miss, Anim::Dive, Anim::FlyFish, Anim::Idle] {
        s.execute(Command::Anim(anim));
        s.last_now += 600;
        assert_eq!(s.anim_elapsed_ms(s.last_now),600.);
        s.execute(Command::Anim(anim));
        let expected = if anim == Anim::Idle { 600. } else { 0. };
        assert_eq!(s.anim_elapsed_ms(s.last_now), expected, "{}", anim.name());
    }
}

#[test]
fn feeding_twice_restarts_the_visual_take_but_does_not_award_twice() {
    let mut s = hatched();
    ev(&mut s,Event::Menu(MenuAction::Feed));
    let gained = s.growth().intimacy;
    run(&mut s,520);
    assert_eq!(s.brain().anim(), Anim::Eat);
    assert!(s.anim_elapsed_ms(s.last_now)>=520.);
    ev(&mut s,Event::Menu(MenuAction::Feed));
    assert_eq!(s.brain().anim(),Anim::Eat);
    assert_eq!(s.growth().intimacy,gained);
    assert_eq!(s.anim_elapsed_ms(s.last_now),0.);
    assert_eq!(s.platform().count_of(r#"emit anim "eat""#),2);
}

#[test]
fn short_tap_between_polls_is_delivered_once_even_with_echoes() {
    for duration in [0, 20, 48, 96] {
        for start in 1..=33 {
            let mut s = hatched();
            s.set_masks(masks::get("fluff"));
            let (x, y) = s.platform().facts.origin;
            s.platform().facts.cursor = (x + 80., y + 100.);
            run(&mut s, 32);
            let wall = s.platform().wall.0;
            let end = start + duration;
            let msg = Msg::SpriteTap { start_ms: wall + start, end_ms: wall + end };
            for t in 1..=198 {
                s.platform().wall.0 = wall + t;
                s.platform().down = (start..end).contains(&t);
                if t % 33 == 0 {
                    s.platform().now += 33;
                    s.step();
                }
                if t == end || t == end + 54 {
                    s.handle(msg.clone());
                }
            }
            assert_eq!(s.platform().count_of("log input: click"), 1);
            assert_eq!(s.platform().count_of("emit sound null"), 1);
        }
    }
}

#[test]
fn short_tap_respects_inactive_states_drag_and_transparent_pixels() {
    let active = || {
        let mut s = hatched();
        s.set_masks(masks::get("fluff"));
        let (x, y) = s.platform().facts.origin;
        s.platform().facts.cursor = (x + 80., y + 100.);
        run(&mut s, 32);
        assert!(!s.click_through());
        s
    };
    let mut s = active();
    let now = s.platform().wall.0;
    let msg = Msg::SpriteTap { start_ms: now - 20, end_ms: now };
    s.platform().facts.cursor = s.platform().facts.origin;
    s.handle(msg.clone());
    assert!(!s.platform().has("log input:"));
    for event in [
        Event::UserAway { system_sleep: false }, Event::UserAway { system_sleep: true },
        Event::Dnd { on: true, active: true }, Event::Menu(MenuAction::ToggleVisibility),
    ] {
        let mut s = active();
        ev(&mut s, event);
        s.handle(msg.clone());
        ev(&mut s, Event::UserBack);
        run(&mut s, 48);
        s.handle(msg.clone());
        assert!(!s.platform().has("log input:"));
    }
    let mut s = active();
    s.platform().down = true;
    run(&mut s, 96);
    s.platform().facts.cursor.0 -= 12.;
    run(&mut s, 48);
    s.handle(msg.clone());
    s.platform().down = false;
    run(&mut s, 32);
    s.handle(msg);
    assert_eq!(s.platform().count_of("log input: drag-start"), 1);
    assert!(!s.platform().has("log input: click"));
}

#[test]
fn a_dropped_click_through_message_is_repaired_without_waiting_for_another_hover() {
    let mut s = hatched();
    s.platform().facts.cursor=(1810.,986.);
    run(&mut s,100);
    assert!(!s.click_through());
    s.platform().calls.clear();
    s.platform().actual=Some(true);
    run(&mut s,400);
    assert_eq!(s.platform().calls.iter().filter(|x|*x=="through 0").count(),1);
    let calls:Vec<_>=s.platform().calls.iter().filter(|x|x.starts_with("through ")).cloned().collect();
    assert_eq!(calls,vec!["through 1","through 0"]);
    assert!(!s.platform().has("input: click-through restored"));
    s.platform().actual=Some(false);
    s.platform().calls.clear();
    run(&mut s,900);
    assert!(s.platform().calls.iter().any(|c|c.contains("click-through restored")));
    assert!(!s.platform().has("through 0"));
}
