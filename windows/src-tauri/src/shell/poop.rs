//! 屎落下之后的承载面监测:屎落在某个窗口的上沿后,窗口移走 / 消失,屎要重新掉到下一个表面
//! (Mac `PoopController.resumeFall` 同款:"窗口移走屎重新掉")。
//!
//! 以前这段在舞台页的 JS 里轮询 Rust 的命令;舞台页只该管画,所以搬到壳。做法:
//! 每秒看一眼承载窗口还在不在原位,连续 3 次不在才重落(窗口枚举会抖,单次不作数);
//! 唤醒后 3 秒内不判(那一刻窗口层级混乱,否则满屏屎同时重落);用户锁屏 / 睡着时不查(零空转)。
//!
//! 纯逻辑:查桌面走 [`PoopDesktop`](壳把自己递进来),测试喂一张假桌面。

use kf_core::brain::Rng;

use super::geom::{scale_safe, Facts, PRect};

/// 监测要问桌面的两件事([`Platform`] 都有,壳直接把自己递进来)
pub trait PoopDesktop {
    /// 某窗口当前的矩形(没了返回 None)
    fn window_rect(&mut self, id: u64) -> Option<PRect>;
    /// 水平覆盖某个 x 的全部普通窗口
    fn surfaces(&mut self, x: f64) -> Vec<(PRect, u64)>;
}

impl<P: super::Platform> PoopDesktop for P {
    fn window_rect(&mut self, id: u64) -> Option<PRect> {
        super::Platform::window_rect(self, id)
    }
    fn surfaces(&mut self, x: f64) -> Vec<(PRect, u64)> {
        super::Platform::surfaces(self, x)
    }
}

/// 落在某个窗口上的屎(落在任务栏顶的没什么可监测,不登记)
struct Landed {
    id: u32,
    /// 屎的中心 x(物理)
    x: f64,
    /// 落点:屎的底边所在的 y(物理)
    landing: f64,
    hwnd: u64,
    /// 下落动画结束的时刻
    fell_at: i64,
    /// 开始淡出的时刻(之后不再重落:它马上就没了)
    fade_at: i64,
    /// 连续"承载面不在了"的次数
    bad: u32,
}

/// 一次重落
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Redrop {
    pub id: u32,
    pub x: f64,
    pub from: f64,
    pub to: f64,
    /// 到新落点的下落时长(秒,未按动画速度缩放;页面拿去自己除)
    pub fall_sec: f64,
}

pub struct PoopTracker {
    items: Vec<Landed>,
    next_id: u32,
    next_check: i64,
    grace_until: i64,
    rng: Rng,
}

/// 落定后坐多久开始淡:8–15 秒(随动画速度缩短)
const SIT_MS: (f64, f64) = (8000.0, 15_000.0);
const CHECK_MS: i64 = 1000;
const BAD_LIMIT: u32 = 3;

impl Default for PoopTracker {
    fn default() -> PoopTracker {
        PoopTracker::new(0)
    }
}

impl PoopTracker {
    pub fn new(seed: u64) -> PoopTracker {
        PoopTracker { items: Vec::new(), next_id: 1, next_check: 0, grace_until: 0, rng: Rng::seed(seed) }
    }

    /// 一坨屎落下了。返回 (给页面的 id, 落定后坐多久再淡,毫秒)。
    /// `hwnd` = 承载窗口;None = 落在任务栏顶(不监测)。
    /// `fall_sec` = 这一次下落的时长(秒,**未**按动画速度缩放——页面拿去自己除,这里算落定时刻也除)。
    pub fn land(&mut self, now: i64, x: f64, landing: f64, hwnd: Option<u64>, fall_sec: f64, speed: f64) -> (u32, i64) {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let sp = scale_safe(speed).max(0.1);
        let sit = ((SIT_MS.0 + self.rng.range(0.0, SIT_MS.1 - SIT_MS.0)) / sp) as i64;
        let fell_at = now + (fall_sec * 1000.0 / sp) as i64;
        if let Some(hwnd) = hwnd {
            self.items.push(Landed { id, x, landing, hwnd, fell_at, fade_at: fell_at + sit, bad: 0 });
        }
        (id, sit)
    }

