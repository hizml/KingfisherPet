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
fn s(p: *const c_char) -> String {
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

fn to_wx(w: *const KfWxFactors) -> Option<weather::WeatherFactors> {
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

#[no_mangle]
pub extern "C" fn kf_version_is_newer(tag: *const c_char, current: *const c_char) -> c_int {
    guarded!(0, flag(version::is_newer(&s(tag), &s(current))))
}

// ---- 昼夜节律 ----

#[no_mangle]
pub extern "C" fn kf_rhythm_day_factors(hour: i32, out: *mut KfDayFactors) {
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

#[no_mangle]
pub extern "C" fn kf_rhythm_think_bands(
    activity: f64,
    hour: i32,
    weather: *const KfWxFactors,
    out: *mut KfThinkBands,
) {
    if out.is_null() {
        return;
    }
    let b = guarded!(None, Some(rhythm::think_bands(activity, hour, to_wx(weather))));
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

#[no_mangle]
pub extern "C" fn kf_rhythm_nap_seconds(hour: i32, out: *mut c_double) {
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

#[no_mangle]
pub extern "C" fn kf_weather_temp_flags(temp_c: f64, has_temp: i32, hot: *mut i32, cold: *mut i32) {
    if hot.is_null() || cold.is_null() {
        return;
    }
    let (h, c) = weather::temp_flags(if has_temp != 0 { Some(temp_c) } else { None });
    unsafe {
        *hot = flag(h);
        *cold = flag(c);
    }
}

#[no_mangle]
pub extern "C" fn kf_weather_factors(kind: i32, hot: i32, cold: i32, out: *mut KfWxFactors) {
    if out.is_null() {
        return;
    }
    if let Some(k) = WeatherKind::from_code(kind) {
        let f = weather::factors(k, hot != 0, cold != 0);
        unsafe { *out = from_wx(f) };
    }
}

#[no_mangle]
pub extern "C" fn kf_weather_qw_is_new_api(host: *const c_char) -> c_int {
    guarded!(0, flag(weather::qw_is_new_api(&s(host))))
}

/// 返回的字符串用 `kf_string_free` 释放;清洗后仍非法 → null。
#[no_mangle]
pub extern "C" fn kf_weather_sanitized_host(raw: *const c_char) -> *mut c_char {
    guarded!(std::ptr::null_mut(), weather::sanitized_host(&s(raw)).map_or(std::ptr::null_mut(), out_str))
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
    if stage < 0 || stage > 255 {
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
#[no_mangle]
pub extern "C" fn kf_lan_encode(
    kind: *const c_char,
    name: *const c_char,
    mid: *const c_char,
    token: *const c_char,
    theme: *const c_char,
) -> *mut c_char {
    guarded!(std::ptr::null_mut(), {
        let msg = lan::LanMsg {
            kind: s(kind),
            name: s(name),
            mid: s(mid),
            token: s(token),
            theme: s(theme),
        };
        lan::encode(&msg).map_or(std::ptr::null_mut(), out_str)
    })
}

/// 解码一行(不含结尾换行)。成功返回 1 并填充 `out`(各字段需用 `kf_lan_msg_free` 释放);拒绝返回 0,不动 `out`。
#[no_mangle]
pub extern "C" fn kf_lan_decode(line: *const c_char, out: *mut KfLanMsg) -> c_int {
    if out.is_null() {
        return 0;
    }
    guarded!(0, {
        match lan::decode(&s(line)) {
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

#[no_mangle]
pub extern "C" fn kf_lan_theme_valid(theme: *const c_char) -> c_int {
    flag(lan::theme_valid(&s(theme)))
}

/// 返回的字符串用 `kf_string_free` 释放。
#[no_mangle]
pub extern "C" fn kf_lan_visitor_theme(candidate: *const c_char, local: *const c_char) -> *mut c_char {
    out_str(lan::visitor_theme(&s(candidate), &s(local)))
}

/// 机器指纹哈希(16 位十六进制;`source` 是壳提供的稳定标识)。用 `kf_string_free` 释放。
#[no_mangle]
pub extern "C" fn kf_lan_machine_hash(source: *const c_char) -> *mut c_char {
    out_str(lan::machine_hash(&s(source)))
}
