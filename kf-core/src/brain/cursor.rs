//! 鼠标逗鸟。只看空闲时的当前采样、上一采样和水平折返点，不保存轨迹，不另起轮询。
use super::*;

const RADIUS: f64 = 240.0;
const STROKE: f64 = 36.0;
const GESTURE_MS: i64 = 1_200;
const COOLDOWN_MS: i64 = 8_000;
const CLEARANCE: f64 = SIZE / 2.0 + 22.0;

#[derive(Default)]
pub(super) struct CursorPlay {
    stroke: Option<Stroke>,
    glance_end: Option<i64>,
    next_glance: i64,
    next_hop: i64,
}

struct Stroke {
    start: i64,
    last: i64,
    point: Point,
    first: Point,
    edge: f64,
    direction: f64,
    turns: u8,
}

impl Stroke {
    fn new(now: i64, p: Point) -> Self {
        Self {
            start: now,
            last: now,
            point: p,
            first: p,
            edge: p.x,
            direction: 0.0,
            turns: 0,
        }
    }

    fn sample(&mut self, now: i64, p: Point) {
        let dx = p.x - self.point.x;
        let dy = p.y - self.point.y;
        if now - self.start > GESTURE_MS
            || now - self.last > 180
            || dx * dx + dy * dy > 180.0 * 180.0
        {
            *self = Self::new(now, p);
            return;
        }
        self.last = now;
        self.point = p;
        // 逐帧积到真正的极值再算折返。细碎抖动既不累计路程，也不增加折返次数。
        let delta = p.x - self.edge;
        if delta * self.direction > 0.0 {
            self.edge = p.x;
        } else if delta.abs() >= STROKE {
            if self.direction == 0.0 {
                self.start = now;
            } else {
                self.turns = self.turns.saturating_add(1);
            }
            self.direction = delta.signum();
            self.edge = p.x;
        }
    }
}

impl Moving {
    pub(super) fn hop_landing(&self) -> Option<Point> {
        match self.next {
            MoveNext::HopUp { landing } => Some(landing),
            MoveNext::HopDown => Some(self.spec.to),
            _ => None,
        }
    }
}

impl Brain {
    pub(super) fn clear_cursor_play(&mut self) {
        self.cursor_play.stroke = None;
        if self.cursor_play.glance_end.take().is_some() && self.anim == Anim::Watch {
            self.enter(Anim::Idle);
        }
    }

    pub(super) fn cursor_tick(&mut self) {
        let p = self.world.cursor;
        let s = self.scr();
        let clamped = self.clamp_perch(self.pos);
        let dx = p.x - self.pos.x - SIZE / 2.0;
        let dy = p.y - self.pos.y - SIZE / 2.0;
        let perched_unstable = self
            .perch
            .as_ref()
            .is_some_and(|w| w.win_moving || self.world.perched_rect != Some(w.last_rect));
        if !self.can_act()
            || self.user_sleeping
            || self.busy
            || self.moving.is_some()
            || self.awaiting.is_some()
            || self.think_at.is_none()
            || perched_unstable
            || self.t < self.guest_until
            || self.temperament.needs_space(self.t)
            || !s.is_usable()
            || !self.in_screen(clamped)
            || (clamped.x - self.pos.x).abs() > 0.5
            || (clamped.y - self.pos.y).abs() > 0.5
            || !s.visible.contains(p)
            || p.x >= s.w
            || p.y >= s.h
            || dx * dx + dy * dy > RADIUS * RADIUS
            || (self.anim != Anim::Idle && self.cursor_play.glance_end.is_none())
        {
            self.clear_cursor_play();
            return;
        }

        let now = self.t;
        if self.cursor_play.glance_end.is_some_and(|at| now >= at) {
            self.cursor_play.glance_end = None;
            self.enter(Anim::Idle);
        }
        let stroke = self
            .cursor_play
            .stroke
            .get_or_insert_with(|| Stroke::new(now, p));
        stroke.sample(now, p);
        if stroke.direction == 0.0
            && (stroke.first.x - p.x)
                .abs()
                .max((stroke.first.y - p.y).abs())
                < 12.0
        {
            return;
        }
        let elapsed = now - stroke.start;
        let turns = stroke.turns;
        if turns >= 2 && elapsed >= 100 {
            // 一个来回只记一次。冷却期内已经做完的手势绝不会在冷却结束后补跳。
            self.cursor_play.stroke = None;
            if self.react_to_attention() {
                return;
            }
            if now >= self.cursor_play.next_hop {
                self.cursor_play.next_hop = now.saturating_add(COOLDOWN_MS);
                self.pos = clamped;
                self.start_hop(dx);
                return;
            }
        }
        if (elapsed >= 130 || turns > 0) && now >= self.cursor_play.next_glance {
            // 短暂转头，不抢占忙碌状态，不打断上一顿饭的延时动作。
            if dx.abs() > 12.0 && self.facing_right != (dx > 0.0) {
                self.face(dx > 0.0);
            }
            self.enter(Anim::Watch);
            let end = now.saturating_add(if self.growth.stage() >= 2 { 950 } else { 650 });
            self.cursor_play.glance_end = Some(end);
            self.cursor_play.next_glance = now.saturating_add(3_000);
            self.think_at = self.think_at.map(|at| at.max(end));
        }
    }

