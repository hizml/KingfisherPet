//! 栖窗:鸟停在一个窗口的上沿时跟着它走;窗口没了 / 被盖住 / 被拖到够不着就飞走。
//!
//! 数据来源都是壳:`World::perched_rect`(被跟踪窗口的当前矩形,壳每 tick 报告)、
//! 对 `QueryOcclusion` 的回答。脑自己不枚举窗口。
//!
//! 原实现的定时器(20fps)在这里是每 50 毫秒一次的 `check_perch`,只在栖着时跑。

use super::*;

/// 栖窗跟随的间隔(原实现的 20fps 定时器)
const PERCH_CHECK_MS: i64 = 50;
/// 遮挡检测每几次检查做一次(`frontWindowAt` 是全窗口枚举,贵:降到每 0.5 秒一次)
const PERCH_OCCLUDE_EVERY: u32 = 10;

pub(crate) struct Perch {
    pub(crate) id: u64,
    /// 上次看到的窗口矩形(算位移增量用)
    pub(crate) last_rect: Rect,
    pub(crate) next_check: i64,
    pub(crate) frame: u32,
    /// "窗口没了"的坏判定连击(迟滞:唤醒瞬间窗口层级会乱)
    pub(crate) bad_streak: u32,
    /// 遮挡坏判定连击(只在查询帧累加)
    pub(crate) occl_streak: u32,
    /// 水平脱离 / 过高的坏判定连击(每次检查都判)
    pub(crate) detach_streak: u32,
    /// 栖着的窗口正在被用户拖动:think 推迟(用户实时交互优先)
    pub(crate) win_moving: bool,
    pub(crate) last_move_at: i64,
    /// 唤醒宽限:此刻之前不做遮挡判定(窗口层级未稳)
    pub(crate) grace_until: i64,
    pub(crate) occl_token: Option<u32>,
    /// 跟随是否在跑(系统睡眠 / 锁屏 / 勿扰时停)
    pub(crate) check_on: bool,
}

impl Brain {
    /// 落到窗口上:开始跟踪
    pub(crate) fn set_perch(&mut self, id: u64, rect: Rect) {
        self.perch = Some(Perch {
            id,
            last_rect: rect,
            next_check: self.t,
            frame: 0,
            bad_streak: 0,
            occl_streak: 0,
            detach_streak: 0,
            win_moving: false,
            last_move_at: self.t,
            grace_until: 0,
            occl_token: None,
            check_on: true,
        });
        self.emit(Command::TrackWindow { id: Some(id) });
    }

    /// 离开栖窗并停止跟踪(真正移动的动作才调;原地静态动作保留栖窗状态)
    pub(crate) fn leave_perch(&mut self) {
        self.perch = None;
        self.emit(Command::TrackWindow { id: None });
    }

    pub(crate) fn perch_tick(&mut self) {
        if self.moving.is_some() {
            return;
        }
        let due = match &self.perch {
            Some(p) => p.check_on && self.t >= p.next_check,
            None => false,
        };
        if !due {
            return;
        }
        if let Some(p) = self.perch.as_mut() {
            p.next_check = self.t.saturating_add(PERCH_CHECK_MS);
        }
        self.check_perch();
    }

    pub(crate) fn check_perch(&mut self) {
        let bird = self.pos;
        let tracked = self.world.perched_rect;

        // The visiting bird is flying towards a fixed spot. If the supporting
        // window goes away, stay there on a branch instead of chasing the window.
        if self.t < self.guest_until {
            if self.perch.as_ref().is_some_and(|p| tracked != Some(p.last_rect)) {
                self.leave_perch();
                self.branch_if_needed(bird);
            }
            return;
        }

        // 窗口没了:连续 3 次才飞(单次可能是枚举抖动)
        let Some(rect) = tracked else {
            let fly = match self.perch.as_mut() {
                Some(p) => {
                    p.bad_streak += 1;
                    p.bad_streak >= 3
                }
                None => false,
            };
            if fly {
                self.leave_perch();
                self.start_fly(300.0);
            }
            return;
        };

        let overshoot = self.would_overshoot(rect.y);
        let Some(perch) = self.perch.as_mut() else { return };
        let last_rect = perch.last_rect;
        // 与原实现的差异:坏判定连击在窗口恢复后清零(原实现从不清零,窗口闪烁几次就会被误判成消失)
        perch.bad_streak = 0;
        perch.frame = perch.frame.wrapping_add(1);

        // 遮挡检测降频:每 10 次检查查一次,计数只在【查询帧】累加 / 清零
        let mut query = None;
        if perch.frame % PERCH_OCCLUDE_EVERY == 0 {
            if self.t > perch.grace_until {
                let feet = Point::new(bird.x + SIZE / 2.0, bird.y + FEET_FROM_TOP);
                query = Some(feet);
            } else {
                perch.occl_streak = 0;
            }
        }

        // 水平脱离 / 过高:确定性信号,每次都判
        let mid_x = bird.x + SIZE / 2.0;
        let detach = mid_x < rect.x - 10.0 || mid_x > rect.right() + 10.0 || overshoot;
        if detach {
            perch.detach_streak += 1;
        } else {
            perch.detach_streak = 0;
        }
        let fly = perch.detach_streak >= 3;
        if fly {
            self.leave_perch();
            self.start_fly(300.0);
            return;
        }

        // 跟随窗口移动:按位移增量,鸟保持相对窗口的位置(不往中间凑)
        let dx = rect.x - last_rect.x;
        let dy = rect.y - last_rect.y;
        let mut jump = None;
        if dx.abs() > 0.5 || dy.abs() > 0.5 {
            perch.win_moving = true;
            perch.last_move_at = self.t;
            jump = Some(Point::new(bird.x + dx, bird.y + dy));
        } else if perch.win_moving && self.t - perch.last_move_at > 600 {
            // 窗口停了 0.6 秒 → 恢复正常思考
            perch.win_moving = false;
        }
        perch.last_rect = rect;

        if let Some(raw) = jump {
            let to = self.clamp_perch(raw);
            self.teleport(to);
        }
        if let Some(feet) = query {
            let token = self.next_token();
            if let Some(p) = self.perch.as_mut() {
                p.occl_token = Some(token);
            }
            self.emit(Command::QueryOcclusion { token, at: feet });
        }
    }

    /// 对 `QueryOcclusion` 的回答:脚这点上最前面的窗口不是我们栖的那个 = 被盖住
    pub(crate) fn occlusion_found(&mut self, token: u32, front: Option<u64>) {
        let fly = match self.perch.as_mut() {
            Some(p) if p.occl_token == Some(token) => {
                p.occl_token = None;
                if front != Some(p.id) {
                    p.occl_streak += 1;
                } else {
                    p.occl_streak = 0;
                }
                // 遮挡要连续 2 次查询(约 1 秒)坏才飞
                p.occl_streak >= 2
            }
            _ => return,
        };
        if fly {
            self.leave_perch();
            self.start_fly(300.0);
        }
    }
}
