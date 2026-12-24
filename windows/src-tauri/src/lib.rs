// Phase 1:透明置顶窗 + 托盘(显示/退出)+ 整体点击穿透
// 对应 macOS 版:PetWindowController(透明窗)+ AppDelegate(菜单栏)

mod windows;
mod system;
mod kflog;
pub mod lan;

/// 勿扰状态(全屏应用期间):Rust 侧逃生口(找回/显示)也要尊重——鸟绝不盖全屏
pub static DND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

use tauri::{
    tray::TrayIconBuilder,
    Emitter, Listener, Manager,
};

#[tauri::command]
fn front_perch_cmd(bird_w: f64) -> Option<(f64, f64, isize)> {
    crate::windows::front_perch(bird_w)
}

#[tauri::command]
fn cursor_pos_cmd() -> Option<(f64, f64)> {
    crate::windows::cursor_pos()
}

#[tauri::command]
fn window_at_point_cmd(x: f64, y: f64) -> Option<isize> {
    crate::windows::window_at_point(x, y)
}

#[tauri::command]
fn window_rect_cmd(hwnd_val: isize) -> Option<(f64, f64, f64, f64)> {
    crate::windows::window_rect(hwnd_val)
}

#[tauri::command]
fn surfaces_below_cmd(x: f64) -> Vec<(f64, f64, f64, isize)> {
    crate::windows::surfaces_below(x)
}

#[tauri::command]
fn work_area_cmd(app: tauri::AppHandle) -> Option<(i32, i32, i32, i32)> {
    let w = app.get_webview_window("main")?;
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        return crate::windows::work_area(h.0 as isize);
    }
    #[cfg(not(windows))]
    let _ = w;   // 非 Windows 无工作区查询(前端有兜底)
    None
}

#[tauri::command]
fn stage_visibility(app: tauri::AppHandle, label: String, show: bool) {
    // 舞台窗(poop/crack)隐藏/显示:睡眠时隐藏 → WebView2 停合成/挂起(省电)。
    // 显示必须走 tauri 的 show()(wry 会恢复 WebView2 控制器可见性 = 恢复渲染);
    // 之前只做原生 SetWindowPos(SWP_SHOWWINDOW)——窗口亮了但 wry 还认为它隐藏,
    // 控制器不恢复 → 页面不渲染(能看到窗口投影、内容全无的根因)。
    // show() 会激活抢一次焦点,随后用 NOACTIVATE+TOPMOST 补位(不二次抢)。
    if let Some(w) = app.get_webview_window(&label) {
        if show {
            let _ = w.show();
            crate::windows::show_no_activate(&w);
            assert_z_cmd(app.clone());   // 置顶后立即收敛:poop(树枝)> main > crack
        } else {
            let _ = w.hide();
        }
    }
}

/// 三窗层级链:鸟(main)最上 → 树枝/阴影/屎舞台(poop)居中 → 裂纹(crack)最下。
/// Windows 置顶段内"谁刚置顶谁在上",任何一次 TOPMOST 断言都会打乱链,
/// 所以显示舞台/找回后统一重排(用户要求:裂纹不得盖住树枝和鸟)。
/// 显示主窗但不激活(不抢用户前台焦点)。Windows 走 SetWindowPos(NOACTIVATE),
/// 其他平台退化为普通 show。
#[tauri::command]
fn show_no_activate(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        crate::windows::show_no_activate(&w);
    }
}

/// 诊断(主链路,Rust 一手包办,不依赖前端):Win32 实测写报告 + 记事本打开。
/// 前端随后可用 diag_append 追加 webview 侧数据(追加不重开)。
///
/// v1.7.28 修复「关于窗诊断按钮点不动」:诊断从托盘菜单挪进关于窗(1bb4dd5)时迁移断链
/// ——本函数从未暴露成 command,按钮只触发前端收集,主报告/记事本从未执行
/// (与 set_lan_menu 在 v1.7.5 重构丢失同款事故:迁移只搬了 UI 没搬调用)。
fn diag_run(app: &tauri::AppHandle) {
    let mut rpt = String::new();
    rpt.push_str("=== KingfisherPet 坐标诊断 ===\n");
    rpt.push_str(&format!("version: {}\n", app.package_info().version));
    rpt.push_str(&format!("kf-core: {}\n", kf_core::VERSION));   // 核心版本:两端共用的逻辑是哪一版   // 版本戳:报告先对版本(两侧分支同款改动,合并留一)
    rpt.push_str(&format!("dpi_awareness(0=unaware/1=system/2=per-monitor): {}\n",
        crate::windows::dpi_awareness()));
    rpt.push_str("monitors[rcMonitor l,t,r,b | rcWork l,t,r,b | dpi](物理):\n");
    for (i, m) in crate::windows::diag_monitors().iter().enumerate() {
        rpt.push_str(&format!("  #{} monitor({},{},{},{}) work({},{},{},{}) dpi={}\n",
            i, m.0, m.1, m.2, m.3, m.4, m.5, m.6, m.7, m.8));
    }
    if let Some(w) = app.get_webview_window("main") {
        if let Some(r) = crate::windows::diag_main_window(&w) {
            rpt.push_str(&format!("main GetWindowRect(l,t,r,b)={} {} {} {} dpi={}\n", r.0, r.1, r.2, r.3, r.4));
        }
        #[cfg(windows)]
        if let Ok(h) = w.hwnd() {
            rpt.push_str(&format!("work_area_cmd(main): {:?}\n", crate::windows::work_area(h.0 as isize)));
        }
        rpt.push_str(&format!("main is_visible: {:?}\n", w.is_visible()));
    }
    if let Some(c) = crate::windows::cursor_pos() {
        rpt.push_str(&format!("cursor(物理): {},{}\n", c.0, c.1));
    }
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

/// JS 动画守护:死亡下坠等"故意出屏"的动画期间,出屏看门狗不找回(否则动画
/// 中途被拽回,与随后的 hide 竞速 = 鸟闪现/消失乱跳)。4s 覆盖 0.85s 下坠绰绰有余。
/// 动画守护到期时刻(共享原子:anim_guard 在 IPC 线程设置,看门狗线程读取
/// —— 之前用 thread_local 跨线程不可见,守护从未生效,下坠动画仍被拽回)
static ANIM_GUARD_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[tauri::command]
fn anim_guard() {
    use std::sync::atomic::Ordering;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs()).unwrap_or(0);
    ANIM_GUARD_UNTIL.store(now + 4, Ordering::Relaxed);
}

