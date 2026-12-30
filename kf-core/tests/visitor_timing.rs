// Regression for a real visit that landed at the host's former foraging spot,
// 597 points below the host. Each shell fixes the guest's destination on Pass.
use kf_core::brain::{sim::Sim, Anim, Event, MenuAction, Point, Rect, FEET_FROM_TOP, SIZE};

fn launch(speed: f64) -> Sim {
    let mut s = Sim::new(215, Sim::typical_screen(), 10);
    s.world.settings.speed = speed;
    s.world.settings.activity = 1.0;
    s.visitor_settle_ms = (3200.0 / speed) as i64;
    s.launch(None);
    while s.brain.is_busy() && s.now < 3300 {
        s.step();
    }
    assert_eq!(s.brain.anim(), Anim::Idle);
    s
}

fn wait(s: &mut Sim, ready: impl Fn(&Sim) -> bool, timeout: i64) {
    let end = s.now + timeout;
    while !ready(s) && s.now < end {
        s.step();
    }
    assert!(ready(s), "time={} state={:?}", s.now, s.brain.anim());
}

fn visit(s: &mut Sim) {
    s.send(Event::LanVisit {
        name: "翠鸟-215A".into(),
        theme: "fluff".into(),
    });
}

fn stays_for_song(s: &mut Sim) {
    let anchor = s.origin();
    let until = s.now + (5100.0 / s.world.settings.speed) as i64;
    let notes = s.stats.notes;
    while s.now < until {
        s.step();
        assert_eq!(
            s.origin(),
            anchor,
            "host drifted at {} in {:?}",
            s.now,
            s.brain.anim()
        );
        assert!(s.brain.is_on_screen() && !s.brain.is_stalled());
    }
    assert_eq!(s.stats.notes, notes + 1);
    assert_eq!(s.stats.toasts, 1);
    assert_eq!(s.stats.visitor_passes, 1);
}

#[test]
fn answering_host_faces_guest_on_both_sides_of_an_offset_work_area() {
    for settle_ms in [2736, 3200] {
        for (x, right) in [(240., true), (790., true), (791., false), (1250., false)] {
            let mut screen = Sim::typical_screen();
            // Left-side Dock moves the work area's centre to 790.
            screen.visible = Rect::new(140., 25., 1300., 805.);
            let mut s = Sim::new(215, screen, 4);
            s.visitor_settle_ms = settle_ms;
            let start = if right {
                screen.max_x()
            } else {
                screen.min_x()
            };
            s.launch(Some(Point::new(start, screen.ground() - FEET_FROM_TOP)));
            wait(&mut s, |s| !s.brain.is_busy(), 1800);
            s.set_cursor(Point::new(x, 500.));
            s.send(Event::Menu(MenuAction::CallOver));
            wait(&mut s, |s| !s.brain.is_busy(), 1300);
            assert_eq!(s.origin().x + SIZE / 2., x);
            assert_ne!(s.brain.facing_right(), right);
            visit(&mut s);
            s.run(settle_ms - 4);
            assert_ne!(s.brain.facing_right(), right);
            s.step();
            assert_eq!(s.stats.notes, 1);
            assert_eq!(s.brain.facing_right(), right);
        }
    }
}

#[test]
fn greeting_does_not_turn_a_host_flying_to_the_users_cursor() {
    let mut s = launch(1.0);
    visit(&mut s);
    s.run(3000);
    s.set_cursor(Point::new(s.world.screen.w, 500.));
    s.send(Event::Menu(MenuAction::CallOver));
    assert!(s.brain.facing_right());
    s.run(250);
    assert_eq!(s.stats.notes, 0, "手动叫过来已打断串门");
    assert!(s.brain.is_moving() && s.brain.facing_right());
}

