//! 动作:脑会做的每一件事,以及每个动作各阶段的衔接。
//!
//! 与迁移前的 Mac 实现(Behavior.swift)逐函数对应;所有差异都在注释里写明"与原实现的差异"。
//! 原来写在不计其数闭包里的 `done` 回调,这里是 [`Brain::on_hold`] / [`Brain::on_move_done`] 里的具名续体。

use super::*;

// ───────── 启动 / 显示 / 隐藏 ─────────

impl Brain {
    pub(crate) fn launch(&mut self, saved: Option<Point>) {
        if self.launched {
            return;
        }
        self.launched = true;
        if !self.scr().is_usable() {
            return;
        }
        // 记住的位置还能用就回到那里,否则右下角
        let origin = match saved {
            Some(p) => {
                let c = self.clamp_origin(p);
                let mid = Point::new(c.x + SIZE / 2.0, c.y + SIZE / 2.0);
                if self.scr().visible.contains(mid) {
                    c
                } else {
                    self.bottom_right()
                }
            }
            None => self.bottom_right(),
        };
        self.teleport(origin);
        self.hatch_in();
    }

    /// 显示:破壳而出
    pub(crate) fn hatch_in(&mut self) {
        if self.dnd {
            return; // 勿扰中:鸟绝不盖全屏
        }
        self.begin_action();
        self.on_screen = true;
        self.enter(Anim::Egg);
        self.emit(Command::Cue(Cue::Hatch));
        self.hold(1.4, HoldNext::Finish);
    }

    pub(crate) fn toggle_visibility(&mut self) {
        if self.on_screen {
            self.fall_away();
        } else {
            let o = self.bottom_right();
            self.teleport(o);
            self.hatch_in();
        }
    }

    /// 隐藏:死掉 → 自由落体掉出屏幕
    pub(crate) fn fall_away(&mut self) {
        if !self.scr().is_usable() {
            self.on_screen = false;
            return;
        }
        self.begin_action();
        self.enter(Anim::Dead);
        self.hold(0.3, HoldNext::FallGo);
    }

    // ───────── 交互 ─────────

    pub(crate) fn was_clicked(&mut self) {
        self.begin_action();
        self.emit(Command::Sound);
        self.enter(Anim::Happy);
        // 亲密度 +1(60 秒抚摸冷却;冷却内只害羞不计分)
        if self.growth_gate(false) {
            self.growth_add(1, false);
        }
        self.hold(0.8, HoldNext::Finish);
    }

    pub(crate) fn drag_begin(&mut self) {
        self.begin_action(); // 取消一切进行中的动作(拖拽优先级最高)
        self.leave_perch(); // 被拿起来了,脱离栖枝
        self.dragging = true;
        self.enter(Anim::Idle);
    }

    pub(crate) fn drag_end(
        &mut self,
        origin: Point,
        snap_y: f64,
        snap_win: Option<u64>,
        snap_rect: Option<Rect>,
        airborne: bool,
    ) {
        self.dragging = false;
        self.pos = origin;
        if !self.scr().is_usable() {
            self.finish();
            return;
        }
        let feet = origin.y + FEET_FROM_TOP;
        // 吸附:脚在表面 ±70 内 → 吸到精确位置(太高会头超屏的不吸)
        if (snap_y - feet).abs() <= 70.0 && !self.would_overshoot(snap_y) {
            let o = self.clamp_perch(Point::new(origin.x, snap_y - FEET_FROM_TOP));
            self.teleport(o);
            if let (Some(id), Some(r)) = (snap_win, snap_rect) {
                self.set_perch(id, r);
            }
            if self.rng.below(100) < 8 {
                self.start_puff(); // 落地小概率炸毛(被吓一跳)
                return;
            }
            self.enter(Anim::Idle);
            self.busy = false;
            self.schedule_think();
            return;
        }
        // 超出吸附范围:空中飞远 / 已踩表面就落下
        if airborne {
            self.start_fly(300.0);
        } else {
            self.finish();
        }
    }

    /// 召唤过来:飞到光标处
    pub(crate) fn call_over(&mut self) {
        let s = self.scr();
        if !s.is_usable() {
            return;
        }
        self.growth_add(1, false); // 召唤互动 +1
        self.begin_action();
        self.enter(Anim::Fly);
        let target = self.clamp_origin(Point::new(
            self.world.cursor.x - SIZE / 2.0,
            s.ground() - s.visible.h * 0.55 - SIZE,
        ));
        self.face(target.x > self.pos.x);
        self.branch_if_needed(target);
        self.move_to(target, 1.0, Path::Flight, MoveNext::Finish);
    }

    // ───────── 走 ─────────

