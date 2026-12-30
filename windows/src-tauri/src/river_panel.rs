//! The tray surface has no independent preferences. Even when it is reused, all
//! commands go through the same dispatch as the accessibility fallback menu.
use super::*;
use tauri::{WebviewWindow, AppHandle, WebviewWindowBuilder, WebviewUrl, PhysicalPosition, PhysicalSize};
use serde_json::{json, Value};
static OPEN: Mutex<()> = Mutex::new(());
// Each new click needs its own renderer acknowledgement. A previous page load
// cannot vouch for the next open after sleep, GPU loss, or WebView2 recovery.
use std::sync::atomic::AtomicU32;
#[derive(Default)]
struct PaintTicket { issued: AtomicU32, rendered: AtomicU32 }
impl PaintTicket {
    const fn new() -> Self { Self { issued:AtomicU32::new(0), rendered:AtomicU32::new(0) } }
    fn issue(&self) -> u32 {
        let next=self.issued.load(Ordering::Relaxed).wrapping_add(1).max(1);
        self.issued.store(next,Ordering::Release);
        next
    }
    fn ack(&self, ticket:u32) {
        // Out-of-order completions cannot replace a newer acknowledgement.
        if ticket!=0 && self.issued.load(Ordering::Acquire)==ticket {
            self.rendered.fetch_max(ticket,Ordering::AcqRel);
        }
    }
    fn done(&self, ticket:u32)->bool { ticket!=0 && self.rendered.load(Ordering::Acquire)==ticket }
}
static PAINT: PaintTicket = PaintTicket::new();

// Click tickets are always positive. Ticket zero plus a matching nonce is
// exclusively a liveness reply and can never satisfy a real click.
static PROBE_PENDING: AtomicU32 = AtomicU32::new(0);
fn receipt(paint:&PaintTicket, pending:&AtomicU32, ticket:u32, probe:Option<u32>) {
    match (ticket,probe) {
        (0,Some(id)) if id!=0 => { let _=pending.compare_exchange(id,0,Ordering::AcqRel,Ordering::Acquire); }
        (_,None) => paint.ack(ticket),
        _ => {}
    }
}
#[tauri::command]
pub(crate) fn panel_rendered(window:WebviewWindow,ticket:u32,probe:Option<u32>){
    if window.label()!="panel" {return;}
    if ticket == 0 && probe == Some(0) {
        READY.store(true, Ordering::Release);
        kflog::kflog("panel: controls ready");
        return;
    }
    if ticket>0 && probe.is_none() && PAINT.issued.load(Ordering::Acquire)==ticket {
        READY.store(true, Ordering::Release);
    }
    receipt(&PAINT,&PROBE_PENDING,ticket,probe);
    if ticket==0 {
        if let Some(id)=probe.filter(|n| *n==1 || *n%10==0) {
            kflog::kflog(&format!("panel: standby response id={id}"));
        }
    }
}


fn bounds(x: f64,y: f64, area:(i32,i32,u32,u32), scale:f64)->(i32,i32,u32,u32) {
    let (left,top,width,height)=area;
    let gap=(8.*scale).round() as i32;
    let w=((366.*scale).round() as u32).min(width.saturating_sub(2*gap as u32)).max(1);
    let h=((494.*scale).round() as u32).min(height.saturating_sub(2*gap as u32)).max(1);
    let right=left+width as i32-w as i32-gap;
    let bottom=top+height as i32-h as i32-gap;
    let px=(x.round() as i32 - w as i32/2).clamp(left+gap,right.max(left+gap));
    let py=if y < top as f64+height as f64/2. {top+gap} else {bottom.max(top+gap)};
    (px, py,w,h)
}

// Separate construction from the click guard. A user action must never be
// silently consumed by a background warm-up, or create a second panel.
static BUILD: Mutex<()> = Mutex::new(());
static STATE_SEEN: AtomicU32 = AtomicU32::new(0);
// A hidden HWND does not imply that the renderer or its controls exist.
static READY: AtomicBool = AtomicBool::new(false);
static WARMING: AtomicBool = AtomicBool::new(false);
static STAGE_ONLINE: AtomicBool = AtomicBool::new(false);
static NATIVE: AtomicU32 = AtomicU32::new(0);
static REPAIR: AtomicU32 = AtomicU32::new(0);

#[cfg(windows)]
pub(super) fn below_mib(mib: u64) -> bool {
    use ::windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut state = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut state).is_ok() && state.ullAvailPhys < mib * 1024 * 1024 }
}
#[cfg(not(windows))]
pub(super) fn below_mib(_:u64) -> bool { false }

