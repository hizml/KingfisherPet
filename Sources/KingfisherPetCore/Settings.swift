import AppKit
import Foundation

/// 全局设置单例:活跃度 / 动画速度 / 声音 / 天气和邻居。
/// 持久化到 UserDefaults;变化时通知所有监听者(用 NotificationCenter,因为监听者分散)。
final public class Settings {

    public static let shared = Settings()

    /// 设置变化通知(统一用这个,userInfo["key"] = 改变的字段名)
    static let didChangeNotification = Notification.Name("kingfisher.settings.didChange")

    // MARK: - 字段
    // 读写都过 clamp + NaN 防护(排查同类抓到:此前只有写入 clamp,getter 裸读——
    // 脏 plist/手工改 defaults 的 NaN 会灌进 think 的随机区间,行为链静默瘫痪,
    // Windows 侧 B5 已修,Mac 孪生漏修)
    public var activity: Double {
        get { Self.clamp(Defaults.double(forKey: K.activity, default: 0.5), lo: 0, hi: 1, fallback: 0.5) }
        set { clampAndSet(K.activity, newValue, lo: 0, hi: 1, fallback: 0.5) }
    }
    /// 动画速度 0.5…1.5,默认 1.0
    public var speed: Double {
        get { Self.clamp(Defaults.double(forKey: K.speed, default: 1.0), lo: 0.5, hi: 1.5, fallback: 1.0) }
        set { clampAndSet(K.speed, newValue, lo: 0.5, hi: 1.5, fallback: 1.0) }
    }
    /// 声音开关
    var soundOn: Bool {
        get { Defaults.bool(forKey: K.soundOn, default: true) }
        set { set(K.soundOn, newValue) }
    }
    /// 自发啄屏幕(菜单手动"啄一下"不受限;关掉后鸟不再自己啄裂屏幕)
    var peckScreen: Bool {
        get { Defaults.bool(forKey: K.peckScreen, default: true) }
        set { set(K.peckScreen, newValue) }
    }
    /// 局域网小鸟(v1.7.0 串门批;默认关 = 明示纪律:开启才广播自己)
    var lanBirds: Bool {
        get { Defaults.bool(forKey: K.lanBirds, default: false) }
        set { set(K.lanBirds, newValue) }
    }
    /// 参与对唱(v1.7.23 老板令;默认开):关=不应答邻居+自己的鸣唱不广播(点鸟/本地唱不受影响)
    var lanDuet: Bool {
        get { Defaults.bool(forKey: K.lanDuet, default: true) }
        set { set(K.lanDuet, newValue) }
    }
    /// The single look is no longer a user preference. Older keys are inert.
    package let theme = "fluff"

    // MARK: - 天气联动(v1.5.0;默认关 = 明示纪律:开启才发首个网络请求)
    var weatherEnabled: Bool {
        get { Defaults.bool(forKey: K.weatherEnabled, default: false) }
        set { set(K.weatherEnabled, newValue) }
    }
    /// 城市名;空 = IP 粗定位
    /// 城市必填(老板令:留空默认北京——IP 定位对代理用户永远是错的:出口在节点所在地)
    var weatherCity: String {
        get {
            let c = Defaults.string(forKey: K.weatherCity, default: "").trimmingCharacters(in: .whitespaces)
            return c.isEmpty ? "北京" : c
        }
        set { set(K.weatherCity, newValue) }
    }
    /// 数据源:open-meteo(默认免 key)/ qweather(和风)
    var weatherProvider: String {
        get { let p = Defaults.string(forKey: K.weatherProvider, default: "open-meteo")
              return p == "qweather" ? "qweather" : "open-meteo" }   // 脏值回默认
        set { set(K.weatherProvider, newValue == "qweather" ? "qweather" : "open-meteo") }
    }
    /// 和风 API Key(用户自己的免费 key,本地明文,风险可接受;迁 Keychain 不在本批)
    var weatherKey: String {
        get { Defaults.string(forKey: K.weatherKey, default: "") }
        set { set(K.weatherKey, newValue) }
    }
    /// 和风 API Host(选填;以控制台分配的专属 Host 为准,默认 devapi)
    var weatherHost: String {
        get { Defaults.string(forKey: K.weatherHost, default: "devapi.qweather.com") }
        set { set(K.weatherHost, newValue) }
    }