    pub(crate) fn start_walk(&mut self) {
        if !self.scr().is_usable() {
            self.finish();
            return;
        }
        let s = self.scr();
        let on_win = self.perch.is_some();
        let wid = self.perch.as_ref().map(|p| p.id);
        self.begin_action();
        self.clear_perch_keep_tracking(); // 走 = 自己移动,脱离栖枝;窗口还在不在,走完靠 World::perched_rect 判断
        self.enter(Anim::Walk);
        let dir = if self.rng.coin() { 1.0 } else { -1.0 };
        let dist = self.rr(80.0, 200.0);
        let start_x = self.pos.x;
        let raw = start_x + dir * dist;
        let mut lo_x = s.visible.x + 8.0;
        let mut hi_x = s.visible.x + s.visible.w - SIZE - 8.0;
        if let Some(b) = self.world.perched_rect {
            lo_x = b.x;
            hi_x = b.x.max(b.right() - SIZE);
        }
        let target_x = clamp_val(raw, lo_x, hi_x);
        if (target_x - start_x).abs() < 20.0 {
            self.finish();
            return;
        }
        // 想走更远但到窗口边了 → 走完飞走
        let hit_edge = on_win && (raw < lo_x || raw > hi_x);
        self.face(target_x > start_x);
        let dur = (target_x - start_x).abs() / 70.0;
        self.move_to(
            Point::new(target_x, self.pos.y), // 表面是平的:行走时高度不变
            dur.max(0.6),
            Path::Linear,
            MoveNext::AfterWalk { on_win, win: wid, fly_off: hit_edge },
        );
    }

    /// 走完:在窗口上走到边 → 飞走;窗口没了 → 飞走;否则留下
    pub(crate) fn after_walk(&mut self, on_win: bool, win: Option<u64>, fly_off: bool) {
        match (on_win, win, self.world.perched_rect) {
            (true, Some(id), Some(r)) if !fly_off => {
                self.set_perch(id, r);
                self.finish();
            }
            (true, Some(_), _) => {
                self.leave_perch();
                if self.rng.coin() {
                    self.start_perch_window();
                } else {
                    self.start_fly(300.0);
                }
            }
            _ => self.finish(), // 本来就不在窗口上,没在跟踪
        }
    }

    // ───────── 飞 ─────────

    /// 随机挪窝。`min_dist`:目标点离当前位置的最小距离(被赶走时给大值,别停在原地附近)
    pub(crate) fn start_fly(&mut self, min_dist: f64) {
        let s = self.scr();
        if !s.is_usable() {
            self.finish();
            return;
        }
        self.begin_action();
        self.enter(Anim::Fly);
        let o = self.pos;
        let mut tx = o.x;
        let mut ty = o.y;
        // 要求最小距离时最多重试 8 次直到够远
        for _ in 0..8 {
            tx = self.rr(s.min_x() + 8.0, (s.min_x() + 9.0).max(s.max_x() - 8.0));
            ty = if self.rng.coin() { s.visible.y } else { s.ground() - FEET_FROM_TOP };
            if ((tx - o.x).powi(2) + (ty - o.y).powi(2)).sqrt() >= min_dist {
                break;
            }
        }
        let dest = self.clamp_origin(Point::new(tx, ty));
        self.face(dest.x > o.x);
        self.branch_if_needed(dest);
        let air_poop_at = if self.rng.below(100) < 35 {
            let d = self.rr(0.3, 0.7);
            Some(self.t + self.scaled_ms(d))
        } else {
            None
        };
        self.move_with(dest, 1.3, Path::Flight, MoveNext::Finish, air_poop_at);
    }

    /// 低空快飞掠过
    pub(crate) fn start_dart(&mut self) {
        let s = self.scr();
        if !s.is_usable() {
            self.finish();
            return;
        }
        self.begin_action();
        self.enter(Anim::Fly);
        let to_left = self.rng.coin();
        let tx = if to_left { s.visible.x + 20.0 } else { s.visible.x + s.visible.w - SIZE - 20.0 };
        self.face(!to_left);
        let dest = Point::new(tx, self.pos.y);
        self.branch_if_needed(dest);
        self.move_to(dest, 0.55, Path::Linear, MoveNext::Finish);
    }

    // ───────── 捕鱼 / 觅食 ─────────

    /// 俯冲捕鱼(招牌):自然轨迹上顶 → 悬停 → 直下俯冲 → 叼鱼飞回 → 吞
    pub(crate) fn start_fish(&mut self) {
        let s = self.scr();
        if !s.is_usable() {
            self.finish();
            return;
        }
        if self.rng.below(100) < 25 {
            self.start_forage(); // 25% 变体:地面觅食
            return;
        }
        self.begin_action();
        let target_x = self.rr(s.min_x() + 120.0, (s.min_x() + 121.0).max(s.max_x() + 40.0));
        self.face(target_x > self.pos.x + SIZE / 2.0);
        self.enter(Anim::Fly);
        self.move_to(Point::new(target_x - SIZE / 2.0, s.visible.y), 1.0, Path::Flight, MoveNext::Hover { target_x });
    }

    /// 觅食回巢:飞落地 → 连啄叼虫 → 飞上高处 → 吞 → 满足
    pub(crate) fn start_forage(&mut self) {
        let s = self.scr();
        if !s.is_usable() {
            self.finish();
            return;
        }
        self.begin_action();
        self.leave_perch();
        self.enter(Anim::Fly);
        let tx = self.rr(s.visible.x + 40.0, (s.visible.x + 41.0).max(s.max_x() - 40.0));
        let dest = self.clamp_origin(Point::new(tx, s.ground() - FEET_FROM_TOP));
        self.face(dest.x > self.pos.x);
        self.move_to(dest, 1.1, Path::Flight, MoveNext::ForagePeck);
    }

