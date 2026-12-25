import Foundation

/// 昼夜节律(v1.5.0 天气批 A):按本地小时给 think() 的动作桶乘系数,纯本地零网络。
/// 分段(初版参数,可调;docs/history/PLAN-v1.5.0-batch1.md):
/// 深夜 0–6 活跃×0.35 且唱/捕鱼/掠飞≈0 / 清晨 6–9 晨鸣 sing×1.5 / 白天 9–17 基准 /
/// 黄昏 17–22 ×0.85 且日光浴 sun×1.3 / 夜 22–24 ×0.5。
/// 实现在 kf-core(Rust),两端共用同一份;kf-tests 直打经 Swift 封装的真实实现。
public enum DayRhythm {

    /// 各桶系数(1 = 不干预)。overall 乘在 k 公式上——九动作带与 sleep 兜底份额
    /// 同步缩:overall<1 时动作带变窄、超出部分自然落进 sleep 兜底桶
    /// (深夜多睡不需要显式 sleep 桶,"超界进 sleep"的兜底语义原样保留)。
    public struct Factors: Equatable {
        public var overall = 1.0
        public var sing = 1.0
        public var fish = 1.0
        public var dart = 1.0
        public var sun = 1.0
        public static let base = Factors()
    }

    /// 测试/演示注入口:环境变量锁定小时(如 KF_HOUR_OVERRIDE=3 大白天看深夜行为)。
    /// 不设或值非法 → 走真实本地时。环境进程内恒定,读一次即可。
    public static let hourOverride: Int? = {
        guard let s = ProcessInfo.processInfo.environment["KF_HOUR_OVERRIDE"],
              let h = Int(s.trimmingCharacters(in: .whitespaces)),
              (0...23).contains(h) else { return nil }
        return h
    }()

    /// 开发测试菜单的运行时小时覆盖(KF_DEV_MENU 里"模拟深夜/清晨"用,可随时改/恢复;
    /// 优先级高于环境变量)。生产无入口,恒 nil。
    public static var devHourOverride: Int?

    public static func currentHour() -> Int {
        devHourOverride ?? hourOverride ?? Calendar.current.component(.hour, from: Date())
    }

    public static func factors(hour: Int) -> Factors {
        let f = KFCore.dayFactors(hour: hour)
        return Factors(overall: f.overall, sing: f.sing, fish: f.fish, dart: f.dart, sun: f.sun)
    }

    /// think() 权重带布局:活跃度 × 昼夜节律 × 天气,三层在唯一合成点相乘。
    /// 实现在 kf-core(Rust),Windows 共用同一份;kf-tests 经这层封装直打真实现。
    /// widths 顺序(未乘 k):fly/fish/sing/dart/watch/sun/peck/perch/poop。
    /// sleepShare = 兜底桶份额(walk + 带宽×k 之外余下的部分,恒 ≥ 0)。
    public static func thinkBands(activity: Double, hour: Int,
                                  weather: WeatherFactors? = nil)
        -> (idleBand: Int, walkEnd: Int, k: Double, widths: [Double], sleepShare: Double) {
        let b = KFCore.thinkBands(activity: activity, hour: hour, weather: weather.map(\.core))
        return (b.idleBand, b.walkEnd, b.k, b.widths, b.sleepShare)
    }

    /// 打盹时长(秒,闭区间):白天小盹 5–9,深夜长睡 40–80。此前全天 5–9——
    /// 深夜"打盹 7 秒就醒"导致鸟整夜在 idle 睁眼发呆,视觉上=睁眼睡觉(老板实测反馈)。
    /// 时段分段与 factors 同一套(实现在 kf-core)。
    public static func napSeconds(hour: Int) -> ClosedRange<Double> {
        let (lo, hi) = KFCore.napSeconds(hour: hour)
        return lo...hi
    }
}
