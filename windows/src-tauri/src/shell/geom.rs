//! 壳的几何:物理像素(Windows 的屏幕 / 窗口坐标)↔ 脑的本地逻辑点,以及阴影、树枝两条纯规则。
//!
//! 脑的坐标约定是"y 向下、原点在鸟所在屏左上角、逻辑点";Windows 这边系统给的、窗口移动要的全是物理像素。
//! 两套坐标的换算只在这个文件里做(乘除缩放、加显示器原点),别处不要再手算。

use kf_core::brain::{Point, Rect, Screen};

/// 鸟窗边长(逻辑点)
pub const SIZE: f64 = 160.0;
/// 脚到鸟窗顶边的距离(逻辑点;与 kf-core 的 `FEET_FROM_TOP` 同值,这里给几何算式用)
pub const FEET_FROM_TOP: f64 = 134.0;

/// 物理像素矩形(屏幕坐标,左上原点)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl PRect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> PRect {
        PRect { x, y, w, h }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn usable(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
            && self.w > 0.0 && self.h > 0.0
    }
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// 平台事实快照:壳每拍从系统取一次,脑的 `World` 由它翻出来
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facts {
    /// 鸟所在显示器的整屏
    pub monitor: PRect,
    /// 工作区(扣掉任务栏)
    pub work: PRect,
    /// 鸟窗左上角(物理)
    pub origin: (f64, f64),
    /// 缩放:1 逻辑点 = scale 物理像素
    pub scale: f64,
    /// 全局光标(物理)
    pub cursor: (f64, f64),
}

/// 缩放防御:非有限或 ≤ 0 一律按 1(系统 DPI 查询失败时不能让除法传染 NaN)
pub fn scale_safe(s: f64) -> f64 {
    if s.is_finite() && s > 0.0 {
        s
    } else {
        1.0
    }
}

impl Facts {
    pub fn scale(&self) -> f64 {
        scale_safe(self.scale)
    }

    /// 脑眼中的屏:整屏尺寸 + 工作区(相对整屏左上角,逻辑点)
    pub fn screen(&self) -> Screen {
        let s = self.scale();
        Screen {
            w: self.monitor.w / s,
            h: self.monitor.h / s,
            visible: Rect {
                x: (self.work.x - self.monitor.x) / s,
                y: (self.work.y - self.monitor.y) / s,
                w: self.work.w / s,
                h: self.work.h / s,
            },
        }
    }

    /// 物理点 → 本地逻辑点
    pub fn to_local(&self, p: (f64, f64)) -> Point {
        let s = self.scale();
        Point::new((p.0 - self.monitor.x) / s, (p.1 - self.monitor.y) / s)
    }

    /// 本地逻辑点 → 物理点
    pub fn to_phys(&self, p: Point) -> (f64, f64) {
        let s = self.scale();
        (self.monitor.x + p.x * s, self.monitor.y + p.y * s)
    }

    /// 鸟窗左上角的本地坐标
    pub fn origin_local(&self) -> Point {
        self.to_local(self.origin)
    }

    /// 物理矩形 → 本地逻辑矩形
    pub fn rect_local(&self, r: PRect) -> Rect {
        let a = self.to_local((r.x, r.y));
        let s = self.scale();
        Rect { x: a.x, y: a.y, w: r.w / s, h: r.h / s }
    }

    /// 把鸟窗左上角放到本地点时,窗口该用的物理原点(取整到像素)
    pub fn window_origin(&self, top_left: Point) -> (i32, i32) {
        let (x, y) = self.to_phys(top_left);
        (x.round() as i32, y.round() as i32)
    }
}

// ───────── 阴影(Mac ShadowController.tick 同款公式,逻辑量)─────────

/// 一次阴影更新。`x` / `y` 是舞台要的物理像素(阴影中心 / 地面),`w` / `h` / `opacity` 是逻辑量
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub opacity: f64,
}