    // ───────── 原地动作 ─────────

    /// 鸣唱。`broadcast`:对唱广播只留给机器自发 / 远程应答;用户主动唱(菜单)不联动邻居
    pub(crate) fn start_sing(&mut self, broadcast: bool) {
        self.begin_action();
        self.enter(Anim::Sing);
        // 音符从头上方出,左右随朝向
        self.emit(Command::Effect(Effect::Notes { offset: self.head_offset(110.0, 50.0, 34.0) }));
        self.emit(Command::Sound);
        if broadcast && self.world.settings.lan_enabled && self.world.settings.lan_duet {
            self.emit(Command::LanSendPeep);
        }
        self.hold_rand(1.2, 1.6, HoldNext::Finish);
    }

    /// 栖枝守候探头
    pub(crate) fn start_watch(&mut self) {
        self.begin_action();
        self.enter(Anim::Watch);
        self.hold_rand(1.4, 2.2, HoldNext::Finish);
    }

    /// 日光浴:斜上方出现照射的太阳;鸟在顶部时贴顶
    pub(crate) fn start_sun(&mut self) {
        let s = self.scr();
        if !s.is_usable() {
            self.finish();
            return;
        }
        self.begin_action();
        self.enter(Anim::Sun);
        let dur = self.rr(3.0, 5.0);
        let t = self.pos;
        let prefer_right = t.x + SIZE / 2.0 < s.w / 2.0;
        let sx = clamp_val(t.x + SIZE / 2.0 + if prefer_right { 92.0 } else { -92.0 }, 70.0, s.w - 70.0);
        // 头顶上方 64;顶部不够就贴顶(太阳在状态栏层,按全屏算)
        let sy = (t.y - 64.0).max(70.0);
        self.emit(Command::Effect(Effect::Sun { at: Point::new(sx, sy), dur_ms: (dur * 1000.0) as i64 }));
        self.hold(dur, HoldNext::Finish);
    }

    /// 啄屏幕:先叫一声,再连啄几次;啄裂则每啄让裂纹长大
    pub(crate) fn start_peck(&mut self) {
        self.begin_action();
        self.emit(Command::Sound);
        let count = 3 + self.rng.below(3);
        let crack = self.rng.below(100) < 12;
        self.hold(0.25, HoldNext::PeckBurst { remaining: count, crack });
    }

    pub(crate) fn peck_burst(&mut self, remaining: u32, crack: bool) {
        self.enter(Anim::Peck); // 啄的时候不叫
        if crack {
            let t = self.pos;
            let bx = if self.facing_right { 156.0 } else { 4.0 };
            self.emit(Command::PeckCrack { at: Point::new(t.x + bx, t.y + 88.0) });
        }
        if remaining > 1 {
            self.hold(0.3, HoldNext::PeckBurst { remaining: remaining - 1, crack });
        } else if crack && self.rng.below(100) < 25 {
            self.start_puff(); // 啄裂屏幕:被自己吓一跳
        } else {
            self.finish();
        }
    }

    /// 打盹。时长随昼夜:白天 5–9 秒小盹,深夜 40–80 秒长睡
    pub(crate) fn start_nap(&mut self) {
        self.begin_action();
        self.enter(Anim::Sleep);
        self.start_zzz();
        let (lo, hi) = nap_seconds(self.world.hour as i32);
        self.hold_rand(lo, hi, HoldNext::FinishIfSleep);
    }

    /// 吃完鱼后延时拉屎(现实时间,不受动画速度影响;被任何新动作取消)
    pub(crate) fn schedule_poop(&mut self, secs: f64) {
        self.poop_at = Some(self.t + (secs * 1000.0) as i64);
    }

    pub(crate) fn start_poop(&mut self) {
        if self.dnd {
            return;
        }
        if !self.on_screen {
            self.finish();
            return;
        }
        self.begin_action();
        self.enter(Anim::Poop);
        let at = self.butt(self.pos, 102.0);
        self.hold(0.5, HoldNext::PoopDrop { at });
    }

    /// 炸毛:受惊
    pub(crate) fn start_puff(&mut self) {
        if !self.can_act() || !self.scr().is_usable() {
            return;
        }
        self.begin_action();
        self.emit(Command::Sound);
        self.emit(Command::Effect(Effect::Mood { mood: Mood::Anger, offset: self.head_offset(80.0, 80.0, 44.0) }));
        self.enter(Anim::Puff);
        self.hold(0.9, HoldNext::Finish);
    }

    /// 喂鱼:eat(自带叼鱼帧)→ happy;冷却内只播吃不给分
    pub(crate) fn feed_fish(&mut self) {
        if !self.can_act() {
            return;
        }
        if self.growth_gate(true) {
            self.growth_add(crate::growth::FEED_GAIN, false);
        }
        self.begin_action();
        self.enter(Anim::Eat);
        self.emit(Command::Sound);
        self.hold(1.4, HoldNext::HappyThen { secs: 0.7 });
    }

    // ───────── 停到窗口上 ─────────

