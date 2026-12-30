import AppKit
import Foundation

/// 成长系统的 App 侧门面。
///
/// 状态与规则(加分、冷却、每日上限、孵化回落、状态行文案)都在 kf-core 的"脑"里,两端共用一份;
/// 这个类只做两件事:启动时把持久化的状态交给执行器灌给脑,脑报告状态变化时写回 UserDefaults 并广播。
/// 业务代码照旧通过 `Growth.shared` 读写——读的是脑里的真值,写会立刻转给脑。
public final class Growth {

    public static let shared = Growth()

    private init() {}

    /// 亲密度 / 孵化次数变化(菜单状态行刷新用)
    public static let didChangeNotification = Notification.Name("kingfisher.growth.didChange")

    /// 档位:0–19 陌生 / 20–39 相识 / 40–59 熟悉 / 60–79 亲近 / 80–99 亲密 / 100 缘定一生
    public enum Stage: Int, CaseIterable, CustomStringConvertible {
        case stranger = 0, acquainted, familiar, close, intimate, bonded

        public static func of(intimacy: Int) -> Stage { Stage(rawValue: KFCore.stageOf(intimacy: intimacy)) ?? .stranger }

        /// 主动来访概率(think 每拍):档位越高,鸟越会自己飞来看你一眼
        public var affectionChance: Double { KFCore.affectionChance(stage: rawValue) }

        public var langKey: String { "growth.stage.\(self)" }

        public var description: String {
            switch self {
            case .stranger: return "陌生"
            case .acquainted: return "相识"
            case .familiar: return "熟悉"
            case .close: return "亲近"
            case .intimate: return "亲密"
            case .bonded: return "缘定一生"
            }
        }
    }

    // 持久化键(沿用旧版:老用户升级上来不丢进度,回滚到旧版也读得懂)
    private static let kIntimacy = "kingfisher.growth.intimacy"
    private static let kHatchCount = "kingfisher.growth.hatchCount"
    private static let kHatched = "kingfisher.growth.hatched"          // 旧版一次性标志(迁移源)
    private static let kLastFeedAt = "kingfisher.growth.lastFeedAt"
    private static let kLastPetAt = "kingfisher.growth.lastPetAt"
    private static let kDayStamp = "kingfisher.growth.dayStamp"        // "yyyy-MM-dd"
    private static let kDayGain = "kingfisher.growth.dayGain"

    /// 持有脑的执行器(单例不持有它,weak)。执行器建好后登记。
    weak var owner: Behavior?

    // MARK: - 读写(都转给脑)

    /// 亲密度 0–100(钳制)。执行器还没建好时读持久化的值。
    public var intimacy: Int {
        get { owner?.brain.growth.intimacy ?? stored().intimacy }
        set {
            guard let b = owner?.brain else { return }
            var g = b.growth
            g.intimacy = min(100, max(0, newValue))
            b.overrideGrowth(g)
            persist(g)
        }
    }

    public var hatchCount: Int { owner?.brain.growth.hatchCount ?? stored().hatchCount }

    public var stage: Stage { Stage.of(intimacy: intimacy) }

    /// 满级孵化待演(孵化后亲密度回落,自然转 false)
    public var shouldHatch: Bool { intimacy >= 100 }

    /// 加分(统一入口,走每日上限;`bypassDailyCap` 供测试菜单)。返回实际生效分。
    @discardableResult
    public func add(_ n: Int, bypassDailyCap: Bool = false) -> Int {
        guard let b = owner?.brain else { return 0 }
        let effective = b.addGrowth(n, bypassDailyCap: bypassDailyCap)
        persist(b.growth)
        return effective
    }

    /// 菜单状态行(状态可见纪律)
    public var menuTitle: String {
        KFCore.growthMenuTitle(intimacy: intimacy, hatchCount: hatchCount, zh: Language.current == "zh")
    }

    // MARK: - 与执行器对接

    /// 启动时读出持久化状态(交给脑)
    func stored() -> KFCore.Growth {
        Growth.load(from: PetRun.defaults)
    }

    /// 脑报告状态变了:写回 UserDefaults,亲密度 / 孵化次数有变则广播
    func persist(_ g: KFCore.Growth) {
        if Growth.save(g, to: PetRun.defaults) {
            NotificationCenter.default.post(name: Self.didChangeNotification, object: nil)
        }
    }

    // MARK: - 持久化(纯函数:给一份 UserDefaults 就能读写;kf-tests 用独立 suite 直接打)