#[test]
fn forage_finishes_its_pecks_without_leaving_the_guest_on_the_ground() {
    for rate in [0.5, 1.0, 1.5] {
        let mut s = launch(rate);
        s.send(Event::Menu(MenuAction::SceneForage));
        wait(&mut s, |s| s.brain.anim() == Anim::Forage, 2300);
        s.run(100);
        visit(&mut s);
        assert_eq!(s.stats.visitor_passes, 1);
        assert_eq!(s.brain.anim(), Anim::Forage);
        stays_for_song(&mut s);
        assert_eq!(s.brain.anim(), Anim::Idle);
        s.send(Event::Menu(MenuAction::CallOver));
        assert!(s.brain.is_moving());
    }
}

#[test]
fn flight_and_fishing_finish_at_a_safe_landing_before_guest_launch() {
    for rate in [0.5, 1.0, 1.5] {
        for act in [
            MenuAction::SceneForage,
            MenuAction::CallOver,
            MenuAction::Fish,
        ] {
            let mut s = launch(rate);
            s.send(Event::Menu(act));
            s.run(170);
            assert!(s.brain.is_moving());
            visit(&mut s);
            assert_eq!(s.stats.visitor_passes, 0);
            wait(&mut s, |s| s.stats.visitor_passes == 1, 8300);
            assert!(!s.brain.is_moving());
            if act == MenuAction::Fish {
                assert_eq!(s.stats.splashes, 1);
            }
            stays_for_song(&mut s);
        }
    }
}

#[test]
fn visitor_during_water_contact_preserves_splash_and_catch() {
    let mut s = launch(1.0);
    s.send(Event::Menu(MenuAction::Fish));
    wait(
        &mut s,
        |s| s.brain.anim() == Anim::Dive && !s.brain.is_moving(),
        3900,
    );
    visit(&mut s);
    assert_eq!(s.stats.visitor_passes, 0);
    wait(&mut s, |s| s.stats.visitor_passes == 1, 1250);
    assert_eq!(s.stats.splashes, 1);
    assert_eq!(s.brain.anim(), Anim::Eat);
    stays_for_song(&mut s);
}

#[test]
fn perched_host_stays_if_its_window_moves_or_closes_then_dragging_still_works() {
    for close in [false, true] {
        let mut s = launch(1.0);
        let id = s.add_window(Rect::new(120., 280., 600., 320.));
        s.send(Event::Menu(MenuAction::Perch));
        wait(&mut s, |s| s.brain.on_window(), 2000);
        visit(&mut s);
        if close {
            s.remove_window(id);
        } else {
            s.move_window(id, Rect::new(620., 580., 600., 320.));
        }
        stays_for_song(&mut s);
        assert!(!s.brain.on_window());
        s.send(Event::DragBegin);
        let target = Point::new(440., s.world.screen.ground() - FEET_FROM_TOP);
        s.drop_at(target);
        assert_eq!(s.origin(), target);
    }
}

#[test]
fn interruption_discards_waiting_visit_and_never_replays_it_on_unlock() {
    for ev in [
        Event::DragBegin,
        Event::UserAway { system_sleep: true },
        Event::UserAway {
            system_sleep: false,
        },
        Event::Dnd {
            on: true,
            active: true,
        },
        Event::Menu(MenuAction::ToggleVisibility),
        Event::LanDepart,
    ] {
        let mut s = launch(1.0);
        s.send(Event::Menu(MenuAction::Fish));
        visit(&mut s);
        s.send(ev);
        s.run(1800);
        if s.brain.is_dragging() {
            let target = Point::new(2. * SIZE, s.world.screen.ground() - FEET_FROM_TOP);
            s.drop_at(target);
        }
        if s.brain.is_user_sleeping() {
            s.send(Event::UserBack);
        }
        if s.brain.is_dnd() {
            s.send(Event::Dnd {
                on: false,
                active: true,
            });
        }
        s.run(5500);
        assert_eq!(s.stats.toasts, 0);
        assert!(!s.brain.is_stalled());
    }
}