    /// 飞到最前面那个普通窗口的上沿(太高 / 没有就飞走)
    pub(crate) fn start_perch_window(&mut self) {
        if !self.scr().is_usable() {
            self.finish();
            return;
        }
        let token = self.next_token();
        self.emit(Command::QueryPerch { token });
        self.awaiting = Some(Awaiting { token, kind: AwaitKind::Perch, since: self.t });
    }

    pub(crate) fn perch_found(&mut self, token: u32, perch: Option<PerchInfo>) {
        let kind = match &self.awaiting {
            Some(a) if a.token == token => a.kind,
            _ => return, // 期间被别的动作打断:结果作废
        };
        self.awaiting = None;
        let s = self.scr();
        if !s.is_usable() {
            self.finish();
            return;
        }
        // 窗台太高 → 脚踩上去鸟头会超屏顶 → 不停这个窗口
        let usable = perch.filter(|p| !self.would_overshoot(p.rect.y));
        match kind {
            AwaitKind::Perch => match usable {
                Some(p) => {
                    self.begin_action();
                    self.enter(Anim::Fly);
                    let target = self.clamp_perch(Point::new(p.rect.mid_x() - SIZE / 2.0, p.rect.y - FEET_FROM_TOP));
                    self.face(target.x > self.pos.x);
                    self.move_to(target, 1.1, Path::Flight, MoveNext::PerchLand { perch: p });
                    self.emit(Command::TrackWindow { id: Some(p.id) });
                }
                None if perch.is_some() => self.start_fly(300.0),
                None => self.finish(),
            },
            AwaitKind::Retreat => match usable {
                Some(p) => {
                    self.enter(Anim::Fly);
                    let target = self.clamp_perch(Point::new(p.rect.mid_x() - SIZE / 2.0, p.rect.y - FEET_FROM_TOP));
                    self.face(target.x > self.pos.x);
                    self.move_to(target, 1.1, Path::Flight, MoveNext::RetreatLand { perch: p });
                    self.emit(Command::TrackWindow { id: Some(p.id) });
                }
                // 没有可栖窗口:原地躲(栖枝 / 地面同样成立)
                None => self.play_hide(),
            },
        }
    }

    // ───────── 天气 ─────────

    pub(crate) fn weather_updated(&mut self, snap: Option<WeatherNow>) {
        let Some(snap) = snap else {
            // 空档(天气关闭 / 查询失败静默降级):无系数,行为与从前一致;恢复后不从旧档算迁移
            self.weather = None;
            self.wx = None;
            self.last_weather_main = None;
            return;
        };
        let mut f = weather_factors(snap.main, snap.hot, snap.cold);
        if !snap.alert_ids.is_empty() {
            f.overall *= 0.3; // 预警生效:整体低活跃直至解除
        }
        self.weather = Some(snap.clone());
        self.wx = Some(f);
        self.weather_transition(&snap);
        self.alert_transition(&snap);
    }

    /// 状态迁移彩蛋:对比上次缓存主档,只触发一次(2 小时冷却)
    pub(crate) fn weather_transition(&mut self, snap: &WeatherNow) {
        let Some(prev) = self.last_weather_main else {
            self.last_weather_main = Some(snap.main);
            return;
        };
        self.last_weather_main = Some(snap.main);
        if prev == snap.main {
            return;
        }
        use WeatherKind::*;
        let egg = if matches!(prev, RainLight | RainHeavy) && matches!(snap.main, Sunny | Overcast) {
            Some((Egg::RainStop, EggAct::Shake)) // 雨停转晴:抖水出关
        } else if !matches!(prev, SnowLight | SnowHeavy) && matches!(snap.main, SnowLight | SnowHeavy) {
            Some((Egg::FirstSnow, EggAct::Watch)) // 初雪:好奇张望
        } else if snap.main == Thunder {
            Some((Egg::Thunder, EggAct::Retreat)) // 雷暴来袭:飞栖窗躲雨
        } else {
            None
        };
        if let Some((egg, act)) = egg {
            self.fire_egg(egg, act);
        }
    }

    /// 预警事件层(和风源专属):按 ID 去重,首现中断动作躲藏,全部解除播 happy 出关
    pub(crate) fn alert_transition(&mut self, snap: &WeatherNow) {
        let has_new = snap.alert_ids.iter().any(|id| !self.last_alert_ids.contains(id));
        if has_new {
            self.emit(Command::Log(c"weather: 预警首现"));
            self.fire_egg(Egg::AlertAppear, EggAct::Retreat);
        } else if !self.last_alert_ids.is_empty() && snap.alert_ids.is_empty() {
            self.emit(Command::Log(c"weather: 预警全部解除"));
            self.fire_egg(Egg::AlertClear, EggAct::Shake);
        }
        self.last_alert_ids = snap.alert_ids.clone();
    }

