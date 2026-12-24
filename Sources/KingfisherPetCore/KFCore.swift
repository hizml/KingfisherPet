import Foundation
import CKFCore

/// kf-core(Rust 核心)的 Swift 侧薄封装:裸指针 → Swift 类型。
///
/// 业务代码只认这一层。这里不做任何判断——判断都在 Rust 里,Mac 与 Windows 共用同一份
/// (设计稿见 docs/PLAN-kf-core.md)。核心返回的字符串在这里转成 String 并释放,调用方不碰指针。
enum KFCore {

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