    fn start_hop(&mut self, dx: f64) {
        self.begin_action();
        let s = self.scr();
        let (mut lo, mut hi) = (s.min_x(), s.max_x());
        // 留在原来的窗台、地面或树枝高度。只向鼠标迈一步，光标和鸟窗之间留空。
        if let Some(rect) = self.world.perched_rect.filter(|_| self.on_window()) {
            lo = lo.max(rect.x);
            hi = hi.min(rect.right() - SIZE);
        }
        if dx.abs() < CLEARANCE || self.pos.x < lo || self.pos.x > hi {
            self.hop_reply();
            return;
        }
        let approach = if self.growth.stage() >= 2 { 112.0 } else { 70.0 };
        let step = (dx.abs() - CLEARANCE).min(approach) * dx.signum();
        let landing = Point::new(clamp_val(self.pos.x + step, lo, hi), self.pos.y);
        let rise = (self.pos.y - s.visible.y).clamp(0.0, 24.0);
        if rise < 4.0 && (landing.x - self.pos.x).abs() < 8.0 {
            self.hop_reply();
            return;
        }
        let apex = Point::new((self.pos.x + landing.x) / 2.0, self.pos.y - rise);
        self.face(dx > 0.0);
        self.enter(Anim::Fly);
        self.move_to(apex, 0.18, Path::Linear, MoveNext::HopUp { landing });
    }

    pub(super) fn hopping(&self) -> bool {
        self.moving.as_ref().and_then(Moving::hop_landing).is_some()
    }

    pub(super) fn check_hop(&mut self) {
        let Some(landing) = self.moving.as_ref().and_then(Moving::hop_landing) else {
            return;
        };
        let p = self.world.cursor;
        let s = self.scr();
        let dx = p.x - landing.x - SIZE / 2.0;
        let dy = p.y - landing.y - SIZE / 2.0;
        if !s.is_usable()
            || !self.in_screen(landing)
            || !s.visible.contains(p)
            || p.x >= s.w
            || p.y >= s.h
            || dx * dx + dy * dy > 320.0 * 320.0
            || self
                .perch
                .as_ref()
                .is_some_and(|w| self.world.perched_rect != Some(w.last_rect))
        {
            self.cancel_pending();
            self.finish();
        } else if dx.abs() < SIZE / 2.0 + 12.0 && dy.abs() < SIZE / 2.0 + 26.0 {
            // 指针折回到预计落点，立刻收脚。只在原来这边让出空间，不横穿光标。
            self.cancel_pending();
            let gap = p.x - self.pos.x - SIZE / 2.0;
            if gap.abs() < SIZE / 2.0 + 12.0 {
                let x = p.x
                    - SIZE / 2.0
                    - if self.facing_right {
                        CLEARANCE
                    } else {
                        -CLEARANCE
                    };
                let safe = self.clamp_perch(Point::new(x, self.pos.y));
                if (safe.x - self.pos.x).abs() <= 112.0
                    && self
                        .world
                        .perched_rect
                        .is_none_or(|r| safe.x >= r.x && safe.x + SIZE <= r.right())
                {
                    self.teleport(safe);
                }
            }
            self.hop_reply();
        }
    }

    pub(super) fn hop_reply(&mut self) {
        let dx = self.world.cursor.x - self.pos.x - SIZE / 2.0;
        if dx.abs() > 12.0 && self.facing_right != (dx > 0.0) {
            self.face(dx > 0.0);
        }
        self.enter(Anim::Happy);
        self.emit(Command::Sound);
        self.hold(self.pet_duration(), HoldNext::Finish);
    }
}
