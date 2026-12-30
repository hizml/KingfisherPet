//! C ABI 导出层:macOS 的 SwiftPM 目标链接的就是这些函数(头文件在 `kf-core/ffi/include/kf_core.h`)。
//!
//! 约定:
//! - **每个入口都 `catch_unwind`**:panic 不许越过边界。核心内部不写会 panic 的路径,这里是兜底。
//! - 入参的 `const char *` 可以为 null(按空串处理);做出参用的指针为 null 时直接返回,不写。
//! - 字符串一律 UTF-8。函数返回的字符串由 [`kf_string_free`] 释放;
//!   [`kf_lan_decode`] 填的结构体由 [`kf_lan_msg_free`] 释放。
//! - "没有值"的表示:返回指针的函数返回 null;返回整数的函数返回 -1(`KF_NONE`)或 0;
//!   `Option<i64>` 型的时间戳用 `has_xxx` 标志加数值两个参数传。
//! - 布尔用 `int32_t`(0 / 1)。
//! - 枚举只传整数编码(顺序即协议,见各模块的 `code` 说明)。
//!
//! 头文件与这里的声明必须一一对应:`tools/check_ffi.sh` 在 CI 里双向核对函数名。

use std::ffi::{c_char, c_int, CString};
use std::os::raw::c_double;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::growth;
use crate::lan;
use crate::rhythm;
use crate::version;
use crate::weather::{self, WeatherKind};

/// "没有值"的整数哨兵。
pub const KF_NONE: i32 = -1;

/// 包一层 panic 隔离:panic 时返回 `$fallback` 而不是让进程死掉。
macro_rules! guarded {
    ($fallback:expr, $body:expr) => {
        match catch_unwind(AssertUnwindSafe(|| $body)) {
            Ok(v) => v,
            Err(_) => $fallback,
        }
    };
}

/// 读入参字符串(null → 空串;非法 UTF-8 用替换字符,不 panic)。
/// # Safety
/// 非空 `p` 需在调用期间指向可读、以 NUL 结尾的 C 字符串。
unsafe fn s(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// 导出字符串(所有权转移给调用方)。含内部 NUL 的字符串导不出,返回 null。
fn out_str(v: String) -> *mut c_char {
    match CString::new(v) {
        Ok(c) => c.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn flag(b: bool) -> i32 {
    if b { 1 } else { 0 }
}

// ---- 与头文件一一对应的结构体(字段顺序、类型都不能动)----

#[repr(C)]
pub struct KfDayFactors {
    pub overall: f64,
    pub sing: f64,
    pub fish: f64,
    pub dart: f64,
    pub sun: f64,
}

#[repr(C)]
pub struct KfWxFactors {
    pub overall: f64,
    pub fly: f64,
    pub fish: f64,
    pub sing: f64,
    pub dart: f64,
    pub watch: f64,
    pub sun: f64,
    pub perch: f64,
    pub walk: f64,
}

#[repr(C)]
pub struct KfThinkBands {
    pub idle_band: i32,
    pub walk_end: i32,
    pub k: f64,
    pub widths: [f64; 9],
    pub sleep_share: f64,
}

#[repr(C)]
pub struct KfLanMsg {
    pub kind: *mut c_char,
    pub name: *mut c_char,
    pub mid: *mut c_char,
    pub token: *mut c_char,
    pub theme: *mut c_char,
}

fn from_wx(w: weather::WeatherFactors) -> KfWxFactors {
    KfWxFactors {
        overall: w.overall,
        fly: w.fly,
        fish: w.fish,
        sing: w.sing,
        dart: w.dart,
        watch: w.watch,
        sun: w.sun,
        perch: w.perch,
        walk: w.walk,
    }
}

/// # Safety
/// 非空 `w` 需指向可读的有效 `KfWxFactors`。
unsafe fn to_wx(w: *const KfWxFactors) -> Option<weather::WeatherFactors> {
    if w.is_null() {
        return None;
    }
    let w = unsafe { &*w };
    Some(weather::WeatherFactors {
        overall: w.overall,
        fly: w.fly,
        fish: w.fish,
        sing: w.sing,
        dart: w.dart,
        watch: w.watch,
        sun: w.sun,
        perch: w.perch,
        walk: w.walk,
    })
}

// ---- 通用 ----

/// 核心版本号(静态串,不释放)。
#[no_mangle]
pub extern "C" fn kf_core_version() -> *const c_char {
    static V: std::sync::OnceLock<CString> = std::sync::OnceLock::new();
    V.get_or_init(|| CString::new(crate::VERSION).unwrap_or_default()).as_ptr()
}

/// 释放核心返回的字符串。
///
/// # Safety
/// `p` 必须是核心返回的、尚未被释放过的字符串指针;null 可以。
#[no_mangle]
pub unsafe extern "C" fn kf_string_free(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p));
    }
}

// ---- 版本 ----

/// # Safety
/// `tag` 和 `current` 均可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_version_is_newer(tag: *const c_char, current: *const c_char) -> c_int {
    guarded!(0, flag(version::is_newer(&unsafe { s(tag) }, &unsafe { s(current) })))
}

// ---- 昼夜节律 ----

/// # Safety
/// `out` 可为空，否则需对齐并可独占写入一个 `KfDayFactors`。
#[no_mangle]
pub unsafe extern "C" fn kf_rhythm_day_factors(hour: i32, out: *mut KfDayFactors) {
    if out.is_null() {
        return;
    }
    let f = rhythm::day_factors(hour);
    unsafe {
        (*out).overall = f.overall;
        (*out).sing = f.sing;
        (*out).fish = f.fish;
        (*out).dart = f.dart;
        (*out).sun = f.sun;
    }
}

/// # Safety
/// 两个指针均可为空。非空 `weather` 须指向可读的有效 `KfWxFactors`，
/// 非空 `out` 需对齐并可独占写入一个 `KfThinkBands`。
#[no_mangle]
pub unsafe extern "C" fn kf_rhythm_think_bands(
    activity: f64,
    hour: i32,
    weather: *const KfWxFactors,
    out: *mut KfThinkBands,
) {
    if out.is_null() {
        return;
    }
    let b = guarded!(None, Some(rhythm::think_bands(activity, hour, unsafe { to_wx(weather) })));
    if let Some(b) = b {
        unsafe {
            (*out).idle_band = b.idle_band;
            (*out).walk_end = b.walk_end;
            (*out).k = b.k;
            (*out).widths = b.widths;
            (*out).sleep_share = b.sleep_share;
        }
    }
}

/// # Safety
/// `out` 可为空，否则需对齐并可在同一分配中连续独占写入两个 `c_double`。
#[no_mangle]
pub unsafe extern "C" fn kf_rhythm_nap_seconds(hour: i32, out: *mut c_double) {
    if out.is_null() {
        return;
    }
    let (lo, hi) = rhythm::nap_seconds(hour);
    unsafe {
        *out = lo;
        *out.add(1) = hi;
    }
}

// ---- 天气 ----

#[no_mangle]
pub extern "C" fn kf_weather_from_open_meteo(code: i64, wind_speed: f64) -> i32 {
    guarded!(KF_NONE, weather::main_from_open_meteo(code, wind_speed).map_or(KF_NONE, WeatherKind::code))
}

