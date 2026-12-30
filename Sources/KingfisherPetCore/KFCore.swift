import Foundation
import CKFCore

/// kf-core(Rust 核心)的 Swift 侧薄封装:裸指针 → Swift 类型。
///
/// 业务代码只认这一层。这里不做任何判断——判断都在 Rust 里,Mac 与 Windows 共用同一份
/// (设计稿见 docs/PLAN-kf-core.md)。核心返回的字符串在这里转成 String 并释放,调用方不碰指针。
public enum KFCore {

    // MARK: - 通用

    /// 核心版本号(诊断信息里打印)
    static var version: String { String(cString: kf_core_version()) }

    /// 取走核心返回的字符串;核心给 null 即 nil
    private static func take(_ p: UnsafeMutablePointer<CChar>?) -> String? {
        guard let p else { return nil }
        defer { kf_string_free(p) }
        return String(cString: p)
    }

    private static func flag(_ b: Bool) -> Int32 { b ? 1 : 0 }

    /// "没有值"的整数哨兵(与头文件的 KF_NONE 同值)
    static let none: Int32 = -1

    // MARK: - 版本比较(检查更新)

    /// tag(vX.Y.Z)是否比 current 新
    static func isNewer(_ tag: String, than current: String) -> Bool {
        kf_version_is_newer(tag, current) != 0
    }

    // MARK: - 昼夜节律

    struct DayFactors: Equatable {
        var overall: Double
        var sing: Double
        var fish: Double
        var dart: Double
        var sun: Double
    }

    /// 天气权重系数(全 1 = 不干预)
    struct WxFactors: Equatable {
        var overall: Double
        var fly: Double
        var fish: Double
        var sing: Double
        var dart: Double
        var watch: Double
        var sun: Double
        var perch: Double
        var walk: Double

        static let neutral = WxFactors(overall: 1, fly: 1, fish: 1, sing: 1, dart: 1,
                                       watch: 1, sun: 1, perch: 1, walk: 1)

        var c: KfWxFactors {
            KfWxFactors(overall: overall, fly: fly, fish: fish, sing: sing, dart: dart,
                        watch: watch, sun: sun, perch: perch, walk: walk)
        }

        static func from(_ c: KfWxFactors) -> WxFactors {
            WxFactors(overall: c.overall, fly: c.fly, fish: c.fish, sing: c.sing, dart: c.dart,
                      watch: c.watch, sun: c.sun, perch: c.perch, walk: c.walk)
        }
    }

    /// think 的权重带布局。widths 顺序:fly fish sing dart watch sun peck perch poop
    struct ThinkBands {
        var idleBand: Int
        var walkEnd: Int
        var k: Double
        var widths: [Double]
        var sleepShare: Double
    }

    static func dayFactors(hour: Int) -> DayFactors {
        var f = KfDayFactors()
        kf_rhythm_day_factors(Int32(hour), &f)
        return DayFactors(overall: f.overall, sing: f.sing, fish: f.fish, dart: f.dart, sun: f.sun)
    }

    static func thinkBands(activity: Double, hour: Int, weather: WxFactors?) -> ThinkBands {
        var b = KfThinkBands()
        if var w = weather?.c {
            kf_rhythm_think_bands(activity, Int32(hour), &w, &b)
        } else {
            kf_rhythm_think_bands(activity, Int32(hour), nil, &b)
        }
        // C 的定长数组导入后是 9 元组,按字节重绑成 [Double]
        let widths: [Double] = withUnsafeBytes(of: &b.widths) { Array($0.bindMemory(to: Double.self)) }
        return ThinkBands(idleBand: Int(b.idle_band), walkEnd: Int(b.walk_end), k: b.k,
                          widths: widths, sleepShare: b.sleep_share)
    }

    /// 打盹时长区间(秒,闭区间)
    static func napSeconds(hour: Int) -> (Double, Double) {
        var out = [Double](repeating: 0, count: 2)
        kf_rhythm_nap_seconds(Int32(hour), &out)
        return (out[0], out[1])
    }

    // MARK: - 天气(档位以整数编码传递,见 WeatherKind.code)

    static func weatherFromOpenMeteo(code: Int, windSpeed: Double) -> Int32 {
        kf_weather_from_open_meteo(Int64(code), windSpeed)
    }

    static func weatherFromQWeather(code: Int, windScale: Int) -> Int32 {
        kf_weather_from_qweather(Int64(code), Int64(windScale))
    }

    static func weatherMerge(_ a: Int32, _ b: Int32) -> Int32 { kf_weather_merge(a, b) }

    static func weatherSeverity(_ kind: Int32) -> Int32 { kf_weather_severity(kind) }