/// 出屏看门狗是否应跳过(动画守护期内)
pub fn anim_guard_active() -> bool {
    use std::sync::atomic::Ordering;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs()).unwrap_or(0);
    ANIM_GUARD_UNTIL.load(Ordering::Relaxed) > now
}

/// z 序断言:收敛到 poop(树枝/阴影/屎/特效) > main(鸟) > crack(裂纹)。
/// ⚠️ SetWindowPos(TOPMOST) 每次把窗口提到置顶带【最顶】——调用顺序必须反过来:
/// 先提 crack、再提 main、最后提 poop。之前 main→poop→crack,收敛后 crack 反而
/// 最顶(第二次啄的裂纹盖住鸟——用户报告)。看门狗周期调用。
#[tauri::command]
fn assert_z_cmd(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("crack") {
        crate::windows::raise_no_show(&w);
    }
    if let Some(w) = app.get_webview_window("main") {
        crate::windows::raise_no_show(&w);
    }
    if let Some(w) = app.get_webview_window("poop") {
        crate::windows::raise_no_show(&w);
    }
}

/// 诊断入口(关于窗「诊断信息」按钮 → 主窗 menu 事件路由到这):主报告+记事本;
/// 前端随后 diag_append 追加 webview 视角(顺序=先 cmd 后 append,追加不重开记事本)
#[tauri::command]
fn diag_cmd(app: tauri::AppHandle) { diag_run(&app); }

/// 前端诊断数据追加(不重开记事本;主报告由 diag_run 保证落地)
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

/// 界面语言:系统首选语言 zh 开头 → 中文,否则英文。
/// 用 reg.exe 查注册表(纯 std + CommandExt,不依赖 windows crate feature——
/// Win32_Globalization 在 CI 上 feature 门控行为不稳,E0433)。
/// 结果缓存(spawn reg.exe 有成本,build_menu 每次重建都问一遍;系统语言运行期不会变)。
fn is_zh() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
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

// UI 状态:托盘勾选/语言的数据源(前端启动时 ui-state 同步,菜单切换时更新)
// theme/lang 用 String:Box::leak 方案每次切语言/主题泄漏一小块,没有收益
struct UiState {
    theme: String,
    activity: f64,
    speed: f64,
    sound: bool,
    lang: String,   // system / zh / en
}
static UI: std::sync::Mutex<UiState> = std::sync::Mutex::new(UiState {
    theme: String::new(), activity: 0.5, speed: 1.0, sound: true, lang: String::new(),
});
/// 启动即填默认值(const fn 不便时用 once 兜底):theme/lang 与原 'static 字面量默认一致
static UI_DEFAULTS_INIT: std::sync::Once = std::sync::Once::new();
fn ui_defaults_init() {
    UI_DEFAULTS_INIT.call_once(|| {
        let mut ui = UI.lock().unwrap_or_else(|e| e.into_inner());
        if ui.theme.is_empty() { ui.theme = "flat".into(); }
        if ui.lang.is_empty() { ui.lang = "system".into(); }
    });
}

/// 菜单"检查更新"是否有新版标注(自动检查静默发现新版 → 只标菜单,点击才弹详情)
static UPDATE_BADGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn set_update_badge(app: tauri::AppHandle, on: bool) {
    UPDATE_BADGE.store(on, std::sync::atomic::Ordering::Relaxed);
    refresh_menu(&app);   // 重建菜单让标注生效(自带 250ms 防抖)
}

/// 天气状态行(v1.5.0):前端天气服务 invoke 推标题(None=隐藏)。菜单里是禁用展示项
/// (状态可见纪律:当前档/预警降级都在这行,不弹窗)。
static WEATHER_TITLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 成长状态行(v1.5.x):前端 growth 服务 invoke 推标题(None=未推,隐藏)。
static GROWTH_TITLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static LAN_TITLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static LAN_MENU_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAN_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAN_VISIT_CD: std::sync::Mutex<Option<std::collections::HashMap<String, u64>>> = std::sync::Mutex::new(None);

/// LAN 配置唯一权威(v1.7.5 老板实锤:localStorage 随设置窗关闭丢失,勾不保)。
/// on/name/allowed/denied 全存 Rust prefs;开关即启停服务(前端不再自存状态)。
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
struct LanCfg {
    on: bool, name: String, allowed: Vec<String>, denied: Vec<String>,
    /// 对方端已把我加入 allowed(PAIR 消息同步;双向配对判定=allowed+inbound 同时命中)
    #[serde(default)]
    inbound: Vec<String>,
    /// 本机身份令牌(随机 16 hex,首载生成;所有出站消息携带——假冒代号没有它即被丢弃)
    #[serde(default)]
    my_token: String,
    /// 邻居名 → 对方机器令牌(PAIR 首次交换落账,first-wins 防抢注)
    #[serde(default)]
    tokens: std::collections::HashMap<String, String>,
}

