import AppKit
import Foundation

/// 天气联动(v1.5.0 天气批 B):双数据源(Open-Meteo 默认免 key / 和风天气用户填 Key)
/// → 归一化 11 档 → 30 分钟刷新 → NotificationCenter 广播,Behavior 订阅乘进权重带。
///
/// 纪律(硬约束,docs/history/PLAN-v1.5.0-batch1.md):
/// - 默认关;开启后才发首个网络请求(明示网络行为,设置界面文案写明)
/// - 失败/断网/key 无效(和风非 200)一律静默降级 = 无系数:不弹窗、不重试轰炸,
///   失败后 5 分钟重试;状态只在设置界面/托盘菜单标注(状态可见)
/// - 纯映射(码表 / 档位 / 权重 / Host 清洗)在 kf-core(Rust),两端共用同一份;本文件只管抓请求与状态行
public final class WeatherService {

    public static let shared = WeatherService()

    /// 快照更新通知(userInfo 无;读 WeatherService.shared 的 now/alerts)
    public static let didUpdate = Notification.Name("kingfisher.weather.didUpdate")

    /// 托盘菜单天气状态行(由 AppDelegate 建菜单后注入;服务自行刷新标题)
    weak var statusMenuItem: NSMenuItem?

    // MARK: - 状态(状态可见层)

    public enum Status: String { case off, ok, unavailable }

    /// 当前快照;nil = 无系数(未开启/查询失败静默降级中)
    public private(set) var now: WeatherNow?
    /// 最近一次失败原因(状态可见纪律:不可用时状态行直说,不再让老板猜)
    public private(set) var lastFail = ""
    /// 生效中的预警(和风源专属;空 = 无)
    public private(set) var alerts: [WeatherAlert] = []
    public private(set) var status: Status = .off

    /// 预警生效中(行为侧整体活跃 ×0.3 用)
    public var alertActive: Bool { !alerts.isEmpty }

    private var timer: Timer?
    private var request: URLSessionDataTask?
    private var generation = UUID()
    package typealias Fetch = (URLRequest, @escaping ([String: Any]?) -> Void) -> URLSessionDataTask?
    private let fetch: Fetch
    package init(fetch: Fetch? = nil) { self.fetch = fetch ?? Self.fetchJSON }
    package var secondsUntilRefresh: TimeInterval? { timer?.fireDate.timeIntervalSinceNow }
    private let refreshInterval: TimeInterval = 30 * 60   // 30 分钟(成功周期)
    private let retryInterval: TimeInterval = 5 * 60      // 失败 5 分钟重试(v1.7.13 承诺过、此前只有一行死变量)
    /// 城市解析缓存(键=源+城市):城市不变不重查 geo——此前每 30 分钟对同一城市名
    /// 重复查,占和风口子 1/3 请求量。键含源:两家首条匹配口径不同(「朝阳」
    /// Open-Meteo 首条=重庆),换源必须重查。IP 定位不缓存(网络位置会变)。
    private var cityGeo: (provider: String, city: String, lat: Double, lon: Double)?

    // MARK: - 启停(由 AppDelegate 按设置驱动)

    /// 周期调度:成功 30 分钟,失败 5 分钟(VPN 断了/Key 修好尽快自愈,不干等下个 30 分钟周期)
    private func scheduleNext(_ interval: TimeInterval) {
        timer?.invalidate()
        let t = Timer(timeInterval: interval, repeats: false) { [weak self] _ in
            self?.refresh()
        }
        RunLoop.main.add(t, forMode: .common)   // 菜单持续打开期间不暂停(与其余服务同口径)
        timer = t
    }

    package func start() {
        stop()
        status = .ok
        updateMenuItem()
        NotificationCenter.default.post(name: Self.didUpdate, object: nil)
        refresh()   // 成功或失败后才安排下一次，避免覆盖同步返回的错误重试。
        kfLog("weather: 启动(源=\(Settings.shared.weatherProvider) 城市=\(Settings.shared.weatherCity.isEmpty ? "北京" : Settings.shared.weatherCity))")
    }

    package func stop() {
        generation = UUID()
        request?.cancel()
        request = nil
        lastFail = ""
        timer?.invalidate(); timer = nil
        let had = (now != nil || !alerts.isEmpty || status != .off)
        now = nil
        alerts = []
        status = .off
        updateMenuItem()
        if had {
            kfLog("weather: 停止,行为系数清零")
            NotificationCenter.default.post(name: Self.didUpdate, object: nil)
        }
    }