    static func tempFlags(tempC: Double?) -> (hot: Bool, cold: Bool) {
        var hot: Int32 = 0
        var cold: Int32 = 0
        kf_weather_temp_flags(tempC ?? 0, tempC == nil ? 0 : 1, &hot, &cold)
        return (hot != 0, cold != 0)
    }

    static func weatherFactors(kind: Int32, hot: Bool, cold: Bool) -> WxFactors {
        var f = KfWxFactors()
        kf_weather_factors(kind, flag(hot), flag(cold), &f)
        return WxFactors.from(f)
    }

    /// 和风新版 API(专属 *.qweatherapi.com)
    static func qwIsNewAPI(_ host: String) -> Bool { kf_weather_qw_is_new_api(host) != 0 }

    /// 和风 Host 清洗;清洗后仍非法为 nil
    static func sanitizedHost(_ raw: String) -> String? { take(kf_weather_sanitized_host(raw)) }

    /// 刷新周期:成功 30 分钟,失败 5 分钟
    static func nextWeatherIntervalMs(succeeded: Bool) -> Int64 { kf_weather_next_interval_ms(flag(succeeded)) }

    // MARK: - 成长

    static func stageOf(intimacy: Int) -> Int { Int(kf_growth_stage_of(Int64(intimacy))) }

    static func affectionChance(stage: Int) -> Double { kf_growth_affection_chance(Int32(stage)) }

    static func growthMenuTitle(intimacy: Int, hatchCount: Int, zh: Bool) -> String {
        take(kf_growth_menu_title(Int64(intimacy), Int64(hatchCount), flag(zh))) ?? ""
    }

    /// 冷却判定;lastMs 为 nil 表示从未。时钟回拨不锁死。
    static func feedAllowed(nowMs: Int64, lastMs: Int64?) -> Bool {
        kf_growth_feed_allowed(nowMs, lastMs == nil ? 0 : 1, lastMs ?? 0) != 0
    }

    static func petAllowed(nowMs: Int64, lastMs: Int64?) -> Bool {
        kf_growth_pet_allowed(nowMs, lastMs == nil ? 0 : 1, lastMs ?? 0) != 0
    }

    /// 每日上限生效分
    static func capEffective(_ n: Int, dayGain: Int) -> Int {
        Int(kf_growth_cap_effective(Int64(n), Int64(dayGain)))
    }

    static var dailyCap: Int { Int(kf_growth_daily_cap()) }
    static var feedGain: Int { Int(kf_growth_feed_gain()) }
    static var feedCooldownMs: Int64 { kf_growth_feed_cooldown_ms() }
    static var petCooldownMs: Int64 { kf_growth_pet_cooldown_ms() }

    // MARK: - 局域网小鸟

    struct LanMsg {
        var type: String
        var name: String
        var mid: String
        var token: String
        var theme: String
    }

    /// 编码:带结尾换行的 JSON 行;类型不合法或超 1 KB 为 nil
    static func lanEncode(kind: String, name: String, mid: String, token: String, theme: String) -> String? {
        take(kf_lan_encode(kind, name, mid, token, theme))
    }

    /// 解码一行(不含结尾换行);超长 / 坏 JSON / 版本不符 / 类型不在白名单为 nil
    static func lanDecode(_ line: String) -> LanMsg? {
        var m = KfLanMsg()
        guard kf_lan_decode(line, &m) != 0 else { return nil }
        defer { kf_lan_msg_free(&m) }
        func str(_ p: UnsafeMutablePointer<CChar>?) -> String { p.map { String(cString: $0) } ?? "" }
        return LanMsg(type: str(m.type), name: str(m.name), mid: str(m.mid), token: str(m.token), theme: str(m.theme))
    }

    /// 消息类型白名单
    static var lanTypes: [String] {
        (0..<kf_lan_types_count()).compactMap { i in
            kf_lan_type_at(i).map { String(cString: $0) }
        }
    }

    /// 随机代号 翠鸟-XXXX(取 n 的低 16 位)
    static func codename(_ n: UInt32) -> String { take(kf_lan_codename(n)) ?? "" }

    /// 串门冷却剩余分钟(按已过秒数;0 = 可串 / 过期)
    static func visitCdMinutes(elapsed: TimeInterval) -> Int { Int(kf_lan_visit_cd_from_elapsed(elapsed)) }

    static func visitCdMin(nowMs: Int64, lastMs: Int64?) -> Int {
        Int(kf_lan_visit_cd_min(nowMs, lastMs == nil ? 0 : 1, lastMs ?? 0))
    }

    static func visitAllowed(nowMs: Int64, lastMs: Int64?) -> Bool {
        kf_lan_visit_allowed(nowMs, lastMs == nil ? 0 : 1, lastMs ?? 0) != 0
    }