#[no_mangle]
pub extern "C" fn kf_weather_from_qweather(code: i64, wind_scale: i64) -> i32 {
    guarded!(KF_NONE, weather::main_from_qweather(code, wind_scale).map_or(KF_NONE, WeatherKind::code))
}

#[no_mangle]
pub extern "C" fn kf_weather_merge(a: i32, b: i32) -> i32 {
    guarded!(KF_NONE, {
        let a = if a == KF_NONE { None } else { WeatherKind::from_code(a) };
        let b = if b == KF_NONE { None } else { WeatherKind::from_code(b) };
        weather::merge_main(a, b).map_or(KF_NONE, WeatherKind::code)
    })
}

#[no_mangle]
pub extern "C" fn kf_weather_severity(kind: i32) -> i32 {
    guarded!(KF_NONE, WeatherKind::from_code(kind).map_or(KF_NONE, weather::severity))
}

/// # Safety
/// `hot` 和 `cold` 均可为空。非空时各自需对齐并可独占写入一个 `i32`。
#[no_mangle]
pub unsafe extern "C" fn kf_weather_temp_flags(temp_c: f64, has_temp: i32, hot: *mut i32, cold: *mut i32) {
    if hot.is_null() || cold.is_null() {
        return;
    }
    let (h, c) = weather::temp_flags(if has_temp != 0 { Some(temp_c) } else { None });
    unsafe {
        *hot = flag(h);
        *cold = flag(c);
    }
}

/// # Safety
/// `out` 可为空，否则需对齐并可独占写入一个 `KfWxFactors`。
#[no_mangle]
pub unsafe extern "C" fn kf_weather_factors(kind: i32, hot: i32, cold: i32, out: *mut KfWxFactors) {
    if out.is_null() {
        return;
    }
    if let Some(k) = WeatherKind::from_code(kind) {
        let f = weather::factors(k, hot != 0, cold != 0);
        unsafe { *out = from_wx(f) };
    }
}

/// # Safety
/// `host` 可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_weather_qw_is_new_api(host: *const c_char) -> c_int {
    guarded!(0, flag(weather::qw_is_new_api(&unsafe { s(host) })))
}

/// 返回的字符串用 `kf_string_free` 释放;清洗后仍非法 → null。
///
/// # Safety
/// `raw` 可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_weather_sanitized_host(raw: *const c_char) -> *mut c_char {
    guarded!(std::ptr::null_mut(), weather::qweather_host(&unsafe { s(raw) }).map_or(std::ptr::null_mut(), out_str))
}

#[no_mangle]
pub extern "C" fn kf_weather_next_interval_ms(succeeded: i32) -> i64 {
    weather::next_interval_ms(succeeded != 0)
}

// ---- 成长 ----

#[no_mangle]
pub extern "C" fn kf_growth_stage_of(intimacy: i64) -> i32 {
    growth::stage_of(intimacy) as i32
}

#[no_mangle]
pub extern "C" fn kf_growth_affection_chance(stage: i32) -> c_double {
    if !(0..=255).contains(&stage) {
        return 0.0;
    }
    growth::affection_chance(stage as u8)
}

/// 返回的字符串用 `kf_string_free` 释放。
#[no_mangle]
pub extern "C" fn kf_growth_menu_title(intimacy: i64, hatch_count: i64, zh: i32) -> *mut c_char {
    guarded!(std::ptr::null_mut(), out_str(growth::menu_title(intimacy, hatch_count, zh != 0)))
}

#[no_mangle]
pub extern "C" fn kf_growth_feed_allowed(now_ms: i64, has_last: i32, last_ms: i64) -> c_int {
    flag(growth::feed_allowed(now_ms, if has_last != 0 { Some(last_ms) } else { None }))
}

#[no_mangle]
pub extern "C" fn kf_growth_pet_allowed(now_ms: i64, has_last: i32, last_ms: i64) -> c_int {
    flag(growth::pet_allowed(now_ms, if has_last != 0 { Some(last_ms) } else { None }))
}

#[no_mangle]
pub extern "C" fn kf_growth_cap_effective(n: i64, day_gain: i64) -> i64 {
    growth::cap_effective(n, day_gain)
}

#[no_mangle]
pub extern "C" fn kf_growth_daily_cap() -> i64 {
    growth::DAILY_CAP
}

#[no_mangle]
pub extern "C" fn kf_growth_feed_gain() -> i64 {
    growth::FEED_GAIN
}

#[no_mangle]
pub extern "C" fn kf_growth_feed_cooldown_ms() -> i64 {
    growth::FEED_COOLDOWN_MS
}

#[no_mangle]
pub extern "C" fn kf_growth_pet_cooldown_ms() -> i64 {
    growth::PET_COOLDOWN_MS
}

// ---- 局域网 ----

/// 编码一条消息。返回带结尾换行的 JSON 行(null = 类型不合法或超 1 KB),用 `kf_string_free` 释放。
///
/// # Safety
/// 各参数均可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_lan_encode(
    kind: *const c_char,
    name: *const c_char,
    mid: *const c_char,
    token: *const c_char,
    theme: *const c_char,
) -> *mut c_char {
    guarded!(std::ptr::null_mut(), {
        let msg = lan::LanMsg {
            kind: unsafe { s(kind) },
            name: unsafe { s(name) },
            mid: unsafe { s(mid) },
            token: unsafe { s(token) },
            theme: unsafe { s(theme) },
        };
        lan::encode(&msg).map_or(std::ptr::null_mut(), out_str)
    })
}

/// 解码一行(不含结尾换行)。成功返回 1 并填充 `out`(各字段需用 `kf_lan_msg_free` 释放);拒绝返回 0,不动 `out`。
///
/// # Safety
/// `line` 可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
/// `out` 可为空，否则需对齐并可独占写入一个 `KfLanMsg`。
#[no_mangle]
pub unsafe extern "C" fn kf_lan_decode(line: *const c_char, out: *mut KfLanMsg) -> c_int {
    if out.is_null() {
        return 0;
    }
    guarded!(0, {
        match lan::decode(&unsafe { s(line) }) {
            Some(m) => {
                let c = KfLanMsg {
                    kind: out_str(m.kind),
                    name: out_str(m.name),
                    mid: out_str(m.mid),
                    token: out_str(m.token),
                    theme: out_str(m.theme),
                };
                unsafe { *out = c };
                1
            }
            None => 0,
        }
    })
}

/// # Safety
/// `msg` 指向由 `kf_lan_decode` 填充、尚未释放过的结构体;null 可以。
#[no_mangle]
pub unsafe extern "C" fn kf_lan_msg_free(msg: *mut KfLanMsg) {
    if msg.is_null() {
        return;
    }
    for f in [
        unsafe { (*msg).kind },
        unsafe { (*msg).name },
        unsafe { (*msg).mid },
        unsafe { (*msg).token },
        unsafe { (*msg).theme },
    ] {
        if !f.is_null() {
            drop(CString::from_raw(f));
        }
    }
    unsafe { *msg = KfLanMsg { kind: std::ptr::null_mut(), name: std::ptr::null_mut(), mid: std::ptr::null_mut(), token: std::ptr::null_mut(), theme: std::ptr::null_mut() } };
}

/// 随机代号(取 `n` 的低 16 位),用 `kf_string_free` 释放。
#[no_mangle]
pub extern "C" fn kf_lan_codename(n: u32) -> *mut c_char {
    out_str(lan::codename(n))
}

