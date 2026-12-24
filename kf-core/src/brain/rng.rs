//! 小而快的可种子化随机数(xoshiro256**)。
//!
//! 脑的所有随机都走这里:测试与模拟器里给固定种子就能复现整条行为链;
//! 壳启动时给一个真随机种子即可。不依赖第三方 crate。

#[derive(Clone, Debug)]
pub struct Rng {
    s: [u64; 4],
}

impl Rng {
    /// 用 splitmix64 从一个 64 位种子展开四个状态字(种子为 0 也安全)
    pub fn seed(seed: u64) -> Rng {
        let mut z = seed;
        let mut s = [0u64; 4];
        for slot in s.iter_mut() {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            *slot = splitmix(z);
        }
        Rng { s }
    }

    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// `[0, n)` 内的整数。`n` ≤ 0 时返回 0(不 panic)。
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        // 乘法消偏:取 64×64 的高位
        ((self.next_u64() as u128 * n as u128) >> 64) as u32
    }

    /// `[0, 1)` 的浮点数(53 位精度)
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    pub fn coin(&mut self) -> bool {
        self.next_u64() & 1 != 0
    }

    /// 概率 `p` 的事件(非有限的 `p` 一律判否)
    pub fn chance(&mut self, p: f64) -> bool {
        p.is_finite() && p > 0.0 && self.unit() < p
    }

    /// `[lo, hi]` 内的浮点数。`lo > hi`(区间倒挂)或非有限值一律返回 `lo`——
    /// 原实现在工作区比鸟还窄时 `CGFloat.random(in:)` 会直接崩溃,这里从根上不给它机会。
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        if !lo.is_finite() {
            return 0.0;
        }
        if !hi.is_finite() || hi <= lo {
            return lo;
        }
        lo + (hi - lo) * self.unit()
    }
}

fn splitmix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Rng::seed(42);
        let mut b = Rng::seed(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_ne!(Rng::seed(0).next_u64(), Rng::seed(1).next_u64());
    }

    #[test]
    fn ranges_are_respected_and_never_panic_on_bad_bounds() {
        let mut r = Rng::seed(7);
        for _ in 0..10_000 {
            let u = r.unit();
            assert!((0.0..1.0).contains(&u));
            let n = r.below(5);
            assert!(n < 5);
            let x = r.range(-3.0, 9.5);
            assert!((-3.0..=9.5).contains(&x));
        }
        assert_eq!(r.below(0), 0);
        assert_eq!(r.range(5.0, 1.0), 5.0);
        assert_eq!(r.range(f64::NAN, 1.0), 0.0);
        assert!(!r.chance(f64::NAN));
        assert!(r.chance(1.0));
    }
}
