//! 舞台窗的建立与握手(`poop` 画阴影 / 树枝 / 屎 / 特效 / 访客,`crack` 画裂纹)。
//!
//! 顺序是踩出来的,别改:
//! 1. 窗口**藏着**建出来。WebView2 对隐藏窗不保证加载页面,可"建在屏外"靠不住:tao 建窗时只采用落在某块
//!    显示器范围内的起点,其余回退成 CW_USEDEFAULT——窗口一直是在默认位置可见地出生的。出生这一刻只能靠隐藏;
//! 2. 设成点击穿透并**读回确认**(全屏置顶窗不穿透会吞掉整屏点击;那条设置路经 tauri 转手后返回值恒为 Ok,
//!    确认只能读窗口样式)。确认之前绝不显示;连续失败 → 继续藏着、不标就绪,退避后再试;
//! 3. 穿透已确认,窗口已经点不到了:这时才真挪到屏外(建窗之后的挪动没有回退)并显示——页面要亮着才肯加载、
//!    才会报 `child-ready`;屏外意味着加载的白闪全程看不见;
//! 4. 等子页面报 `child-ready`(上限过了只放行窗口归位，事件继续等待监听就绪);
//! 5. 发 `stage-origin` 与主题(页面靠原点把 body 平移回虚拟桌面原点)——页面在听之后发才接得住;
//! 6. 归位(一次移动),按外面的最新意图显隐,收敛层级。
//!
//! 显示只有一扇门:外面想要的可见性(`want`)且握手走完(`ready`)。没走完时的隐藏请求记下、走完那一刻兑现;
//! 隐藏随时可以。握手线程与壳线程都会动窗口,所以显隐靠 [`reconcile`] 收敛到最新意图,谁后做完谁对齐;
//! 窗口调用永远在锁外。状态机 [`Handshake`]、握手流程 [`handshake`] 与节奏 [`Policy`] 是纯逻辑,系统调用都经
//! [`Port`](任何平台可测);真机那一段只在 Windows 上存在。

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::geom::PRect;

/// 屏外待命点离桌面原点多远(物理像素)
const OFFSCREEN_X: i32 = 30_000;

/// 舞台包围盒:逻辑量(建窗 API 只收逻辑量)+ 物理原点(归位要用物理,免 DPI 漂移)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub px: i32,
    pub py: i32,
}

/// 所有显示器【工作区】的并集。用工作区而不是整屏:整屏覆盖的置顶窗会被 Windows 当成全屏应用
/// (任务栏被压到最低层级、建窗时闪白、舞台自己被卷到普通窗口后面)。逻辑量按第一块显示器的缩放算。
/// `mons`:(整屏, 工作区, DPI)。
pub fn bbox_from(mons: &[(PRect, PRect, u32)]) -> BBox {
    let Some((_, work0, dpi0)) = mons.first() else {
        return BBox { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0, px: 0, py: 0 };
    };
    let sc = super::geom::scale_safe(*dpi0 as f64 / 96.0);
    let mut x0 = work0.x;
    let mut y0 = work0.y;
    let mut x1 = work0.right();
    let mut y1 = work0.bottom();
    for (_, w, _) in mons.iter().skip(1) {
        x0 = x0.min(w.x);
        y0 = y0.min(w.y);
        x1 = x1.max(w.right());
        y1 = y1.max(w.bottom());
    }
    BBox { x: x0 / sc, y: y0 / sc, w: (x1 - x0) / sc, h: (y1 - y0) / sc, px: x0.round() as i32, py: y0.round() as i32 }
}

#[cfg(any(windows,test))]
fn desktop_pixels(mons: &[(PRect,PRect,u32)]) -> (u32,u32) {
    let b=bbox_from(mons);
    let scale=mons.first().map(|m|super::geom::scale_safe(m.2 as f64/96.)).unwrap_or(1.);
    ((b.w*scale).round().max(1.) as u32, (b.h*scale).round().max(1.) as u32)
}

// ───────── 握手:纯逻辑 ─────────

/// 握手的节奏。真机用 [`Policy::REAL`];测试把它缩到毫秒级,配假时钟
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// 一轮握手里设穿透的尝试次数
    pub attempts: u32,
    /// 每次设完等它生效的上限(主线程是异步处理的)
    pub settle: Duration,
    /// 读回的间隔
    pub poll: Duration,
    /// 两次尝试之间
    pub attempt_gap: Duration,
    /// 等页面报 child-ready 的上限:过了只让窗口归位，页面晚到由 `child_ready` 补发
    pub ready_wait: Duration,
    /// 等页面时每次最多睡多久(页面报 ready 会叫醒,这只是兜底)
    pub ready_slice: Duration,
    /// 失败后的退避:从这里起每次翻倍
    pub backoff_base: Duration,
    /// 退避上限
    pub backoff_max: Duration,
}

impl Policy {
    pub const REAL: Policy = Policy {
        attempts: 3,
        settle: Duration::from_secs(1),
        poll: Duration::from_millis(50),
        attempt_gap: Duration::from_millis(400),
        ready_wait: Duration::from_secs(3),
        ready_slice: Duration::from_millis(200),
        backoff_base: Duration::from_secs(2),
        backoff_max: Duration::from_secs(30),
    };

    /// 连续失败 n 次后等多久再试。`ensure` 每一拍都会被叫,不能它叫一次就试一次
    pub fn backoff(&self, failures: u32) -> Duration {
        let ms = (self.backoff_base.as_millis() as u64).saturating_mul(1u64 << failures.saturating_sub(1).min(16));
        Duration::from_millis(ms.min(self.backoff_max.as_millis() as u64))
    }
}

/// `ensure` 让调用方去做的事
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// 已经就绪,事件发给它不会丢
    Ready,
    /// 去建窗(主线程);建完调 [`Handshake::created`],失败调 [`Handshake::create_failed`]
    Create,
    /// 起握手线程;结束时调 [`Handshake::shake_done`] 或 [`Handshake::shake_failed`]
    Shake,
    /// 在建 / 在握手 / 退避中:等着
    Wait,
}

/// 一个舞台窗的握手状态。壳线程、主线程、握手线程都会碰,所以外面总包一把锁
#[derive(Debug)]
pub struct Handshake {
    /// 窗口建出来了(藏着)
    exists: bool,
    /// 建窗请求已发出(主线程还没回)
    creating: bool,
    /// 握手线程在跑(同一时刻只有一个)
    shaking: bool,
    /// 子页面报了 child-ready(监听挂好了)
    listening: bool,
    /// 握手全部走完:穿透已确认、窗口已归位
    ready: bool,
    /// 外面想要的可见性;真窗口显示与否 = want && ready。新舞台默认要显示——壳从不说"建一个藏着的舞台",
    /// 它只在勿扰 / 锁屏时说藏(裂纹是第一次啄屏时才建的,之前没人跟它说过话;默认藏会让首次裂纹永远看不见)
    want: bool,
    /// 显隐意图的序号:每变一次 +1。做完一个窗口动作要对一次——对不上说明动作期间意图又变了
    ticket: u64,
    /// 上次失败的时刻与连续失败次数(退避用;None = 没失败过)
    failed: Option<(Instant, u32)>,
    /// 仅在页面应当可见时计时。窗口存在不代表 WebView2 仍在收事件。
    last_signal: Option<Instant>,
    reloads: u8,
    policy: Policy,
}

