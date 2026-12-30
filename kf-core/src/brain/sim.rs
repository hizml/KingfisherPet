//! 无头模拟器:假时钟 + 假桌面 + 会回答查询的假壳,让脑在没有窗口、没有屏幕的环境里跑起来。
//!
//! 用途:
//! - 回归测试:几百个虚拟小时里断言不变量(不出屏、不停摆、特效不堆积、成长不越界),见 `tests/brain_sim.rs`。
//! - 开发工具:给个种子就能复现一整条行为链。
//!
//! 模拟器扮演的是"壳":它用与真实壳相同的方式驱动脑——每步 `tick` 一次、取走命令、
//! 用 [`path_point`] 插值移动"窗口"、回答脑的查询。

use std::collections::{HashMap, VecDeque};

use super::*;

/// 假桌面上的一个普通窗口。下标小的在上面(更靠前)。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimWindow {
    pub id: u64,
    pub rect: Rect,
}

/// 计数器:测试用它们断言"每个动作都被触发并走完过"。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub ticks: u64,
    pub moves: u64,
    pub flights: u64,
    pub teleports: u64,
    pub sounds: u64,
    pub effects: u64,
    pub poops: u64,
    pub cracks: u64,
    pub branch_shows: u64,
    pub splashes: u64,
    pub droplets: u64,
    pub rains: u64,
    pub snows: u64,
    pub suns: u64,
    pub moods: u64,
    pub notes: u64,
    pub zzs: u64,
    pub tracked: u64,
    pub cues_hatch: u64,
    pub cues_return: u64,
    pub cues_hidden: u64,
    pub cues_away: u64,
    pub cues_dnd_enter: u64,
    pub cues_dnd_exit: u64,
    pub cues_resume_frames: u64,
    pub visitor_passes: u64,
    pub visitor_landings: u64,
    pub visitor_dismissals: u64,
    pub last_visitor_token: u32,
    pub egg_wobbles: u64,
    pub child_flights: u64,
    pub lan_peeps: u64,
    pub toasts: u64,
    pub growth_cmds: u64,
    pub mutes_on: u64,
    pub mutes_off: u64,
    /// 每个贴图序列被进入的次数(下标 = `Anim::code`)
    pub anim_entered: [u64; ANIM_COUNT as usize],
    /// 同时在场的特效数的峰值
    pub max_effects_in_flight: u64,
    /// 停摆持续的最长时间(毫秒)
    pub max_stall_ms: i64,
    /// 位置越界的次数
    pub out_of_bounds: u64,
    /// 成长状态越界(亲密度 / 每日获取量 / 孵化次数出界)的次数
    pub growth_violations: u64,
    /// 脑说"不用节拍"的那一拍里却产生了命令(壳按它停表的话,这些命令就丢了)
    pub idle_tick_side_effects: u64,
    /// 鸟显示着、醒着、不在勿扰里,脑却说"不用节拍"——真停表它就冻住了
    pub frozen_while_visible: u64,
}

pub struct Sim {
    pub brain: Brain,
    pub now: i64,
    pub step_ms: i64,
    pub world: World,
    pub windows: Vec<SimWindow>,
    pub stats: Stats,
    /// 壳的查询坏了(不回答)时设为 false,用来验证脑的超时兜底
    pub answer_queries: bool,
    /// 访客演出从开始到停稳的时长(假壳拍脑袋定的)
    pub visitor_settle_ms: i64,
    /// 脑经 `Command::Log` 报告的事件(带时刻)
    pub log: Vec<(i64, &'static str)>,

    cursor: Point,
    moving: Option<(MoveSpec, i64)>,
    tracked: Option<u64>,
    next_window_id: u64,
    pending: VecDeque<(i64, Event)>,
    effects_expire: Vec<i64>,
    stall_since: Option<i64>,
}

impl Sim {
    /// 一块 1440×900、菜单栏 25、Dock 高 70 的假屏
    pub fn typical_screen() -> Screen {
        Screen { w: 1440.0, h: 900.0, visible: Rect::new(0.0, 25.0, 1440.0, 805.0) }
    }

