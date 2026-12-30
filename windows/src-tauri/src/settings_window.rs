//! Own the lifetime of the settings window. Only the form, after draining all
//! its writes, can mark a hidden window safe to dispose. Minimize, focus loss
//! and the shell being asleep do not constitute permission to discard edits.
use super::*;
use std::sync::{atomic::AtomicU32, mpsc};
use std::time::{Duration, Instant};
use tauri::{AppHandle, WebviewWindow};

static OPEN: Mutex<()> = Mutex::new(());
static SESSION: Mutex<Session> = Mutex::new(Session {
    ticket: 0,
    started: None,
    hidden: None,
    reused: false,
    pressure_since: None,
});

#[derive(Default)]
struct Session {
    ticket: u32,
    started: Option<Instant>,
    hidden: Option<Instant>,
    reused: bool,
    pressure_since: Option<Instant>,
}
impl Session {
    fn begin(&mut self, now: Instant, reused: bool) -> u32 {
        self.ticket = self.ticket.wrapping_add(1).max(1);
        self.started = Some(now);
        self.hidden = None;
        self.pressure_since = None;
        self.reused = reused;
        self.ticket
    }

    fn ready(&mut self, ticket: u32) -> Option<(Instant, bool)> {
        if self.ticket != ticket || self.hidden.is_some() {
            return None;
        }
        self.started.take().map(|s| (s, self.reused))
    }

    // A transient dip must not turn the next settings click into another
    // full WebView2 startup. Only an acknowledged clean form is reclaimable.
    fn disposable(&mut self, now: Instant, critical: bool) -> Option<u32> {
        if !critical || self.hidden.is_none() {
            self.pressure_since = None;
            return None;
        }
        let since = *self.pressure_since.get_or_insert(now);
        (now.saturating_duration_since(since) >= Duration::from_secs(90)).then_some(self.ticket)
    }
}

fn session() -> std::sync::MutexGuard<'static, Session> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn ticket() -> u32 {
    session().ticket
}

fn create(app: &AppHandle, show: bool) -> tauri::Result<WebviewWindow> {
        tauri::WebviewWindowBuilder::new(
            app,
            "settings",
            tauri::WebviewUrl::App("settings.html".into()),
        )
        .title(if ui_lang_zh() {
            "翡 · 设置"
        } else {
            "Fei · Settings"
        })
        .decorations(false)
        .inner_size(520.0, 596.0)
        .min_inner_size(368.0, 360.0)
        .center()
        .resizable(true)
        .visible(show)
        .focused(show)
        .build()
}

// A hidden form keeps its DOM and cached scripts. Ask the installed runtime
// to trim renderer resources. Older WebView2 builds can ignore this hint.
// Ignore delayed work from a previous open/close cycle.
#[cfg(windows)]
fn resource_target(w: &WebviewWindow, ticket: u32, hidden: bool) {
    use ::windows::core::Interface;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    let _ = w.with_webview(move |view| {
        {
            let current = session();
            if current.ticket != ticket || current.hidden.is_some() != hidden {return;}
        }
        let level = if hidden { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW }
                    else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        // The controller is only used on the owning UI thread.
        unsafe {
            if let Ok(core) = view.controller().CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()) {
                if core.SetMemoryUsageTargetLevel(level).is_ok() {
                    let _ = std::thread::Builder::new().spawn(move || kflog::kflog(if hidden {
                        "settings: low memory target" } else { "settings: normal memory target" }));
                }
            }
        }
    });
}
#[cfg(not(windows))]
fn resource_target(_: &WebviewWindow, _: u32, _: bool) {}

