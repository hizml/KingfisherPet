// 翡 · Windows 壳:透明置顶窗 + 托盘 + 常驻服务。
//
// 行为判断全在 kf-core 的脑里(`kf-core/src/brain`);壳线程(`shell/`)是它的执行器。这个文件只做装配:
// 把系统的事(睡眠 / 锁屏 / 全屏 / 放音 / 邻居消息 / 托盘点击)报给壳线程,把设置窗、更新弹窗、托盘接上。
//
// WebView 里没有任何权威状态,也没有判断:主窗只管换帧与出声,舞台窗只管画,设置窗与更新窗是表单。

mod kflog;
pub mod lan;
mod prefs;
mod settings_window;
mod shell;
mod system;
mod windows;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use kf_core::brain::{DevAction, Event, MenuAction};
use shell::prefs::State;
use shell::runtime::{ShellHandle, Snapshot};
use shell::{Msg, Settings, TrayLine};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Listener, Manager};

/// 壳线程的句柄(启动之后才有)
static SHELL: OnceLock<ShellHandle> = OnceLock::new();
static MEDIA_MUTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn shell() -> Option<&'static ShellHandle> {
    SHELL.get()
}

/// 壳现在怎么样(壳还没起来时字段全为零值)
pub(crate) fn snapshot() -> Snapshot {
    shell().map(ShellHandle::snapshot).unwrap_or_default()
}

/// 给脑报一件事(任何线程都可调;永不阻塞在壳上)
pub(crate) fn tell(ev: Event) {
    if let Some(h) = shell() {
        h.send(Msg::Event(ev));
    }
}

/// 系统在 / 不在放声音(只影响叫声)
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn tell_media(on: bool) {
    MEDIA_MUTED.store(on, Ordering::Relaxed);
    if let Some(h) = shell() {
        h.send(Msg::Media(on));
    }
}

// ───────── 托盘里的三行状态(状态可见纪律:当前档 / 不可用 / 邻居都在这,不弹窗)─────────

static GROWTH_TITLE: Mutex<Option<String>> = Mutex::new(None);
static WEATHER_TITLE: Mutex<Option<String>> = Mutex::new(None);
static LAN_TITLE: Mutex<Option<String>> = Mutex::new(None);
static LAN_MENU_ON: AtomicBool = AtomicBool::new(false);
static LAN_READY: AtomicBool = AtomicBool::new(false);

/// 菜单「检查更新」是否有新版标注(自动检查静默发现新版 → 只标菜单,点击才弹详情)
static UPDATE_BADGE: AtomicBool = AtomicBool::new(false);

/// 主窗渲染器最近一次报心跳的时刻(墙上时钟,毫秒;0 = 还没收到过)
static LAST_HB: AtomicI64 = AtomicI64::new(0);

/// 壳 / 天气线程报一行托盘状态(None = 隐藏这一行),随后重建菜单
pub fn set_tray_line(app: &tauri::AppHandle, line: TrayLine, text: Option<String>) {
    let slot = match line {
        TrayLine::Growth => &GROWTH_TITLE,
        TrayLine::Weather => {
            let _=app.emit_to("settings","weather-summary",&text);
            &WEATHER_TITLE
        },
        TrayLine::Lan => &LAN_TITLE,
    };
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = text;
    refresh_menu(app);
}

#[tauri::command]
fn set_update_badge(app: tauri::AppHandle, on: bool) {
    UPDATE_BADGE.store(on, Ordering::Relaxed);
    refresh_menu(&app);
}

// ───────── 界面语言 ─────────

/// 系统首选语言是不是中文:zh 开头 → 中文。用 reg.exe 查注册表(纯 std + CommandExt,不依赖 windows crate
/// 的 feature——Win32_Globalization 在 CI 上 feature 门控行为不稳)。结果缓存(系统语言运行期不会变)。
fn is_zh() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use std::process::Command;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let out = Command::new("reg")
                .args(["query", r"HKCU\Control Panel\International", "/v", "LocaleName"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            if let Ok(o) = out {
                return String::from_utf8_lossy(&o.stdout).to_lowercase().contains("zh-");
            }
            false
        }
        #[cfg(not(windows))]
        {
            // dev(mac/linux):看 LANG/LC_ALL
            std::env::var("LANG")
                .or_else(|_| std::env::var("LC_ALL"))
                .map(|v| v.to_lowercase().starts_with("zh"))
                .unwrap_or(false)
        }
    })
}

fn language(root: &serde_json::Value) -> (&'static str, bool) {
    match root.get("lang").and_then(serde_json::Value::as_str) {
        Some("zh") => ("zh", true),
        Some("en") => ("en", false),
        _ => ("system", is_zh()),
    }
}

pub fn ui_lang_zh() -> bool {
    prefs::menu_flags().0
}

// ───────── 设置 ─────────

fn settings_from(state: &State, zh: bool, lan_enabled: bool) -> Settings {
    Settings {
        theme: state.ui.theme.clone(),
        activity: state.ui.activity,
        speed: state.ui.speed,
        sound: state.ui.sound,
        peck_screen: state.ui.peck,
        lan_enabled,
        lan_duet: state.ui.lan_duet,
        zh,
    }
}

/// 状态换了一份(设置改了 / 老版本迁移完 / 局域网开关):整份推给壳与渲染器。
/// `theme_changed`:主题真的换了才叫渲染器换装(换装要重载帧表,拖滑杆时别白做)
pub(crate) fn on_state_reloaded(app: &tauri::AppHandle, state: &State, theme_changed: bool) {
    publish_settings(app, state, theme_changed, ui_lang_zh(), lan_cfg_load().on);
}

fn publish_settings(app: &tauri::AppHandle, state: &State, theme_changed: bool, zh: bool, lan_enabled: bool) {
    if let Some(h) = shell() {
        if theme_changed {
            h.send(Msg::Theme(state.ui.theme.clone()));   // 连命中掩码一起换
        }
        h.send(Msg::Settings(settings_from(state, zh, lan_enabled)));
    }
    if theme_changed {
        let _ = app.emit("theme", state.ui.theme.clone());
    }
    let _ = app.emit("settings", serde_json::json!({ "speed": state.ui.speed, "sound": state.ui.sound }));
    refresh_menu(app);
}

/// 设置窗打开时拉的一份真值(以前靠两个 WebView 的 localStorage 互推,总是对不上)
#[tauri::command]
async fn settings_get() -> Result<serde_json::Value, String> {
    let (state, root) = prefs::settings_snapshot().map_err(|e| format!("settings read failed ({:?})",e.kind()))?;
    Ok(settings_json(&state, language(&root)))
}

fn settings_json(state: &State, (lang, zh): (&str, bool)) -> serde_json::Value {
    let w = &state.weather;
    let status = shell::weathersvc::status_text();
    serde_json::json!({
        "theme": state.ui.theme,
        "previous_theme": state.previous_theme,
        "activity": state.ui.activity,
        "speed": state.ui.speed,
        "sound": state.ui.sound,
        "peck": state.ui.peck,
        "lan_duet": state.ui.lan_duet,
        "lang": lang,
        "zh": zh,
        "openTicket": settings_window::ticket(),
        "weather": {
            "summary": WEATHER_TITLE.lock().unwrap_or_else(|e|e.into_inner()).clone(),
            "on": w.on, "city": w.city, "provider": w.provider, "key": w.key, "host": w.host,
            "status": if w.on && status == "off" {"pending"} else {status},
        },
    })
}

/// 改一项设置(键与值都是字符串,沿用设置窗以前的事件载荷格式)。返回改完的真值。
#[tauri::command]
async fn settings_set(app: tauri::AppHandle, key: String, value: String) -> Result<serde_json::Value, String> {
    apply_setting(&app, &key, &value)
}

/// 设置命令与托盘菜单共用的本体
fn apply_setting(app: &tauri::AppHandle, key: &str, value: &str) -> Result<serde_json::Value, String> {
    let (state, root) = prefs::try_update(|s, root| {
        match key {
            "activity" => {
                if let Ok(v) = value.parse::<f64>() {
                    s.ui.activity = v;
                }
            }
            "speed" => {
                if let Ok(v) = value.parse::<f64>() {
                    s.ui.speed = v;
                }
            }
            "sound" => s.ui.sound = value == "true",
            "peck" => s.ui.peck = value == "true",
            "lan_duet" => s.ui.lan_duet = value == "true",
            "lang" if matches!(value, "zh" | "en" | "system") => shell::prefs::legacy_set(root, "lang", value),
            "weather_on" => s.weather.on = value == "true",
            "weather_city" => s.weather.city = value.to_string(),
            "weather_provider" => s.weather.provider = value.to_string(),
            "weather_key" => s.weather.key = value.to_string(),
            "weather_host" => s.weather.host = value.to_string(),
            _ => {}
        }
        // 脏值在 prefs::update 里统一钳回合法范围(NaN / 越界 / 不认识的主题名回默认)
    }).map_err(|e| format!("settings write failed ({:?})", e.kind()))?;
    let lang = language(&root);
    if key == "lang" {
        let _ = app.emit("lang", value.to_string());
        crate::kflog::kflog(&format!("lang → {value}"));
    }
    // The same committed snapshot contains the LAN and language flags.
    // Applying a slider value must not reread settings.json or generate a token.
    let lan_on = lan_cfg_from_root(&root).is_ok_and(|c| c.on);
    publish_settings(app, &state, false, lang.1, lan_on);
    if key.starts_with("weather_") {
        shell::weathersvc::invalidate(app);
    }
    Ok(settings_json(&state, lang))
}

/// 更新检查的结果
#[derive(Debug, PartialEq, serde::Serialize)]
struct UpdateCheck {
    /// 线上最新版的 tag(限流 / 异常响应拿不到就是 None)
    latest: Option<String>,
    current: String,
    has_new: bool,
}

