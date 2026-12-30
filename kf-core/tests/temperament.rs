//! Character beats share the same clock, interruptions and saves on both platforms.
use kf_core::brain::{
    path_point, sim::Sim, Anim, DevAction, Event, MenuAction, MoveSpec, Path, Point, Screen,
    WeatherKind, WeatherNow, FEET_FROM_TOP, SIZE,
};
use kf_core::growth::GrowthState;

fn pet(step: i64, score: i64, x: f64) -> Sim {
    let screen = Sim::typical_screen();
    let mut s = Sim::new(216, screen, step);
    s.brain
        .set_growth(GrowthState::new(score, 2, None, None, 20_000, 0));
    s.launch(Some(Point::new(x, screen.ground() - FEET_FROM_TOP)));
    s.run(1450);
    assert_eq!(s.brain.anim(), Anim::Idle);
    s
}

fn wave(s: &mut Sim, sign: f64) {
    let p = s.origin();
    for d in [132., 192., 132., 192.] {
        s.set_cursor(Point::new(p.x + SIZE / 2. + sign * d, p.y + 70.));
        s.run(100);
    }
}

fn until(s: &mut Sim, anim: Anim, max: i64) {
    let deadline = s.now + max;
    while s.now < deadline && s.brain.anim() != anim {
        s.step();
    }
    assert_eq!(s.brain.anim(), anim, "t={}", s.now);
}

#[test]
fn a_second_wave_during_hop_cooldown_still_gets_a_look() {
    for step in [16, 33] {
        let mut s = pet(step, 0, 600.);
        wave(&mut s, 1.);
        s.run(2850);
        let x = s.origin();
        wave(&mut s, -1.);
        assert_eq!(s.brain.anim(), Anim::Watch);
        assert!(!s.brain.facing_right());
        assert_eq!(
            (s.entered(Anim::Fly), s.stats.sounds, s.origin()),
            (1, 1, x)
        );
        assert_eq!(s.stats.growth_cmds, 0);
    }
}

#[test]
fn a_bonded_bird_comes_closer_and_finishes_its_nuzzle() {
    for (score, step, expect) in [(0, 70., Anim::Idle), (40, 90., Anim::Happy)] {
        let mut s = pet(10, score, 600.);
        wave(&mut s, 1.);
        s.run(1150);
        assert_eq!(s.brain.anim(), expect);
        assert_eq!(s.origin().x, 600. + step);
        assert!(s.world.cursor.x - s.origin().x >= SIZE + 22.);
        assert_eq!(s.brain.growth().intimacy, score);
        s.run(400);
        assert_eq!(s.brain.anim(), Anim::Idle);
        s.send(Event::Click);
        s.run(850);
        assert_eq!(s.brain.anim(), expect);
        assert_eq!(s.brain.growth().intimacy, score + 1);
        assert_eq!(s.stats.growth_cmds, 1);
    }
}

fn tease(s: &mut Sim, count: usize) {
    let p = s.origin();
    s.set_cursor(Point::new(p.x + 100., p.y + 65.));
    for _ in 0..count {
        s.send(Event::Click);
        s.run(100);
    }
}

#[test]
fn rapid_clicks_make_it_take_one_step_back_then_calm_down() {
    for (score, patience) in [(0, 3), (40, 4), (80, 5)] {
        let mut s = pet(33, score, 600.);
        tease(&mut s, patience - 1);
        assert_eq!(s.brain.anim(), Anim::Happy);
        tease(&mut s, 3);
        assert_eq!(s.brain.anim(), Anim::Puff);
        assert_eq!(
            (s.stats.sounds, s.stats.growth_cmds, s.stats.moods),
            (1, 1, 1)
        );
        s.run(1300);
        assert_eq!(s.origin().x, 552.);
        assert_eq!(s.entered(Anim::Walk), 1);
        s.send(Event::Click);
        assert_eq!(s.brain.anim(), Anim::Hide);
        s.run(6400);
        s.send(Event::Click);
        assert_eq!(s.brain.anim(), Anim::Happy);
        assert_eq!(s.brain.growth().intimacy, score + 1);
        assert_eq!(s.stats.out_of_bounds, 0);
    }
}

