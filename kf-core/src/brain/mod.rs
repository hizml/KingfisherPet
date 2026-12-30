//! 行为状态机——"脑"。两端共用的那颗,只此一份。
//!
//! # 契约
//!
//! - **事件进、命令出**:壳调 [`Brain::event`] 报告发生了什么,按固定节拍调 [`Brain::tick`] 推进时间,
//!   每次调用后用 [`Brain::take_commands`] 取走脑要它做的事。
//! - **核心里没有任何定时器**。"等 0.7 秒再做下一阶段"在这里是一条带截止时刻的待办
//!   ([`Brain::hold`]),由 `tick(now)` 到点推进。"睡眠期间不能有待处理定时器"这条纪律
//!   从"靠人守"变成"结构上不可能违反":系统睡眠 = 壳不调 tick,并且 [`Brain::suspend`] 清空全部待办。
//! - **平台事实由壳喂进来**([`World`]):屏幕范围、鸟的位置、鼠标、时间、设置。
//!   贵的查询(枚举窗口)不在 `World` 里常驻,而是脑发 `Query*` 命令、壳用事件回答。
//! - **随机数可种子化**:同样的种子 + 同样的事件序列 = 同样的行为链,模拟器与测试靠它复现。
//! - **行为参数保持原值**:时长、权重、冷却与迁移前的 Mac 实现逐项一致(`docs/PLAN-kf-core.md` §2)。

pub mod cmd;
mod types;
pub mod sim;

mod act;
mod perch;
mod rng;

use std::collections::HashMap;

pub use cmd::{Command, Cue, DevAction, Effect, Event, MenuAction, Mood, PerchInfo, Toast, Visitor, WeatherNow};
pub use rng::Rng;
pub use types::{
    clamp_val, path_point, Anim, MoveSpec, Path, Point, Rect, Screen, Settings, World, ANIM_COUNT, FEET_FROM_TOP,
    FEET_OFFSET, SIZE,
};

use crate::growth::GrowthState;
use crate::rhythm::{nap_seconds, think_bands};
pub use crate::weather::WeatherKind;
use crate::weather::{factors as weather_factors, WeatherFactors};

use perch::Perch;

/// 一次"等一会儿再做下一阶段"的待办。`until` 是按动画速度缩放后的截止时刻。
struct Hold {
    until: i64,
    next: HoldNext,
}

/// 等待结束后做什么——原来写在不计其数的闭包里的那些 `done`,现在是一条条具名的续体。
#[derive(Clone, Copy, Debug, PartialEq)]
enum HoldNext {
    Finish,
    /// 只有当前仍是 sleep 才结束(打盹被别的状态切走后不再收尾)
    FinishIfSleep,
    /// 进入 happy,再等 `secs` 秒后结束(喂鱼 / 收到鱼 / 抖水的收尾)
    HappyThen { secs: f64 },
    /// 抖水完(只有当前仍是 shake 才继续)
    ShakeDone,
    Dive { target_x: f64 },
    FishEaten,
    PeckBurst { remaining: u32, crack: bool },
    PoopDrop { at: Point },
    FallGo,
    WakeUp,
    EggLay,
    EggFly,
    AffectionDone,
    ForageUp,
    AwayRetry { from_left: bool, tries: u32 },
}

/// 一次进行中的移动。壳按帧插值移动窗口;脑到点认定到达,再走 `next`。
struct Moving {
    spec: MoveSpec,
    started_at: i64,
    next: MoveNext,
    /// 飞行途中拉屎的时刻(原实现的 `hold(0.3…0.7) { airPoop() }`)
    air_poop_at: Option<i64>,
    air_poop_done: bool,
}

/// 移动结束后做什么
#[derive(Clone, Copy, Debug, PartialEq)]
enum MoveNext {
    Finish,
    AfterWalk { on_win: bool, win: Option<u64>, fly_off: bool },
    Hover { target_x: f64 },
    Splash { target_x: f64 },
    EatFish,
    PerchLand { perch: PerchInfo },
    RetreatLand { perch: PerchInfo },
    ForagePeck,
    ForageSwallow,
    FallDone,
    AwayGone { from_left: bool },
    AffectionWatch,
}

