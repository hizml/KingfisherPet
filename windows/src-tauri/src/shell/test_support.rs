//! 壳测试共用的假平台与辅助函数(只在 `cfg(test)` 下存在;`tests.rs` 与 `runtime.rs` 的测试都用)。
//!
//! 假平台只做三件事:记下壳让它干的每件事、按物理坐标挪"窗口"、提供几个假桌面窗口。

use std::sync::OnceLock;

use super::*;

// ───────── 假平台 ─────────

#[derive(Debug)]
pub(super) struct Fake {
    pub facts: Facts,
    /// 可选的多屏桌面，按物理矩形模拟 MonitorFromPoint / MonitorFromWindow。
    pub displays: Vec<(PRect, PRect, f64)>,
    pub now: i64,
    pub wall: (i64, i64),
    pub down: bool,
    pub actual: Option<bool>,
    pub calls: Vec<String>,
    /// 假桌面上的普通窗口(id, 物理矩形);第一个被当作"最前面的窗口"
    pub windows: Vec<(u64, PRect)>,
    pub stage_ready: bool,
    pub growths: Vec<prefs::Growth>,
    pub poses: Vec<(i64, i64)>,
    pub tray: Vec<(TrayLine, Option<String>)>,
    /// 定向事件的去向:(窗口, 事件)
    pub targets: Vec<(String, String)>,
}

impl Fake {
    pub(super) fn has(&self, needle: &str) -> bool {
        self.calls.iter().any(|c| c.contains(needle))
    }
    pub(super) fn count_of(&self, needle: &str) -> usize {
        self.calls.iter().filter(|c| c.contains(needle)).count()
    }

    pub(super) fn moves(&self) -> Vec<(i32, i32)> {
        self.calls
            .iter()
            .filter_map(|c| {
                let mut it = c.split(' ');
                if it.next()? != "move" {
                    return None;
                }
                Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
            })
            .collect()
    }
}

impl Platform for Fake {
    fn facts(&mut self) -> Facts {
        self.facts
    }
    fn drag_area(&mut self, cursor: (f64, f64)) -> Option<(PRect, f64)> {
        self.displays.iter().find(|(m, _, _)| m.contains(cursor)).map(|(_, w, s)| (*w, *s))
    }
    fn move_across_dpi(&mut self, x: i32, y: i32, side: i32) {
        self.calls.push(format!("resize {side}"));
        self.facts.scale = side as f64 / SIZE;
        self.move_window(x, y);
    }
    fn now_ms(&mut self) -> i64 {
        self.now
    }
    fn wall_clock(&mut self) -> (i64, i64) {
        self.wall
    }
    fn move_window(&mut self, x: i32, y: i32) {
        self.calls.push(format!("move {x} {y}"));
        self.facts.origin = (x as f64, y as f64);
        let half = SIZE * self.facts.scale() / 2.0;
        let middle = (x as f64 + half, y as f64 + half);
        if let Some(&(m, w, s)) = self.displays.iter().find(|(m, _, _)| m.contains(middle)) {
            self.facts.monitor = m;
            self.facts.work = w;
            self.facts.scale = s;
        }
    }
    fn actual_click_through(&self) -> Option<bool> { self.actual }
    fn set_click_through(&mut self, through: bool) {
        self.calls.push(format!("through {}", through as u8));
    }
    fn show_main(&mut self, show: bool) {
        self.calls.push(format!("main {}", show as u8));
    }
    fn emit_to(&mut self, label: &str, event: &str, payload: serde_json::Value) {
        self.targets.push((label.to_string(), event.to_string()));
        self.calls.push(format!("emit {event} {payload}"));
    }
    fn show_stage(&mut self, label: &str, show: bool) {
        self.calls.push(format!("stage {label} {}", show as u8));
    }
    fn ensure_stage(&mut self, label: &str) -> bool {
        self.calls.push(format!("ensure {label}"));
        self.stage_ready
    }
    fn front_perch(&mut self) -> Option<(u64, PRect)> {
        self.windows.first().map(|w| (w.0, w.1))
    }
    fn window_rect(&mut self, id: u64) -> Option<PRect> {
        self.windows.iter().find(|w| w.0 == id).map(|w| w.1)
    }
    fn window_at(&mut self, x: f64, y: f64) -> Option<u64> {
        self.windows.iter().find(|(_, r)| x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom()).map(|w| w.0)
    }
    fn surfaces(&mut self, x: f64) -> Vec<(PRect, u64)> {
        self.windows.iter().filter(|(_, r)| x >= r.x && x <= r.right()).map(|w| (w.1, w.0)).collect()
    }
    fn left_button_down(&mut self) -> bool {
        self.down
    }
    fn lan_send(&mut self, kind: &str, _target: Option<&str>) -> Option<String> {
        self.calls.push(format!("lan {kind}"));
        Some("翠鸟-0001".into())
    }
    fn tray_line(&mut self, line: TrayLine, text: Option<String>) {
        self.tray.push((line, text));
    }
    fn save_growth(&mut self, g: &prefs::Growth) {
        self.growths.push(g.clone());
    }
    fn save_pos(&mut self, x: i64, y: i64) {
        self.poses.push((x, y));
    }
    fn memory(&mut self, key: &'static str) {
        self.calls.push(format!("memory {key}"));
    }
    fn log(&mut self, line: &str) {
        self.calls.push(format!("log {line}"));
    }
}

