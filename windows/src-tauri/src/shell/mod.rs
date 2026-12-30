//! Windows 壳:脑的执行器。判断全在 kf-core 的脑里,这里只做三件事:
//! 1. 把平台事实翻成脑的 `World`;
//! 2. 把脑的命令翻成窗口移动 / 舞台事件 / 叫声 / 成套的舞台动作;
//! 3. 把发生的事(点击、拖拽、锁屏、勿扰、邻居来访……)报给脑。
//!
//! 这一层不碰 Win32:所有系统交互都走 [`Platform`] 这个小接口。执行器的全部逻辑因此能在任何平台上
//! 用假平台单测(见 `tests.rs`);Win32 那一层薄到只能靠交叉编译检查时,逻辑至少是验过的。
//!
//! 线程模型:壳线程**独占** [`Shell`];别的线程(托盘菜单、系统环、局域网、天气、设置窗)只往它的队列里
//! 塞 [`Msg`],绝不跨线程抢它的锁——壳线程会调 `SetWindowPos`,那要等主线程处理消息,主线程若反过来等
//! 壳的锁就死锁了。

// 非 Windows 平台没有壳线程(`win::start` 是空的),这一层只被测试用到
#![cfg_attr(not(windows), allow(dead_code))]

pub mod clock;
pub mod geom;
pub mod input;
pub mod masks;
pub mod poop;
pub mod prefs;
pub mod runtime;
pub mod stage;
pub mod weather;
pub mod weathersvc;
pub mod win;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use kf_core::brain::{
    path_point, Anim, Brain, Command, Cue, Effect, Event, Mood, MoveSpec, PerchInfo, Point, Rect, Toast, Visitor, World,
    FEET_FROM_TOP, SIZE,
};
use kf_core::growth::GrowthState;
use serde_json::json;

pub use geom::{BranchCmd, BranchTracker, Facts, PRect};
pub use input::{HitMasks, Input, InputEv};

/// 壳认识的设置(设置窗 / 托盘改了之后由外部整份换进来)
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: String,
    /// 活跃度 0–1
    pub activity: f64,
    /// 动画速度 0.5–1.5
    pub speed: f64,
    pub sound: bool,
    /// 啄屏开关(关掉后不再自发啄裂屏幕)
    pub peck_screen: bool,
    pub lan_enabled: bool,
    /// 参与局域网对唱
    pub lan_duet: bool,
    /// 界面是中文(气泡通知的文案跟着它)
    pub zh: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            theme: prefs::DEFAULT_THEME.into(),
            activity: 0.5,
            speed: 1.0,
            sound: true,
            peck_screen: true,
            lan_enabled: false,
            lan_duet: true,
            zh: true,
        }
    }
}

impl Settings {
    fn for_brain(&self) -> kf_core::brain::Settings {
        kf_core::brain::Settings {
            activity: self.activity,
            speed: self.speed,
            peck_screen: self.peck_screen,
            lan_enabled: self.lan_enabled,
            lan_duet: self.lan_duet,
        }
    }
}

/// 壳要系统做的事。壳线程每拍都会调其中的几个,实现必须非阻塞。
pub trait Platform {
    /// 平台事实快照
    fn facts(&mut self) -> Facts;
    /// 指针移出鸟所在屏时，查询目标工作区与 DPI 缩放。
    fn drag_area(&mut self, _cursor: (f64, f64)) -> Option<(PRect, f64)> { None }
    /// 混合 DPI 跨屏时一次性移动并调整窗口尺寸，避免旧窗口的大半仍落在原屏。
    fn move_across_dpi(&mut self, x: i32, y: i32, _side: i32) { self.move_window(x, y); }
    /// 单调时钟(毫秒):系统睡眠时不走,唤醒后不会补出一大段
    fn now_ms(&mut self) -> i64;
    /// 墙上时钟(Unix 毫秒)与时区偏移(秒):昼夜节律和"今天"用
    fn wall_clock(&mut self) -> (i64, i64);
    /// 把鸟窗左上角放到这个物理坐标(不改层级、不抢焦点)
    fn move_window(&mut self, x: i32, y: i32);
    /// 鸟窗是否让鼠标穿过(true = 点不到鸟,事件落到后面的窗口)
    fn set_click_through(&mut self, through: bool);
    fn actual_click_through(&self) -> Option<bool> { None }
    /// 只发给某一个窗口(`main` 渲染器、`poop` 舞台、`crack` 裂纹)。壳不广播:广播会落到每一个 WebView 里
    /// (主窗、两个舞台、设置窗、弹窗),一秒几十次的舞台事件不该让它们也跟着跑一遍脚本。
    /// 真要每个窗口都知道的只有主题与语言,那两条在 `lib.rs` 里发
    fn emit_to(&mut self, label: &str, event: &str, payload: serde_json::Value);
    /// 显示 / 隐藏鸟窗(显示不抢焦点)
    fn show_main(&mut self, show: bool);
    /// 舞台窗的显示 / 隐藏:`poop` 画阴影 / 树枝 / 屎 / 特效 / 访客,`crack` 画裂纹
    fn show_stage(&mut self, label: &str, show: bool);
    /// 确保舞台窗建好、页面在听。返回 false = 还没就绪,此刻发给它的事件会丢
    fn ensure_stage(&mut self, label: &str) -> bool;
    /// 最前面那个适合停靠的普通窗口(id + 物理矩形)
    fn front_perch(&mut self) -> Option<(u64, PRect)>;
    /// 某窗口当前的物理矩形(窗口没了返回 None)
    fn window_rect(&mut self, id: u64) -> Option<PRect>;
    /// 某个物理点上最前面的普通窗口
    fn window_at(&mut self, x: f64, y: f64) -> Option<u64>;
    /// 水平覆盖 x 的全部普通窗口(物理矩形 + id)
    fn surfaces(&mut self, x: f64) -> Vec<(PRect, u64)>;
    /// 鼠标左键此刻是否按下
    fn left_button_down(&mut self) -> bool;
    /// 局域网发一条;返回送达的收件人(没送出返回 None)
    fn lan_send(&mut self, kind: &str, target: Option<&str>) -> Option<String>;
    /// 托盘状态行(None = 隐藏这一行)
    fn tray_line(&mut self, line: TrayLine, text: Option<String>);
    /// 成长状态落盘
    fn save_growth(&mut self, g: &prefs::Growth);
    /// 记住鸟窗位置(物理像素)
    fn save_pos(&mut self, x: i64, y: i64);
    fn memory(&mut self, _key:&'static str) {}
    /// 日志
    fn log(&mut self, line: &str);
    /// 某个主题的命中掩码(主题换了要跟着换);None = 这个主题没有掩码
    fn hit_masks(&mut self, _theme: &str) -> Option<&'static HitMasks> {
        None
    }
}

/// 托盘里的状态行
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayLine {
    Growth,
    Weather,
    Lan,
}