    /// 设置变化(provider/城市/key/host)→ 重启;关闭 → 停止
    func settingsChanged() {
        if Settings.shared.weatherEnabled { start() } else { stop() }
    }

    // MARK: - 刷新链(全部静默:任何失败只降级不弹窗)

    private func refresh() {
        guard status != .off else { return }
        timer?.invalidate()
        timer = nil
        generation = UUID()
        let s = Settings.shared
        if s.weatherProvider == "qweather" {
            refreshQWeather()
        } else {
            refreshOpenMeteo()
        }
    }

    private func fail(_ why: String) {
        // 静默降级 = 无系数:清快照、标不可用、发通知(行为回无天气),不弹窗;
        // 失败转 5 分钟快周期自愈(成功即恢复 30 分钟)
        now = nil
        alerts = []
        lastFail = why
        status = .unavailable
        scheduleNext(retryInterval)
        updateMenuItem()
        kfLog("weather: 降级(\(why)),5 分钟后重试")
        NotificationCenter.default.post(name: Self.didUpdate, object: nil)
    }

    private func succeed(now: WeatherNow, alerts: [WeatherAlert]) {
        self.now = now
        lastFail = ""
        self.alerts = alerts
        status = .ok
        scheduleNext(refreshInterval)
        updateMenuItem()
        kfLog("weather: ok \(now.raw) 预警=\(alerts.count)")
        NotificationCenter.default.post(name: Self.didUpdate, object: nil)
    }

    // Reject booleans, fractional condition codes and non-finite coordinates.
    private static func number(_ value: Any?) -> Double? {
        if let v = value as? NSNumber, CFGetTypeID(v) != CFBooleanGetTypeID(), v.doubleValue.isFinite {
            return v.doubleValue
        }
        guard let s = value as? String, let n = Double(s), n.isFinite else { return nil }
        return n
    }

    private static func integer(_ value: Any?) -> Int? {
        number(value).flatMap { Int(exactly: $0) }
    }

    // MARK: - Open-Meteo(默认源,免 key)

    private func refreshOpenMeteo() {
        locate { lat, lon in
            var comp = URLComponents(string: "https://api.open-meteo.com/v1/forecast")!
            comp.queryItems = [
                URLQueryItem(name: "latitude", value: String(format: "%.4f", lat)),
                URLQueryItem(name: "longitude", value: String(format: "%.4f", lon)),
                URLQueryItem(name: "current", value: "weather_code,temperature_2m,wind_speed_10m"),
                URLQueryItem(name: "windspeed_unit", value: "ms"),   // 评审 A5:默认 kmh,阈值 10.8 是 m/s——不加此参微风就进 wind 档
                URLQueryItem(name: "timezone", value: "auto"),
            ]
            self.getJSON(comp.url!) { obj in
                guard let cur = obj?["current"] as? [String: Any],
                      let code = Self.integer(cur["weather_code"]) else {
                    self.fail("open-meteo 响应缺 current/weather_code"); return
                }
                let temp = Self.number(cur["temperature_2m"])
                let wind = Self.number(cur["wind_speed_10m"]) ?? 0
                let main = Self.mainFromOpenMeteo(code: code, windSpeed: wind)
                guard let main else { self.fail("open-meteo 未知码 \(code)"); return }
                let (hot, cold) = Self.tempFlags(tempC: temp)
                self.succeed(now: WeatherNow(main: main, hot: hot, cold: cold,
                                             tempC: temp,
                                             raw: "OM#\(code) v\(String(format: "%.0f", wind))m/s t\(temp.map { String(format: "%.0f", $0) } ?? "?")°"),
                             alerts: [])   // Open-Meteo 无预警数据
            }
        }
    }

    // MARK: - 和风天气(专属口子:Key + Host,含预警)

    private func qweatherHost() -> String {
        let h = Settings.shared.weatherHost.trimmingCharacters(in: .whitespaces)
        return h.isEmpty ? "devapi.qweather.com" : h   // 以控制台分配的专属 Host 为准
    }