#[no_mangle]
pub extern "C" fn kf_lan_types_count() -> i32 {
    lan::LAN_TYPES.len() as i32
}

/// 按下标取消息类型名(0 起,越界返回 null)。静态串,不释放。
#[no_mangle]
pub extern "C" fn kf_lan_type_at(index: i32) -> *const c_char {
    static NAMES: std::sync::OnceLock<Vec<CString>> = std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| lan::LAN_TYPES.iter().filter_map(|t| CString::new(*t).ok()).collect());
    if index < 0 {
        return std::ptr::null();
    }
    names.get(index as usize).map_or(std::ptr::null(), |c| c.as_ptr())
}

#[no_mangle]
pub extern "C" fn kf_lan_visit_cd_from_elapsed(elapsed_s: f64) -> i32 {
    lan::visit_cd_min_from_elapsed(elapsed_s) as i32
}

#[no_mangle]
pub extern "C" fn kf_lan_visit_cd_min(now_ms: i64, has_last: i32, last_ms: i64) -> i32 {
    lan::visit_cd_min(now_ms, if has_last != 0 { Some(last_ms) } else { None }) as i32
}

#[no_mangle]
pub extern "C" fn kf_lan_visit_allowed(now_ms: i64, has_last: i32, last_ms: i64) -> c_int {
    flag(lan::visit_allowed(now_ms, if has_last != 0 { Some(last_ms) } else { None }))
}

#[no_mangle]
pub extern "C" fn kf_lan_answer_cd_ok(now_ms: i64, has_last: i32, last_ms: i64) -> c_int {
    flag(lan::answer_cd_ok(now_ms, if has_last != 0 { Some(last_ms) } else { None }))
}

/// # Safety
/// `theme` 可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_lan_theme_valid(theme: *const c_char) -> c_int {
    flag(lan::theme_valid(&unsafe { s(theme) }))
}

/// 返回的字符串用 `kf_string_free` 释放。
///
/// # Safety
/// `candidate` 和 `local` 均可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_lan_visitor_theme(candidate: *const c_char, local: *const c_char) -> *mut c_char {
    out_str(lan::visitor_theme(&unsafe { s(candidate) }, &unsafe { s(local) }))
}

/// 机器指纹哈希(16 位十六进制;`source` 是壳提供的稳定标识)。用 `kf_string_free` 释放。
///
/// # Safety
/// `source` 可为空，否则需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_lan_machine_hash(source: *const c_char) -> *mut c_char {
    out_str(lan::machine_hash(&unsafe { s(source) }))
}

// ---- 脑(行为状态机)----
//
// 与头文件一一对应的结构体。字段顺序、类型都不能单边改;枚举编码见 kf_core.h 的注释。

use crate::brain::{self, Brain, Command as Cmd, Cue as CueK, DevAction, Effect as Fx, Event as Ev, MenuAction, Mood as MoodK, Path as PathK,
                    Toast as ToastK, Visitor as VisitorK};
use crate::growth::GrowthState;

/// 不透明句柄
pub enum KfBrain {}

/// 事件种类(顺序即协议)
pub const KF_EV_LAUNCH: i32 = 0;
pub const KF_EV_CLICK: i32 = 1;
pub const KF_EV_DRAG_BEGIN: i32 = 2;
pub const KF_EV_DRAG_MOVE: i32 = 3;
pub const KF_EV_DRAG_END: i32 = 4;
pub const KF_EV_MENU: i32 = 5;
pub const KF_EV_DEV: i32 = 6;
pub const KF_EV_PERCH_FOUND: i32 = 7;
pub const KF_EV_OCCLUSION: i32 = 8;
pub const KF_EV_VISITOR_SETTLED: i32 = 9;
pub const KF_EV_WEATHER: i32 = 10;
pub const KF_EV_USER_AWAY: i32 = 11;
pub const KF_EV_USER_BACK: i32 = 12;
pub const KF_EV_DND: i32 = 13;
pub const KF_EV_SCREEN_CHANGED: i32 = 14;
pub const KF_EV_LAN_PEEP: i32 = 15;
pub const KF_EV_LAN_VISIT: i32 = 16;
pub const KF_EV_LAN_FISH: i32 = 17;
pub const KF_EV_LAN_DEPART: i32 = 18;
pub const KF_EV_FORCE_IDLE: i32 = 19;

/// 命令种类(顺序即协议)
pub const KF_CMD_MOVE: i32 = 0;
pub const KF_CMD_TELEPORT: i32 = 1;
pub const KF_CMD_CANCEL_MOVE: i32 = 2;
pub const KF_CMD_ANIM: i32 = 3;
pub const KF_CMD_FACE: i32 = 4;
pub const KF_CMD_SOUND: i32 = 5;
pub const KF_CMD_STOP_SOUNDS: i32 = 6;
pub const KF_CMD_MUTE: i32 = 7;
pub const KF_CMD_EFFECT: i32 = 8;
pub const KF_CMD_DROP_POOP: i32 = 9;
pub const KF_CMD_PECK_CRACK: i32 = 10;
pub const KF_CMD_BRANCH_SHOW: i32 = 11;
pub const KF_CMD_TRACK_WINDOW: i32 = 12;
pub const KF_CMD_QUERY_PERCH: i32 = 13;
pub const KF_CMD_QUERY_OCCLUSION: i32 = 14;
pub const KF_CMD_CUE: i32 = 15;
pub const KF_CMD_GROWTH: i32 = 16;
pub const KF_CMD_LAN_SEND_PEEP: i32 = 17;
pub const KF_CMD_VISITOR: i32 = 18;
pub const KF_CMD_TOAST: i32 = 19;
pub const KF_CMD_LOG: i32 = 20;

/// 状态位的含义(kf_brain_flags)
pub const KF_FLAG_ON_SCREEN: i32 = 1;
pub const KF_FLAG_USER_SLEEPING: i32 = 2;
pub const KF_FLAG_DND: i32 = 4;
pub const KF_FLAG_BUSY: i32 = 8;
pub const KF_FLAG_RESTING: i32 = 16;
pub const KF_FLAG_DRAGGING: i32 = 32;
pub const KF_FLAG_ON_WINDOW: i32 = 64;
pub const KF_FLAG_FACING_RIGHT: i32 = 128;
pub const KF_FLAG_MOVING: i32 = 256;
/// 脑现在需要壳给它节拍(false = 壳可以停掉执行器定时器,零空转)
pub const KF_FLAG_WANTS_TICK: i32 = 512;
/// World.flags
pub const KF_SET_PECK_SCREEN: i32 = 1;
pub const KF_SET_LAN_ENABLED: i32 = 2;
pub const KF_SET_LAN_DUET: i32 = 4;

