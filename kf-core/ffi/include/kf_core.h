/*
 * kf-core 的 C ABI 头 —— macOS 的 SwiftPM 目标(Sources 里的 kf-core/ffi)把它编成 clang module。
 *
 * 与 kf-core/src/ffi.rs 一一对应(函数名由 tools/check_ffi.sh 双向核对;结构体字段顺序、类型都不能单边改)。
 * 约定见 ffi.rs 文件头:null 入参按空串 / 空处理;函数返回的字符串用 kf_string_free 释放;
 * "没有值" = 返回 null 或 -1(KF_NONE);布尔是 int32_t 的 0 / 1;Option<i64> 时间戳用 has_xxx + 数值传。
 */
#ifndef KF_CORE_H
#define KF_CORE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* "没有值"的整数哨兵(天气档位等)。用 enum 而不是 #define:带括号的宏 Swift 不一定导入成常量。 */
enum { KF_NONE = -1 };

/* ---- 通用 ---- */

/* 核心版本号(UTF-8,静态串,不释放)。 */
const char *kf_core_version(void);

/* 释放核心返回的字符串。p 可为 NULL。 */
void kf_string_free(char *p);

/* ---- 版本比较 ---- */

/* tag(vX.Y.Z)是否比 current 新:逐段数值比较,最多 4 段,解析失败按 0(保守)。 */
int32_t kf_version_is_newer(const char *tag, const char *current);

/* ---- 昼夜节律 ---- */

typedef struct KfDayFactors {
    double overall;
    double sing;
    double fish;
    double dart;
    double sun;
} KfDayFactors;

/* 天气权重系数(全 1 = 不干预)。 */
typedef struct KfWxFactors {
    double overall;
    double fly;
    double fish;
    double sing;
    double dart;
    double watch;
    double sun;
    double perch;
    double walk;
} KfWxFactors;

/* think 的权重带布局。widths 顺序:fly fish sing dart watch sun peck perch poop。 */
typedef struct KfThinkBands {
    int32_t idle_band;
    int32_t walk_end;
    double k;
    double widths[9];
    double sleep_share;
} KfThinkBands;

void kf_rhythm_day_factors(int32_t hour, KfDayFactors *out);

/* weather 可为 NULL(不干预);activity 取 0–1(NaN 按 0)。 */
void kf_rhythm_think_bands(double activity, int32_t hour, const KfWxFactors *weather, KfThinkBands *out);

/* out[0] = 下限秒数,out[1] = 上限秒数。 */
void kf_rhythm_nap_seconds(int32_t hour, double *out);

/* ---- 天气 ---- */

/* 天气档位的整数编码(顺序即协议,新增只能追加):
 * 0 sunny 1 overcast 2 rainLight 3 rainHeavy 4 thunder 5 snowLight 6 snowHeavy
 * 7 fog 8 wind 9 hot 10 cold;KF_NONE = 没有主档。 */
int32_t kf_weather_from_open_meteo(int64_t code, double wind_speed);
int32_t kf_weather_from_qweather(int64_t code, int64_t wind_scale);
int32_t kf_weather_merge(int32_t a, int32_t b);
int32_t kf_weather_severity(int32_t kind);

/* has_temp 为 0 时 hot / cold 都写 0。 */
void kf_weather_temp_flags(double temp_c, int32_t has_temp, int32_t *hot, int32_t *cold);
void kf_weather_factors(int32_t kind, int32_t hot, int32_t cold, KfWxFactors *out);

/* 和风新版 API:专属 *.qweatherapi.com(必须是子域,大小写不敏感)。 */
int32_t kf_weather_qw_is_new_api(const char *host);

/* 剥协议前缀 / 空白;清洗后仍非法返回 NULL。返回值用 kf_string_free 释放。 */
char *kf_weather_sanitized_host(const char *raw);

/* 刷新周期:成功 30 分钟,失败 5 分钟。 */
int64_t kf_weather_next_interval_ms(int32_t succeeded);

/* ---- 成长 ---- */

/* 0–19 陌生 / 20–39 相识 / 40–59 熟悉 / 60–79 亲近 / 80–99 亲密 / 100 缘定一生。 */
int32_t kf_growth_stage_of(int64_t intimacy);
double kf_growth_affection_chance(int32_t stage);

/* 托盘状态行;zh 非 0 为中文。返回值用 kf_string_free 释放。 */
char *kf_growth_menu_title(int64_t intimacy, int64_t hatch_count, int32_t zh);

/* 冷却判定(has_last 为 0 表示从未)。时钟回拨不锁死。 */
int32_t kf_growth_feed_allowed(int64_t now_ms, int32_t has_last, int64_t last_ms);
int32_t kf_growth_pet_allowed(int64_t now_ms, int32_t has_last, int64_t last_ms);
int64_t kf_growth_cap_effective(int64_t n, int64_t day_gain);
int64_t kf_growth_daily_cap(void);
int64_t kf_growth_feed_gain(void);
int64_t kf_growth_feed_cooldown_ms(void);
int64_t kf_growth_pet_cooldown_ms(void);

/* ---- 局域网小鸟 ---- */

typedef struct KfLanMsg {
    char *type;   /* 消息类型 */
    char *name;   /* 对方代号 */
    char *mid;    /* 机器指纹哈希(仅 HELLO 携带,否则为空串) */
    char *token;  /* 身份令牌 */
    char *theme;  /* 对方皮肤主题(仅 HELLO 携带,否则为空串) */
} KfLanMsg;

/* 编码:返回带结尾换行的 JSON 行;类型不在白名单或超 1 KB 返回 NULL。用 kf_string_free 释放。 */
char *kf_lan_encode(const char *kind, const char *name, const char *mid, const char *token, const char *theme);

/* 解码一行(不含结尾换行):成功返回 1 并填充 out(用 kf_lan_msg_free 释放);拒绝返回 0。 */
int32_t kf_lan_decode(const char *line, KfLanMsg *out);
void kf_lan_msg_free(KfLanMsg *msg);

/* 随机代号 翠鸟-XXXX(取 n 的低 16 位)。用 kf_string_free 释放。 */
char *kf_lan_codename(uint32_t n);
int32_t kf_lan_types_count(void);
/* 按下标取消息类型名(0 起,越界返回 NULL)。静态串,不释放。 */
const char *kf_lan_type_at(int32_t index);

/* 串门冷却剩余分钟(0 = 可串 / 过期;剩不足 1 分按 1 计)。 */
int32_t kf_lan_visit_cd_from_elapsed(double elapsed_s);
int32_t kf_lan_visit_cd_min(int64_t now_ms, int32_t has_last, int64_t last_ms);
int32_t kf_lan_visit_allowed(int64_t now_ms, int32_t has_last, int64_t last_ms);
int32_t kf_lan_answer_cd_ok(int64_t now_ms, int32_t has_last, int64_t last_ms);

int32_t kf_lan_theme_valid(const char *theme);

/* 访客皮肤:候选在白名单内用它,否则回退 local。用 kf_string_free 释放。 */
char *kf_lan_visitor_theme(const char *candidate, const char *local);

/* 机器指纹哈希(FNV-1a 64,16 位十六进制)。用 kf_string_free 释放。 */
char *kf_lan_machine_hash(const char *source);

#ifdef __cplusplus
}
#endif

#endif /* KF_CORE_H */