/// 外部世界塞给壳的消息
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// 主窗收到的短按候选，只传起止时间。
    SpriteTap { start_ms: i64, end_ms: i64 },
    /// 一件脑认识的事(点击、菜单、勿扰、锁屏、邻居来访、天气快照……)
    Event(Event),
    /// 设置换了(整份)
    Settings(Settings),
    /// 主题换了(命中掩码由外部一并换进来)
    Theme(String),
    /// 开发测试:把时刻钉在某个小时
    Hour(Option<u8>),
    /// 系统在放声音(听歌 / 看片):鸟不叫,其他照常
    #[cfg_attr(not(windows), allow(dead_code))]
    Media(bool),
    /// 开发测试:直接放一段环境特效(雪幕 / 雨幕)
    Fx(String),
    /// 成长状态直接加减 / 改写(开发测试菜单)
    GrowthAdd(i64, bool),
    GrowthSet(i64),
    /// 成长状态在壳外被整份换掉了,运行中的脑要跟着换。只有一处会发:老版本的 localStorage 迁移完——
    /// 壳多半比那次迁移先起来,从磁盘读到的是迁移前的空值;不灌进去,下一次互动脑就拿空值回报,
    /// 把刚迁来的老鸟覆盖掉。改设置之类的"重载"不走这条:消息要是排在一次点击后面,就把那一下点没了
    GrowthRestore(prefs::Growth),
    /// 旧版 WebView 报来的最后停靠位置，可能比壳启动晚。
    PositionRestore((i64, i64)),
    /// WebView2 页面重新挂好监听。只恢复仍成立的画面，不重播音效、访客和旧动作。
    StageRepaint,
    /// 裂纹页面重载完成，重新核对上次修复是否仍有效。
    CrackReady,
    /// 菜单修复与啄击在同一个队列消费，避免先清空再补发旧裂纹。
    RepairCrack,
}

/// 壳下一次要多久后再跑一拍
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// 不用跑:脑没有任何在走的东西,鸟也不接收输入(隐藏 / 勿扰 / 锁屏)。有消息再来醒。
    Stop,
    /// 30Hz:日常
    Slow,
    /// 60Hz:移动中 / 拖拽中 / 栖在窗口上(栖窗跟随脑里每 50 毫秒一查,30Hz 会拖成 66)
    Fast,
}

impl Tick {
    pub fn interval_ms(self) -> Option<u64> {
        match self {
            Tick::Stop => None,
            Tick::Slow => Some(33),
            Tick::Fast => Some(16),
        }
    }
}

/// 一次性计时器
#[derive(Clone, Copy, Debug, PartialEq)]
enum Timer {
    /// 掉出屏幕之后稍等再藏窗口:合成器冻结保留的是"隐藏前最后画的那帧",
    /// 得给它两帧时间把蛋画上(否则下次显示先亮鸟再破壳)
    HideMain,
}

/// 记下、等舞台就绪再发的一条舞台事件
#[derive(Clone, Debug)]
struct StageEvent {
    label: &'static str,
    event: &'static str,
    payload: serde_json::Value,
}

/// 攒着的上限:舞台要是永远起不来,不能无限攒
const PENDING_MAX: usize = 32;

/// 本地时刻:Unix 毫秒 + 时区偏移(秒)→ (本地日期序号, 本地小时)
pub fn local_time(unix_ms: i64, utc_offset_secs: i64) -> (i64, u8) {
    let local = unix_ms.div_euclid(1000) + utc_offset_secs;
    let day = local.div_euclid(86_400);
    let hour = local.rem_euclid(86_400) / 3600;
    (day, hour as u8)
}

/// 执行器
pub struct Shell<P: Platform> {
    p: P,
    brain: Brain,
    masks: Option<&'static HitMasks>,
    input: Input,
    tap_barrier: i64,
    /// 抓住的是鸟身上的逻辑位置，跨 DPI 时跟着缩放。
    drag_grab: (f64, f64),
    branch: BranchTracker,
    /// 进行中的移动与它的开始时刻
    moving: Option<(MoveSpec, i64)>,
    /// 正在跟踪的栖窗,以及它的矩形缓存(查窗口要问系统,40 毫秒一次)
    tracked: Option<u64>,
    tracked_cache: Option<(i64, Option<Rect>)>,
    settings: Settings,
    hour_override: Option<u8>,
    /// 最近一次取到的平台事实
    facts: Facts,
    /// 待新工作区稳定、鸟恢复活动后复查落位。
    layout_changed: bool,
    /// 最近一次喂给脑的时刻:脑发出移动命令时的"开始时刻"就是它
    last_now: i64,
    cel_anim: Option<Anim>,
    cel_start: i64,
    cel_offset: f64,
    /// 当前穿透态(没变就不调系统)
    through: Option<bool>,
    check_through_at: i64,
    repair_pending: bool,
    timers: Vec<(i64, Timer)>,
    /// 已经告诉渲染器的"睡着"状态(变了才发)
    sleeping_emitted: Option<bool>,
    /// 上次发阴影的时刻(移动中最快 20Hz)
    shadow_at: Option<i64>,
    /// 上次发出去的阴影与其主题(没变就不发:闲着时零事件)
    shadow_sent: Option<geom::Shadow>,
    shadow_theme: Option<String>,
    /// 上次发给舞台的"树枝在这"(位置 + 主题);None = 舞台上现在没有树枝
    branch_sent: Option<(Point, String)>,
    /// 已发到舞台的普通捕鱼入水点（物理坐标、鸟所在屏缩放）。翻车序列自带水面。
    pond: Option<(f64, f64, f64)>,
    /// 蛋落定后母鸟可能随停靠窗口移动，破壳位置要保持在蛋的实际物理坐标。
    egg_at: Option<(f64, f64)>,
    /// 等舞台就绪再发的舞台事件(裂纹是累积式的:迟到的第一下必须补上,丢了 = 裂纹晚一次啄击才出现)
    pending: Vec<StageEvent>,
    /// 修复意图保留到真正发出下一次啄击，覆盖重载时丢失的清屏事件。
    crack_repaired: bool,
    /// 鸟窗位置有变动、还没落盘的时刻
    pos_dirty: Option<i64>,
    can_restore_position: bool,
    /// 落在窗口上的屎的承载面监测
    poop: poop::PoopTracker,
    growth: prefs::Growth,
    trace: bool,
}

impl<P: Platform> Shell<P> {
    pub fn new(p: P, brain: Brain, masks: Option<&'static HitMasks>, settings: Settings, growth: prefs::Growth) -> Self {
        let mut brain = brain;
        brain.set_growth(growth_state(&growth));
        let mut s = Shell {
            p,
            brain,
            masks,
            input: Input::default(),
            tap_barrier: 0,
            drag_grab: (0.0, 0.0),
            branch: BranchTracker::default(),
            moving: None,
            tracked: None,
            tracked_cache: None,
            settings,
            hour_override: None,
            facts: Facts { monitor: PRect::new(0.0, 0.0, 0.0, 0.0), work: PRect::new(0.0, 0.0, 0.0, 0.0), origin: (0.0, 0.0), scale: 1.0, cursor: (0.0, 0.0) },
            layout_changed: false,
            last_now: 0,
            cel_anim: None,
            cel_start: 0,
            cel_offset: 0.,
            through: None,
            check_through_at: 0,
            repair_pending: false,
            timers: Vec::new(),
            sleeping_emitted: None,
            shadow_at: None,
            shadow_sent: None,
            shadow_theme: None,
            branch_sent: None,
            pond: None,
            egg_at: None,
            pending: Vec::new(),
            crack_repaired: false,
            pos_dirty: None,
            can_restore_position: false,
            poop: poop::PoopTracker::new(brain_seed()),
            growth,
            trace: false,
        };
        s.push_growth_line();
        s
    }

    pub fn brain(&self) -> &Brain {
        &self.brain
    }

    pub fn growth(&self) -> &prefs::Growth {
        &self.growth
    }

    /// 鸟窗此刻是否让鼠标穿过
    pub fn click_through(&self) -> bool {
        self.through.unwrap_or(true)
    }

    #[cfg(test)]
    pub fn platform(&mut self) -> &mut P {
        &mut self.p
    }

    /// 开关行为追踪(每条事件 / 命令各记一行日志,和 Mac 的追踪同一套词)
    pub fn set_trace(&mut self, on: bool) {
        self.trace = on;
    }

    /// 主题换了:命中掩码跟着换(None = 没有掩码,一律按透明处理)
    #[cfg(test)]
    pub fn set_masks(&mut self, masks: Option<&'static HitMasks>) {
        self.masks = masks;
    }