    static func answerCdOk(nowMs: Int64, lastMs: Int64?) -> Bool {
        kf_lan_answer_cd_ok(nowMs, lastMs == nil ? 0 : 1, lastMs ?? 0) != 0
    }

    static func themeValid(_ theme: String) -> Bool { kf_lan_theme_valid(theme) != 0 }

    /// 访客皮肤:候选在白名单内用它,否则回退本机主题
    static func visitorTheme(_ candidate: String, local: String) -> String {
        take(kf_lan_visitor_theme(candidate, local)) ?? local
    }

    /// 机器指纹哈希(FNV-1a 64,16 位十六进制;source 是平台提供的稳定标识,不广播原文)
    static func machineHash(_ source: String) -> String { take(kf_lan_machine_hash(source)) ?? "" }
}

public extension WeatherKind {
    /// kf-core 的整数编码(声明顺序即协议,新增只能追加)
    var code: Int32 {
        switch self {
        case .sunny: return 0
        case .overcast: return 1
        case .rainLight: return 2
        case .rainHeavy: return 3
        case .thunder: return 4
        case .snowLight: return 5
        case .snowHeavy: return 6
        case .fog: return 7
        case .wind: return 8
        case .hot: return 9
        case .cold: return 10
        }
    }

    /// KF_NONE(-1)或其他未知编码 → nil
    init?(code: Int32) {
        guard let kind = WeatherKind.allCases.first(where: { $0.code == code }) else { return nil }
        self = kind
    }
}

// MARK: - 脑(行为状态机)

/// 以下都是脑与壳之间的 Swift 侧类型,与 kf-core 的 `brain` 模块一一对应。
/// 坐标一律"y 向下、原点在鸟所在屏左上角、单位逻辑点";`KFCore.Point` 表示鸟窗时指它的**左上角**。
/// 枚举的整数编码都是"声明顺序即协议"(见 kf_core.h),新增只能追加。
public extension KFCore {

    struct Point: Equatable {
        public var x: Double
        public var y: Double
        public init(x: Double, y: Double) { self.x = x; self.y = y }
        var c: KfPoint { KfPoint(x: x, y: y) }
        init(_ c: KfPoint) { x = c.x; y = c.y }
    }

    struct Rect: Equatable {
        public var x: Double
        public var y: Double
        public var w: Double
        public var h: Double
        public init(x: Double, y: Double, w: Double, h: Double) { self.x = x; self.y = y; self.w = w; self.h = h }
        var c: KfRect { KfRect(x: x, y: y, w: w, h: h) }
        init(_ c: KfRect) { x = c.x; y = c.y; w = c.w; h = c.h }
        public var midX: Double { x + w / 2 }
        public var right: Double { x + w }
        public var bottom: Double { y + h }
        public func contains(_ p: Point) -> Bool { p.x >= x && p.x <= right && p.y >= y && p.y <= bottom }
    }

    /// 鸟所在的屏:全屏尺寸 + 工作区
    struct Screen: Equatable {
        public var w: Double
        public var h: Double
        public var visible: Rect
        /// 工作区底边 = Dock 顶
        public var ground: Double { visible.y + visible.h }
        public init(w: Double, h: Double, visible: Rect) { self.w = w; self.h = h; self.visible = visible }
        var c: KfScreen { KfScreen(w: w, h: h, visible: visible.c) }
    }

    /// 平台事实快照:壳每次 tick / 发事件时提供
    struct World: Equatable {
        public var screen: Screen
        public var origin: Point
        public var cursor: Point
        public var hour: Int
        /// 本地日期序号(自 1970-01-01 起的天数,按本地时区)
        public var today: Int64
        public var unixMs: Int64
        public var activity: Double
        public var speed: Double
        public var peckScreen: Bool
        public var lanEnabled: Bool
        public var lanDuet: Bool
        /// 正在跟踪的窗口的当前矩形
        public var perchedRect: Rect?

        public init(screen: Screen, origin: Point, cursor: Point, hour: Int, today: Int64, unixMs: Int64, activity: Double, speed: Double,
             peckScreen: Bool, lanEnabled: Bool, lanDuet: Bool, perchedRect: Rect?) {
            self.screen = screen
            self.origin = origin
            self.cursor = cursor
            self.hour = hour
            self.today = today
            self.unixMs = unixMs
            self.activity = activity
            self.speed = speed
            self.peckScreen = peckScreen
            self.lanEnabled = lanEnabled
            self.lanDuet = lanDuet
            self.perchedRect = perchedRect
        }