    /// 彩蛋执行口:2 小时冷却;隐藏 / 勿扰不表演。冷却只在真正演出时占
    /// (否则勿扰 / 隐藏期间发生的彩蛋既不演出又吃掉冷却 = 事件凭空丢失)。
    fn fire_egg(&mut self, egg: Egg, act: EggAct) {
        if let Some(at) = self.egg_at.get(&egg) {
            if self.t.saturating_sub(*at) < 2 * 3600 * 1000 {
                return;
            }
        }
        if !self.can_act() {
            return;
        }
        self.egg_at.insert(egg, self.t);
        self.emit(Command::Log(match egg {
            Egg::RainStop => c"weather: 彩蛋 rainStop 触发",
            Egg::FirstSnow => c"weather: 彩蛋 firstSnow 触发",
            Egg::Thunder => c"weather: 彩蛋 thunder 触发",
            Egg::AlertAppear => c"weather: 彩蛋 alertAppear 触发",
            Egg::AlertClear => c"weather: 彩蛋 alertClear 触发",
        }));
        match act {
            EggAct::Shake => self.weather_shake(),
            EggAct::Watch => self.start_watch(),
            EggAct::Retreat => self.weather_retreat(),
        }
    }

    /// 躲雨:中断当前动作 → 飞栖窗(太高 / 没有就原地上方)→ 躲雨 hide 数秒
    pub(crate) fn weather_retreat(&mut self) {
        if !self.can_act() || !self.scr().is_usable() {
            return;
        }
        self.begin_action(); // 中断进行中的动作链
        let token = self.next_token();
        self.emit(Command::QueryPerch { token });
        self.awaiting = Some(Awaiting { token, kind: AwaitKind::Retreat, since: self.t });
    }

    pub(crate) fn play_hide(&mut self) {
        // 环境动画:躲雨时天上要有雨(光躲不打雨不行)
        self.emit(Command::Effect(Effect::Rain));
        self.enter(Anim::Hide);
        self.hold_rand(5.0, 9.0, HoldNext::Finish);
    }

    /// 雨停转晴 / 预警解除:抖水(带水珠粒子)→ happy 出关
    pub(crate) fn weather_shake(&mut self) {
        if !self.can_act() {
            return;
        }
        self.begin_action();
        self.enter(Anim::Shake);
        self.emit(Command::Sound);
        self.emit(Command::Effect(Effect::Droplets));
        self.hold(1.4, HoldNext::ShakeDone);
    }

    /// 寒颤(冷副档生效时的插播;不动权重,纯演出)
    pub(crate) fn weather_shiver(&mut self) {
        if !self.can_act() || !self.scr().is_usable() {
            return;
        }
        self.begin_action();
        self.emit(Command::Effect(Effect::Mood { mood: Mood::Snowflake, offset: self.head_offset(80.0, 80.0, 44.0) }));
        // 雪天环境动画:当前天气是雪 → 天上飘雪幕
        if self.weather.as_ref().is_some_and(|w| matches!(w.main, WeatherKind::SnowLight | WeatherKind::SnowHeavy)) {
            self.emit(Command::Effect(Effect::Snow));
        }
        self.enter(Anim::Shiver);
        self.hold(1.6, HoldNext::Finish);
    }

    // ───────── 成长 ─────────

    /// 主动来访:飞到光标附近看用户一眼
    pub(crate) fn affection_visit(&mut self) {
        let s = self.scr();
        if !s.is_usable() {
            self.finish();
            return;
        }
        self.begin_action();
        self.enter(Anim::Fly);
        // 光标侧偏一点(不来 exact 位置,停在旁边看)
        let tx = self.world.cursor.x + self.rr(-160.0, 160.0);
        let tx = clamp_val(tx, s.visible.x + 40.0, s.visible.x + s.visible.w - SIZE - 40.0);
        let ty = s.ground() - s.visible.h * self.rr(0.35, 0.6) - SIZE;
        let dest = self.clamp_origin(Point::new(tx, ty));
        self.face(dest.x > self.pos.x);
        self.branch_if_needed(dest);
        self.move_to(dest, 1.2, Path::Flight, MoveNext::AffectionWatch);
    }

    /// 访客飞过(壳的访客服务播放,不占本鸟动作)
    pub(crate) fn visitor_event(&mut self) {
        if !self.scr().is_usable() {
            return;
        }
        self.emit(Command::Log(c"growth: 访客飞过"));
        self.emit(Command::Visitor(Visitor::Pass { name: None, theme: None }));
        // 访客停稳后壳回报 VisitorSettled、本鸟应答;万一壳那边没回报(演出被掐),
        // 到点照常想下一个动作,鸟不能就此停摆(与原实现的差异:原实现完全依赖回调)
        if !self.busy && self.think_at.is_none() {
            self.schedule_think();
        }
    }

    /// 满级孵化彩蛋:下蛋 → 蛋摇摆 → 小鸟绕飞告别 → happy
    pub(crate) fn growth_hatch_event(&mut self) {
        if !self.can_act() || !self.scr().is_usable() {
            return;
        }
        self.growth.mark_hatched();
        self.emit(Command::Growth(self.growth.clone()));
        self.emit(Command::Log(c"growth: 满级孵化彩蛋"));
        self.begin_action();
        self.enter(Anim::Poop); // 蹲姿(复用 poop 的用力体态,不下屎)
        self.hold(1.2, HoldNext::EggLay);
    }

    // ───────── 勿扰 / 睡眠 / 恢复 ─────────

