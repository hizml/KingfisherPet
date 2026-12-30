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

/* 仅允许和风天气的服务域名。清洗后仍非法返回 NULL。返回值用 kf_string_free 释放。 */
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

/* ---- 脑(行为状态机)----
 *
 * 驱动方式:壳报告事件 kf_brain_event / 按节拍推进 kf_brain_tick,每次调用后用 kf_brain_take 取走命令再执行。
 * 坐标一律"y 向下、原点在鸟所在屏左上角、单位逻辑点";KfPoint 表示鸟窗时指它的左上角。
 * 枚举编码都是"声明顺序即协议",新增只能追加。
 */

typedef struct KfBrain KfBrain;

typedef struct KfPoint { double x; double y; } KfPoint;
typedef struct KfRect { double x; double y; double w; double h; } KfRect;
typedef struct KfScreen { double w; double h; KfRect visible; } KfScreen;

/* KfWorld.flags */
enum { KF_SET_PECK_SCREEN = 1, KF_SET_LAN_ENABLED = 2, KF_SET_LAN_DUET = 4 };

/* 平台事实快照。每次 event / tick 都要给。 */
typedef struct KfWorld {
    KfScreen screen;      /* 鸟所在屏:全屏尺寸 + 工作区 */
    KfPoint origin;       /* 鸟窗当前左上角 */
    KfPoint cursor;       /* 鼠标位置 */
    int32_t hour;         /* 本地小时 0–23 */
    int64_t today;        /* 本地日期序号(自 1970-01-01 起的天数,按本地时区) */
    double activity;      /* 活跃度 0–1 */
    double speed;         /* 动画速度 */
    int32_t flags;        /* KF_SET_* */
    int32_t has_perched;  /* 被跟踪窗口的矩形是否有效(0 = 没在跟踪 / 窗口没了) */
    KfRect perched;       /* 被跟踪窗口的当前矩形 */
    int64_t unix_ms;      /* 持久化冷却的时间戳，单位毫秒 */
} KfWorld;

/* 事件种类 */
enum {
    KF_EV_LAUNCH = 0, KF_EV_CLICK, KF_EV_DRAG_BEGIN, KF_EV_DRAG_MOVE, KF_EV_DRAG_END, KF_EV_MENU, KF_EV_DEV,
    KF_EV_PERCH_FOUND, KF_EV_OCCLUSION, KF_EV_VISITOR_SETTLED, KF_EV_WEATHER, KF_EV_USER_AWAY, KF_EV_USER_BACK,
    KF_EV_DND, KF_EV_SCREEN_CHANGED, KF_EV_LAN_PEEP, KF_EV_LAN_VISIT, KF_EV_LAN_FISH, KF_EV_LAN_DEPART,
    KF_EV_FORCE_IDLE
};
/* KF_EV_MENU 的 arg0，7 保留 */
enum { KF_MENU_CALL_OVER = 0, KF_MENU_FISH, KF_MENU_SING, KF_MENU_FEED, KF_MENU_PERCH, KF_MENU_PECK,
       KF_MENU_TOGGLE_VISIBILITY, KF_MENU_MISS = 8,
       KF_MENU_SCENE_SUN, KF_MENU_SCENE_RAIN, KF_MENU_SCENE_SHAKE, KF_MENU_SCENE_SNOW, KF_MENU_SCENE_FORAGE, KF_MENU_SCENE_PUFF, KF_MENU_SCENE_SLEEP, KF_MENU_SCENE_VISITOR, KF_MENU_SCENE_POOP };
/* KF_EV_DEV 的 arg0 */
enum { KF_DEV_VISITOR = 0, KF_DEV_VISIT, KF_DEV_HATCH, KF_DEV_FORAGE, KF_DEV_HIDE, KF_DEV_SHAKE, KF_DEV_SHIVER,
       KF_DEV_PUFF, KF_DEV_SLEEP, KF_DEV_SUN, KF_DEV_POOP, KF_DEV_FISH, KF_DEV_FEED };
/* 动画码(KF_CMD_ANIM 的 code) */
enum { KF_ANIM_IDLE = 0, KF_ANIM_WALK, KF_ANIM_FLY, KF_ANIM_HOVER, KF_ANIM_DIVE, KF_ANIM_FLY_FISH, KF_ANIM_EAT,
       KF_ANIM_SING, KF_ANIM_WATCH, KF_ANIM_SUN, KF_ANIM_SLEEP, KF_ANIM_HAPPY, KF_ANIM_EGG, KF_ANIM_DEAD,
       KF_ANIM_POOP, KF_ANIM_PECK, KF_ANIM_HIDE, KF_ANIM_SHAKE, KF_ANIM_PUFF, KF_ANIM_SHIVER, KF_ANIM_FORAGE,
       KF_ANIM_MISS };