        var c: KfWorld {
            var w = KfWorld()
            w.screen = screen.c
            w.origin = origin.c
            w.cursor = cursor.c
            w.hour = Int32(hour)
            w.today = today
            w.unix_ms = unixMs
            w.activity = activity
            w.speed = speed
            if peckScreen { w.flags |= Int32(KF_SET_PECK_SCREEN) }
            if lanEnabled { w.flags |= Int32(KF_SET_LAN_ENABLED) }
            if lanDuet { w.flags |= Int32(KF_SET_LAN_DUET) }
            if let r = perchedRect { w.has_perched = 1; w.perched = r.c }
            return w
        }
    }

    /// 贴图序列(`sprites.json` 里的状态名)
    enum Anim: Int32, CaseIterable {
        case idle, walk, fly, hover, dive, flyFish, eat, sing, watch, sun, sleep, happy, egg, dead, poop, peck, hide, shake, puff, shiver, forage
        case miss = 21

        package var name: String {
            switch self {
            case .idle: return "idle"
            case .walk: return "walk"
            case .fly: return "fly"
            case .hover: return "hover"
            case .dive: return "dive"
            case .flyFish: return "fly_fish"
            case .eat: return "eat"
            case .sing: return "sing"
            case .watch: return "watch"
            case .sun: return "sun"
            case .sleep: return "sleep"
            case .happy: return "happy"
            case .egg: return "egg"
            case .dead: return "dead"
            case .poop: return "poop"
            case .peck: return "peck"
            case .hide: return "hide"
            case .shake: return "shake"
            case .puff: return "puff"
            case .shiver: return "shiver"
            case .forage: return "forage"
            case .miss: return "miss"
            }
        }
    }

    /// 菜单 / 托盘上的动作
    enum MenuAction: Int32 {
        case callOver, fish, sing, feed, perch, peck, toggleVisibility
        case miss = 8   // KF_MENU_MISS,7 保留
        case sceneSun, sceneRain, sceneShake, sceneSnow, sceneForage, scenePuff, sceneSleep, sceneVisitor, scenePoop
    }

    /// 开发测试菜单的演出触发
    enum DevAction: Int32 {
        case visitor, visit, hatch, forage, hide, shake, shiver, puff, sleep, sun, poop, fish, feed
    }

    /// 壳对"最前面普通窗口"的描述
    struct Perch: Equatable {
        public var id: UInt64
        public var rect: Rect

        public init(id: UInt64, rect: Rect) { self.id = id; self.rect = rect }
    }

    /// 天气快照
    struct WeatherSnap: Equatable {
        public var main: WeatherKind
        public var hot: Bool
        public var cold: Bool
        /// 生效中的预警(用 ID 的哈希表示;脑只拿它判断首现 / 全部解除)
        public var alertIds: [UInt64]

        public init(main: WeatherKind, hot: Bool, cold: Bool, alertIds: [UInt64]) {
            self.main = main
            self.hot = hot
            self.cold = cold
            self.alertIds = alertIds
        }
    }

    enum Mood {
        /// 寒颤
        case snowflake
        /// 炸毛
        case anger
    }

    /// 特效。带 `Point` 的是屏内绝对坐标;`notes(offset:)` 是相对鸟窗左上角的偏移(跟着鸟走)
    enum Effect {
        case splash(Point)
        case droplets
        case rain
        case snow
        case sun(at: Point, durMs: Int64)
        case notes(offset: Point)
        /// 头顶飘符号;`offset` 是符号中心相对鸟窗左上角的偏移
        case mood(Mood, offset: Point)
        case zzz(offset: Point)
        case zzzClear
    }

    /// 成套的舞台指令(涉及多个窗口的顺序动作,执行器逐条实现)
    enum Cue: Int32 {
        case hatch, returnHome, hidden, away, dndEnter, dndExit, resumeFrames
    }

    enum Visitor {
        /// 访客飞过 / 邻居来串门(带 name 即邻居串门)
        case pass(token: UInt32, name: String?, theme: String?)
        case dismiss(UInt32)
        case landed
        case eggWobble(Point)
        case childFlight(Point)
    }

    enum Toast {
        case visit(String)
        case fishGift(String)
    }

    struct Move: Equatable {
        public var from: Point
        public var to: Point
        /// 已按动画速度缩放
        public var durMs: Int64
        public var flight: Bool

        public init(from: Point, to: Point, durMs: Int64, flight: Bool) {
            self.from = from
            self.to = to
            self.durMs = durMs
            self.flight = flight
        }
    }

    /// 成长状态(所有者是脑;壳只负责持久化)
    struct Growth: Equatable {
        public var intimacy: Int
        public var hatchCount: Int
        public var lastFeedMs: Int64?
        public var lastPetMs: Int64?
        /// 本地日期序号
        public var day: Int64
        public var dayGain: Int64