/// 名字 / 皮肤字段的最大字节数(含结尾 NUL)
const NAME_CAP: usize = 48;
const THEME_CAP: usize = 40;
/// 预警 ID 槽数
const ALERT_CAP: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KfPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KfRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KfScreen {
    pub w: f64,
    pub h: f64,
    pub visible: KfRect,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KfWorld {
    pub screen: KfScreen,
    pub origin: KfPoint,
    pub cursor: KfPoint,
    pub hour: i32,
    pub today: i64,
    pub activity: f64,
    pub speed: f64,
    pub flags: i32,
    pub has_perched: i32,
    pub perched: KfRect,
    pub unix_ms: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KfEvent {
    pub kind: i32,
    /// MENU / DEV:动作码
    pub arg0: i32,
    /// LAUNCH:有记住的位置;USER_AWAY:系统睡眠;DND:进入;VISITOR_SETTLED:是邻居串门;
    /// PERCH_FOUND:有窗口;OCCLUSION:有窗口;WEATHER:有快照
    pub flag0: i32,
    /// VISITOR_SETTLED:舞台失败;DND:鸟显示着才恢复;DRAG_END:表面是窗口;OCCLUSION:前面有窗口(与 flag0 同义);WEATHER:热
    pub flag1: i32,
    /// DRAG_END:悬空;WEATHER:冷
    pub flag2: i32,
    /// WEATHER:主档编码
    pub weather_main: i32,
    pub n_alerts: i32,
    pub token: u32,
    /// DRAG_END:表面窗口;PERCH_FOUND:窗口
    pub win: u64,
    /// OCCLUSION:最前面的窗口
    pub win1: u64,
    /// LAUNCH:记住的位置;DRAG_MOVE / DRAG_END:鸟窗左上角;OCCLUSION:查询点
    pub p0: KfPoint,
    pub p1: KfPoint,
    /// DRAG_END:离脚最近的可踩表面的 y
    pub d0: f64,
    pub d1: f64,
    /// DRAG_END / PERCH_FOUND:窗口矩形
    pub rect: KfRect,
    /// WEATHER:预警 ID 哈希(超出槽数的忽略)
    pub alerts: [i64; ALERT_CAP],
    /// LAN_VISIT / LAN_FISH:邻居代号;LAN_VISIT:皮肤。可空。
    pub text0: *const c_char,
    pub text1: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KfGrowth {
    pub intimacy: i64,
    pub hatch_count: i64,
    pub last_feed_ms: i64,
    pub last_pet_ms: i64,
    pub day: i64,
    pub day_gain: i64,
    pub has_feed: i32,
    pub has_pet: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KfCommand {
    pub kind: i32,
    /// ANIM:动画码;EFFECT:特效码;CUE:舞台指令码;VISITOR:演出码;TOAST:气泡码;MUTE:是否静音;FACE:是否朝右
    pub code: i32,
    /// MOVE:轨迹(0 直线 / 1 飞行);EFFECT:Mood 码
    pub arg: i32,
    pub token: u32,
    /// TRACK_WINDOW:是否有窗口(0 = 停止跟踪)
    pub has_win: i32,
    pub win: u64,
    /// MOVE:起点;其余不用
    pub from: KfPoint,
    /// MOVE:终点;TELEPORT:目标;BRANCH_SHOW:脚的位置;SPLASH / SUN:位置;QUERY_OCCLUSION:查询点;
    /// EGG_WOBBLE / CHILD_FLIGHT:蛋的位置;DROP_POOP / PECK_CRACK:位置;NOTES:相对鸟窗左上角的偏移
    pub at: KfPoint,
    /// MOVE:时长(毫秒,已按动画速度缩放);SUN:时长
    pub dur_ms: i64,
    /// GROWTH:成长状态
    pub growth: KfGrowth,
    /// VISITOR / TOAST:邻居代号(UTF-8,NUL 填充;空 = 无)
    pub name: [u8; NAME_CAP],
    /// VISITOR:对方皮肤(空 = 用本机)
    pub theme: [u8; THEME_CAP],
    /// LOG:静态串(不释放)
    pub log: *const c_char,
}

impl Default for KfCommand {
    fn default() -> KfCommand {
        KfCommand {
            kind: -1,
            code: 0,
            arg: 0,
            token: 0,
            has_win: 0,
            win: 0,
            from: KfPoint::default(),
            at: KfPoint::default(),
            dur_ms: 0,
            growth: KfGrowth::default(),
            name: [0; NAME_CAP],
            theme: [0; THEME_CAP],
            log: std::ptr::null(),
        }
    }
}

fn pt(p: brain::Point) -> KfPoint {
    KfPoint { x: p.x, y: p.y }
}

fn pt_back(p: KfPoint) -> brain::Point {
    brain::Point { x: p.x, y: p.y }
}

fn rc_back(r: KfRect) -> brain::Rect {
    brain::Rect { x: r.x, y: r.y, w: r.w, h: r.h }
}

fn growth_c(g: &GrowthState) -> KfGrowth {
    KfGrowth {
        intimacy: g.intimacy,
        hatch_count: g.hatch_count,
        last_feed_ms: g.last_feed_ms.unwrap_or(0),
        last_pet_ms: g.last_pet_ms.unwrap_or(0),
        day: g.day,
        day_gain: g.day_gain,
        has_feed: g.last_feed_ms.is_some() as i32,
        has_pet: g.last_pet_ms.is_some() as i32,
    }
}

fn growth_back(g: &KfGrowth) -> GrowthState {
    GrowthState::new(
        g.intimacy,
        g.hatch_count,
        if g.has_feed != 0 { Some(g.last_feed_ms) } else { None },
        if g.has_pet != 0 { Some(g.last_pet_ms) } else { None },
        g.day,
        g.day_gain,
    )
}

fn world_back(w: &KfWorld) -> brain::World {
    brain::World {
        screen: brain::Screen { w: w.screen.w, h: w.screen.h, visible: rc_back(w.screen.visible) },
        origin: pt_back(w.origin),
        cursor: pt_back(w.cursor),
        hour: w.hour.clamp(0, 23) as u8,
        today: w.today,
        unix_ms: w.unix_ms,
        settings: brain::Settings {
            activity: w.activity,
            speed: w.speed,
            peck_screen: w.flags & KF_SET_PECK_SCREEN != 0,
            lan_enabled: w.flags & KF_SET_LAN_ENABLED != 0,
            lan_duet: w.flags & KF_SET_LAN_DUET != 0,
        },
        perched_rect: if w.has_perched != 0 { Some(rc_back(w.perched)) } else { None },
    }
}

fn menu_back(c: i32) -> Option<MenuAction> {
    Some(match c {
        0 => MenuAction::CallOver,
        1 => MenuAction::Fish,
        2 => MenuAction::Sing,
        3 => MenuAction::Feed,
        4 => MenuAction::Perch,
        5 => MenuAction::Peck,
        6 => MenuAction::ToggleVisibility,
        8 => MenuAction::Miss,
        9 => MenuAction::SceneSun,
        10 => MenuAction::SceneRain,
        11 => MenuAction::SceneShake,
        12 => MenuAction::SceneSnow,
        13 => MenuAction::SceneForage,
        14 => MenuAction::ScenePuff,
        15 => MenuAction::SceneSleep,
        16 => MenuAction::SceneVisitor,
        17 => MenuAction::ScenePoop,
        _ => return None,
    })
}

fn dev_back(c: i32) -> DevAction {
    match c {
        0 => DevAction::Visitor,
        1 => DevAction::Visit,
        2 => DevAction::Hatch,
        3 => DevAction::Forage,
        4 => DevAction::Hide,
        5 => DevAction::Shake,
        6 => DevAction::Shiver,
        7 => DevAction::Puff,
        8 => DevAction::Sleep,
        9 => DevAction::Sun,
        10 => DevAction::Poop,
        11 => DevAction::Fish,
        _ => DevAction::Feed,
    }
}

/// 把 UTF-8 串拷进定长缓冲:先清零,再按字符边界截断(不切坏多字节字符)
fn put_text(dst: &mut [u8], text: &str) {
    dst.fill(0);
    let cap = dst.len() - 1;
    let mut end = 0;
    for (i, ch) in text.char_indices() {
        if i + ch.len_utf8() > cap {
            break;
        }
        end = i + ch.len_utf8();
    }
    dst[..end].copy_from_slice(&text.as_bytes()[..end]);
}

/// 把脑产生的命令转成 C 结构
fn cmd_c(c: &Cmd) -> KfCommand {
    let mut k = KfCommand::default();
    match c {
        Cmd::Move(spec) => {
            k.kind = KF_CMD_MOVE;
            k.arg = match spec.path {
                PathK::Linear => 0,
                PathK::Flight => 1,
            };
            k.from = pt(spec.from);
            k.at = pt(spec.to);
            k.dur_ms = spec.dur_ms;
        }
        Cmd::Teleport(p) => {
            k.kind = KF_CMD_TELEPORT;
            k.at = pt(*p);
        }
        Cmd::CancelMove => k.kind = KF_CMD_CANCEL_MOVE,
        Cmd::Anim(a) => {
            k.kind = KF_CMD_ANIM;
            k.code = a.code();
        }
        Cmd::Face(r) => {
            k.kind = KF_CMD_FACE;
            k.code = *r as i32;
        }
        Cmd::Sound => k.kind = KF_CMD_SOUND,
        Cmd::StopSounds => k.kind = KF_CMD_STOP_SOUNDS,
        Cmd::Mute(on) => {
            k.kind = KF_CMD_MUTE;
            k.code = *on as i32;
        }
        Cmd::Effect(e) => {
            k.kind = KF_CMD_EFFECT;
            match e {
                Fx::Splash { at } => {
                    k.code = 0;
                    k.at = pt(*at);
                }
                Fx::Droplets => k.code = 1,
                Fx::Rain => k.code = 2,
                Fx::Snow => k.code = 3,
                Fx::Sun { at, dur_ms } => {
                    k.code = 4;
                    k.at = pt(*at);
                    k.dur_ms = *dur_ms;
                }
                Fx::Notes { offset } => {
                    k.code = 5;
                    k.at = pt(*offset);
                }
                Fx::Mood { mood: m, offset } => {
                    k.code = 6;
                    k.at = pt(*offset);
                    k.arg = match m {
                        MoodK::Snowflake => 0,
                        MoodK::Anger => 1,
                    };
                }
                Fx::Zzz { offset } => {
                    k.code = 7;
                    k.at = pt(*offset);
                }
                Fx::ZzzClear => k.code = 8,
            }
        }
        Cmd::DropPoop { at } => {
            k.kind = KF_CMD_DROP_POOP;
            k.at = pt(*at);
        }
        Cmd::PeckCrack { at } => {
            k.kind = KF_CMD_PECK_CRACK;
            k.at = pt(*at);
        }
        Cmd::BranchShow { feet } => {
            k.kind = KF_CMD_BRANCH_SHOW;
            k.at = pt(*feet);
        }
        Cmd::TrackWindow { id } => {
            k.kind = KF_CMD_TRACK_WINDOW;
            match id {
                Some(id) => {
                    k.has_win = 1;
                    k.win = *id;
                }
                None => k.has_win = 0,
            }
        }
        Cmd::QueryPerch { token } => {
            k.kind = KF_CMD_QUERY_PERCH;
            k.token = *token;
        }
        Cmd::QueryOcclusion { token, at } => {
            k.kind = KF_CMD_QUERY_OCCLUSION;
            k.token = *token;
            k.at = pt(*at);
        }
        Cmd::Cue(cue) => {
            k.kind = KF_CMD_CUE;
            k.code = match cue {
                CueK::Hatch => 0,
                CueK::Return => 1,
                CueK::Hidden => 2,
                CueK::Away => 3,
                CueK::DndEnter => 4,
                CueK::DndExit => 5,
                CueK::ResumeFrames => 6,
            };
        }
        Cmd::Growth(g) => {
            k.kind = KF_CMD_GROWTH;
            k.growth = growth_c(g);
        }
        Cmd::LanSendPeep => k.kind = KF_CMD_LAN_SEND_PEEP,
        Cmd::Visitor(v) => {
            k.kind = KF_CMD_VISITOR;
            match v {
                VisitorK::Pass { token, name, theme } => {
                    k.token = *token;
                    k.code = 0;
                    if let Some(n) = name {
                        put_text(&mut k.name, n);
                    }
                    if let Some(t) = theme {
                        put_text(&mut k.theme, t);
                    }
                }
                VisitorK::Landed => k.code = 4,
                VisitorK::Dismiss { token } => {
                    k.code = 3;
                    k.token = *token;
                }
                VisitorK::EggWobble { at } => {
                    k.code = 1;
                    k.at = pt(*at);
                }
                VisitorK::ChildFlight { from } => {
                    k.code = 2;
                    k.at = pt(*from);
                }
            }
        }
        Cmd::Toast(t) => {
            k.kind = KF_CMD_TOAST;
            k.code = match t {
                ToastK::Visit(_) => 0,
                ToastK::FishGift(_) => 1,
            };
            let name = match t {
                ToastK::Visit(n) | ToastK::FishGift(n) => n,
            };
            put_text(&mut k.name, name);
        }
        Cmd::Log(text) => {
            k.kind = KF_CMD_LOG;
            k.log = text.as_ptr(); // &'static CStr:以 NUL 结尾,壳按 C 串读正好
        }
    }
    k
}

/// 把 C 结构转成脑的事件。kind 不认识 → None(调用方拿到 0)。
/// # Safety
/// 事件中非空的文本指针需在调用期间指向可读、以 NUL 结尾的 C 字符串。
unsafe fn event_back(e: &KfEvent) -> Option<Ev> {
    let text = |p: *const c_char| -> String { unsafe { s(p) } };
    Some(match e.kind {
        KF_EV_LAUNCH => Ev::Launch { saved: if e.flag0 != 0 { Some(pt_back(e.p0)) } else { None } },
        KF_EV_CLICK => Ev::Click,
        KF_EV_DRAG_BEGIN => Ev::DragBegin,
        KF_EV_DRAG_MOVE => Ev::DragMove { origin: pt_back(e.p0) },
        KF_EV_DRAG_END => Ev::DragEnd {
            origin: pt_back(e.p0),
            snap_y: e.d0,
            snap_win: if e.flag1 != 0 { Some(e.win) } else { None },
            snap_rect: if e.flag1 != 0 { Some(rc_back(e.rect)) } else { None },
            airborne: e.flag2 != 0,
        },
        KF_EV_MENU => Ev::Menu(menu_back(e.arg0)?),
        // 开发测试动作码超出范围:按"未知"处理时不该误触发演出——交给脑之前先挡掉
        KF_EV_DEV => {
            if !(0..=12).contains(&e.arg0) {
                return None;
            }
            Ev::Dev(dev_back(e.arg0))
        }
        KF_EV_PERCH_FOUND => Ev::PerchFound {
            token: e.token,
            perch: if e.flag0 != 0 { Some(brain::PerchInfo { id: e.win, rect: rc_back(e.rect) }) } else { None },
        },
        KF_EV_OCCLUSION => Ev::Occlusion { token: e.token, front: if e.flag1 != 0 { Some(e.win1) } else { None } },
        KF_EV_VISITOR_SETTLED if e.flag1 != 0 => Ev::VisitorFailed { token: e.token },
        KF_EV_VISITOR_SETTLED => Ev::VisitorSettled { token: e.token, tagged: e.flag0 != 0 },
        KF_EV_WEATHER => Ev::Weather(if e.flag0 != 0 {
            Some(brain::WeatherNow {
                main: WeatherKind::from_code(e.weather_main).unwrap_or(WeatherKind::Sunny),
                hot: e.flag1 != 0,
                cold: e.flag2 != 0,
                alert_ids: e.alerts[..(e.n_alerts.max(0) as usize).min(ALERT_CAP)].iter().map(|a| *a as u64).collect(),
            })
        } else {
            None
        }),
        KF_EV_USER_AWAY => Ev::UserAway { system_sleep: e.flag0 != 0 },
        KF_EV_USER_BACK => Ev::UserBack,
        KF_EV_DND => Ev::Dnd { on: e.flag0 != 0, active: e.flag1 != 0 },
        KF_EV_SCREEN_CHANGED => Ev::ScreenChanged,
        KF_EV_LAN_PEEP => Ev::LanPeep,
        KF_EV_LAN_VISIT => Ev::LanVisit { name: text(e.text0), theme: text(e.text1) },
        KF_EV_LAN_FISH => Ev::LanFish { name: text(e.text0) },
        KF_EV_LAN_DEPART => Ev::LanDepart,
        KF_EV_FORCE_IDLE => Ev::ForceIdle,
        _ => return None,
    })
}

// ---- 脑:导出函数 ----

/// 建一个脑。用完 `kf_brain_free` 释放。
#[no_mangle]
pub extern "C" fn kf_brain_new(seed: u64) -> *mut KfBrain {
    guarded!(std::ptr::null_mut(), Box::into_raw(Box::new(Brain::new(seed))) as *mut KfBrain)
}

/// # Safety
/// `brain` 必须是 `kf_brain_new` 返回、尚未释放的指针;null 可以。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_free(brain: *mut KfBrain) {
    if !brain.is_null() {
        drop(Box::from_raw(brain as *mut Brain));
    }
}

/// 喂一个事件。返回 1 = 已处理,0 = 事件种类或参数不认识(被忽略)。产生的命令用 `kf_brain_take` 取。
///
/// # Safety
/// `brain` 有效且独占，`ev` 和 `world` 分别指向可读的有效 `KfEvent` 和 `KfWorld`。
/// `ev.text0 / text1` 若非空，需在调用期间指向可读、以 NUL 结尾的 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_event(brain: *mut KfBrain, ev: *const KfEvent, now_ms: i64, world: *const KfWorld) -> i32 {
    if brain.is_null() || ev.is_null() || world.is_null() {
        return 0;
    }
    let brain = unsafe { &mut *(brain as *mut Brain) };
    let ev = unsafe { &*ev };
    let world = unsafe { &*world };
    guarded!(0, match unsafe { event_back(ev) } {
        Some(e) => {
            brain.event(e, now_ms, &world_back(world));
            1
        }
        None => 0,
    })
}

/// 推进一格。产生的命令用 `kf_brain_take` 取。
///
/// # Safety
/// `brain` 有效;`world` 非空且指向合法的 `KfWorld`。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_tick(brain: *mut KfBrain, now_ms: i64, world: *const KfWorld) {
    if brain.is_null() || world.is_null() {
        return;
    }
    let brain = unsafe { &mut *(brain as *mut Brain) };
    let world = unsafe { &*world };
    guarded!((), brain.tick(now_ms, &world_back(world)));
}

/// 取走命令:最多写 `cap` 条到 `buf`,返回写入的条数;剩下的留到下次再取。
/// `buf` 为空时只返回"目前攒了多少条",不取走(方便调用方按需分配)。
///
/// # Safety
/// `brain` 有效;`buf` 非空时须指向至少能放 `cap` 条 `KfCommand` 的可写内存。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_take(brain: *mut KfBrain, buf: *mut KfCommand, cap: i32) -> i32 {
    if brain.is_null() {
        return 0;
    }
    let brain = unsafe { &mut *(brain as *mut Brain) };
    let pending = brain.pending_len();
    if buf.is_null() || cap <= 0 {
        return pending as i32;
    }
    let n = (cap as usize).min(pending);
    for i in 0..n {
        // peek_command 在 0..pending 内必命中;拿不到(不应发生)就写一条"空命令"而不是 panic
        match brain.peek_command(i) {
            Some(c) => unsafe { *buf.add(i) = cmd_c(c) },
            None => unsafe { *buf.add(i) = KfCommand::default() },
        }
    }
    brain.drain_commands(n);
    n as i32
}

