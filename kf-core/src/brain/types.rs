//! 脑与壳之间的基础数据类型。
//!
//! 坐标约定(全核心统一):**y 向下、原点在鸟所在屏的左上角、单位是逻辑点**。
//! `Point` 表示鸟窗时指它的**左上角**;`Rect` 的 (x, y) 也是左上角。
//! Mac 壳负责与 NS 坐标(y 向上、原点在主屏左下)互转,Windows 壳负责逻辑点 ↔ 物理像素。

/// 鸟窗边长(逻辑点)
pub const SIZE: f64 = 160.0;
/// 脚到鸟窗**底边**的距离(Behavior / Branch / PetView 共用的单一事实源;视觉校准为 26)
pub const FEET_OFFSET: f64 = 26.0;
/// 脚到鸟窗**顶边**的距离(y 向下坐标里脚的位置 = 顶 + 这个值)
pub const FEET_FROM_TOP: f64 = SIZE - FEET_OFFSET;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const ZERO: Point = Point { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    pub fn lerp(a: Point, b: Point, t: f64) -> Point {
        Point { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn mid_x(&self) -> f64 {
        self.x + self.w / 2.0
    }

    pub fn mid_y(&self) -> f64 {
        self.y + self.h / 2.0
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }
}

/// 鸟所在的屏:全屏尺寸 + 工作区(扣掉菜单栏和 Dock)。本地 y 向下坐标。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub w: f64,
    pub h: f64,
    pub visible: Rect,
}

impl Screen {
    /// 工作区底边 = Dock 顶(脚能踩到的最低处)
    pub fn ground(&self) -> f64 {
        self.visible.y + self.visible.h
    }

    /// 鸟窗原点 x 的可放范围(工作区比鸟还窄时两者会倒挂,由 `clamp_val` 兜底)
    pub fn min_x(&self) -> f64 {
        self.visible.x
    }

    pub fn max_x(&self) -> f64 {
        self.visible.x + self.visible.w - SIZE
    }

    pub fn is_usable(&self) -> bool {
        self.w.is_finite() && self.h.is_finite() && self.w > 0.0 && self.h > 0.0
    }
}

impl Default for Screen {
    fn default() -> Screen {
        Screen { w: 0.0, h: 0.0, visible: Rect::default() }
    }
}

/// 把 `v` 限制在 `[lo, hi]`;`lo > hi` 或非有限值时返回 `lo`(不 panic)。
pub fn clamp_val(v: f64, lo: f64, hi: f64) -> f64 {
    if !v.is_finite() || !lo.is_finite() {
        return 0.0;
    }
    if !hi.is_finite() || hi <= lo {
        return lo;
    }
    v.max(lo).min(hi)
}

/// 贴图序列(`sprites.json` 里的状态名)。**声明顺序即 C ABI 的编码**,新增只能追加。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Anim {
    Idle,
    Walk,
    Fly,
    Hover,
    Dive,
    FlyFish,
    Eat,
    Sing,
    Watch,
    Sun,
    Sleep,
    Happy,
    Egg,
    Dead,
    Poop,
    Peck,
    Hide,
    Shake,
    Puff,
    Shiver,
    Forage,
    Miss,
}

pub const ANIM_COUNT: i32 = 22;