fn backing_off(st: &Handshake, now: Instant) -> bool {
    st.failed.map_or(false, |(at, n)| now.duration_since(at) < st.policy.backoff(n))
}

impl Handshake {
    pub const fn new() -> Handshake {
        Handshake::with_policy(Policy::REAL)
    }

    pub const fn with_policy(policy: Policy) -> Handshake {
        Handshake { exists: false, creating: false, shaking: false, listening: false, ready: false, want: true, ticket: 0, failed: None,
            last_signal: None, reloads: 0, policy }
    }

    /// 外面问"好了没、下一步做什么"。可以从任何线程调
    pub fn ensure(&mut self, now: Instant) -> Next {
        if self.ready {
            // 握手超时只代表窗口可归位。若页面尚未挂监听，裂纹还得留在壳的有界队列里。
            return if self.listening { Next::Ready } else { Next::Wait };
        }
        // 刚失败过(建窗 / 投递 / 握手):退避期内什么都不派
        if !self.creating && !self.shaking && backing_off(self, now) {
            return Next::Wait;
        }
        if !self.exists {
            return if self.creating { Next::Wait } else { self.creating = true; Next::Create };
        }
        if !self.shaking {
            self.shaking = true;
            return Next::Shake;
        }
        Next::Wait
    }

    /// 同上,但先看窗口还在不在(`present` 由调用方查系统)。已就绪的窗口也会被收走(页面崩了 / 被谁关了):
    /// 不在了就归零——重建、重新确认穿透。不然拿一个不存在的"就绪"会一直返回 true,舞台从此全灭
    pub fn ensure_present(&mut self, now: Instant, present: bool) -> Next {
        if self.ready && !present {
            self.gone();
        }
        self.ensure(now)
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// 主线程建好了窗(藏着)
    pub fn created(&mut self) {
        self.exists = true;
        self.creating = false;
    }

    /// 建窗失败 / 建窗请求发不出去:复位并记一笔,退避后下一次 `ensure` 再试
    pub fn create_failed(&mut self, now: Instant) {
        self.creating = false;
        self.failed = Some((now, self.failures().saturating_add(1)));
    }

    /// 子页面报了 child-ready。返回 true = 握手早已走完它才来:之前发的原点 / 主题它没接着,调用方补发
    pub fn child_ready(&mut self) -> bool {
        let late = self.ready;
        self.listening = true;
        self.last_signal = Some(Instant::now());
        late
    }

    /// 心跳不能替代完成注册后的 child-ready，尤其不能让旧页面的在途消息解除等待。
    fn heartbeat(&mut self, now: Instant) {
        if self.listening && self.should_show() {
            self.last_signal = Some(now);
            self.reloads = 0;
        }
    }

    /// 首次加载给足 45 秒。运行中的页面允许错过多个心跳。每次恢复最多重试三次，
    /// 依次间隔 45、90、180 秒。恢复显示或收到了持续心跳后才重置预算。
    fn claim_reload(&mut self, now: Instant) -> bool {
        if !self.should_show() || self.reloads >= 3 {
            return false;
        }
        let delay = if self.listening { 90 } else { 45 << self.reloads };
        let since = *self.last_signal.get_or_insert(now);
        if now.saturating_duration_since(since) < Duration::from_secs(delay) {
            return false;
        }
        self.listening = false;
        self.last_signal = Some(now);
        self.reloads += 1;
        true
    }

    /// 已确认过的穿透位也可能被系统收回。保留页面注册，撤销窗口就绪资格。
    fn refuse_show(&mut self, now: Instant) {
        if self.ready {
            self.ready = false;
            self.ticket = self.ticket.wrapping_add(1);
            self.shake_failed(now);
        }
    }

    pub fn is_listening(&self) -> bool {
        self.listening
    }

    /// 握手失败(穿透没生效):窗口继续藏着、不标就绪;记一笔,退避后再试
    pub fn shake_failed(&mut self, now: Instant) {
        self.shaking = false;
        self.failed = Some((now, self.failures().saturating_add(1)));
    }

    /// 握手走完(穿透已确认、窗口已归位)。返回此刻外面想不想显示——接着由 [`reconcile`] 按最新意图把窗口对齐
    pub fn shake_done(&mut self) -> bool {
        let was = self.ready && self.want;
        self.shaking = false;
        self.ready = true;
        self.last_signal = Some(Instant::now());
        self.failed = None;
        if !was {
            self.ticket = self.ticket.wrapping_add(1);
        }
        self.want
    }

    /// 窗口没了:归零(想要的可见性留着),下一次 `ensure` 重建、重新握手
    pub fn gone(&mut self) {
        let was = self.ready && self.want;
        self.exists = false;
        self.creating = false;
        self.shaking = false;
        self.listening = false;
        self.ready = false;
        self.last_signal = None;
        self.reloads = 0;
        if was {
            self.ticket = self.ticket.wrapping_add(1);
        }
    }

    /// 外面要显示(`show`)或隐藏。返回此刻要不要真的去显示——没走完握手的显示请求只记账,
    /// 窗口绝不提前回到桌面;隐藏不用问,调用方直接调
    pub fn want_show(&mut self, show: bool) -> bool {
        if self.want != show {
            self.want = show;
            self.last_signal = show.then(Instant::now);
            self.reloads = 0;
            if self.ready {
                self.ticket = self.ticket.wrapping_add(1);
            }
        }
        self.ready && show
    }

    /// 此刻窗口该不该显示
    pub fn should_show(&self) -> bool {
        self.ready && self.want
    }

    /// 显隐意图的序号(做完窗口动作之后对一次)
    pub fn ticket(&self) -> u64 {
        self.ticket
    }

    /// 连续失败了几次
    pub fn failures(&self) -> u32 {
        self.failed.map_or(0, |(_, n)| n)
    }
}

fn lock(st: &Mutex<Handshake>) -> MutexGuard<'_, Handshake> {
    st.lock().unwrap_or_else(|e| e.into_inner())
}

/// 握手要碰系统的那几下。真机是 tauri + Win32;测试给假的
pub trait Port {
    fn now(&self) -> Instant;
    /// 等一会儿(页面报 ready 可以把它叫醒)
    fn sleep(&mut self, d: Duration);
    fn log(&mut self, line: &str);
    /// 请求设穿透(true = 点不到)。返回只说明请求发没发出去,生效与否要读回
    fn set_click_through(&mut self, on: bool) -> Result<(), String>;
    /// 读回:窗口此刻是不是真的点击穿透
    fn click_through(&self) -> bool;
    /// 挪窗(物理像素)
    fn set_position(&mut self, x: i32, y: i32);
    /// 显示 / 隐藏(可能要等主线程,所以调用期间不能持有状态锁)
    fn set_shown(&mut self, shown: bool);
    /// 页面在听之后才许发:舞台原点与当前主题
    fn announce(&mut self);
}