    /// 全屏应用:静默隐身——不播任何动画(动画本身也会盖在视频上)
    pub(crate) fn enter_dnd(&mut self) {
        self.dnd = true;
        self.dragging = false; // 拖拽中进勿扰:mouseUp 已随窗口 orderOut 丢失,不清则树枝永不再现
        self.begin_action();
        self.user_sleeping = false;
        self.emit(Command::Mute(true));
        self.emit(Command::StopSounds);
        if let Some(p) = self.perch.as_mut() {
            p.check_on = false; // 隐身鸟上的遮挡判定会触发 startFly → 行为循环复活 + 特效盖全屏
        }
        self.busy = false;
        self.emit(Command::Cue(Cue::DndEnter));
    }

    pub(crate) fn exit_dnd(&mut self) {
        self.dnd = false;
        self.emit(Command::Mute(false));
        self.emit(Command::Cue(Cue::DndExit));
        self.busy = false;
        self.finish();
    }

    /// 用户离开(锁屏 / 系统睡眠)→ 入睡。
    /// - 系统睡眠:进程将挂起,无条件停掉一切待办,防唤醒时密集补发堆出特效卡死(历史顽疾)。
    /// - 锁屏:进程继续,打断当前动作即可;屏幕黑,不飘 zzz。
    pub(crate) fn sleep_for_user_absence(&mut self, system_sleep: bool) {
        let already = self.user_sleeping;
        if system_sleep {
            self.suspend();
        } else if !already {
            self.begin_action(); // 首次锁屏:取消进行中的飞 / 走
            if let Some(p) = self.perch.as_mut() {
                p.check_on = false; // 鸟静止,停栖窗检查
            }
        }
        self.user_sleeping = true; // 标志在 begin_action / suspend 之后设,避免入睡误触发惊醒
        self.emit(Command::Mute(true));
        self.emit(Command::StopSounds);
        self.enter(Anim::Sleep);
    }

    /// 用户回来(解锁 / 系统唤醒)→ 赖床随机 2–4 秒后醒来。
    /// 赖床期间用户点击 / 菜单操作会走 begin_action 惊醒打断。
    pub(crate) fn wake_from_user_absence(&mut self) {
        if !self.user_sleeping {
            return;
        }
        self.suspended = false;
        if self.dnd {
            // 勿扰中唤醒:窗口隐藏着,只清睡眠状态——zzz / 恢复会把鸟画到全屏视频上
            self.user_sleeping = false;
            self.emit(Command::Mute(false));
            self.busy = false;
            self.enter(Anim::Idle);
            return;
        }
        if let Some(p) = self.perch.as_mut() {
            p.grace_until = self.t + 6000; // 唤醒宽限 6 秒:系统层级稳定要几秒
            p.bad_streak = 0;
        }
        if !self.on_screen {
            // 鸟隐藏着(fallAway 后)不能复活:否则隐形鸟继续拉屎 / 唱歌出幽灵特效
            self.user_sleeping = false;
            self.emit(Command::Mute(false));
            self.busy = false;
            self.enter(Anim::Idle);
            return;
        }
        // 解锁必恢复逐帧动画:锁屏路径停过它,此前正常解锁没人恢复 → 贴图冻在最后一帧
        self.emit(Command::Cue(Cue::ResumeFrames));
        self.enter(Anim::Sleep);
        self.start_zzz();
        self.hold_rand(2.0, 4.0, HoldNext::WakeUp);
    }

    /// 系统睡眠前彻底暂停:清掉所有待办,不再排任何新的东西。
    pub(crate) fn suspend(&mut self) {
        self.cancel_pending(); // 相当于代际 bump:所有进行中的等待 / 移动作废
        self.busy = true; // 防止唤醒瞬间就触发 think
        if let Some(p) = self.perch.as_mut() {
            p.check_on = false;
        }
        self.dragging = false; // 合盖瞬间可能正拖着鸟:mouseUp 丢失,不清则永久卡住
        self.suspended = true;
    }

    /// 熔断恢复(看门狗):解除 sleep 标志 + 回 idle + 排 think
    pub(crate) fn force_idle(&mut self) {
        self.user_sleeping = false;
        self.suspended = false;
        self.emit(Command::Mute(false));
        if let Some(p) = self.perch.as_mut() {
            p.win_moving = false; // 熔断时若用户正拖栖窗,标志可能卡住 → think 永久推迟
        }
        self.begin_action();
        self.anim = Anim::Idle;
        self.emit(Command::Anim(Anim::Idle));
        self.busy = false;
        if self.on_screen {
            self.schedule_think();
        }
        if let Some(p) = self.perch.as_mut() {
            p.check_on = true;
        }
    }

    // ───────── 局域网小鸟 ─────────

    /// 对唱应答:邻居叫了一声 → 本鸟回一声 + 音符(轻量,不打断进行中的动作)
    pub(crate) fn lan_answer_peep(&mut self) {
        if !self.can_act() {
            return;
        }
        self.emit(Command::Sound);
        let dx = if self.facing_right { 40.0 } else { -40.0 };
        self.emit(Command::Effect(Effect::Notes { offset: Point::new(SIZE / 2.0 + dx, 40.0) }));
    }