    /// 读出成长状态。没存过 → 全 0;当日没记过 → 每日获取量从 0 起;旧版一次性孵化标志迁移成计数 1;
    /// 脏数据(越界 / 解析不了)钳回合法范围。`today` 是本地日期序号,由调用方给。
    public static func load(from d: UserDefaults, today: Int64 = Growth.today()) -> KFCore.Growth {
        let intimacy = d.object(forKey: kIntimacy) != nil ? min(100, max(0, d.integer(forKey: kIntimacy))) : 0
        let hatch: Int
        if d.object(forKey: kHatchCount) != nil {
            hatch = max(0, d.integer(forKey: kHatchCount))
        } else {
            hatch = d.bool(forKey: kHatched) ? 1 : 0
        }
        // 日期戳解析得出天数才认当日获取量;没存过 / 存坏了 → 从 0 起
        let stamped = dayNumber(fromStamp: d.string(forKey: kDayStamp) ?? "")
        return KFCore.Growth(
            intimacy: intimacy,
            hatchCount: hatch,
            lastFeedMs: (d.object(forKey: kLastFeedAt) as? Date).map(ms),
            lastPetMs: (d.object(forKey: kLastPetAt) as? Date).map(ms),
            day: stamped ?? today,
            dayGain: Int64(stamped.map { _ in max(0, d.integer(forKey: kDayGain)) } ?? 0)
        )
    }

    /// 写回。返回亲密度 / 孵化次数是否有变化(调用方据此决定广播)。
    @discardableResult
    public static func save(_ g: KFCore.Growth, to d: UserDefaults) -> Bool {
        let old = load(from: d, today: g.day)
        d.set(g.intimacy, forKey: kIntimacy)
        d.set(g.hatchCount, forKey: kHatchCount)
        if let at = g.lastFeedMs.map(date(fromMs:)) { d.set(at, forKey: kLastFeedAt) } else { d.removeObject(forKey: kLastFeedAt) }
        if let at = g.lastPetMs.map(date(fromMs:)) { d.set(at, forKey: kLastPetAt) } else { d.removeObject(forKey: kLastPetAt) }
        d.set(stamp(g.day), forKey: kDayStamp)
        d.set(g.dayGain, forKey: kDayGain)
        return old.intimacy != g.intimacy || old.hatchCount != g.hatchCount
    }

    // MARK: - 本地日期(与 kf-core 的成长系统同一口径:自 1970-01-01 起的天数,按本地日历算)

    /// 日期戳固定用公历 + POSIX:不随用户的日历(佛历 / 日本历)/ 地区设置变,存进去的字符串永远读得回来
    private static let formatter: DateFormatter = {
        let f = DateFormatter()
        f.calendar = Calendar(identifier: .gregorian)
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f
    }()

    /// 本地时区的公历
    private static let calendar: Calendar = {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = .current
        return c
    }()
    /// 本地日历里 1970-01-01 的零点:日期序号从这里数起
    private static let epochMidnight = calendar.date(from: DateComponents(year: 1970, month: 1, day: 1))
        ?? Date(timeIntervalSince1970: 0)

    private static func ms(_ date: Date) -> Int64 { Int64((date.timeIntervalSince1970 * 1000).rounded()) }
    private static func date(fromMs ms: Int64) -> Date { Date(timeIntervalSince1970: Double(ms) / 1000) }

    /// 今天的本地日期序号(自 1970-01-01 起的天数,按本地日历算;与 kf-core 的成长系统同一口径)
    public static func today() -> Int64 { dayNumber(of: Date()) }

    /// 某一时刻所在的本地日期序号。按日历数天数(不是拿秒数除 86400):任何时区、任何夏令时都对
    private static func dayNumber(of date: Date) -> Int64 {
        Int64(calendar.dateComponents([.day], from: epochMidnight, to: calendar.startOfDay(for: date)).day ?? 0)
    }

    /// 日期序号 → "yyyy-MM-dd"(该日本地零点的日期)
    private static func stamp(_ day: Int64) -> String {
        guard let date = calendar.date(byAdding: .day, value: Int(day), to: epochMidnight) else { return "" }
        return formatter.string(from: date)
    }

    /// "yyyy-MM-dd" → 本地日期序号;解析不了返回 nil
    private static func dayNumber(fromStamp stamp: String) -> Int64? {
        guard let date = formatter.date(from: stamp) else { return nil }
        return dayNumber(of: date)
    }
}