#[test]
fn cancelled_guest_callbacks_cannot_answer_after_drag_or_dnd() {
    for dnd in [true, false] {
        let mut s = launch(1.0);
        visit(&mut s);
        s.run(300);
        if dnd {
            s.send(Event::Dnd {
                on: true,
                active: true,
            });
            s.send(Event::Dnd {
                on: false,
                active: true,
            });
        } else {
            s.send(Event::DragBegin);
            let pos = Point::new(420.0, s.world.screen.ground() - FEET_FROM_TOP);
            s.drop_at(pos);
            assert_eq!(s.origin(), pos);
        }
        s.send(Event::VisitorSettled { token: 1, tagged: true });
        assert_eq!(s.stats.notes, 0);
        assert!(!s.brain.is_stalled());
    }
}

#[test]
fn incoming_visit_cannot_abort_hiding_or_a_departure() {
    for leave in [true, false] {
        let mut s = launch(1.0);
        s.send(if leave {
            Event::LanDepart
        } else {
            Event::Menu(MenuAction::ToggleVisibility)
        });
        s.run(150);
        visit(&mut s);
        s.run(1400);
        assert!(!s.brain.is_on_screen());
        assert_eq!(s.stats.toasts, 0);
        assert_eq!(s.stats.visitor_passes, 0);
        s.run(5000);
        assert_eq!(s.brain.is_on_screen(), leave);
        assert_eq!(s.stats.toasts, 0);
    }
}

#[test]
fn duplicate_replaced_and_unrelated_landings_cannot_echo() {
    let mut s = launch(1.0);
    visit(&mut s);
    let old = s.stats.last_visitor_token;
    s.run(400);
    visit(&mut s);
    assert_eq!((s.stats.visitor_passes, s.stats.toasts), (1, 1));
    s.send(Event::Click);
    s.run(1000);
    assert_eq!(s.stats.visitor_dismissals, 1);
    visit(&mut s);
    let current = s.stats.last_visitor_token;
    assert_ne!(old, current);
    s.run(1850); // Old renderer callback arrives during the new flight.
    s.send(Event::VisitorSettled { token: current, tagged: false });
    s.send(Event::VisitorFailed { token: old });
    assert_eq!((s.stats.visitor_landings, s.stats.notes), (0, 0));
    s.run(1400);
    assert_eq!(s.brain.anim(), Anim::Sing);
    s.send(Event::VisitorSettled { token: current, tagged: true });
    s.send(Event::VisitorFailed { token: current });
    assert_eq!((s.stats.visitor_landings, s.stats.notes, s.stats.lan_peeps), (1, 1, 0));
}

#[test]
fn no_landing_or_failed_stage_releases_host_without_fake_answer() {
    for failed in [false, true] {
        let mut s = launch(1.0);
        s.visitor_settle_ms = 6000;
        visit(&mut s);
        let token = s.stats.last_visitor_token;
        if failed {
            s.send(Event::VisitorFailed { token });
        } else {
            s.run(5320);
        }
        assert_eq!(s.stats.visitor_dismissals, 1);
        s.send(Event::VisitorSettled { token, tagged: true });
        assert_eq!((s.stats.visitor_landings, s.stats.notes), (0, 0));
        visit(&mut s);
        assert_eq!(s.stats.visitor_passes, 2);
        assert!(!s.brain.is_stalled());
    }
}

#[test]
fn disabled_duet_still_records_a_real_visit_without_a_song() {
    let mut s = launch(1.0);
    s.world.settings.lan_duet = false;
    visit(&mut s);
    s.run(3400);
    assert_eq!((s.stats.visitor_landings, s.stats.notes), (1, 0));
    assert_ne!(s.brain.anim(), Anim::Sing);
}

#[test]
fn second_neighbour_waits_for_first_exchange_without_replacing_it() {
    let mut s = launch(1.0);
    visit(&mut s);
    s.run(250);
    s.send(Event::LanVisit { name: "另一只鸟".into(), theme: "fluff".into() });
    s.run(4500);
    assert_eq!((s.stats.visitor_passes, s.stats.visitor_landings), (1, 1));
    s.run(3850);
    assert_eq!((s.stats.visitor_passes, s.stats.visitor_landings, s.stats.notes), (2, 2, 2));
}