// Windows enters a modal message loop inside popup_menu. A timer launched
// before dispatch used to reload WebView2 *while the menu was opening*.
pub(super) struct NativePopup(AppHandle);
impl NativePopup {
    pub(super) fn begin(app: AppHandle) -> Self {
        NATIVE.fetch_add(1, Ordering::AcqRel);
        Self(app)
    }
}
impl Drop for NativePopup {
    fn drop(&mut self) {
        if NATIVE.fetch_sub(1, Ordering::AcqRel) != 1 { return; }
        let app = self.0.clone();
        if app.get_webview_window("panel").is_none() {
            prewarm(app);
            return;
        }
        let ticket = REPAIR.load(Ordering::Acquire);
        if ticket == 0 { return; }
        let _ = std::thread::Builder::new().name("panel-recover".into()).spawn(move || {
            // Allow settings and other selected commands to start first.
            std::thread::sleep(std::time::Duration::from_millis(1200));
            if NATIVE.load(Ordering::Acquire) != 0 { return; }
            let ui = app.clone();
            let _ = app.run_on_main_thread(move || {
                let Ok(_open) = OPEN.try_lock() else { return; };
                let Ok(_build) = BUILD.try_lock() else { return; };
                if NATIVE.load(Ordering::Acquire) != 0 ||
                    REPAIR.compare_exchange(ticket, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
                    return;
                }
                if PAINT.done(ticket) || PAINT.issued.load(Ordering::Acquire) != ticket ||
                    READY.load(Ordering::Acquire) { return; }
                if let Some(w) = ui.get_webview_window("panel") {
                    if matches!(w.is_visible(), Ok(false)) { let _ = w.reload(); }
                }
            });
        });
    }
}


pub(super) fn can_prepare_settings() -> bool {
    READY.load(Ordering::Acquire) && STAGE_ONLINE.load(Ordering::Acquire)
        && NATIVE.load(Ordering::Acquire) == 0 && !below_mib(512)
}

pub(super) fn stage_online() {
    STAGE_ONLINE.store(true, Ordering::Release);
}
fn may_preload(elapsed_ms: u128, stage_ready: bool) -> bool {
    // Stagger the two child WebViews. The stage can be disabled or late,
    // so it must never be a prerequisite for opening a menu.
    elapsed_ms >= 15000 || (stage_ready && elapsed_ms >= 1400)
}

fn create(app: &AppHandle) -> Result<WebviewWindow, String> {
    let _guard = BUILD.try_lock().map_err(|_| "panel being created".to_string())?;
    if let Some(w) = app.get_webview_window("panel") { return Ok(w); }
    READY.store(false, Ordering::Release);
    STATE_SEEN.store(0, Ordering::Release);
    let w = WebviewWindowBuilder::new(app, "panel", WebviewUrl::App("panel.html".into()))
        .title("翡 · Fei").inner_size(366.,494.).resizable(false)
        .decorations(false).shadow(true).skip_taskbar(true).always_on_top(true)
        .visible(false).focused(false).build().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        let handle=app.clone();
        w.on_window_event(move |ev| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                if let Some(panel)=handle.get_webview_window("panel") { let _=panel.hide(); }
            }
        });
    }
    #[cfg(not(windows))]
    {
        let handle = app.clone();
        w.on_window_event(move |event| {
            if matches!(event,tauri::WindowEvent::Focused(false)) {
                if let Some(panel) = handle.get_webview_window("panel") { let _ = panel.hide(); }
            }
        });
    }
    Ok(w)
}

// WebView2 can move keyboard focus when a clicked button is replaced by a
// submenu. A child blur is not a top-level deactivation. In particular, a tray
// popup can receive clicks while Windows leaves the previous app in front.
#[cfg(any(windows, test))]
struct PopupFocus {
    previous: isize,
    owned: bool,
    outside_since: Option<u128>,
}
#[cfg(any(windows, test))]
impl PopupFocus {
    fn new(previous: isize) -> Self {
        Self { previous, owned: false, outside_since: None }
    }
    fn left(&mut self, now: u128, panel: isize, foreground: isize, outside_press: bool) -> bool {
        if outside_press { return true; }
        if foreground == panel { self.owned = true; }
        if !self.owned && self.previous == 0 && foreground != 0 { self.previous = foreground; }
        if foreground == 0 || foreground == panel || (!self.owned && foreground == self.previous) {
            self.outside_since = None;
            return false;
        }
        now.saturating_sub(*self.outside_since.get_or_insert(now)) >= 100
    }
}

#[cfg(windows)]
fn mouse_held() -> bool {
    use ::windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON};
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|key| unsafe { GetAsyncKeyState(key.0 as i32) < 0 })
}

