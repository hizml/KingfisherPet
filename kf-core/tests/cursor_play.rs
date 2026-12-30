//! 鼠标互动只以虚拟桌面采样驱动，复用两个平台的节拍。
use kf_core::brain::sim::Sim;
use kf_core::brain::{Anim, DevAction, Event, MenuAction, Point, Rect, FEET_FROM_TOP, SIZE};

fn idle(step: i64, x: f64) -> Sim {
    let screen = Sim::typical_screen();
    let mut s = Sim::new(1, screen, step);
    s.launch(Some(Point::new(x, screen.ground() - FEET_FROM_TOP)));
    s.run(1450);
    assert_eq!(s.brain.anim(), Anim::Idle);
    s
}

fn wave(s: &mut Sim, dir: f64) {
    let start = s.origin();
    for d in [132., 192., 132., 192.] {
        s.set_cursor(Point::new(start.x + SIZE / 2.0 + dir * d, start.y + 75.));
        s.run(100);
    }
}

#[test]
fn watches_then_hops_once_beside_pointer_at_both_shell_rates() {
    for step in [16, 33] {
        for dir in [-1., 1.] {
            let mut s = idle(step, 600.);
            let start = s.origin();
            wave(&mut s, dir);
            assert_eq!(s.entered(Anim::Watch), 1);
            assert!(s.brain.is_moving() && s.brain.anim() == Anim::Fly);
            assert_eq!(s.brain.facing_right(), dir > 0.);
            assert!(s.origin().y < start.y);
            s.run(400);
            assert_eq!(s.brain.anim(), Anim::Happy);
            assert_eq!(s.origin().y, start.y);
            assert!((s.origin().x - start.x) * dir > 0.);
            assert!((s.world.cursor.x - s.origin().x - SIZE / 2.).abs() >= 100.);
            s.run(750);
            assert_eq!(s.brain.anim(), Anim::Idle);
            wave(&mut s, dir);
            assert_eq!(s.entered(Anim::Fly), 1);
            assert_eq!(s.stats.sounds, 1);
            assert_eq!(
                (
                    s.stats.poops,
                    s.stats.cracks,
                    s.stats.growth_cmds,
                    s.stats.lan_peeps
                ),
                (0, 0, 0, 0)
            );
            assert_eq!(s.stats.out_of_bounds, 0);
        }
    }
}

#[test]
fn ordinary_pass_jitter_stillness_and_distant_shaking_do_not_chase() {
    for path in [
        vec![-300., -200., -110., 0., 100., 210., 290.],
        vec![142., 148., 140., 147., 149., 151.],
        vec![110., 110., 110., 110., 110.],
        vec![320., 390., 320., 390., 320.],
        vec![110., 170., 110., 110., 110.],
        vec![110., 170., f64::NAN, 110., 170.],
    ] {
        let mut s = idle(33, 600.);
        for x in path {
            s.set_cursor(Point::new(680. + x, 770.));
            s.run(130);
        }
        assert!(!s.brain.is_moving());
        assert_eq!(s.stats.sounds, 0);
        assert_eq!(s.entered(Anim::Happy), 0);
        assert!(s.entered(Anim::Watch) <= 1);
    }
}

#[test]
fn approaching_turns_the_head_without_taking_over() {
    let mut s = idle(33, 600.);
    s.set_cursor(Point::new(880., 770.));
    s.run(100);
    s.set_cursor(Point::new(850., 768.));
    s.run(240);
    assert!(s.brain.facing_right());
    assert_eq!(s.brain.anim(), Anim::Watch);
    assert!(!s.brain.is_busy());
    s.run(850);
    assert_eq!(s.brain.anim(), Anim::Idle);
}

#[test]
fn pointer_returning_or_leaving_cancels_both_legs() {
    for wait in [0, 200] {
        for target in [
            Point::new(770., 760.),
            Point::new(-1., 760.),
            Point::new(50., 100.),
        ] {
            let mut s = idle(16, 600.);
            wave(&mut s, 1.);
            s.run(wait);
            assert!(s.brain.is_moving());
            s.set_cursor(target);
            s.step();
            assert!(!s.brain.is_moving());
            assert!(s.origin().x + SIZE < target.x || s.origin().x > target.x);
            assert_eq!(s.origin().y + FEET_FROM_TOP, s.world.screen.ground());
            s.run(900);
            assert_eq!(s.brain.anim(), Anim::Idle);
            assert_eq!(s.stats.sounds, u64::from(target.x == 770.));
        }
    }
}

#[test]
fn sleep_dnd_drag_and_manual_peck_have_priority() {
    for event in [
        Event::UserAway {
            system_sleep: false,
        },
        Event::UserAway { system_sleep: true },
        Event::Dnd {
            on: true,
            active: true,
        },
        Event::DragBegin,
        Event::Menu(MenuAction::Peck),
        Event::Dev(DevAction::Sleep),
    ] {
        let mut s = idle(33, 600.);
        wave(&mut s, 1.);
        let peck = matches!(event, Event::Menu(MenuAction::Peck));
        s.send(event);
        wave(&mut s, -1.);
        assert!(!s.brain.is_moving());
        assert_eq!(s.entered(Anim::Happy), 0);
        assert_eq!(s.entered(Anim::Fly), 1);
        if peck {
            s.run(800);
            assert!(s.stats.cracks >= 3);
        }
    }
}

#[test]
fn hop_stays_on_window_and_follows_it_afterwards() {
    let mut s = idle(16, 600.);
    let id = s.add_window(Rect::new(100., 340., 770., 350.));
    s.send(Event::Menu(MenuAction::Perch));
    s.run(1300);
    assert!(s.brain.on_window());
    wave(&mut s, 1.);
    s.run(480);
    assert!(s.brain.on_window() && s.brain.anim() == Anim::Happy);
    assert_eq!(s.origin().y + FEET_FROM_TOP, 340.);
    let x = s.origin().x;
    s.move_window(id, Rect::new(140., 340., 770., 350.));
    s.run(200);
    assert!((s.origin().x - x - 40.).abs() < 0.5);
}