/// 查更新:问 GitHub 最新 release 的 tag,和当前版本比。比较逻辑在 kf-core(与 Mac 同一份)。
/// 网络级失败 3 秒后重试一次(系统代理的境外节点抖动,实机验证);HTTP 状态码不重试。
/// 联网是阻塞调用,所以放线程池上跑(`spawn_blocking`):同步命令会占着主线程,托盘与窗口全冻。
///
/// `json` = 页面用浏览器网络栈取回来的报文;不传就由这里自己联网。留这条入口是因为这里的 HTTP 库只认系统设置里的
/// "手动代理服务器",不执行"自动配置脚本"(PAC)——PAC 模式下等于直连。页面的网络栈(WebView2)两种都认,
/// 所以页面先问这里、取不到再自己去取,把报文交回来。判断(解析与比较)仍然只在这一份。
#[tauri::command]
async fn update_check(app: tauri::AppHandle, json: Option<String>) -> Result<UpdateCheck, String> {
    tauri::async_runtime::spawn_blocking(move || match json {
        Some(text) => Ok(from_release_json(&text, &app.package_info().version.to_string())),
        None => update_check_blocking(&app),
    })
    .await
    .map_err(|e| e.to_string())?
}

const RELEASES_LATEST: &str = "https://api.github.com/repos/hizml/KingfisherPet/releases/latest";

fn update_check_blocking(app: &tauri::AppHandle) -> Result<UpdateCheck, String> {
    let client = shell::weather::http_client().ok_or_else(|| "HTTP 客户端建不起来".to_string())?;
    let current = app.package_info().version.to_string();
    let mut last_err = String::new();
    for attempt in 0..2 {
        if attempt == 1 {
            std::thread::sleep(std::time::Duration::from_secs(3));
            crate::kflog::kflog(&format!("update: 检查网络失败({last_err}),3s 后重试一次"));
        }
        let resp = client.get(RELEASES_LATEST).header("Accept", "application/vnd.github+json").send();
        match resp {
            Ok(r) if !r.status().is_success() => return Err(format!("HTTP {}", r.status().as_u16())),
            Ok(r) => {
                let text = r.text().map_err(|e| e.to_string())?;
                crate::kflog::kflog(&format!("update: 取到 release 信息({} 字节)", text.len()));
                return Ok(from_release_json(&text, &current));
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("网络失败({last_err})"))
}

/// 从 GitHub release 接口的报文里取 tag 并与当前版本比。拿不到 tag_name(限流 / 异常响应)= 当没有新版:
/// 宁可这次不提示,不弹"发现新版本 undefined"
fn from_release_json(text: &str, current: &str) -> UpdateCheck {
    let tag = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v.get("tag_name").and_then(|t| t.as_str()).map(str::to_string));
    let has_new = tag.as_deref().map(|t| kf_core::version::is_newer(t, current)).unwrap_or(false);
    UpdateCheck { latest: tag, current: current.to_string(), has_new }
}

/// Only a rendered visitor on the transparent effects stage can answer its own flight.
#[tauri::command]
fn visitor_landed(window: tauri::WebviewWindow, token: u32, tagged: bool) {
    if window.label() == "poop" && token != 0 {
        tell(Event::VisitorSettled { token, tagged });
    }
}

#[tauri::command]
fn sprite_tap(window: tauri::WebviewWindow, start_ms: i64, end_ms: i64) {
    if window.label() == "main" {
        if let Some(h) = shell() {
            h.send(Msg::SpriteTap { start_ms, end_ms });
        }
    }
}

/// 渲染器启动时问一句:现在该画什么(状态在 Rust,页面重载后要能对上)
#[tauri::command]
fn renderer_state() -> serde_json::Value {
    let s = snapshot();
    let (state, zh) = prefs::menu_snapshot();
    serde_json::json!({
        "anim": if s.anim.is_empty() { "egg".to_string() } else { s.anim.clone() },
        "miss_elapsed_ms": s.miss_elapsed_ms,
        "anim_elapsed_ms": s.anim_elapsed_ms,
        "media": MEDIA_MUTED.load(Ordering::Relaxed),
        "facing_right": s.facing_right,
        "sleeping": s.sleeping,
        "dnd": s.dnd,
        "theme": state.ui.theme,
        "speed": state.ui.speed,
        "sound": state.ui.sound,
        "zh": zh,
    })
}

// ───────── 层级 ─────────

/// 三窗层级链:树枝/阴影/屎/特效舞台(poop)最上 → 鸟(main)居中 → 裂纹(crack)最下
/// (裂纹必须被鸟盖住——用户报告过"第二次啄的裂纹盖住鸟";树枝要托在鸟脚前面,也是用户要求)。
/// Windows 置顶段内"谁刚置顶谁在上",任何一次 TOPMOST 断言都会打乱链,所以统一在这里收敛:
/// 调用顺序必须反过来(先 crack、再 main、最后 poop)。
/// 鸟窗自己移动时不再动层级(`SWP_NOZORDER`),所以这只是兜底:系统环每 2 秒、看门狗每 15 秒,窗口显示后各补一次。
pub fn assert_z(app: &tauri::AppHandle) {
    for label in ["crack", "main", "poop"] {
        if let Some(w) = app.get_webview_window(label) {
            windows::raise_no_show(&w);
        }
    }
}

// ───────── 诊断 ─────────

/// 诊断(主链路,Rust 一手包办,不依赖前端):Win32 实测 + 壳状态写报告 + 记事本打开。
/// 前端随后可用 diag_append 追加 webview 侧数据(追加不重开)。
fn diag_run(app: &tauri::AppHandle) {
    let mut rpt = String::new();
    rpt.push_str("=== KingfisherPet 坐标诊断 ===\n");
    rpt.push_str(&format!("version: {}\n", app.package_info().version));
    rpt.push_str(&format!("kf-core: {}\n", kf_core::VERSION));
    rpt.push_str(&format!("dpi_awareness(0=unaware/1=system/2=per-monitor): {}\n", windows::dpi_awareness()));
    rpt.push_str("monitors[rcMonitor l,t,r,b | rcWork l,t,r,b | dpi](物理):\n");
    for (i, m) in windows::diag_monitors().iter().enumerate() {
        rpt.push_str(&format!("  #{} monitor({},{},{},{}) work({},{},{},{}) dpi={}\n",
                              i, m.0, m.1, m.2, m.3, m.4, m.5, m.6, m.7, m.8));
    }
    if let Some(w) = app.get_webview_window("main") {
        if let Some(r) = windows::diag_main_window(&w) {
            rpt.push_str(&format!("main GetWindowRect(l,t,r,b)={} {} {} {} dpi={}\n", r.0, r.1, r.2, r.3, r.4));
        }
        #[cfg(windows)]
        if let Ok(h) = w.hwnd() {
            rpt.push_str(&format!("work_area_cmd(main): {:?}\n", windows::work_area(h.0 as isize)));
            let f = windows::bird_facts(h.0 as isize);
            rpt.push_str(&format!(
                "bird_facts: monitor({},{},{},{}) work({},{},{},{}) origin=({},{}) scale={} cursor=({},{})\n",
                f.monitor.x, f.monitor.y, f.monitor.w, f.monitor.h, f.work.x, f.work.y, f.work.w, f.work.h,
                f.origin.0, f.origin.1, f.scale, f.cursor.0, f.cursor.1
            ));
        }
        rpt.push_str(&format!("main is_visible: {:?}\n", w.is_visible()));
    }
    let s = snapshot();
    rpt.push_str(&format!("shell: anim={} visible={} sleeping={} dnd={} dragging={} stalled={} steps={} ticked_at={}\n",
                          s.anim, s.visible, s.sleeping, s.dnd, s.dragging, s.stalled, s.steps, s.ticked_at_ms));
    rpt.push_str(&format!("growth: intimacy={} hatch={} day={} day_gain={}\n",
                          s.growth.intimacy, s.growth.hatch_count, s.growth.day, s.growth.day_gain));
    let labels: Vec<String> = app.webview_windows().keys().cloned().collect();
    rpt.push_str(&format!("app windows(实际存在): {:?}\n", labels));
    rpt.push_str("\n=== kf.log 尾部(最近 60 行) ===\n");
    rpt.push_str(&kflog::tail(60));

    let dir = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d))
        .unwrap_or_else(|_| std::env::temp_dir());
    let dir = dir.join("KingfisherPet");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("diagnostics.txt");
    if let Err(e) = std::fs::write(&path, rpt) {
        println!("[diag] 写失败 {}: {}", path.display(), e);
        return;
    }
    println!("[diag] {}", path.display());
    let _ = open::that(&path);
}

/// 关于窗「诊断信息」按钮:主报告 + 记事本
#[tauri::command]
fn diag_cmd(app: tauri::AppHandle) {
    diag_run(&app);
}

/// 前端诊断数据追加(不重开记事本;主报告由 diag_cmd 保证落地)
#[tauri::command]
fn diag_append(payload: String) {
    let dir = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d))
        .unwrap_or_else(|_| std::env::temp_dir());
    let path = dir.join("KingfisherPet").join("diagnostics.txt");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
        let _ = writeln!(f, "\n=== Webview(JS 收集) ===\n{}\n", payload);
    }
}

