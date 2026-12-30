//! 脑 → 壳:命令与事件。
//!
//! 命令是脑对壳说的话("飞到这、叫一声、把窗口藏起来"),壳只管执行;
//! 事件是壳对脑说的话("被点了一下、窗口没了、邻居来串门"),脑据此推进状态。

use std::ffi::CStr;

use crate::growth::GrowthState;
use crate::weather::WeatherKind;

use super::types::{Anim, MoveSpec, Point, Rect};

// ───────────────────────── 命令 ─────────────────────────

/// 头顶符号(状态符号化纪律:一眼可读是哪种状态)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    /// 寒颤
    Snowflake,
    /// 炸毛
    Anger,
}

/// 特效。`at` 是屏内绝对坐标;`offset` 是相对鸟窗**左上角**的偏移(跟着鸟走)——
/// 锚点算在核心里,两端不会再各写一个常数而对不上。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// 俯冲入水的水花
    Splash { at: Point },
    /// 抖水的水珠
    Droplets,
    /// 躲雨的雨幕(锚在鸟身上方)
    Rain,
    /// 下雪的雪幕(锚在鸟身上方)
    Snow,
    Sun { at: Point, dur_ms: i64 },
    /// 鸣唱的音符
    Notes { offset: Point },
    /// 头顶飘符号;`offset` 是符号中心相对鸟窗左上角的偏移
    Mood { mood: Mood, offset: Point },
    /// 一颗 zzz 气泡;`offset` 是它相对鸟窗左上角的偏移(随朝向换边)
    Zzz { offset: Point },
    /// 收掉飘着的 zzz(醒来即收,不留"睁眼 + ZZZ")
    ZzzClear,
}

/// 成套的舞台指令。涉及多个平台窗口的顺序动作,由各壳按自己的窗口体系实现
/// (做法写在各壳的执行器里,两端逐条对应)。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cue {
    /// 破壳而出:显示鸟窗与阴影,恢复帧动画 / 树枝 / 屎的定时器
    Hatch,
    /// 串门回家:鸟已被放到屏幕边缘,显示出来(不抢焦点)并刷新阴影
    Return,
    /// 隐藏完成(死掉掉出屏幕的落底):撤鸟窗与阴影,贴图切回 egg,停定时器
    Hidden,
    /// 串门离家:撤鸟窗与阴影,停定时器(贴图不变)
    Away,
    /// 勿扰进入:鸟与全部贴图撤场,停定时器
    DndEnter,
    /// 勿扰退出:裂纹 → 屎 → 鸟依次回场,恢复定时器
    DndExit,
    /// 只恢复鸟窗的逐帧动画(解锁后;锁屏路径停过它)
    ResumeFrames,
}

/// 访客演出(由壳的访客服务播放;脑不参与细节)
#[derive(Clone, Debug, PartialEq)]
pub enum Visitor {
    /// 访客飞过 / 邻居来串门。带 `name` 即邻居串门(带名牌、穿对方皮肤),停稳后壳回报
    /// [`Event::VisitorSettled`]。`theme` 为空串表示用本机皮肤。
    Pass { token: u32, name: Option<String>, theme: Option<String> },
    /// 只收走这场访客，不清除水池、跟班或孵化中的蛋。
    Dismiss { token: u32 },
    /// 只记录一次有效的 LAN 落地，场景预览不计入日记。
    Landed,
    /// 蛋从屁股后面落下并摇摆
    EggWobble { at: Point },
    /// 小鸟从蛋的位置破壳绕飞告别
    ChildFlight { from: Point },
}