    /// 邻居来串门:访客演出带名牌 + 穿对方自己的皮肤
    pub(crate) fn lan_visit(&mut self, name: String, theme: String) {
        if !self.can_act() {
            return;
        }
        self.emit(Command::Toast(Toast::Visit(name.clone())));
        let theme = if theme.is_empty() { None } else { Some(theme) };
        self.emit(Command::Visitor(Visitor::Pass { name: Some(name), theme }));
    }

    /// 收到邻居送的鱼:喂鱼演出 + 亲密度 +2
    pub(crate) fn lan_fish_gift(&mut self, name: String) {
        if !self.can_act() {
            return;
        }
        self.emit(Command::Toast(Toast::FishGift(name)));
        self.growth_add(2, false);
        self.begin_action();
        self.enter(Anim::Eat);
        self.emit(Command::Sound);
        self.hold(1.4, HoldNext::HappyThen { secs: 0.7 });
    }

    /// 串门离家:飞出屏幕 → 挂起 → 4 秒后从边缘飞回并 callOver。
    /// 期间 `on_screen = false`(菜单 / 勿扰守卫自然生效);离家期间进了勿扰,回家每 2 秒重试,
    /// 最长约 60 秒;用户手动「显示 / 隐藏」恢复则以用户为准。
    pub(crate) fn lan_visit_depart(&mut self) {
        if !self.can_act() || !self.scr().is_usable() {
            return;
        }
        self.begin_action();
        self.enter(Anim::Fly);
        let s = self.scr();
        let from_left = self.rng.coin();
        let end_x = if from_left { s.visible.x - SIZE } else { s.visible.x + s.visible.w + 4.0 };
        self.face(end_x > self.pos.x + SIZE / 2.0); // 朝出口方向飞
        // 与原实现一致:目标 y 取窗口中线(离家途中略上抬)
        self.move_to(
            Point::new(end_x, self.pos.y - SIZE / 2.0),
            0.6,
            Path::Linear,
            MoveNext::AwayGone { from_left },
        );
    }

    pub(crate) fn visit_return(&mut self, from_left: bool, tries: u32) {
        if tries == 0 || self.dnd || self.on_screen {
            return; // 已被用户恢复 = 让位
        }
        let s = self.scr();
        if !s.is_usable() {
            return;
        }
        let x = if from_left { s.visible.x + 8.0 } else { s.visible.x + s.visible.w - SIZE - 8.0 };
        let y = s.ground() - s.visible.h * 0.45 - SIZE;
        self.teleport(Point::new(x, y));
        self.on_screen = true;
        self.emit(Command::Cue(Cue::Return));
        self.emit(Command::Log(c"lan: 串门回家"));
        self.call_over(); // 回来直接飞到你身边
    }

    // ───────── 续体 ─────────

    pub(super) fn on_hold(&mut self, next: HoldNext) {
        match next {
            HoldNext::Finish => self.finish(),
            HoldNext::FinishIfSleep => {
                if self.anim == Anim::Sleep {
                    self.finish();
                }
            }
            HoldNext::HappyThen { secs } => {
                self.enter(Anim::Happy);
                self.hold(secs, HoldNext::Finish);
            }
            HoldNext::ShakeDone => {
                if self.anim == Anim::Shake {
                    self.enter(Anim::Happy);
                    self.hold(0.8, HoldNext::Finish);
                }
            }
            HoldNext::Dive { target_x } => {
                self.enter(Anim::Dive);
                let s = self.scr();
                self.move_to(
                    Point::new(target_x - SIZE / 2.0, s.ground() - SIZE),
                    0.45,
                    Path::Linear,
                    MoveNext::Splash { target_x },
                );
            }
            HoldNext::FishEaten => {
                self.finish();
                let after = self.rr(4.0, 7.0);
                self.schedule_poop(after);
            }
            HoldNext::PeckBurst { remaining, crack } => self.peck_burst(remaining, crack),
            HoldNext::PoopDrop { at } => {
                self.emit(Command::DropPoop { at });
                self.hold(0.4, HoldNext::Finish);
            }
            HoldNext::FallGo => {
                let x = self.pos.x;
                let y = self.scr().ground() + 400.0;
                self.move_to(Point::new(x, y), 0.85, Path::Linear, MoveNext::FallDone);
            }
            HoldNext::WakeUp => {
                if self.user_sleeping {
                    self.user_sleeping = false;
                    self.emit(Command::Mute(false));
                    if let Some(p) = self.perch.as_mut() {
                        p.check_on = true;
                    }
                    self.finish();
                }
            }
            HoldNext::EggLay => {
                // 蛋从屁股后边出来(和拉屎同侧同高)
                self.emit(Command::Visitor(Visitor::EggWobble { at: self.butt(self.pos, 110.0) }));
                self.enter(Anim::Watch); // 盯着自己的蛋
                self.hold(2.6, HoldNext::EggFly);
            }
            HoldNext::EggFly => {
                // 小鸟从蛋的坐标破壳飞出
                self.emit(Command::Visitor(Visitor::ChildFlight { from: self.butt(self.pos, 110.0) }));
                self.enter(Anim::Happy);
                self.emit(Command::Sound);
                self.hold(1.4, HoldNext::Finish);
            }
            HoldNext::AffectionDone => {
                if self.growth.stage() >= 3 {
                    self.emit(Command::Sound); // 亲近以上:叫一声打招呼
                }
                self.enter(Anim::Happy);
                self.hold(0.6, HoldNext::Finish);
            }
            HoldNext::ForageUp => {
                if self.anim == Anim::Dead {
                    return;
                }
                let s = self.scr();
                if !s.is_usable() {
                    self.finish();
                    return;
                }
                let px = self.rr(s.visible.x + 30.0, (s.visible.x + 31.0).max(s.max_x() - 30.0));
                let dest2 = self.clamp_origin(Point::new(px, s.visible.y)); // 屏顶树枝
                self.face(dest2.x > self.pos.x);
                self.branch_if_needed(dest2);
                self.enter(Anim::Fly);
                self.move_to(dest2, 1.0, Path::Flight, MoveNext::ForageSwallow);
            }
            HoldNext::AwayRetry { .. } => {
                // 走 on_away,不该到这里;留着是为了让 match 穷尽
            }
        }
    }

