//! 壳的时钟:让"系统睡过一觉"对脑不可见。
//!
//! 脑的所有计时都建立在一个单调钟上,并假定"系统睡眠时它不走"(Mac 的执行器用的 `CACurrentMediaTime` 正是如此:
//! 睡前排的打盹,醒来还要接着睡)。Windows 的 `GetTickCount64` 却把睡眠时间算进去——唤醒的瞬间钟一下跳几小时,
//! 脑会以为所有待办都到期了,在系统环发出"睡眠 / 唤醒"事件之前就自顾自演完一整轮。
//!
//! 这里把它抹平:两次读数之间跳了超过 [`SLEEP_GAP_MS`](只可能是睡过),就当时间没走。

/// 两次读数之间超过这个间隔,只可能是系统睡过(壳线程平时每 16–33 毫秒读一次)
pub const SLEEP_GAP_MS: i64 = 15_000;

#[derive(Debug, Default, PartialEq)]
pub struct SmoothClock {
    /// 最近一次读到的真实值
    real: i64,
    /// 对外的时刻
    shown: i64,
    started: bool,
}

impl SmoothClock {
    pub fn new() -> SmoothClock {
        SmoothClock::default()
    }

    /// 喂一次真实读数,返回对外的时刻(第一次读数只定基线,从 0 起)
    pub fn now(&mut self, real: i64) -> i64 {
        if real < 0 {
            return self.shown;
        }
        if !self.started {
            self.started = true;
            self.real = real;
            return self.shown;
        }
        if real < self.real || real - self.real > SLEEP_GAP_MS {
            // 时钟回拨,或者系统睡了一觉:时间当没走(睡眠 / 唤醒另有事件走完整的流程)
            self.real = real;
            return self.shown;
        }
        self.shown += real - self.real;
        self.real = real;
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_time_passes_through() {
        let mut c = SmoothClock::new();
        assert_eq!(c.now(5000), 0);
        assert_eq!(c.now(5016), 16);
        assert_eq!(c.now(5049), 49);
    }

    #[test]
    fn sleeping_through_the_night_does_not_advance_the_brains_clock() {
        let mut c = SmoothClock::new();
        c.now(10_000);
        assert_eq!(c.now(10_500), 500);
        // 系统睡了 8 小时
        assert_eq!(c.now(10_500 + 8 * 3600 * 1000), 500, "醒来那一刻时间当没走");
        assert_eq!(c.now(10_500 + 8 * 3600 * 1000 + 16), 516, "之后照常走");
    }

    #[test]
    fn a_clock_that_goes_backwards_does_not_go_backwards() {
        let mut c = SmoothClock::new();
        c.now(10_000);
        assert_eq!(c.now(10_400), 400);
        assert_eq!(c.now(9_000), 400);
        assert_eq!(c.now(9_100), 500);
        assert_eq!(c.now(-5), 500, "读数坏了也不动");
    }

    #[test]
    fn long_stalls_below_the_gap_still_count() {
        let mut c = SmoothClock::new();
        c.now(0);
        // 线程被卡了 10 秒(没睡):照算
        assert_eq!(c.now(10_000), 10_000);
    }
}