/// 设穿透并读回确认。每次都先翻到反面再翻回来:tao 只写"变了"的旗标,它缓存的已是 true 时再设 true 不写样式,
/// 读回就永远读不到。投递失败算这次没成(不空等)。返回 false = 这一轮的尝试都用了还是没生效
fn confirm_click_through<P: Port>(port: &mut P, policy: &Policy) -> bool {
    for attempt in 1..=policy.attempts {
        let posted = port.set_click_through(false).is_ok() && port.set_click_through(true).is_ok();
        if posted {
            let until = port.now() + policy.settle;
            while !port.click_through() {
                if port.now() >= until {
                    break;
                }
                port.sleep(policy.poll);
            }
            if port.click_through() {
                return true;
            }
        }
        if attempt < policy.attempts {
            port.sleep(policy.attempt_gap);
        }
    }
    false
}

/// 按外面的最新意图把窗口显隐收敛到位。读意图时记下序号,调窗口(**不持锁**:窗口调用可能要等主线程,
/// 主线程若反过来等这把锁就死锁了),做完再对序号——对不上说明动作期间意图又变了(另一个动作方已经按新意图
/// 动过手),按最新的再做一遍,直到做完的那一下对应的就是最新意图。握手线程与壳线程都走这一套,谁后做完谁对齐。
/// 只核对一次是不够的:纠正动作自己也可能落在更新的意图后面
pub fn reconcile<P: Port>(st: &Mutex<Handshake>, port: &mut P) {
    loop {
        let (show, ticket) = {
            let g = lock(st);
            (g.should_show(), g.ticket())
        };
        port.set_shown(show);
        if lock(st).ticket() == ticket {
            return;
        }
    }
}

/// 握手全程,在握手线程上跑。`home` 是归位点(物理像素)。返回 false = 这轮没成(只有穿透确认会失败):
/// 窗口还藏着,调用方记失败、退避。`st` 是这个舞台的状态(页面的 child-ready 从它读)
pub fn handshake<P: Port>(st: &Mutex<Handshake>, port: &mut P, home: (i32, i32)) -> bool {
    let policy = lock(st).policy;
    if !confirm_click_through(port, &policy) {
        port.set_shown(false);
        return false;
    }
    // 窗口已经点不到了:真挪到屏外,再显示(页面要亮着才肯加载;屏外的白闪看不见)
    port.set_position(home.0 - OFFSCREEN_X, home.1);
    port.set_shown(true);
    // 等页面报 child-ready:它接得住之后发的原点与主题
    let deadline = port.now() + policy.ready_wait;
    while !lock(st).is_listening() {
        let left = deadline.saturating_duration_since(port.now());
        if left.is_zero() {
            port.log(&format!("页面 {} 毫秒没报 child-ready,窗口先归位，事件待页面就绪", policy.ready_wait.as_millis()));
            break;
        }
        port.sleep(left.min(policy.ready_slice));
    }
    let listening_at_announce = lock(st).is_listening();
    port.announce();
    // 屏外预热期间若收到勿扰或锁屏，先隐藏再归位，避免亮着的舞台在桌面闪现一帧。
    if !lock(st).want { port.set_shown(false); }
    port.set_position(home.0, home.1);
    // 就绪了。此刻显示与否 = want && ready,按最新意图收敛(握手期间外面可能改过主意)
    let just_listening = {
        let mut g = lock(st);
        g.shake_done();
        !listening_at_announce && g.is_listening()
    };
    // If the page registered between the timed-out announcement and the
    // ready transition, neither the first announce nor the late path saw it.
    if just_listening { port.announce(); }
    reconcile(st, port);
    true
}

#[cfg(windows)]
mod imp {
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

    use super::{desktop_pixels, bbox_from, handshake, lock, reconcile, Handshake, Next, Port};

    static POOP: Mutex<Handshake> = Mutex::new(Handshake::new());
    static CRACK: Mutex<Handshake> = Mutex::new(Handshake::new());
    /// 子页面报 child-ready 的叫醒(两个舞台共用;各自的状态各查各的)
    static LISTEN: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