    pub fn set_hour_override(&mut self, hour: Option<u8>) {
        self.hour_override = hour.filter(|h| *h <= 23);
    }

    fn refresh_facts(&mut self) {
        let mut f = self.p.facts();
        // 热插拔时系统偶尔会漏报一拍。沿用上次有效的坐标系，仍更新窗口和鼠标位置。
        let old = self.facts;
        if old.monitor.usable() && old.work.usable() {
            if !f.monitor.usable() || !f.work.usable() {
                f.monitor = old.monitor;
                f.work = old.work;
                f.scale = old.scale;
            } else if f.monitor != old.monitor || f.work != old.work || f.scale() != old.scale() {
                self.layout_changed = true;
            }
        }
        self.facts = f;
    }

    /// 只在启动壳线程调用。有效工作区到来前不消耗一次性的 Launch 事件。
    fn wait_for_display(&mut self, mut wait: impl FnMut(&mut P, u64)) {
        let mut delay = 100;
        loop {
            self.refresh_facts();
            if self.facts.monitor.usable() && self.facts.work.usable() { return; }
            wait(&mut self.p, delay);
            delay = (delay * 2).min(2000);
        }
    }

    fn recheck_layout(&mut self) {
        if !self.layout_changed || !self.input_active() || self.brain.is_dragging() || self.brain.is_moving() {
            return;
        }
        self.layout_changed = false;
        let f = self.facts;
        let (x, y) = f.origin;
        let top = if self.brain.on_window() { f.monitor.y } else { f.work.y };
        // 窗口位置按物理像素取整，允许半像素误差。
        if x < f.work.x - 0.5 || y < top - 0.5 || x + SIZE * f.scale() > f.work.right() + 0.5
            || y + FEET_FROM_TOP * f.scale() > f.work.bottom() + 0.5
        {
            self.handle(Msg::Event(Event::ScreenChanged));
        }
    }

    /// 启动。`saved_phys` 是上次记住的鸟窗位置(物理):脚在地面附近的才恢复(恢复时 Y 精确贴地),
    /// 悬空的位置不恢复——出生在半空、脚下没树枝。其余交给脑(放右下角、破壳)。
    pub fn launch(&mut self, saved_phys: Option<(i64, i64)>) {
        self.refresh_facts();
        let saved = saved_phys.and_then(|pos| self.saved_position(pos));
        self.handle(Msg::Event(Event::Launch { saved }));
        self.can_restore_position = saved_phys.is_none();
        // 舞台窗现在就建:阴影是第一个发往舞台的事件,不能等它来触发建窗。建窗与握手是异步的(要几百毫秒),
        // 这一段时间里发往舞台的事件会丢——所以 update_shadow 在舞台就绪之前不记"已发"缓存,就绪后那一拍补发
        self.p.ensure_stage("poop");
    }

    fn saved_position(&self, (x, y): (i64, i64)) -> Option<Point> {
        let p = self.facts.to_local((x as f64, y as f64));
        let scr = self.facts.screen();
        let ground_y = scr.ground() - FEET_FROM_TOP;
        let inside = p.x >= scr.min_x() && p.x <= scr.max_x() && p.y >= scr.visible.y && p.y <= ground_y;
        (inside && ground_y - p.y <= 40.0).then_some(Point::new(p.x, ground_y))
    }

