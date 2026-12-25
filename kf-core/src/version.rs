//! 版本比较(检查更新用)。

/// tag(vX.Y.Z)是否比 `current` 新:逐段数值比较,最多 4 段;解析不出的段按 0(保守)。
///
/// 历史教训:两端都曾用严格不等(`latest != "v" + cur`)——本地比线上新(装 draft / 线上回滚)
/// 会误报「发现新版本」(N5105 实机实锤:装 1.4.63、线上 v1.4.59 仍提示)。两轮评审都漏,真机才暴露。
/// 凡比较语义对象(版本 / 日期 / 序号)一律写真正的比较,禁止用不等号代替。
pub fn is_newer(tag: &str, current: &str) -> bool {
    let a = parts(tag);
    let b = parts(current);
    for i in 0..4 {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    false
}

/// 取前 4 段做整数解析;空串 / 垃圾 / 溢出一律 0。
fn parts(s: &str) -> [i64; 4] {
    let mut out = [0i64; 4];
    let s = s.strip_prefix('v').unwrap_or(s);
    for (i, seg) in s.split('.').take(4).enumerate() {
        out[i] = seg.parse::<i64>().unwrap_or(0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn same_or_older_is_not_newer() {
        assert!(!is_newer("1.7.29", "1.7.29"));
        assert!(!is_newer("1.7.28", "1.7.29"));
        assert!(!is_newer("1.6.99", "1.7.0"));
    }

    #[test]
    fn overflow_of_a_segment_carries_like_numbers() {
        assert!(is_newer("1.7.100", "1.7.99"));
        assert!(is_newer("1.8.0", "1.7.999"));
        assert!(is_newer("10.0.0", "9.9.9"));
    }
}
