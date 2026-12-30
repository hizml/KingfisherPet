//! 输入:逐像素点击穿透的命中掩码 + 拖拽状态机。全是纯逻辑,Win32 只负责每拍递进光标与按键状态。
//!
//! Windows 上窗口一旦设成穿透,WebView 就收不到任何鼠标消息(Tauri #6164),所以拖拽不能靠 DOM 事件,
//! 只能由壳自己轮询全局光标与左键——这两样加起来正好是一个小的状态机,放在这里单测。

use kf_core::brain::{Anim, ANIM_COUNT};
use kf_core::brain::SIZE;

// ───────── 命中掩码 ─────────

/// 每个贴图序列一张"实体格"表:n×n 格,每格 1 = 这格里有不透明像素。
///
/// 由 `tools/gen_sprites.py` 随素材一起生成(`Sprites/<theme>/hit.bin`),Windows 壳在编译期嵌进二进制
/// (见 `masks.rs`)。格式:
/// `KFHIT1`(6 字节)+ n(1 字节,每边格数)+ 条数(1 字节,按 `Anim` 的编码顺序)
/// + 条数 × ceil(n×n/8) 字节的位图(每个序列从最高位起、一行接一行)。两端一起改。
pub struct HitMasks {
    n: usize,
    /// 每个序列的位图字节数
    per: usize,
    bits: Vec<u8>,
    frames: Option<Vec<Sequence>>,
}

struct Sequence {
    fps: usize,
    count: usize,
    start: usize,
}

/// Keep the mask clock and the TS player's end-of-sequence behavior in sync.
pub(super) fn plays_once(anim: Anim) -> bool {
    matches!(anim, Anim::Egg | Anim::Miss | Anim::Eat | Anim::Forage | Anim::Shake | Anim::Puff | Anim::Dive | Anim::FlyFish | Anim::Peck)
}

impl HitMasks {
    pub fn parse(bytes: &[u8]) -> Result<HitMasks, String> {
        if bytes.len() < 8 || &bytes[..6] != b"KFHIT1" {
            return Err("hit.bin: 文件头不对".into());
        }
        let n = bytes[6] as usize;
        let count = bytes[7] as usize;
        if n == 0 || n > 160 {
            return Err(format!("hit.bin: 格数不对({n})"));
        }
        if count != ANIM_COUNT as usize {
            return Err(format!("hit.bin: 只有 {count} 条,脑认识 {} 个序列", ANIM_COUNT));
        }
        let per = (n * n + 7) / 8;
        let need = 8 + count * per;
        if bytes.len() < need {
            return Err(format!("hit.bin: 长度不够(要 {need},有 {})", bytes.len()));
        }
        Ok(HitMasks { n, per, bits: bytes[8..need].to_vec(), frames: None })
    }

    /// KFF2 stores each animation's frame count and FPS then an 80×80 MSB-first bitmap
    /// for every cel. Validate once at startup. No file IO or allocations on cursor polls.
    pub(super) fn frame_table(bytes: &[u8]) -> Result<Self, String> {
        let header = 4 + ANIM_COUNT as usize * 4;
        if bytes.len() < header || &bytes[..4] != b"KFF2" {
            return Err("frames-hit.bin: invalid header".into());
        }
        let mut frames = Vec::with_capacity(ANIM_COUNT as usize);
        let mut start = 0;
        for row in bytes[4..header].chunks_exact(4) {
            let count = u16::from_le_bytes([row[0], row[1]]) as usize;
            let fps = u16::from_le_bytes([row[2], row[3]]) as usize;
            if count == 0 || !(1..=120).contains(&fps) {
                return Err("frames-hit.bin: invalid sequence".into());
            }
            frames.push(Sequence { fps, count, start });
            start += count * 800;
        }
        if bytes.len() != header + start {
            return Err("frames-hit.bin: length does not match the timeline".into());
        }
        Ok(Self { n: 80, per: 800, bits: bytes[header..].to_vec(), frames: Some(frames) })
    }

    fn bitmap_at(&self, anim: Anim, elapsed: f64) -> &[u8] {
        let id = anim.code() as usize;
        let start = if let Some(ref timing) = self.frames {
            let seq = &timing[id];
            let phase = (elapsed.max(0.) * seq.fps as f64 / 1000.) as usize;
            let frame = frame_index(anim, seq.count, phase);
            seq.start + frame * self.per
        } else {
            id * self.per
        };
        &self.bits[start..start + self.per]
    }

    pub(super) fn hit_at(&self, anim: Anim, elapsed: f64, x: f64, y: f64, right: bool) -> bool {
        Self::hit_frame(self.bitmap_at(anim, elapsed), self.n, x, y, right)
    }