/// 正在等壳回答一个查询
struct Awaiting {
    token: u32,
    kind: AwaitKind,
    since: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AwaitKind {
    /// think 选了"停到窗口上"
    Perch,
    /// 躲雨 / 预警要飞去栖窗
    Retreat,
}

/// 壳 1 秒内没回答查询就按"没有合适窗口"处理(壳的查询坏了也不能让鸟卡死)
const AWAIT_TIMEOUT_MS: i64 = 1000;

/// 天气迁移彩蛋的种类(每种各自 2 小时冷却)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Egg {
    RainStop,
    FirstSnow,
    Thunder,
    AlertAppear,
    AlertClear,
}

pub struct Brain {
    rng: Rng,
    /// 当前时刻(毫秒,壳的时钟;每次 event / tick 更新)
    t: i64,
    /// 最近一次壳给的世界快照
    world: World,

    // —— 可见性与用户状态 ——
    on_screen: bool,
    /// 因用户离开(锁屏 / 系统睡眠)而睡;被任何新动作打断即惊醒
    user_sleeping: bool,
    /// 系统睡眠前 `suspend()` 过:不再推进任何东西,直到唤醒
    suspended: bool,
    dnd: bool,
    dragging: bool,

    // —— 动作 ——
    anim: Anim,
    /// 正在执行一个多阶段动作
    busy: bool,
    hold: Option<Hold>,
    moving: Option<Moving>,
    awaiting: Option<Awaiting>,
    /// 串门离家后的"回家重试"。**不受 `begin_action` 取消**:原实现里它是不挂代际的 asyncAfter,
    /// 进勿扰 / 系统睡眠都打不断,鸟才会自己回来。被用户手动显示时,重试到点自动让位。
    away: Option<Hold>,

    // —— 定时 ——
    think_at: Option<i64>,
    /// 吃完鱼后延时拉屎
    poop_at: Option<i64>,
    zzz_at: Option<i64>,
    zzz_on: bool,

    // —— 位置 ——
    /// 鸟窗左上角(脑所认定的位置)
    pos: Point,
    facing_right: bool,

    perch: Option<Perch>,

    // —— 天气 ——
    weather: Option<WeatherNow>,
    /// 当前生效的天气权重系数;None = 不干预
    wx: Option<WeatherFactors>,
    /// 上次快照主档(迁移彩蛋的对比基准)
    last_weather_main: Option<WeatherKind>,
    last_alert_ids: Vec<u64>,
    egg_at: HashMap<Egg, i64>,
    last_visitor_at: Option<i64>,

    growth: GrowthState,

    out: Vec<Command>,
    token: u32,
    launched: bool,
}

impl Brain {
    pub fn new(seed: u64) -> Brain {
        Brain {
            rng: Rng::seed(seed),
            t: 0,
            world: World::default(),
            on_screen: false,
            user_sleeping: false,
            suspended: false,
            dnd: false,
            dragging: false,
            anim: Anim::Idle,
            busy: false,
            hold: None,
            moving: None,
            awaiting: None,
            away: None,
            think_at: None,
            poop_at: None,
            zzz_at: None,
            zzz_on: false,
            pos: Point::ZERO,
            facing_right: false,
            perch: None,
            weather: None,
            wx: None,
            last_weather_main: None,
            last_alert_ids: Vec::new(),
            egg_at: HashMap::new(),
            last_visitor_at: None,
            growth: GrowthState::new(0, 0, None, None, 0, 0),
            out: Vec::new(),
            token: 0,
            launched: false,
        }
    }

    // ───────── 对外:状态读写 ─────────

    /// 启动前灌入持久化的成长状态(壳从磁盘读出来)
    pub fn set_growth(&mut self, g: GrowthState) {
        self.growth = g;
    }

    /// 壳侧直接加分(开发测试菜单的"+10";走每日上限,除非 `bypass`)。返回实际生效分,并通知壳持久化。
    pub fn add_growth(&mut self, n: i64, bypass_daily_cap: bool) -> i64 {
        let before = self.growth.intimacy;
        self.growth_add(n, bypass_daily_cap);
        self.growth.intimacy - before
    }

    /// 直接改写成长状态(开发测试菜单的"亲密度 +10 / 设 99 / 清 0"),并通知壳持久化
    pub fn override_growth(&mut self, g: GrowthState) {
        self.growth = g;
        self.emit(Command::Growth(self.growth.clone()));
    }

    pub fn growth(&self) -> &GrowthState {
        &self.growth
    }