    fn stage(label: &str) -> &'static Mutex<Handshake> {
        if label == "crack" {
            &CRACK
        } else {
            &POOP
        }
    }

    /// 舞台名只有两个:换成静态的,建窗请求与握手线程才拿得走
    fn canonical(label: &str) -> &'static str {
        if label == "crack" {
            "crack"
        } else {
            "poop"
        }
    }

    fn bbox() -> super::BBox {
        bbox_from(&crate::windows::monitors())
    }

    /// 真机的窗口:tauri + Win32
    struct Win<'a> {
        app: &'a AppHandle,
        w: tauri::WebviewWindow,
        label: &'static str,
    }

    impl Port for Win<'_> {
        fn now(&self) -> Instant {
            Instant::now()
        }
        fn sleep(&mut self, d: Duration) {
            let _ = LISTEN.0.lock().map(|g| LISTEN.1.wait_timeout(g, d)).map(|_| ());
        }
        fn log(&mut self, line: &str) {
            crate::kflog::kflog(&format!("stage: {} {line}", self.label));
        }
        fn set_click_through(&mut self, on: bool) -> Result<(), String> {
            // A retry can follow a partially completed show. Never toggle the
            // real style off while the transparent desktop window is visible.
            if !on && self.w.is_visible().unwrap_or(true) {
                let _ = self.w.hide();
                if self.w.is_visible().unwrap_or(true) {
                    return Err("stage not confirmed hidden".into());
                }
            }
            self.w.set_ignore_cursor_events(on).map_err(|e| e.to_string())
        }
        fn click_through(&self) -> bool {
            self.w.hwnd().map(|h| crate::windows::click_through_on(h.0 as isize)).unwrap_or(false)
        }
        fn set_position(&mut self, x: i32, y: i32) {
            let _ = self.w.set_position(tauri::PhysicalPosition::new(x, y));
        }
        fn set_shown(&mut self, shown: bool) {
            apply_visible(self.app, &self.w, self.label, shown);
        }
        fn announce(&mut self) {
            let b = bbox();
            announce(self.app, self.label, (b.px, b.py));
        }
    }

    /// 确保舞台建好、页面在听、**穿透已确认**。false = 还没好,此刻发给它的事件会丢(调用方自己决定要不要补)。
    /// 可以从任何线程调:建窗在主线程做,握手在自己的线程,这里只派活
    pub fn ensure(app: &AppHandle, label: &str) -> bool {
        let st = stage(label);
        let next = {
            let mut g = lock(st);
            // 已就绪的窗口被收走了:归零重建、重新确认穿透(查窗口只是查表,不等主线程)
            let present = g.is_ready() && app.get_webview_window(label).is_some();
            g.ensure_present(Instant::now(), present)
        };
        let label = canonical(label);
        match next {
            Next::Ready => true,
            Next::Create => {
                request_create(app, st, label);
                false
            }
            Next::Shake => {
                start_shake(app, label);
                false
            }
            Next::Wait => false,
        }
    }

    /// 显示 / 隐藏。显示的门只有一扇:外面想要且握手走完。没走完的显示请求只记账,走完那一刻由握手线程兑现;
    /// 隐藏随时可以。真动窗口走 `reconcile`(与握手线程并发时收敛到最新意图)
    pub fn set_visible(app: &AppHandle, label: &str, show: bool) {
        let st = stage(label);
        if !lock(st).want_show(show) && show {
            return;   // 没就绪:意图已记下,窗口还在握手线程手里,走完那一刻由它兑现
        }
        let Some(w) = app.get_webview_window(label) else { return };
        let mut port = Win { app, w, label: canonical(label) };
        reconcile(st, &mut port);
    }

    /// 子页面报了 child-ready(setup 里的事件监听调)。握手都走完了才报来的,原点与主题补发一遍
    pub fn child_ready(app: &AppHandle, label: &str) {
        if !matches!(label, "poop" | "crack") { return; }
        let late = lock(stage(label)).child_ready();   // 这把锁在语句末就放开:下面不嵌套着拿 LISTEN
        crate::kflog::kflog(&format!("stage: {label} child-ready late={late}"));
        let _ = LISTEN.0.lock().map(|_g| LISTEN.1.notify_all());
        if late {
            let b = bbox();
            announce(app, label, (b.px, b.py));
            repaint(label);
        }
    }

    fn repaint(label: &str) {
        use super::super::Msg;
        if let Some(shell) = crate::shell() {
            shell.send(if label == "crack" { Msg::CrackReady } else { Msg::StageRepaint });
        }
    }

    pub fn heartbeat(label: &str) {
        if matches!(label, "poop" | "crack") {
            lock(stage(label)).heartbeat(Instant::now());
        }
    }

    /// Called by the existing watchdog. No polling per frame, no work for the
    /// lazy crack window until requested, and no reload during sleep or DND.
    pub fn maintain(app: &AppHandle) {
        for label in ["poop", "crack"] {
            let st = stage(label);
            let (check, retry) = {
                let g = lock(st);
                (g.should_show(), g.want && !g.ready && g.failed.is_some())
            };
            if !check {
                if retry { ensure(app, label); }
                continue;
            }
            let Some(w) = app.get_webview_window(label) else {
                ensure(app, label);
                continue;
            };
            // A surviving HWND does not guarantee the WS_EX flags survived.
            let mut port = Win { app, w, label };
            if !port.click_through() {
                refuse(&port.w, label);
                continue;
            }
            if !port.w.is_visible().unwrap_or(false) {
                reconcile(st, &mut port);
                if lock(st).should_show() {
                    port.announce();
                    repaint(label);
                }
                continue;
            }
            let reload = lock(st).claim_reload(Instant::now());
            if reload {
                let submitted = port.w.reload().is_ok();
                port.log(&format!("page unresponsive, reload submitted={submitted}"));
            }
        }
    }

    fn refuse(w: &tauri::WebviewWindow, label: &str) {
        lock(stage(label)).refuse_show(Instant::now());
        // Do not leave an input-blocking overlay behind on a failed post.
        // A fresh hidden window can be rebuilt by ensure() on the next retry.
        if w.hide().is_err() || w.is_visible().unwrap_or(true) {
            let _ = w.destroy();
        }
        crate::kflog::kflog(&format!("stage: {label} refused show {}", crate::windows::stage_style(w)));
    }

    /// 把窗口真的显示到桌面上 / 藏起来。显示必须走 tauri 的 `show()`(wry 会恢复 WebView2 控制器可见性 =
    /// 恢复渲染),随后 NOACTIVATE + TOPMOST 补位(不二次抢焦点),收敛层级
    fn apply_visible(app: &AppHandle, w: &tauri::WebviewWindow, label: &str, show: bool) {
        if show {
            // 每次重新显示都检查实际位，尤其是锁屏或勿扰返回后。穿透丢失时保持隐藏。
            if !w.hwnd().is_ok_and(|h| crate::windows::click_through_on(h.0 as isize)) || w.show().is_err() {
                refuse(w, label);
                return;
            }
            if !w.hwnd().is_ok_and(|h| crate::windows::click_through_on(h.0 as isize)) {
                refuse(w, label);
                return;
            }
            crate::windows::show_no_activate(w);
            crate::assert_z(app);
        } else {
            let _ = w.hide();
        }
    }

    /// 页面在听之后才许发:舞台原点(只发给这一个舞台——两个舞台各自握手,广播会让先就绪的那个被后者的原点改写)
    /// 与所有事件一样传物理坐标，由舞台自己的 DPR 换算，多屏时不假设与主屏相同。
    fn announce(app: &AppHandle, label: &str, origin: (i32, i32)) {
        let _ = app.emit_to(label, "stage-origin", serde_json::json!({ "x": origin.0, "y": origin.1 }));
    }

    fn request_create(app: &AppHandle, st: &'static Mutex<Handshake>, label: &'static str) {
        let app2 = app.clone();
        if app.run_on_main_thread(move || create(&app2, label, st)).is_err() {
            crate::kflog::kflog(&format!("stage: {label} 建窗请求发不到主线程,退避后再试"));
            lock(st).create_failed(Instant::now());
        }
    }

    /// 主线程:建窗(藏着建——tao 会把屏外起点回退成默认位置,出生这一刻只能靠隐藏)。建好就接着握手,不等下一次 `ensure`
    fn create(app: &AppHandle, label: &'static str, st: &'static Mutex<Handshake>) {
        if app.get_webview_window(label).is_none() {
            let b = bbox();
            let class = app.get_webview_window("main").ok_or_else(|| "missing main window".to_string())
                .and_then(|w| crate::windows::stage_class(&w));
            let class = match class {
                Ok(name) => name,
                Err(e) => {
                    crate::kflog::kflog(&format!("stage: {label} register class failed: {e}"));
                    lock(st).create_failed(Instant::now());
                    return;
                }
            };
            let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("{label}.html").into()))
                .window_classname(class)
                .visible(false)
                .transparent(true)
                .decorations(false)
                .always_on_top(true)
                .resizable(false)
                .skip_taskbar(true)
                .focused(false)
                .focusable(false)
                .shadow(false)
                .inner_size(b.w.max(1.0), b.h.max(1.0))
                .build();
            match built {
                Ok(w) => crate::kflog::kflog(&format!("stage: {label} hidden {:.0}x{:.0} {}", b.w, b.h, crate::windows::stage_style(&w))),
                Err(e) => {
                    // 失败留痕 + 记一笔退避(舞台丢了 = 树枝 / 阴影 / 屎全灭,不能静默;也不能每拍重试刷屏)
                    crate::kflog::kflog(&format!("stage: 建 {label} 失败:{e},退避后再试"));
                    lock(st).create_failed(Instant::now());
                    return;
                }
            }
        }
        lock(st).created();
        if lock(st).ensure(Instant::now()) == Next::Shake {
            start_shake(app, label);
        }
    }

    /// 起握手线程。同一时刻只有一条:`shaking` 是在锁里置位的,别的 `ensure` 看见就只等
    fn start_shake(app: &AppHandle, label: &'static str) {
        let app = app.clone();
        let spawned = std::thread::Builder::new().name(format!("stage-{label}")).spawn(move || shake(&app, label));
        if spawned.is_err() {
            crate::kflog::kflog(&format!("stage: {label} 握手线程起不来,退避后再试"));
            lock(stage(label)).shake_failed(Instant::now());
        }
    }

    /// 握手在后台线程走:主线程不能等
    fn shake(app: &AppHandle, label: &'static str) {
        let st = stage(label);
        let Some(w) = app.get_webview_window(label) else {
            crate::kflog::kflog(&format!("stage: {label} 窗口不见了"));
            lock(st).gone();
            return;
        };
        let b = bbox();
        let mut port = Win { app, w, label };
        if handshake(st, &mut port, (b.px, b.py)) {
            if !lock(st).is_ready() { return; }
            // Reassert the physical desktop extent after the window moves to its home
            // monitor. Windows may have applied its new scale to the initial logical size.
            let (pw,ph) = desktop_pixels(&crate::windows::monitors());
            let _ = port.w.set_size(tauri::PhysicalSize::new(pw,ph));
            let shown = lock(st).should_show();
            if lock(st).is_listening() { repaint(label); }
            crate::kflog::kflog(&format!("stage: {label} ready {pw}x{ph} show={shown} {}", crate::windows::stage_style(&port.w)));
        } else {
            let wait = {
                let mut g = lock(st);
                g.shake_failed(Instant::now());
                g.policy.backoff(g.failures())
            };
            port.log(&format!("through failed {}, hidden, retry in {wait:?}", crate::windows::stage_style(&port.w)));
        }
    }
}