/* 事件:一个够装所有种类的扁平结构,各字段按种类取义(不用到的忽略)。 */
typedef struct KfEvent {
    int32_t kind;
    int32_t arg0;          /* MENU / DEV:动作码 */
    int32_t flag0;         /* LAUNCH:有记住的位置;USER_AWAY:系统睡眠;DND:进入;VISITOR_SETTLED:是邻居串门;
                              PERCH_FOUND:有窗口;OCCLUSION:前面有窗口;WEATHER:有快照 */
    int32_t flag1;         /* VISITOR_SETTLED:舞台失败;DND:鸟显示着才恢复;DRAG_END:表面是窗口;WEATHER:热 */
    int32_t flag2;         /* DRAG_END:悬空;WEATHER:冷 */
    int32_t weather_main;  /* WEATHER:主档编码(同 kf_weather_* 的档位码) */
    int32_t n_alerts;      /* WEATHER:预警个数(最多记 8 个) */
    uint32_t token;        /* PERCH_FOUND / OCCLUSION / VISITOR_SETTLED:原样返回查询或访客编号 */
    uint64_t win;          /* DRAG_END:表面窗口;PERCH_FOUND:窗口 */
    uint64_t win1;         /* OCCLUSION:最前面的窗口 */
    KfPoint p0;            /* LAUNCH:记住的位置;DRAG_MOVE / DRAG_END:鸟窗左上角;OCCLUSION:查询点 */
    KfPoint p1;
    double d0;             /* DRAG_END:离脚最近的可踩表面的 y */
    double d1;
    KfRect rect;           /* DRAG_END / PERCH_FOUND:窗口矩形 */
    int64_t alerts[8];     /* WEATHER:预警 ID 的哈希 */
    const char *text0;     /* LAN_VISIT / LAN_FISH:邻居代号;LAN_VISIT 的皮肤在 text1。可为 NULL。 */
    const char *text1;
} KfEvent;

typedef struct KfGrowth {
    int64_t intimacy;
    int64_t hatch_count;
    int64_t last_feed_ms;  /* has_feed 为 0 时无意义 */
    int64_t last_pet_ms;   /* has_pet 为 0 时无意义 */
    int64_t day;           /* 本地日期序号 */
    int64_t day_gain;      /* 当日已获取 */
    int32_t has_feed;
    int32_t has_pet;
} KfGrowth;

/* 命令种类 */
enum {
    KF_CMD_MOVE = 0, KF_CMD_TELEPORT, KF_CMD_CANCEL_MOVE, KF_CMD_ANIM, KF_CMD_FACE, KF_CMD_SOUND, KF_CMD_STOP_SOUNDS,
    KF_CMD_MUTE, KF_CMD_EFFECT, KF_CMD_DROP_POOP, KF_CMD_PECK_CRACK, KF_CMD_BRANCH_SHOW, KF_CMD_TRACK_WINDOW,
    KF_CMD_QUERY_PERCH, KF_CMD_QUERY_OCCLUSION, KF_CMD_CUE, KF_CMD_GROWTH, KF_CMD_LAN_SEND_PEEP, KF_CMD_VISITOR,
    KF_CMD_TOAST, KF_CMD_LOG
};
/* KF_CMD_EFFECT 的 code */
enum { KF_FX_SPLASH = 0, KF_FX_DROPLETS, KF_FX_RAIN, KF_FX_SNOW, KF_FX_SUN, KF_FX_NOTES, KF_FX_MOOD, KF_FX_ZZZ, KF_FX_ZZZ_CLEAR };
/* KF_FX_MOOD 的 arg */
enum { KF_MOOD_SNOWFLAKE = 0, KF_MOOD_ANGER };
/* KF_CMD_CUE 的 code:成套的舞台指令,各壳按自己的窗口体系实现,两端逐条对应 */
enum { KF_CUE_HATCH = 0, KF_CUE_RETURN, KF_CUE_HIDDEN, KF_CUE_AWAY, KF_CUE_DND_ENTER, KF_CUE_DND_EXIT, KF_CUE_RESUME_FRAMES };
/* KF_CMD_VISITOR 的 code */
enum { KF_VISITOR_PASS = 0, KF_VISITOR_EGG_WOBBLE, KF_VISITOR_CHILD_FLIGHT, KF_VISITOR_DISMISS, KF_VISITOR_LANDED };
/* KF_CMD_TOAST 的 code */
enum { KF_TOAST_VISIT = 0, KF_TOAST_FISH_GIFT };
/* kf_brain_flags 的位 */
enum {
    KF_FLAG_ON_SCREEN = 1, KF_FLAG_USER_SLEEPING = 2, KF_FLAG_DND = 4, KF_FLAG_BUSY = 8, KF_FLAG_RESTING = 16,
    KF_FLAG_DRAGGING = 32, KF_FLAG_ON_WINDOW = 64, KF_FLAG_FACING_RIGHT = 128, KF_FLAG_MOVING = 256,
    /* 脑现在需要壳给它节拍;false 时壳应停掉执行器定时器(零空转)。每次处理完命令后查一次。 */
    KF_FLAG_WANTS_TICK = 512
};