pub(crate) fn lan_cfg_load() -> LanCfg {
    let mut c = prefs_get("lan_cfg").and_then(|v| serde_json::from_str::<LanCfg>(&v).ok()).unwrap_or_default();
    if c.my_token.is_empty() {
        // 机器令牌首载生成(std-only 熵:纳秒×pid 混沌;威胁模型=挡随机冒名,非密码学)
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64).unwrap_or(0x9e3779b9);
        let p = std::process::id() as u64;
        let mut h: u64 = 0xcbf29ce484222325;
        for b in format!("{n}-{p}-{n}").bytes() { h = (h ^ b as u64).wrapping_mul(0x100000001b3); }
        c.my_token = format!("{h:016x}");
        lan_cfg_save(&c);
    }
    c
}

/// 令牌落账(first-wins):已存且不同=false(疑似假冒,调用方丢弃);未存/一致=true
pub(crate) fn lan_token_remember(name: &str, token: &str) -> bool {
    if token.is_empty() { return false; }
    let mut c = lan_cfg_load();
    match c.tokens.get(name) {
        Some(t) if t != token => false,
        Some(_) => true,
        None => {
            c.tokens.insert(name.to_string(), token.to_string());
            lan_cfg_save(&c);
            true
        }
    }
}

/// 对外暴露给 lan.rs:取已存令牌(校验动作用)
pub(crate) fn lan_token_of(name: &str) -> Option<String> {
    lan_cfg_load().tokens.get(name).cloned()
}
fn lan_cfg_save(c: &LanCfg) { prefs_set("lan_cfg", &serde_json::to_string(c).unwrap_or_default()); }

/// lan.rs 回调:PAIR/UNPAIR 到达 → 更新 inbound 持久化(名单管理/双向判定共用)
pub(crate) fn lan_pair_update(name: &str, paired: bool) {
    let mut c = lan_cfg_load();
    if paired {
        if !c.inbound.contains(&name.to_string()) { c.inbound.push(name.to_string()); }
    } else {
        c.inbound.retain(|n| n != name);
    }
    lan_cfg_save(&c);
}

/// lan.rs 回调:本端是否已允许该邻居(HELLO 握手后自动回发 PAIR 用)
pub(crate) fn lan_allowed(name: &str) -> bool {
    lan_cfg_load().allowed.iter().any(|n| n == name)
}

#[tauri::command]
fn lan_config(app: tauri::AppHandle, on: Option<bool>, allow: Option<String>, deny: Option<String>,
              unallow: Option<String>, undeny: Option<String>) -> LanCfg {
    let mut c = lan_cfg_load();
    let mut menu_dirty = false;
    if let Some(v) = on { if c.on != v { c.on = v; menu_dirty = true; } }
    if let Some(n) = allow {
        if !c.allowed.contains(&n) { c.allowed.push(n.clone()); }
        c.denied.retain(|x| x != &n);   // 允许即解除拒绝
        crate::lan::lan_notify_pair(&n, true, &app);   // 通知对端「我允许了你」(双向配对同步)
    }
    if let Some(n) = deny {
        if !c.denied.contains(&n) { c.denied.push(n.clone()); }
        c.allowed.retain(|x| x != &n);
        crate::lan::lan_notify_pair(&n, false, &app);
    }
    if let Some(n) = unallow {   // 名单管理:移除允许(对端失去"我允许了你"状态)
        c.allowed.retain(|x| x != &n);
        crate::lan::lan_notify_pair(&n, false, &app);
    }
    if let Some(n) = undeny { c.denied.retain(|x| x != &n); }
    lan_cfg_save(&c);
    // 开关即启停(name 首次自动生成;theme 取当前 UI)。启动失败必须留痕
    // (此前 `let _ =` 吞错,假启动无任何现象——评审 R3 配套)
    if menu_dirty {
        if c.on {
            if c.name.is_empty() { c.name = crate::lan::Lan::lanCodename_stub(); lan_cfg_save(&c); }
            let theme = UI.lock().unwrap_or_else(|e| e.into_inner()).theme.clone();
            if let Err(e) = crate::lan::lan_start(app.clone(), c.name.clone(), theme) {
                crate::kflog::kflog(&format!("lan: 开启失败({e})"));
            }
            crate::kflog::kflog(&format!("lan: 开启 {}", c.name));
        } else {
            let _ = crate::lan::lan_stop();
        }
    }
    c
}

/// on=设置开关(关=LAN 菜单全隐藏);ready=有已配对在线邻居(无=串门/送鱼置灰,老板要求)/// on=设置开关(关=LAN 菜单全隐藏);ready=有已配对在线邻居(无=串门/送鱼置灰,老板要求)
#[tauri::command]
fn set_lan_menu(app: tauri::AppHandle, on: Option<bool>, ready: Option<bool>, cds: Option<String>) {
    LAN_MENU_ON.store(on.unwrap_or(false), std::sync::atomic::Ordering::Relaxed);
    LAN_READY.store(ready.unwrap_or(false), std::sync::atomic::Ordering::Relaxed);
    // 串门冷却表 {邻居名: 剩余分钟}(前端 localStorage 是权威,Rust 只做菜单标注展示)
    if let Some(json) = cds {
        let m: std::collections::HashMap<String, u64> = serde_json::from_str(&json).unwrap_or_default();
        *LAN_VISIT_CD.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
    }
    refresh_menu(&app);
}

