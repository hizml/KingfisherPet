//! 持久性格从原有亲密度读取。这里仅存短时节奏，不记录用户轨迹，也不改存档格式。
use super::*;

#[derive(Default)]
pub(super) struct Temperament {
    burst_since: i64,
    touches: u8,
    quiet_until: i64,
    next_voice: i64,
    last_active: i64,
    tucked_in: bool,
    next_shelter: i64,
}

impl Temperament {
    pub(super) fn active_at(&mut self, now: i64) {
        self.last_active = now;
        self.tucked_in = false;
    }

    pub(super) fn calm(&mut self) {
        self.touches = 0;
        self.quiet_until = 0;
        self.next_voice = 0;
    }

    pub(super) fn sheltered(&mut self, now: i64) {
        self.next_shelter = now.saturating_add(4 * 60_000);
    }

    pub(super) fn chirp_allowed(&mut self, now: i64) -> bool {
        if now < self.next_voice || self.needs_space(now) {
            return false;
        }
        self.next_voice = now.saturating_add(550);
        true
    }

    pub(super) fn needs_space(&self, now: i64) -> bool {
        now < self.quiet_until
    }

    fn overwhelmed(&mut self, now: i64, stage: u8) -> bool {
        if self.needs_space(now) {
            return false;
        }
        if self.touches == 0 || now.saturating_sub(self.burst_since) > 3_000 {
            self.burst_since = now;
            self.touches = 0;
        }
        self.touches += 1;
        // 一次轻点、一次双击都安全，越熟悉越有耐心。
        if self.touches < 3 + stage / 2 {
            return false;
        }
        self.touches = 0;
        self.quiet_until = now.saturating_add(6_000);
        true
    }
}

impl Brain {
    // happy 的前十帧是跳一下，熟悉后才会再蹭蹭手。
    pub(super) fn pet_duration(&self) -> f64 {
        if self.growth.stage() >= 2 {
            16.0 / 15.0
        } else {
            10.0 / 15.0
        }
    }

    pub(super) fn react_to_attention(&mut self) -> bool {
        if self.temperament.needs_space(self.t) {
            // 正在炸毛时反复点击，保留演出，不重复加分或叠加声音。
            if self
                .hold
                .as_ref()
                .is_some_and(|h| h.next == HoldNext::TakeSpace)
            {
                return true;
            }
            // 仍能点醒、打断和拖动，只有反应比较害羞。
            self.begin_action();
            self.enter(Anim::Hide);
            self.hold(0.85, HoldNext::Finish);
            return true;
        }
        if !self.temperament.overwhelmed(self.t, self.growth.stage()) {
            return false;
        }
        self.begin_action();
        self.enter(Anim::Puff);
        self.emit(Command::Effect(Effect::Mood {
            mood: Mood::Anger,
            offset: self.head_offset(80.0, 80.0, 44.0),
        }));
        self.hold(0.9, HoldNext::TakeSpace);
        true
    }

    // 先炸毛再走几小步。树枝、移动的窗口或角落里没有安全落脚点就用翅膀挡脸。
    pub(super) fn take_space(&mut self) {
        let s = self.scr();
        let p = self.pos;
        let dx = self.world.cursor.x - p.x - SIZE / 2.0;
        let right = if dx.abs() < 5.0 {
            p.x + SIZE / 2.0 < s.visible.mid_x()
        } else {
            dx < 0.0
        };
        let dest = Point::new(p.x + if right { 48.0 } else { -48.0 }, p.y);
        let safe = match &self.perch {
            Some(w) => {
                !w.win_moving
                    && Some(w.last_rect) == self.world.perched_rect
                    && dest.x >= w.last_rect.x
                    && dest.x + SIZE <= w.last_rect.right()
            }
            None => (p.y + FEET_FROM_TOP - s.ground()).abs() < 1.0,
        };
        if self.t >= self.guest_until
            && self.in_screen(dest)
            && safe
            && s.visible.contains(self.world.cursor)
        {
            self.face(right);
            self.enter(Anim::Walk);
            self.move_to(
                dest,
                48.0 / 70.0,
                Path::Linear,
                MoveNext::AfterWalk {
                    on_win: self.on_window(),
                    win: self.perch.as_ref().map(|p| p.id),
                    fly_off: false,
                },
            );
        } else {
            self.enter(Anim::Hide);
            self.hold(1.15, HoldNext::Finish);
        }
    }

    pub(super) fn respond_to_surroundings(&mut self) -> bool {
        let night = matches!(self.world.hour, 22..=23 | 0..=5);
        let idle_for = self.t.saturating_sub(self.temperament.last_active);
        // 每次光标静止很久只触发一次。手动场景、串门、锁屏均优先。
        if !self.temperament.tucked_in && idle_for >= if night { 60_000 } else { 180_000 } {
            self.temperament.tucked_in = true;
            self.begin_action();
            self.enter(Anim::Sleep);
            self.start_zzz();
            self.hold(if night { 65.0 } else { 24.0 }, HoldNext::FinishIfSleep);
            return true;
        }
        let rain = self.weather.as_ref().is_some_and(|w| {
            matches!(
                w.main,
                WeatherKind::RainLight | WeatherKind::RainHeavy | WeatherKind::Thunder
            )
        });
        if rain && self.t >= self.temperament.next_shelter {
            self.begin_action();
            self.play_hide();
            return true;
        }
        false
    }
}