/// 地面阴影:锚在任务栏上沿、鸟正下方;飞得越高越大越淡
pub fn shadow(f: &Facts) -> Shadow {
    let scr = f.screen();
    let o = f.origin_local();
    // 地面 = 工作区底边往上 4 点(Mac: visibleFrame.minY + 4)
    let ground = scr.ground() - 4.0;
    let height = (ground - (o.y + SIZE / 2.0)).max(0.0);
    // 热插拔期间工作区可能暂时为空或极窄。两侧各留 40 点放不下时取中点。
    let sx = if scr.visible.w > 80.0 {
        (o.x + SIZE / 2.0).clamp(scr.visible.x + 40.0, scr.visible.x + scr.visible.w - 40.0)
    } else {
        scr.visible.x + scr.visible.w.max(0.0) / 2.0
    };
    let (px, py) = f.to_phys(Point::new(sx, ground));
    Shadow {
        x: px,
        y: py,
        w: 150.0 + (height * 0.12).min(70.0),
        h: 40.0 + (height * 0.02).min(16.0),
        opacity: (0.85 * (1.0 - height / 700.0).max(0.0)).max(0.16),
    }
}

// ───────── 树枝(Mac BranchController.tick 同款规则)─────────

/// 树枝该怎么做
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BranchCmd {
    /// 维持现状
    Keep,
    /// 在这对脚点(物理)显示树枝
    Show { x: f64, y: f64 },
    Hide,
}

/// 树枝显隐的跟踪器。两条路:
/// - **预显**:脑在发"飞往某处"的移动前说一声,树枝先到落点,鸟到了无缝接管(5 秒没到收掉);
/// - **常规**:鸟歇着(原地动作)、没停在窗口上、脚离地面足够远 → 出枝,连续满足 0.3 秒才显示;
///   拖拽中、隐藏中、停在窗口上、贴地面 → 收。
///
/// 只看鸟的停靠状态,**不实时探测脚下方有没有窗口**——窗口经过鸟脚下时树枝会跟着闪烁(历史上修过三次)。
#[derive(Debug, Default)]
pub struct BranchTracker {
    shown: bool,
    /// 连续满足显示条件的起点(毫秒)
    eligible_since: Option<i64>,
    /// 预显的落点与到期时刻
    preview: Option<(Point, i64)>,
}

impl BranchTracker {
    #[cfg(test)]
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// 脑发了 `BranchShow`:树枝先到落点(`feet` 是本地逻辑点)
    pub fn preview(&mut self, feet: Point, f: &Facts, now: i64) -> BranchCmd {
        self.preview = Some((feet, now + 5000));
        let (px, py) = f.to_phys(feet);
        self.show_at(Point::new(px, py))
    }

    /// 强制收掉(隐藏 / 勿扰 / 睡眠;此时 tick 不跑,不会自己收)
    pub fn hide(&mut self) -> BranchCmd {
        self.preview = None;
        self.eligible_since = None;
        if self.shown {
            self.shown = false;
            BranchCmd::Hide
        } else {
            BranchCmd::Keep
        }
    }

    fn show_at(&mut self, feet: Point) -> BranchCmd {
        self.shown = true;
        BranchCmd::Show { x: feet.x, y: feet.y }
    }

    fn position(&mut self, feet: Point) -> BranchCmd {
        self.show_at(feet)
    }

    fn hide_if_shown(&mut self) -> BranchCmd {
        if self.shown {
            self.shown = false;
            BranchCmd::Hide
        } else {
            BranchCmd::Keep
        }
    }