        public init(intimacy: Int, hatchCount: Int = 0, lastFeedMs: Int64? = nil, lastPetMs: Int64? = nil, day: Int64, dayGain: Int64 = 0) {
            self.intimacy = intimacy
            self.hatchCount = hatchCount
            self.lastFeedMs = lastFeedMs
            self.lastPetMs = lastPetMs
            self.day = day
            self.dayGain = dayGain
        }

        init(_ c: KfGrowth) {
            intimacy = Int(c.intimacy)
            hatchCount = Int(c.hatch_count)
            lastFeedMs = c.has_feed != 0 ? c.last_feed_ms : nil
            lastPetMs = c.has_pet != 0 ? c.last_pet_ms : nil
            day = c.day
            dayGain = c.day_gain
        }

        var c: KfGrowth {
            var g = KfGrowth()
            g.intimacy = Int64(intimacy)
            g.hatch_count = Int64(hatchCount)
            g.last_feed_ms = lastFeedMs ?? 0
            g.has_feed = lastFeedMs == nil ? 0 : 1
            g.last_pet_ms = lastPetMs ?? 0
            g.has_pet = lastPetMs == nil ? 0 : 1
            g.day = day
            g.day_gain = dayGain
            return g
        }

        /// 档位 0–5:陌生 / 相识 / 熟悉 / 亲近 / 亲密 / 缘定一生
        public var stage: Int { KFCore.stageOf(intimacy: intimacy) }
    }

    enum Command {
        case move(Move)
        case teleport(Point)
        case cancelMove
        case anim(Anim)
        case face(Bool)
        case sound
        case stopSounds
        case mute(Bool)
        case effect(Effect)
        case dropPoop(Point)
        case peckCrack(Point)
        case branchShow(feet: Point)
        case trackWindow(UInt64?)
        case queryPerch(token: UInt32)
        case queryOcclusion(token: UInt32, at: Point)
        case cue(Cue)
        case growth(Growth)
        case lanSendPeep
        case visitor(Visitor)
        case toast(Toast)
        case log(String)

        init(_ c: KfCommand) {
            switch Int(c.kind) {
            case KF_CMD_MOVE:
                self = .move(Move(from: Point(c.from), to: Point(c.at), durMs: c.dur_ms, flight: c.arg == 1))
            case KF_CMD_TELEPORT:
                self = .teleport(Point(c.at))
            case KF_CMD_CANCEL_MOVE:
                self = .cancelMove
            case KF_CMD_ANIM:
                self = .anim(Anim(rawValue: c.code) ?? .idle)
            case KF_CMD_FACE:
                self = .face(c.code != 0)
            case KF_CMD_SOUND:
                self = .sound
            case KF_CMD_STOP_SOUNDS:
                self = .stopSounds
            case KF_CMD_MUTE:
                self = .mute(c.code != 0)
            case KF_CMD_EFFECT:
                self = .effect(Self.effect(c))
            case KF_CMD_DROP_POOP:
                self = .dropPoop(Point(c.at))
            case KF_CMD_PECK_CRACK:
                self = .peckCrack(Point(c.at))
            case KF_CMD_BRANCH_SHOW:
                self = .branchShow(feet: Point(c.at))
            case KF_CMD_TRACK_WINDOW:
                self = .trackWindow(c.has_win != 0 ? c.win : nil)
            case KF_CMD_QUERY_PERCH:
                self = .queryPerch(token: c.token)
            case KF_CMD_QUERY_OCCLUSION:
                self = .queryOcclusion(token: c.token, at: Point(c.at))
            case KF_CMD_CUE:
                self = .cue(Cue(rawValue: c.code) ?? .resumeFrames)
            case KF_CMD_GROWTH:
                self = .growth(Growth(c.growth))
            case KF_CMD_LAN_SEND_PEEP:
                self = .lanSendPeep
            case KF_CMD_VISITOR:
                switch c.code {
                case 0:
                    let name = Self.text(c.name)
                    let theme = Self.text(c.theme)
                    self = .visitor(.pass(token: c.token, name: name.isEmpty ? nil : name, theme: theme.isEmpty ? nil : theme))
                case 1:
                    self = .visitor(.eggWobble(Point(c.at)))
                case 3: self = .visitor(.dismiss(c.token))
                case 4: self = .visitor(.landed)
                default:
                    self = .visitor(.childFlight(Point(c.at)))
                }
            case KF_CMD_TOAST:
                let name = Self.text(c.name)
                self = .toast(c.code == 0 ? .visit(name) : .fishGift(name))
            case KF_CMD_LOG:
                self = .log(c.log.map { String(cString: $0) } ?? "")
            default:
                // 不认识的命令码(核心比壳新):按空操作处理,不崩
                self = .log("")
            }
        }