impl Anim {
    pub fn name(self) -> &'static str {
        match self {
            Anim::Idle => "idle",
            Anim::Walk => "walk",
            Anim::Fly => "fly",
            Anim::Hover => "hover",
            Anim::Dive => "dive",
            Anim::FlyFish => "fly_fish",
            Anim::Eat => "eat",
            Anim::Sing => "sing",
            Anim::Watch => "watch",
            Anim::Sun => "sun",
            Anim::Sleep => "sleep",
            Anim::Happy => "happy",
            Anim::Egg => "egg",
            Anim::Dead => "dead",
            Anim::Poop => "poop",
            Anim::Peck => "peck",
            Anim::Hide => "hide",
            Anim::Shake => "shake",
            Anim::Puff => "puff",
            Anim::Shiver => "shiver",
            Anim::Forage => "forage",
            Anim::Miss => "miss",
        }
    }

    pub fn code(self) -> i32 {
        self as i32
    }

    pub fn from_code(code: i32) -> Option<Anim> {
        Some(match code {
            0 => Anim::Idle,
            1 => Anim::Walk,
            2 => Anim::Fly,
            3 => Anim::Hover,
            4 => Anim::Dive,
            5 => Anim::FlyFish,
            6 => Anim::Eat,
            7 => Anim::Sing,
            8 => Anim::Watch,
            9 => Anim::Sun,
            10 => Anim::Sleep,
            11 => Anim::Happy,
            12 => Anim::Egg,
            13 => Anim::Dead,
            14 => Anim::Poop,
            15 => Anim::Peck,
            16 => Anim::Hide,
            17 => Anim::Shake,
            18 => Anim::Puff,
            19 => Anim::Shiver,
            20 => Anim::Forage,
            21 => Anim::Miss,
            _ => return None,
        })
    }

    /// 原地静止的动作(树枝显隐的判据之一;`busy` 不参与:停窗上唱歌也是 resting)
    pub fn is_resting(self) -> bool {
        matches!(
            self,
            Anim::Idle
                | Anim::Eat
                | Anim::Sing
                | Anim::Watch
                | Anim::Sun
                | Anim::Sleep
                | Anim::Happy
                | Anim::Poop
                | Anim::Peck
                | Anim::Hide
                | Anim::Shake
                | Anim::Puff
                | Anim::Shiver
                | Anim::Forage
                | Anim::Miss
        )
    }
}

/// 移动轨迹。`Linear` 是匀速直线，`Flight` 包含蹬腿、腾空、拍翅和收脚。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Linear,
    Flight,
}

/// 一次移动:从 `from` 到 `to`,`dur_ms` 毫秒(**已按动画速度缩放**)。
///
/// 壳按帧调 [`path_point`] 插值并移动窗口;脑自己在逻辑里也用同一个函数,
/// 所以"脑以为鸟在哪"与"鸟实际在哪"永远一致(模拟器同样如此)。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveSpec {
    pub from: Point,
    pub to: Point,
    pub dur_ms: i64,
    pub path: Path,
}

/// 进度 `t` ∈ [0, 1] 对应的位置。`t` ≥ 1 时精确返回终点。
pub fn path_point(spec: &MoveSpec, t: f64) -> Point {
    if !t.is_finite() || t <= 0.0 {
        return spec.from;
    }
    if t >= 1.0 {
        return spec.to;
    }
    match spec.path {
        Path::Linear => Point::lerp(spec.from, spec.to, t),
        Path::Flight => {
            let s = spec.from;
            let e = spec.to;
            // 起步前两帧压腿，不滑脚。收脚时水平速度趋于零，避免突然撞停。
            let u = ((t - 0.075) / 0.925).max(0.0);
            let q = u * u * (3.0 - 2.0 * u);
            let p = Point::lerp(s, e, q);
            // 两端都贴近地面时仍要腾空（尤其是衔鱼返回）。幅度随净空、跨度
            // 收缩，横坐标始终单调，起止点没有残留上下抖动。
            let lift = (4.0 * q * (1.0 - q)).powi(2);
            let arc = (36.0 + (s.x - e.x).abs() * 0.10).min(98.0);
            let room = p.y.max(0.0) * 0.46;
            let beat = (u * std::f64::consts::PI * 5.0).sin() * 4.0;
            Point { x: p.x, y: p.y - lift * room.min(arc + beat) }
        }
    }
}

/// 用户设置里脑关心的部分(壳每次 tick 喂;持久化是壳的事)。
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// 活跃度 0–1
    pub activity: f64,
    /// 动画速度 0.5–1.5(越大动作越快)
    pub speed: f64,
    /// 啄屏开关(关掉后不再自发啄裂屏幕)
    pub peck_screen: bool,
    /// 局域网小鸟开着
    pub lan_enabled: bool,
    /// 参与对唱
    pub lan_duet: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { activity: 0.5, speed: 1.0, peck_screen: true, lan_enabled: false, lan_duet: true }
    }
}