#[test]
fn too_many_waves_cannot_pull_it_off_the_edge() {
    let mut s = pet(10, 0, 0.);
    wave(&mut s, 1.);
    s.run(1100);
    wave(&mut s, 1.);
    wave(&mut s, 1.);
    assert_eq!(s.brain.anim(), Anim::Puff);
    s.run(1650);
    assert_eq!(s.entered(Anim::Fly), 1);
    assert_eq!(s.stats.out_of_bounds, 0);
    let mut s = pet(10, 0, 0.);
    tease(&mut s, 3);
    until(&mut s, Anim::Hide, 1300);
    assert_eq!(s.origin().x, 0.);
    assert_eq!(s.stats.moves, 0);
    assert_eq!(s.stats.rains, 0);
}

#[test]
fn pause_during_a_tantrum_discards_the_pending_move() {
    for sleep in [false, true] {
        let mut s = pet(16, 0, 600.);
        tease(&mut s, 3);
        s.send(Event::UserAway {
            system_sleep: sleep,
        });
        s.run(1200);
        assert_eq!(s.stats.moves, 0);
        s.send(Event::UserBack);
        s.send(Event::Click);
        assert_eq!(s.brain.anim(), Anim::Happy);
        s.run(1550);
        assert_eq!(s.stats.moves, 0);
    }
}

#[test]
fn a_catch_ends_with_one_shake_while_a_gift_or_miss_stays_dry() {
    for speed in [0.5, 1., 1.5] {
        let mut s = pet(16, 0, 600.);
        s.world.settings.speed = speed;
        s.send(Event::Menu(MenuAction::Fish));
        until(&mut s, Anim::FlyFish, 5500);
        let water = s.origin().y;
        s.run((460. / speed) as i64);
        assert!(s.origin().y < water - 20.);
        until(&mut s, Anim::Eat, 2400);
        until(&mut s, Anim::Shake, 3100);
        assert_eq!(
            (s.stats.droplets, s.stats.splashes, s.stats.growth_cmds),
            (1, 1, 1)
        );
        s.send(Event::Menu(MenuAction::Feed));
        until(&mut s, Anim::Idle, 5000);
        s.send(Event::Menu(MenuAction::Miss));
        until(&mut s, Anim::Idle, 17000);
        assert_eq!((s.stats.droplets, s.stats.poops), (1, 0));
        assert_eq!(s.brain.growth().intimacy, 6);
    }
}

#[test]
fn flight_anticipates_lifts_and_brakes_without_crossing_the_edge() {
    let m = MoveSpec {
        from: Point::new(0., 630.),
        to: Point::new(1180., 630.),
        dur_ms: 1000,
        path: Path::Flight,
    };
    assert_eq!(path_point(&m, 0.06), m.from);
    let mut last = m.from;
    for i in 1..=100 {
        let p = path_point(&m, i as f64 / 100.);
        assert!(p.x >= last.x && p.x <= m.to.x && p.y > 0. && p.y <= 630.);
        last = p;
    }
    assert_eq!(last, m.to);
    assert!(path_point(&m, 0.5).y < 570.);
    assert!(last.x - path_point(&m, 0.99).x < 1.);
}

#[test]
fn long_inactivity_triggers_one_interruptible_rest() {
    for (hour, wait) in [(1, 60_000), (12, 180_000)] {
        let mut s = pet(33, 0, 600.);
        s.set_hour(hour);
        s.now += wait;
        s.step();
        assert_eq!(s.brain.anim(), Anim::Sleep);
        s.run(19000);
        assert_eq!(s.brain.anim(), Anim::Sleep);
        s.send(Event::Click);
        assert_eq!(s.brain.anim(), Anim::Happy);
        assert!(s.brain.wants_tick());
    }
}

#[test]
fn night_and_rain_reactions_do_not_stack_or_override_manual_actions() {
    let mut s = pet(16, 0, 600.);
    s.set_hour(3);
    let rain = Event::Weather(Some(WeatherNow {
        main: WeatherKind::RainLight,
        hot: false,
        cold: false,
        alert_ids: vec![],
    }));
    s.send(Event::Menu(MenuAction::Fish));
    s.send(rain.clone());
    until(&mut s, Anim::Shake, 8000);
    until(&mut s, Anim::Hide, 12000);
    assert_eq!(s.stats.rains, 1);
    for _ in 0..10 {
        s.send(rain.clone());
        s.run(8000);
    }
    assert_eq!(s.stats.rains, 1);
    assert_eq!(s.stats.suns, 0);
    assert_eq!(s.stats.out_of_bounds, 0);
}