/// 成长状态
///
/// # Safety
/// `brain` 有效。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_growth(brain: *const KfBrain) -> KfGrowth {
    if brain.is_null() {
        return KfGrowth::default();
    }
    growth_c(unsafe { &*(brain as *const Brain) }.growth())
}

/// 启动前灌入持久化的成长状态
///
/// # Safety
/// `brain` 有效;`g` 非空。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_set_growth(brain: *mut KfBrain, g: *const KfGrowth) {
    if brain.is_null() || g.is_null() {
        return;
    }
    let brain = unsafe { &mut *(brain as *mut Brain) };
    let g = unsafe { &*g };
    brain.set_growth(growth_back(g));
}

/// 直接改写成长状态(开发测试菜单),并通知壳持久化
///
/// # Safety
/// `brain` 有效;`g` 非空。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_override_growth(brain: *mut KfBrain, g: *const KfGrowth) {
    if brain.is_null() || g.is_null() {
        return;
    }
    let brain = unsafe { &mut *(brain as *mut Brain) };
    let g = unsafe { &*g };
    brain.override_growth(growth_back(g));
}

/// 壳侧直接加分(走每日上限,除非 `bypass` 非 0)。返回实际生效分。
///
/// # Safety
/// `brain` 有效。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_growth_add(brain: *mut KfBrain, n: i64, bypass: i32) -> i64 {
    if brain.is_null() {
        return 0;
    }
    let brain = unsafe { &mut *(brain as *mut Brain) };
    brain.add_growth(n, bypass != 0)
}