    /// 外部来了一条消息
    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::SpriteTap { start_ms, end_ms } => {
                let now = self.p.wall_clock().0;
                if !self.pointer_active() || self.input.active_press() || self.brain.is_dragging()
                    || self.click_through() || start_ms <= self.tap_barrier || start_ms > end_ms
                    || end_ms.saturating_sub(start_ms) > 50 || end_ms > now.saturating_add(5)
                    || now.saturating_sub(end_ms) > 180 {
                    return;
                }
                self.refresh_facts();
                if self.pointer_hit() {
                    self.body_click(end_ms);
                }
            }
            Msg::Event(ev) => {
                if matches!(&ev, Event::UserAway { .. } | Event::UserBack | Event::Dnd { .. }
                    | Event::Menu(kf_core::brain::MenuAction::ToggleVisibility)) {
                    self.tap_barrier = self.p.wall_clock().0;
                }
                if matches!(ev, Event::Click | Event::DragBegin | Event::Menu(_) | Event::Dev(_)) {
                    self.can_restore_position = false;
                }
                if self.trace {
                    let line = format!("ev {}", ev_trace(&ev));
                    self.p.log(&line);
                }
                let away = matches!(ev, Event::UserAway { .. });
                let back = matches!(ev, Event::UserBack);
                if matches!(ev, Event::DragBegin | Event::Click) && self.egg_at.is_some() {
                    self.clear_egg();
                }
                let now = self.p.now_ms();
                self.last_now = now;
                self.refresh_facts();
                let world = self.world(now);
                self.brain.event(ev, now, &world);
                self.drain();
                self.update_pond();
                if away {
                    self.power_away();
                } else if back {
                    self.power_back();
                }
                self.sync_click_through();
                self.update_shadow(now);
                self.sync_sleeping();
            }
            Msg::Settings(mut s) => {
                s.theme = prefs::DEFAULT_THEME.into();
                if self.settings.speed != s.speed {
                    let now = self.p.now_ms();
                    self.cel_offset = self.anim_elapsed_ms(now);
                    self.cel_start = now;
                    self.p.emit_to("poop", "visitor-speed", json!(s.speed));
                }
                self.settings = s;
            }
            Msg::Theme(t) => {
                // 只有主题真的换了才走这条(重读掩码要读文件);活跃度 / 速度之类的改动走 Settings
                if t == prefs::DEFAULT_THEME || self.settings.theme != prefs::DEFAULT_THEME {
                    self.masks = self.p.hit_masks(prefs::DEFAULT_THEME);
                }
                self.settings.theme = prefs::DEFAULT_THEME.into();
                self.shadow_sent = None;
                self.branch_sent = None;   // 载荷里带主题名:换了主题要重发一次
            }
            Msg::Hour(h) => self.set_hour_override(h),
            Msg::Media(on) => self.to_main("media", json!(on)),
            Msg::RepairCrack => {
                self.pending.retain(|e| e.label != "crack");
                self.crack_repaired = true;
                // An absent stage is already clean. Emitting alone does not create it.
                self.p.emit_to("crack", "crack-clear", json!(null));
            }
            Msg::CrackReady => {
                if self.crack_repaired && (self.pending.is_empty() || !self.input_active()) {
                    self.p.emit_to("crack", "crack-clear", json!(null));
                }
                self.flush_pending();
            }
            Msg::StageRepaint => {
                self.shadow_sent = None;
                self.shadow_at = None;
                self.branch_sent = None;
                self.pond = None;
                if self.input_active() {
                    // Use the same time and geometry as the next animation tick.
                    // Do not run the brain a second time for a renderer callback.
                    let now = self.p.now_ms();
                    self.last_now = now;
                    self.refresh_facts();
                    self.update_shadow(now);
                    self.update_branch(now);
                    self.update_pond();
                }
            }
            Msg::Fx(kind) => {
                if !self.input_active() || self.brain.is_dragging() { return; }
                let (x, y) = self.facts.to_phys(self.bird_point(Point::new(SIZE / 2.0, SIZE / 2.0)));
                self.fx(json!({ "kind": kind, "x": x, "y": y, "dur": 0, "spd": self.settings.speed }));
            }
            Msg::GrowthAdd(n, bypass) => {
                self.brain.add_growth(n, bypass);
                self.drain();
            }
            Msg::GrowthSet(v) => {
                let mut g = self.brain.growth().clone();
                g.intimacy = v.clamp(0, 100);
                self.brain.override_growth(g);
                self.drain();
            }
            // 脑会回报一条 Growth:壳里的副本、落盘、托盘状态行都在那一步换成迁来的。
            // 落盘不是多余的——迁移写盘与这条消息之间要是挤进了一次互动,盘上此刻是互动后的空底子
            Msg::GrowthRestore(g) => {
                self.brain.override_growth(growth_state(&g));
                self.drain();
            }
            Msg::PositionRestore(pos) => {
                // 只允许首次启动后的静止位置回放。用户已经点过、移动过或正在按住鼠标时不抢位置。
                if std::mem::take(&mut self.can_restore_position) && self.input_active()
                    && matches!(self.brain.anim(), Anim::Egg | Anim::Idle) && !self.p.left_button_down()
                {
                    self.refresh_facts();
                    if let Some(p) = self.saved_position(pos) {
                        self.place(p);
                    }
                }
            }
        }
    }

    /// 用户离开的省电侧效(脑不管这些):锁屏、睡眠时把舞台窗撤掉(WebView2 挂起,不合成)
    fn cancel_visitors(&mut self) {
        self.egg_at = None;
        self.p.emit_to("poop","visitors-clear",json!(null));
    }

    fn power_away(&mut self) {
        self.cancel_visitors();
        self.p.show_stage("poop", false);
        self.p.show_stage("crack", false);
    }

    /// 用户回来:鸟显示着就把舞台放回来,并给坐着的屎 3 秒宽限(唤醒瞬间窗口层级混乱,别误判重落)。
    /// 按事件而不是按"睡着标志"判:回来的这一刻鸟还要赖床,标志还没翻
    fn power_back(&mut self) {
        self.poop.grace(self.last_now + 3000);
        // 解锁时已经按住的鼠标不算新点击。只记下当前按下状态，等松开后再接受命中。
        if self.brain.is_waking() && self.p.left_button_down() {
            let f = self.facts;
            self.input.poll(f.cursor, true, false, f.origin, 4.0 * f.scale());
        }
        if self.brain.is_on_screen() && !self.brain.is_dnd() {
            self.p.show_stage("poop", true);
            self.p.show_stage("crack", true);
        }
    }

    /// 壳下一次要多久后再跑
    pub fn next_tick(&self) -> Tick {
        let b = &self.brain;
        // 脑要节拍(有待办),或者鸟显示着、醒着、不在勿扰里(要轮询光标做命中与拖拽)
        let input_needed = self.pointer_active();
        // A cold crack page alone must not keep a hidden / locked bird ticking.
        // The queue is drained on the first active tick after resume.
        if !b.wants_tick() && !input_needed && self.timers.is_empty() {
            return Tick::Stop;
        }
        if self.moving.is_some() || self.input.dragging() || b.on_window() {
            Tick::Fast
        } else {
            Tick::Slow
        }
    }

    /// 一拍:先处理输入(可能直接喂脑),再按帧推进移动,再让脑推进,最后做壳自己的几件小事
    pub fn step(&mut self) {
        let now = self.p.now_ms();
        self.last_now = now;
        self.refresh_facts();
        self.recheck_layout();
        self.poll_input();
        self.advance_move(now);
        let world = self.world(now);
        self.brain.tick(now, &world);
        self.drain();
        self.update_pond();
        self.flush_pending();
        self.run_timers(now);
        self.update_shadow(now);
        self.update_branch(now);
        self.check_poops(now);
        self.sync_sleeping();
        self.save_pos_maybe(now);
    }

    /// 承载面监测(每秒一次,内部限频):落在窗口上的屎,窗口移走 / 消失就重落到下一个表面
    fn check_poops(&mut self, now: i64) {
        if self.poop.tracked() == 0 {
            return;
        }
        let paused = self.brain.is_user_sleeping() || self.brain.is_dnd() || !self.brain.is_on_screen();
        let Shell { p, poop, facts, .. } = self;
        let redrops = poop.tick(now, facts, paused, p);
        for r in redrops {
            self.p.emit_to(
                "poop",
                "poop-redrop",
                json!({ "id": r.id, "x": r.x, "from": r.from, "to": r.to, "fallSec": r.fall_sec, "spd": self.settings.speed }),
            );
        }
    }

    // ───────── 内部:世界 ─────────

    fn world(&mut self, now: i64) -> World {
        let f = self.facts;
        let perched_rect = match self.tracked {
            None => {
                self.tracked_cache = None;
                None
            }
            Some(id) => {
                if self.tracked_cache.map_or(true, |(at, _)| now - at >= 40) {
                    let r = self.p.window_rect(id).map(|r| f.rect_local(r));
                    self.tracked_cache = Some((now, r));
                }
                self.tracked_cache.and_then(|(_, r)| r)
            }
        };
        let (unix, offset) = self.p.wall_clock();
        let (today, hour) = local_time(unix, offset);
        World {
            screen: f.screen(),
            origin: f.origin_local(),
            cursor: f.to_local(f.cursor),
            hour: self.hour_override.unwrap_or(hour),
            today,
            unix_ms: unix,
            settings: self.settings.for_brain(),
            perched_rect,
        }
    }

    /// 回答脑的查询。不在这里执行命令:外层的 drain 循环会接着取
    fn answer(&mut self, ev: Event) {
        if self.trace {
            let line = format!("ev {}", ev_trace(&ev));
            self.p.log(&line);
        }
        let now = self.p.now_ms();
        self.last_now = now;
        let world = self.world(now);
        self.brain.event(ev, now, &world);
    }

    /// 把脑攒下的命令全部执行完。执行中脑可能又产生新命令(查询的回答),所以循环到取空为止。
    fn drain(&mut self) {
        let mut rounds = 0;
        loop {
            let cmds = self.brain.take_commands();
            if cmds.is_empty() {
                return;
            }
            for c in cmds {
                if self.trace {
                    let line = format!("cmd {}", cmd_trace(&c));
                    self.p.log(&line);
                }
                self.execute(c);
            }
            rounds += 1;
            if rounds > 50 {
                self.p.log("brain: 命令循环不止(50 轮),中止本轮");
                let _ = self.brain.take_commands();
                return;
            }
        }
    }

    fn run_timers(&mut self, now: i64) {
        let mut i = 0;
        while i < self.timers.len() {
            if self.timers[i].0 > now {
                i += 1;
                continue;
            }
            let (_, timer) = self.timers.swap_remove(i);
            match timer {
                Timer::HideMain => {
                    self.p.show_main(false);
                    self.shadow_sent = None;
                    self.p.emit_to("poop", "shadow", json!({ "show": false }));
                    self.branch_hide();
                }
            }
        }
    }

    // ───────── 内部:输入(命中 + 拖拽)─────────

    fn input_active(&self) -> bool {
        let b = &self.brain;
        b.is_on_screen() && !b.is_dnd() && !b.is_user_sleeping()
    }

    // 解锁后的短暂赖床允许主动点按和拖拽，其他事件仍沿用原有的睡眠保护。
    fn pointer_active(&self) -> bool {
        let b = &self.brain;
        b.is_on_screen() && !b.is_dnd() && (!b.is_user_sleeping() || b.is_waking())
    }

    // Miss uses the core's clock. Other poses keep their visual phase through
    // speed changes and WebView reloads. A new one-shot command resets its own phase.
    fn anim_elapsed_ms(&self, now: i64) -> f64 {
        if self.brain.anim() == Anim::Miss {
            self.brain.miss_elapsed_ms() as f64
        } else {
            self.cel_offset + now.saturating_sub(self.cel_start).max(0) as f64 * self.settings.speed
        }
    }

    fn body_click(&mut self, end_ms: i64) {
        self.tap_barrier = end_ms;
        self.p.log("input: click");
        self.handle(Msg::Event(Event::Click));
    }

    fn pointer_hit(&self) -> bool {
        let f = self.facts;
        let s = f.scale();
        let (lx, ly) = ((f.cursor.0 - f.origin.0) / s, (f.cursor.1 - f.origin.1) / s);
        self.masks.is_some_and(|m| {
            let right = self.brain.facing_right();
            m.hit_at(self.brain.anim(), self.anim_elapsed_ms(self.last_now), lx, ly, right)
        })
    }

    fn poll_input(&mut self) {
        if !self.pointer_active() {
            self.input.reset();
            self.set_through(true);
            return;
        }
        let f = self.facts;
        let s = f.scale();
        let hit = self.pointer_hit();
        self.set_through(!(hit || self.input.dragging()));
        let down = self.p.left_button_down();
        let ev = self.input.poll(f.cursor, down, hit, f.origin, 4.0 * s);
        match ev {
            InputEv::None => {}
            InputEv::Click => {
                let now = self.p.wall_clock().0;
                self.body_click(now);
            }
            InputEv::DragStart { x, y } => {
                self.tap_barrier = self.p.wall_clock().0;
                self.p.log("input: drag-start");
                self.drag_grab = ((f.cursor.0 - x) / s, (f.cursor.1 - y) / s);
                self.handle(Msg::Event(Event::DragBegin));
                self.drag_to(f.cursor);
            }
            InputEv::DragMove { .. } => self.drag_to(f.cursor),
            InputEv::DragEnd => {
                self.tap_barrier = self.p.wall_clock().0;
                // 松手那一拍也可能已经跨屏。
                self.drag_to(f.cursor);
                self.drag_end();
            }
        }
    }

    /// 拖拽落位:目标 = 光标 − 抓取偏移,每帧都钳到工作区里(窗口物理上出不了界:
    /// 拖到任务栏以下时鸟顶在边界线上,其他区域不响应)
    fn drag_to(&mut self, cursor: (f64, f64)) {
        let f = self.facts;
        let target = if f.monitor.contains(cursor) { None } else { self.p.drag_area(cursor) };
        let (work, s) = target.filter(|(w, s)| w.usable() && s.is_finite() && *s > 0.0)
            .unwrap_or((f.work, f.scale()));
        if !work.usable() { return; }
        let x = cursor.0 - self.drag_grab.0 * s;
        let y = cursor.1 - self.drag_grab.1 * s;
        let cx = x.clamp(work.x, (work.right() - SIZE * s).max(work.x));
        let cy = y.clamp(work.y, (work.bottom() - FEET_FROM_TOP * s).max(work.y));
        let resize = (s != f.scale()).then_some((SIZE * s).round() as i32);
        if resize.is_some() || (cx.round(), cy.round()) != f.origin {
            self.move_window(cx, cy, resize);
        }
    }

    /// 松手:离脚最近的表面与"是否悬空"在这一刻现场查,随事件报给脑(吸不吸、飞不飞由脑定)
    fn drag_end(&mut self) {
        let f = self.facts;
        let s = f.scale();
        let feet_y = f.origin.1 + FEET_FROM_TOP * s;
        let x = f.origin.0 + SIZE / 2.0 * s;
        let surfaces = self.p.surfaces(x);
        let ground = f.work.bottom();
        let nearest = |g: f64| -> (f64, Option<(u64, PRect)>) {
            surfaces.iter().fold((g, None), |best, (r, id)| {
                if (r.y - feet_y).abs() < (best.0 - feet_y).abs() {
                    (r.y, Some((*id, *r)))
                } else {
                    best
                }
            })
        };
        let (snap_y, snap) = nearest(ground);
        // 悬空判定:同一查询,地面抬高 6,最近表面离脚还超过 30 = 悬空
        let (air_y, _) = nearest(ground + 6.0 * s);
        let airborne = (air_y - feet_y).abs() > 30.0 * s;
        self.handle(Msg::Event(Event::DragEnd {
            origin: f.origin_local(),
            snap_y: (snap_y - f.monitor.y) / s,
            snap_win: snap.map(|(id, _)| id),
            snap_rect: snap.map(|(_, r)| f.rect_local(r)),
            airborne,
        }));
    }

    fn set_through(&mut self, through: bool) {
        // Tao queues the message to the UI thread. A successful queue operation
        // does not mean the style survived a wake, renderer reset or DPI change.
        if self.through != Some(through) {
            self.through = Some(through);
            self.p.set_click_through(through);
            self.repair_pending=false;
            self.check_through_at = self.last_now.saturating_add(180);
        } else if self.last_now >= self.check_through_at {
            self.check_through_at = self.last_now.saturating_add(750);
            if let Some(actual)=self.p.actual_click_through() {
                if actual!=through {
                    // A no-op within Tao's cache won't reapply the Win32 flags.
                    self.p.set_click_through(actual);
                    self.p.set_click_through(through);
                    if !self.repair_pending {self.p.log("input: click-through drift, retrying");}
                    self.repair_pending=true;
                } else if self.repair_pending {
                    self.p.log("input: click-through restored");
                    self.repair_pending=false;
                }
            }
        }
    }

    fn sync_click_through(&mut self) {
        if !self.pointer_active() {
            self.input.reset();
            self.set_through(true);
        }
    }

    // ───────── 内部:移动 ─────────

    fn advance_move(&mut self, now: i64) {
        if let Some((spec, started)) = self.moving {
            let t = (now - started) as f64 / spec.dur_ms.max(1) as f64;
            self.place(path_point(&spec, t));
            if t >= 1.0 {
                self.moving = None;
            }
        }
    }

    /// 把鸟窗左上角放到某个本地逻辑点
    fn place(&mut self, p: Point) {
        let (x, y) = self.facts.window_origin(p);
        self.move_window(x as f64, y as f64, None);
    }

    fn move_window(&mut self, x: f64, y: f64, resize: Option<i32>) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let (x, y) = (x.round() as i32, y.round() as i32);
        if let Some(side) = resize {
            self.p.move_across_dpi(x, y, side);
        } else {
            self.p.move_window(x, y);
        }
        self.can_restore_position = false;
        // 位置以系统的为准:这一拍后面构造 World 时要用新位置
        self.refresh_facts();
        self.pos_dirty = Some(self.last_now);
    }

    // ───────── 内部:脑的命令 → 平台动作 ─────────

    fn execute(&mut self, c: Command) {
        // Only a bounded gain travels to the renderer. Never send the cursor location.
        if matches!(c,Command::Sound|Command::Anim(_)) {
            let f=self.facts;
            let dx=(f.cursor.0-f.origin.0)/f.scale()-SIZE*0.5;
            let dy=(f.cursor.1-f.origin.1)/f.scale()-SIZE*0.5;
            let distance=dx.hypot(dy);
            let gain=if distance.is_finite(){1.-0.28*(distance/900.).min(1.)}else{1.};
            self.to_main("sound-range",json!(gain));
        }
        match c {
            Command::Move(spec) => {
                let started = self.last_now;
                self.moving = Some((spec, started));
                self.place(path_point(&spec, 0.0));
            }
            Command::Teleport(p) => self.place(p),
            Command::CancelMove => self.moving = None,
            Command::Anim(a) => {
                if a != Anim::Watch && self.egg_at.is_some() { self.clear_egg(); }
                if a == Anim::Dead { self.cancel_visitors(); }
                if self.cel_anim != Some(a) || input::plays_once(a) {
                    self.cel_anim = Some(a);
                    self.cel_start = self.last_now;
                    self.cel_offset = 0.;
                }
                self.to_main("anim", json!(a.name()));
                match a {
                    Anim::FlyFish => self.p.memory("fish"),
                    Anim::Sing => self.p.memory("sing"),
                    Anim::Forage => self.p.memory("forage"),
                    _ => {}
                }
            }
            Command::Face(right) => self.to_main("face", json!(right)),
            Command::Sound => self.to_main("sound", json!(null)),
            Command::StopSounds => self.to_main("stop-sounds", json!(null)),
            Command::Mute(on) => self.to_main("mute", json!(on)),
            Command::Effect(e) => self.effect(e),
            Command::DropPoop { at } => self.drop_poop(at),
            Command::PeckCrack { at } => {
                let (x, y) = self.facts.to_phys(at);
                self.stage_or_queue("crack", "crack-at", json!({ "x": x, "y": y }));
            }
            Command::BranchShow { feet } => {
                let cmd = self.branch.preview(feet, &self.facts, self.last_now);
                self.apply_branch(cmd);
            }
            Command::TrackWindow { id } => {
                self.tracked = id;
                self.tracked_cache = None;
            }
            Command::QueryPerch { token } => {
                let f = self.facts;
                let perch = self.p.front_perch().map(|(id, r)| PerchInfo { id, rect: f.rect_local(r) });
                self.answer(Event::PerchFound { token, perch });
            }
            Command::QueryOcclusion { token, at } => {
                let (x, y) = self.facts.to_phys(at);
                let front = self.p.window_at(x, y);
                self.answer(Event::Occlusion { token, front });
            }
            Command::Cue(cue) => self.cue(cue),
            Command::Growth(g) => {
                self.growth = prefs::Growth {
                    intimacy: g.intimacy,
                    hatch_count: g.hatch_count,
                    last_feed_ms: g.last_feed_ms,
                    last_pet_ms: g.last_pet_ms,
                    day: g.day,
                    day_gain: g.day_gain,
                };
                self.p.save_growth(&self.growth);
                self.push_growth_line();
            }
            Command::LanSendPeep => {
                self.p.lan_send("peep", None);
            }
            Command::Visitor(v) => self.visitor(v),
            Command::Toast(t) => {
                let (text, logline) = match (&t, self.settings.zh) {
                    (Toast::Visit(n), true) => (format!("🐦 {n} 来串门了"), format!("lan: 邻居串门 {n}")),
                    (Toast::Visit(n), false) => (format!("🐦 {n} is visiting"), format!("lan: neighbor visit {n}")),
                    (Toast::FishGift(n), true) => (format!("🐟 收到 {n} 送的鱼"), format!("lan: 收到 {n} 送的鱼")),
                    (Toast::FishGift(n), false) => (format!("🐟 Fish from {n}"), format!("lan: fish from {n}")),
                };
                self.p.log(&logline);
                let (x, y) = self.facts.to_phys(self.bird_point(Point::new(SIZE / 2.0, 60.0)));
                self.fx(json!({ "kind": "toast", "tag": text, "x": x, "y": y, "spd": self.settings.speed }));
            }
            Command::Log(s) => {
                let line = s.to_string_lossy().into_owned();
                if !line.is_empty() {
                    self.p.log(&line);
                }
            }
        }
    }

    /// 鸟窗内的某个位置(相对鸟窗左上角的逻辑偏移)→ 屏幕本地点
    fn bird_point(&self, o: Point) -> Point {
        let a = self.facts.origin_local();
        Point::new(a.x + o.x, a.y + o.y)
    }

    /// 悬停时鱼就要在水中游。只有普通捕鱼走 Hover → Dive，舞台晚到时还原当前进度。
    /// dive_8 的喙尖在 160 点画布的 (40, 122) 附近；起飞叼鱼后会转身，
    /// 因此入水时沿用俯冲时的位置，不能跟着起飞方向镜像。
    fn update_pond(&mut self) {
        let anim = self.brain.anim();
        if !matches!(anim, Anim::Hover | Anim::Dive) || !self.input_active() || self.brain.is_dragging() {
            if self.pond.take().is_some() {
                self.p.emit_to("poop", "fx", json!({ "kind": "pond_clear" }));
            }
            return;
        }
        let f = self.facts;
        let scale = f.scale();
        let x = f.origin.0 + kf_core::brain::dive_beak_x(self.brain.facing_right()) * scale;
        let y = f.work.bottom() - kf_core::brain::POND_CONTACT_HEIGHT * scale;
        if self.pond == Some((x, y, scale)) || !self.p.ensure_stage("poop") { return; }
        self.pond = Some((x, y, scale));
        let elapsed = self.anim_elapsed_ms(self.last_now) + if anim == Anim::Dive { 700.0 } else { 0.0 };
        self.p.emit_to("poop", "fx", json!({ "kind": "pond", "x": x, "y": y, "scale": scale,
            "elapsed": elapsed, "spd": self.settings.speed, "right": self.brain.facing_right() }));
    }

    fn effect(&mut self, e: Effect) {
        let f = self.facts;
        let spd = self.settings.speed;
        let center = f.to_phys(self.bird_point(Point::new(SIZE / 2.0, SIZE / 2.0)));
        match e {
            Effect::Splash { at } => {
                let (x, y, scale) = self.pond.take().unwrap_or_else(|| {
                    let (x, y) = f.to_phys(at);
                    (x, y, f.scale())
                });
                self.fx(json!({ "kind": "splash", "x": x, "y": y, "scale": scale, "dur": 0, "spd": spd }));
            }
            Effect::Droplets => self.fx(json!({ "kind": "droplets", "x": center.0, "y": center.1, "dur": 0, "spd": spd })),
            Effect::Rain => self.fx(json!({ "kind": "rain", "x": center.0, "y": center.1, "dur": 0, "spd": spd })),
            Effect::Snow => self.fx(json!({ "kind": "snow", "x": center.0, "y": center.1, "dur": 0, "spd": spd })),
            Effect::Sun { at, dur_ms } => {
                let (x, y) = f.to_phys(at);
                self.fx(json!({ "kind": "sun", "x": x, "y": y, "dur": dur_ms as f64 / 1000.0, "spd": spd }));
            }
            Effect::Notes { offset } => {
                let (x, y) = f.to_phys(self.bird_point(offset));
                self.fx(json!({ "kind": "notes", "x": x, "y": y, "dur": 0, "spd": spd }));
            }
            Effect::Mood { mood, offset } => {
                let (x, y) = f.to_phys(self.bird_point(offset));
                let sym = if mood == Mood::Snowflake { "❄️" } else { "💢" };
                self.fx(json!({ "kind": "mood", "sym": sym, "x": x, "y": y, "dur": 0, "spd": spd }));
            }
            Effect::Zzz { offset } => {
                let (x, y) = f.to_phys(self.bird_point(offset));
                self.fx(json!({ "kind": "zzz", "x": x, "y": y, "dur": 0, "spd": spd }));
            }
            Effect::ZzzClear => self.fx(json!({ "kind": "zzz_clear" })),
        }
    }

    /// 发给特效舞台。舞台没就绪就先建;建好之前这一条不补(特效是瞬时点缀,迟到不如不到)
    fn fx(&mut self, payload: serde_json::Value) {
        if self.p.ensure_stage("poop") {
            self.p.emit_to("poop", "fx", payload);
        }
    }

    /// 发给舞台;舞台还没在听就记下,就绪后按序补发。只给"迟到了也成立"的事件用(累积式的裂纹)。
    /// 舞台是第一次用到时才建的,而建窗与握手是异步的:不记,裂纹舞台的第一次啄击必然丢
    fn stage_or_queue(&mut self, label: &'static str, event: &'static str, payload: serde_json::Value) {
        if self.p.ensure_stage(label) {
            self.send_pending();
            self.p.emit_to(label, event, payload);
            return;
        }
        if self.pending.len() >= PENDING_MAX {
            self.pending.remove(0);
        }
        self.pending.push(StageEvent { label, event, payload });
    }

    /// 每拍:哪个舞台就绪了,就把攒着发给它的事件按序发出去
    fn flush_pending(&mut self) {
        if self.pending.is_empty() || !self.input_active() { return; }
        // Only cracks use this queue. Poll the shared stage once per tick.
        if self.p.ensure_stage("crack") { self.send_pending(); }
    }

    fn send_pending(&mut self) {
        if std::mem::take(&mut self.crack_repaired) {
            self.p.emit_to("crack", "crack-clear", json!(null));
        }
        for e in self.pending.drain(..) {
            self.p.emit_to(e.label, e.event, e.payload);
        }
    }

    /// 发给主窗渲染器
    fn to_main(&mut self, event: &str, payload: serde_json::Value) {
        self.p.emit_to("main", event, payload);
    }

    /// 拉屎:找落点正下方最近的表面(窗口上沿 / 任务栏顶),交给舞台下落
    fn drop_poop(&mut self, at: Point) {
        let f = self.facts;
        let s = f.scale();
        let (x, y) = f.to_phys(at);
        let mut landing = f.work.bottom();
        let mut land_win = None;
        for (r, id) in self.p.surfaces(x) {
            // 表面在屎下方、且取最近的一条(顶左原点:越靠上 y 越小)
            if r.y > y + 6.0 * s && r.y < landing {
                landing = r.y;
                land_win = Some(id);
            }
        }
        // 220 逻辑点 / 秒(Mac 同款);近距也留 0.15 秒看得见下落。时长未按速度缩放:页面拿去自己除
        let fall = ((landing - y).max(0.0) / (220.0 * s)).max(0.15);
        if self.p.ensure_stage("poop") {
            let (id, sit_ms) = self.poop.land(self.last_now, x, landing, land_win, fall, self.settings.speed);
            self.p.emit_to(
                "poop",
                "poop-drop",
                json!({ "id": id, "x": x, "y": y, "landingY": landing, "fallSec": fall, "spd": self.settings.speed, "sitMs": sit_ms }),
            );
        }
    }

    fn apply_branch(&mut self, cmd: BranchCmd) {
        match cmd {
            BranchCmd::Keep => {}
            BranchCmd::Show { x, y } => {
                if !self.p.ensure_stage("poop") {
                    self.branch_sent = None;
                    return;   // 舞台还没起:下一拍再来(树枝一直在,总有发出去的时候)
                }
                // 位置与主题都没变就不发(树枝跟着鸟走,鸟不动它也不动)
                let theme = self.settings.theme.clone();
                let same = self.branch_sent.as_ref().map_or(false, |(p, t)| {
                    (p.x - x).abs() < 0.01 && (p.y - y).abs() < 0.01 && t == &theme
                });
                if same {
                    return;
                }
                self.branch_sent = Some((Point::new(x, y), theme.clone()));
                self.p.emit_to("poop", "branch", json!({ "show": true, "x": x, "y": y, "scale": self.facts.scale(), "theme": theme }));
            }
            BranchCmd::Hide => {
                if self.branch_sent.take().is_some() {
                    self.p.emit_to("poop", "branch", json!({ "show": false }));
                }
            }
        }
    }

    fn branch_hide(&mut self) {
        let cmd = self.branch.hide();
        self.apply_branch(cmd);
    }

    fn clear_egg(&mut self) {
        self.egg_at = None;
        self.p.emit_to("poop", "fx", json!({ "kind": "egg_clear" }));
    }

    fn visitor(&mut self, v: Visitor) {
        let f = self.facts;
        let spd = self.settings.speed;
        let area = [f.work.x, f.work.y, f.work.w, f.work.h];
        let center = f.to_phys(self.bird_point(Point::new(SIZE / 2.0, SIZE / 2.0)));
        match v {
            Visitor::Landed => self.p.memory("visit"),
            Visitor::Dismiss { token } => self.p.emit_to("poop", "visitor-dismiss", json!(token)),
            Visitor::Pass { token, name, theme } => {
                if !self.p.ensure_stage("poop") {
                    self.answer(Event::VisitorFailed { token });
                    return;
                }
                // 访客穿自己的皮肤(老板令);只认白名单主题,未知 / 恶意值回退本机
                let theme = theme.map_or_else(|| self.settings.theme.clone(), |t| kf_core::lan::visitor_theme(&t, &self.settings.theme));
                self.p.emit_to(
                    "poop",
                    "fx",
                    json!({ "kind": "visitor", "token": token, "x": center.0, "y": center.1, "dur": 0, "spd": spd, "tag": name, "theme": theme,
                        "scale": f.scale(), "area": area }),
                );
                // The stage confirms a visible landing. The core owns the timeout.
            }
            Visitor::EggWobble { at } => {
                let (x, y) = f.to_phys(at);
                self.egg_at = Some((x, y));
                self.fx(json!({ "kind": "egg", "x": x, "y": y, "dur": 2.6, "spd": spd, "scale": f.scale() }));
            }
            Visitor::ChildFlight { from } => {
                self.p.memory("hatch");
                let (ex, ey) = self.egg_at.take().unwrap_or_else(|| f.to_phys(from));
                self.fx(json!({ "kind": "child", "x": center.0, "y": center.1, "ex": ex, "ey": ey, "dur": 0, "spd": spd,
                    "scale": f.scale(), "area": area }));
            }
        }
    }

    fn cue(&mut self, cue: Cue) {
        match cue {
            Cue::Hatch | Cue::Return => {
                // 鸟又回来了:还没来得及执行的"藏窗口"作废
                self.timers.retain(|(_, t)| !matches!(t, Timer::HideMain));
                self.p.show_stage("poop", true);
                self.p.show_main(true);
                self.shadow_at = None;
                self.update_shadow(self.last_now);
            }
            Cue::Hidden => {
                self.cancel_visitors();
                // 窗口此刻已在屏外。先把最后一帧换成蛋,给合成器两帧时间,再藏
                self.to_main("pre-hide", json!(null));
                self.timers.retain(|(_, t)| !matches!(t, Timer::HideMain));
                self.timers.push((self.last_now + 60, Timer::HideMain));
            }
            Cue::Away => {
                self.cancel_visitors();
                self.p.show_main(false);
                self.shadow_sent = None;
                self.p.emit_to("poop", "shadow", json!({ "show": false }));
                self.branch_hide();
            }
            Cue::DndEnter => {
                self.cancel_visitors();
                self.timers.retain(|(_, t)| !matches!(t, Timer::HideMain));
                self.p.show_main(false);
                self.shadow_sent = None;
                self.p.emit_to("poop", "shadow", json!({ "show": false }));
                self.branch_hide();
                // 全屏看片时任何贴图都不能盖视频:舞台全撤,WebView2 也挂起(省电)
                self.p.show_stage("poop", false);
                self.p.show_stage("crack", false);
            }
            Cue::DndExit => {
                self.p.show_stage("poop", true);
                self.p.show_stage("crack", true);
                self.p.show_main(true);
                self.shadow_at = None;
                self.update_shadow(self.last_now);
            }
            // Windows 的逐帧动画由 WebView 按窗口可见性自己停 / 起;"睡着"状态另有事件如实相告
            Cue::ResumeFrames => {}
        }
        self.sync_click_through();
    }

    fn update_shadow(&mut self, now: i64) {
        if !self.brain.is_on_screen() || self.brain.is_dnd() {
            return;
        }
        if let Some(at) = self.shadow_at {
            if now - at < 50 {
                return;
            }
        }
        self.shadow_at = Some(now);
        let s = geom::shadow(&self.facts);
        // 主题变了载荷就变了(阴影贴图跟主题走):缓存作废,重发一次
        if self.shadow_sent.is_some() && self.shadow_theme.as_deref() != Some(self.settings.theme.as_str()) {
            self.shadow_sent = None;
        }
        // 没变就不发:鸟闲着的时候舞台一个事件都收不到
        if let Some(last) = self.shadow_sent {
            let same = (last.x - s.x).abs() < 0.01 && (last.y - s.y).abs() < 0.01 && (last.w - s.w).abs() < 0.01
                && (last.h - s.h).abs() < 0.01 && (last.opacity - s.opacity).abs() < 0.001;
            if same {
                return;
            }
        }
        // 舞台还没在听(启动时它是异步建的):这时发出去会丢,不能记进缓存;之后每一拍重来,就绪了才发
        if !self.p.ensure_stage("poop") {
            return;
        }
        self.shadow_sent = Some(s);
        self.shadow_theme = Some(self.settings.theme.clone());
        let theme = self.settings.theme.clone();
        self.p.emit_to(
            "poop",
            "shadow",
            json!({ "show": true, "x": s.x, "y": s.y, "scale": self.facts.scale(), "w": s.w, "h": s.h, "opacity": s.opacity, "theme": theme }),
        );
    }

    fn update_branch(&mut self, now: i64) {
        let b = &self.brain;
        let cmd = self.branch.tick(
            now,
            b.is_resting(),
            b.on_window(),
            b.is_dragging(),
            b.is_on_screen() && !b.is_dnd(),
            &self.facts,
        );
        self.apply_branch(cmd);
    }

    fn sync_sleeping(&mut self) {
        let on = self.brain.is_user_sleeping();
        if self.sleeping_emitted != Some(on) {
            self.sleeping_emitted = Some(on);
            self.to_main("sleeping", json!(on));
        }
    }

    /// 鸟窗停下来 1 秒后记住位置(移动中不写盘)
    fn save_pos_maybe(&mut self, now: i64) {
        if let Some(at) = self.pos_dirty {
            let settled = self.moving.is_none() && !self.brain.is_moving() && !self.input.dragging();
            if settled && self.brain.is_on_screen() && now - at >= 1000 {
                self.pos_dirty = None;
                let (x, y) = self.facts.origin;
                self.p.save_pos(x.round() as i64, y.round() as i64);
            }
        }
    }

    fn push_growth_line(&mut self) {
        let title = kf_core::growth::menu_title(self.growth.intimacy, self.growth.hatch_count, self.settings.zh);
        self.p.tray_line(TrayLine::Growth, Some(title));
    }
}