    #[cfg(test)]
    fn bitmap(&self, anim: Anim) -> &[u8] {
        self.bitmap_at(anim, 0.)
    }

    /// 按素材原始朝向检查掩码。
    #[cfg(test)]
    pub fn hit(&self, anim: Anim, lx: f64, ly: f64) -> bool {
        self.hit_facing(anim, lx, ly, false)
    }

    /// 本地逻辑点(相对鸟窗左上角)是否落在当前朝向的实体上。
    #[cfg(test)]
    pub fn hit_facing(&self, anim: Anim, lx: f64, ly: f64, facing_right: bool) -> bool {
        Self::hit_frame(self.bitmap(anim), self.n, lx, ly, facing_right)
    }

    /// 按同一套坐标和朝向读取一张位图。长镜头可直接传入当前帧的切片，无需分配。
    pub(super) fn hit_frame(bits: &[u8], n: usize, lx: f64, ly: f64, facing_right: bool) -> bool {
        if !lx.is_finite() || !ly.is_finite() || lx < 0.0 || ly < 0.0 || lx >= SIZE || ly >= SIZE {
            return false;
        }
        let grid = |v: f64| ((v * n as f64 / SIZE) as usize).min(n - 1);
        let (cx, cy) = (grid(lx), grid(ly));
        // 渲染器朝右时水平镜像。先落格再翻列，避免 x=0 或格线上的点偏一格。
        let cx = if facing_right { n - 1 - cx } else { cx };
        let i = cy * n + cx;
        bits.get(i / 8).is_some_and(|b| b & (0x80 >> (i % 8)) != 0)
    }

    /// 某序列的实体格数(测试 / 诊断用)
    #[cfg(test)]
    pub fn covered(&self, anim: Anim) -> usize {
        self.bitmap(anim).iter().map(|b| b.count_ones() as usize).sum()
    }
}

// The intro is a one-time gesture. Only the original breathing / wingbeat
// poses repeat, including when a late render has missed several loops.
fn frame_index(anim: Anim, count: usize, phase: usize) -> usize {
    if plays_once(anim) { return phase.min(count - 1); }
    let lead = match (anim, count) {
        (Anim::Fly, 14) => 4,
        (Anim::Idle, 31) | (Anim::Sleep, 13) => 3,
        _ => 0,
    };
    if phase < lead { phase } else { lead + (phase - lead) % (count - lead) }
}

// ───────── 拖拽状态机 ─────────