        private static func effect(_ c: KfCommand) -> Effect {
            switch c.code {
            case 0: return .splash(Point(c.at))
            case 1: return .droplets
            case 2: return .rain
            case 3: return .snow
            case 4: return .sun(at: Point(c.at), durMs: c.dur_ms)
            case 5: return .notes(offset: Point(c.at))
            case 6: return .mood(c.arg == 0 ? .snowflake : .anger, offset: Point(c.at))
            case 7: return .zzz(offset: Point(c.at))
            default: return .zzzClear
            }
        }

        /// 排障日志用的简短描述(执行器在 KF_TRACE=1 时每条命令记一行,和事件行对账用)
        var trace: String {
            func p(_ p: Point) -> String { "(\(Int(p.x)),\(Int(p.y)))" }
            switch self {
            case .move(let m): return "move \(m.flight ? "fly" : "line") \(p(m.from))→\(p(m.to)) \(m.durMs)ms"
            case .teleport(let at): return "teleport \(p(at))"
            case .cancelMove: return "cancelMove"
            case .anim(let a): return "anim \(a.name)"
            case .face(let right): return "face \(right ? "right" : "left")"
            case .sound: return "sound"
            case .stopSounds: return "stopSounds"
            case .mute(let on): return "mute \(on)"
            case .effect(let e):
                switch e {
                case .splash(let at): return "fx splash \(p(at))"
                case .droplets: return "fx droplets"
                case .rain: return "fx rain"
                case .snow: return "fx snow"
                case .sun(let at, let durMs): return "fx sun \(p(at)) \(durMs)ms"
                case .notes(let o): return "fx notes \(p(o))"
                case .mood(let m, let o): return "fx mood \(m == .snowflake ? "snowflake" : "anger") \(p(o))"
                case .zzz(let o): return "fx zzz \(p(o))"
                case .zzzClear: return "fx zzzClear"
                }
            case .dropPoop(let at): return "poop \(p(at))"
            case .peckCrack(let at): return "crack \(p(at))"
            case .branchShow(let feet): return "branch \(p(feet))"
            case .trackWindow(let id): return "track \(id.map(String.init) ?? "none")"
            case .queryPerch(let token): return "query perch #\(token)"
            case .queryOcclusion(let token, let at): return "query occlusion #\(token) \(p(at))"
            case .cue(let cue): return "cue \(cue)"
            case .growth(let g): return "growth \(g.intimacy)/100 ×\(g.hatchCount)"
            case .lanSendPeep: return "lan peep"
            case .visitor(.landed): return "visitor landed"
            case .visitor: return "visitor"
            case .toast(let t):
                switch t {
                case .visit(let name): return "toast visit \(name)"
                case .fishGift(let name): return "toast fish \(name)"
                }
            case .log(let text): return "log \(text)"
            }
        }

        /// 定长字节数组 → String(核心保证 NUL 填充、按字符边界截断)。C 的定长数组导入后是元组,长度不一,用泛型接。
        private static func text<T>(_ bytes: T) -> String {
            withUnsafeBytes(of: bytes) { raw in
                let chars = raw.bindMemory(to: UInt8.self)
                guard let base = chars.baseAddress else { return "" }
                return String(cString: base)
            }
        }
    }

    enum BrainEvent {
        case launch(saved: Point?)
        case click
        case dragBegin
        case dragMove(Point)
        case dragEnd(origin: Point, snapY: Double, snapWin: UInt64?, snapRect: Rect?, airborne: Bool)
        case menu(MenuAction)
        case dev(DevAction)
        case perchFound(token: UInt32, perch: Perch?)
        case occlusion(token: UInt32, front: UInt64?)
        case visitorSettled(token: UInt32, tagged: Bool)
        case visitorFailed(token: UInt32)
        case weather(WeatherSnap?)
        case userAway(systemSleep: Bool)
        case userBack
        case dnd(on: Bool, active: Bool)
        case screenChanged
        case lanPeep
        case lanVisit(name: String, theme: String)
        case lanFish(name: String)
        case lanDepart
        case forceIdle