    /// clamp + NaN/Inf 防护:畸形值(外部数据/脏存储)一律回默认,不进存储不进行为链
    private static func clamp(_ v: Double, lo: Double, hi: Double, fallback: Double) -> Double {
        v.isFinite ? min(max(v, lo), hi) : fallback
    }
    private func clampAndSet(_ key: String, _ value: Double, lo: Double, hi: Double, fallback: Double) {
        set(key, Self.clamp(value, lo: lo, hi: hi, fallback: fallback))
    }
    private func set(_ key: String, _ value: Double) {
        PetRun.defaults.set(value, forKey: key)
        notify(key: key)
    }
    private func set(_ key: String, _ value: Bool) {
        // 评审 A19:同值不写不通知——设置窗失焦即提交,重复提交会触发天气服务重启(无谓网络请求)
        guard PetRun.defaults.bool(forKey: key) != value || PetRun.defaults.object(forKey: key) == nil else { return }
        PetRun.defaults.set(value, forKey: key)
        notify(key: key)
    }
    private func set(_ key: String, _ value: String) {
        guard PetRun.defaults.string(forKey: key) != value else { return }
        PetRun.defaults.set(value, forKey: key)
        notify(key: key)
    }
    private func notify(key: String) {
        NotificationCenter.default.post(name: Self.didChangeNotification,
                                        object: nil, userInfo: ["key": key])
    }

    private enum K {
        static let activity = "kingfisher.settings.activity"
        static let speed    = "kingfisher.settings.speed"
        static let soundOn  = "kingfisher.settings.soundOn"
        static let peckScreen = "kingfisher.settings.peckScreen"
        static let lanBirds = "kingfisher.settings.lanBirds"
        static let lanDuet = "kingfisher.settings.lanDuet"
        static let weatherEnabled = "kingfisher.settings.weatherEnabled"
        static let weatherCity    = "kingfisher.settings.weatherCity"
        static let weatherProvider = "kingfisher.settings.weatherProvider"
        static let weatherKey     = "kingfisher.settings.weatherKey"
        static let weatherHost    = "kingfisher.settings.weatherHost"
    }
    private enum Defaults {
        static func double(forKey key: String, default def: Double) -> Double {
            let d = PetRun.defaults
            return d.object(forKey: key) != nil ? d.double(forKey: key) : def
        }
        static func bool(forKey key: String, default def: Bool) -> Bool {
            let d = PetRun.defaults
            return d.object(forKey: key) != nil ? d.bool(forKey: key) : def
        }
        static func string(forKey key: String, default def: String) -> String {
            PetRun.defaults.string(forKey: key) ?? def
        }
    }
}

// MARK: - 设置窗口

/// 独立设置窗口(NSWindow + 纯 AppKit 控件,实时生效)。
/// 单行格式器(老板:输入框竟然能换行,不对):换行符在进入字段那一刻即被剥掉。
/// macOS 原生缺陷=回车敲不进但粘贴带得进;返回 false+替换串=字段编辑器采用净化串。
final class NoNewlineFormatter: Formatter {
    override func isPartialStringValid(_ partialString: String,
                                       newEditingString newString: AutoreleasingUnsafeMutablePointer<NSString?>?,
                                       errorDescription errorString: AutoreleasingUnsafeMutablePointer<NSString?>?) -> Bool {
        if partialString.contains(where: { $0 == "\n" || $0 == "\r" }) {
            newString?.pointee = partialString
                .replacingOccurrences(of: "\n", with: "")
                .replacingOccurrences(of: "\r", with: "") as NSString
            return false
        }
        return true
    }
    override func string(for obj: Any?) -> String? { obj as? String }
    override func getObjectValue(_ obj: AutoreleasingUnsafeMutablePointer<AnyObject?>?,
                                 for string: String,
                                 errorDescription errorString: AutoreleasingUnsafeMutablePointer<NSString?>?) -> Bool {
        obj?.pointee = string as NSString
        return true
    }
}


final class SettingsWindowController: NSObject, NSWindowDelegate, NSTextFieldDelegate {
    private typealias R = RiverStyle
    private let width: CGFloat = 520
    private var window: NSWindow?
    private var page = 0
    private var scroll: NSScrollView?
    private weak var activitySlider: NSSlider?
    private weak var activityLabel: NSTextField?
    private weak var speedSlider: NSSlider?
    private weak var speedLabel: NSTextField?
    private weak var soundButton: PanelButton?
    private weak var peckButton: PanelButton?
    private weak var weatherButton: PanelButton?
    private weak var weatherStatusLabel: NSTextField?
    private weak var lanButton: PanelButton?
    private weak var duetButton: PanelButton?
    private var lanRosterNames: [String] = []
    private var testingID: UUID?
    private var observersInstalled = false