// One optional warm-up, after both interactive surfaces are healthy. Never
// start an extra renderer while locked, presenting, or short of physical RAM.
// The hidden form starts clean. On opening, wake() fetches current settings.
pub(super) fn prepare_once(app: &AppHandle, age: Duration) {
    if age.as_secs() > 120 || QUITTING.load(Ordering::Acquire)
        || session().ticket != 0 || !river_panel::can_prepare_settings() {return}
    let Ok(_guard) = OPEN.try_lock() else {return};
    if session().ticket != 0 || app.get_webview_window("settings").is_some()
        || QUITTING.load(Ordering::Acquire) {return}
    let start = Instant::now();
    // Reserve a distinct generation even if creation fails, to avoid churn.
    session().ticket = 1;
    match create(app, false) {
        Ok(w) => {
            session().hidden = Some(Instant::now());
            resource_target(&w, 1, true);
            kflog::kflog(&format!("settings: prewarmed hidden build={}ms",start.elapsed().as_millis()));
        }
        Err(_) => kflog::kflog("settings: deferred to first open"),
    }
}

pub(super) fn open(app: &AppHandle) {
    let started = Instant::now();
    let _guard = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if QUITTING.load(Ordering::Acquire) {
        return;
    }
    let window = app.get_webview_window("settings");
    let ticket = session().begin(started, window.is_some());
    let result = if let Some(w) = window {
        resource_target(&w, ticket, false);
        let _ = w.unminimize();
        w.show().map(|_| {
            let _ = w.set_focus();
            // Focus alone isn't guaranteed to change when reusing a WebView.
            let _ = w.emit("settings-open", ticket);
        })
    } else {
        create(app, true)
        .map(|_| ())
    };
    if let Err(error) = result {
        kflog::kflog(&format!("settings: open failed {error}"));
    }
}

#[tauri::command]
pub(crate) async fn settings_ready(window: WebviewWindow, ticket: u32) {
    if window.label() != "settings" {
        return;
    }
    let ready = session().ready(ticket);
    if let Some((started, reused)) = ready {
        kflog::kflog(&format!(
            "settings: controls ready ticket={ticket} reused={reused} total={}ms",
            started.elapsed().as_millis()
        ));
    }
}

#[tauri::command]
pub(crate) async fn settings_hide(window: WebviewWindow, ticket: u32) -> Result<(), String> {
    if window.label() != "settings" {
        return Err("settings only".into());
    }
    let _guard = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    // A pending old close must not hide a newly reopened form. Ticket 0 is
    // possible if the first load failed before the form became editable.
    if ticket != 0 && ticket != self::ticket() {
        return Err("settings reopened".into());
    }
    window.hide().map_err(|e| e.to_string())?;
    session().hidden = Some(Instant::now());
    resource_target(&window, self::ticket(), true);
    Ok(())
}

// Quit is independent of the settings WebView. Its own native dialog must
// remain usable even when WebView2 cannot answer. Never wait on the UI thread.
static QUITTING: AtomicBool = AtomicBool::new(false);
static NEXT_QUIT: AtomicU32 = AtomicU32::new(1);
static REPLY: Mutex<Option<(u32, mpsc::SyncSender<bool>)>> = Mutex::new(None);

#[tauri::command]
pub(crate) fn settings_quit_result(window: WebviewWindow, request: u32, saved: bool) {
    if window.label() != "settings" {
        return;
    }
    let mut pending = REPLY.lock().unwrap_or_else(|e| e.into_inner());
    if pending.as_ref().is_some_and(|(id, _)| *id == request) {
        if let Some((_, reply)) = pending.take() {
            let _ = reply.try_send(saved);
        }
    }
}

#[cfg(windows)]
fn discard_confirmed(failed: bool) -> bool {
    use ::windows::core::PCWSTR;
    use ::windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    };
    let zh = ui_lang_zh();
    let reason = match (zh, failed) {
        (true, true) => "有些设置保存失败。",
        (true, false) => "设置窗口没有响应，无法确认更改是否保存。",
        (false, true) => "Some settings could not be saved.",
        (false, false) => "Settings did not respond. Your changes may be unsaved.",
    };
    let question = if zh {
        "仍要退出翡吗？选“是”会放弃未保存的更改。选“否”返回设置。"
    } else {
        "Quit Fei anyway? Choose Yes to discard unsaved changes or No to return to Settings."
    };
    let title = if zh { "翡 · 退出" } else { "Fei · Quit" };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let message = wide(&format!("{reason}\n\n{question}"));
    let title = wide(title);
    // An unresponsive settings HWND must not own this modal dialog. No is
    // the default. Dialog errors and all other outcomes also preserve edits.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
        ) == IDYES
    }
}
#[cfg(not(windows))]
fn discard_confirmed(_: bool) -> bool {
    false
}