/// 当前贴图序列(编码见 kf_core.h 的动画码说明)
///
/// # Safety
/// `brain` 有效。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_anim(brain: *const KfBrain) -> i32 {
    if brain.is_null() {
        return KF_NONE;
    }
    unsafe { &*(brain as *const Brain) }.anim().code()
}

/// 状态位,含义见 KF_FLAG_*;`mask` 为 0 时返回全部位
///
/// # Safety
/// `brain` 有效。
#[no_mangle]
pub unsafe extern "C" fn kf_brain_flags(brain: *const KfBrain) -> i32 {
    if brain.is_null() {
        return 0;
    }
    let b = unsafe { &*(brain as *const Brain) };
    let mut f = 0;
    if b.is_on_screen() {
        f |= KF_FLAG_ON_SCREEN;
    }
    if b.is_user_sleeping() {
        f |= KF_FLAG_USER_SLEEPING;
    }
    if b.is_dnd() {
        f |= KF_FLAG_DND;
    }
    if b.is_busy() {
        f |= KF_FLAG_BUSY;
    }
    if b.is_resting() {
        f |= KF_FLAG_RESTING;
    }
    if b.is_dragging() {
        f |= KF_FLAG_DRAGGING;
    }
    if b.on_window() {
        f |= KF_FLAG_ON_WINDOW;
    }
    if b.facing_right() {
        f |= KF_FLAG_FACING_RIGHT;
    }
    if b.is_moving() {
        f |= KF_FLAG_MOVING;
    }
    if b.wants_tick() {
        f |= KF_FLAG_WANTS_TICK;
    }
    f
}