/// 打开外部 URL(检查更新跳转下载页;Windows 用 ShellExecuteW,其余平台空壳)
#[cfg(windows)]
#[tauri::command]
fn open_url(url: String) {
    use ::windows::core::PCWSTR;
    use ::windows::Win32::UI::Shell::ShellExecuteW;
    use ::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    // 评审 R1:这是唯一 webview→Shell 桥,字符串直通 ShellExecuteW;
    // 白名单收紧:仅 https + github.com 域 + ms-settings: 深链(现有调用面就这么大)
    let ok = if url.starts_with("https://") {
        let host = url.trim_start_matches("https://").split('/').next().unwrap_or("");
        host == "github.com" || host.ends_with(".github.com")
    } else {
        url.starts_with("ms-settings:")
    };
    if !ok {
        // 按字符截断:字节切片撞 UTF-8 边界即 panic
        crate::kflog::kflog(&format!("open_url: 拒绝白名单外 URL({})", url.chars().take(60).collect::<String>()));
        return;
    }
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let vw = wide("open");
    let uw = wide(&url);
    unsafe {
        let _ = ShellExecuteW(None, PCWSTR(vw.as_ptr()), PCWSTR(uw.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}
#[cfg(not(windows))]
#[tauri::command]
fn open_url(_url: String) {}

// ───────── 局域网小鸟:配置、托盘、动作 ─────────

/// LAN 配置唯一权威(v1.7.5 老板实锤:localStorage 随设置窗关闭丢失,勾不保)。
/// on/name/allowed/denied 全在这里;开关即启停服务。
#[derive(serde::Serialize, serde::Deserialize, Clone, Default, PartialEq)]
pub(crate) struct LanCfg {
    on: bool,
    name: String,
    allowed: Vec<String>,
    denied: Vec<String>,
    /// 对方端已把我加入 allowed(PAIR 消息同步;双向配对判定=allowed+inbound 同时命中)
    #[serde(default)]
    inbound: Vec<String>,
    /// 本机身份令牌(随机 16 hex,首载生成;所有出站消息携带——假冒代号没有它即被丢弃)
    #[serde(default)]
    my_token: String,
    /// 邻居名 → 对方机器令牌(PAIR 首次交换落账,first-wins 防抢注)
    #[serde(default)]
    tokens: HashMap<String, String>,
}

// Both the webview and network reader can change one serialized LAN record.
// Keep read/modify/save together. Never call sockets, UI or STATE while locked.
static LAN_CFG_LOCK: Mutex<()> = Mutex::new(());

fn lan_cfg_from_root(root: &serde_json::Value) -> std::io::Result<LanCfg> {
    match root.get("lan_cfg") {
        None => Ok(LanCfg::default()),
        Some(serde_json::Value::String(raw)) => Ok(serde_json::from_str(raw)?),
        Some(_) => Err(std::io::ErrorKind::InvalidData.into()),
    }
}

#[test]
fn bad_lan_settings_must_not_be_silently_replaced_with_defaults() {
    let mut root = serde_json::json!({});
    assert!(!lan_cfg_from_root(&root).unwrap().on);
    root["lan_cfg"] = serde_json::json!("{");
    assert!(lan_cfg_from_root(&root).is_err());
    let cfg = LanCfg { on: true, ..Default::default() };
    root["lan_cfg"] = serde_json::json!(serde_json::to_string(&cfg).unwrap());
    assert!(lan_cfg_from_root(&root).unwrap() == cfg);
}

fn lan_cfg_load_locked() -> std::io::Result<LanCfg> {
    let (_, root) = prefs::settings_snapshot()?;
    let mut c = lan_cfg_from_root(&root)?;
    if c.my_token.is_empty() {
        // 机器令牌首载生成(std-only 熵:纳秒×pid 混沌;威胁模型=挡随机冒名,非密码学)
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0x9e3779b9);
        let p = std::process::id() as u64;
        let mut h: u64 = 0xcbf29ce484222325;
        for b in format!("{n}-{p}-{n}").bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
        c.my_token = format!("{h:016x}");
        lan_cfg_save(&c)?;
    }
    Ok(c)
}

fn read_lan_cfg() -> std::io::Result<LanCfg> {
    let _guard = LAN_CFG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    lan_cfg_load_locked()
}

pub(crate) fn lan_cfg_load() -> LanCfg {
    read_lan_cfg().unwrap_or_default()
}

fn update_lan_cfg<R>(edit: impl FnOnce(&mut LanCfg) -> R) -> std::io::Result<(LanCfg, R)> {
    let _guard = LAN_CFG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = lan_cfg_load_locked()?;
    let before = cfg.clone();
    let result = edit(&mut cfg);
    if cfg != before { lan_cfg_save(&cfg)?; }
    Ok((cfg, result))
}

/// 令牌落账(first-wins):已存且不同=false(疑似假冒,调用方丢弃);未存/一致=true
pub(crate) fn lan_token_remember(name: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    update_lan_cfg(|c| match c.tokens.get(name) {
        Some(stored) => stored == token,
        None => {
            c.tokens.insert(name.to_string(), token.to_string());
            true
        }
    }).is_ok_and(|(_, remembered)| remembered)
}

/// 对外暴露给 lan.rs:取已存令牌(校验动作用)
pub(crate) fn lan_token_of(name: &str) -> Option<String> {
    lan_cfg_load().tokens.get(name).cloned()
}

fn lan_cfg_save(c: &LanCfg) -> std::io::Result<()> {
    let serialized = serde_json::to_string(c)?;
    prefs::try_update(|_, root| shell::prefs::legacy_set(root, "lan_cfg", &serialized))?;
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// 设置窗:读 / 改局域网配置(开关、允许、拒绝、移除)。返回改完的配置。
#[tauri::command]
async fn lan_config(app: tauri::AppHandle, on: Option<bool>, allow: Option<String>, deny: Option<String>,
              unallow: Option<String>, undeny: Option<String>) -> Result<LanCfg, String> {
    let failed = |e: std::io::Error| format!("LAN settings unavailable ({:?})", e.kind());
    if on.is_none() && allow.is_none() && deny.is_none() && unallow.is_none() && undeny.is_none() {
        return read_lan_cfg().map_err(failed);
    }
    let (c, (power_changed, notices)) = update_lan_cfg(|c| {
        let old = c.on;
        let mut notices = Vec::new();
        if let Some(v) = on { c.on = v; }
        if c.on && c.name.is_empty() { c.name = lan::Lan::lan_codename_stub(); }
        if let Some(n) = allow {
            if !c.allowed.contains(&n) { c.allowed.push(n.clone()); }
            c.denied.retain(|x| x != &n);
            notices.push((n, true));
        }
        if let Some(n) = deny {
            if !c.denied.contains(&n) { c.denied.push(n.clone()); }
            c.allowed.retain(|x| x != &n);
            notices.push((n, false));
        }
        if let Some(n) = unallow {
            c.allowed.retain(|x| x != &n);
            notices.push((n, false));
        }
        if let Some(n) = undeny { c.denied.retain(|x| x != &n); }
        (old != c.on, notices)
    }).map_err(failed)?;
    // Never notify peers or start discovery before our own write succeeds.
    for (peer, paired) in notices { lan::lan_notify_pair(&peer, paired, &app); }
    if power_changed {
        if c.on {
            let theme = prefs::load().ui.theme;
            match lan::lan_start(app.clone(), c.name.clone(), theme) {
                Ok(()) => crate::kflog::kflog(&format!("lan: 开启 {}", c.name)),
                Err(e) => crate::kflog::kflog(&format!("lan: 开启失败({e})")),
            }
        } else {
            let _ = lan::lan_stop();
            crate::kflog::kflog("lan: 已关闭");
        }
        let state = prefs::load();
        on_state_reloaded(&app, &state, false);
    }
    sync_lan_tray(&app);
    Ok(c)
}

/// 在线邻居名单(设置窗的邻居列表用)
#[tauri::command]
fn lan_peers() -> Vec<String> {
    lan::lan_peers()
}

fn join_names(v: &[String], zh: bool) -> String {
    v.join(if zh { "、" } else { ", " })
}

/// 托盘状态行 + 串门 / 送鱼子菜单的可用态(状态可见纪律;邻居名单一变就重算)
fn sync_lan_tray(app: &tauri::AppHandle) {
    let zh = ui_lang_zh();
    let c = lan_cfg_load();
    if !c.on {
        LAN_MENU_ON.store(false, Ordering::Relaxed);
        LAN_READY.store(false, Ordering::Relaxed);
        set_tray_line(app, TrayLine::Lan, None);
        return;
    }
    let peers = lan::lan_peers();
    let dual: Vec<String> = peers.iter().filter(|n| c.allowed.contains(n) && c.inbound.contains(n)).cloned().collect();
    let half: Vec<String> = peers.iter().filter(|n| c.allowed.contains(n) && !c.inbound.contains(n)).cloned().collect();
    let pending: Vec<String> = peers.iter().filter(|n| !c.allowed.contains(n) && !c.denied.contains(n)).cloned().collect();
    let title = if !dual.is_empty() {
        if zh { format!("🐦 邻居:{}(🤝双向已配对)", join_names(&dual, true)) } else { format!("🐦 Neighbors: {} (paired)", join_names(&dual, false)) }
    } else if !half.is_empty() {
        if zh { format!("🐦 邻居:{}(已允许,等对方确认)", join_names(&half, true)) } else { format!("🐦 Neighbors: {} (awaiting their confirm)", join_names(&half, false)) }
    } else if !pending.is_empty() {
        if zh { format!("🐦 发现邻居:{}(设置里配对)", join_names(&pending, true)) } else { format!("🐦 Neighbor found: {}", join_names(&pending, false)) }
    } else if zh {
        "🐦 邻居:暂无(局域网)".to_string()
    } else {
        "🐦 Neighbors: none (LAN)".to_string()
    };
    LAN_MENU_ON.store(true, Ordering::Relaxed);
    LAN_READY.store(!dual.is_empty(), Ordering::Relaxed);
    // 冷却在各菜单打开时按串门时间即时计算，邻居名单不变也能自然到期。
    set_tray_line(app, TrayLine::Lan, Some(title));
}

/// 动作反馈:托盘状态行临时换成结果文案,5 秒后恢复真值
fn lan_flash(app: &tauri::AppHandle, text: String) {
    set_tray_line(app, TrayLine::Lan, Some(text));
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(5));
        sync_lan_tray(&app2);
    });
}