    private func refreshQWeather() {
        let key = Settings.shared.weatherKey.filter { !$0.isWhitespace }   // 与 locate 同口径(此前仅 trim 首尾,中间粘空格两路径判定不一)
        guard !key.isEmpty else { fail("和风未填 Key"); return }
        guard let host = Self.sanitizedHost(qweatherHost()) else { fail("和风 Host 无效"); return }
        locate { [weak self] lat, lon in
            guard let self else { return }
            let loc = String(format: "%.2f,%.2f", lon, lat)   // 和风 location = 经,纬
            // 天气 + 预警同一周期同查(预警是和风口子专属福利)
            guard let nowReq = Self.qwURL(host: host, path: "/v7/weather/now", loc: loc, key: key) else {
                self.fail("和风 Host 无效(\(host))"); return
            }
            self.getJSON(nowReq) { wobj in
                guard let wobj, Self.integer(wobj["code"]) == 200,
                      let n = wobj["now"] as? [String: Any],
                      // 新版 API 把 now.code 换成了 icon(同码表);老版两者都有
                      let code = Self.integer(n["icon"]) ?? Self.integer(n["code"]) else {
                    self.fail("和风天气不可用(code/key)"); return
                }
                let temp = Self.number(n["temp"])
                let windScale = Self.integer(n["windScale"]) ?? 0
                let main = Self.mainFromQWeather(code: code, windScale: windScale)
                guard let main else { self.fail("和风未知码 \(code)"); return }
                let flags = Self.tempFlags(tempC: temp)
                let hot = code == 900 || (code != 901 && flags.hot)
                let cold = code == 901 || (code != 900 && flags.cold)
                guard let warnReq = Self.qwURL(host: host, path: "/v7/warning/now", loc: loc, key: key) else {
                    self.succeed(now: WeatherNow(main: main, hot: hot, cold: cold,
                                                 tempC: temp,
                                                 raw: "QW#\(code) wind\(windScale) t\(temp.map { String(format: "%.0f", $0) } ?? "?")°"),
                                 alerts: [])   // 预警 URL 构不出:预警置空,天气照常
                    return
                }
                self.getJSON(warnReq) { aobj in
                    // 预警查询失败不拖垮天气本身:预警置空、天气照常
                    var alerts: [WeatherAlert] = []
                    if let aobj, Self.integer(aobj["code"]) == 200,
                       let list = aobj["warning"] as? [[String: Any]] {
                        var seen = Set<String>()
                        alerts = list.compactMap { w in
                            guard let id = w["id"] as? String, !id.isEmpty, w["status"] as? String != "cancel",
                                  seen.insert(id).inserted else { return nil }
                            return WeatherAlert(id: id,
                                                type: (w["typeName"] as? String) ?? "",
                                                level: (w["level"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? (w["severityColor"] as? String) ?? "")
                        }
                    }
                    self.succeed(now: WeatherNow(main: main, hot: hot, cold: cold,
                                                 tempC: temp,
                                                 raw: "QW#\(code) wind\(windScale) t\(temp.map { String(format: "%.0f", $0) } ?? "?")°"),
                                 alerts: alerts)
                }
            }
        }
    }

    /// host 清洗(评审 A4):剥误粘的协议前缀/空白;清洗后仍非法返回 nil → 调用方静默降级
    public static func sanitizedHost(_ raw: String) -> String? {
        KFCore.sanitizedHost(raw.lowercased())
    }

    /// 和风新版 API(2025+,专属 *.qweatherapi.com):X-QW-Api-Key Header 鉴权(老板实测实锤)
    public static func qwIsNewAPI(_ host: String) -> Bool { KFCore.qwIsNewAPI(host) }
    private static func qwURL(host rawHost: String, path: String, loc: String, key: String) -> URLRequest? {
        guard let host = sanitizedHost(rawHost),
              var comp = URLComponents(string: "https://\(host)\(path)") else { return nil }   // 评审 A4:用户输入不配强解包
        comp.queryItems = [URLQueryItem(name: "location", value: loc)]
        guard let url = comp.url else { return nil }
        var req = URLRequest(url: url)
        req.timeoutInterval = 12
        if qwIsNewAPI(host) {
            req.setValue(key, forHTTPHeaderField: "X-QW-Api-Key")   // 新版:Header 鉴权
        } else {
            comp.queryItems?.append(URLQueryItem(name: "key", value: key))   // 老版:query 参数
            req.url = comp.url
        }
        return req
    }

    // MARK: - 定位(城市名 → 各源 geocoding;城市必填,空=北京——老板令砍 IP 定位:
    // ipapi 限流单点 + 代理用户出口在节点所在地,定位出来必是错的)

    private func locate(done: @escaping (Double, Double) -> Void) {
        let input = Settings.shared.weatherCity.trimmingCharacters(in: .whitespacesAndNewlines)
        let city = input.isEmpty ? "北京" : input
        if let geo = cityGeo, geo.city == city, geo.provider == Settings.shared.weatherProvider {
            done(geo.lat, geo.lon)
            return
        }
        if Settings.shared.weatherProvider == "qweather" {
            // 新版专属 Host:geo 走自身域名 /geo/v2(geoapi.qweather.com 不认识新 Key);
            // 老版走 geoapi + query key。成功判定看 location 数组(新版错误体是 error 结构,无 code)。
            // v1.7.18:host 先经 sanitizedHost 再判新旧 API(与 qwURL 同口径——此前原始串
            // 尾带空格会把 geo 判去老域名、天气却走新协议,两路径分裂);key 同一清洗口径
            let key = Settings.shared.weatherKey.filter { !$0.isWhitespace }
            let host = Self.sanitizedHost(Settings.shared.weatherHost) ?? "devapi.qweather.com"
            let geoReq: URLRequest?
            if Self.qwIsNewAPI(host) {
                geoReq = Self.qwURL(host: host, path: "/geo/v2/city/lookup", loc: city, key: key)
            } else {
                var comp = URLComponents(string: "https://geoapi.qweather.com/v2/city/lookup")
                comp?.queryItems = [URLQueryItem(name: "location", value: city),
                                    URLQueryItem(name: "key", value: key)]
                geoReq = comp?.url.map { var r = URLRequest(url: $0); r.timeoutInterval = 12; return r }
            }
            guard let geoReq else { self.fail("和风 Host 无效"); return }
            self.getJSON(geoReq) { obj in
                guard let obj,
                      let first = (obj["location"] as? [[String: Any]])?.first,
                      Self.integer(obj["code"]) == 200,
                      let lat = Self.number(first["lat"]), abs(lat) <= 90,
                      let lon = Self.number(first["lon"]), abs(lon) <= 180 else {
                    self.fail("和风城市查找失败(名字/Key)"); return
                }
                self.rememberCity(provider: "qweather", city: city, lat: lat, lon: lon, first: first)
                done(lat, lon)
            }
        } else {
            var comp = URLComponents(string: "https://geocoding-api.open-meteo.com/v1/search")!
            comp.queryItems = [URLQueryItem(name: "name", value: city),
                               URLQueryItem(name: "count", value: "1"),
                               URLQueryItem(name: "language", value: "zh"),
                               URLQueryItem(name: "format", value: "json")]
            self.getJSON(comp.url!) { obj in
                guard let obj,
                      let first = (obj["results"] as? [[String: Any]])?.first,
                      let lat = Self.number(first["latitude"]), abs(lat) <= 90,
                      let lon = Self.number(first["longitude"]), abs(lon) <= 180 else {
                    self.fail("Open-Meteo 城市查找失败(名字?)"); return
                }
                self.rememberCity(provider: "open-meteo", city: city, lat: lat, lon: lon, first: first)
                done(lat, lon)
            }
        }
    }

    /// 解析成功才落缓存;重名地名首条可能不符预期(如「朝阳」),解析结果写日志可查
    private func rememberCity(provider: String, city: String, lat: Double, lon: Double, first: [String: Any]) {
        cityGeo = (provider: provider, city: city, lat: lat, lon: lon)
        let name = (first["name"] as? String) ?? "?"
        let adm = (first["adm1"] as? String) ?? (first["admin1"] as? String) ?? ""
        kfLog("weather: 定位 \(city) → \(adm.isEmpty || adm == name ? name : "\(name)(\(adm))")")
    }

    /// 统一 GET → JSON(回调恒主线程;失败 obj=nil)
    private func getJSON(_ url: URL, done: @escaping ([String: Any]?) -> Void) {
        var req = URLRequest(url: url); req.timeoutInterval = 12
        getJSON(req, done: done)
    }

    private func getJSON(_ req: URLRequest, done: @escaping ([String: Any]?) -> Void) {
        // Cancellation can race with a callback already queued on main. Check the
        // generation before every stage, including geocoding and alerts.
        let id = generation
        request = fetch(req) { [weak self] obj in
            guard let self, self.generation == id, self.status != .off else { return }
            self.request = nil
            done(obj)
        }
    }

    // Weather responses need neither shared cookies nor a persistent URL cache.
    // Do not forward credentials to a redirect target, even for a legacy host.
    private final class DirectOnly: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask,
                        willPerformHTTPRedirection response: HTTPURLResponse,
                        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
            completionHandler(nil)
        }
    }
    private static let session = URLSession(configuration: .ephemeral, delegate: DirectOnly(), delegateQueue: nil)