#[tauri::command]
fn set_lan_status(app: tauri::AppHandle, title: Option<String>) {
    *LAN_TITLE.lock().unwrap_or_else(|e| e.into_inner()) = title;
    refresh_menu(&app);
}

/// 勿扰电平查询(评审 W8:dnd 事件仅边沿触发,session-change reload 后前端模块态
/// 复位而窗口实际隐藏 → 看门狗「卡隐身自愈」会把鸟强显在全屏应用上)
#[tauri::command]
fn get_dnd_state() -> bool {
    DND.load(std::sync::atomic::Ordering::Relaxed)
}

#[tauri::command]
fn set_growth_status(app: tauri::AppHandle, title: Option<String>) {
    *GROWTH_TITLE.lock().unwrap_or_else(|e| e.into_inner()) = title;
    refresh_menu(&app);
}

#[tauri::command]
fn set_weather_status(app: tauri::AppHandle, title: Option<String>) {
    *WEATHER_TITLE.lock().unwrap_or_else(|e| e.into_inner()) = title;
    refresh_menu(&app);
}

/// 性能采样(v1.5.0 C 性能背书,看门狗 30s 节拍):差分 CPU% + 工作集 RSS 一行入 kflog。
/// CPU% = Δ(内核+用户时间)/Δ墙钟(与 macOS ps %cpu 同口径,多核可 >100)。
/// 首拍只记基线不出日志(没有差分)。macOS 侧对应 WatchdogService 的 WATCHDOG 行。
#[cfg(windows)]
fn perf_sample() {
    use std::sync::atomic::{AtomicU64, Ordering};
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
        let wall_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let prev_cpu = LAST_CPU_100NS.swap(cpu_100ns, Ordering::Relaxed);
        let prev_wall = LAST_WALL_MS.swap(wall_ms, Ordering::Relaxed);
        let mut rss_mb = 0.0f64;
        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc,
                                std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32).is_ok() {
            rss_mb = pmc.WorkingSetSize as f64 / 1048576.0;
        }
        if prev_cpu == 0 || wall_ms <= prev_wall { return; }   // 首拍:只记基线
        let d_cpu_ms = (cpu_100ns - prev_cpu) as f64 / 10_000.0;
        let d_wall_ms = (wall_ms - prev_wall) as f64;
        let cpu_pct = d_cpu_ms / d_wall_ms * 100.0;
        crate::kflog::kflog(&format!("PERF cpu={:.1}% rss={:.0}MB", cpu_pct, rss_mb));
    }
}
#[cfg(not(windows))]
fn perf_sample() {}   // mac dev:真数据走原生 WatchdogService(ps 采样),这里不重复

/// 持久化小设置(Rust 侧目前只存语言;前端数值走 localStorage)
fn prefs_file() -> std::path::PathBuf {
    let dir = std::env::var("APPDATA")
        .map(|d| std::path::PathBuf::from(d))
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("KingfisherPet");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("settings.json")
}
fn prefs_get(key: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(prefs_file()).unwrap_or_default()).ok()?;
    v.get(key)?.as_str().map(|s| s.to_string())
}
fn prefs_set(key: &str, val: &str) {
    let mut v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(prefs_file()).unwrap_or_default())
        .unwrap_or_else(|_| serde_json::json!({}));
    v[key] = serde_json::json!(val);
    let _ = std::fs::write(prefs_file(), serde_json::to_string(&v).unwrap_or_default());
}

/// 首启引导:Win11 默认把新托盘图标收进 ^ 溢出区,微软没有提供安装器可用的
/// "指定图标常显"API(IconStreams 二进制未文档化且要重启 explorer;EnableAutoTray
/// 是全局开关,不越权替用户改),唯一受支持路径是用户在设置里点一次开关
/// → 弹一次 YESNO 引导直达任务栏设置页。
#[cfg(windows)]
fn tray_pin_guidance(app: tauri::AppHandle) {
    use tauri::Manager;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));   // 等托盘就绪、前端加载完成
        // 先 emit 后落标记(时序修复):若先写标记,慢机上前端未加载完、事件丢失,引导永久消失
        if let Some(w) = app.get_webview_window("main") {
            use tauri::Emitter;
            let _ = w.emit("tray-guide", ());
        }
        prefs_set("tray_tip_done_any", "1");
    });
}#[cfg(not(windows))]
fn tray_pin_guidance(_app: tauri::AppHandle) {}

fn ui_lang_zh() -> bool {
    let l = UI.lock().unwrap_or_else(|e| e.into_inner()).lang.clone();
    match l.as_str() {
        "zh" => true,
        "en" => false,
        _ => is_zh(),
    }
}

type MenuResult = tauri::Result<tauri::menu::Menu<tauri::Wry>>;