fn allow_exit(saved: Option<bool>, confirm: impl FnOnce(bool) -> bool) -> bool {
    saved == Some(true) || confirm(saved == Some(false))
}

pub(super) fn request_quit(app: &AppHandle) {
    if QUITTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    let worker = std::thread::Builder::new()
        .name("settings-quit".into())
        .spawn(move || {
            // A hidden form has already completed closeSettings(). A concurrent
            // open/close is treated as potentially dirty instead of waiting for it.
            let clean = OPEN.try_lock().is_ok_and(|_guard| {
                session().hidden.is_some() || app.get_webview_window("settings").is_none()
            });
            if clean {
                return crate::finish_quit(&app);
            }
            let request = NEXT_QUIT.fetch_add(1, Ordering::Relaxed);
            let (sender, receiver) = mpsc::sync_channel(1);
            *REPLY.lock().unwrap_or_else(|e| e.into_inner()) = Some((request, sender));
            let saved = if app.emit_to("settings", "settings-quit", request).is_ok() {
                receiver.recv_timeout(Duration::from_secs(4)).ok()
            } else {
                None
            };
            REPLY.lock().unwrap_or_else(|e| e.into_inner()).take();
            if allow_exit(saved, discard_confirmed) {
                return crate::finish_quit(&app);
            }
            let _ = app.emit_to("settings", "settings-quit-cancel", request);
            QUITTING.store(false, Ordering::Release);
            open(&app);
        });
    if worker.is_err() {
        QUITTING.store(false, Ordering::Release);
        kflog::kflog("settings: quit worker unavailable");
    }
}

#[test]
fn unconfirmed_exit_requires_a_deliberate_choice() {
    assert!(allow_exit(Some(true), |_| panic!(
        "saved form must not prompt"
    )));
    for result in [None, Some(false)] {
        assert!(!allow_exit(result, |failed| {
            assert_eq!(failed, result.is_some());
            false
        }));
        assert!(allow_exit(result, |_| true));
    }
}

pub(super) fn sweep(app: &AppHandle) {
    if QUITTING.load(Ordering::Acquire) || session().hidden.is_none() {
        return;
    }
    let low = river_panel::below_mib(192);
    let Some(ticket) = session().disposable(Instant::now(), low) else {
        return;
    };
    let ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Ok(_guard) = OPEN.try_lock() else {
            return;
        };
        if session().disposable(Instant::now(), river_panel::below_mib(192)) != Some(ticket) {
            return;
        }
        if let Some(w) = ui.get_webview_window("settings") {
            if !matches!(w.is_visible(), Ok(false)) || w.destroy().is_err() {
                return;
            }
        }
        session().hidden = None;
        kflog::kflog(&format!(
            "settings: released saved form ticket={ticket} low_memory={low}"
        ));
    });
}

#[test]
fn only_flushed_hidden_settings_can_be_released_and_reopening_cancels_it() {
    let now = Instant::now();
    let mut s = Session::default();
    let a = s.begin(now, false);
    let after = |secs| now + Duration::from_secs(secs);
    assert_eq!(s.disposable(after(600), true), None);
    assert_eq!(s.ready(a), Some((now, false)));
    assert_eq!(s.ready(a), None);
    s.hidden = Some(now);
    assert_eq!(s.disposable(after(0), true), None);
    assert_eq!(s.disposable(after(30), true), None);
    assert_eq!(s.disposable(after(89), true), None);
    assert_eq!(s.disposable(after(90), false), None);
    assert_eq!(s.disposable(after(3600), false), None);
    assert_eq!(s.disposable(after(3610), true), None);
    assert_eq!(s.disposable(after(3699), true), None);
    assert_eq!(s.disposable(after(3700), true), Some(a));
    let b = s.begin(after(3701), true);
    assert_eq!(s.disposable(after(4700), true), None);
    assert_eq!(s.ready(a), None);
    assert_eq!(s.ready(b), Some((after(3701), true)));
}