    pub fn new(seed: u64, screen: Screen, step_ms: i64) -> Sim {
        let mut sim = Sim {
            brain: Brain::new(seed),
            now: 0,
            step_ms,
            world: World::default(),
            windows: Vec::new(),
            stats: Stats::default(),
            answer_queries: true,
            visitor_settle_ms: 2500,
            log: Vec::new(),
            cursor: Point::new(700.0, 500.0),
            moving: None,
            tracked: None,
            next_window_id: 1,
            pending: VecDeque::new(),
            effects_expire: Vec::new(),
            stall_since: None,
        };
        sim.world.screen = screen;
        sim.world.origin = Point::new(screen.visible.x + screen.visible.w - SIZE - 30.0, screen.ground() - FEET_FROM_TOP);
        sim.world.cursor = sim.cursor;
        sim.world.hour = 12;
        sim.world.today = 20_000;
        sim
    }

    pub fn set_cursor(&mut self, p: Point) {
        self.cursor = p;
    }

    pub fn set_hour(&mut self, hour: u8) {
        self.world.hour = hour;
    }

    pub fn origin(&self) -> Point {
        self.world.origin
    }

    /// 往假桌面加一个窗口,放在最前面
    pub fn add_window(&mut self, rect: Rect) -> u64 {
        let id = self.next_window_id;
        self.next_window_id += 1;
        self.windows.insert(0, SimWindow { id, rect });
        id
    }

    pub fn remove_window(&mut self, id: u64) {
        self.windows.retain(|w| w.id != id);
    }

    pub fn move_window(&mut self, id: u64, rect: Rect) {
        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
            w.rect = rect;
        }
    }

    /// 启动(壳在准备好屏幕之后发 `Launch`)
    pub fn launch(&mut self, saved: Option<Point>) {
        self.send(Event::Launch { saved });
        // 紧跟一次 tick,让脑把位置对齐到壳报告的真实位置
        self.step();
    }

    /// 壳侧事件:交给脑并执行它产生的命令
    pub fn send(&mut self, ev: Event) {
        self.world.cursor = self.cursor; // 事件处理用的是当时的快照:先刷新脚本改过的鼠标位置
        self.world.unix_ms = self.now;
        self.brain.event(ev, self.now, &self.world);
        self.run_commands();
    }

    /// 跑 `ms` 毫秒
    pub fn run(&mut self, ms: i64) {
        let until = self.now + ms;
        while self.now < until {
            self.step();
        }
    }

    /// 松手:按原实现的口径算出离脚最近的表面与是否悬空,再发给脑
    pub fn drop_at(&mut self, origin: Point) {
        let feet = origin.y + FEET_FROM_TOP;
        let ground = self.world.screen.ground();
        // 吸附用的最近表面(Dock 顶作为候选)
        let (snap_y, snap_win) = self.nearest_surface(origin.x + SIZE / 2.0, feet, ground);
        // 悬空判定用的最近表面(地面抬高 6)
        let (air_y, _) = self.nearest_surface(origin.x + SIZE / 2.0, feet, ground + 6.0);
        let airborne = (air_y - feet).abs() > 30.0;
        let snap_rect = snap_win.and_then(|id| self.windows.iter().find(|w| w.id == id)).map(|w| w.rect);
        self.send(Event::DragEnd { origin, snap_y, snap_win, snap_rect, airborne });
    }

    /// 离脚最近的可踩表面:水平覆盖这列的窗口上沿,或地面。上下方都找,取绝对距离最近的。
    fn nearest_surface(&self, x: f64, feet: f64, ground: f64) -> (f64, Option<u64>) {
        let mut best_y = ground;
        let mut best_id = None;
        let mut best_dist = (ground - feet).abs();
        for w in &self.windows {
            if w.rect.w <= 200.0 || w.rect.h <= 120.0 {
                continue;
            }
            if x < w.rect.x || x > w.rect.right() {
                continue;
            }
            let dist = (w.rect.y - feet).abs();
            if dist < best_dist {
                best_dist = dist;
                best_y = w.rect.y;
                best_id = Some(w.id);
            }
        }
        (best_y, best_id)
    }

    /// 最前面那个够大的普通窗口(对应壳的 `QueryPerch`)
    fn front_perch(&self) -> Option<PerchInfo> {
        self.windows
            .iter()
            .find(|w| w.rect.w > 260.0 && w.rect.h > 160.0)
            .map(|w| PerchInfo { id: w.id, rect: w.rect })
    }