/// 1920×1080、100% 缩放、任务栏在底部 40 像素;光标放在左上角(离鸟远远的)
pub(super) fn fake() -> Fake {
    Fake {
        displays: Vec::new(),
        facts: Facts {
            monitor: PRect::new(0.0, 0.0, 1920.0, 1080.0),
            work: PRect::new(0.0, 0.0, 1920.0, 1040.0),
            origin: (0.0, 0.0),
            scale: 1.0,
            cursor: (3.0, 3.0),
        },
        now: 10_000,
        // 2026-12-24 04:00 UTC = 北京时间 12:00
        wall: (20_811 * 86_400_000 + 4 * 3_600_000, 8 * 3600),
        down: false,
        actual: None,
        calls: Vec::new(),
        windows: Vec::new(),
        stage_ready: true,
        growths: Vec::new(),
        poses: Vec::new(),
        tray: Vec::new(),
        targets: Vec::new(),
    }
}

/// 整窗都是实体的掩码(命中只看光标在不在 160×160 里)
pub(super) fn solid_masks() -> &'static HitMasks {
    static SOLID: OnceLock<HitMasks> = OnceLock::new();
    SOLID.get_or_init(|| {
        let mut v = vec![0u8; 8];
        v[..6].copy_from_slice(b"KFHIT1");
        v[6] = 2;
        v[7] = kf_core::brain::ANIM_COUNT as u8;
        v.resize(8 + kf_core::brain::ANIM_COUNT as usize, 0xFF);
        HitMasks::parse(&v).unwrap()
    })
}

pub(super) fn shell(f: Fake) -> Shell<Fake> {
    Shell::new(f, Brain::new(7), Some(solid_masks()), Settings::default(), prefs::Growth::default())
}

/// 像真的壳线程那样跑 `ms` 毫秒:每 16 毫秒一拍,脑说不用跑了就停
pub(super) fn run(s: &mut Shell<Fake>, ms: i64) {
    let end = s.platform().now + ms;
    while s.platform().now < end {
        if s.next_tick() == Tick::Stop {
            return;
        }
        s.platform().now += 16;
        s.step();
    }
}

/// 启动并等破壳走完(回到 idle)
pub(super) fn hatched() -> Shell<Fake> {
    let mut s = shell(fake());
    s.launch(None);
    run(&mut s, 1600);
    assert_eq!(s.brain().anim(), Anim::Idle, "破壳 1.4 秒后该回到 idle");
    s.platform().calls.clear();
    s
}

pub(super) fn ev(s: &mut Shell<Fake>, e: Event) {
    s.handle(Msg::Event(e));
}