/// 屎监测器要一点随机(坐多久);种子取自脑的,进程私有
fn brain_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 ^ d.as_secs() << 20).unwrap_or(7)
}

fn growth_state(g: &prefs::Growth) -> GrowthState {
    GrowthState::new(g.intimacy, g.hatch_count, g.last_feed_ms, g.last_pet_ms, g.day, g.day_gain)
}

// ───────── 排障追踪用的简短描述(与 Mac 执行器同一套词,两端的日志可以对着看)─────────

fn pt(p: Point) -> String {
    format!("({},{})", p.x as i64, p.y as i64)
}

pub fn cmd_trace(c: &Command) -> String {
    match c {
        Command::Move(m) => {
            format!("move {} {}→{} {}ms", if m.path == kf_core::brain::Path::Flight { "fly" } else { "line" }, pt(m.from), pt(m.to), m.dur_ms)
        }
        Command::Teleport(p) => format!("teleport {}", pt(*p)),
        Command::CancelMove => "cancelMove".into(),
        Command::Anim(a) => format!("anim {}", a.name()),
        Command::Face(r) => format!("face {}", if *r { "right" } else { "left" }),
        Command::Sound => "sound".into(),
        Command::StopSounds => "stopSounds".into(),
        Command::Mute(on) => format!("mute {on}"),
        Command::Effect(e) => match e {
            Effect::Splash { at } => format!("fx splash {}", pt(*at)),
            Effect::Droplets => "fx droplets".into(),
            Effect::Rain => "fx rain".into(),
            Effect::Snow => "fx snow".into(),
            Effect::Sun { at, dur_ms } => format!("fx sun {} {dur_ms}ms", pt(*at)),
            Effect::Notes { offset } => format!("fx notes {}", pt(*offset)),
            Effect::Mood { mood, offset } => {
                format!("fx mood {} {}", if *mood == Mood::Snowflake { "snowflake" } else { "anger" }, pt(*offset))
            }
            Effect::Zzz { offset } => format!("fx zzz {}", pt(*offset)),
            Effect::ZzzClear => "fx zzzClear".into(),
        },
        Command::DropPoop { at } => format!("poop {}", pt(*at)),
        Command::PeckCrack { at } => format!("crack {}", pt(*at)),
        Command::BranchShow { feet } => format!("branch {}", pt(*feet)),
        Command::TrackWindow { id } => format!("track {}", id.map(|i| i.to_string()).unwrap_or_else(|| "none".into())),
        Command::QueryPerch { token } => format!("query perch #{token}"),
        Command::QueryOcclusion { token, at } => format!("query occlusion #{token} {}", pt(*at)),
        Command::Cue(c) => format!("cue {c:?}"),
        Command::Growth(g) => format!("growth {}/100 ×{}", g.intimacy, g.hatch_count),
        Command::LanSendPeep => "lan peep".into(),
        Command::Visitor(v) => match v {
            Visitor::Landed => "visitor landed".into(),
            Visitor::Dismiss { token } => format!("visitor dismiss {token}"),
            Visitor::Pass { name, .. } => format!("visitor tag={}", name.as_deref().unwrap_or("none")),
            Visitor::EggWobble { at } => format!("visitor egg {}", pt(*at)),
            Visitor::ChildFlight { from } => format!("visitor child {}", pt(*from)),
        },
        Command::Toast(t) => match t {
            Toast::Visit(n) => format!("toast visit {n}"),
            Toast::FishGift(n) => format!("toast fish {n}"),
        },
        Command::Log(s) => format!("log {}", s.to_string_lossy()),
    }
}