typedef struct KfCommand {
    int32_t kind;
    int32_t code;          /* ANIM:动画码;EFFECT:特效码;CUE:舞台码;VISITOR:演出码;TOAST:气泡码;MUTE:是否静音;FACE:是否朝右 */
    int32_t arg;           /* MOVE:轨迹(0 直线 / 1 飞行);EFFECT:Mood 码 */
    uint32_t token;        /* QUERY_* / VISITOR_PASS:回答时原样带回；VISITOR_DISMISS:待取消的场次 */
    int32_t has_win;       /* TRACK_WINDOW:是否有窗口(0 = 停止跟踪) */
    uint64_t win;          /* TRACK_WINDOW:窗口 */
    KfPoint from;          /* MOVE:起点 */
    KfPoint at;            /* MOVE:终点;TELEPORT:目标;其余特效 / 排泄 / 裂纹 / 树枝 / 蛋:位置;
                              NOTES:相对鸟窗左上角的偏移;QUERY_OCCLUSION:查询点 */
    int64_t dur_ms;        /* MOVE:时长(已按动画速度缩放);SUN:时长 */
    KfGrowth growth;       /* GROWTH:成长状态 */
    char name[48];         /* VISITOR / TOAST:邻居代号(UTF-8,NUL 填充;空 = 无) */
    char theme[40];        /* VISITOR:对方皮肤(空 = 用本机) */
    const char *log;       /* LOG:静态串,不释放 */
} KfCommand;

/* 建一个脑;用完 kf_brain_free 释放。 */
KfBrain *kf_brain_new(uint64_t seed);
void kf_brain_free(KfBrain *brain);

/* 喂一个事件。返回 1 = 已处理,0 = 种类或参数不认识(已忽略)。 */
int32_t kf_brain_event(KfBrain *brain, const KfEvent *ev, int64_t now_ms, const KfWorld *world);
/* 推进一格。 */
void kf_brain_tick(KfBrain *brain, int64_t now_ms, const KfWorld *world);
/* 取走命令:最多写 cap 条到 buf,返回写入条数,剩下的留到下次。buf 为 NULL 时只返回目前攒了多少条。 */
int32_t kf_brain_take(KfBrain *brain, KfCommand *buf, int32_t cap);

KfGrowth kf_brain_growth(const KfBrain *brain);
void kf_brain_set_growth(KfBrain *brain, const KfGrowth *g);            /* 启动前灌入持久化状态 */
void kf_brain_override_growth(KfBrain *brain, const KfGrowth *g);       /* 直接改写(开发测试菜单) */
int64_t kf_brain_growth_add(KfBrain *brain, int64_t n, int32_t bypass); /* 直接加分;返回实际生效分 */
int32_t kf_brain_anim(const KfBrain *brain);                             /* 当前动画码 */
int32_t kf_brain_flags(const KfBrain *brain);                            /* KF_FLAG_* 的按位或 */

/* 移动轨迹上进度 t 对应的位置:壳按帧调用它插值(path 0 = 直线,1 = 飞行)。t ≥ 1 精确返回终点。 */
KfPoint kf_path_point(KfPoint from, KfPoint to, int32_t path, int64_t dur_ms, double t);

#ifdef __cplusplus
}
#endif

#endif /* KF_CORE_H */