    /// 某点上最前面的普通窗口(对应壳的 `QueryOcclusion`)
    fn front_at(&self, p: Point) -> Option<u64> {
        self.windows
            .iter()
            .find(|w| w.rect.w > 200.0 && w.rect.h > 120.0 && w.rect.contains(p))
            .map(|w| w.id)
    }

    /// 推进一步:先送达到期的回调,再像壳一样 tick 脑并执行命令,最后查不变量
    pub fn step(&mut self) {
        self.now += self.step_ms;
        self.world.unix_ms = self.now;

        // 壳侧:进行中的移动按帧插值
        if let Some((spec, start)) = self.moving {
            let t = (self.now - start) as f64 / spec.dur_ms.max(1) as f64;
            self.world.origin = path_point(&spec, t);
            if t >= 1.0 {
                self.world.origin = spec.to;
                self.moving = None;
            }
        }
        self.world.cursor = self.cursor;
        self.world.perched_rect = self
            .tracked
            .and_then(|id| self.windows.iter().find(|w| w.id == id))
            .map(|w| w.rect);

        // 到期的壳侧回调(查询回答、访客停稳)
        let mut still_pending = VecDeque::new();
        while let Some(item) = self.pending.pop_front() {
            if item.0 <= self.now {
                self.brain.event(item.1, self.now, &self.world);
            } else {
                still_pending.push_back(item);
            }
        }
        self.pending = still_pending;
        self.run_commands();

        // 壳只在脑要节拍时给它节拍:说不要的那一拍必须什么都不做
        let want = self.brain.wants_tick();
        self.brain.tick(self.now, &self.world);
        let produced = self.brain.take_commands();
        if !want && !produced.is_empty() {
            self.stats.idle_tick_side_effects += 1;
        }
        for c in produced {
            self.apply(c);
        }

        self.effects_expire.retain(|at| *at > self.now);
        let in_flight = self.effects_expire.len() as u64;
        if in_flight > self.stats.max_effects_in_flight {
            self.stats.max_effects_in_flight = in_flight;
        }
        self.check_invariants();
    }

    fn run_commands(&mut self) {
        let cmds = self.brain.take_commands();
        for c in cmds {
            self.apply(c);
        }
    }

    fn effect(&mut self, life_ms: i64) {
        self.stats.effects += 1;
        self.effects_expire.push(self.now + life_ms);
    }

    fn apply(&mut self, c: Command) {
        match c {
            Command::Move(spec) => {
                self.stats.moves += 1;
                if spec.path == Path::Flight {
                    self.stats.flights += 1;
                }
                self.moving = Some((spec, self.now));
                self.world.origin = path_point(&spec, 0.0);
            }
            Command::Teleport(p) => {
                self.stats.teleports += 1;
                self.moving = None;
                self.world.origin = p;
            }
            Command::CancelMove => self.moving = None,
            Command::Anim(a) => {
                let i = a.code() as usize;
                if i < self.stats.anim_entered.len() {
                    self.stats.anim_entered[i] += 1;
                }
            }
            Command::Face(_) => {}
            Command::Sound => self.stats.sounds += 1,
            Command::StopSounds => {}
            Command::Mute(on) => {
                if on {
                    self.stats.mutes_on += 1;
                } else {
                    self.stats.mutes_off += 1;
                }
            }
            Command::Effect(e) => {
                match e {
                    Effect::Splash { .. } => self.stats.splashes += 1,
                    Effect::Droplets => self.stats.droplets += 1,
                    Effect::Rain => self.stats.rains += 1,
                    Effect::Snow => self.stats.snows += 1,
                    Effect::Sun { .. } => self.stats.suns += 1,
                    Effect::Mood { .. } => self.stats.moods += 1,
                    Effect::Notes { .. } => self.stats.notes += 1,
                    Effect::Zzz { .. } => self.stats.zzs += 1,
                    Effect::ZzzClear => {}
                }
                if !matches!(e, Effect::ZzzClear) {
                    self.effect(4000);
                }
            }
            Command::DropPoop { .. } => self.stats.poops += 1,
            Command::PeckCrack { .. } => self.stats.cracks += 1,
            Command::BranchShow { .. } => self.stats.branch_shows += 1,
            Command::TrackWindow { id } => {
                self.tracked = id;
                if id.is_some() {
                    self.stats.tracked += 1;
                }
            }
            Command::QueryPerch { token } => {
                if self.answer_queries {
                    let perch = self.front_perch();
                    self.pending.push_back((self.now + self.step_ms, Event::PerchFound { token, perch }));
                }
            }
            Command::QueryOcclusion { token, at } => {
                if self.answer_queries {
                    let front = self.front_at(at);
                    self.pending.push_back((self.now + self.step_ms, Event::Occlusion { token, front }));
                }
            }
            Command::Cue(cue) => match cue {
                Cue::Hatch => self.stats.cues_hatch += 1,
                Cue::Return => self.stats.cues_return += 1,
                Cue::Hidden => self.stats.cues_hidden += 1,
                Cue::Away => self.stats.cues_away += 1,
                Cue::DndEnter => self.stats.cues_dnd_enter += 1,
                Cue::DndExit => self.stats.cues_dnd_exit += 1,
                Cue::ResumeFrames => self.stats.cues_resume_frames += 1,
            },
            Command::Growth(_) => self.stats.growth_cmds += 1,
            Command::LanSendPeep => self.stats.lan_peeps += 1,
            Command::Visitor(v) => match v {
                Visitor::Pass { token, name, .. } => {
                    self.stats.visitor_passes += 1;
                    self.stats.last_visitor_token = token;
                    let tagged = name.is_some();
                    self.pending.push_back((self.now + self.visitor_settle_ms, Event::VisitorSettled { token, tagged }));
                }
                Visitor::Landed => self.stats.visitor_landings += 1,
                Visitor::Dismiss { .. } => self.stats.visitor_dismissals += 1, // Keep stale callbacks queued.
                Visitor::EggWobble { .. } => self.stats.egg_wobbles += 1,
                Visitor::ChildFlight { .. } => self.stats.child_flights += 1,
            },
            Command::Toast(_) => self.stats.toasts += 1,
            Command::Log(s) => self.log.push((self.now, s.to_str().unwrap_or(""))),
        }
    }