/// 托盘「去邻居家串门」「给邻居送条鱼」:先判双向与冷却,再发送;每一步都给托盘文案(老板实锤"点了没反应")。
/// `want_target` = 子菜单点名的邻居(None = 第一个双向在线的)
pub fn lan_act(app: &tauri::AppHandle, kind: &str, want_target: Option<&str>) {
    if !action_ready(&snapshot()) { return; }
    let zh = ui_lang_zh();
    let peers = lan::lan_peers();
    let c = lan_cfg_load();
    let half: Vec<String> = peers.iter().filter(|n| c.allowed.contains(n)).cloned().collect();
    let mut dual: Vec<String> = peers.iter().filter(|n| c.allowed.contains(n) && c.inbound.contains(n)).cloned().collect();
    if let Some(t) = want_target {
        dual.retain(|n| n == t);
    }
    let Some(target) = dual.first().cloned() else {
        let msg = if want_target.is_some_and(|t| !peers.iter().any(|name|name==t)) {
            if zh { "这位邻居已离线" } else { "This neighbor is offline" }
        } else if half.is_empty() {
            if zh { "🐦 没有已配对的在线邻居(设置里配对)" } else { "🐦 Need mutual pairing first" }
        } else if zh {
            "🐦 串门/送鱼需对方也确认配对(现在是单向)"
        } else {
            "🐦 Need mutual pairing first"
        };
        lan_flash(app, msg.to_string());
        return;
    };
    if kind == "visit" {
        // 冷却只由发送端守(每对邻居 30 分钟,发送方记;接收端曾双重拦截 = 老板实锤"没鸟飞过去")
        let now = now_ms();
        let last = prefs::load().lan_visits.get(&target).copied();
        if !kf_core::lan::visit_allowed(now, last) {
            let min = kf_core::lan::visit_cd_min(now, last);
            lan_flash(app, if zh { format!("🐦 串门冷却中,还剩 {min} 分钟(每对邻居 30 分钟一次)") } else { format!("🐦 Visit cooldown, {min} min left") });
            return;
        }
    }
    let sent = lan::lan_send(kind.to_string(), Some(target)).ok().flatten();
    match sent.as_deref() {
        Some(name) => {
            if kind == "visit" {
                // A vanished peer or a failed write consumes no visit cooldown.
                prefs::update(|s, _| { s.lan_visits.insert(name.to_string(),now_ms()); });
                tell(Event::LanDepart);   // 本鸟真的飞去串门
            }
            let msg = match (kind, zh) {
                ("visit", true) => format!("🐦 已去 {name} 家串门(对方屏幕见)"),
                ("fish", true) => format!("🐦 已给 {name} 送鱼(对方+亲密度)"),
                (_, true) => "🐦 已发送".to_string(),
                _ => "🐦 Sent".to_string(),
            };
            lan_flash(app, msg);
        }
        None => lan_flash(app, if zh { "🐦 发送失败(连接断开?)" } else { "🐦 Send failed" }.to_string()),
    }
}

/// 托盘「串门 / 送鱼」子菜单项的 id 前缀(`子菜单项 id = 前缀 + 邻居名`)与对应的动作。
/// 构造和分发复用相同的前缀，避免漏掉冒号时点击菜单没有反应。
const LAN_MENU_VISIT: &str = "lanvisit:";
const LAN_MENU_FISH: &str = "lanfish:";
const LAN_MENU_ACTIONS: [(&str, &str); 2] = [(LAN_MENU_VISIT, "visit"), (LAN_MENU_FISH, "fish")];
/// 没有双向配对的在线邻居时,子菜单里那个禁用占位项的名字
const LAN_MENU_NONE: &str = "none";

/// 无关菜单项返回 None，占位项保留动作但没有目标。
fn lan_menu_action(id: &str) -> Option<(&'static str, Option<&str>)> {
    LAN_MENU_ACTIONS.iter().find_map(|(prefix, kind)| {
        let name = id.strip_prefix(prefix)?;
        Some((*kind, (name != LAN_MENU_NONE).then_some(name)))
    })
}

/// 对唱应答冷却(每邻居 10 秒:恶意刷叫防线的轻量修法)
static PEEP_ANSWER_AT: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);

/// lan.rs 回调:PAIR/UNPAIR 到达 → 更新 inbound 持久化(名单管理 / 双向判定共用)
pub(crate) fn lan_pair_update(name: &str, paired: bool) {
    if let Err(e) = update_lan_cfg(|c| {
        if paired {
            if !c.inbound.iter().any(|n| n == name) { c.inbound.push(name.to_owned()); }
        } else {
            c.inbound.retain(|n| n != name);
        }
    }) {
        kflog::kflog(&format!("lan: pair update failed {:?}", e.kind()));
    }
}

/// 邻居消息到了(lan.rs 调):配对变化进托盘;对唱 / 串门 / 送鱼报给脑(配对与冷却在这里判)
pub(crate) fn on_lan_event(app: &tauri::AppHandle, kind: &str, name: &str, theme: Option<&str>) {
    let zh = ui_lang_zh();
    if kind == "peersChanged" || kind == "pair" {
        sync_lan_tray(app);
        let _ = app.emit_to("settings", "lan-peers-changed", ());   // 只有设置窗的邻居列表听它
        return;
    }
    let c = lan_cfg_load();
    if !c.on || !action_ready(&snapshot()) || c.denied.iter().any(|n| n == name)
        || (matches!(kind, "fish" | "visit") && !c.allowed.iter().any(|n| n == name)) {
        return;
    }
    match kind {
        "peep" => {
            let now = now_ms();
            let mut g = PEEP_ANSWER_AT.lock().unwrap_or_else(|e| e.into_inner());
            let map = g.get_or_insert_with(HashMap::new);
            // 冷却中的对唱不答(防刷;判定在 kf-core,可测)
            if !kf_core::lan::answer_cd_ok(now, map.get(name).copied()) {
                return;
            }
            map.insert(name.to_string(), now);
            drop(g);
            crate::kflog::kflog(&format!("lan: 邻居对唱 {name}"));
            tell(Event::LanPeep);
        }
        "visit" => {
            tell(Event::LanVisit { name: name.to_string(), theme: theme.unwrap_or("").to_string() });
            lan_flash(app, if zh { format!("🐦 {name} 来串门了(它在你屏幕上)") } else { format!("🐦 {name} is visiting your screen") });
        }
        "fish" => {
            tell(Event::LanFish { name: name.to_string() });
            lan_flash(app, if zh { format!("🐦 收到 {name} 送的鱼") } else { format!("🐦 Fish from {name}") });
        }
        _ => {}
    }
}

// ───────── 开发测试触发(仅 KF_DEV_MENU=1 的托盘子菜单;生产构建无入口)─────────

const DEV_ACTIONS: &[(&str, &str)] = &[
    ("dev:visitor", "访客小鸟飞过"), ("dev:visit", "主动来访"), ("dev:hatch", "满级孵化彩蛋"),
    ("dev:forage", "觅食(叼虫)"), ("dev:hide", "躲雨(带雨幕)"), ("dev:shake", "雨后抖水"), ("dev:shiver", "寒颤(❄️)"),
    ("dev:puff", "炸毛(💢)"), ("dev:sleep", "打盹"), ("dev:sun", "太阳浴"),
    ("dev:fish", "俯冲捕鱼"), ("dev:feed", "喂鱼"), ("dev:poop", "拉屎"),
    ("dev:snow", "雪幕直出"), ("dev:rain", "雨幕直出"),
    ("dev:hour-deep", "模拟深夜(3点)"), ("dev:hour-dawn", "模拟清晨(7点)"), ("dev:hour-real", "恢复真实时间"),
    ("dev:growth+10", "亲密度+10"), ("dev:growth99", "亲密度=99"), ("dev:growth0", "亲密度清0"),
    ("dev:lan-peep", "局域网:广播对唱"), ("dev:lan-visit", "局域网:请求串门"), ("dev:lan-fish", "局域网:送鱼"),
    ("dev:wake-sim", "模拟唤醒(验帧冻结)"),
];

fn dev_enabled() -> bool {
    std::env::var("KF_DEV_MENU").as_deref() == Ok("1")
}

fn action_ready(s: &Snapshot) -> bool {
    s.visible && !s.dnd && (!s.sleeping || s.waking) && !s.falling && !s.dragging
}

#[test]
fn tray_actions_never_wake_an_unavailable_bird() {
    let active = Snapshot { visible:true, ..Snapshot::default() };
    assert!(action_ready(&active));
    assert!(action_ready(&Snapshot{sleeping:true,waking:true,..active.clone()}));
    for inactive in [
        Snapshot::default(),
        Snapshot { dnd:true, ..active.clone() },
        Snapshot { sleeping:true, ..active.clone() },
        Snapshot { falling:true, ..active.clone() },
        Snapshot { dragging:true, ..active.clone() },
    ] { assert!(!action_ready(&inactive)); }
    let dev: std::collections::HashSet<_> = DEV_ACTIONS.iter().map(|(id, _)| *id).collect();
    assert_eq!(dev.len(), DEV_ACTIONS.len());
    assert!(dev.contains("dev:shake") && dev.contains("dev:wake-sim"));
    assert!(dev.iter().all(|id| id.starts_with("dev:")));
}

fn dev_trigger(app: &tauri::AppHandle, name: &str) {
    if !dev_enabled() || !DEV_ACTIONS.iter().any(|(id,_)| id.strip_prefix("dev:") == Some(name)) {
        return;
    }
    if !name.starts_with("hour-") && !name.starts_with("growth") && !action_ready(&snapshot()) {
        return;
    }
    crate::kflog::kflog(&format!("dev: 触发 {name}"));
    let dev = |a: DevAction| tell(Event::Dev(a));
    match name {
        "visitor" => dev(DevAction::Visitor),
        "visit" => dev(DevAction::Visit),
        "hatch" => dev(DevAction::Hatch),
        "forage" => dev(DevAction::Forage),
        "hide" => dev(DevAction::Hide),
        "shake" => dev(DevAction::Shake),
        "shiver" => dev(DevAction::Shiver),
        "puff" => dev(DevAction::Puff),
        "sleep" => dev(DevAction::Sleep),
        "sun" => dev(DevAction::Sun),
        "fish" => dev(DevAction::Fish),
        "feed" => dev(DevAction::Feed),
        "poop" => dev(DevAction::Poop),
        "snow" | "rain" => {
            if let Some(h) = shell() {
                h.send(Msg::Fx(name.to_string()));
            }
        }
        "hour-deep" => set_dev_hour(Some(3), "深夜(3 点)"),
        "hour-dawn" => set_dev_hour(Some(7), "清晨(7 点)"),
        "hour-real" => set_dev_hour(None, "真实时间"),
        "growth+10" => {
            if let Some(h) = shell() {
                h.send(Msg::GrowthAdd(10, true));
            }
        }
        "growth99" => {
            if let Some(h) = shell() {
                h.send(Msg::GrowthSet(99));
            }
        }
        "growth0" => {
            if let Some(h) = shell() {
                h.send(Msg::GrowthSet(0));
            }
        }
        "lan-peep" => {
            let _ = lan::lan_send("peep".into(), None);
        }
        "lan-visit" => lan_act(app, "visit", None),
        "lan-fish" => lan_act(app, "fish", None),
        "wake-sim" => {
            // 只驱动宠物自身的挂起与恢复。单发 UserBack 会被正常清醒状态忽略。
            tell(Event::UserAway { system_sleep: true });
            tell(Event::UserBack);
        }
        _ => crate::kflog::kflog(&format!("dev: 未知触发 {name}")),
    }
}

