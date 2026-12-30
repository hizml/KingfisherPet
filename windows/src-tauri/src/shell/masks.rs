//! 六个主题的命中掩码,**编译期**嵌进二进制(`include_bytes!`)。
//!
//! 为什么不运行时读文件:Tauri 的前端资源在生产包里是嵌进程序的,磁盘上没有 `Sprites/<theme>/hit.bin`
//! 可读(开发时读得到,装好之后读不到——这种"开发对、发布坏"必须从结构上排除)。嵌进来还顺带保证
//! 掩码和仓库里的素材永远是同一份。
//!
//! 文件由 `tools/gen_sprites.py` 随素材生成(改了帧要重跑);格式见 [`super::HitMasks`]。

use std::collections::HashMap;
use std::sync::OnceLock;

use super::input::HitMasks;

macro_rules! theme_masks {
    ($($theme:literal),* $(,)?) => {
        &[ $( ($theme, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Resources/Sprites/", $theme, "/hit.bin"))) ),* ]
    };
}

/// (主题 id, 掩码文件内容)
static FILES: &[(&str, &[u8])] = theme_masks!("flat", "clay", "pixel", "neon", "ink", "watercolor");

fn all() -> &'static HashMap<&'static str, HitMasks> {
    static ALL: OnceLock<HashMap<&'static str, HitMasks>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut m = HashMap::new();
        for (theme, bytes) in FILES {
            match HitMasks::parse(bytes) {
                Ok(mask) => {
                    m.insert(*theme, mask);
                }
                Err(e) => crate::kflog::kflog(&format!("hit: 主题 {theme} 的掩码解析失败({e});这个主题的鸟将点不到")),
            }
        }
        m
    })
}

/// 某个主题的命中掩码;None = 没有这个主题,或它的掩码文件坏了
pub fn get(theme: &str) -> Option<&'static HitMasks> {
    all().get(theme)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::brain::{Anim, ANIM_COUNT};

    #[test]
    fn every_theme_has_a_mask_with_every_state() {
        for (theme, bytes) in FILES {
            let m = HitMasks::parse(bytes).unwrap_or_else(|e| panic!("{theme}: {e}"));
            assert_eq!(bytes.len(), 8 + ANIM_COUNT as usize * 800, "{theme}: 80×80 位图 = 每个序列 800 字节");
            // 每个状态都有实体也都有空处(全空 = 这只鸟点不到;全实 = 四个角都能点)
            for a in 0..ANIM_COUNT {
                let a = Anim::from_code(a).unwrap();
                let n = m.covered(a);
                assert!((200..5000).contains(&n), "{theme}/{}: 实体格 {n}", a.name());
            }
            // 蛋是一团:中间实、顶上空;鸟身中心可点、角落点不到
            assert!(m.hit(Anim::Egg, 80.0, 110.0) && !m.hit(Anim::Egg, 80.0, 20.0), "{theme}");
            assert!(m.hit(Anim::Idle, 80.0, 100.0) && !m.hit(Anim::Idle, 4.0, 4.0), "{theme}");
            assert!(get(theme).is_some());
        }
        assert!(get("no-such-theme").is_none());
    }

    #[test]
    fn the_embedded_files_are_the_ones_the_sprite_pipeline_wrote() {
        // 嵌进来的是仓库里的文件本身;素材重生成后这个测试会跟着变(不用改代码)
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Resources/Sprites/flat/hit.bin");
        let on_disk = std::fs::read(path).expect("仓库里该有 Resources/Sprites/flat/hit.bin(跑 tools/gen_sprites.py)");
        assert_eq!(on_disk, FILES[0].1);
    }
}