/// 鸟旁的气泡通知(文案由壳按界面语言生成)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Toast {
    /// 邻居来串门了
    Visit(String),
    /// 收到邻居送的鱼
    FishGift(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// 开始一次移动(自动取代进行中的移动;壳按帧调 [`super::types::path_point`] 插值)
    Move(MoveSpec),
    /// 不动画,直接把鸟窗放到某个位置(吸附、钳制、瞬移)
    Teleport(Point),
    /// 停掉进行中的移动
    CancelMove,
    /// 切换贴图序列
    Anim(Anim),
    /// 朝向:true = 朝右
    Face(bool),
    /// 叫一声(是否静音、系统是否在放音,由壳判断)
    Sound,
    /// 停掉正在播的叫声(锁屏 / 勿扰)
    StopSounds,
    /// 睡眠 / 勿扰期间禁声
    Mute(bool),
    Effect(Effect),
    DropPoop { at: Point },
    /// 啄裂屏幕(裂纹以这点为中心放射)
    PeckCrack { at: Point },
    /// 在脚的落点提前显树枝(鸟要落树枝,树枝先到)
    BranchShow { feet: Point },
    /// 开始 / 停止跟踪某个窗口:跟踪期间壳在 [`super::types::World::perched_rect`] 里持续报告它的矩形
    TrackWindow { id: Option<u64> },
    /// 请壳找"最前面那个普通窗口的上沿",结果用 [`Event::PerchFound`] 回答
    QueryPerch { token: u32 },
    /// 请壳查"脚这点上最前面的窗口是谁",结果用 [`Event::Occlusion`] 回答
    QueryOcclusion { token: u32, at: Point },
    Cue(Cue),
    /// 成长状态变了(加分、冷却占位、孵化结算、跨天)——壳负责持久化与刷新菜单
    Growth(GrowthState),
    /// 向邻居广播一声叫(对唱;壳自己判断局域网是否开着)
    LanSendPeep,
    Visitor(Visitor),
    Toast(Toast),
    /// 排障日志(诊断时对账用;壳转给自己的日志系统)。
    ///
    /// 是 C 字符串而不是 `&'static str`:壳那边拿到的是裸指针、按 NUL 取长——Rust 的 `&str` 字面量
    /// 没有 NUL,挨着存在只读段里,按 C 串读会一路读进相邻的下一条日志。用 [`CStr`] 让类型系统保证结尾。
    Log(&'static CStr),
}

// ───────────────────────── 事件 ─────────────────────────

/// 菜单 / 托盘上的动作
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    CallOver,
    Fish,
    /// 用户主动唱(不联动邻居)
    Sing,
    Feed,
    Perch,
    Peck,
    ToggleVisibility,
    /// 捕鱼翻车。7 保留，旧的未知菜单码仍然忽略。
    Miss = 8,
    /// One-shot scenes. They never change weather, time, or pairing.
    SceneSun = 9,
    SceneRain = 10,
    SceneShake = 11,
    SceneSnow = 12,
    SceneForage = 13,
    ScenePuff = 14,
    SceneSleep = 15,
    SceneVisitor = 16,
    ScenePoop = 17,

}

/// 开发测试菜单的演出触发(绕过随机概率;生产构建无入口)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevAction {
    Visitor,
    Visit,
    Hatch,
    Forage,
    Hide,
    /// 抖水(雨停出关的那段演出)
    Shake,
    Shiver,
    Puff,
    Sleep,
    Sun,
    Poop,
    Fish,
    Feed,
}

/// 壳对"最前面普通窗口"的描述:`rect` 是窗口当前矩形(本地 y 向下坐标)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerchInfo {
    pub id: u64,
    pub rect: Rect,
}

/// 天气快照(天气服务每次刷新发一次;`None` = 无天气:未开启或查询失败静默降级)
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherNow {
    pub main: WeatherKind,
    pub hot: bool,
    pub cold: bool,
    /// 生效中的预警(和风源专属),用 ID 的哈希表示——脑只拿它判断"首现 / 全部解除"
    pub alert_ids: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// 启动。`saved` 是上次记住的位置(壳从持久化里读出来;没有就 None,脑会放到右下角)
    Launch { saved: Option<Point> },
    /// 被点了一下
    Click,
    DragBegin,
    /// 拖拽中窗口被用户挪动(壳按帧报告)
    DragMove { origin: Point },
    /// 拖拽松手。`snap_y` 是离脚最近的可踩表面(窗口上沿或 Dock 顶)的 y,
    /// `snap_win` 是那个窗口(没有 = 地面);`snap_rect` 是它的矩形;`airborne` = 松手处是否悬空。
    /// 这几项都是松手那一刻壳现场查的,脑不自己查窗口。
    DragEnd {
        origin: Point,
        snap_y: f64,
        snap_win: Option<u64>,
        snap_rect: Option<Rect>,
        airborne: bool,
    },
    Menu(MenuAction),
    Dev(DevAction),
    /// 对 [`Command::QueryPerch`] 的回答(`perch` = None 表示没有合适的窗口)
    PerchFound { token: u32, perch: Option<PerchInfo> },
    /// 对 [`Command::QueryOcclusion`] 的回答(`front` = 那点上最前面的窗口;没有 = 桌面)
    Occlusion { token: u32, front: Option<u64> },
    /// 访客停稳了。`tagged` = 这是来串门的邻居(本鸟应答一声)而不是路过的访客
    VisitorSettled { token: u32, tagged: bool },
    /// 舞台启动失败，立刻解除等候，不模拟落地。
    VisitorFailed { token: u32 },
    Weather(Option<WeatherNow>),
    /// 用户离开(锁屏 / 系统睡眠)
    UserAway { system_sleep: bool },
    /// 用户回来(解锁 / 唤醒)
    UserBack,
    /// 全屏应用出现(`true`)/ 消失。`active` 为假时只清标志不恢复(鸟本来就没显示)
    Dnd { on: bool, active: bool },
    /// 屏幕布局变了(拔掉外接屏、分辨率变化):把鸟钳回可见区
    ScreenChanged,
    /// 邻居叫了一声(本鸟应答)
    LanPeep,
    /// 邻居来串门(已配对 + 冷却已过才会走到这)
    LanVisit { name: String, theme: String },
    /// 收到邻居送的鱼
    LanFish { name: String },
    /// 本鸟去邻居家串门:飞出屏幕,数秒后回来
    LanDepart,
    /// 熔断恢复(看门狗)
    ForceIdle,
}