fn set_dev_hour(hour: Option<u8>, what: &str) {
    prefs::update(|s, _| s.hour_override = hour);
    if let Some(h) = shell() {
        h.send(Msg::Hour(hour));
    }
    crate::kflog::kflog(&format!("dev: 昼夜→{what}"));
}

// ───────── 性能采样 ─────────

/// 差分 CPU% + 工作集 RSS 一行入 kflog(看门狗 15 秒节拍;v1.5.0 C 性能背书)。
/// CPU% = Δ(内核+用户时间)/Δ墙钟(与 macOS ps %cpu 同口径,多核可 >100)。首拍只记基线不出日志。
#[cfg(windows)]
fn perf_sample() {
    use std::sync::atomic::AtomicU64;
    static LAST_CPU_100NS: AtomicU64 = AtomicU64::new(0);
    static LAST_WALL_MS: AtomicU64 = AtomicU64::new(0);
    use ::windows::Win32::Foundation::FILETIME;
    use ::windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use ::windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    unsafe {
        let (mut fc, mut fe, mut fk, mut fu) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        if GetProcessTimes(GetCurrentProcess(), &mut fc, &mut fe, &mut fk, &mut fu).is_err() {
            return;
        }
        let lo_hi = |ft: &FILETIME| ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
        let cpu_100ns = lo_hi(&fk) + lo_hi(&fu);
        let wall_ms = now_ms() as u64;
        let prev_cpu = LAST_CPU_100NS.swap(cpu_100ns, Ordering::Relaxed);
        let prev_wall = LAST_WALL_MS.swap(wall_ms, Ordering::Relaxed);
        let mut rss_mb = 0.0f64;
        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32).is_ok() {
            rss_mb = pmc.WorkingSetSize as f64 / 1048576.0;
        }
        if prev_cpu == 0 || wall_ms <= prev_wall {
            return;
        }
        let d_cpu_ms = (cpu_100ns - prev_cpu) as f64 / 10_000.0;
        let d_wall_ms = (wall_ms - prev_wall) as f64;
        let cpu_pct = d_cpu_ms / d_wall_ms * 100.0;
        crate::kflog::kflog(&format!("PERF cpu={:.1}% rss={:.0}MB", cpu_pct, rss_mb));
    }
}
#[cfg(not(windows))]
fn perf_sample() {}   // mac dev:真数据走原生 WatchdogService(ps 采样),这里不重复

// ───────── 托盘菜单 ─────────

type MenuResult = tauri::Result<tauri::menu::Menu<tauri::Wry>>;

// Windows displays menu bitmaps at their native pixel size. Average premultiplied
// pixels when reducing the transparent pose, so light outlines do not turn grey.
fn icon_rgba(bytes: &[u8], size: usize) -> Option<tauri::image::Image<'static>> {
    let mut reader = png::Decoder::new(bytes).read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgba).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight || info.width != info.height { return None; }
    let w = info.width as usize;
    if size == 0 || w % size != 0 { return None; }
    let step = w / size;
    let mut pixels = vec![0; size * size * 4];
    for (i,pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i%size*step, i/size*step);
        let mut sum = [0u32; 4];
        for row in y..y + step {
            let offset = 4*(row*w+x);
            for px in rgba[offset..offset+4*step].chunks_exact(4) {
                for c in 0..3 { sum[c] += px[c] as u32 * px[3] as u32; }
                sum[3] += px[3] as u32;
            }
        }
        if sum[3] > 0 {
            for c in 0..3 { pixel[c] = (sum[c] / sum[3]) as u8; }
            pixel[3] = (sum[3] / (step*step) as u32) as u8;
        }
    }
    Some(tauri::image::Image::new_owned(pixels, size as u32, size as u32))
}

macro_rules! pose_icon {
    ($pose:literal, $size:literal) => {{
        static ICON: std::sync::OnceLock<Option<tauri::image::Image<'static>>> = std::sync::OnceLock::new();
        ICON.get_or_init(|| icon_rgba(include_bytes!(concat!("../../public/Sprites/fluff/", $pose,".png")), $size)).clone()
    }};
}

#[test]
fn tray_and_pose_icons_have_valid_bounds() {
    assert_eq!(pose_icon!("tray", 64).unwrap().width(),64);
    assert!(pose_icon!("fly_1", 16).unwrap().rgba().chunks_exact(4).any(|px| px[3] > 100));
}

// Registry reads can page in the autostart plugin while a click is pending.
// Remember the actual state at startup, refresh it after every toggle and on
// the existing maintenance interval so external changes are picked up as well.
static LOGIN_ENABLED: AtomicBool = AtomicBool::new(false);
fn refresh_login_state(app: &tauri::AppHandle) {
    use tauri_plugin_autostart::ManagerExt;
    if let Ok(on) = app.autolaunch().is_enabled() {
        LOGIN_ENABLED.store(on, Ordering::Release);
    }
}

// Keep one compact system menu on the UI thread. A slow or first WebView
// must not force decoding icons, looking up LAN peers or building submenus.
// Cache only the current combination, never an unbounded history of menus.
#[derive(Clone, Copy, PartialEq, Eq)]
struct QuickMenu {
    zh: bool,
    sound: bool,
    ready: bool,
    visible: bool,
    dnd: bool,
}

fn quick_items(key: QuickMenu) -> [(&'static str, &'static str, bool); 11] {
    [
        ("call", "召唤过来", "Call Over", key.ready),
        ("fish", "去抓条鱼", "Catch a Fish", key.ready),
        ("miss", "捕鱼翻车", "Fishing mishap", key.ready),
        ("feed", "喂条鱼", "Feed a Fish", key.ready),
        ("settings", "设置…", "Settings…", true),
        ("show", if key.visible {"隐藏"} else {"显示"}, if key.visible {"Hide"} else {"Show"}, !key.dnd),
        ("sound", if key.sound {"关闭声音"} else {"打开声音"}, if key.sound {"Mute"} else {"Unmute"}, true),
        ("audition", "试听鸟鸣", "Preview chirp", true),
        ("repair", "修复屏幕", "Repair Screen", true),
        ("full-menu", "更多互动…", "More interactions…", true),
        ("quit", "退出 翡", "Quit Fei", true),
    ].map(|(id, cn, en, enabled)| (id, if key.zh {cn} else {en}, enabled))
}

#[test]
fn native_shortcuts_preserve_actions_language_and_privacy_state() {
    let key = QuickMenu {zh: true, sound: false, ready: false, visible: false, dnd: true};
    let zh = quick_items(key);
    let en = quick_items(QuickMenu {zh:false,..key});
    assert!(zh.iter().zip(en).all(|(a,b)| a.0==b.0 && a.1!=b.1 && a.2==b.2));
    assert!(zh.contains(&("sound","打开声音",true)));
    assert!(zh.contains(&("show","显示",false)));
    assert!(zh.contains(&("settings","设置…",true)));
    assert!(zh.contains(&("fish","去抓条鱼",false)));
    assert_eq!(zh.iter().map(|r|r.0).collect::<std::collections::HashSet<_>>().len(),zh.len());
}

// The event loop can be inside WebView2 creation for several seconds. Own the
// native popup and its message loop on the existing tray click worker instead.
// Never use a main-thread HWND here. No app locks are held across the menu.
#[cfg(windows)]
fn worker_popup(key: QuickMenu, start: std::time::Instant) -> ::windows::core::Result<(Option<&'static str>, u128, u64)> {
    use ::windows::core::{w, HSTRING};
    use ::windows::Win32::{Foundation::{HWND, POINT, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*};
    struct Owner(HWND);
    impl Drop for Owner {
        fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.0); } }
    }
    struct Popup(HMENU);
    impl Drop for Popup {
        fn drop(&mut self) { unsafe { let _ = DestroyMenu(self.0); } }
    }
    let rows = quick_items(key);
    // Both handles are private to this worker, including every early return.
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt)?;
        let owner = Owner(CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("Fei"), WS_POPUP,
            pt.x, pt.y, 0, 0, None, None, None, None)?);
        let menu = Popup(CreatePopupMenu()?);
        for (i, (_, label, enabled)) in rows.iter().enumerate() {
            let flags = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
            AppendMenuW(menu.0, flags, i+1, &HSTRING::from(*label))?;
        }
        let _ = SetForegroundWindow(owner.0);
        let elapsed = start.elapsed().as_millis();
        let tick = ::windows::Win32::System::SystemInformation::GetTickCount64();
        let id = TrackPopupMenu(menu.0, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON |
            TPM_RIGHTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, None, owner.0, None).0;
        let _ = PostMessageW(Some(owner.0), WM_NULL, WPARAM(0), LPARAM(0));
        // TPM_RETURNCMD returns zero on dismissal. Do not reopen on cancel.
        let action = (id as usize).checked_sub(1).and_then(|i| rows.get(i))
            .filter(|r|r.2).map(|r|r.0);
        Ok((action, elapsed, tick))
    }
}

fn quick_menu(app: &tauri::AppHandle, (zh, sound): (bool, bool)) -> MenuResult {
    use tauri::menu::{Menu, MenuItem};
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(QuickMenu, Menu<tauri::Wry>)>> = const { std::cell::RefCell::new(None) };
    }
    let bird = snapshot();
    let ready = action_ready(&bird);
    let key = QuickMenu { zh, sound, ready, visible:bird.visible, dnd:bird.dnd };
    if let Some(menu) = CACHE.with(|c| c.borrow().as_ref().filter(|(k,_)| k == &key).map(|(_,m)| m.clone())) {
        return Ok(menu);
    }
    let menu = Menu::new(app)?;
    for (id, label, enabled) in quick_items(key) {
        menu.append(&MenuItem::with_id(app, id, label, enabled, None::<&str>)?)?;
    }
    CACHE.with(|c| { c.replace(Some((key, menu.clone()))); });
    Ok(menu)
}