    var previewView: NSView? { window?.contentView }

    @discardableResult
    func previewPage(_ index: Int) -> Bool {
        guard PetRun.isIsolated, (0...2).contains(index) else { return false }
        page = index
        if window == nil { buildWindow() } else { drawPage() }
        return previewView != nil
    }

    func show() {
        if window == nil {
            buildWindow()
        } else if window?.isVisible != true {
            // The LAN roster and the last weather check may have changed while closed.
            drawPage()
        }
        let opening = window?.isVisible != true
        if opening { window?.center() }
        window?.makeKeyAndOrderFront(nil)
        if opening { window?.makeFirstResponder(nil) }
        NSApp.activate(ignoringOtherApps: true)
    }

    func closeWindow() {
        window?.makeFirstResponder(nil)
        window?.close()
        scroll = nil
        window = nil
    }

    func windowWillClose(_ notification: Notification) {
        testingID = nil
        window?.makeFirstResponder(nil)
    }

    private func buildWindow() {
        let available = NSScreen.main?.visibleFrame.height ?? 680
        let h = min(538, max(280, available - 36))
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: h),
                         styleMask: [.titled, .closable, .fullSizeContentView],
                         backing: .buffered, defer: false)
        w.title = Language.t("settings.title")
        R.configure(w)
        w.delegate = self
        window = w
        let root = RiverView(frame: NSRect(x: 0, y: 0, width: width, height: h))
        root.fill = R.cream
        w.contentView = root
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 192, width: width, height: h-192))
        scroll.drawsBackground = false
        scroll.scrollerKnobStyle = .dark
        scroll.scrollerStyle = .overlay
        scroll.hasHorizontalScroller = false
        scroll.autohidesScrollers = true
        root.addSubview(scroll)
        self.scroll = scroll
        drawPage()
        if !observersInstalled {
            NotificationCenter.default.addObserver(self, selector: #selector(externalChange(_:)),
                                                   name: Settings.didChangeNotification, object: nil)
            NotificationCenter.default.addObserver(self, selector: #selector(weatherStatusChanged),
                                                   name: WeatherService.didUpdate, object: nil)
            observersInstalled = true
        }
    }

    private func drawPage() {
        guard let root = window?.contentView as? RiverView, let scroll else { return }
        for item in root.subviews where item !== scroll { item.removeFromSuperview() }
        let labels = [R.text("日常", "Daily life"), R.text("天气", "Weather"), R.text("邻居", "Neighbors")]
        let titles = [R.text("小毛团的日常", "A day with Fei"),
                      R.text("河边的天气", "Weather by the river"),
                      R.text("附近的翠鸟", "Nearby kingfishers")]
        let detail = [R.text("想让它更爱动，还是安静一点？", "Set the pace and listen to Fei."),
                      R.text("晴天晒肚皮，雨天躲进树荫里。", "Basking in the sun or hiding from rain."),
                      R.text("一起对唱、串门，偶尔送条鱼。", "Sing, visit and share a fish.")]
        let image = ["idle_1", "sun_4", "idle_6"][page]
        root.addSubview(RiverHeader(width: width, height: 137, bird: image, title: titles[page], detail: detail[page],
                                    caption: Language.t("settings.title"), pair: page == 2))
        let tabs = root.box(NSRect(x: 22, y: 146, width: width - 44, height: 38), R.color(0xE9F0E6), radius: 13, stroke: nil)
        for (i, title) in labels.enumerated() {
            let itemWidth = (tabs.bounds.width-6)/3
            let button = PanelButton(title, frame: NSRect(x: 3+CGFloat(i)*itemWidth, y: 3, width: itemWidth, height: 32),
                                     style: page == i ? .selectedTab : .tab, target: self, action: #selector(selectPage(_:)))
            button.tag = i
            button.setAccessibilityValue(i == page)
            tabs.addSubview(button)
        }
        let doc = RiverView(frame: NSRect(x: 0, y: 0, width: width, height: 346))
        doc.fill = R.cream
        switch page {
        case 1: weatherPage(doc)
        case 2: neighborsPage(doc)
        default: everydayPage(doc)
        }
        scroll.hasVerticalScroller = doc.frame.height > scroll.frame.height
        scroll.documentView = doc
        scroll.contentView.scroll(to: .zero)
        scroll.reflectScrolledClipView(scroll.contentView)
        window?.recalculateKeyViewLoop()
    }

    @objc private func selectPage(_ b: NSButton) {
        guard b.tag != page else { return }
        guard window?.makeFirstResponder(nil) != false else { return }
        testingID = nil
        page = b.tag
        drawPage()
    }

    private func toggle(_ root: RiverView, y: CGFloat, title: String, body: String,
                        on: Bool, action: Selector, reserve: CGFloat = 0) -> PanelButton {
        let w = root.bounds.width
        R.label(title, in: root, rect: NSRect(x: 18, y: y+12, width: w-105-reserve, height: 21), size: 14, weight: .semibold)
        R.label(body, in: root, rect: NSRect(x: 18, y: y+35, width: w-95-reserve, height: 21), size: 12, color: R.muted)
        let b = PanelButton(title, frame: NSRect(x: w-60, y: y+20, width: 41, height: 24),
                            style: .toggle, target: self, action: action)
        b.state = on ? .on : .off
        b.setAccessibilityHelp(body)
        root.addSubview(b)
        return b
    }

    private func everydayPage(_ doc: RiverView) {
        let s = Settings.shared
        let body = doc.box(NSRect(x: 22, y: 4, width: width-44, height: 151))
        for i in 0...1 {
            let y = CGFloat(i)*74+2
            let title = Language.t(i == 0 ? "settings.activity" : "settings.speed")
            let value = i == 0 ? activityText(s.activity) : speedText(s.speed)
            R.label(title, in: body, rect: NSRect(x: 18, y: y+12, width: 278, height: 21), size: 14, weight: .semibold)
            let label = R.label(value, in: body, rect: NSRect(x: 270, y: y+13, width: 186, height: 20),
                                size: 13, weight: .semibold, color: R.moss, align: .right)
            let slider = NSSlider(frame: NSRect(x: 16, y: y+34, width: width-76, height: 27))
            slider.cell = RiverSliderCell()
            slider.minValue = i==0 ? 0 : 0.5
            slider.maxValue = i==0 ? 1 : 1.5
            slider.doubleValue = i==0 ? s.activity : s.speed
            slider.isContinuous = true
            slider.setAccessibilityLabel(title)
            slider.target = self
            slider.action = i == 0 ? #selector(activityChanged(_:)) : #selector(speedChanged(_:))
            body.addSubview(slider)
            if i == 0 {
                activitySlider = slider
                activityLabel = label
            } else {
                speedSlider = slider
                speedLabel = label
            }
        }
        body.divider(18, 75, 440)
        let switches = doc.box(NSRect(x: 22, y: 166, width: width-44, height: 133))
        soundButton = toggle(switches, y: 1, title: R.text("鸣叫和动作音效", "Chirps and sounds"),
                             body: R.text("听听鸟鸣、拍翅和水花声。", "Chirps, wingbeats and splashes."),
                             on: s.soundOn, action: #selector(soundToggled(_:)), reserve: 97)
        let preview = PanelButton(R.text("试听", "Preview"), frame: NSRect(x: 323, y: 18, width: 78, height: 30),
                                  style: .secondary, target: self, action: #selector(testSound))
        preview.toolTip = R.text("开启声音，听一声鸟鸣", "Enable sound and play a chirp")
        switches.addSubview(preview)
        switches.divider(18, 66, 440)
        peckButton = toggle(switches, y: 67, title: R.text("主动啄屏幕", "Peck the screen"),
                            body: R.text("关掉后，仍能从菜单叫它啄一下。", "You can still ask Fei to peck from the menu."),
                            on: s.peckScreen, action: #selector(peckToggled(_:)))
        footer(doc, R.text("更改会自动保存", "Changes are saved automatically."), y: 312)
    }

    private func field(_ view: RiverView, y: CGFloat, key: String, title: String,
                       value: String, placeholder: String, secure: Bool = false) {
        R.label(title, in: view, rect: NSRect(x: 18, y: y+7, width: 120, height: 22), weight: .medium)
        let box = view.box(NSRect(x: 145, y: y, width: secure ? 227 : 311, height: 32),
                           .white, radius: 8, stroke: R.reed)
        let f = secure ? NSSecureTextField() : NSTextField()
        f.frame = NSRect(x: 9, y: 7, width: box.frame.width-18, height: 20)
        f.isBezeled = false
        f.drawsBackground = false
        f.font = R.type(13)
        f.textColor = R.ink
        f.stringValue = value
        f.placeholderAttributedString = NSAttributedString(string: placeholder, attributes: [
            .font: R.type(13), .foregroundColor: R.muted
        ])
        f.delegate = self
        f.formatter = NoNewlineFormatter()
        f.usesSingleLineMode = true
        f.cell?.truncatesLastVisibleLine = true
        f.identifier = NSUserInterfaceItemIdentifier(key)
        f.setAccessibilityLabel(title)
        box.addSubview(f)
    }

    private func weatherPage(_ doc: RiverView) {
        let s = Settings.shared
        let q = s.weatherProvider == "qweather"
        let optionsHeight: CGFloat = q ? 192 : 103
        let group = doc.box(NSRect(x: 22, y: 4, width: 476, height: 67))
        weatherButton = toggle(group, y: 1, title: Language.t("settings.weather.enable"),
                               body: R.text("开启后，每 30 分钟向所选天气源查询一次。", "Check the selected provider every 30 minutes."),
                               on: s.weatherEnabled, action: #selector(weatherToggled(_:)))
        let options = doc.box(NSRect(x: 22, y: 82, width: 476, height: optionsHeight))
        field(options, y: 13, key: "wx.city", title: Language.t("settings.weather.city"),
              value: s.weatherCity, placeholder: R.text("北京", "Beijing"))
        let title = Language.t("settings.weather.provider")
        R.label(title, in: options, rect: NSRect(x: 18, y: 63, width: 120, height: 22), weight: .medium)
        let tabs = options.box(NSRect(x: 145, y: 56, width: 311, height: 33), R.color(0xE9F0E6), radius: 10, stroke: nil)
        for (i, text) in ["Open-Meteo", R.text("和风天气", "QWeather")].enumerated() {
            let b = PanelButton(text, frame: NSRect(x: 3 + CGFloat(i)*153, y: 3, width: 152, height: 27),
                                style: q == (i == 1) ? .selectedTab : .tab,
                                target: self, action: #selector(weatherProviderChanged(_:)))
            b.setAccessibilityValue(q == (i == 1))
            b.tag = i
            tabs.addSubview(b)
        }
        if q {
            field(options, y: 101, key: "wx.key", title: Language.t("settings.weather.key"),
                  value: s.weatherKey, placeholder: "API Key", secure: true)
            let test = PanelButton(Language.t("settings.weather.testKey"),
                                   frame: NSRect(x: 381, y: 101, width: 75, height: 32),
                                   style: .secondary, target: self, action: #selector(testApiKey(_:)))
            test.isEnabled = PetRun.canUseServices
            options.addSubview(test)
            field(options, y: 145, key: "wx.host", title: Language.t("settings.weather.host"),
                  value: s.weatherHost, placeholder: "devapi.qweather.com")
        }
        let top = 92 + optionsHeight
        let statusBox = doc.box(NSRect(x: 22, y: top, width: 476, height: 48), R.mint, radius: 11, stroke: nil)
        let status = R.label(weatherStatusText(), in: statusBox, rect: NSRect(x: 13, y: 8, width: 450, height: 34),
                             size: 12, weight: .medium, color: R.moss, wrap: true)
        status.toolTip = status.stringValue
        weatherStatusLabel = status
        footer(doc, R.text("用城市或区县的简称，例如北京或顺义。留空会使用北京。", "Use a short city name. Empty fields default to Beijing."), y: top+59)
        doc.frame.size.height = max(346, top+94)
    }

    private func footer(_ doc: NSView, _ text: String, y: CGFloat) {
        R.label(text, in: doc, rect: NSRect(x: 22, y: y, width: width-44, height: 22),
                size: 12, color: R.muted, align: .center)
    }

    private func neighborsPage(_ doc: RiverView) {
        let s = Settings.shared
        let group = doc.box(NSRect(x: 22, y: 4, width: 476, height: 133))
        lanButton = toggle(group, y: 1, title: R.text("发现附近的翠鸟", "Discover nearby birds"),
                           body: R.text("在同一局域网内串门、送鱼。", "Visit and send fish on your local network."),
                           on: s.lanBirds, action: #selector(lanToggled(_:)))
        group.divider(18, 66, 440)
        duetButton = toggle(group, y: 67, title: R.text("参与对唱", "Sing duets"),
                            body: R.text("听到邻居唱歌时应和一声。", "Respond when a neighbor starts singing."),
                            on: s.lanDuet, action: #selector(duetToggled(_:)))
        duetButton?.isEnabled = s.lanBirds
        let nickname = PetRun.defaults.string(forKey: "kingfisher.lan.name") ?? R.text("开启后生成", "assigned on first use")
        let idBox = doc.box(NSRect(x: 22, y: 149, width: 476, height: 94), R.mint, radius: 13, stroke: nil)
        R.label(R.text("我的代号  ·  ", "My name  ·  ") + nickname, in: idBox,
                rect: NSRect(x: 17, y: 13, width: 442, height: 21), size: 14, weight: .semibold, color: R.moss)
        let notice = R.text("开启后会在局域网广播代号和外观。请连接同一路由器并关闭客户端隔离。公司或公共网络可能无法发现邻居。",
                            "When enabled, Fei shares its nickname and appearance on the local network. Both devices need the same router without client isolation.")
        R.label(notice, in: idBox, rect: NSRect(x: 17, y: 37, width: 442, height: 54), size: 12, color: R.muted, wrap: true)
        if !s.lanBirds {
            footer(doc, R.text("局域网发现已关闭", "Local discovery is off."), y: 270)
            return
        }
        let lan = LanBirds.shared
        let online = Set(lan.onlineNames)
        lanRosterNames = Array(Set(lan.allowed + lan.denied + lan.onlineNames)).sorted()
        R.label(Language.t("lan.manage"), in: doc, rect: NSRect(x: 24, y: 258, width: 400, height: 21),
                size: 14, weight: .semibold)
        if lanRosterNames.isEmpty {
            footer(doc, R.text("还没有发现邻居", "No neighbors found yet."), y: 297)
            return
        }
        var y: CGFloat = 284
        for (i, name) in lanRosterNames.enumerated() {
            let row = doc.box(NSRect(x: 22, y: y, width: 476, height: 59), radius: 10)
            let allowed = lan.allowed.contains(name)
            let denied = lan.denied.contains(name)
            let inbound = lan.inbound.contains(name)
            let state = denied ? R.text("已拒绝", "Blocked") : allowed && inbound ? R.text("双向配对", "Paired")
                : allowed ? R.text("等待对方确认", "Waiting for confirmation")
                : inbound ? R.text("对方已确认", "Neighbor approved") : R.text("未配对", "Unpaired")
            let label = R.label(name, in: row, rect: NSRect(x: 16, y: 8, width: 260, height: 20),
                                size: 13, weight: .semibold)
            label.toolTip = name
            let caption = (online.contains(name) ? R.text("在线", "Online") : R.text("离线", "Offline")) + "  ·  " + state
            R.label(caption, in: row, rect: NSRect(x: 16, y: 30, width: 260, height: 18), size: 12, color: R.muted)
            let actions = denied ? [("lan.undeny", "remove")] : allowed ? [("lan.denyBtn", "deny"), ("lan.remove", "remove")]
                : [("lan.denyBtn", "deny"), ("lan.allow", "allow")]
            for (slot, action) in actions.reversed().enumerated() {
                let button = PanelButton(Language.t(action.0), frame: NSRect(x: 378 - CGFloat(slot)*91, y: 14, width: 85, height: 31),
                                         style: action.1 == "allow" ? .primary : .secondary,
                                         target: self, action: #selector(lanRowAction(_:)))
                button.tag = i
                button.identifier = NSUserInterfaceItemIdentifier(action.1)
                row.addSubview(button)
            }
            y += 66
        }
        doc.frame.size.height = y+12
    }

    func neighborsChanged() {
        guard page == 2, window?.isVisible == true else { return }
        let oldY = scroll?.contentView.bounds.minY ?? 0
        drawPage()
        if let scroll, let doc = scroll.documentView {
            let maxY = max(0, doc.frame.height - scroll.contentView.bounds.height)
            scroll.contentView.scroll(to: NSPoint(x: 0, y: min(oldY, maxY)))
            scroll.reflectScrolledClipView(scroll.contentView)
        }
    }

    // MARK: - 文本框提交(回车/失焦时才写设置——避免逐键触发重启请求轰炸)
    func controlTextDidEndEditing(_ obj: Notification) {
        guard let tf = obj.object as? NSTextField else { return }
        let s = Settings.shared
        switch tf.identifier?.rawValue {
        case "wx.city":
            s.weatherCity = tf.stringValue.trimmingCharacters(in: .whitespaces)
            tf.stringValue = s.weatherCity
        case "wx.key", "wx.host":
            // 粘贴净化:Key/Host 不含任何空白——从控制台复制常带尾部换行(输入框
            // 显示"换行"、请求带脏字符=测试不通的根因);Host 再剥协议前缀
            let cleaned = tf.stringValue.filter { !$0.isWhitespace }
                .replacingOccurrences(of: "https://", with: "")
                .replacingOccurrences(of: "http://", with: "")
            if cleaned != tf.stringValue {
                tf.stringValue = cleaned
            }
            let changed: Bool
            if tf.identifier?.rawValue == "wx.key" {
                changed = s.weatherKey != cleaned
                s.weatherKey = cleaned
            } else {
                changed = s.weatherHost != cleaned
                s.weatherHost = cleaned
            }
            if changed {
                testingID = nil
                weatherStatusChanged()
            }
        default: break
        }
    }

    @objc private func weatherStatusChanged() {
        weatherStatusLabel?.stringValue = weatherStatusText()
        weatherStatusLabel?.toolTip = weatherStatusLabel?.stringValue
    }

    private func weatherStatusText() -> String {
        switch WeatherService.shared.status {
        case .off: return String(format: Language.t("settings.weather.status"),
                                 Language.t("settings.weather.status.off"))
        case .ok:
            if WeatherService.shared.now == nil { return R.text("正在查询天气…", "Checking weather…") }
            if let summary = WeatherService.shared.statusMenuItem?.title, !summary.isEmpty { return summary }
            return String(format: Language.t("settings.weather.status"),
                                Language.t("settings.weather.status.ok"))
        case .unavailable:
            // 状态可见:带上真实原因(IP 定位失败?Key?网络?),不再让老板猜
            let r = WeatherService.shared.lastFail
            return String(format: Language.t("settings.weather.status"),
                          Language.t("settings.weather.status.unavailable") + (r.isEmpty ? "" : " · " + r))
        }
    }

    // MARK: - 控件回调
    @objc private func testSound() {
        if !Settings.shared.soundOn { Settings.shared.soundOn = true }
        else { SpriteLibrary.shared.previewSound() }
    }
    private func speedText(_ x: Double) -> String {
        String(format: "%.2f×", x)
    }
    @objc private func activityChanged(_ s: NSSlider) {
        Settings.shared.activity = Double(s.doubleValue)
        activityLabel?.stringValue = activityText(Settings.shared.activity)
    }
    @objc private func speedChanged(_ s: NSSlider) {
        Settings.shared.speed = Double(s.doubleValue)
        speedLabel?.stringValue = speedText(Settings.shared.speed)
    }
    @objc private func soundToggled(_ b: NSButton) {
        Settings.shared.soundOn = (b.state == .on)
    }
    @objc private func peckToggled(_ b: NSButton) {
        Settings.shared.peckScreen = (b.state == .on)
    }
    @objc private func weatherToggled(_ b: NSButton) {
        Settings.shared.weatherEnabled = (b.state == .on)
    }
    /// 测试和风 Key:geo 查北京,200+有 location=有效(状态行给结论)
    @objc private func testApiKey(_ b: NSButton) {
        guard PetRun.canUseServices, window?.makeFirstResponder(nil) != false else { return }
        let s = Settings.shared
        let key = s.weatherKey.filter { !$0.isWhitespace }
        guard !key.isEmpty else {
            weatherStatusLabel?.stringValue = R.text("请先填写和风天气的 API Key。", "Enter your QWeather API key first.")
            return
        }
        let savedHost = s.weatherHost
        guard let host = WeatherService.sanitizedHost(savedHost.isEmpty ? "devapi.qweather.com" : savedHost) else {
            weatherStatusLabel?.stringValue = R.text("请检查和风天气控制台分配的 API Host。", "Check the API host in your QWeather console.")
            return
        }
        let id = UUID()
        testingID = id
        weatherStatusLabel?.stringValue = Language.t("settings.weather.testing")
        // 协议自适应:新版专属 Host(*.qweatherapi.com)=X-QW-Api-Key Header + /geo/v2;
        // 老版(devapi 等)=query key + /v2(老板实测:新 Key 走老协议必 404/401)
        let isNew = host.lowercased().hasSuffix(".qweatherapi.com")
        let path = isNew ? "/geo/v2/city/lookup" : "/v2/city/lookup"
        let lookupHost = isNew ? host : "geoapi.qweather.com"
        guard var comp = URLComponents(string: "https://\(lookupHost)\(path)") else { return }
        comp.queryItems = [URLQueryItem(name: "location", value: "beijing"), URLQueryItem(name: "number", value: "1")]
        if !isNew { comp.queryItems?.append(URLQueryItem(name: "key", value: key)) }
        guard let url = comp.url else { return }
        var req = URLRequest(url: url)
        req.timeoutInterval = 10
        if isNew { req.setValue(key, forHTTPHeaderField: "X-QW-Api-Key") }
        let cfg = URLSessionConfiguration.ephemeral
        cfg.timeoutIntervalForRequest = 10
        URLSession(configuration: cfg).dataTask(with: req) { [weak self] data, resp, _ in
            let http = (resp as? HTTPURLResponse)?.statusCode ?? -1
            var ok = false
            var code = ""
            if let d = data, let obj = try? JSONSerialization.jsonObject(with: d) as? [String: Any] {
                code = obj["code"].map { String(describing: $0) } ?? ""
                ok = code == "200" && (200..<300).contains(http) && (obj["location"] as? [[String: Any]])?.isEmpty == false
            }
            DispatchQueue.main.async {
                guard self?.testingID == id, s.weatherProvider == "qweather",
                      s.weatherHost == savedHost, s.weatherKey.filter({ !$0.isWhitespace }) == key else { return }
                self?.testingID = nil
                self?.weatherStatusLabel?.stringValue = ok
                    ? String(format: Language.t("settings.weather.keyOK"), http, host)
                    : http < 0 ? Language.t("settings.weather.noResponse")
                    : String(format: Language.t("settings.weather.keyBad"), http, code)
                self?.weatherStatusLabel?.toolTip = self?.weatherStatusLabel?.stringValue
                if ok {
                    // 测试通过 → 立刻联动天气服务重刷(老板实锤:测试通了菜单还挂
                    // 「不可用」——测试按钮此前不触发服务,状态要等下个 30 分钟周期)
                    WeatherService.shared.settingsChanged()
                }
            }
        }.resume()
    }

    @objc private func duetToggled(_ b: NSButton) {
        Settings.shared.lanDuet = (b.state == .on)   // 门控读实时值,无需重启
    }

    @objc private func lanToggled(_ b: NSButton) {
        Settings.shared.lanBirds = (b.state == .on)
        drawPage()
    }

    /// 名单行动作:允许/拒绝/移除(移除=清允许+解除拒绝;双向通知对端由 LanBirds 发 PAIR/UNPAIR)
    @objc private func lanRowAction(_ b: NSButton) {
        guard lanRosterNames.indices.contains(b.tag) else { return }
        let name = lanRosterNames[b.tag]
        let lan = LanBirds.shared
        switch b.identifier?.rawValue {
        case "allow": lan.allowPeer(name)
        case "deny": lan.denyPeer(name)
        default: lan.removePeer(name)
        }
        neighborsChanged()
    }
    @objc private func weatherProviderChanged(_ b: NSButton) {
        guard window?.makeFirstResponder(nil) != false else { return }
        let value = b.tag == 1 ? "qweather" : "open-meteo"
        guard Settings.shared.weatherProvider != value else { return }
        testingID = nil
        Settings.shared.weatherProvider = value
        drawPage()
    }

    /// 外部改了设置:同步本窗口控件(避免 UI 与状态不同步)
    @objc private func externalChange(_ n: Notification) {
        let key = (n.userInfo?["key"] as? String) ?? ""
        let s = Settings.shared
        switch key {
        case "kingfisher.settings.activity":
            activitySlider?.doubleValue = Double(s.activity)
            activityLabel?.stringValue = activityText(s.activity)
        case "kingfisher.settings.peckScreen":
            peckButton?.state = s.peckScreen ? .on : .off
        case "kingfisher.settings.weatherEnabled":
            weatherButton?.state = s.weatherEnabled ? .on : .off
            weatherStatusLabel?.stringValue = weatherStatusText()
        case "kingfisher.settings.speed":
            speedSlider?.doubleValue = Double(s.speed)
            speedLabel?.stringValue = speedText(s.speed)
        case "kingfisher.settings.soundOn":
            soundButton?.state = s.soundOn ? .on : .off
        case "kingfisher.settings.lanDuet":
            duetButton?.state = s.lanDuet ? .on : .off
        case "kingfisher.settings.lanBirds":
            lanButton?.state = s.lanBirds ? .on : .off
        default: break
        }
    }
    private func activityText(_ a: Double) -> String {
        if a < 0.34 { return R.text("安静", "Quiet") }
        if a > 0.66 { return R.text("活泼", "Lively") }
        return R.text("适中", "Balanced")
    }

    deinit { NotificationCenter.default.removeObserver(self) }
}