    /// 离家在外的回家重试到点:勿扰中每 2 秒再试,最长约 60 秒;否则尝试回家
    pub(super) fn on_away(&mut self, next: HoldNext) {
        let HoldNext::AwayRetry { from_left, tries } = next else { return };
        if self.dnd {
            if tries > 0 {
                let until = self.t + 2000;
                self.away = Some(Hold { until, next: HoldNext::AwayRetry { from_left, tries: tries - 1 } });
            }
            return;
        }
        // 与原实现的差异:用户不在(锁屏 / 系统睡眠)时不在黑屏上把鸟放出来——原实现只看勿扰,
        // 锁屏期间到点照样回家,还会被 callOver 惊醒、解除静音接着活动。这里每 2 秒看一次,
        // 不消耗重试次数(用户离开多久都该等到他回来)。
        if self.user_sleeping || self.suspended {
            let until = self.t + 2000;
            self.away = Some(Hold { until, next: HoldNext::AwayRetry { from_left, tries } });
            return;
        }
        self.visit_return(from_left, tries);
    }

    pub(super) fn on_move_done(&mut self, next: MoveNext) {
        match next {
            MoveNext::Finish => self.finish(),
            MoveNext::AfterWalk { on_win, win, fly_off } => self.after_walk(on_win, win, fly_off),
            MoveNext::Hover { target_x } => {
                self.enter(Anim::Hover);
                self.hold(0.7, HoldNext::Dive { target_x });
            }
            MoveNext::Splash { target_x } => {
                self.enter(Anim::FlyFish);
                let s = self.scr();
                self.emit(Command::Effect(Effect::Splash { at: Point::new(target_x, s.ground() - 8.0) }));
                let perch_x = self.rr(s.visible.x + 30.0, (s.visible.x + 31.0).max(s.max_x() - 30.0));
                let perch_y = if self.rng.coin() { s.visible.y } else { s.ground() - FEET_FROM_TOP };
                let dest = self.clamp_origin(Point::new(perch_x, perch_y));
                self.face(perch_x > self.pos.x);
                self.branch_if_needed(dest);
                self.move_to(dest, 0.95, Path::Linear, MoveNext::EatFish);
            }
            MoveNext::EatFish => {
                self.enter(Anim::Eat);
                self.emit(Command::Sound);
                self.growth_add(1, false); // 自发捕鱼成功 +1
                self.hold(1.1, HoldNext::FishEaten);
            }
            MoveNext::PerchLand { perch } => {
                let rect = self.world.perched_rect.unwrap_or(perch.rect);
                self.set_perch(perch.id, rect);
                self.finish();
            }
            MoveNext::RetreatLand { perch } => {
                let rect = self.world.perched_rect.unwrap_or(perch.rect);
                self.set_perch(perch.id, rect);
                self.play_hide();
            }
            MoveNext::AffectionWatch => {
                self.enter(Anim::Watch); // 看你一眼
                self.hold(1.3, HoldNext::AffectionDone);
            }
            MoveNext::ForagePeck => {
                self.enter(Anim::Forage); // 啄两下 → 叼虫
                self.hold(1.8, HoldNext::ForageUp);
            }
            MoveNext::ForageSwallow => {
                self.enter(Anim::Forage); // 仰头吞咽帧
                self.hold(0.9, HoldNext::HappyThen { secs: 0.6 });
            }
            MoveNext::FallDone => {
                // on_screen 到此才落账:动画途中被点击 / 拖拽 / 锁屏打断时,鸟可见存活但"官方不可见"
                // 会导致勿扰永不进入 / 唤醒不恢复
                self.on_screen = false;
                self.emit(Command::Cue(Cue::Hidden));
                self.busy = false;
            }
            MoveNext::AwayGone { from_left } => {
                if self.dnd {
                    return;
                }
                self.on_screen = false;
                self.emit(Command::Cue(Cue::Away));
                self.emit(Command::Log(c"lan: 串门离家(4s 后回来)"));
                let until = self.t + 4000;
                self.away = Some(Hold { until, next: HoldNext::AwayRetry { from_left, tries: 30 } });
            }
        }
    }
}

/// 天气彩蛋触发什么
enum EggAct {
    Shake,
    Watch,
    Retreat,
}