/// 移动轨迹上进度 `t` 对应的位置(壳按帧调用它插值;`path` 0 = 直线,1 = 飞行)
#[no_mangle]
pub extern "C" fn kf_path_point(from: KfPoint, to: KfPoint, path: i32, dur_ms: i64, t: f64) -> KfPoint {
    let spec = brain::MoveSpec { from: pt_back(from), to: pt_back(to), dur_ms: dur_ms.max(1), path: if path == 1 { PathK::Flight } else { PathK::Linear } };
    pt(brain::path_point(&spec, t))
}

#[cfg(test)]
mod tests {
    //! C ABI 这一层的自检:编码来回一致、每个命令 / 事件都能过结构体这一关、导出函数能真正驱动一个脑。
    //! Mac 壳(Swift)用的是同一套数字编码——这里锁住了,那一端就不会对着错误的数字干活。

    use super::*;

    /// Rust → C 的测试动作码(只给测试用:与 dev_back 对账)
    fn dev_code(a: DevAction) -> i32 {
        match a {
            DevAction::Visitor => 0,
            DevAction::Visit => 1,
            DevAction::Hatch => 2,
            DevAction::Forage => 3,
            DevAction::Hide => 4,
            DevAction::Shake => 5,
            DevAction::Shiver => 6,
            DevAction::Puff => 7,
            DevAction::Sleep => 8,
            DevAction::Sun => 9,
            DevAction::Poop => 10,
            DevAction::Fish => 11,
            DevAction::Feed => 12,
        }
    }

    #[test]
    fn menu_and_dev_codes_round_trip() {
        let menus = [MenuAction::CallOver, MenuAction::Fish, MenuAction::Sing, MenuAction::Feed,
                     MenuAction::Perch, MenuAction::Peck, MenuAction::ToggleVisibility];
        for (i, m) in menus.iter().enumerate() {
            assert_eq!(*m as i32, i as i32);
            assert_eq!(menu_back(i as i32), Some(*m));
        }
        assert_eq!(menu_back(7), None);
        assert_eq!(MenuAction::Miss as i32, 8);
        assert_eq!(menu_back(8), Some(MenuAction::Miss));
        for (i,scene) in [MenuAction::SceneSun, MenuAction::SceneRain, MenuAction::SceneShake, MenuAction::SceneSnow, MenuAction::SceneForage, MenuAction::ScenePuff, MenuAction::SceneSleep, MenuAction::SceneVisitor, MenuAction::ScenePoop].into_iter().enumerate() {
            assert_eq!(scene as i32, 9+i as i32);
            assert_eq!(menu_back(9+i as i32),Some(scene));
        }
        assert_eq!(menu_back(18), None);
        assert_eq!(menu_back(-1), None);
        let devs = [DevAction::Visitor, DevAction::Visit, DevAction::Hatch, DevAction::Forage, DevAction::Hide,
                    DevAction::Shake, DevAction::Shiver, DevAction::Puff, DevAction::Sleep, DevAction::Sun,
                    DevAction::Poop, DevAction::Fish, DevAction::Feed];
        for (i, d) in devs.iter().enumerate() {
            assert_eq!(dev_code(*d), i as i32);
            assert_eq!(dev_back(i as i32), *d);
        }
    }

    fn world() -> KfWorld {
        KfWorld {
            screen: KfScreen { w: 1440.0, h: 900.0, visible: KfRect { x: 0.0, y: 25.0, w: 1440.0, h: 805.0 } },
            origin: KfPoint { x: 1000.0, y: 400.0 },
            cursor: KfPoint { x: 500.0, y: 500.0 },
            hour: 12,
            today: 20_000,
            unix_ms: 1_728_000_000_000,
            activity: 0.5,
            speed: 1.0,
            flags: KF_SET_PECK_SCREEN,
            has_perched: 0,
            perched: KfRect::default(),
        }
    }

    #[test]
    fn menu_miss_uses_the_appended_animation_and_no_reward() {
        unsafe {
            let b = kf_brain_new(7);
            let mut w = world();
            let mut buf = [KfCommand::default(); 8];
            let launch = KfEvent { kind: KF_EV_LAUNCH, ..Default::default() };
            assert_eq!(kf_brain_event(b, &launch, 0, &w), 1);
            assert_eq!(kf_brain_take(b, buf.as_mut_ptr(), 8), 3);
            w.origin = buf[0].at;
            kf_brain_tick(b, 1400, &w);
            assert_eq!(kf_brain_take(b, buf.as_mut_ptr(), 8), 1);
            let ev = KfEvent { kind: KF_EV_MENU, arg0: 8, ..Default::default() };
            assert_eq!(kf_brain_event(b, &ev, 1500, &w), 1);
            assert_eq!(kf_brain_take(b, buf.as_mut_ptr(), 8), 1);
            assert_eq!((buf[0].kind, buf[0].code), (KF_CMD_ANIM, 21));
            kf_brain_tick(b, 8099, &w);
            assert_eq!(kf_brain_anim(b), 21);
            kf_brain_tick(b, 8100, &w);
            assert_eq!(kf_brain_anim(b), 0);
            assert_eq!(kf_brain_growth(b).intimacy, 0);
            assert_eq!(kf_lan_theme_valid(c"fluff".as_ptr()), 1);
            kf_brain_free(b);
        }
    }

    #[test]
    fn exported_functions_drive_a_real_brain() {
        unsafe {
            let b = kf_brain_new(7);
            assert!(!b.is_null());
            let w = world();
            let mut ev = KfEvent { kind: KF_EV_LAUNCH, ..KfEvent::default() };
            assert_eq!(kf_brain_event(b, &ev, 0, &w), 1);
            assert_eq!(kf_brain_take(b, std::ptr::null_mut(), 0), 3, "启动应有 Teleport / Anim(egg) / Cue(hatch) 三条");
            let mut buf = [KfCommand::default(); 8];
            let n = kf_brain_take(b, buf.as_mut_ptr(), 8);
            assert_eq!(n, 3);
            assert_eq!(buf[0].kind, KF_CMD_TELEPORT);
            assert_eq!(buf[1].kind, KF_CMD_ANIM);
            assert_eq!(buf[1].code, 12, "egg 的动画码");
            assert_eq!(buf[2].kind, KF_CMD_CUE);
            assert_eq!(buf[2].code, 0, "Hatch 的舞台码");
            assert_eq!(kf_brain_take(b, std::ptr::null_mut(), 0), 0, "取走后清空");
            // 不认识的事件:忽略并返回 0
            ev.kind = 999;
            assert_eq!(kf_brain_event(b, &ev, 100, &w), 0);
            ev.kind = KF_EV_DEV;
            ev.arg0 = 99;
            assert_eq!(kf_brain_event(b, &ev, 100, &w), 0, "越界的测试动作码不该触发任何演出");
            // 破壳 1.4 秒后回 idle,并开始排下一个动作
            for t in (0..2000).step_by(33) {
                kf_brain_tick(b, t, &w);
            }
            assert_eq!(kf_brain_anim(b), 0, "idle");
            assert_ne!(kf_brain_flags(b) & KF_FLAG_ON_SCREEN, 0);
            // 脑这时候已经在自己安排动作了:先把它的命令清掉
            while kf_brain_take(b, buf.as_mut_ptr(), 8) > 0 {}
            // 点击:害羞 + 叫 + 成长(抚摸占下冷却时刻,哪怕不计分)
            ev = KfEvent::default();
            ev.kind = KF_EV_CLICK;
            kf_brain_event(b, &ev, 2100, &w);
            let n = kf_brain_take(b, buf.as_mut_ptr(), 8);
            let kinds: Vec<i32> = buf[..n as usize].iter().map(|c| c.kind).collect();
            let sound = kinds.iter().position(|k| *k == KF_CMD_SOUND).expect("点击要叫");
            let anim = kinds.iter().position(|k| *k == KF_CMD_ANIM).expect("点击要害羞");
            assert!(sound < anim, "先叫再切动画:{kinds:?}");
            assert_eq!(buf[anim].code, 11, "happy 的动画码");
            assert!(kinds.contains(&KF_CMD_GROWTH), "{kinds:?}");
            assert_eq!(kf_brain_growth(b).intimacy, 1, "抚摸 +1");
            assert_eq!(kf_brain_growth(b).has_pet, 1);
            kf_brain_free(b);
        }
    }