#[test]
fn thinking_while_the_display_is_unavailable_retries() {
    let mut s = pet(16, 0, 600.);
    s.world.screen = Screen::default();
    s.run(9500);
    assert!(s.brain.wants_tick());
    s.world.screen = Sim::typical_screen();
    s.send(Event::ScreenChanged);
    s.run(45000);
    assert!(s.stats.moves + s.stats.effects > 0);
    assert_eq!(s.stats.frozen_while_visible, 0);
}

#[test]
fn an_affection_visit_faces_the_pointer_without_occupying_it() {
    for x in [12., 700., 1400.] {
        let mut s = pet(16, 75, 600.);
        s.set_cursor(Point::new(x, 400.));
        s.send(Event::Dev(DevAction::Visit));
        until(&mut s, Anim::Watch, 1800);
        let dx = x - s.origin().x - SIZE / 2.;
        assert!(dx.abs() > SIZE / 2. + 12.);
        assert_eq!(s.brain.facing_right(), dx > 0.);
    }
}

// Two virtual hours per clock setting. Mix invalid display snapshots, high
// activity, mood changes and interruptions at arbitrary points in a movement.
#[test]
fn extended_interaction_and_wake_cycles_keep_one_live_schedule() {
    use kf_core::brain::Rng;
    for (i, step) in [16, 33, 50].into_iter().enumerate() {
        let mut rng = Rng::seed(216 + i as u64);
        let mut s = pet(step, 40 * i as i64, 600.);
        s.world.settings.activity = 1.0;
        let mut locks = 0;
        while s.now < 7_200_000 {
            s.world.settings.speed = [0.5, 1., 1.5][rng.below(3) as usize];
            s.set_hour(((s.now / 300000) % 24) as u8);
            let op = rng.below(12);
            let prev = (s.now, op, s.brain.anim(), s.origin());
            match op {
                0 => tease(&mut s, 5),
                1 => wave(&mut s, if rng.coin() { 1. } else { -1. }),
                2 => s.send(Event::Menu(MenuAction::Fish)),
                3 => s.send(Event::Menu(MenuAction::Miss)),
                4 => s.send(Event::Menu(MenuAction::Feed)),
                5 => s.send(Event::Menu(MenuAction::CallOver)),
                6 => s.send(Event::Weather(Some(WeatherNow {
                    main: if rng.coin() {
                        WeatherKind::RainHeavy
                    } else {
                        WeatherKind::Sunny
                    },
                    hot: false,
                    cold: false,
                    alert_ids: vec![],
                }))),
                7 => {
                    let sleep = rng.coin();
                    s.send(Event::UserAway {
                        system_sleep: sleep,
                    });
                    s.send(Event::Dnd {
                        on: true,
                        active: true,
                    });
                    let before = s.stats.sounds;
                    s.send(Event::Click);
                    s.run(700);
                    assert_eq!(s.stats.sounds, before);
                    s.send(Event::Dnd {
                        on: false,
                        active: true,
                    });
                    s.send(Event::UserBack);
                    locks += 1;
                }
                8 if !s.brain.is_busy() => {
                    s.world.screen = Screen::default();
                    s.run(6900);
                    s.world.screen = Sim::typical_screen();
                    s.send(Event::ScreenChanged);
                }
                _ => s.set_cursor(Point::new(rng.range(0., 1440.), rng.range(25., 830.))),
            }
            s.run(200 + rng.below(6000) as i64);
            assert_eq!(
                s.stats.out_of_bounds,
                0,
                "{prev:?} end={} {:?} {:?}",
                s.now,
                s.brain.anim(),
                s.origin()
            );
        }
        assert!(locks > 100);
        assert_eq!(s.stats.out_of_bounds, 0);
        assert_eq!(s.stats.frozen_while_visible, 0);
        assert_eq!(s.stats.idle_tick_side_effects, 0);
        assert_eq!(s.stats.growth_violations, 0);
        assert!(s.stats.max_stall_ms <= step);
    }
}