    private static func fetchJSON(_ request: URLRequest, done: @escaping ([String: Any]?) -> Void) -> URLSessionDataTask? {
        let task = session.dataTask(with: request) { data, resp, err in
            let result: [String: Any]?
            if let data, err == nil, (resp as? HTTPURLResponse)?.statusCode == 200 {
                result = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
            } else { result = nil }
            if result == nil && (err as? URLError)?.code != .cancelled {
                // Only log the host. Older weather services put the key in the query string.
                kfLog("weather: 请求失败 \(request.url?.host ?? "?")")
            }
            DispatchQueue.main.async { done(result) }
        }
        task.resume()
        return task
    }

    // MARK: - 归一化(纯函数。实现与码表都在 kf-core,下面的注释保留对映射规则的说明)

    /// WMO 码表(Open-Meteo;官方 weather codes,逐项核对过):
    /// 0–2 晴 / 3 阴 / 45,48 雾 / 51,53 毛雨 56,57 冻毛雨 61,80 雨(轻) /
    /// 55 密毛雨 63,65 雨 66,67 冻雨 81,82 阵雨(强)→ 大雨档 /
    /// 95,96,99 雷暴(96/99 伴冰雹) / 71,77,85 雪(轻) / 73,75,86 雪(重)
    /// 风速 >10.8 m/s(6 级)→ wind 档,按恶劣度与码位主档取更凶者。
    public static func mainFromOpenMeteo(code: Int, windSpeed: Double) -> WeatherKind? {
        WeatherKind(code: KFCore.weatherFromOpenMeteo(code: code, windSpeed: windSpeed))
    }