pub fn ev_trace(e: &Event) -> String {
    match e {
        Event::Launch { saved } => format!("launch saved={}", saved.map(pt).unwrap_or_else(|| "nil".into())),
        Event::Click => "click".into(),
        Event::DragBegin => "dragBegin".into(),
        Event::DragMove { origin } => format!("dragMove {}", pt(*origin)),
        Event::DragEnd { origin, snap_win, airborne, .. } => {
            format!("dragEnd {} win={} airborne={}", pt(*origin), snap_win.map(|i| i.to_string()).unwrap_or_else(|| "none".into()), airborne)
        }
        Event::Menu(a) => format!("menu {a:?}"),
        Event::Dev(a) => format!("dev {a:?}"),
        Event::PerchFound { token, perch } => {
            format!("perchFound #{token} {}", perch.map(|p| format!("win {}", p.id)).unwrap_or_else(|| "none".into()))
        }
        Event::Occlusion { token, front } => {
            format!("occlusion #{token} front={}", front.map(|i| i.to_string()).unwrap_or_else(|| "desktop".into()))
        }
        Event::VisitorSettled { token, tagged } => format!("visitorSettled tagged={tagged} token={token}"),
        Event::VisitorFailed { token } => format!("visitorFailed token={token}"),
        Event::Weather(w) => format!("weather {}", w.as_ref().map(|w| w.main.as_str()).unwrap_or("nil")),
        Event::UserAway { system_sleep } => format!("userAway systemSleep={system_sleep}"),
        Event::UserBack => "userBack".into(),
        Event::Dnd { on, active } => format!("dnd on={on} active={active}"),
        Event::ScreenChanged => "screenChanged".into(),
        Event::LanPeep => "lanPeep".into(),
        Event::LanVisit { name, theme } => format!("lanVisit name={name} theme={}", if theme.is_empty() { "local" } else { "guest" }),
        Event::LanFish { name } => format!("lanFish {name}"),
        Event::LanDepart => "lanDepart".into(),
        Event::ForceIdle => "forceIdle".into(),
    }
}