    pub fn anim(&self) -> Anim {
        self.anim
    }

    pub fn state_name(&self) -> &'static str {
        self.anim.name()
    }

    /// 用户意图上鸟是否显示(勿扰时窗口被撤走,这个仍是 true)
    pub fn is_on_screen(&self) -> bool {
        self.on_screen
    }

    pub fn is_user_sleeping(&self) -> bool {
        self.user_sleeping
    }

    pub fn is_dnd(&self) -> bool {
        self.dnd
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn is_moving(&self) -> bool {
        self.moving.is_some()
    }

    pub fn is_resting(&self) -> bool {
        self.anim.is_resting()
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// 是否停在一个窗口上(树枝显隐的判据之一)
    pub fn on_window(&self) -> bool {
        self.perch.is_some()
    }

    pub fn facing_right(&self) -> bool {
        self.facing_right
    }

    pub fn position(&self) -> Point {
        self.pos
    }

    /// 壳现在需不需要给它节拍。
    ///
    /// false = 脑里没有任何在走的东西,壳应当停掉执行器定时器(零空转):没启动 / 系统睡眠挂起 /
    /// 勿扰中 / 隐藏着且不在串门 / 锁屏后到用户回来之前 / 拖拽中。停表期间发生的事照样走 `event`,
    /// 只要脑排了任何待办这里就翻回 true——壳每次处理完命令后问一次,不必自己猜什么时候该停该起。
    pub fn wants_tick(&self) -> bool {
        if !self.launched || self.suspended || self.dnd {
            return false;
        }
        self.hold.is_some()
            || self.moving.is_some()
            || self.awaiting.is_some()
            || self.away.is_some()
            || self.think_at.is_some()
            || self.poop_at.is_some()
            || self.zzz_on
            || self.perch.as_ref().is_some_and(|p| p.check_on)
    }

    /// "停摆":鸟显示着、没在睡、没在勿扰,却没有任何待办(没在忙、没在等、没排下一个动作)。
    /// 正常运行时不该出现——模拟器把它当不变量断言。
    pub fn is_stalled(&self) -> bool {
        self.on_screen
            && !self.busy
            && !self.user_sleeping
            && !self.dnd
            && !self.suspended
            && !self.dragging
            && self.hold.is_none()
            && self.moving.is_none()
            && self.awaiting.is_none()
            && self.away.is_none()
            && self.think_at.is_none()
            && self.poop_at.is_none()
    }

    // ───────── 对外:驱动 ─────────

    /// 取走自上次以来攒下的命令(取走后缓冲清空)
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.out)
    }

    /// 目前攒了多少条命令(供 C ABI 分批取用)
    pub fn pending_len(&self) -> usize {
        self.out.len()
    }

    /// 看第 `i` 条命令(越界返回 None)
    pub fn peek_command(&self, i: usize) -> Option<&Command> {
        self.out.get(i)
    }

    /// 丢掉最前面的 `n` 条
    pub fn drain_commands(&mut self, n: usize) {
        let n = n.min(self.out.len());
        self.out.drain(..n);
    }

    /// 壳报告一件事。事件**立即**处理,产生的命令同样用 [`Brain::take_commands`] 取。
    pub fn event(&mut self, ev: Event, now: i64, world: &World) {
        self.set_clock(now, world);
        self.handle(ev);
    }

    /// 按固定节拍推进时间。睡眠 / 隐藏期间壳也可以照调:没有待办时它什么都不做。
    pub fn tick(&mut self, now: i64, world: &World) {
        self.set_clock(now, world);
        if !self.launched || self.suspended {
            return;
        }
        // 位置以壳报告的为准(拖拽、系统挪动、吸附都会让真实位置变化);
        // 移动进行中除外——那条轨迹由脑自己算
        if self.moving.is_none() {
            self.pos = world.origin;
        }
        if self.dragging {
            return;
        }

        // 1) 移动到点
        if let Some(m) = &self.moving {
            if self.t >= m.started_at + m.spec.dur_ms {
                let next = m.next;
                let mut to = m.spec.to;
                self.moving = None;
                // 落点出了屏(飞行途中屏幕布局变了):钳回来,别让鸟停在屏外。
                // 掉出屏幕(隐藏)和飞出屏幕(串门)是故意的,不算。
                if !matches!(next, MoveNext::FallDone | MoveNext::AwayGone { .. }) && !self.in_screen(to) {
                    to = self.clamp_perch(to);
                    self.teleport(to);
                }
                self.pos = to;
                self.on_move_done(next);
            }
        }
        // 2) 飞行途中拉屎
        if let Some(m) = &mut self.moving {
            if let Some(at) = m.air_poop_at {
                if !m.air_poop_done && self.t >= at {
                    m.air_poop_done = true;
                    let t = (self.t - m.started_at) as f64 / m.spec.dur_ms.max(1) as f64;
                    let p = path_point(&m.spec, t);
                    self.emit(Command::DropPoop { at: self.butt(p, 120.0) });
                }
            }
        }
        // 3) 等待到点
        if let Some(h) = &self.hold {
            if self.t >= h.until {
                let next = h.next;
                self.hold = None;
                self.on_hold(next);
            }
        }
        // 3b) 离家在外的回家重试(独立于动作链,见字段注释)
        if let Some(h) = &self.away {
            if self.t >= h.until {
                let next = h.next;
                self.away = None;
                self.on_away(next);
            }
        }
        // 4) 栖窗跟随(20Hz)
        self.perch_tick();
        // 5) 吃完鱼后的那坨
        if let Some(at) = self.poop_at {
            if self.t >= at {
                self.poop_at = None;
                self.start_poop();
            }
        }
        // 6) 想下一个动作
        if let Some(at) = self.think_at {
            if self.t >= at {
                self.think();
            }
        }
        // 7) 打盹的 zzz 气泡
        if self.zzz_on {
            let at = self.zzz_at.unwrap_or(self.t);
            if self.t >= at {
                self.zzz_at = Some(self.t + 900);
                let offset = self.head_offset(110.0, 50.0, 34.0);
                self.emit(Command::Effect(Effect::Zzz { offset }));
            }
        }
        // 8) 查询没人回答:按"没有"处理,别让鸟卡死
        if let Some(a) = &self.awaiting {
            if self.t - a.since >= AWAIT_TIMEOUT_MS {
                let kind = a.kind;
                self.awaiting = None;
                if !self.busy || matches!(kind, AwaitKind::Retreat) {
                    match kind {
                        AwaitKind::Perch => self.finish(),
                        AwaitKind::Retreat => self.play_hide(),
                    }
                }
            }
        }
    }

    fn set_clock(&mut self, now: i64, world: &World) {
        // 时钟回拨(系统休眠后不同平台的单调钟行为不一)按"时间没走"处理,不产生负数时长
        self.t = if now < 0 { 0 } else { now };
        self.world = world.clone();
    }

    // ───────── 内部:事件分发 ─────────

    fn handle(&mut self, ev: Event) {
        match ev {
            Event::Launch { saved } => self.launch(saved),
            Event::Click => self.was_clicked(),
            Event::DragBegin => self.drag_begin(),
            Event::DragMove { origin } => {
                if self.dragging {
                    self.pos = origin;
                }
            }
            Event::DragEnd { origin, snap_y, snap_win, snap_rect, airborne } => {
                self.drag_end(origin, snap_y, snap_win, snap_rect, airborne)
            }
            Event::Menu(a) => self.menu(a),
            Event::Dev(a) => self.dev(a),
            Event::PerchFound { token, perch } => self.perch_found(token, perch),
            Event::Occlusion { token, front } => self.occlusion_found(token, front),
            Event::VisitorSettled { tagged } => {
                if tagged {
                    self.lan_answer_peep();
                } else if self.on_screen && !self.dnd && !self.busy {
                    self.start_sing(true);
                }
            }
            Event::Weather(snap) => self.weather_updated(snap),
            Event::UserAway { system_sleep } => self.sleep_for_user_absence(system_sleep),
            Event::UserBack => self.wake_from_user_absence(),
            Event::Dnd { on, active } => {
                if on {
                    self.enter_dnd();
                } else if active {
                    self.exit_dnd();
                } else {
                    self.dnd = false;
                }
            }
            // 屏幕布局变了:按壳报告的**真实**位置钳回可见区。飞行途中不动它,落点由上面"移动到点"兜底
            Event::ScreenChanged => {
                if !self.world.screen.is_usable() || self.moving.is_some() {
                    return;
                }
                let o = self.clamp_origin(self.world.origin);
                self.teleport(o);
            }
            Event::LanPeep => self.lan_answer_peep(),
            Event::LanVisit { name, theme } => self.lan_visit(name, theme),
            Event::LanFish { name } => self.lan_fish_gift(name),
            Event::LanDepart => self.lan_visit_depart(),
            Event::ForceIdle => self.force_idle(),
        }
    }

    fn menu(&mut self, a: MenuAction) {
        // 隐藏 / 勿扰时不响应菜单动作(恢复入口只有"显示 / 隐藏")
        match a {
            MenuAction::ToggleVisibility => self.toggle_visibility(),
            MenuAction::CallOver => {
                if self.can_act() {
                    self.call_over();
                }
            }
            MenuAction::Fish => {
                if self.can_act() {
                    self.start_fish();
                }
            }
            MenuAction::Sing => {
                if self.can_act() {
                    self.start_sing(false);
                }
            }
            MenuAction::Feed => {
                if self.can_act() {
                    self.feed_fish();
                }
            }
            MenuAction::Perch => {
                if self.can_act() {
                    self.start_perch_window();
                }
            }
            MenuAction::Peck => {
                if self.can_act() {
                    self.start_peck();
                }
            }
        }
    }

    fn dev(&mut self, a: DevAction) {
        match a {
            DevAction::Visitor => self.visitor_event(),
            DevAction::Visit => self.affection_visit(),
            DevAction::Hatch => self.growth_hatch_event(),
            DevAction::Forage => self.start_forage(),
            DevAction::Hide => self.weather_retreat(),
            DevAction::Shake => self.weather_shake(),
            DevAction::Shiver => self.weather_shiver(),
            DevAction::Puff => self.start_puff(),
            DevAction::Sleep => self.start_nap(),
            DevAction::Sun => self.start_sun(),
            DevAction::Poop => self.start_poop(),
            DevAction::Fish => self.start_fish(),
            DevAction::Feed => self.feed_fish(),
        }
    }

    // ───────── 内部:小工具 ─────────

    fn emit(&mut self, c: Command) {
        self.out.push(c);
    }

    fn next_token(&mut self) -> u32 {
        self.token = self.token.wrapping_add(1).max(1);
        self.token
    }

    fn speed(&self) -> f64 {
        self.world.settings.speed_safe()
    }

    /// 按全局动画速度缩放后的毫秒数(速度越快,实际时长越短)
    fn scaled_ms(&self, secs: f64) -> i64 {
        (secs * 1000.0 / self.speed()).round() as i64
    }

    fn rr(&mut self, lo: f64, hi: f64) -> f64 {
        self.rng.range(lo, hi)
    }

    fn hold(&mut self, secs: f64, next: HoldNext) {
        let until = self.t.saturating_add(self.scaled_ms(secs));
        self.hold = Some(Hold { until, next });
    }

    /// 等一个随机时长(`[lo, hi]` 秒)再做下一步
    fn hold_rand(&mut self, lo: f64, hi: f64, next: HoldNext) {
        let secs = self.rr(lo, hi);
        self.hold(secs, next);
    }

    fn scr(&self) -> Screen {
        self.world.screen
    }

    fn clamp_origin(&self, o: Point) -> Point {
        let s = self.scr();
        Point::new(clamp_val(o.x, s.min_x(), s.max_x()), clamp_val(o.y, s.visible.y, s.ground() - FEET_FROM_TOP))
    }

    /// 停窗 / 吸附专用:横向不出工作区,下界不低于 Dock 顶,上界放宽到物理屏顶(可盖菜单栏)
    fn clamp_perch(&self, o: Point) -> Point {
        let s = self.scr();
        Point::new(clamp_val(o.x, s.min_x(), s.max_x()), clamp_val(o.y, 0.0, s.ground() - FEET_FROM_TOP))
    }

    /// 鸟窗左上角还在不在屏里:横向不出工作区,纵向从物理屏顶到 Dock 顶(与停窗同一个范围,
    /// 比日常活动的 `clamp_origin` 宽出菜单栏那一条)
    fn in_screen(&self, p: Point) -> bool {
        let s = self.scr();
        p.x >= s.min_x() && p.x <= s.max_x() && p.y >= 0.0 && p.y <= s.ground() - FEET_FROM_TOP
    }

    /// 脚踩在 `surface_y`(窗台上沿 / Dock 顶)时,鸟头是否会超出屏幕顶
    fn would_overshoot(&self, surface_y: f64) -> bool {
        surface_y - FEET_FROM_TOP < 0.0
    }

    fn enter(&mut self, a: Anim) {
        if a != Anim::Sleep {
            self.stop_zzz();
        }
        if self.anim != a {
            self.anim = a;
            self.emit(Command::Anim(a));
        }
    }

    fn stop_zzz(&mut self) {
        if self.zzz_on {
            self.zzz_on = false;
            self.zzz_at = None;
            self.emit(Command::Effect(Effect::ZzzClear));
        }
    }

    fn start_zzz(&mut self) {
        let offset = self.head_offset(110.0, 50.0, 34.0);
        self.emit(Command::Effect(Effect::Zzz { offset }));
        self.zzz_on = true;
        self.zzz_at = Some(self.t + 900);
    }

    fn face(&mut self, right: bool) {
        self.facing_right = right;
        self.emit(Command::Face(right));
    }

    fn teleport(&mut self, to: Point) {
        self.pos = to;
        self.emit(Command::Teleport(to));
    }

    /// 屁股位置:`dy` 是距鸟窗顶边的距离(空气屎 120、落地屎 102、下蛋 110)
    fn butt(&self, origin: Point, dy: f64) -> Point {
        Point::new(origin.x + SIZE / 2.0 + if self.facing_right { -50.0 } else { 50.0 }, origin.y + dy)
    }

    /// 头顶偏移:`dx_from_left_edge` 的那个音符 / zzz 位置随朝向左右换边
    fn head_offset(&self, right_dx: f64, left_dx: f64, dy: f64) -> Point {
        Point::new(if self.facing_right { right_dx } else { left_dx }, dy)
    }

    /// 能不能表演:鸟显示着且不在勿扰里
    fn can_act(&self) -> bool {
        self.on_screen && !self.dnd
    }

    /// 开始一个新动作:取消所有进行中的等待 / 移动 / 定时,睡着的话惊醒。
    /// **不清栖窗状态**——原地静态动作(看 / 唱 / 晒 / 睡 / 啄 / 拉)停在窗口上时该继续踩在窗口上;
    /// 真正移动的动作自己调 [`Brain::leave_perch`]。
    fn begin_action(&mut self) {
        self.busy = true;
        self.cancel_pending();
        if self.user_sleeping {
            self.user_sleeping = false;
            self.emit(Command::Mute(false));
        }
    }

    fn cancel_pending(&mut self) {
        if self.moving.take().is_some() {
            self.emit(Command::CancelMove);
        }
        self.hold = None;
        self.awaiting = None;
        self.think_at = None;
        self.poop_at = None;
        self.stop_zzz();
    }

    fn finish(&mut self) {
        self.busy = false;
        self.enter(Anim::Idle);
        self.schedule_think();
        // 栖着但跟随被停了(锁屏 / 赖床被打断)→ 恢复跟随,否则鸟悬在原地不跟窗
        if let Some(p) = self.perch.as_mut() {
            p.check_on = true;
        }
    }

    fn schedule_think(&mut self) {
        // 活跃度越高,思考间隔越短:0 → 3.5–7 秒,1 → 1.5–3.5 秒
        let a = self.world.settings.activity_clamped();
        let lo = 3.5 - 2.0 * a;
        let hi = 7.0 - 3.5 * a;
        let delay = self.rr(lo, hi);
        self.think_at = Some(self.t.saturating_add((delay * 1000.0) as i64));
    }

    /// 开始一次移动。新移动自动取代进行中的(壳那边也是后到的 Move 覆盖前一个)。
    fn move_with(&mut self, to: Point, dur_secs: f64, path: Path, next: MoveNext, air_poop_at: Option<i64>) {
        self.leave_perch();
        let spec = MoveSpec { from: self.pos, to, dur_ms: self.scaled_ms(dur_secs).max(1), path };
        self.moving = Some(Moving {
            spec,
            started_at: self.t,
            next,
            air_poop_at,
            air_poop_done: false,
        });
        self.emit(Command::Move(spec));
    }

    fn move_to(&mut self, to: Point, dur_secs: f64, path: Path, next: MoveNext) {
        self.move_with(to, dur_secs, path, next, None);
    }

    /// 落点若悬空(脚下离 Dock 顶超过 40),在脚的落点提前显树枝——鸟要落树枝,树枝先到。
    /// 判据只看高度,与树枝控制器自己的显示条件同一套,不实时探测脚下窗口。
    fn branch_if_needed(&mut self, origin: Point) {
        if origin.y + FEET_FROM_TOP < self.scr().ground() - 40.0 {
            self.emit(Command::BranchShow { feet: Point::new(origin.x + SIZE / 2.0, origin.y + FEET_FROM_TOP) });
        }
    }

    fn growth_add(&mut self, n: i64, bypass_daily_cap: bool) {
        let today = self.world.today;
        self.growth.add(n, bypass_daily_cap, today);
        self.emit(Command::Growth(self.growth.clone()));
    }

    /// 喂鱼 / 抚摸的冷却判定(过了就占下冷却时刻),并通知壳状态变了
    fn growth_gate(&mut self, feed: bool) -> bool {
        let ok = if feed { self.growth.feed_allowed(self.t) } else { self.growth.pet_allowed(self.t) };
        self.emit(Command::Growth(self.growth.clone()));
        ok
    }

    fn bottom_right(&self) -> Point {
        let s = self.scr();
        self.clamp_origin(Point::new(s.visible.x + s.visible.w - SIZE - 30.0, s.ground() - FEET_FROM_TOP))
    }

    // ───────── think:选下一个动作 ─────────

    fn think(&mut self) {
        self.think_at = None;
        if !self.on_screen || self.user_sleeping || self.suspended || self.dnd {
            return;
        }
        // 正忙 / 栖着的窗口正被用户拖动 → 推迟
        if self.busy || self.perch.as_ref().is_some_and(|p| p.win_moving) {
            self.schedule_think();
            return;
        }
        let s = self.scr();
        if !s.is_usable() {
            return;
        }
        // 成长插播(孵化彩蛋 / 主动来访 / 访客飞过 / 寒颤):概率直插,不进权重带
        if self.growth_tick() {
            return;
        }
        // 在 Dock 附近才能走
        let is_low = self.pos.y + SIZE > s.ground() - 60.0;

        let layout = think_bands(self.world.settings.activity_clamped(), self.world.hour as i32, self.wx);
        let r = self.rng.below(100) as i64;
        if r < layout.idle_band as i64 {
            self.enter(Anim::Idle);
            self.schedule_think();
            return;
        }
        if r < layout.walk_end as i64 {
            if self.perch.is_some() || is_low {
                self.start_walk();
            } else {
                self.enter(Anim::Idle);
                self.schedule_think();
            }
            return;
        }
        // widths 顺序:fly/fish/sing/dart/watch/sun/peck/perch/poop
        let mut acc = layout.walk_end as f64;
        for (i, w) in layout.widths.iter().enumerate() {
            acc += w * layout.k;
            if r < acc as i64 {
                match i {
                    0 => self.start_fly(0.0),
                    1 => self.start_fish(),
                    2 => self.start_sing(true),
                    3 => self.start_dart(),
                    4 => self.start_watch(),
                    5 => self.start_sun(),
                    6 => {
                        if self.world.settings.peck_screen {
                            self.start_peck();
                        } else {
                            self.enter(Anim::Idle);
                            self.schedule_think();
                        }
                    }
                    7 => self.start_perch_window(),
                    _ => self.start_poop(),
                }
                return;
            }
        }
        // 兜底:sleep 份额(白天约 7%,深夜被昼夜系数放大)
        self.start_nap();
    }

    /// think 拍内检查:孵化彩蛋 > 主动来访 > 访客飞过 > 寒颤。返回 true = 本拍已被占用。
    fn growth_tick(&mut self) -> bool {
        if !self.can_act() {
            return false;
        }
        if self.growth.should_hatch() {
            self.growth_hatch_event();
            return true;
        }
        let chance = crate::growth::affection_chance(self.growth.stage());
        if self.rng.chance(chance) {
            self.affection_visit();
            return true;
        }
        let cooled = self.last_visitor_at.is_none_or(|at| self.t.saturating_sub(at) >= 2 * 3600 * 1000);
        if cooled && self.rng.chance(0.006) {
            self.last_visitor_at = Some(self.t);
            self.visitor_event();
            return true;
        }
        if self.weather.as_ref().is_some_and(|w| w.cold) && self.rng.chance(0.15) {
            self.weather_shiver();
            return true;
        }
        false
    }
}
