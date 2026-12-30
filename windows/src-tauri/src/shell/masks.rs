//! The Win32 shell embeds the exact per-frame alpha masks used by the renderer.
use super::input::HitMasks;
use std::sync::OnceLock;

const CELLS: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Resources/Sprites/fluff/frames-hit.bin"));
const UNION: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Resources/Sprites/fluff/hit.bin"));

pub fn get(theme: &str) -> Option<&'static HitMasks> {
    static MASKS: OnceLock<Option<HitMasks>> = OnceLock::new();
    if theme != super::prefs::DEFAULT_THEME { return None; }
    MASKS.get_or_init(|| HitMasks::frame_table(CELLS).or_else(|e| {
        crate::kflog::kflog(&format!("hit: {e}, falling back to union mask"));
        HitMasks::parse(UNION)
    }).ok()).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::brain::{Anim, ANIM_COUNT};

    #[test]
    fn every_state_has_a_valid_timeline() {
        assert!(HitMasks::frame_table(CELLS).is_ok());
        assert!(get("no-such-theme").is_none());
        let m=get("fluff").unwrap();
        for id in 0..ANIM_COUNT {
            let anim=Anim::from_code(id).unwrap();
            assert!((150..5000).contains(&m.covered(anim)), "{}",anim.name());
        }
        assert!(m.hit(Anim::Egg,80.,110.) && !m.hit(Anim::Egg,80.,20.));
        assert!(m.hit(Anim::Idle,80.,100.) && !m.hit(Anim::Idle,4.,4.));
    }

    #[test]
    fn every_pose_uses_the_current_frame_at_all_scales_and_facings() {
        let masks=get("fluff").unwrap();
        let mut start=4 + ANIM_COUNT as usize*4;
        for i in 0..ANIM_COUNT {
            let a=Anim::from_code(i).unwrap();
            let pos=4+i as usize*4;
            let count=u16::from_le_bytes([CELLS[pos],CELLS[pos+1]]) as usize;
            let fps=u16::from_le_bytes([CELLS[pos+2],CELLS[pos+3]]) as usize;
            if a==Anim::Miss { assert_eq!((count,fps),(99,15)); }
            // A landing, crouch or nod is a one-time prelude. Cross-check
            // every looping cel against the same visual phase three loops later.
            let loop_start = match a {
                Anim::Idle | Anim::Sleep => 3,
                Anim::Fly => 4,
                Anim::Egg | Anim::Miss | Anim::Eat | Anim::Forage | Anim::Shake | Anim::Puff
                    | Anim::Dive | Anim::FlyFish | Anim::Peck => count,
                _ => 0,
            };
            assert!(loop_start <= count);
            for j in 0..count {
                let frame = &CELLS[start..start+800];
                assert!(frame.iter().any(|b| *b!=0));
                let t=(j as f64+0.5)*1000./fps as f64;
                for cell in 0..6400 {
                    let x=(cell%80*2+1) as f64;
                    let y=(cell/80*2+1) as f64;
                    let visible=frame[cell/8] & (0x80 >> (cell%8)) != 0;
                    assert_eq!(masks.hit_at(a,t,x,y,false),visible);
                    assert_eq!(masks.hit_at(a,t,160.-x,y,true),visible);
                    if j >= loop_start || j == count-1 {
                        let later = if loop_start == count { count*3 } else { j + (count-loop_start)*3 };
                        let overrun = (later as f64+0.1)*1000./fps as f64;
                        assert_eq!(masks.hit_at(a,overrun,x,y,false),visible);
                        assert_eq!(masks.hit_at(a,overrun,160.-x,y,true),visible);
                    }
                }
                start+=800;
            }
        }
        assert_eq!(start,CELLS.len());
    }

    #[test]
    fn masks_correspond_to_all_cels() {
        let mut pos=4 + ANIM_COUNT as usize*4;
        for i in 0..ANIM_COUNT as usize {
            let count=u16::from_le_bytes([CELLS[4+i*4],CELLS[5+i*4]]) as usize;
            for b in 0..800 {
                let combined=(0..count).fold(0,|bits,idx| bits|CELLS[pos+idx*800+b]);
                assert_eq!(combined,UNION[8+i*800+b],"state {i} byte {b}");
            }
            pos+=count*800;
        }
    }
}