    /// 回归:排障日志曾是裸的 `&'static str`——没有 NUL,壳按 C 串读会一路读进相邻的日志条目
    #[test]
    fn log_command_is_a_proper_c_string() {
        unsafe {
            let w = world();
            let b = kf_brain_new(3);
            let mut ev = KfEvent { kind: KF_EV_LAUNCH, ..KfEvent::default() };
            kf_brain_event(b, &ev, 0, &w);
            let mut sink = [KfCommand::default(); 8];
            while kf_brain_take(b, sink.as_mut_ptr(), 8) > 0 {}
            // 访客飞过会记一条日志
            ev = KfEvent::default();
            ev.kind = KF_EV_DEV;
            ev.arg0 = 0;
            kf_brain_event(b, &ev, 3000, &w);
            let mut buf = [KfCommand::default(); 8];
            let n = kf_brain_take(b, buf.as_mut_ptr(), 8);
            let logs: Vec<String> = buf[..n as usize]
                .iter()
                .filter(|c| c.kind == KF_CMD_LOG)
                .map(|c| std::ffi::CStr::from_ptr(c.log).to_string_lossy().into_owned())
                .collect();
            assert_eq!(logs, ["growth: 访客飞过"], "日志串必须正好到 NUL 为止,不能带出相邻条目");
            kf_brain_free(b);
        }
    }

    #[test]
    fn visitor_ticket_survives_swift_bridge_and_failure_is_distinct() {
        let token = u32::MAX;
        let pass = cmd_c(&Cmd::Visitor(VisitorK::Pass { token, name: Some("访客".into()), theme: None }));
        assert_eq!((pass.kind, pass.code, pass.token), (KF_CMD_VISITOR, 0, token));
        let dismiss = cmd_c(&Cmd::Visitor(VisitorK::Dismiss { token }));
        assert_eq!((dismiss.kind, dismiss.code, dismiss.token), (KF_CMD_VISITOR, 3, token));
        let landed = cmd_c(&Cmd::Visitor(VisitorK::Landed));
        assert_eq!((landed.kind, landed.code), (KF_CMD_VISITOR, 4));
        let mut reply = KfEvent { kind: KF_EV_VISITOR_SETTLED, token, flag0: 1, ..Default::default() };
        assert_eq!(unsafe { event_back(&reply) }, Some(Ev::VisitorSettled { token, tagged: true }));
        reply.flag1 = 1;
        assert_eq!(unsafe { event_back(&reply) }, Some(Ev::VisitorFailed { token }));
    }

    #[test]
    fn text_fields_truncate_on_char_boundary() {
        let c = cmd_c(&Cmd::Visitor(VisitorK::Pass { token: 29, name: Some("翠鸟".repeat(40)), theme: Some("x".repeat(100)) }));
        let name = std::str::from_utf8(&c.name[..c.name.len() - 1]).expect("NUL 填充后仍是合法 UTF-8");
        assert!(name.chars().count() < 40 && name.starts_with("翠鸟"));
        let theme = c.theme.iter().position(|b| *b == 0).expect("有结尾 NUL");
        assert_eq!(theme, 39);
        // 恰好装得下
        let c = cmd_c(&Cmd::Toast(ToastK::Visit("翠鸟-A001".into())));
        let end = c.name.iter().position(|b| *b == 0).expect("有结尾 NUL");
        assert_eq!(&c.name[..end], "翠鸟-A001".as_bytes());
    }

    #[test]
    fn growth_round_trips_through_the_c_struct() {
        let g = GrowthState::new(95, 3, Some(1_000), None, 20_027, 12);
        let c = growth_c(&g);
        assert_eq!((c.intimacy, c.hatch_count, c.last_feed_ms, c.has_feed, c.has_pet, c.day, c.day_gain), (95, 3, 1_000, 1, 0, 20_027, 12));
        assert_eq!(growth_back(&c), g);
    }

    #[test]
    fn every_command_has_a_distinct_kind_code() {
        let cmds = [
            Cmd::Move(brain::MoveSpec { from: brain::Point::ZERO, to: brain::Point::ZERO, dur_ms: 10, path: PathK::Flight }),
            Cmd::Teleport(brain::Point::ZERO),
            Cmd::CancelMove,
            Cmd::Anim(brain::Anim::Fly),
            Cmd::Face(true),
            Cmd::Sound,
            Cmd::StopSounds,
            Cmd::Mute(true),
            Cmd::Effect(Fx::Splash { at: brain::Point::ZERO }),
            Cmd::DropPoop { at: brain::Point::ZERO },
            Cmd::PeckCrack { at: brain::Point::ZERO },
            Cmd::BranchShow { feet: brain::Point::ZERO },
            Cmd::TrackWindow { id: Some(9) },
            Cmd::QueryPerch { token: 1 },
            Cmd::QueryOcclusion { token: 2, at: brain::Point::ZERO },
            Cmd::Cue(CueK::DndEnter),
            Cmd::Growth(GrowthState::new(0, 0, None, None, 0, 0)),
            Cmd::LanSendPeep,
            Cmd::Visitor(VisitorK::ChildFlight { from: brain::Point::ZERO }),
            Cmd::Toast(ToastK::FishGift("x".into())),
            Cmd::Log(c"m"),
        ];
        let codes: Vec<i32> = cmds.iter().map(|c| cmd_c(c).kind).collect();
        assert_eq!(codes, (0..=20).collect::<Vec<i32>>(), "命令码必须连续且与声明顺序一致");
        assert_eq!(cmd_c(&cmds[0]).arg, 1, "飞行轨迹码");
        assert_eq!(cmd_c(&cmds[3]).code, 2, "fly 的动画码");
        assert_eq!(cmd_c(&cmds[12]).has_win, 1);
        assert_eq!(cmd_c(&cmds[12]).win, 9);
        assert_eq!(cmd_c(&Cmd::TrackWindow { id: None }).has_win, 0);
    }
}