        /// 排障日志用的简短描述(执行器在 KF_TRACE=1 时每条事件记一行)
        var trace: String {
            switch self {
            case .launch(let saved): return "launch saved=\(saved.map { "(\(Int($0.x)),\(Int($0.y)))" } ?? "nil")"
            case .click: return "click"
            case .dragBegin: return "dragBegin"
            case .dragMove(let o): return "dragMove (\(Int(o.x)),\(Int(o.y)))"
            case .dragEnd(let origin, _, let snapWin, _, let airborne):
                return "dragEnd (\(Int(origin.x)),\(Int(origin.y))) win=\(snapWin.map(String.init) ?? "none") airborne=\(airborne)"
            case .menu(let a): return "menu \(a)"
            case .dev(let a): return "dev \(a)"
            case .perchFound(let token, let perch): return "perchFound #\(token) \(perch.map { "win \($0.id)" } ?? "none")"
            case .occlusion(let token, let front): return "occlusion #\(token) front=\(front.map(String.init) ?? "desktop")"
            case .visitorSettled(let token, let tagged): return "visitorSettled tagged=\(tagged) token=\(token)"
            case .visitorFailed(let token): return "visitorFailed token=\(token)"
            case .weather(let snap): return "weather \(snap.map { $0.main.rawValue } ?? "nil")"
            case .userAway(let systemSleep): return "userAway systemSleep=\(systemSleep)"
            case .userBack: return "userBack"
            case .dnd(let on, let active): return "dnd on=\(on) active=\(active)"
            case .screenChanged: return "screenChanged"
            case .lanPeep: return "lanPeep"
            case .lanVisit(_, let theme): return "lanVisit theme=\(theme.isEmpty ? "local" : "guest")"
            case .lanFish(let name): return "lanFish \(name)"
            case .lanDepart: return "lanDepart"
            case .forceIdle: return "forceIdle"
            }
        }

    }

    /// 脑的 Swift 句柄。判断都在 Rust 里;壳只管 `send` / `tick` / `takeCommands`。
    final class Brain {
        private let handle: OpaquePointer

        public init(seed: UInt64) {
            handle = kf_brain_new(seed)
        }

        deinit {
            kf_brain_free(handle)
        }

        /// 壳报告一件事(立即处理)
        public func send(_ e: BrainEvent, now: Int64, world: World) {
            var ev = KfEvent()
            var text0: String?
            var text1: String?
            fill(&ev, e, text0: &text0, text1: &text1)
            var worldC = world.c
            func deliver(_ p0: UnsafePointer<CChar>?, _ p1: UnsafePointer<CChar>?) {
                ev.text0 = p0
                ev.text1 = p1
                _ = kf_brain_event(handle, &ev, now, &worldC)
            }
            switch (text0, text1) {
            case (nil, nil):
                deliver(nil, nil)
            case (let a?, nil):
                a.withCString { deliver($0, nil) }
            case (nil, let b?):
                b.withCString { deliver(nil, $0) }
            case (let a?, let b?):
                a.withCString { pa in b.withCString { pb in deliver(pa, pb) } }
            }
        }

        /// 按固定节拍推进时间
        public func tick(now: Int64, world: World) {
            var worldC = world.c
            kf_brain_tick(handle, now, &worldC)
        }

        /// 取走自上次以来攒下的命令
        public func takeCommands() -> [Command] {
            var out: [Command] = []
            while true {
                // 先问有几条:绝大多数节拍一条都没有,不为它分配缓冲(这条路径每秒走 30–60 次)
                let pending = kf_brain_take(handle, nil, 0)
                guard pending > 0 else { break }
                var buf = [KfCommand](repeating: KfCommand(), count: Int(pending))
                let n = kf_brain_take(handle, &buf, pending)
                guard n > 0 else { break }
                out += buf[..<Int(n)].map(Command.init)
                if n < pending { break }
            }
            return out
        }

        public var growth: Growth { Growth(kf_brain_growth(handle)) }
        public func setGrowth(_ g: Growth) { var c = g.c; kf_brain_set_growth(handle, &c) }
        public func overrideGrowth(_ g: Growth) { var c = g.c; kf_brain_override_growth(handle, &c) }

        /// 壳侧直接加分(开发测试菜单);返回实际生效分
        @discardableResult
        public func addGrowth(_ n: Int, bypassDailyCap: Bool) -> Int {
            Int(kf_brain_growth_add(handle, Int64(n), bypassDailyCap ? 1 : 0))
        }

        public var anim: Anim { Anim(rawValue: kf_brain_anim(handle)) ?? .idle }
        private var flags: Int32 { kf_brain_flags(handle) }
        public var isOnScreen: Bool { flags & Int32(KF_FLAG_ON_SCREEN) != 0 }
        public var isUserSleeping: Bool { flags & Int32(KF_FLAG_USER_SLEEPING) != 0 }
        public var isDnd: Bool { flags & Int32(KF_FLAG_DND) != 0 }
        public var isBusy: Bool { flags & Int32(KF_FLAG_BUSY) != 0 }
        public var isResting: Bool { flags & Int32(KF_FLAG_RESTING) != 0 }
        public var isDragging: Bool { flags & Int32(KF_FLAG_DRAGGING) != 0 }
        public var isOnWindow: Bool { flags & Int32(KF_FLAG_ON_WINDOW) != 0 }
        public var isFacingRight: Bool { flags & Int32(KF_FLAG_FACING_RIGHT) != 0 }
        public var isMoving: Bool { flags & Int32(KF_FLAG_MOVING) != 0 }
        /// 脑现在需不需要节拍;false 时执行器应停掉定时器(零空转)。每次处理完命令后查一次。
        public var wantsTick: Bool { flags & Int32(KF_FLAG_WANTS_TICK) != 0 }