// Middle-click and More still open the full native menu. No network, disk,
// icon decoding, or title locks on the normal emergency route.
fn system_menu(app: tauri::AppHandle, start: std::time::Instant, full: bool) {
    let popup = river_panel::NativePopup::begin(app.clone());
    let flags = prefs::menu_flags();
    #[cfg(windows)]
    if !full {
        let bird = snapshot();
        let key = QuickMenu { zh:flags.0, sound:flags.1, ready:action_ready(&bird), visible:bird.visible, dnd:bird.dnd };
        if let Ok((selected, elapsed, tick)) = worker_popup(key, start) {
            drop(popup);
            if let Some(id) = selected {dispatch_menu(&app,id.to_string());}
            // File I/O must not hold the native popup guard or delay a command.
            kflog::kflog(&format!("panel: native worker popup={elapsed}ms tick={tick} selected={}",selected.is_some()));
            return;
        }
        // Handle exhaustion or an unavailable desktop can prevent allocation.
        // In that case retain the existing Tauri fallback.
    }
    let details = full.then(|| {
        let (state, zh) = prefs::menu_snapshot();
        let auto_now = LOGIN_ENABLED.load(Ordering::Acquire);
        let peers = LAN_MENU_ON.load(Ordering::Relaxed).then(lan::dual_online_names);
        (state, zh, auto_now, peers)
    });
    let ready_ms = start.elapsed().as_millis();
    let ui = app.clone();
    let result = app.run_on_main_thread(move || {
        let dispatch_ms = start.elapsed().as_millis();
        let Some(w) = ui.get_webview_window("main") else { return };
        let menu = match details {
            Some((state, zh, auto_now, peers)) => build_menu(&ui, state, zh, auto_now, peers),
            None => quick_menu(&ui, flags),
        };
        let line = match menu {
            Ok(menu) => {
                let popup_ms = start.elapsed().as_millis();
                #[cfg(windows)]
                let popup_tick = unsafe { ::windows::Win32::System::SystemInformation::GetTickCount64() };
                #[cfg(not(windows))]
                let popup_tick = 0_u64;
                let result = w.popup_menu(&menu);
                format!("panel: native prepared={ready_ms}ms dispatch={dispatch_ms}ms popup={popup_ms}ms tick={popup_tick} ok={} full={full}",result.is_ok())
            }
            Err(e) => format!("panel: native build failed {e}"),
        };
        // Windows returns after the system popup has been dismissed.
        drop(popup);
        std::thread::spawn(move || kflog::kflog(&line));
    });
    if let Err(e) = result { kflog::kflog(&format!("panel: native dispatch failed {e}")); }
}

/// Keep the system navigation and keyboard support. Group actions by use.
fn build_menu(app: &tauri::AppHandle<tauri::Wry>, state: State, zh: bool, auto_now: bool,
              peers: Option<Vec<String>>) -> MenuResult {
    use tauri::menu::{CheckMenuItem, IconMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
    let t = |zh_txt: &str, en_txt: &str| -> String { (if zh { zh_txt } else { en_txt }).into() };

    let bird = snapshot();
    let available = action_ready(&bird);
    // ── 动作区(平铺,对应 Mac 菜单上半)──
    let call = IconMenuItem::with_id(app, "call", t("召唤过来", "Call Over"), available, pose_icon!("fly_1", 16), None::<&str>)?;
    let fish = IconMenuItem::with_id(app, "fish", t("去抓条鱼", "Catch a Fish"), available, pose_icon!("fly_fish_1", 16), None::<&str>)?;
    let miss = IconMenuItem::with_id(app, "miss", t("捕鱼翻车", "Fishing mishap"), available, pose_icon!("miss_92", 16), None::<&str>)?;
    let sing = IconMenuItem::with_id(app, "sing", t("唱一个", "Sing"), available, pose_icon!("sing_4", 16), None::<&str>)?;
    let feed = IconMenuItem::with_id(app, "feed", t("喂条鱼", "Feed a Fish"), available, pose_icon!("eat_3", 16), None::<&str>)?;
    let perch = IconMenuItem::with_id(app, "perch", t("停到窗口上", "Perch on a Window"), available, pose_icon!("idle_0", 16), None::<&str>)?;
    let peck = IconMenuItem::with_id(app, "peck", t("啄一下", "Peck"), available, pose_icon!("peck_1", 16), None::<&str>)?;
    let show = MenuItem::with_id(app, "show", if bird.visible { t("隐藏", "Hide") } else { t("显示", "Show") }, !bird.dnd, None::<&str>)?;
    let lan_ready = available && LAN_MENU_ON.load(Ordering::Relaxed) && LAN_READY.load(Ordering::Relaxed);   // 无邻居置灰
    // v1.7.22 二级子菜单选目标(老板令):多邻居时 串门/送鱼 必须能指定给谁;
    // 无双向在线邻居 → 子菜单挂一个禁用占位(状态可见,不装死)
    let dual = peers.as_deref().unwrap_or_default();
    let mk_lan_submenu = |label_zh: &str, label_en: &str, prefix: &str| -> Result<Submenu<tauri::Wry>, tauri::Error> {
        let sm = Submenu::with_id(app, format!("sm_{prefix}"), t(label_zh, label_en), lan_ready)?;
        if dual.is_empty() {
            sm.append(&MenuItem::with_id(app, format!("{prefix}{LAN_MENU_NONE}"), t("暂无双向配对的在线邻居", "No mutual peer online"), false, None::<&str>)?)?;
        } else {
            let now = now_ms();
            for n in dual {
                // 冷却标到鸟上(老板令):该邻居串门冷却中 → 名字后带剩余分钟
                let minutes = kf_core::lan::visit_cd_min(now, state.lan_visits.get(n).copied());
                let blocked = prefix == LAN_MENU_VISIT && minutes > 0;
                let title = if blocked {
                    format!("{n} · {} {minutes} {}", t("串门冷却", "cooldown"), t("分", "min"))
                } else { n.clone() };
                sm.append(&MenuItem::with_id(app, format!("{prefix}{n}"), title, !blocked, None::<&str>)?)?;
            }
        }
        Ok(sm)
    };
    let repair = MenuItem::with_id(app, "repair", t("修复屏幕", "Repair Screen"), true, None::<&str>)?;
    let more = Submenu::with_id(app, "more", t("更多互动", "More interactions"), true)?;
    more.append_items(&[&perch, &peck, &repair])?;
    let audition = IconMenuItem::with_id(app, "audition", t("试听鸟鸣", "Preview chirp"), true, pose_icon!("tray", 16), None::<&str>)?;
    let sound = CheckMenuItem::with_id(app, "sound", t("鸟鸣与动作音效", "Chirps and effects"), true, state.ui.sound, None::<&str>)?;
    // 开机自启挪出设置窗到托盘直达(Mac 同款;勾选即所见,refresh_menu 重建读实时状态)
    let autostart = CheckMenuItem::with_id(app, "autostart", t("开机自启", "Launch at Login"), true, auto_now, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", t("设置…", "Settings…"), true, None::<&str>)?;
    // 有新版时渲染器会 invoke set_update_badge → 原子 + refresh_menu 重建,这里读当前态
    let checkupd = MenuItem::with_id(app, "checkupdate",
        if UPDATE_BADGE.load(Ordering::Relaxed) { t("发现新版本", "New Version Available") }
        else { t("检查更新…", "Check for Updates…") }, true, None::<&str>)?;
    let about = IconMenuItem::with_id(app, "about", t("关于 翡", "About Fei"), true, pose_icon!("tray", 16), None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", t("退出 翡", "Quit Fei"), true, None::<&str>)?;

    // 开发测试子菜单(仅 KF_DEV_MENU=1;生产绝不出现)
    let mut dev_extra: Vec<MenuItem<tauri::Wry>> = Vec::new();
    if dev_enabled() {
        for &(id, title) in DEV_ACTIONS {
            dev_extra.push(MenuItem::with_id(app, id, title, true, None::<&str>)?);
        }
    }
    let menu = Menu::new(app)?;
    menu.append_items(&[&call, &fish, &miss, &sing, &feed, &more])?;
    if peers.is_some() {
        let lanvisit = mk_lan_submenu("去邻居家串门", "Visit a Neighbor", LAN_MENU_VISIT)?;
        let lanfish = mk_lan_submenu("给邻居送条鱼", "Send a Fish", LAN_MENU_FISH)?;
        menu.append_items(&[&PredefinedMenuItem::separator(app)?, &lanvisit, &lanfish])?;
    }
    menu.append_items(&[&PredefinedMenuItem::separator(app)?, &show, &sound, &audition, &autostart, &settings])?;
    menu.append_items(&[&PredefinedMenuItem::separator(app)?, &checkupd, &about, &quit])?;
    if !dev_extra.is_empty() {
        let dev = Submenu::with_id(app, "dev", t("测试", "Developer"), true)?;
        for d in &dev_extra { dev.append(d)?; }
        menu.append(&dev)?;
    }

    let mut head: Vec<Box<dyn IsMenuItem<tauri::Wry>>> = Vec::new();
    // Menu creation may wait on the UI thread. Drop each title lock before that call.
    let title = WEATHER_TITLE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(t) = title {
        head.push(Box::new(MenuItem::with_id(app, "weather", t, false, None::<&str>)?));
    }
    let title = GROWTH_TITLE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(t) = title {
        head.push(Box::new(MenuItem::with_id(app, "growth", t, false, None::<&str>)?));
    }
    // 设置没开局域网就不出现任何 LAN 菜单项(老板要求;状态行 + 两动作一起)
    if peers.is_some() {
        let title = LAN_TITLE.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(t) = title {
            head.push(Box::new(MenuItem::with_id(app, "lan", t, false, None::<&str>)?));
        }
    }
    if !head.is_empty() {
        head.push(Box::new(PredefinedMenuItem::separator(app)?));
        let refs: Vec<&dyn IsMenuItem<tauri::Wry>> = head.iter().map(|b| b.as_ref()).collect();
        menu.insert_items(&refs, 0)?;
    }
    Ok(menu)
}

mod river_panel;

fn refresh_menu(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = w.emit("panel-refresh", ());
    }
}

// WebView2 建窗不能同步阻塞消息循环。所有入口共用此调度，从工作线程调用。
fn dispatch_menu(app: &tauri::AppHandle, id: String) {
    let handle = app.clone();
    match id.as_str() {
        "autostart" => {
            use tauri_plugin_autostart::ManagerExt;
            let m = handle.autolaunch();
            let now = m.is_enabled().unwrap_or(false);
            let result = if now { m.disable() } else { m.enable() };
            refresh_login_state(&handle);
            crate::kflog::kflog(&format!("autostart(菜单) → {} ok={}", LOGIN_ENABLED.load(Ordering::Acquire), result.is_ok()));
            refresh_menu(&handle);
        }
        "checkupdate" => {
            // 手动检查:渲染器发请求、弹窗、走更新插件(结果总给反馈)
            let _ = handle.emit_to("main", "check-update", ());
        }
        "settings" => settings_window::open(app),
        "full-menu" => system_menu(handle, std::time::Instant::now(), true),
        "about" => {
            // 关于弹窗(渲染器自绘,Mac NSAlert 同款:文案 + 鸟图 + GitHub 按钮)
            if let Some(w) = handle.get_webview_window("main") {
                let _ = w.emit("show-about", ());
            }
        }
        "quit" => settings_window::request_quit(app),
        "sound" => {
            let on = !prefs::menu_flags().1;
            match apply_setting(&handle, "sound", if on { "true" } else { "false" }) {
                Ok(_) if on => { let _ = handle.emit_to("main", "audition", ()); }
                Err(e) => kflog::kflog(&e),
                _ => {}
            }
        }
        "show" => {
            // 显示 / 隐藏交给脑定;勿扰中忽略(鸟绝不盖全屏)
            if snapshot().dnd {
                crate::kflog::kflog("show: 勿扰中忽略");
            } else {
                tell(Event::Menu(MenuAction::ToggleVisibility));
            }
        }
        "call" => tell(Event::Menu(MenuAction::CallOver)),
        "fish" => tell(Event::Menu(MenuAction::Fish)),
        "miss" => tell(Event::Menu(MenuAction::Miss)),
        "sing" => tell(Event::Menu(MenuAction::Sing)),
        "feed" => tell(Event::Menu(MenuAction::Feed)),
        "perch" => tell(Event::Menu(MenuAction::Perch)),
        "peck" => tell(Event::Menu(MenuAction::Peck)),
        "repair" => {
            // 修复屏幕 = 清裂纹(裂纹窗没建过就没什么可修)
            if let Some(h)=shell() {h.send(Msg::RepairCrack);}
        }
        "audition" => {
            let _ = handle.emit_to("main", "audition", ());
        }
        _ if let Some((kind, target)) = lan_menu_action(&id) => {
            if let Some(n) = target {
                lan_act(&handle, kind, Some(n));
            }
        }
        _ if id.starts_with("dev:") => dev_trigger(&handle, &id[4..]),
        _ => {}
    }
}

/// 首启引导:Win11 默认把新托盘图标收进 ^ 溢出区,唯一受支持路径是用户在设置里点一次开关
/// → 弹一次自绘引导直达任务栏设置页(一生只弹一次,标记落 settings.json)。
#[cfg(windows)]
fn tray_pin_guidance(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));   // 等托盘就绪、前端加载完成
        // 先发事件后落标记(时序修复):若先写标记,慢机上前端未加载完、事件丢失,引导永久消失
        if let Some(w) = app.get_webview_window("main") {
            use tauri::Emitter;
            let _ = w.emit("tray-guide", ());
        }
        prefs::legacy_set("tray_tip_done_any", "1");
    });
}
#[cfg(not(windows))]
fn tray_pin_guidance(_app: tauri::AppHandle) {}