/// 一拍下来输入侧发生了什么
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEv {
    /// 没事
    None,
    /// 按下后移动超过阈值:开始拖拽,窗口应立刻贴到这个物理原点(免得起步慢一拍)
    DragStart { x: f64, y: f64 },
    /// 拖拽中:窗口应贴到这个物理原点
    DragMove { x: f64, y: f64 },
    /// 按下后没拖起来就松了:点击
    Click,
    /// 拖拽结束
    DragEnd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum St {
    #[default]
    Idle,
    /// 在鸟身上按下了(还没超过拖拽阈值)
    Pressed { cursor: (f64, f64), origin: (f64, f64) },
    /// 拖拽中:窗口原点 = 光标 − 抓取偏移
    Dragging { grab: (f64, f64) },
}

/// 拖拽 / 点击的判定。每拍喂一次全局光标与左键状态。
#[derive(Debug, Default)]
pub struct Input {
    st: St,
    was_down: bool,
    /// 上一次报出去的落位(没动够半个像素就不重复报)
    last: Option<(f64, f64)>,
}

impl Input {
    pub fn reset(&mut self) {
        self.st = St::Idle;
        self.was_down = false;
        self.last = None;
    }

    pub(super) fn active_press(&self) -> bool {
        self.was_down || self.st != St::Idle
    }

    pub fn dragging(&self) -> bool {
        matches!(self.st, St::Dragging { .. })
    }

    /// `cursor` / `origin` 是物理像素;`hit` = 光标此刻在鸟的实体像素上;`threshold` = 判定拖拽的位移(物理像素)。
    pub fn poll(&mut self, cursor: (f64, f64), down: bool, hit: bool, origin: (f64, f64), threshold: f64) -> InputEv {
        if !cursor.0.is_finite() || !cursor.1.is_finite() {
            return InputEv::None;
        }
        match self.st {
            St::Idle => {
                // 只认"按下"这一下:在别处按住再划到鸟身上不算
                if down && !self.was_down && hit {
                    self.st = St::Pressed { cursor, origin };
                    self.last = None;
                }
            }
            St::Pressed { cursor: c0, origin: o0 } => {
                if !down {
                    self.st = St::Idle;
                    self.was_down = down;
                    return InputEv::Click;
                }
                let (dx, dy) = (cursor.0 - c0.0, cursor.1 - c0.1);
                if (dx * dx + dy * dy).sqrt() > threshold {
                    let grab = (c0.0 - o0.0, c0.1 - o0.1);
                    self.st = St::Dragging { grab };
                    let t = (cursor.0 - grab.0, cursor.1 - grab.1);
                    self.last = Some(t);
                    self.was_down = down;
                    return InputEv::DragStart { x: t.0, y: t.1 };
                }
            }
            St::Dragging { grab } => {
                if !down {
                    self.st = St::Idle;
                    self.was_down = down;
                    return InputEv::DragEnd;
                }
                let t = (cursor.0 - grab.0, cursor.1 - grab.1);
                let moved = self.last.map_or(true, |l| (l.0 - t.0).abs() >= 0.5 || (l.1 - t.1).abs() >= 0.5);
                if moved {
                    self.last = Some(t);
                    self.was_down = down;
                    return InputEv::DragMove { x: t.0, y: t.1 };
                }
            }
        }
        self.was_down = down;
        InputEv::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_skip_intro_on_the_second_wingbeat_and_breath() {
        for (anim,count,lead) in [(Anim::Fly,14,4),(Anim::Idle,31,3),(Anim::Sleep,13,3)] {
            for i in 0..count { assert_eq!(frame_index(anim,count,i),i); }
            for i in 0..100 { assert_eq!(frame_index(anim,count,count+i),lead+i%(count-lead)); }
        }
    }

    /// 2×2 格的假掩码:只有 idle 的左上格是实体(每个序列 4 位 → 1 字节;最高位 = 左上格)
    fn masks() -> HitMasks {
        let mut v = vec![0u8; 8];
        v[..6].copy_from_slice(b"KFHIT1");
        v[6] = 2;
        v[7] = ANIM_COUNT as u8;
        v.extend(std::iter::repeat(0).take(ANIM_COUNT as usize));
        v[8] = 0b1000_0000;
        HitMasks::parse(&v).unwrap()
    }

    /// 生成器(`tools/gen_sprites.py`)与这里的解析器是一对契约:拿仓库里真实的掩码文件对一遍
    #[test]
    fn the_real_hit_file_from_the_sprite_pipeline_parses() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Resources/Sprites/fluff/hit.bin");
        let Ok(bytes) = std::fs::read(path) else { return };
        let m = HitMasks::parse(&bytes).expect("仓库里的 hit.bin 该能解析");
        assert_eq!(bytes.len(), 8 + ANIM_COUNT as usize * 800, "22 条 80×80 位图");
        let idle = m.covered(Anim::Idle);
        assert!((700..3500).contains(&idle), "idle 的实体格数不对:{idle}");
        // 鸟身中心可点,四个角与蛋形的上方角落点不到
        assert!(m.hit(Anim::Idle, 80.0, 100.0));
        assert!(!m.hit(Anim::Idle, 2.0, 2.0) && !m.hit(Anim::Idle, 158.0, 158.0));
        assert!(m.hit(Anim::Egg, 80.0, 110.0) && !m.hit(Anim::Egg, 80.0, 20.0), "蛋:中下是实体,顶上是空的");
        // 两个序列的掩码确实不同(不是全都一样)
        assert_ne!(m.covered(Anim::Idle), m.covered(Anim::Dead));
    }

    #[test]
    fn hit_masks_follow_the_grid_and_ignore_empty_anims() {
        let m = masks();
        assert!(m.hit(Anim::Idle, 10.0, 10.0), "左上 80×80 是实体");
        assert!(m.hit(Anim::Idle, 79.9, 79.9));
        assert!(!m.hit(Anim::Idle, 81.0, 10.0));
        assert!(!m.hit(Anim::Idle, 10.0, 90.0));
        assert!(!m.hit(Anim::Fly, 10.0, 10.0), "别的序列没有实体格");
        assert!(!m.hit(Anim::Idle, -1.0, 10.0) && !m.hit(Anim::Idle, 160.0, 10.0), "窗外不算");
        assert!(!m.hit(Anim::Idle, f64::NAN, 10.0));
        assert_eq!(m.covered(Anim::Idle), 1);
    }

    #[test]
    fn hit_masks_reject_broken_files() {
        assert!(HitMasks::parse(b"").is_err());
        assert!(HitMasks::parse(b"KFHITX\x02\x01\x00\x00\x00\x00").is_err());
        let mut v = vec![0u8; 8];
        v[..6].copy_from_slice(b"KFHIT1");
        v[6] = 2;
        v[7] = 3;   // 条数不够
        assert!(HitMasks::parse(&v).is_err());
        v[7] = ANIM_COUNT as u8;
        assert!(HitMasks::parse(&v).is_err(), "长度不够");
    }

    #[test]
    fn reject_incomplete_or_invalid_timelines() {
        let mut bytes = b"KFF2".to_vec();
        for _ in 0..ANIM_COUNT { bytes.extend_from_slice(&[1,0,8,0]); }
        bytes.resize(bytes.len()+800*ANIM_COUNT as usize,0);
        assert!(HitMasks::frame_table(&bytes).is_ok());
        bytes[4]=0;
        assert!(HitMasks::frame_table(&bytes).is_err());
        bytes[4]=1;
        bytes[6]=0;
        assert!(HitMasks::frame_table(&bytes).is_err());
        bytes[6]=8;
        bytes.pop();
        assert!(HitMasks::frame_table(&bytes).is_err());
    }

    fn drag(input: &mut Input, cursor: (f64, f64), down: bool, hit: bool, origin: (f64, f64)) -> InputEv {
        input.poll(cursor, down, hit, origin, 4.0)
    }

    #[test]
    fn press_and_release_without_moving_is_a_click() {
        let mut i = Input::default();
        assert_eq!(drag(&mut i, (100.0, 100.0), true, true, (20.0, 20.0)), InputEv::None);
        assert!(!i.dragging());
        assert_eq!(drag(&mut i, (102.0, 101.0), true, true, (20.0, 20.0)), InputEv::None, "没超过阈值");
        assert_eq!(drag(&mut i, (102.0, 101.0), false, true, (20.0, 20.0)), InputEv::Click);
        assert_eq!(drag(&mut i, (102.0, 101.0), false, true, (20.0, 20.0)), InputEv::None);
    }

    #[test]
    fn moving_past_the_threshold_starts_a_drag_that_keeps_the_grab_offset() {
        let mut i = Input::default();
        // 在 (100,100) 按下,窗口在 (20,20):抓取偏移 = (80,80)
        assert_eq!(drag(&mut i, (100.0, 100.0), true, true, (20.0, 20.0)), InputEv::None);
        assert_eq!(drag(&mut i, (105.0, 100.0), true, true, (20.0, 20.0)), InputEv::DragStart { x: 25.0, y: 20.0 });
        assert!(i.dragging());
        // 拖拽中光标到哪窗口跟到哪(保持抓取偏移),不再看命中
        assert_eq!(drag(&mut i, (130.0, 150.0), true, false, (25.0, 20.0)), InputEv::DragMove { x: 50.0, y: 70.0 });
        assert_eq!(drag(&mut i, (130.2, 150.0), true, false, (50.0, 70.0)), InputEv::None, "没动够半个像素不重复报");
        assert_eq!(drag(&mut i, (200.0, 150.0), false, false, (50.0, 70.0)), InputEv::DragEnd);
        assert!(!i.dragging());
        // 松开之后连点也不算新的按下
        assert_eq!(drag(&mut i, (200.0, 150.0), false, false, (50.0, 70.0)), InputEv::None);
    }

    #[test]
    fn press_must_start_on_the_bird() {
        let mut i = Input::default();
        // 在透明处按下:什么都不发生
        assert_eq!(drag(&mut i, (100.0, 100.0), true, false, (20.0, 20.0)), InputEv::None);
        // 按住划到实体上:不算(只认按下那一下)
        assert_eq!(drag(&mut i, (120.0, 100.0), true, true, (20.0, 20.0)), InputEv::None);
        assert_eq!(i.st, St::Idle);
        // 松开再在实体上按下才生效
        assert_eq!(drag(&mut i, (120.0, 100.0), false, true, (20.0, 20.0)), InputEv::None);
        assert_eq!(drag(&mut i, (120.0, 100.0), true, true, (20.0, 20.0)), InputEv::None);
        assert_eq!(i.st, St::Pressed { cursor: (120.0, 100.0), origin: (20.0, 20.0) });
    }

    #[test]
    fn reset_aborts_any_drag() {
        let mut i = Input::default();
        drag(&mut i, (100.0, 100.0), true, true, (20.0, 20.0));
        drag(&mut i, (110.0, 100.0), true, true, (20.0, 20.0));
        assert!(i.dragging());
        i.reset();
        // 复位后光标晃动不会自己重新开始拖拽
        assert_eq!(drag(&mut i, (112.0, 100.0), true, true, (30.0, 20.0)), InputEv::None);
        assert!(!i.dragging());
    }
}