    /// 和风码表(v7 官方对照,逐项核对过):
    /// 100–103,150–153 晴 / 104 阴 / 500–515 雾霾沙尘(能见度类→fog 档) /
    /// 300,301,350,351 阵雨 305,306,309 小中雨毛雨 → 小雨档 /
    /// 307,308,310,311,312,314–318 大暴雨特大暴雨跨级雨 313 冻雨 → 大雨档 /
    /// 302,303,304 雷阵雨(伴冰雹) → 雷暴 /
    /// 400,401,404–408,457 小中雪雨夹雪阵雪 → 小雪档 / 402,403,409,410,456 大暴雪跨级雪 → 大雪档 /
    /// 399/499 未知强度雨雪 → 保守归轻档 / 900 热 901 冷(官方自带冷热码,主档归晴/阴)
    /// windScale ≥ 6(10.8+ m/s)→ wind 档,按恶劣度与码位主档取更凶者。
    public static func mainFromQWeather(code: Int, windScale: Int) -> WeatherKind? {
        WeatherKind(code: KFCore.weatherFromQWeather(code: code, windScale: windScale))
    }

    /// 主档互斥取最恶劣:thunder > rainHeavy > wind > snowHeavy > rainLight > snowLight > fog > overcast > sunny
    public static func merge(_ a: WeatherKind?, _ b: WeatherKind?) -> WeatherKind? {
        WeatherKind(code: KFCore.weatherMerge(a?.code ?? KFCore.none, b?.code ?? KFCore.none))
    }

    public static func severity(_ k: WeatherKind) -> Int {
        Int(KFCore.weatherSeverity(k.code))
    }

    /// 温度副档:>32°C 热 / <5°C 冷(双源同规则;和风另有 900/901 显式码,也走 tempFlags 兜)
    public static func tempFlags(tempC: Double?) -> (hot: Bool, cold: Bool) {
        KFCore.tempFlags(tempC: tempC)
    }

    // MARK: - 托盘菜单状态行

    /// 语言切换重建菜单后由 AppDelegate 调:重刷状态行标题
    func refreshMenuTitle() { updateMenuItem() }