#[cfg(windows)]
fn dismiss_on_exit(w: WebviewWindow, ticket: u32, panel: isize, previous: isize, mut held: bool) {
    use ::windows::Win32::Foundation::{HWND, POINT, RECT};
    use ::windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, GetForegroundWindow, IsWindowVisible};
    // This runs on the existing click worker, only while its own popup is open.
    // No hooks or focus changes. Read a screen point only on a button press.
    let hwnd = HWND(panel as *mut _);
    let mut focus = PopupFocus::new(previous);
    let start = std::time::Instant::now();
    while PAINT.issued.load(Ordering::Acquire) == ticket && unsafe { IsWindowVisible(hwnd).as_bool() } {
        let pressed = mouse_held();
        let outside = if pressed && !held {
            let mut pt = POINT::default();
            let mut r = RECT::default();
            unsafe { GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut r).is_ok()
                && (pt.x < r.left || pt.y < r.top || pt.x >= r.right || pt.y >= r.bottom) }
        } else { false };
        held = pressed;
        let fg = unsafe { GetForegroundWindow().0 as isize };
        let dismiss = outside || snapshot().dnd;
        if dismiss || focus.left(start.elapsed().as_millis(), panel, fg, false) {
            let ui = w.clone();
            if w.run_on_main_thread(move || {
                if PAINT.issued.load(Ordering::Acquire) == ticket &&
                   (dismiss || unsafe { GetForegroundWindow().0 as isize } != panel) {
                    let _ = ui.hide();
                }
            }).is_err() { break; }
            if dismiss { break; }
            // If focus returned before dispatch, continue observing the same
            // popup. Otherwise the visibility test below ends this worker.
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::thread::sleep(std::time::Duration::from_millis(32));
    }
}

// The watchdog already runs every 15s. Keep a healthy hidden renderer,
// without state queries, settings reads, UI events or timers in the page.
#[derive(Debug, PartialEq)]
enum Health { Wait, Ping(u32), Release(u32) }
fn ping_script(id:u32) -> String {
    format!("if(document.getElementById('actions')?.childElementCount===6 && document.querySelector('footer')?.childElementCount===4) void window.__TAURI_INTERNALS__?.invoke('panel_rendered',{{ticket:0,probe:{id}}}).catch(()=>{{}});")
}
#[derive(Default)]
pub(super) struct IdlePanel {
    hidden: Option<(u32, u64)>,
    unready: Option<(u32, u64)>,
    next: u64,
    serial: u32,
    sent: u8,
}
impl IdlePanel {
    fn expired(&mut self, ticket:u32, now:u64, hidden:bool) -> bool {
        if !hidden { self.hidden=None; return false; }
        match self.hidden {
            Some((last,since)) if ticket==last => now.saturating_sub(since)>=120_000,
            _ => { self.hidden=Some((ticket,now)); false }
        }
    }
    fn check(&mut self, ticket:u32, now:u64, hidden:bool, pending:&AtomicU32) -> Health {
        if !self.expired(ticket,now,hidden) {
            self.sent=0;
            self.next=0;
            pending.store(0,Ordering::Release);
            return Health::Wait;
        }
        if now<self.next { return Health::Wait; }
        if pending.load(Ordering::Acquire)==0 { self.sent=0; }
        if self.sent>=2 {
            // Two unanswered probes, each with a full minute of grace.
            self.hidden=None;
            return Health::Release(self.serial);
        }
        self.serial=self.serial.wrapping_add(1).max(1);
        self.sent+=1;
        self.next=now.saturating_add(60_000);
        pending.store(self.serial,Ordering::Release);
        Health::Ping(self.serial)
    }
    // A page that never initialized cannot reply to clicks. Let a slow
    // cold start finish, then release it so the next click can rebuild it.
    fn stalled(&mut self, ticket: u32, now: u64, loading: bool) -> bool {
        if !loading { self.unready = None; return false; }
        match self.unready {
            Some((id, since)) if id == ticket => now.saturating_sub(since) >= 45_000,
            _ => { self.unready = Some((ticket, now)); false }
        }
    }
    pub(super) fn sweep(&mut self, app:&AppHandle, now:u64) {
        let ticket=PAINT.issued.load(Ordering::Acquire);
        let w=app.get_webview_window("panel");
        let hidden=w.as_ref().is_some_and(|w| {
            let s=snapshot();
            !s.sleeping && !s.dnd && matches!(w.is_visible(),Ok(false))
        });
        let loading = hidden && !READY.load(Ordering::Acquire);
        let probe = if self.stalled(ticket, now, loading) {
            self.unready = None;
            0
        } else { match self.check(ticket,now,hidden && !loading,&PROBE_PENDING) {
            Health::Wait=>return,
            Health::Ping(id)=>{
                if let Some(w)=w { let _=w.eval(ping_script(id)); }
                return;
            }
            Health::Release(id)=>id,
        }};
        // A late ACK, another click, or a visible window cancels disposal.
        // Never wait for the open/build locks from the main thread.
        let app=app.clone();
        let ui=app.clone();
        let _=app.run_on_main_thread(move || {
            let Ok(_open)=OPEN.try_lock() else {return;};
            let Ok(_build)=BUILD.try_lock() else {return;};
            if PAINT.issued.load(Ordering::Acquire)!=ticket || NATIVE.load(Ordering::Acquire)!=0 {return;}
            if let Some(w)=ui.get_webview_window("panel") {
                let missed = if probe == 0 { !READY.load(Ordering::Acquire) }
                    else { PROBE_PENDING.compare_exchange(probe,0,Ordering::AcqRel,Ordering::Acquire).is_ok() };
                if missed && matches!(w.is_visible(),Ok(false)) && w.destroy().is_ok() {
                    READY.store(false,Ordering::Release);
                    REPAIR.store(0,Ordering::Release);
                    let reason = if probe == 0 { "unready" } else { "missed=2" };
                    kflog::kflog(&format!("panel: released idle renderer ticket={ticket} {reason}"));
                }
            }
        });
    }
}