impl Settings {
    /// 活跃度(钳到 0–1,NaN 按 0.5)
    pub fn activity_clamped(&self) -> f64 {
        if self.activity.is_nan() {
            0.5
        } else {
            clamp_val(self.activity, 0.0, 1.0)
        }
    }

    /// 动画速度(非有限或 ≤ 0 一律按 1)
    pub fn speed_safe(&self) -> f64 {
        if self.speed.is_finite() && self.speed > 0.0 {
            self.speed
        } else {
            1.0
        }
    }
}

/// 平台事实快照:壳每次 tick / 发事件时提供,脑只读不查系统。
#[derive(Clone, Debug, PartialEq)]
pub struct World {
    pub screen: Screen,
    /// 鸟窗当前左上角(壳报告的真实位置)
    pub origin: Point,
    /// 鼠标位置
    pub cursor: Point,
    /// 本地小时 0–23(昼夜节律)
    pub hour: u8,
    /// 本地日期序号(自 1970-01-01 起的天数,按本地时区算)——成长系统的"每日上限"按它跨天
    pub today: i64,
    /// 持久化的冷却使用 Unix 毫秒。动画时钟在睡眠时暂停，不能跨进程比较。
    pub unix_ms: i64,
    pub settings: Settings,
    /// 正在跟踪的窗口的当前矩形(见 `Command::TrackWindow`);`None` = 没在跟踪,或窗口没了
    pub perched_rect: Option<Rect>,
}

impl Default for World {
    fn default() -> World {
        World {
            screen: Screen::default(),
            origin: Point::ZERO,
            cursor: Point::ZERO,
            hour: 12,
            today: 0,
            unix_ms: 0,
            settings: Settings::default(),
            perched_rect: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anim_codes_round_trip_in_declaration_order() {
        let all = [
            Anim::Idle, Anim::Walk, Anim::Fly, Anim::Hover, Anim::Dive, Anim::FlyFish, Anim::Eat,
            Anim::Sing, Anim::Watch, Anim::Sun, Anim::Sleep, Anim::Happy, Anim::Egg, Anim::Dead,
            Anim::Poop, Anim::Peck, Anim::Hide, Anim::Shake, Anim::Puff, Anim::Shiver, Anim::Forage,
            Anim::Miss,
        ];
        assert_eq!(all.len() as i32, ANIM_COUNT);
        for (i, a) in all.iter().enumerate() {
            assert_eq!(a.code(), i as i32);
            assert_eq!(Anim::from_code(i as i32), Some(*a));
        }
        assert_eq!(Anim::from_code(-1), None);
        assert_eq!(Anim::from_code(ANIM_COUNT), None);
        assert_eq!(Anim::FlyFish.name(), "fly_fish");
        assert_eq!(Anim::Miss.name(), "miss");
        assert!(Anim::Watch.is_resting());
        assert!(!Anim::Fly.is_resting());
    }

    #[test]
    fn paths_start_and_end_exactly() {
        let spec = MoveSpec { from: Point::new(10.0, 400.0), to: Point::new(500.0, 30.0), dur_ms: 1000, path: Path::Flight };
        assert_eq!(path_point(&spec, 0.0), spec.from);
        assert_eq!(path_point(&spec, 1.0), spec.to);
        assert_eq!(path_point(&spec, 7.0), spec.to);
        assert_eq!(path_point(&spec, f64::NAN), spec.from);
        let mid = path_point(&spec, 0.5);
        assert!(mid.x > 200.0 && mid.x < 320.0, "{mid:?}");
        // 直线的中点就是算术中点
        let lin = MoveSpec { path: Path::Linear, ..spec };
        assert_eq!(path_point(&lin, 0.5), Point::new(255.0, 215.0));
    }

    #[test]
    fn clamp_val_guards_inverted_ranges() {
        assert_eq!(clamp_val(5.0, 0.0, 10.0), 5.0);
        assert_eq!(clamp_val(-1.0, 0.0, 10.0), 0.0);
        assert_eq!(clamp_val(11.0, 0.0, 10.0), 10.0);
        assert_eq!(clamp_val(3.0, 8.0, 2.0), 8.0);
        assert_eq!(clamp_val(f64::NAN, 1.0, 2.0), 0.0);
    }
}