        private func fill(_ ev: inout KfEvent, _ e: BrainEvent, text0: inout String?, text1: inout String?) {
            switch e {
            case .launch(let saved):
                ev.kind = Int32(KF_EV_LAUNCH)
                if let p = saved { ev.flag0 = 1; ev.p0 = p.c }
            case .click:
                ev.kind = Int32(KF_EV_CLICK)
            case .dragBegin:
                ev.kind = Int32(KF_EV_DRAG_BEGIN)
            case .dragMove(let o):
                ev.kind = Int32(KF_EV_DRAG_MOVE)
                ev.p0 = o.c
            case .dragEnd(let origin, let snapY, let snapWin, let snapRect, let airborne):
                ev.kind = Int32(KF_EV_DRAG_END)
                ev.p0 = origin.c
                ev.d0 = snapY
                if let id = snapWin { ev.flag1 = 1; ev.win = id }
                if let r = snapRect { ev.rect = r.c }
                ev.flag2 = airborne ? 1 : 0
            case .menu(let a):
                ev.kind = Int32(KF_EV_MENU)
                ev.arg0 = a.rawValue
            case .dev(let a):
                ev.kind = Int32(KF_EV_DEV)
                ev.arg0 = a.rawValue
            case .perchFound(let token, let perch):
                ev.kind = Int32(KF_EV_PERCH_FOUND)
                ev.token = token
                if let p = perch { ev.flag0 = 1; ev.win = p.id; ev.rect = p.rect.c }
            case .occlusion(let token, let front):
                ev.kind = Int32(KF_EV_OCCLUSION)
                ev.token = token
                if let f = front { ev.flag1 = 1; ev.win1 = f }
            case .visitorFailed(let token):
                ev.kind = Int32(KF_EV_VISITOR_SETTLED)
                ev.token = token
                ev.flag1 = 1
            case .visitorSettled(let token, let tagged):
                ev.kind = Int32(KF_EV_VISITOR_SETTLED)
                ev.token = token
                ev.flag0 = tagged ? 1 : 0
            case .weather(let snap):
                ev.kind = Int32(KF_EV_WEATHER)
                if let s = snap {
                    ev.flag0 = 1
                    ev.weather_main = s.main.code
                    ev.flag1 = s.hot ? 1 : 0
                    ev.flag2 = s.cold ? 1 : 0
                    let ids = Array(s.alertIds.prefix(8))
                    ev.n_alerts = Int32(ids.count)
                    withUnsafeMutableBytes(of: &ev.alerts) { raw in
                        let slots = raw.bindMemory(to: Int64.self)
                        for (i, id) in ids.enumerated() { slots[i] = Int64(bitPattern: id) }
                    }
                }
            case .userAway(let systemSleep):
                ev.kind = Int32(KF_EV_USER_AWAY)
                ev.flag0 = systemSleep ? 1 : 0
            case .userBack:
                ev.kind = Int32(KF_EV_USER_BACK)
            case .dnd(let on, let active):
                ev.kind = Int32(KF_EV_DND)
                ev.flag0 = on ? 1 : 0
                ev.flag1 = active ? 1 : 0
            case .screenChanged:
                ev.kind = Int32(KF_EV_SCREEN_CHANGED)
            case .lanPeep:
                ev.kind = Int32(KF_EV_LAN_PEEP)
            case .lanVisit(let name, let theme):
                ev.kind = Int32(KF_EV_LAN_VISIT)
                text0 = name
                text1 = theme
            case .lanFish(let name):
                ev.kind = Int32(KF_EV_LAN_FISH)
                text0 = name
            case .lanDepart:
                ev.kind = Int32(KF_EV_LAN_DEPART)
            case .forceIdle:
                ev.kind = Int32(KF_EV_FORCE_IDLE)
            }
        }
    }

    /// 移动轨迹上进度 `t` 对应的位置(执行器按帧调用)
    static func pathPoint(from: Point, to: Point, flight: Bool, durMs: Int64, t: Double) -> Point {
        Point(kf_path_point(from.c, to.c, flight ? 1 : 0, durMs, t))
    }
}