/// Create the page independently of the click. If the first click races
/// creation the native menu remains usable, and the page warms for the next one.
pub(super) fn prewarm(app: AppHandle) {
    if WARMING.swap(true, Ordering::AcqRel) { return; }
    let result=std::thread::Builder::new().name("panel-warm".into()).spawn(move || {
        let since = std::time::Instant::now();
        while !may_preload(since.elapsed().as_millis(), STAGE_ONLINE.load(Ordering::Acquire)) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        while NATIVE.load(Ordering::Acquire) != 0 {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        let start=std::time::Instant::now();
        if app.get_webview_window("panel").is_none() {
            match create(&app) {
                Ok(_) => kflog::kflog(&format!("panel: prewarmed hidden build={}ms",start.elapsed().as_millis())),
                Err(e) => kflog::kflog(&format!("panel: warm-up skipped ({e})")),
            }
        }
        WARMING.store(false, Ordering::Release);
    });
    if result.is_err() { WARMING.store(false, Ordering::Release); }
}

// Only retransmit a lost open event. No periodic work after a paint or close.
fn retry_due(elapsed_ms: u128, retries: usize) -> bool {
    [240, 510].get(retries).is_some_and(|&at| elapsed_ms >= at)
}

// A WebView can still have a visible HWND while its event listener is asleep or
// detached. Use a direct DOM event as a second path into the same idempotent
// handler. Only the native numeric ticket is inserted, never arbitrary data.
fn wake_panel(w: &WebviewWindow, ticket:u32) {
    let _ = w.emit("panel-open",ticket);
    let _ = w.eval(format!("window.dispatchEvent(new CustomEvent('kf-panel-show',{{detail:{ticket}}}));"));
}

// Coalesce double clicks. A deliberate second click while a stalled page
// is pending asks the original worker to offer the system menu instead.
#[derive(Default)]
struct ClickState {
    began: Option<std::time::Instant>,
    requested: bool,
}
impl ClickState {
    fn begin(&mut self, now:std::time::Instant) -> bool {
        if let Some(first) = self.began {
            self.requested |= now.saturating_duration_since(first).as_millis() >= 500;
            return false;
        }
        self.began = Some(now);
        self.requested = false;
        true
    }
}
static CLICK: Mutex<ClickState> = Mutex::new(ClickState { began:None, requested:false });
struct Opening;
impl Drop for Opening {
    fn drop(&mut self) { *CLICK.lock().unwrap_or_else(|e|e.into_inner()) = ClickState::default(); }
}

fn fallback_due(ready:bool, total_ms:u128, requested:bool, queried:bool) -> bool {
    // No state query at all generally means the renderer is gone. A live
    // slow page gets its full budget so a normal open can finish.
    !ready || requested || total_ms >= if queried { 1100 } else { 700 }
}

// Only a read may be queued before the deadline. A late callback must not
// display a second menu, change focus, or acknowledge a newer click.
#[cfg(any(windows, test))]
fn wait_for_panel(
    reply: std::sync::mpsc::Receiver<Option<(isize, bool)>>,
    remaining: std::time::Duration,
) -> Result<(isize, bool), String> {
    reply.recv_timeout(remaining).ok().flatten()
        .filter(|(handle, _)| *handle != 0)
        .ok_or_else(|| "panel unavailable".into())
}

#[cfg(windows)]
fn inspect_panel(w: &WebviewWindow, click: std::time::Instant) -> Result<(isize, bool), String> {
    use ::windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    let (send, reply) = std::sync::mpsc::sync_channel(1);
    let ui = w.clone();
    w.run_on_main_thread(move || {
        let state = ui.hwnd().ok().map(|hwnd| {
            (hwnd.0 as isize, unsafe { IsWindowVisible(hwnd).as_bool() })
        });
        let _ = send.try_send(state);
    }).map_err(|e| e.to_string())?;
    let budget = std::time::Duration::from_millis(180);
    wait_for_panel(reply, budget.saturating_sub(click.elapsed()))
}

#[cfg(any(windows, test))]
fn prefer_quick_menu(visible: bool, low_memory: bool) -> bool {
    // A second click on a visible panel is a dismissal even under pressure.
    !visible && low_memory
}

#[test]
fn panel_read_deadline_ignores_late_or_missing_handles() {
    use std::{sync::mpsc::sync_channel, time::Duration};
    let (tx, rx) = sync_channel(1);
    assert!(wait_for_panel(rx, Duration::ZERO).is_err());
    assert!(tx.try_send(Some((17, false))).is_err());
    for value in [None, Some((0, true)), Some((12, false)), Some((11, true))] {
        let (tx, rx) = sync_channel(1);
        tx.try_send(value).unwrap();
        assert_eq!(wait_for_panel(rx, Duration::ZERO).ok(), value.filter(|v| v.0 != 0));
    }
}

#[test]
fn pressure_shortcut_only_applies_while_hidden_and_recovers_on_next_open() {
    assert!(!prefer_quick_menu(true, true));
    assert!(!prefer_quick_menu(true, false));
    assert!(prefer_quick_menu(false, true));
    assert!(!prefer_quick_menu(false, false));
}

pub(super) fn open(app:&AppHandle,x:f64,y:f64,clicked:std::time::Instant)->Result<(),String>{
    if NATIVE.load(Ordering::Acquire) != 0 { return Ok(()); }
    if !CLICK.lock().unwrap_or_else(|e|e.into_inner()).begin(clicked) { return Ok(()); }
    let _opening = Opening;
    let _guard=OPEN.try_lock().map_err(|_| "panel busy".to_owned())?;
    if !READY.load(Ordering::Acquire) { return Err("loading".into()); }
    let err=|e:tauri::Error|{let msg=format!("tray panel: {e}"); kflog::kflog(&msg);msg};
    let current=app.get_webview_window("panel");
    let Some(w)=current else {
        // NativePopup warms it once the system popup closes.
        return Err("warming".into());
    };
    if fallback_due(READY.load(Ordering::Acquire), clicked.elapsed().as_millis(), false, true) {
        return Err("loading".into());
    }
    #[cfg(windows)]
    let (handle, visible) = inspect_panel(&w, clicked)?;
    #[cfg(not(windows))]
    let visible = w.is_visible().map_err(err)?;
    if visible { return w.hide().map_err(err); }
    #[cfg(windows)]
    if prefer_quick_menu(visible, below_mib(256)) {
        // Not a renderer failure. Keep the existing page and don't reload it.
        return Err("memory pressure".into());
    }
    let ticket=PAINT.issue();
    let cold=PAINT.rendered.load(Ordering::Acquire)==0;
    if let Some(m)=app.monitor_from_point(x,y).map_err(err)?.or_else(||app.primary_monitor().ok().flatten()){
        let r=m.work_area();
        let (x,y,wid,hei)=bounds(x,y,(r.position.x,r.position.y,r.size.width,r.size.height),m.scale_factor());
        w.set_position(PhysicalPosition::new(x,y)).map_err(err)?;
        w.set_size(PhysicalSize::new(wid,hei)).map_err(err)?;
    }
    // A synchronous WebView query on each pass can keep this click pending
    // while the UI queue is busy creating the page. Cache this window once.
    #[cfg(windows)]
    let panel_hwnd = ::windows::Win32::Foundation::HWND(handle as *mut _);
    #[cfg(windows)]
    let held = mouse_held();
    #[cfg(windows)]
    let previous = unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize };
    #[cfg(windows)]
    let mut appeared = false;
    w.show().map_err(err)?;
    w.set_focus().map_err(err)?;
    let started=std::time::Instant::now();
    let mut retries=0;
    let show_ms=clicked.elapsed().as_millis();
    wake_panel(&w,ticket);
    while !PAINT.done(ticket) {
        let requested = CLICK.lock().unwrap_or_else(|e|e.into_inner()).requested;
        #[cfg(windows)]
        {
            use ::windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
            // Show is queued. A hidden window means "dismissed" only after
            // the first visible frame of this open, not during construction.
            let shown=unsafe { IsWindowVisible(panel_hwnd).as_bool() };
            if appeared && !shown && !requested {return Ok(());}
            appeared |= shown;
        }
        #[cfg(not(windows))]
        if !requested && !w.is_visible().map_err(err)? {return Ok(());}
        if PAINT.done(ticket) {break;}
        let elapsed = started.elapsed();
        let queried=STATE_SEEN.load(Ordering::Acquire)==ticket;
        if fallback_due(true,clicked.elapsed().as_millis(),requested,queried) {
            if PAINT.done(ticket) {break;}
            let _=w.hide();
            // Do not reload or destroy in the input path. A stalled page may be
            // doing expensive WebView2 work. Recover it offscreen after dispatch.
            let total=clicked.elapsed().as_millis();
            READY.store(false,Ordering::Release);
            if PAINT.done(ticket) { READY.store(true,Ordering::Release); }
            REPAIR.store(ticket, Ordering::Release);
            let _=std::thread::Builder::new().name("panel-note".into()).spawn(move || {
                kflog::kflog(&format!("panel: render timeout; using native menu ticket={ticket} cold={cold} queried={queried} retries={retries} requested={requested} total={total}ms"));
            });
            return Err("panel not ready".into());
        }
        if retry_due(elapsed.as_millis(), retries) {
            wake_panel(&w,ticket);
            retries+=1;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    drop(_guard);
    drop(_opening);
    kflog::kflog(&format!("panel: rendered ticket={ticket} cold={cold} wait={}ms retries={retries} show={show_ms}ms total={}ms",started.elapsed().as_millis(), clicked.elapsed().as_millis()));
    #[cfg(windows)]
    {
        dismiss_on_exit(w, ticket, panel_hwnd.0 as isize, previous, held);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn panel_state(window:WebviewWindow)->Result<Value,String>{
    if window.label()!="panel" {return Err("panel only".into())}
    let ticket=PAINT.issued.load(Ordering::Acquire);
    STATE_SEEN.store(ticket,Ordering::Release);
    let (pref,zh)=prefs::menu_snapshot();
    let s=snapshot();
    let g=if s.steps==0 {&pref.growth} else {&s.growth};
    let enabled=LAN_MENU_ON.load(Ordering::Relaxed);
    let names=if enabled {lan::dual_online_names()} else {Vec::new()};
    let now=now_ms();
    let today=shell::local_time(now,kflog::utc_offset_secs()).0;
    let dev=if dev_enabled() {DEV_ACTIONS} else {&[]};
    let peers=names.iter().map(|n|json!({"name":n,"cooldown":kf_core::lan::visit_cd_min(now,pref.lan_visits.get(n).copied())})).collect::<Vec<_>>();
    let lan_title=if enabled {LAN_TITLE.lock().unwrap_or_else(|e|e.into_inner()).clone()} else {None};
    let weather=WEATHER_TITLE.lock().unwrap_or_else(|e|e.into_inner()).clone();
    let stage=kf_core::growth::stage_of(g.intimacy) as usize;
    Ok(json!({"ticket":ticket,"zh":zh,"visible":s.visible,"dnd":s.dnd,"sound":pref.ui.sound,"login":LOGIN_ENABLED.load(Ordering::Acquire),
        "album":pref.album,"bond":g.intimacy,"hatches":g.hatch_count,"stage":stage,"daily":if g.day==today {g.day_gain} else {0},"ready":action_ready(&s),"dev":dev,
        "peers":peers,"lanTitle":lan_title,"neighbors":enabled,"weather":weather,"update":UPDATE_BADGE.load(Ordering::Relaxed)}))
}

fn scene_action(id:&str)->Option<MenuAction>{
    match id {
        "scene:sun" => Some(MenuAction::SceneSun),
        "scene:rain" => Some(MenuAction::SceneRain),
        "scene:shake" => Some(MenuAction::SceneShake),
        "scene:snow" => Some(MenuAction::SceneSnow),
        "scene:forage" => Some(MenuAction::SceneForage),
        "scene:puff" => Some(MenuAction::ScenePuff),
        "scene:sleep" => Some(MenuAction::SceneSleep),
        "scene:visitor" => Some(MenuAction::SceneVisitor),
        "scene:poop" => Some(MenuAction::ScenePoop),
        _ => None,
    }
}

fn basic_action(id:&str)->bool{
    matches!(id,"call"|"feed"|"sing"|"fish"|"miss"|"perch"|"peck"|"repair"|"settings"|"sound"|"autostart"|"checkupdate"|"about"|"show"|"quit"|"audition"|"dismiss")
}
#[tauri::command]
pub(crate) async fn panel_action(app:AppHandle,window:WebviewWindow,id:String)->Result<(),String>{
    if window.label()!="panel" {return Err("panel only".into())}
    if let Some(scene)=scene_action(&id) {
        if !action_ready(&snapshot()) {return Err("not available".into())}
        let _=window.hide();
        tell(Event::Menu(scene));
        return Ok(())
    }
    if id.starts_with("dev:") {
        if !dev_enabled() || !DEV_ACTIONS.iter().any(|(name,_)|*name==id) {return Err("disabled".into())}
    } else if !basic_action(&id) {
        let Some((_,Some(name)))=lan_menu_action(&id) else { return Err("unknown action".into()) };
        if !LAN_MENU_ON.load(Ordering::Relaxed) || !lan::dual_online_names().iter().any(|n|n==name) {return Err("offline".into())}
    }
    if !matches!(id.as_str(),"audition"|"sound"|"autostart"|"repair"){let _=window.hide();}
    if id!="dismiss" {dispatch_menu(&app,id)}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_click_requests_one_fallback_only_after_debounce(){
        let start=std::time::Instant::now();
        let mut c=ClickState::default();
        assert!(c.begin(start));
        assert!(!c.begin(start + std::time::Duration::from_millis(130)));
        assert!(!c.requested);
        assert!(!c.begin(start + std::time::Duration::from_millis(500)));
        assert!(fallback_due(true,500,c.requested,true));
        assert!(fallback_due(false,500,c.requested,false));
        assert!(!c.begin(start + std::time::Duration::from_millis(850)));
    }
    #[test]
    fn no_window_or_unpainted_window_has_no_wait_budget(){
        assert!(fallback_due(false,0,false,false));
        assert!(!fallback_due(true,0,false,false));
        assert!(!fallback_due(true,699,false,false));
        assert!(fallback_due(true,700,false,false));
        assert!(!fallback_due(true,1099,false,true));
        assert!(fallback_due(true,1100,false,true));
        assert!(fallback_due(true,0,true,true));
    }
    #[test]
    fn hidden_warmup_cannot_ack_a_click_and_open_retries_are_finite(){
        let p=PaintTicket::new();
        p.ack(0);
        let first=p.issue();
        assert!(!p.done(first));
        let mut times=Vec::new();
        for t in 0..12000 {
            if retry_due(t,times.len()){times.push(t);}
        }
        assert_eq!(times,[240,510]);
        assert!(!retry_due(150_000,times.len()));
        let second=p.issue();
        p.ack(first);
        assert!(!p.done(second));
        p.ack(second);
        assert!(p.done(second));
    }
    #[test]
    fn uninitialized_panel_can_recover_without_destroying_a_new_one() {
        let mut p = IdlePanel::default();
        assert!(!p.stalled(0, 0, true));
        assert!(!p.stalled(0, 44_999, true));
        assert!(!p.stalled(0, 45_000, false));
        assert!(!p.stalled(0, 60_000, true));
        assert!(!p.stalled(1, 120_000, true));
        assert!(p.stalled(1, 165_000, true));
    }
    #[test]
    fn sweep_keeps_visible_and_recently_reopened_menus() {
        let mut panel=IdlePanel::default();
        assert!(!panel.expired(1,1,true));
        assert!(!panel.expired(1,0,true)); // clock correction
        assert!(!panel.expired(1,119999,true));
        assert!(!panel.expired(2,130000,true)); // reopened between checks
        assert!(!panel.expired(2,260000,false)); // still on screen
        assert!(!panel.expired(2,280000,true));
        assert!(!panel.expired(2,399999,true));
        assert!(panel.expired(2,400000,true));
        assert!(!panel.expired(2,400001,false));
    }
    #[test]
    fn hidden_menu_stays_warm_without_acknowledging_user_clicks() {
        let mut menu=IdlePanel::default();
        let pending=AtomicU32::new(0);
        let paint=PaintTicket::new();
        let ticket=paint.issue();
        let mut probes=0;
        for ms in (0..=3_600_000).step_by(15_000) {
            let effect=menu.check(ticket,ms,true,&pending);
            if ms>=120_000 && ms%60_000==0 {
                probes+=1;
                assert_eq!(effect,Health::Ping(probes));
                receipt(&paint,&pending,0,Some(probes));
                assert!(!paint.done(ticket));
            } else { assert_eq!(effect,Health::Wait); }
        }
        assert_eq!(probes,59);
        receipt(&paint,&pending,ticket,None);
        assert!(paint.done(ticket));
    }
    #[test]
    fn missed_probes_require_two_full_intervals_and_can_be_cancelled() {
        let mut menu=IdlePanel::default();
        let p=AtomicU32::new(0);
        let paint=PaintTicket::new();
        let t=paint.issue();
        assert_eq!(menu.check(t,0,true,&p),Health::Wait);
        assert_eq!(menu.check(t,120_000,true,&p),Health::Ping(1));
        assert_eq!(menu.check(t,180_000,true,&p),Health::Ping(2));
        receipt(&paint,&p,0,Some(1)); // late reply to the first probe
        receipt(&paint,&p,t,Some(2)); // malformed mixed receipt
        assert_eq!(p.load(Ordering::Acquire),2);
        assert!(!paint.done(t));
        receipt(&paint,&p,0,Some(2));
        assert_eq!(menu.check(t,240_000,true,&p),Health::Ping(3));
        assert_eq!(menu.check(t,300_000,true,&p),Health::Ping(4));
        assert_eq!(menu.check(t,359_999,true,&p),Health::Wait);
        assert_eq!(menu.check(t,360_000,true,&p),Health::Release(4));
        receipt(&paint,&p,0,Some(4));
        assert!(p.compare_exchange(4,0,Ordering::AcqRel,Ordering::Acquire).is_err());
    }
    #[test]
    fn hidden_menu_does_not_carry_strikes_across_clicks_or_sleep() {
        let mut menu=IdlePanel::default();
        let p=AtomicU32::new(0);
        assert_eq!(menu.check(0,0,true,&p),Health::Wait);
        assert_eq!(menu.check(0,120_000,true,&p),Health::Ping(1));
        assert_eq!(menu.check(1,180_000,true,&p),Health::Wait);
        assert_eq!(menu.check(1,300_000,true,&p),Health::Ping(2));
        assert_eq!(menu.check(1,360_000,false,&p),Health::Wait);
        assert_eq!(p.load(Ordering::Acquire),0);
        assert_eq!(menu.check(1,900_000,true,&p),Health::Wait);
        assert_eq!(menu.check(1,1_020_000,true,&p),Health::Ping(3));
    }
    #[test]
    fn ready_signal_is_not_a_click_or_watchdog_reply(){
        let p=PaintTicket::new();
        let t=p.issue();
        let wait=AtomicU32::new(44);
        receipt(&p,&wait,0,Some(0));
        assert!(!p.done(t));
        assert_eq!(wait.load(Ordering::Acquire),44);
    }
    #[test]
    fn scenes_cannot_change_weather_or_growth(){
        for id in ["dev:growth99","scene:hatch","dev:hour-dawn","scene:lan-visit","scene:unknown"]{
            assert!(scene_action(id).is_none());
        }
        assert_eq!(scene_action("scene:snow"),Some(MenuAction::SceneSnow));
        assert_eq!(scene_action("scene:visitor"),Some(MenuAction::SceneVisitor));
    }
    #[test]
    fn tray_at_three_hundred_percent_and_negative_origin(){
        assert_eq!(bounds(3780.,2090.,(0,0,3840,2016),3.),(2718,510,1098,1482));
        let (x,y,w,h)=bounds(-100.,-1050.,(-1920,-1080,1920,900),2.);
        assert!(x<0 && x+w as i32<=0 && y<0 && y+h as i32<=-180);
        assert!(!basic_action("dev:sleep") && !basic_action("lanvisit:untrusted") && basic_action("settings"));
    }
}

#[test]
fn reuse_and_retries_require_a_fresh_panel_paint() {
    let p=PaintTicket::new();
    let first=p.issue(); assert!(!p.done(first));
    p.ack(first); assert!(p.done(first));
    for _ in 0..1000 {
        let next=p.issue();
        p.ack(next-1); assert!(!p.done(next));
        p.ack(next); p.ack(first); assert!(p.done(next));
    }
}

#[test]
fn panel_warmup_waits_for_effects_with_a_bounded_fallback() {
    assert!(!may_preload(300, true));
    assert!(!may_preload(1400, false));
    assert!(may_preload(1400, true));
    assert!(!may_preload(14999, false));
    assert!(may_preload(15000, false));
}

#[test]
fn child_focus_changes_do_not_close_more_or_scenes() {
    let mut focus = PopupFocus::new(2);
    for (time, fg) in [(0, 2), (900, 2), (1500, 0), (1800, 2), (1900, 1),
                       (2100, 0), (2220, 1), (2310, 2), (2380, 1)] {
        assert!(!focus.left(time, 1, fg, false));
    }
    assert!(!focus.left(3000, 1, 2, false));
    assert!(focus.left(3120, 1, 2, false));
}

#[test]
fn outside_press_or_switch_closes_an_unfocused_popup() {
    let mut focus = PopupFocus::new(2);
    assert!(focus.left(30, 1, 2, true));
    assert!(!focus.left(180, 1, 3, false));
    assert!(focus.left(280, 1, 3, false));
    let mut no_foreground = PopupFocus::new(0);
    assert!(!no_foreground.left(30, 1, 3, false));
    assert!(!no_foreground.left(610, 1, 3, false));
}