// ───────── 看门狗(15 秒;macOS 版同款自愈哲学:假设自己会坏)─────────

/// 窗口物理尺寸对账:登录早期系统缩放常在自启应用启动后才生效(如 100% → 150%),
/// 窗口物理尺寸停在开机小值而页面已按新缩放渲染 → 160 点的贴图溢出小窗被裁("重启后只剩头部")。
/// 物理 outerSize ≠ 160×缩放(±2px)即重设为 160 逻辑。
fn assert_window_size(app: &tauri::AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let (Ok(sc), Ok(o)) = (w.scale_factor(), w.outer_size()) else { return };
    if sc.is_finite() && sc > 0.0 && ((o.width as f64 - 160.0 * sc).abs() > 2.0 || (o.height as f64 - 160.0 * sc).abs() > 2.0) {
        if w.set_size(tauri::LogicalSize::new(160.0, 160.0)).is_ok() {
            crate::kflog::kflog(&format!("size: 自愈 {}x{}@{sc} → 160 逻辑", o.width, o.height));
        }
    }
}

fn spawn_watchdog(app: tauri::AppHandle) {
    // 开机头几秒主动对账几次(登录缩放晚生效);之后由下面的周期巡检兜底(跨 DPI 拖拽 / 显示器热插)
    {
        let app = app.clone();
        std::thread::spawn(move || {
            for t in [1500u64, 2500, 4000, 7000] {
                std::thread::sleep(std::time::Duration::from_millis(t));
                assert_window_size(&app);
            }
        });
    }
    std::thread::spawn(move || {
        let boot = std::time::Instant::now();
        let mut stall_since: Option<i64> = None;
        let mut last_heal = 0i64;
        let mut last_stuck_log = 0i64;
        let mut idle_panel = river_panel::IdlePanel::default();
        let mut last_reload = 0i64;
        let mut last_sweep = 0i64;
        let mut alive_since: Option<i64> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(15));
            perf_sample();
            shell::stage::maintain(&app);
            idle_panel.sweep(&app,boot.elapsed().as_millis() as u64);
            settings_window::sweep(&app);
            if boot.elapsed().as_secs() % 60 < 15 { refresh_login_state(&app); }
            let now = now_ms();
            let s = snapshot();
            // 1) 壳线程卡死:该跑却不跑(最近一拍超过 5 秒)→ 熔断复位
            let should_run = s.visible && !s.sleeping && !s.dnd;
            if should_run && now.saturating_sub(s.ticked_at_ms) < 1000 {
                settings_window::prepare_once(&app, boot.elapsed());
            }
            if should_run && now.saturating_sub(s.ticked_at_ms) > 5000 {
                if now - last_stuck_log > 60_000 {
                    crate::kflog::kflog(&format!("rust-watchdog: 壳线程 {} 毫秒没跑一拍,熔断复位", now - s.ticked_at_ms));
                    last_stuck_log = now;
                }
                tell(Event::ForceIdle);
            }
            // 2) 行为卡住:鸟显示着、醒着、不在勿扰里,脑却没有任何待办
            if s.stalled {
                let since = *stall_since.get_or_insert(now);
                if now - since > 60_000 {
                    crate::kflog::kflog("rust-watchdog: 思考心跳丢失 >60s,熔断复位");
                    stall_since = None;
                    tell(Event::ForceIdle);
                }
            } else {
                stall_since = None;
            }
            // 3) 卡隐身自愈:状态认为可见、窗口实际隐藏(显示竞速失败等)→ 立即显示。
            //    睡眠 / 勿扰 / 移动途中(掉出、飞出屏幕是演出)不碰
            if s.visible && !s.sleeping && !s.dnd && !s.moving {
                if let Some(w) = app.get_webview_window("main") {
                    if let Ok(false) = w.is_visible() {
                        crate::kflog::kflog("rust-watchdog: 卡隐身(状态可见 / 窗口隐藏),自愈显示");
                        let live = snapshot();
                        if live.visible && !live.dnd && !live.sleeping && !live.moving {
                            windows::show_bird(&w);
                        }
                    }
                }
            }
            // 4) 窗口尺寸对账(开机缩放晚生效 / 跨 DPI 拖拽 / 显示器热插)
            assert_window_size(&app);
            // 5) 出屏自愈:窗口原点跑到所有显示器之外 → 拉回光标所在屏安全位(60 秒冷却;
            //    移动中不找回——中途拽回 = 鸟闪现乱跳)
            if s.visible && !s.dnd && !s.moving && now - last_heal > 60_000 {
                if let Some(w) = app.get_webview_window("main") {
                    if let (Ok(p), Ok(mons)) = (w.outer_position(), app.available_monitors()) {
                        let inside = mons.iter().any(|m|
                            p.x >= m.position().x - 40 && p.x <= m.position().x + m.size().width as i32 + 40 &&
                            p.y >= m.position().y - 40 && p.y <= m.position().y + m.size().height as i32 + 40);
                        if !inside {
                            crate::kflog::kflog(&format!("rust-watchdog: 主窗出屏({},{}) → 找回", p.x, p.y));
                            last_heal = now;
                            let _ = windows::recall_show(&w);
                            tell(Event::ScreenChanged);
                        }
                    }
                }
            }
            // 6) 主窗渲染器死活:它每 30 秒报一次心跳。丢过 120 秒 → 重载页面(蛋壳重启,好过整只鸟卡在最后一帧)。
            //    只在"它该活着"的时候判(显示着、醒着、不在勿扰里),并且连续该活 60 秒之后才判:隐藏期间 WebView2
            //    会把定时器节流到近乎停,刚回来那一刻心跳必然是旧的,不能拿它定罪。
            //    另外要至少收到过一次心跳、程序跑过 3 分钟(启动期页面没起来是另一回事,重载救不了);10 分钟冷却
            if s.visible && !s.sleeping && !s.dnd {
                let since = *alive_since.get_or_insert(now);
                let hb = LAST_HB.load(Ordering::Relaxed);
                if now - since > 60_000
                    && boot.elapsed().as_secs() > 180
                    && hb > 0
                    && now.saturating_sub(hb) > 120_000
                    && now.saturating_sub(last_reload) > 600_000
                {
                    crate::kflog::kflog(&format!("rust-watchdog: 主窗心跳丢失 {} 秒,重载主窗页面自愈", (now - hb) / 1000));
                    LAST_HB.store(now, Ordering::Relaxed);
                    last_reload = now;
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.eval("location.reload()");
                    }
                }
            } else {
                alive_since = None;
            }
            // 7) 泄漏窗:本程序只有 main / poop / crack / settings / update / panel 六个窗口,多出来的是建窗竞速的残渣,关掉(5 分钟一次)
            if now.saturating_sub(last_sweep) > 300_000 {
                last_sweep = now;
                let legal = ["main", "poop", "crack", "settings", "update", "panel"];
                let strays: Vec<String> = app.webview_windows().keys().filter(|l| !legal.contains(&l.as_str())).cloned().collect();
                if !strays.is_empty() {
                    crate::kflog::kflog(&format!("rust-watchdog: 关掉泄漏窗 {strays:?}"));
                    for l in &strays {
                        if let Some(w) = app.get_webview_window(l) {
                            let _ = w.close();
                        }
                    }
                }
            }
            assert_z(&app);
        }
    });
}