#[cfg(windows)]
pub use imp::{child_ready, ensure, heartbeat, maintain, set_visible};

/// 非 Windows:没有舞台窗
#[cfg(not(windows))]
pub fn child_ready(_app: &tauri::AppHandle, _label: &str) {}
#[cfg(not(windows))]
pub fn heartbeat(_label: &str) {}
#[cfg(not(windows))]
pub fn maintain(_app: &tauri::AppHandle) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// 节奏缩到毫秒级:假时钟拨一下就是一拍
    fn fast() -> Policy {
        Policy {
            attempts: 3,
            settle: Duration::from_millis(200),
            poll: Duration::from_millis(50),
            attempt_gap: Duration::from_millis(100),
            ready_wait: Duration::from_millis(1000),
            ready_slice: Duration::from_millis(100),
            backoff_base: Duration::from_millis(1000),
            backoff_max: Duration::from_millis(4000),
        }
    }

    const HOME: (i32, i32) = (1730, 906);

    /// 壳线程在握手线程"调窗口阻塞"的当口改了意图、也动了手
    #[derive(Clone, Copy, Debug)]
    enum Outside {
        Show,
        Hide,
    }

    /// 假平台的窗口:记下每一下动作。`cached` 是 tao 的旗标缓存(同值不写);`dead_writes` / `dead_posts`
    /// 让接下来这么多次写入不生效 / 投递失败;`ready_at` 是页面报 child-ready 的时刻(窗口显示之后才会到);
    /// `during` 是每次显隐动作"阻塞期间"外面发生的事
    struct FakePort<'a> {
        st: &'a Mutex<Handshake>,
        now: Instant,
        seq: Vec<String>,
        cached: Option<bool>,
        bits: bool,
        dead_writes: u32,
        dead_posts: u32,
        shown: bool,
        ready_at: Option<Instant>,
        register_on_announce: bool,
        during: VecDeque<Outside>,
    }

    impl<'a> FakePort<'a> {
        fn new(st: &'a Mutex<Handshake>, now: Instant) -> FakePort<'a> {
            FakePort { st, now, seq: Vec::new(), cached: None, bits: false, dead_writes: 0, dead_posts: 0, shown: false, ready_at: None, register_on_announce: false, during: VecDeque::new() }
        }
        fn count(&self, needle: &str) -> usize {
            self.seq.iter().filter(|s| s.as_str() == needle).count()
        }
    }

    impl Port for FakePort<'_> {
        fn now(&self) -> Instant {
            self.now
        }
        fn sleep(&mut self, d: Duration) {
            self.now += d;
            // 页面只有在窗口显示之后才可能加载完、报 ready
            if self.shown && self.ready_at.is_some_and(|t| self.now >= t) {
                self.st.lock().unwrap().child_ready();
            }
        }
        fn log(&mut self, line: &str) {
            self.seq.push(format!("log({line})"));
        }
        fn set_click_through(&mut self, on: bool) -> Result<(), String> {
            if self.dead_posts > 0 {
                self.dead_posts -= 1;
                self.seq.push(format!("post-fail({on})"));
                return Err("FailedToSendMessage".into());
            }
            self.seq.push(format!("set({on})"));
            if self.cached == Some(on) {
                return Ok(());   // tao:旗标没变,不写样式
            }
            self.cached = Some(on);
            if self.dead_writes > 0 {
                self.dead_writes -= 1;
            } else {
                self.bits = on;
            }
            Ok(())
        }
        fn click_through(&self) -> bool {
            self.bits
        }
        fn set_position(&mut self, x: i32, y: i32) {
            self.seq.push(format!("move({x},{y})"));
        }
        fn set_shown(&mut self, shown: bool) {
            // 窗口调用期间不许持有状态锁(真机上它可能要等主线程)
            assert!(self.st.try_lock().is_ok(), "调窗口的时候持着状态锁");
            // 阻塞期间:壳线程改了意图、也动了手(它的动作先落地)。只发生在就绪之后——握手里屏外加载那一下显示不算
            if let Some(o) = self.during.front().copied().filter(|_| self.st.lock().unwrap().is_ready()) {
                self.during.pop_front();
                let show = matches!(o, Outside::Show);
                self.st.lock().unwrap().want_show(show);
                self.shown = show;
                self.seq.push(if show { "out-show".into() } else { "out-hide".into() });
            }
            // 握手线程这一下这才落地
            self.shown = shown;
            self.seq.push(if shown { "hs-show".into() } else { "hs-hide".into() });
        }
        fn announce(&mut self) {
            self.seq.push("announce".into());
            if std::mem::take(&mut self.register_on_announce) {
                assert!(!self.st.lock().unwrap().child_ready());
            }
        }
    }

    fn machine() -> Mutex<Handshake> {
        Mutex::new(Handshake::with_policy(fast()))
    }

    #[test]
    fn ready_between_timeout_and_home_gets_the_desktop_origin_again() {
        let st = machine();
        let t = Instant::now();
        built(&mut st.lock().unwrap(), t);
        let mut p = FakePort::new(&st, t);
        p.register_on_announce = true;
        assert!(handshake(&st, &mut p, HOME));
        assert_eq!(p.count("announce"), 2);
        assert_eq!(st.lock().unwrap().ensure(p.now), Next::Ready);
    }

    #[test]
    fn cold_child_recovers_with_bounded_reload_without_admitting_stale_events() {
        let mut g = Handshake::new();
        g.created();
        g.shake_done();
        let t = g.last_signal.unwrap();
        let at = |secs| t + Duration::from_secs(secs);
        assert!(!g.claim_reload(at(44)));
        assert!(g.claim_reload(at(45)));
        g.heartbeat(at(65));
        assert_eq!(g.ensure(at(70)), Next::Wait);
        assert!(!g.claim_reload(at(134)));
        assert!(g.claim_reload(at(135)));
        assert!(!g.claim_reload(at(314)));
        assert!(g.claim_reload(at(315)));
        assert!(!g.claim_reload(at(3600)));
        assert!(g.child_ready());
        assert_eq!(g.ensure(at(3601)), Next::Ready);
        assert!(!g.claim_reload(at(3800)), "ready alone cannot reset the reload budget");
        g.heartbeat(at(3801));
        assert!(!g.claim_reload(at(3890)));
        assert!(g.claim_reload(at(3891)));
        assert_eq!(g.ensure(at(3892)), Next::Wait);
    }

    #[test]
    fn hidden_stage_does_not_reload_and_stale_click_through_is_disarmed() {
        let mut g = Handshake::new();
        g.created();
        g.child_ready();
        g.shake_done();
        g.want_show(false);
        assert!(!g.claim_reload(Instant::now() + Duration::from_secs(7200)));
        assert!(g.want_show(true));
        let now = Instant::now();
        assert!(!g.claim_reload(now));
        g.refuse_show(now);
        assert!(!g.should_show());
        assert!(!g.want_show(true));
        assert_eq!(g.ensure(now), Next::Wait);
        assert_eq!(g.ensure(now + Duration::from_secs(2)), Next::Shake);
        assert_eq!(g.ensure(now + Duration::from_secs(4)), Next::Wait);
    }

    /// 一轮顺利的建窗:请求建 → 主线程建好 → 该起握手了
    fn built(sh: &mut Handshake, t: Instant) {
        assert_eq!(sh.ensure(t), Next::Create);
        sh.created();
        assert_eq!(sh.ensure(t), Next::Shake);
    }

    // ───────── 握手流程(假平台)─────────

    #[test]
    fn a_healthy_handshake_shows_off_screen_first_and_announces_only_once_the_page_listens() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        let mut p = FakePort::new(&st, t0);
        p.ready_at = Some(t0 + Duration::from_millis(300));
        assert!(handshake(&st, &mut p, HOME));
        // 穿透先翻反面再翻回来(破 tao 的同值缓存);确认之后才挪到屏外、才显示;页面报了 ready 才发原点;
        // 最后归位,按意图(默认要显示)再确认一次显隐
        assert_eq!(p.seq, vec!["set(false)", "set(true)", "move(-28270,906)", "hs-show", "announce", "move(1730,906)", "hs-show"], "{:?}", p.seq);
        assert_eq!(p.count("set(true)"), 1, "第一次就确认:不重试");
        assert!(p.shown, "没人跟它说过话的新舞台默认要显示(首次裂纹就是这样才看得见)");
        let mut g = st.lock().unwrap();
        assert!(g.ready && g.should_show());
        assert_eq!(g.ensure_present(t0, true), Next::Ready);
        // 等页面花了 300 毫秒(100 毫秒一拍的粒度),没白等满上限
        assert!(p.now - t0 >= Duration::from_millis(300) && p.now - t0 < fast().ready_wait, "{:?}", p.now - t0);
    }

    #[test]
    fn a_stale_tao_cache_is_defeated_by_toggling_before_reading_back() {
        // tao 缓存里已是 true、窗口样式里却没有那两位(上次写了没生效)。只再设一次 true 它不写,读回永远读不到
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        st.lock().unwrap().child_ready();
        let mut naive = FakePort::new(&st, t0);
        naive.cached = Some(true);
        for _ in 0..fast().attempts {
            naive.set_click_through(true).unwrap();
        }
        assert!(!naive.click_through(), "假平台复现 tao 的行为:同值再设,样式不写");
        // 握手每次先翻到反面再翻回来:第一次尝试就生效
        let mut p = FakePort::new(&st, t0);
        p.cached = Some(true);
        assert!(handshake(&st, &mut p, HOME));
        assert_eq!(&p.seq[..2], &["set(false)", "set(true)"]);
        assert_eq!(p.count("set(true)"), 1);
        assert!(p.bits);
    }

    #[test]
    fn click_through_that_never_takes_effect_keeps_the_window_hidden_and_gives_up_after_bounded_attempts() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        let mut p = FakePort::new(&st, t0);
        p.dead_writes = 100;
        assert!(!handshake(&st, &mut p, HOME));
        assert!(!p.shown, "没确认穿透:窗口一下都没显示过");
        assert_eq!((p.count("hs-show"), p.count("move"), p.count("announce")), (0, 0, 0), "{:?}", p.seq);
        assert_eq!((p.count("set(false)"), p.count("set(true)")), (3, 3), "恰好试了 3 次");
        // 3 次各等满 200 毫秒 + 中间 2 次各隔 100 毫秒:有界,不是无限等
        assert_eq!(p.now - t0, Duration::from_millis(800));
        let mut g = st.lock().unwrap();
        assert!(!g.ready && !g.should_show());
        assert!(!g.want_show(true), "谁来叫显示都不出来");
    }

    #[test]
    fn a_failed_post_counts_as_a_failed_attempt_instead_of_spinning() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        let mut p = FakePort::new(&st, t0);
        p.dead_posts = 100;
        assert!(!handshake(&st, &mut p, HOME));
        assert_eq!(p.seq, vec!["post-fail(false)", "post-fail(false)", "post-fail(false)", "hs-hide"], "{:?}", p.seq);   // 投递 false 就失败了,不再投 true
        // 投递失败不空等生效,只隔开重试:2 次 100 毫秒
        assert_eq!(p.now - t0, Duration::from_millis(200));
        assert!(!p.shown);
    }

    #[test]
    fn a_transient_miss_is_retried_within_the_round() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        st.lock().unwrap().child_ready();
        let mut p = FakePort::new(&st, t0);
        p.dead_writes = 2;   // 第一次尝试的两下写入都没生效
        assert!(handshake(&st, &mut p, HOME));
        assert_eq!((p.count("set(false)"), p.count("set(true)")), (2, 2), "第二次尝试成了");
        // 第一次等满 200 + 隔 100,第二次立刻生效
        assert_eq!(p.now - t0, Duration::from_millis(300));
        assert!(p.shown);
    }

    #[test]
    fn failure_then_recovery_waits_out_the_backoff_and_tries_a_fresh_round() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        // 第一轮:穿透怎么设都不生效
        let mut p = FakePort::new(&st, t0);
        p.dead_writes = 100;
        assert!(!handshake(&st, &mut p, HOME));
        st.lock().unwrap().shake_failed(p.now);
        assert!(!p.shown && !st.lock().unwrap().ready);
        // 退避期内 `ensure` 每拍被叫也只是等;退避到了再起一轮
        let t1 = p.now;
        let b = fast().backoff(1);
        assert_eq!(st.lock().unwrap().ensure(t1 + b - Duration::from_millis(1)), Next::Wait);
        assert_eq!(st.lock().unwrap().ensure(t1 + b), Next::Shake);
        // 第二轮:系统恢复了(样式写得进去),一次确认;记下的"要显示"这时兑现
        let mut q = FakePort::new(&st, t1 + b);
        q.ready_at = Some(t1 + b);
        assert!(handshake(&st, &mut q, HOME));
        assert!(q.shown && q.bits);
        assert_eq!(&q.seq[..4], &["set(false)", "set(true)", "move(-28270,906)", "hs-show"], "{:?}", q.seq);
        let mut g = st.lock().unwrap();
        assert!(g.ready && g.should_show());
        assert_eq!((g.failures(), g.ensure(t1)), (0, Next::Ready));
    }

    #[test]
    fn hiding_during_the_handshake_wins_over_the_default_show() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        // 握手中进了勿扰 / 锁屏
        assert!(!st.lock().unwrap().want_show(false));
        let mut p = FakePort::new(&st, t0);
        p.ready_at = Some(t0 + Duration::from_millis(100));
        assert!(handshake(&st, &mut p, HOME));
        // 页面照样加载(屏外显示过),收尾时按最新的意思藏起来
        assert_eq!(p.seq.last().unwrap(), "hs-hide", "{:?}", p.seq);
        let before_home = p.seq.iter().position(|s| s == "move(1730,906)").unwrap() - 1;
        assert_eq!(p.seq[before_home], "hs-hide");
        assert!(!p.shown && !st.lock().unwrap().should_show());
        // 退出勿扰:已就绪,立刻显示
        assert!(st.lock().unwrap().want_show(true));
    }

    #[test]
    fn a_page_that_reports_ready_late_still_gets_the_announcement_replayed() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        let mut p = FakePort::new(&st, t0);
        // 页面一直不报 ready:等满上限也放行(原点发了,但页面没接着)
        assert!(handshake(&st, &mut p, HOME));
        assert_eq!(p.now - t0, fast().ready_wait);
        assert_eq!(p.count("announce"), 1);
        assert!(p.seq.iter().any(|s| s.starts_with("log(页面")), "{:?}", p.seq);
        // 它终于报来了:第一次报 ready 时握手已经走完 → 返回 true,调用方据此补发原点与主题
        let mut g = st.lock().unwrap();
        assert_eq!(g.ensure_present(p.now, true), Next::Wait, "窗口已归位，但不能丢掉第一条裂纹");
        assert!(g.child_ready(), "迟到的 child-ready");
        assert_eq!(g.ensure_present(p.now, true), Next::Ready, "此时才可按序投递");
        assert!(g.child_ready(), "之后每报一次(页面重载过)都补发");
    }

    #[test]
    fn child_ready_before_the_end_is_not_treated_as_late() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        assert!(!st.lock().unwrap().child_ready(), "握手还在走:不补发,握手自己会发");
        let mut p = FakePort::new(&st, t0);
        assert!(handshake(&st, &mut p, HOME));
        assert_eq!(&p.seq[..5], &["set(false)", "set(true)", "move(-28270,906)", "hs-show", "announce"], "{:?}", p.seq);
        assert_eq!(p.now, t0, "页面早在听:一拍都不用等");
    }

    // ───────── 显隐的并发:收敛到最新意图 ─────────

    #[test]
    fn a_late_show_from_the_handshake_cannot_override_a_newer_hide() {
        // 验收复现:握手收尾的隐藏阻塞时外面要显示,握手纠正为显示,外面又要隐藏——握手的第二次显示落了地,
        // 把最新的隐藏盖掉。只核对一次挡不住;要对到"做完的那一下就是最新意图"
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        assert!(!st.lock().unwrap().want_show(false));   // 勿扰中
        let mut p = FakePort::new(&st, t0);
        p.ready_at = Some(t0);
        p.during = [Outside::Show, Outside::Hide].into();
        assert!(handshake(&st, &mut p, HOME));
        let tail: Vec<&str> = p.seq.iter().map(String::as_str).collect();
        let i = tail.iter().position(|s| *s == "out-show").unwrap();
        assert_eq!(&tail[i..], &["out-show", "hs-hide", "out-hide", "hs-show", "hs-hide"], "{:?}", p.seq);
        assert!(!p.shown, "最终按最新意图:藏着");
        assert!(!st.lock().unwrap().should_show());
    }

    #[test]
    fn a_late_hide_from_the_handshake_cannot_override_a_newer_show() {
        // 反过来一样:外面最终要显示,迟到的隐藏盖不掉
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        st.lock().unwrap().want_show(false);
        let mut p = FakePort::new(&st, t0);
        p.ready_at = Some(t0);
        p.during = [Outside::Show, Outside::Hide, Outside::Show].into();
        assert!(handshake(&st, &mut p, HOME));
        assert!(p.shown && st.lock().unwrap().should_show(), "{:?}", p.seq);
        assert_eq!(p.seq.last().unwrap(), "hs-show");
    }

    #[test]
    fn the_shell_side_also_converges_when_its_action_is_overtaken() {
        // 就绪之后壳线程自己动窗口(退出勿扰 → 显示),动作阻塞期间又进了勿扰(隐藏):壳线程这一方也要收敛
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        st.lock().unwrap().child_ready();
        let mut p = FakePort::new(&st, t0);
        assert!(handshake(&st, &mut p, HOME));
        p.seq.clear();
        assert!(!st.lock().unwrap().want_show(false));
        p.during = [Outside::Show, Outside::Hide].into();
        reconcile(&st, &mut p);
        assert!(!p.shown && !st.lock().unwrap().should_show(), "{:?}", p.seq);
        assert_eq!(p.seq.last().unwrap(), "hs-hide");
    }

    #[test]
    fn an_unchanged_intent_does_not_make_the_other_side_redo_its_work() {
        let st = machine();
        let t0 = Instant::now();
        built(&mut st.lock().unwrap(), t0);
        st.lock().unwrap().child_ready();
        let mut p = FakePort::new(&st, t0);
        assert!(handshake(&st, &mut p, HOME));
        let before = p.seq.len();
        // 同值的请求不改序号:没有多余的动作
        assert!(st.lock().unwrap().want_show(true));
        reconcile(&st, &mut p);
        assert_eq!(p.seq.len(), before + 1, "只做一次对齐,不打转");
        let t = st.lock().unwrap().ticket();
        st.lock().unwrap().want_show(true);
        assert_eq!(st.lock().unwrap().ticket(), t);
    }

    // ───────── 状态机 ─────────

    #[test]
    fn a_ready_window_that_vanishes_is_rebuilt_and_confirms_click_through_again() {
        // 验收复现:窗口就绪之后被收走,接下来 50 次 ensure 全返回 true、从不重建
        let t = Instant::now();
        let mut sh = Handshake::with_policy(fast());
        built(&mut sh, t);
        sh.child_ready();
        assert!(sh.shake_done());
        assert_eq!(sh.ensure_present(t, true), Next::Ready);
        assert_eq!(sh.ensure_present(t, false), Next::Create, "窗口没了:第一次就叫重建");
        for i in 1..50 {
            assert_eq!(sh.ensure_present(t, false), Next::Wait, "第 {i} 次:在建,等主线程;绝不是 Ready");
        }
        sh.created();
        assert_eq!(sh.ensure_present(t, true), Next::Shake, "重建之后重新握手、重新确认穿透");
        assert!(!sh.want_show(true), "新窗没确认穿透之前谁也叫不出来");
        sh.child_ready();
        assert!(sh.shake_done(), "想要的可见性留着:重建、握手完照样显示");
        assert_eq!(sh.ensure_present(t, true), Next::Ready);
    }

    #[test]
    fn show_and_hide_requests_during_the_handshake_are_remembered() {
        let t = Instant::now();
        let mut sh = Handshake::with_policy(fast());
        built(&mut sh, t);
        // 壳在启动那一拍要显示舞台(破壳 / 唤醒 / 退出勿扰都走这条):握手没走完,只记账
        assert!(!sh.want_show(true));
        assert!(!sh.want_show(false));
        assert!(!sh.shake_done(), "握手收尾时按最新的意思办:不出来");
        assert!(!sh.should_show());
        assert!(sh.want_show(true), "退出勿扰 / 唤醒:已就绪,立刻显示");
        assert!(sh.should_show());
    }

    #[test]
    fn only_one_handshake_runs_at_a_time_however_often_ensure_is_called() {
        let t = Instant::now();
        let mut sh = Handshake::with_policy(fast());
        assert_eq!(sh.ensure(t), Next::Create);
        // 建窗请求发出后、主线程还没回:每一拍都只是在等
        for _ in 0..50 {
            assert_eq!(sh.ensure(t), Next::Wait);
        }
        sh.created();
        assert_eq!(sh.ensure(t), Next::Shake);
        // 握手线程在跑的几秒里,壳每 33 毫秒叫一次:不再起第二条
        for i in 1..200 {
            assert_eq!(sh.ensure(t + Duration::from_millis(33 * i)), Next::Wait, "第 {i} 拍");
        }
        assert!(sh.shake_done());
        assert_eq!(sh.ensure(t), Next::Wait);
        sh.child_ready();
        assert_eq!(sh.ensure(t), Next::Ready);
    }

    #[test]
    fn a_failed_create_or_an_undeliverable_request_backs_off_before_retrying() {
        let t = Instant::now();
        let mut sh = Handshake::with_policy(fast());
        assert_eq!(sh.ensure(t), Next::Create);
        for _ in 0..10 {
            assert_eq!(sh.ensure(t), Next::Wait, "在建:等主线程");
        }
        sh.create_failed(t);   // 建窗失败 / 请求发不出去
        assert_eq!(sh.failures(), 1);
        // 退避期内每拍被叫也不再派活(不是每 33 毫秒重建一次、刷一屏日志)
        for i in 1..30 {
            assert_eq!(sh.ensure(t + Duration::from_millis(33 * i)), Next::Wait, "第 {i} 拍");
        }
        assert_eq!(sh.ensure(t + fast().backoff(1)), Next::Create, "退避到了:再试");
        // 再失败一次退避更久
        sh.create_failed(t + fast().backoff(1));
        assert_eq!(sh.ensure(t + fast().backoff(1) + fast().backoff(2) - Duration::from_millis(1)), Next::Wait);
        assert_eq!(sh.ensure(t + fast().backoff(1) + fast().backoff(2)), Next::Create);
    }

    #[test]
    fn a_failed_handshake_backs_off_and_recovers() {
        let t = Instant::now();
        let mut sh = Handshake::with_policy(fast());
        built(&mut sh, t);
        sh.shake_failed(t);
        // 唤醒 / 退出勿扰来叫显示:窗口没确认穿透,谁来都不出来
        assert!(!sh.want_show(true));
        assert_eq!(sh.ensure(t + fast().backoff(1) - Duration::from_millis(1)), Next::Wait);
        assert_eq!(sh.ensure(t + fast().backoff(1)), Next::Shake, "退避到了:再试一次");
        sh.child_ready();
        assert!(sh.shake_done(), "这次成了:记下的\"要显示\"兑现");
        assert_eq!((sh.failures(), sh.ensure(t)), (0, Next::Ready));
    }

    #[test]
    fn backoff_doubles_with_each_failure_and_is_capped() {
        assert_eq!((1..=5).map(|n| Policy::REAL.backoff(n)).collect::<Vec<_>>(), vec![2, 4, 8, 16, 30].into_iter().map(Duration::from_secs).collect::<Vec<_>>());
        assert_eq!(Policy::REAL.backoff(40), Duration::from_secs(30), "次数再多也不溢出、不超上限");
        assert_eq!((1..=4).map(|n| fast().backoff(n)).collect::<Vec<_>>(), vec![1000, 2000, 4000, 4000].into_iter().map(Duration::from_millis).collect::<Vec<_>>());
    }

    #[test]
    fn a_vanished_window_is_rebuilt_and_shakes_hands_again() {
        let t = Instant::now();
        let mut sh = Handshake::with_policy(fast());
        built(&mut sh, t);
        sh.child_ready();
        sh.gone();   // 握手线程发现窗口没了
        assert!(!sh.should_show());
        assert_eq!(sh.ensure(t), Next::Create);
        sh.created();
        assert!(!sh.is_listening(), "新窗的页面还没报 child-ready");
        assert_eq!(sh.ensure(t), Next::Shake);
        assert!(sh.shake_done(), "想要的可见性留着:重建、握手完照样显示");
    }

    // ───────── 包围盒 ─────────

    #[test]
    fn bbox_is_the_union_of_work_areas_in_the_first_monitors_scale() {
        let m = |x: f64, y: f64, w: f64, h: f64, t: f64| (PRect::new(x, y, w, h), PRect::new(x, y + t, w, h - t - 40.0), 96u32);
        // 主屏 1920×1080(任务栏 40)+ 右边一块 1080p
        let b = bbox_from(&[m(0.0, 0.0, 1920.0, 1080.0, 0.0), m(1920.0, 0.0, 1920.0, 1080.0, 0.0)]);
        assert_eq!(b, BBox { x: 0.0, y: 0.0, w: 3840.0, h: 1040.0, px: 0, py: 0 });
    }

    #[test]
    fn bbox_uses_the_first_monitors_scale_for_logical_sizes() {
        let mons = [
            (PRect::new(0.0, 0.0, 2560.0, 1440.0), PRect::new(0.0, 0.0, 2560.0, 1400.0), 144u32),
            (PRect::new(2560.0, 0.0, 1920.0, 1080.0), PRect::new(2560.0, 0.0, 1920.0, 1040.0), 96u32),
        ];
        let b = bbox_from(&mons);
        assert_eq!(desktop_pixels(&mons), (4480,1400));
        assert_eq!(desktop_pixels(&[mons[1],mons[0]]), (4480,1400));
        // 逻辑量按第一块(150%)算;物理原点照实
        assert_eq!(b, BBox { x: 0.0, y: 0.0, w: 4480.0 / 1.5, h: 1400.0 / 1.5, px: 0, py: 0 });
    }

    #[test]
    fn bbox_extends_to_negative_origins_and_survives_bad_dpi() {
        // 左边一块副屏(负坐标)
        let mons = [
            (PRect::new(0.0, 0.0, 1920.0, 1080.0), PRect::new(0.0, 0.0, 1920.0, 1040.0), 96u32),
            (PRect::new(-1280.0, 100.0, 1280.0, 1024.0), PRect::new(-1280.0, 100.0, 1280.0, 984.0), 96u32),
        ];
        let b = bbox_from(&mons);
        assert_eq!(b, BBox { x: -1280.0, y: 0.0, w: 3200.0, h: 1084.0, px: -1280, py: 0 });
        // DPI 读成 0:按 100% 算,不出 NaN
        let b = bbox_from(&[(PRect::new(0.0, 0.0, 1280.0, 720.0), PRect::new(0.0, 0.0, 1280.0, 680.0), 0u32)]);
        assert_eq!(b, BBox { x: 0.0, y: 0.0, w: 1280.0, h: 680.0, px: 0, py: 0 });
    }

    #[test]
    fn no_monitors_falls_back_to_a_sane_default() {
        let b = bbox_from(&[]);
        assert!(b.w > 0.0 && b.h > 0.0 && b.px == 0 && b.py == 0);
    }
}