    /// 每拍调一次。`feet_phys` 是按当前鸟位置算出的脚点(物理),`preview_phys` 把预显落点翻到物理。
    pub fn tick(
        &mut self,
        now: i64,
        resting: bool,
        on_window: bool,
        dragging: bool,
        visible: bool,
        f: &Facts,
    ) -> BranchCmd {
        // 预显模式:树枝固定在目的地,直到鸟到了或超时
        if let Some((p, until)) = self.preview {
            if now > until {
                self.preview = None;
                return self.hide_if_shown();
            }
            let (px, py) = f.to_phys(p);
            // 到了:鸟歇下来、且脚的横坐标离落点 40 点以内
            let o = f.origin_local();
            let arrived = resting && (o.x + SIZE / 2.0 - p.x).abs() < 40.0;
            if arrived {
                self.preview = None;
                self.eligible_since = Some(now);
            } else {
                return self.position(Point::new(px, py));
            }
        }
        let scr = f.screen();
        let o = f.origin_local();
        let feet = Point::new(o.x + SIZE / 2.0, o.y + FEET_FROM_TOP);
        // 贴地面:脚离任务栏顶不到 30 点(Mac: feetY < visibleFrame.minY + 30)
        let on_ground = feet.y > scr.ground() - 30.0;
        let wants = resting && !on_window && !on_ground;
        let should = wants && !dragging && visible;
        if should {
            let since = *self.eligible_since.get_or_insert(now);
            let (px, py) = f.to_phys(feet);
            if !self.shown {
                if now - since > 300 {
                    return self.show_at(Point::new(px, py));
                }
                return BranchCmd::Keep;
            }
            return self.position(Point::new(px, py));
        }
        self.eligible_since = None;
        self.hide_if_shown()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1920×1080、100% 缩放、任务栏在底部 40 像素;鸟窗在右下角脚踩任务栏
    fn facts() -> Facts {
        Facts {
            monitor: PRect::new(0.0, 0.0, 1920.0, 1080.0),
            work: PRect::new(0.0, 0.0, 1920.0, 1040.0),
            origin: (1730.0, 906.0),
            scale: 1.0,
            cursor: (0.0, 0.0),
        }
    }

    #[test]
    fn screen_is_in_logical_points_relative_to_monitor() {
        let f = Facts { monitor: PRect::new(-1280.0, 100.0, 1280.0, 1024.0), work: PRect::new(-1280.0, 100.0, 1280.0, 984.0),
                        scale: 1.25, ..facts() };
        let s = f.screen();
        assert!((s.w - 1024.0).abs() < 1e-9 && (s.h - 819.2).abs() < 1e-9, "{s:?}");
        assert_eq!(s.visible, Rect::new(0.0, 0.0, 1024.0, 787.2));
        // 物理点 → 本地:减显示器原点、除缩放
        let p = f.to_local((-1280.0 + 250.0, 100.0 + 125.0));
        assert!((p.x - 200.0).abs() < 1e-9 && (p.y - 100.0).abs() < 1e-9, "{p:?}");
        // 往返一致
        let back = f.to_phys(p);
        assert!((back.0 - (-1030.0)).abs() < 1e-9 && (back.1 - 225.0).abs() < 1e-9, "{back:?}");
        assert_eq!(f.window_origin(Point::new(200.0, 100.0)), (-1030, 225));
    }

    #[test]
    fn bad_scale_falls_back_to_one() {
        assert_eq!(scale_safe(f64::NAN), 1.0);
        assert_eq!(scale_safe(0.0), 1.0);
        assert_eq!(scale_safe(-2.0), 1.0);
        assert_eq!(scale_safe(1.5), 1.5);
        let f = Facts { scale: f64::NAN, ..facts() };
        assert!(f.screen().w.is_finite());
    }

    #[test]
    fn shadow_is_on_the_ground_under_the_bird_and_fades_with_height() {
        let f = facts();
        let low = shadow(&f);
        assert_eq!((low.x, low.y), (1810.0, 1036.0));
        assert!((low.opacity - 0.85 * (1.0 - 50.0 / 700.0)).abs() < 1e-9);
        let high = shadow(&Facts { origin: (1730.0, 306.0), ..facts() });
        assert!(high.w > low.w && high.h > low.h && high.opacity < low.opacity, "{high:?} vs {low:?}");
        // 鸟贴屏幕左右边缘:阴影中心钳进屏内 40 点
        let edge = shadow(&Facts { origin: (-70.0, 906.0), ..facts() });
        assert!((edge.x - 40.0).abs() < 1e-9, "{edge:?}");
        // 飞得极高:透明度有下限
        let sky = shadow(&Facts { origin: (900.0, -5000.0), ..facts() });
        assert!((sky.opacity - 0.16).abs() < 1e-9);
    }

    #[test]
    fn branch_shows_after_a_delay_when_resting_in_mid_air() {
        let mut b = BranchTracker::default();
        let mut f = Facts { origin: (900.0, 300.0), ..facts() };   // 半空
        assert_eq!(b.tick(1000, true, false, false, true, &f), BranchCmd::Keep);
        assert_eq!(b.tick(1200, true, false, false, true, &f), BranchCmd::Keep, "不满 0.3 秒不出");
        assert_eq!(b.tick(1400, true, false, false, true, &f), BranchCmd::Show { x: 980.0, y: 434.0 });
        assert!(b.shown());
        // 鸟动了,树枝跟着脚走
        f.origin = (920.0, 300.0);
        assert_eq!(b.tick(1500, true, false, false, true, &f), BranchCmd::Show { x: 1000.0, y: 434.0 });
    }

    #[test]
    fn branch_never_on_window_on_ground_dragging_or_hidden() {
        let f = Facts { origin: (900.0, 300.0), ..facts() };
        let mut b = BranchTracker::default();
        assert_eq!(b.tick(0, true, true, false, true, &f), BranchCmd::Keep, "停在窗口上不出");
        assert_eq!(b.tick(0, true, false, false, false, &f), BranchCmd::Keep, "隐藏着不出");
        assert_eq!(b.tick(0, false, false, false, true, &f), BranchCmd::Keep, "飞着不出");
        let ground = Facts { origin: (900.0, 906.0), ..facts() };
        assert_eq!(b.tick(0, true, false, false, true, &ground), BranchCmd::Keep, "贴地面不出");
        // 出枝之后:一拖就收,一藏就收
        assert_eq!(b.tick(0, true, false, false, true, &f), BranchCmd::Keep);
        assert_eq!(b.tick(400, true, false, false, true, &f), BranchCmd::Show { x: 980.0, y: 434.0 });
        assert_eq!(b.tick(500, true, false, true, true, &f), BranchCmd::Hide);
        assert!(!b.shown());
    }

    #[test]
    fn branch_preview_goes_ahead_and_hands_over_when_the_bird_lands() {
        let mut b = BranchTracker::default();
        let mut f = facts();
        // 飞向 (900, 300):树枝先到那儿的脚点
        assert_eq!(b.preview(Point::new(980.0, 434.0), &f, 0), BranchCmd::Show { x: 980.0, y: 434.0 });
        // 鸟还在飞:树枝钉在落点(不跟着鸟)
        f.origin = (1200.0, 600.0);
        assert_eq!(b.tick(100, false, false, false, true, &f), BranchCmd::Show { x: 980.0, y: 434.0 });
        // 到了(歇下来、脚的横坐标对上):交回常规跟踪,并从这一刻起算 0.3 秒
        f.origin = (905.0, 300.0);
        assert_eq!(b.tick(900, true, false, false, true, &f), BranchCmd::Show { x: 985.0, y: 434.0 });
        f.origin = (950.0, 300.0);
        assert_eq!(b.tick(1000, true, false, false, true, &f), BranchCmd::Show { x: 1030.0, y: 434.0 });
    }

    #[test]
    fn branch_preview_times_out_if_the_bird_never_arrives() {
        let mut b = BranchTracker::default();
        let f = Facts { origin: (1200.0, 600.0), ..facts() };
        assert_eq!(b.preview(Point::new(980.0, 434.0), &f, 0), BranchCmd::Show { x: 980.0, y: 434.0 });
        assert_eq!(b.tick(4000, false, false, false, true, &f), BranchCmd::Show { x: 980.0, y: 434.0 });
        assert_eq!(b.tick(6000, false, false, false, true, &f), BranchCmd::Hide);
    }
}