/// 周期的静默更新检查(以前在主窗的 JS 里;页面被隐藏节流后会晚,放 Rust 定时)。
/// 检查与安装仍由渲染器做(更新插件在那一侧),这里只按时叫它。
fn spawn_update_checks(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(30));
        let _ = app.emit_to("main", "check-update-silent", ());
        loop {
            std::thread::sleep(std::time::Duration::from_secs(24 * 3600));
            let _ = app.emit_to("main", "check-update-silent", ());
        }
    });
}

fn finish_quit(app: &tauri::AppHandle) {
    if let Some(h)=shell(){h.stop();}
    prefs::flush();
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())   // v1.6.0 应用内自动更新
        .plugin(tauri_plugin_process::init())                    // 更新完 relaunch
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .invoke_handler(tauri::generate_handler![
            settings_window::settings_ready, settings_window::settings_hide, settings_window::settings_quit_result,
            open_url, settings_get, settings_set, renderer_state, sprite_tap, visitor_landed, update_check,
            river_panel::panel_state, river_panel::panel_action, river_panel::panel_rendered,
            prefs::migrate_local_storage, lan_config, lan_peers, set_update_badge, diag_cmd, diag_append])
        // 跨不同 DPI 的显示器:窗口物理尺寸不会自动跟着变,重设为 160 逻辑
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::ScaleFactorChanged { .. } = e {
                if w.label() == "main" {
                    let _ = w.set_size(tauri::LogicalSize::new(160.0, 160.0));
                }
            }
        })
        .setup(|app| {
            // 子舞台页报"我在听了":握手放行;握手早已走完才报来的,原点与主题补发(必须早于任何建窗请求注册)
            let stage_app = app.handle().clone();
            app.listen("stage-heartbeat", |event| {
                match event.payload().trim_matches('"') {
                    label @ ("poop" | "crack") => shell::stage::heartbeat(label),
                    _ => {}
                }
            });
            app.listen("child-ready", move |event| {
                let label = event.payload().trim_matches('"').to_string();
                shell::stage::child_ready(&stage_app, &label);
                if label == "poop" { river_panel::stage_online(); }
            });
            // 主窗渲染器每 30 秒报一次心跳:看门狗据此判断它死没死(页面的看门狗随 behavior.ts 删了,这条挪到这)
            app.listen("hb", |_| {
                LAST_HB.store(now_ms(), Ordering::Relaxed);
            });
            // 前端 log 事件 → 终端 + 滚动日志文件(可观测性:排障不再依赖终端)
            app.listen("log", |event| {
                let line = event.payload().trim_matches('"').to_string();
                println!("[webview] {}", line);
                kflog::kflog(&line);
            });

            // 出生定位:窗口创建即放右下角 + 脚踩任务栏(系统默认把新窗放屏幕正中,
            // 不先挪开会先闪在中间;之后壳会按记住的位置再放一次)
            if let Some(w) = app.get_webview_window("main") {
                if windows::recall_show(&w).is_some() {
                    crate::kflog::kflog("start: 窗口出生定位右下角(Rust)");
                }
            }
            // 壳线程:脑 + 执行器。此后行为判断只在那里。
            let shell_handle = shell::win::start(app.handle().clone());
            let _ = SHELL.set(shell_handle.clone());
            crate::system::setup_power(app.handle().clone());   // 睡眠 / 锁屏 / 勿扰 / 放音 / 会话 → 报给壳
            shell::weathersvc::spawn(app.handle().clone(), shell_handle);

            // 由托盘事件显示绘制面板；只在面板故障或鼠标中键时调用系统菜单。

            // 首启托盘常显引导:一生只弹一次(每版本弹 = 老板实测烦人)
            if prefs::settings_snapshot().is_ok_and(|(_,root)| root.get("tray_tip_done").is_none() && root.get("tray_tip_done_any").is_none()) {
                prefs::legacy_set("tray_tip_done_any", "1");
                tray_pin_guidance(app.handle().clone());
            }
            // 局域网:配置在 Rust,开机若开 → 自启服务 + 推托盘状态
            {
                let (c, ()) = update_lan_cfg(|c| {
                    if c.on && c.name.is_empty() { c.name = lan::Lan::lan_codename_stub(); }
                }).unwrap_or_else(|e| {
                    kflog::kflog(&format!("lan: startup settings unavailable {:?}", e.kind()));
                    (LanCfg::default(), ())
                });
                if c.on {
                    let theme = prefs::load().ui.theme;
                    if let Err(e) = lan::lan_start(app.handle().clone(), c.name.clone(), theme) {
                        crate::kflog::kflog(&format!("lan: 自启失败({e})"));
                    }
                }
                crate::kflog::kflog(&format!("lan: 启动配置 on={}", c.on));
            }
            sync_lan_tray(app.handle());
            // 开机自启默认开(v1.7.4 老板令):首启无痕 → 开启一次 + 落标记;此后用户说了算
            {
                use tauri_plugin_autostart::ManagerExt;
                let m = app.autolaunch();
                if prefs::settings_snapshot().is_ok_and(|(_,root)| root.get("autostart_init").is_none()) &&
                    prefs::try_update(|_,root| shell::prefs::legacy_set(root,"autostart_init","1")).is_ok() {
                    if !m.is_enabled().unwrap_or(false) {
                        let _ = m.enable();
                        crate::kflog::kflog("autostart: 首启默认开启");
                    }
                }
            }
            refresh_login_state(app.handle());
            let _ = TrayIconBuilder::with_id("main")
                .icon(pose_icon!("tray", 64).or_else(|| app.default_window_icon().cloned()).unwrap_or_else(|| {
                            crate::kflog::kflog("tray: 配置缺图标,用 1px 兜底");
                            tauri::image::Image::new_owned(vec![0, 0, 0, 0], 1, 1)
                        }))
                .tooltip(if ui_lang_zh() { "翡 · 桌面翠鸟" } else { "Fei · Kingfisher" })
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    use tauri::tray::{TrayIconEvent, MouseButton, MouseButtonState};
                    if let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, position, .. } = event {
                        let start = std::time::Instant::now();
                        let a = tray.app_handle().clone();
                        std::thread::spawn(move || {
                            if button == MouseButton::Middle {
                                system_menu(a, start, true);
                            } else if let Err(reason) = river_panel::open(&a, position.x, position.y, start) {
                                system_menu(a, start, false);
                                if matches!(reason.as_str(), "memory pressure" | "panel unavailable" | "panel busy") {
                                    kflog::kflog(&format!("panel: shortcut reason={reason}"));
                                }
                            }
                        });
                    }
                })
                .on_menu_event(|app, event| {
                    let id = event.id.as_ref().to_string();
                    let a = app.clone();
                    std::thread::spawn(move || dispatch_menu(&a, id));
                })
                .build(app);
            let _ = quick_menu(app.handle(), prefs::menu_flags());
            river_panel::prewarm(app.handle().clone());
            spawn_watchdog(app.handle().clone());
            spawn_update_checks(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 页面网络栈取回的报文与这里自己取回的走同一个解析:tag 在就有,比较只问 kf-core
    #[test]
    fn release_json_yields_the_tag_and_lets_kf_core_compare() {
        let r = from_release_json(r#"{"tag_name":"v1.8.0","name":"x"}"#, "1.7.29");
        assert_eq!(r, UpdateCheck { latest: Some("v1.8.0".into()), current: "1.7.29".into(), has_new: true });
        // 本地比线上新:不提示(比较的边界在 kf-core 测过)
        let r = from_release_json(r#"{"tag_name":"v1.7.28"}"#, "1.7.29");
        assert_eq!((r.latest.as_deref(), r.has_new), (Some("v1.7.28"), false));
    }

    /// 拿不到 tag_name(限流 / 异常响应 / 坏 JSON)= 当没有新版,不弹"发现新版本 undefined"
    #[test]
    fn release_json_without_a_tag_means_no_new_version() {
        for text in [r#"{"message":"API rate limit exceeded"}"#, "{}", "not json", ""] {
            let r = from_release_json(text, "1.7.29");
            assert_eq!((r.latest, r.has_new), (None, false), "{text}");
            assert_eq!(r.current, "1.7.29");
        }
    }

    /// 建菜单与分发认的是同一张表:按 build_menu 的拼法(`前缀 + 邻居名`)造出来的子菜单项 id,
    /// 必须能原样翻回(动作, 点名的邻居)。以前送鱼的前缀建菜单写 "lanfish"、分发认 "lanfish:",
    /// 点名送鱼落进兜底分支,没反应
    #[test]
    fn lan_submenu_ids_round_trip_into_the_named_target() {
        for (prefix, kind) in LAN_MENU_ACTIONS {
            for name in ["翠鸟-A001", "none-but-real", "翠鸟:带冒号"] {
                let id = format!("{prefix}{name}");
                assert_eq!(lan_menu_action(&id), Some((kind, Some(name))), "{id}");
            }
            // 没有双向配对的在线邻居:占位项翻出来没有目标,分发就不会去发
            assert_eq!(lan_menu_action(&format!("{prefix}{LAN_MENU_NONE}")), Some((kind, None)));
            // 子菜单本身、别的菜单项:不归它们管
            assert_eq!(lan_menu_action(&format!("sm_{prefix}")), None);
        }
        assert_eq!(lan_menu_action("lanvisit:翠鸟-A001"), Some(("visit", Some("翠鸟-A001"))));
        assert_eq!(lan_menu_action("lanfish:翠鸟-B002"), Some(("fish", Some("翠鸟-B002"))));
        assert_eq!(lan_menu_action("lanfish"), None, "漏了冒号的旧写法谁也不认(那正是出事的那个)");
        assert_eq!(lan_menu_action("call"), None);
    }
}
