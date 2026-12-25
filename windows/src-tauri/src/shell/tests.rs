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
fn click_chirps_blushes_and_persists_growth() {
    let mut s = hatched();
    ev(&mut s, Event::Click);
    let f = s.platform();
    assert!(f.has("emit sound null") && f.has(r#"emit anim "happy""#));
    assert_eq!(f.growths.last().unwrap().intimacy, 1);
    assert!(f.tray.last().unwrap().1.as_deref().unwrap_or("").contains("1/100"), "{:?}", f.tray);
    assert!(f.has("emit mute null") == false, "点击不该碰静音");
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
    assert!(f.has(r#"emit anim "egg""#), "隐藏前最后一帧换成蛋");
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
    assert!(f.has(r#""show":true,"theme":"flat","x":500.0,"y":442.0}"#), "{:?}", f.calls);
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
fn visitor_pass_gets_answered_when_it_settles() {
    let mut s = hatched();
    ev(&mut s, Event::Dev(DevAction::Visitor));
    let f = s.platform();
    assert!(f.has(r#""kind":"visitor""#) && f.has(r#""x":1810.0,"y":986.0"#), "访客从鸟正中起飞(跟着鸟的位置):{:?}", f.calls);
    assert!(!f.has(r#"emit anim "sing""#), "访客还没停稳,先不唱");
    run(&mut s, 3600);
    let f = s.platform();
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
    let f = s.platform();
    assert!(f.has(r#""theme":"ink""#) && f.has(r#""spd":1.5"#), "{:?}", f.calls);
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
    // 舞台没起来:当作访客已经停稳,鸟照常往下走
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