    /// 这一刻之前不判"承载面没了"(唤醒瞬间窗口层级混乱)
    pub fn grace(&mut self, until: i64) {
        self.grace_until = self.grace_until.max(until);
    }

    pub fn tracked(&self) -> usize {
        self.items.len()
    }

    /// 每拍调,内部每秒查一次。返回这一拍要重落的屎。
    pub fn tick(&mut self, now: i64, facts: &Facts, paused: bool, desk: &mut impl PoopDesktop) -> Vec<Redrop> {
        if now < self.next_check || now < self.grace_until || paused {
            return Vec::new();
        }
        self.next_check = now + CHECK_MS;
        let s = facts.scale();
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.items.len() {
            if now >= self.items[i].fade_at {
                self.items.remove(i);   // 要淡出了,不再管
                continue;
            }
            if now < self.items[i].fell_at {
                i += 1;
                continue;   // 还在下落
            }
            let item = &mut self.items[i];
            // 承载判定:屎的中心 x 在窗口横向范围内,且窗口上沿就是落点(容差 8 逻辑点)
            let gone = match desk.window_rect(item.hwnd) {
                None => true,
                Some(r) => item.x < r.x || item.x > r.right() || (r.y - item.landing).abs() > 8.0 * s,
            };
            if !gone {
                item.bad = 0;
                i += 1;
                continue;
            }
            item.bad += 1;
            if item.bad < BAD_LIMIT {
                i += 1;
                continue;
            }
            // 找新落点:原落点下方最近的表面(窗口上沿),再往下就是任务栏顶
            let (id, x, from) = (item.id, item.x, item.landing);
            self.items.remove(i);   // 只重落一次(与原实现一致)
            let mut to = facts.work.bottom();
            for (r, _) in desk.surfaces(x) {
                if r.y > from + 6.0 * s && r.y < to {
                    to = r.y;
                }
            }
            if to > from + 1.0 {
                // 220 逻辑点 / 秒;近距也留 0.2 秒看得见下落
                out.push(Redrop { id, x, from, to, fall_sec: ((to - from) / (220.0 * s)).max(0.2) });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            monitor: PRect::new(0.0, 0.0, 1920.0, 1080.0),
            work: PRect::new(0.0, 0.0, 1920.0, 1040.0),
            origin: (0.0, 0.0),
            scale: 1.0,
            cursor: (0.0, 0.0),
        }
    }

    /// 假桌面:里面放几扇窗,按壳的方式回答两种查询
    #[derive(Clone)]
    struct Desk(Vec<(u64, PRect)>);

    impl Desk {
        /// 一扇上沿在 600 的窗
        fn one() -> Desk {
            Desk(vec![(7, PRect::new(500.0, 600.0, 600.0, 300.0))])
        }
        fn tick(&mut self, t: &mut PoopTracker, now: i64) -> Vec<Redrop> {
            self.tick_with(t, now, false, &facts())
        }
        fn tick_with(&mut self, t: &mut PoopTracker, now: i64, paused: bool, facts: &Facts) -> Vec<Redrop> {
            t.tick(now, facts, paused, self)
        }
    }

    impl PoopDesktop for Desk {
        fn window_rect(&mut self, id: u64) -> Option<PRect> {
            self.0.iter().find(|(i, _)| *i == id).map(|(_, r)| *r)
        }
        fn surfaces(&mut self, x: f64) -> Vec<(PRect, u64)> {
            self.0.iter().filter(|(_, r)| x >= r.x && x <= r.right()).map(|(i, r)| (*r, *i)).collect()
        }
    }

    #[test]
    fn a_poop_on_the_taskbar_is_never_tracked() {
        let mut t = PoopTracker::new(1);
        let (id, sit) = t.land(0, 900.0, 1040.0, None, 0.3, 1.0);
        assert_eq!(id, 1);
        assert!((8000..=15_000).contains(&sit), "{sit}");
        assert_eq!(t.tracked(), 0);
        let (id2, _) = t.land(10, 900.0, 1040.0, None, 0.3, 1.0);
        assert_eq!(id2, 2, "id 只增不减(页面靠它认出是哪一坨)");
    }

    #[test]
    fn a_poop_stays_while_its_window_stays_and_is_forgotten_when_it_fades() {
        let mut t = PoopTracker::new(1);
        let mut desk = Desk::one();
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        assert_eq!(t.tracked(), 1);
        for now in (0..15_000).step_by(500) {
            assert!(desk.tick(&mut t, now).is_empty(), "{now}");
        }
        for now in (15_000..20_000).step_by(500) {
            desk.tick(&mut t, now);
        }
        assert_eq!(t.tracked(), 0, "最晚 15.3 秒开始淡出,之后不再跟踪");
    }

    #[test]
    fn the_window_vanishing_redrops_to_the_taskbar_after_three_checks() {
        let mut t = PoopTracker::new(1);
        Desk::one();
        let (id, _) = t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        // 窗口关了
        let mut gone = Desk(vec![]);
        assert!(gone.tick(&mut t, 1000).is_empty(), "第 1 次");
        assert!(gone.tick(&mut t, 2000).is_empty(), "第 2 次");
        let r = gone.tick(&mut t, 3000);
        assert_eq!(r, vec![Redrop { id, x: 800.0, from: 600.0, to: 1040.0, fall_sec: 440.0 / 220.0 }]);
        assert_eq!(t.tracked(), 0, "只重落一次");
        assert!(gone.tick(&mut t, 4000).is_empty());
    }

    #[test]
    fn the_window_moving_away_or_down_counts_as_gone() {
        // 横向移开:屎的 x 不在窗口范围里
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        let mut moved = Desk(vec![(7, PRect::new(1100.0, 600.0, 600.0, 300.0))]);
        for now in [1000, 2000, 3000] {
            moved.tick(&mut t, now);
        }
        assert_eq!(t.tracked(), 0, "横向移开 → 重落到任务栏");
        // 往下移 200:窗口上沿不再是落点 → 掉到它新的上沿上
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        let mut lower = Desk(vec![(7, PRect::new(500.0, 800.0, 600.0, 300.0))]);
        lower.tick(&mut t, 1000);
        lower.tick(&mut t, 2000);
        let r = lower.tick(&mut t, 3000);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].from, r[0].to), (600.0, 800.0), "新落点 = 原落点下方最近的表面");
        assert!((r[0].fall_sec - 200.0 / 220.0).abs() < 1e-9);
        // 只挪了 6 像素(在容差里):不算
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        let mut jitter = Desk(vec![(7, PRect::new(500.0, 606.0, 600.0, 300.0))]);
        for now in [1000, 2000, 3000, 4000, 5000] {
            assert!(jitter.tick(&mut t, now).is_empty());
        }
        assert_eq!(t.tracked(), 1);
    }

    #[test]
    fn one_bad_reading_is_not_enough_and_a_good_one_resets_the_count() {
        let mut t = PoopTracker::new(1);
        let (id, _) = t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        let mut there = Desk::one();
        let mut gone = Desk(vec![]);
        gone.tick(&mut t, 1000);
        gone.tick(&mut t, 2000);
        there.tick(&mut t, 3000);   // 枚举抖了一下又回来:计数清零
        gone.tick(&mut t, 4000);
        gone.tick(&mut t, 5000);
        assert_eq!(t.tracked(), 1, "连续不够 3 次,不动");
        let r = gone.tick(&mut t, 6000);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, id);
    }

    #[test]
    fn no_checks_while_the_fall_is_still_playing_or_inside_the_wake_grace_or_while_paused() {
        let mut gone = Desk(vec![]);
        // 还在下落
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 2.5, 1.0);
        gone.tick(&mut t, 1000);
        gone.tick(&mut t, 2000);
        assert_eq!(t.items[0].bad, 0, "还在下落,不判");
        assert_eq!(gone.tick(&mut t, 3000).len(), 0);
        assert_eq!(gone.tick(&mut t, 4000).len(), 0);
        assert_eq!(gone.tick(&mut t, 5000).len(), 1, "落定后才开始数 3 次");
        // 唤醒宽限:5 秒内一次都不查
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        t.grace(5000);
        for now in [1000, 2000, 3000, 4000] {
            assert!(gone.tick(&mut t, now).is_empty(), "{now}");
        }
        gone.tick(&mut t, 5000);
        gone.tick(&mut t, 6000);
        assert_eq!(gone.tick(&mut t, 7000).len(), 1, "宽限结束后才从头数 3 次");
        // 用户锁屏 / 睡着:不查
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        for now in (1000..=9000).step_by(1000) {
            assert!(gone.tick_with(&mut t, now, true, &facts()).is_empty());
        }
        assert_eq!(t.tracked(), 1);
    }

    #[test]
    fn checks_happen_at_most_once_a_second() {
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        let mut gone = Desk(vec![]);
        for now in (1000..2000).step_by(16) {
            gone.tick(&mut t, now);
        }
        assert_eq!(t.items[0].bad, 1, "一秒里只数一次");
    }

    #[test]
    fn speed_scales_how_long_it_sits_but_the_fall_time_is_left_to_the_page() {
        let mut gone = Desk(vec![]);
        let f = facts();
        let mut slow = PoopTracker::new(3);
        let mut fast = PoopTracker::new(3);
        let (_, sit_slow) = slow.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        let (_, sit_fast) = fast.land(0, 800.0, 600.0, Some(7), 0.3, 2.0);
        assert!((sit_fast as f64 - sit_slow as f64 / 2.0).abs() < 1.0, "{sit_slow} vs {sit_fast}");
        let mut r_slow = Vec::new();
        let mut r_fast = Vec::new();
        for now in [1000, 2000, 3000] {
            r_slow = gone.tick_with(&mut slow, now, false, &f);
            r_fast = gone.tick_with(&mut fast, now, false, &f);
        }
        assert_eq!((r_slow.len(), r_fast.len()), (1, 1));
        assert!((r_slow[0].fall_sec - 440.0 / 220.0).abs() < 1e-9, "{:?}", r_slow[0]);
        assert!((r_fast[0].fall_sec - 440.0 / 220.0).abs() < 1e-9, "{:?}", r_fast[0]);
    }

    #[test]
    fn tolerances_are_in_logical_points() {
        let f = Facts { scale: 1.5, ..facts() };
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        // 窗口往下挪了 9 物理像素(6 逻辑点,在 8 点容差里):不算
        let mut near = Desk(vec![(7, PRect::new(500.0, 609.0, 600.0, 300.0))]);
        for now in [1000, 2000, 3000, 4000] {
            assert!(near.tick_with(&mut t, now, false, &f).is_empty());
        }
        assert_eq!(t.tracked(), 1);
        // 挪了 30 物理像素(20 逻辑点):算;新落点是它新的上沿
        let mut t = PoopTracker::new(1);
        t.land(0, 800.0, 600.0, Some(7), 0.3, 1.0);
        let mut far = Desk(vec![(7, PRect::new(500.0, 630.0, 600.0, 300.0))]);
        for now in [1000, 2000] {
            far.tick_with(&mut t, now, false, &f);
        }
        let r = far.tick_with(&mut t, 3000, false, &f);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].from, r[0].to), (600.0, 630.0));
        assert!((r[0].fall_sec - 0.2).abs() < 1e-9, "30 物理像素 = 20 逻辑点,近距留 0.2 秒");
    }
}