    private func updateMenuItem() {
        guard let item = statusMenuItem else { return }
        switch status {
        case .off:
            item.isHidden = true
        case .unavailable:
            item.isHidden = false
            item.title = Language.t("weather.unavailable")
        case .ok:
            item.isHidden = false
            if let top = alerts.max(by: { $0.rank < $1.rank }) {
                item.title = String(format: Language.t("weather.alert.line"), top.type, top.levelSuffix)
            } else if let n = now {
                var title = "\(n.main.emoji) \(Language.t("weather.kind.\(n.main.rawValue)"))"
                if let t = n.tempC { title += String(format: " · %.0f°", t) }
                item.title = title
            } else {
                item.title = Language.current == "zh" ? "正在查询天气…" : "Checking weather…"
            }
        }
    }
}

// MARK: - 值类型

/// 归一化天气档(11;hot/cold 为温度副档,不作为主档出现)
public enum WeatherKind: String, CaseIterable {
    case sunny, overcast, rainLight, rainHeavy, thunder
    case snowLight, snowHeavy, fog, wind
    case hot, cold

    public var emoji: String {
        switch self {
        case .sunny: return "☀️"
        case .overcast: return "☁️"
        case .rainLight: return "🌦"
        case .rainHeavy: return "🌧"
        case .thunder: return "⛈"
        case .snowLight: return "🌨"
        case .snowHeavy: return "❄️"
        case .fog: return "🌫"
        case .wind: return "💨"
        case .hot: return "🥵"
        case .cold: return "🥶"
        }
    }
}

/// 归一化快照:主档 + 温度副档(可叠乘)
public struct WeatherNow {
    public let main: WeatherKind
    public let hot: Bool
    public let cold: Bool
    public let tempC: Double?     // 菜单展示用
    public let raw: String        // 原始码(日志/诊断)
}

/// 和风预警(按 ID 去重;展示取级别最高一条)
public struct WeatherAlert {
    public let id: String
    public let type: String       // 台风/暴雨/寒潮/高温…
    public let level: String      // 白/蓝/黄/橙/红
    /// 级别排序(红>橙>黄>蓝>白;未知 0)
    var rank: Int {
        switch level.lowercased() {
        case "red": return 5
        case "orange": return 4
        case "yellow": return 3
        case "blue": return 2
        case "white": return 1
        case let l where l.contains("红"): return 5
        case let l where l.contains("橙"): return 4
        case let l where l.contains("黄"): return 3
        case let l where l.contains("蓝"): return 2
        case let l where l.contains("白"): return 1
        default: return 0
        }
    }
    /// 菜单后缀:「橙色预警」。评审 W9:level 字段自带「色」(如"黄色"),直接拼接会出
    /// 「黄色色预警」——按 rank 重建名称,未知级别原样带出
    var levelSuffix: String {
        switch rank {
        case 5: return "红色预警"
        case 4: return "橙色预警"
        case 3: return "黄色预警"
        case 2: return "蓝色预警"
        case 1: return "白色预警"
        default: return level
        }
    }
}

// MARK: - 权重系数(行为层;乘进 thinkBands,机制与昼夜节律同构)

/// 天气权重系数(全 1 = 不干预;表 = docs/history/PLAN-v1.5.0-batch1.md 权重映射,老板拍板版)
public struct WeatherFactors: Equatable {
    public var overall = 1.0   // 整体活跃(雷暴 ×0.3 → sleep 兜底自然放大,同深夜机制)
    public var fly = 1.0
    public var fish = 1.0
    public var sing = 1.0
    public var dart = 1.0
    public var watch = 1.0
    public var sun = 1.0
    public var perch = 1.0     // 栖窗
    public var walk = 1.0
    public static let neutral = WeatherFactors()

    init() {}

    /// 与 kf-core 交换系数用
    init(core c: KFCore.WxFactors) {
        overall = c.overall; fly = c.fly; fish = c.fish; sing = c.sing; dart = c.dart
        watch = c.watch; sun = c.sun; perch = c.perch; walk = c.walk
    }

    var core: KFCore.WxFactors {
        KFCore.WxFactors(overall: overall, fly: fly, fish: fish, sing: sing, dart: dart,
                         watch: watch, sun: sun, perch: perch, walk: walk)
    }

    /// 主档系数表 + 温度副档叠乘(纯函数,kf-tests 直打;实现在 kf-core)
    public static func factors(main: WeatherKind, hot: Bool, cold: Bool) -> WeatherFactors {
        WeatherFactors(core: KFCore.weatherFactors(kind: main.code, hot: hot, cold: cold))
    }
}