    /// 不变量:鸟显示着且静止时必须在屏内;可见状态下不许停摆。
    fn check_invariants(&mut self) {
        let b = &self.brain;
        let fits = Self::bird_fits(self.world.screen);
        if b.is_on_screen() && self.moving.is_none() && !b.is_dragging() && fits {
            let s = self.world.screen;
            let o = self.world.origin;
            let top_limit = if b.on_window() { 0.0 } else { s.visible.y };
            let inside = o.x >= s.min_x() - 0.5
                && o.x <= s.max_x() + 0.5
                && o.y >= top_limit - 0.5
                && o.y <= s.ground() - FEET_FROM_TOP + 0.5;
            if !inside {
                self.stats.out_of_bounds += 1;
            }
        }
        if b.is_stalled() {
            let since = *self.stall_since.get_or_insert(self.now);
            let dur = self.now - since;
            if dur > self.stats.max_stall_ms {
                self.stats.max_stall_ms = dur;
            }
        } else {
            self.stall_since = None;
        }
        // 显示着、醒着、不在勿扰里的鸟必须一直要节拍,否则壳一停表它就冻住
        if b.is_on_screen() && !b.is_user_sleeping() && !b.is_dnd() && !b.is_dragging() && !b.wants_tick() {
            self.stats.frozen_while_visible += 1;
        }
        let g = b.growth();
        if g.intimacy < 0 || g.intimacy > 100 || g.hatch_count < 0 || g.day_gain < 0 || g.day_gain > crate::growth::DAILY_CAP {
            self.stats.growth_violations += 1;
        }
    }

    /// 鸟窗放得进工作区(放不进的屏没有合法位置,containment 不适用)
    fn bird_fits(s: Screen) -> bool {
        s.is_usable() && s.max_x() >= s.min_x() && s.ground() - FEET_FROM_TOP >= s.visible.y
    }

    /// 每个动作被触发过的次数(按贴图序列进入次数算),下标见 `Anim`
    pub fn entered(&self, a: Anim) -> u64 {
        self.stats.anim_entered[a.code() as usize]
    }
}

/// 把日志按种类计数(测试断言用)
pub fn log_counts(log: &[(i64, &'static str)]) -> HashMap<&'static str, u64> {
    let mut m = HashMap::new();
    for (_, s) in log {
        *m.entry(*s).or_insert(0) += 1;
    }
    m
}