/// 构建托盘菜单(Mac 同构:动作平铺 + 设置子菜单带勾选)。
fn build_menu(app: &tauri::AppHandle<tauri::Wry>) -> MenuResult {
    use tauri::menu::{Menu, MenuItem, CheckMenuItem, Submenu, IsMenuItem};
    ui_defaults_init();   // 静态 String 只能 const 初始化为空,这里补默认值(幂等)
    let zh = ui_lang_zh();
    let ui = UI.lock().unwrap_or_else(|e| e.into_inner());

    let t = |zh_txt: &str, en_txt: &str| -> String { (if zh { zh_txt } else { en_txt }).into() };

    // ── 动作区(平铺,对应 Mac 菜单上半)──
    // 动作项始终可用:隐藏时点击 = 前端 withVisible 自动先破壳显示再执行
    // (比置灰优雅:无延迟、一步到位;置灰方案有"打开时快照"的延迟观感)
    let call = MenuItem::with_id(app, "call", t("召唤过来", "Call Over"), true, None::<&str>)?;
    let fish = MenuItem::with_id(app, "fish", t("去抓条鱼", "Catch a Fish"), true, None::<&str>)?;
    let sing = MenuItem::with_id(app, "sing", t("唱一个", "Sing"), true, None::<&str>)?;
    let feed = MenuItem::with_id(app, "feed", t("喂条鱼", "Feed a Fish"), true, None::<&str>)?;
    let perch = MenuItem::with_id(app, "perch", t("停到窗口上", "Perch on a Window"), true, None::<&str>)?;
    let peck = MenuItem::with_id(app, "peck", t("啄一下", "Peck"), true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", t("显示 / 隐藏", "Show / Hide"), true, None::<&str>)?;
    let lan_on = LAN_MENU_ON.load(std::sync::atomic::Ordering::Relaxed);
    let lan_act = lan_on && LAN_READY.load(std::sync::atomic::Ordering::Relaxed);   // 无邻居置灰
    // v1.7.22 二级子菜单选目标(老板令):多邻居时 串门/送鱼 必须能指定给谁;
    // 无双向在线邻居 → 子菜单挂一个禁用占位(状态可见,不装死)
    let dual = crate::lan::dual_online_names();
    let mk_lan_submenu = |label_zh: &str, label_en: &str, prefix: &str| -> Result<Submenu<tauri::Wry>, tauri::Error> {
        let sm = Submenu::with_id(app, format!("sm_{prefix}"), t(label_zh, label_en), lan_act)?;
        if dual.is_empty() {
            sm.append(&MenuItem::with_id(app, format!("{prefix}none"), t("暂无双向配对的在线邻居", "No mutual peer online"), false, None::<&str>)?)?;
        } else {
            let cds = LAN_VISIT_CD.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
            for n in &dual {
                // 冷却标到鸟上(老板令):该邻居串门冷却中 → 名字后带剩余分钟
                let title = match (prefix, cds.get(n)) {
                    ("lanvisit:", Some(m)) if *m > 0 => format!("{n} · {} {m} {}", t("串门冷却", "cooldown"), t("分", "min")),
                    _ => n.clone(),
                };
                sm.append(&MenuItem::with_id(app, format!("{prefix}{n}"), title, true, None::<&str>)?)?;
            }
        }
        Ok(sm)
    };
    let lanvisit = mk_lan_submenu("去邻居家串门", "Visit a Neighbor", "lanvisit:")?;
    let lanfish = mk_lan_submenu("给邻居送条鱼", "Send a Fish", "lanfish:")?;

    let repair = MenuItem::with_id(app, "repair", t("修复屏幕", "Repair Screen"), true, None::<&str>)?;

    // ── 高频项放外边(用户指令:使用频率高的放外边,低的收设置窗):
    // 主题(常换着玩)+ 声音开关留在托盘直达;活跃度/速度滑杆、语言、自启在设置窗
    let themes: [(&str, &str, &str); 6] = [
        ("theme_flat", "扁平", "Flat"), ("theme_clay", "粘土", "Clay"),
        ("theme_pixel", "像素", "Pixel"), ("theme_neon", "霓虹", "Neon"),
        ("theme_ink", "水墨", "Ink"), ("theme_watercolor", "水彩", "Watercolor"),
    ];
    let mut theme_items: Vec<Box<dyn IsMenuItem<tauri::Wry>>> = Vec::new();
    for (id, zh_n, en_n) in themes {
        let key = id.trim_start_matches("theme_");
        theme_items.push(Box::new(CheckMenuItem::with_id(app, id, t(zh_n, en_n), true, ui.theme == key, None::<&str>)?));
    }
    let theme_refs: Vec<&dyn IsMenuItem<tauri::Wry>> = theme_items.iter().map(|b| b.as_ref()).collect();
    let m_theme = Submenu::with_id(app, "m_theme", t("主题", "Theme"), true)?;
    m_theme.append_items(&theme_refs)?;
    let sound = CheckMenuItem::with_id(app, "sound", t("啾鸣声", "Chirp"), true, ui.sound, None::<&str>)?;
    // 开机自启挪出设置窗到托盘直达(Mac 同款;勾选即所见,refresh_menu 重建读实时状态)
    let auto_now = {
        use tauri_plugin_autostart::ManagerExt;
        app.autolaunch().is_enabled().unwrap_or(false)
    };
    let autostart = CheckMenuItem::with_id(app, "autostart", t("开机自启", "Launch at Login"), true, auto_now, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", t("设置…", "Settings…"), true, None::<&str>)?;
    // 有新版时前端会 invoke set_update_badge → 原子+refresh_menu 重建,这里读当前态
    let checkupd = MenuItem::with_id(app, "checkupdate",
        if UPDATE_BADGE.load(std::sync::atomic::Ordering::Relaxed) { t("发现新版本", "New Version Available") }
        else { t("检查更新…", "Check for Updates…") }, true, None::<&str>)?;
    let about = MenuItem::with_id(app, "about", t("关于 翡", "About Fei"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", t("退出 翡", "Quit Fei"), true, None::<&str>)?;


    // 🧪 开发测试子菜单(仅 KF_DEV_MENU=1;生产绝不出现)
    let mut dev_extra: Vec<MenuItem<tauri::Wry>> = Vec::new();
    if std::env::var("KF_DEV_MENU").as_deref() == Ok("1") {
        crate::kflog::kflog("dev: 测试菜单已启用(KF_DEV_MENU=1)");
        let pairs: [(&str, &str); 24] = [
            ("dev:visitor", "访客小鸟飞过"), ("dev:visit", "主动来访"), ("dev:hatch", "满级孵化彩蛋"),
            ("dev:forage", "觅食(叼虫)"), ("dev:hide", "躲雨(带雨幕)"), ("dev:shiver", "寒颤(❄️)"),
            ("dev:puff", "炸毛(💢)"), ("dev:sleep", "打盹"), ("dev:sun", "太阳浴"),
            ("dev:fish", "俯冲捕鱼"), ("dev:feed", "喂鱼"), ("dev:poop", "拉屎"),
            ("dev:snow", "雪幕直出"), ("dev:rain", "雨幕直出"),
            ("dev:hour-deep", "模拟深夜(0点)"), ("dev:hour-dawn", "模拟清晨(7点)"), ("dev:hour-real", "恢复真实时间"),
            ("dev:growth+10", "亲密度+10"), ("dev:growth99", "亲密度=99"), ("dev:growth0", "亲密度清0"),
            ("dev:lan-peep", "局域网:广播对唱"), ("dev:lan-visit", "局域网:请求串门"), ("dev:lan-fish", "局域网:送鱼"),
            ("dev:wake-sim", "模拟唤醒(验帧冻结)"),
        ];
        for (id, title) in pairs {
            dev_extra.push(MenuItem::with_id(app, id, title, true, None::<&str>)?);
        }
    }
    let items_raw: Vec<&dyn IsMenuItem<tauri::Wry>> = vec![
        &call, &fish, &sing, &feed, &perch, &peck, &show, &lanvisit, &lanfish, &repair,
        &m_theme, &sound, &autostart, &settings, &checkupd, &about, &quit,
    ];
    let mut items: Vec<&dyn IsMenuItem<tauri::Wry>> = items_raw;
    for d in &dev_extra { items.push(d); }

    // 天气状态行(天气联动开启时由前端推标题;禁用项只展示)—— 插在最前(动作区之上,Mac 同位)
    let wx_title = WEATHER_TITLE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let menu = Menu::with_items(app, &items)?;
    let mut head: Vec<Box<dyn IsMenuItem<tauri::Wry>>> = Vec::new();
    if let Some(t) = wx_title {
        head.push(Box::new(MenuItem::with_id(app, "weather", t, false, None::<&str>)?));
    }
    // 成长状态行(❤ 档位·亲密度;前端启动即推,故通常可见)—— 排天气行下
    if let Some(t) = GROWTH_TITLE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        head.push(Box::new(MenuItem::with_id(app, "growth", t, false, None::<&str>)?));
    }
    // 局域网小鸟(v1.7.2:设置没开就不出现任何 LAN 菜单项——老板要求;状态行+两动作一起)
    if LAN_MENU_ON.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(t) = LAN_TITLE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            head.push(Box::new(MenuItem::with_id(app, "lan", t, false, None::<&str>)?));
        }
    }
    if !head.is_empty() {
        let refs: Vec<&dyn IsMenuItem<tauri::Wry>> = head.iter().map(|b| b.as_ref()).collect();
        menu.insert_items(&refs, 0)?;
    }
    Ok(menu)
}

/// 重建托盘菜单(切换勾选/语言后)
/// 托盘菜单重建:延迟 250ms + 防抖(多次触发合并)。
/// 菜单刚被点击关闭时立即 set_menu 会导致下次打开显示异常(用户报告
/// "菜单缩成很小一块,再点一次才出来")——延迟到菜单完全关闭后再换。
fn refresh_menu(app: &tauri::AppHandle<tauri::Wry>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static PENDING: AtomicBool = AtomicBool::new(false);
    if PENDING.swap(true, Ordering::Relaxed) { return; }   // 已有重建在途,合并
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Some(tray) = app2.tray_by_id("main") {
            if let Ok(m) = build_menu(&app2) {
                let _ = tray.set_menu(Some(m));
            }
        }
        PENDING.store(false, Ordering::Relaxed);
    });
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
    } else { url.starts_with("ms-settings:") };
    if !ok {
        crate::kflog::kflog(&format!("open_url: 拒绝白名单外 URL({})", url.chars().take(60).collect::<String>()));   // 按字符截断:字节切片撞 UTF-8 边界即 panic
        return;
    }
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let vw = wide("open"); let uw = wide(&url);
    unsafe { let _ = ShellExecuteW(None, PCWSTR(vw.as_ptr()), PCWSTR(uw.as_ptr()), None, None, SW_SHOWNORMAL); }
}
#[cfg(not(windows))]
#[tauri::command]
fn open_url(_url: String) {}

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
        open_url, get_dnd_state, set_lan_status, set_lan_menu, lan_config, lan::lan_start, lan::lan_stop, lan::lan_send, lan::lan_peers, set_update_badge, set_weather_status, set_growth_status, front_perch_cmd, cursor_pos_cmd, window_at_point_cmd, window_rect_cmd, surfaces_below_cmd, show_no_activate, stage_visibility, work_area_cmd, diag_cmd, diag_append, assert_z_cmd, anim_guard])
        .setup(|app| {
            crate::system::setup_power(app.handle().clone());   // 睡眠/锁屏/唤醒/会话 → emit sleep/wake/session-change
            // 设置窗主动拉状态(打开时):回语言/自启
            {
                let app2 = app.handle().clone();
                app.listen("settings-need-state", move |_| {
                    let (lang, auto) = {
                        let l = UI.lock().unwrap_or_else(|e| e.into_inner()).lang.clone();
                        use tauri_plugin_autostart::ManagerExt;
                        (l, app2.autolaunch().is_enabled().unwrap_or(false))
                    };
                    use tauri::Emitter;
                    let _ = app2.emit("settings-open", serde_json::json!({ "lang": lang, "autostart": auto }));
                });
            }
            // 设置窗事件:语言切换(持久化+整菜单换语言)/ 开机自启
            {
                let app2 = app.handle().clone();
                app.listen("lang", move |event| {
                    let l = event.payload().trim_matches('"').to_string();
                    if matches!(l.as_str(), "zh" | "en" | "system") {
                        UI.lock().unwrap_or_else(|e| e.into_inner()).lang = l.clone();
                        prefs_set("lang", &l);
                        crate::kflog::kflog(&format!("lang → {l}"));
                        refresh_menu(&app2);
                    }
                });
            }
            {
                let app2 = app.handle().clone();
                app.listen("autostart", move |event| {
                    let on = event.payload() == "true";
                    use tauri_plugin_autostart::ManagerExt;
                    let m = app2.autolaunch();
                    let _ = if on { m.enable() } else { m.disable() };
                    crate::kflog::kflog(&format!("autostart → {on}"));
                });
            }
            // Rust 侧看门狗(主窗 WebView 崩死时 JS 看门狗同归于尽,必须在这层兜底):
            // 1) 心跳:主窗每 30s emit("hb");丢失 >120s(且已运行 >3min)→ 重载主窗页面自愈(10min 冷却)
            // 2) 出屏:主窗位置跑出所有显示器 → 找回安全位(跟随未钳制等历史路径的兜底)
            {
                use std::sync::atomic::{AtomicU64, Ordering};
                static LAST_HB: AtomicU64 = AtomicU64::new(0);
                static LAST_HEAL: AtomicU64 = AtomicU64::new(0);
                let app2 = app.handle().clone();
                app.listen("hb", |_| {
                    LAST_HB.store(
                        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),   // 时钟早于 1970 不崩(同文件其余处同款)
                        Ordering::Relaxed);
                });
                std::thread::spawn(move || {
                    let boot = std::time::Instant::now();
                    loop {
                        std::thread::sleep(std::time::Duration::from_secs(30));
                        perf_sample();
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs()).unwrap_or(0);
                        let hb = LAST_HB.load(Ordering::Relaxed);
                        let healed = LAST_HEAL.load(Ordering::Relaxed);
                        // 心跳丢失 → 主窗页面重载(蛋壳重启,好过整只鸟消失)
                        if boot.elapsed().as_secs() > 180 && hb > 0 && now.saturating_sub(hb) > 120
                            && now.saturating_sub(healed) > 600 {
                            crate::kflog::kflog("rust-watchdog: 主窗心跳丢失 >120s,重载主窗页面自愈");
                            LAST_HEAL.store(now, Ordering::Relaxed);
                            if let Some(w) = app2.get_webview_window("main") {
                                let _ = w.eval("location.reload()");
                            }
                            continue;
                        }
                        // 出屏自愈:窗口原点在所有显示器之外 → 拉回光标所在屏安全位
                        if let Some(w) = app2.get_webview_window("main") {
                            if let (Ok(p), Ok(mons)) = (w.outer_position(), app2.available_monitors()) {
                                let inside = mons.iter().any(|m|
                                    p.x >= m.position().x - 40 && p.x <= m.position().x + m.size().width as i32 + 40 &&
                                    p.y >= m.position().y - 40 && p.y <= m.position().y + m.size().height as i32 + 40);
                                let vis = w.is_visible().unwrap_or(true);
                                if !inside && vis && !anim_guard_active() && now.saturating_sub(healed) > 60 {   // 隐藏/动画下坠中不找回
                                    crate::kflog::kflog(&format!("rust-watchdog: 主窗出屏({},{}) → 找回", p.x, p.y));
                                    LAST_HEAL.store(now, Ordering::Relaxed);
                                    let _ = crate::windows::recall_show(&w);
                                    let _ = app2.emit("menu", "recall");
                                }
                            }
                        }
                    }
                });
            }
            // 前端 log 事件 → 终端 + 滚动日志文件(可观测性:排障不再依赖终端)
            app.listen("log", |event| {
                let line = event.payload().trim_matches('"').to_string();
                println!("[webview] {}", line);
                kflog::kflog(&line);
            });
            // 前端启动同步状态(主题/活跃度/速度/声音)→ 菜单勾选反映真实值
            let state_handle = app.handle().clone();
            app.listen("ui-state", move |event| {
                let app = &state_handle;
                let p: serde_json::Value = serde_json::from_str(event.payload()).unwrap_or_default();
                let mut ui = UI.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(t) = p.get("theme").and_then(|v| v.as_str()) {
                    ui.theme = match t { "clay" => "clay", "pixel" => "pixel", "neon" => "neon", "ink" => "ink", "watercolor" => "watercolor", _ => "flat" }.to_string();
                }
                if let Some(v) = p.get("activity").and_then(|v| v.as_f64()) { ui.activity = v; }
                if let Some(v) = p.get("speed").and_then(|v| v.as_f64()) { ui.speed = v; }
                if let Some(v) = p.get("sound").and_then(|v| v.as_bool()) { ui.sound = v; }
                drop(ui);
                refresh_menu(app);
            });

            // 出生定位:窗口创建即放右下角+脚踩任务栏(Rust 直操,不依赖 JS——
            // 窗口默认创建在系统居中位置,JS 定位前会闪在中心,失败则永久留中心)
            if let Some(w) = app.get_webview_window("main") {
                if crate::windows::recall_show(&w).is_some() {
                    crate::kflog::kflog("start: 窗口出生定位右下角(Rust)");
                }
            }
            // 启动恢复持久化的语言(之前重启丢回跟随系统)
            if let Some(l) = prefs_get("lang") {
                if matches!(l.as_str(), "zh" | "en" | "system") {
                    UI.lock().unwrap_or_else(|e| e.into_inner()).lang = l;
                }
            }
            // 托盘:子菜单化菜单(勾选当前项),左键直接打开
            let menu = build_menu(app.handle())?;
            // v1.7.8 回改:一生只弹一次(每版本弹=老板实测烦人);老 key 已置过的用户不再见
            if prefs_get("tray_tip_done").is_none() && prefs_get("tray_tip_done_any").is_none() {
                prefs_set("tray_tip_done_any", "1");
                tray_pin_guidance(app.handle().clone());
            }
            // LAN:配置在 Rust(v1.7.5),开机若开 → 自启服务+推菜单可见
            {
                let c = lan_cfg_load();
                if c.on {
                    let theme = UI.lock().unwrap_or_else(|e| e.into_inner()).theme.clone();
                    let name = if c.name.is_empty() { let n = crate::lan::Lan::lanCodename_stub(); lan_cfg_save(&LanCfg { on: true, name: n.clone(), ..c.clone() }); n } else { c.name.clone() };
                    if let Err(e) = crate::lan::lan_start(app.handle().clone(), name, theme) {
                        crate::kflog::kflog(&format!("lan: 自启失败({e})"));
                    }
                }
                crate::kflog::kflog(&format!("lan: 启动配置 on={}", c.on));
            }
            // 开机自启默认开(v1.7.4 老板令):首启无痕 → enable 一次+落标记;此后用户说了算
            {
                use tauri_plugin_autostart::ManagerExt;
                let m = app.autolaunch();
                if prefs_get("autostart_init").is_none() {
                    prefs_set("autostart_init", "1");
                    if !m.is_enabled().unwrap_or(false) {
                        let _ = m.enable();
                        crate::kflog::kflog("autostart: 首启默认开启");
                    }
                }
            }
            let _ = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().unwrap_or_else(|| {
                            crate::kflog::kflog("tray: 配置缺图标,用 1px 兜底");
                            tauri::image::Image::new_owned(vec![0, 0, 0, 0], 1, 1)
                        }))
                .menu(&menu)
                .show_menu_on_left_click(true)   // 左键直接开菜单(Mac 端同款)
                .on_menu_event(|app, event| {
                    let id = event.id.as_ref().to_string();
                    let handle = app.clone();
                    match id.as_str() {
                        "autostart" => {
                            use tauri_plugin_autostart::ManagerExt;
                            let m = handle.autolaunch();
                            let now = m.is_enabled().unwrap_or(false);
                            let _ = if now { m.disable() } else { m.enable() };
                            crate::kflog::kflog(&format!("autostart(菜单) → {}", !now));
                            refresh_menu(&handle);
                        }
                        "checkupdate" => {
                            // 检查更新:前端 fetch GitHub API 对比版本(CORS 允许),结果弹窗
                            use tauri::Emitter;
                            let _ = handle.emit("check-update", ());
                        }
                        "settings" => {
                            // 设置窗(macOS 设置窗口同款:普通小窗带标题栏,常驻复用)
                            match app.get_webview_window("settings") {
                                Some(w) => { let _ = w.show(); let _ = w.set_focus(); }
                                None => {
                                    let zh = ui_lang_zh();
                                    let _ = tauri::WebviewWindowBuilder::new(
                                        app, "settings",
                                        tauri::WebviewUrl::App("settings.html".into()))
                                        .title(if zh { "翡 · 设置" } else { "Fei · Settings" })
                                        .inner_size(300.0, 330.0)
                                        .resizable(false)
                                        .build();
                                }
                            }
                            // 设置窗回推当前值(主窗推行为值;这里补语言/自启)
                            let (lang, auto) = {
                                let l = UI.lock().unwrap_or_else(|e| e.into_inner()).lang.clone();
                                use tauri_plugin_autostart::ManagerExt;
                                (l, app.autolaunch().is_enabled().unwrap_or(false))
                            };
                            let _ = app.emit("settings-open", serde_json::json!({ "lang": lang, "autostart": auto }));
                        }
                        "about" => {
                            use tauri::Emitter;
                            // 关于弹窗(前端自绘,Mac NSAlert 同款:文案+鸟图+GitHub 按钮)
                            if let Some(w) = handle.get_webview_window("main") {
                                let _ = w.emit("show-about", ());
                            }
                        }
                        "quit" => app.exit(0),
                        "sound" => {
                            let mut ui = UI.lock().unwrap_or_else(|e| e.into_inner());
                            ui.sound = !ui.sound;
                            let _ = app.emit("setting", format!("sound:{}", ui.sound));
                            drop(ui);
                            refresh_menu(&handle);
                        }
                        "show" => {
                            // 显示/隐藏统一走前端(hatchIn/fallAway);勿扰中忽略(鸟绝不盖全屏)
                            if DND.load(std::sync::atomic::Ordering::Relaxed) {
                                crate::kflog::kflog("show: 勿扰中忽略");
                            } else {
                                let _ = app.emit("menu", "show");
                            }
                        }
                        _ if id.starts_with("theme_") => {
                            let t = id.trim_start_matches("theme_").to_string();
                            UI.lock().unwrap_or_else(|e| e.into_inner()).theme = t.clone();
                            let _ = app.emit("theme", &t);
                            refresh_menu(&handle);
                        }
                        _ => { let _ = app.emit("menu", id); }
                    }
                })
                .build(app);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
