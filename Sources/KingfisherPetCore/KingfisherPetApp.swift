import AppKit
import ServiceManagement
import Foundation
import QuartzCore
import CoreAudio

/// 诊断日志:append 到 /tmp/kf_debug.log(睡眠唤醒卡死排查用)。CACurrentMediaTime 打时间戳。
/// 用缓存的 FileHandle(不每次开关文件,避免高频 IO 吃 CPU)。超过 5MB 截断(防无限增长)。
private var _kfLogHandle: FileHandle?
private var _kfLogSize: Int = 0
private let _kfLogLock = NSLock()   // 评审 A18:URLSession 后台线程/global queue/主线程并发写,裸全局状态是数据竞争
func kfLog(_ msg: String) {
    _kfLogLock.lock()
    defer { _kfLogLock.unlock() }
    let line = String(format: "%.2f %@\n", CACurrentMediaTime(), msg)
    let url = URL(fileURLWithPath: "/tmp/kf_debug.log")
    guard let d = line.data(using: .utf8) else { return }
    if _kfLogHandle == nil {
        // 首次:若旧日志超 5MB 从头写,否则追加
        var oldSize = 0
        if let attrs = try? FileManager.default.attributesOfItem(atPath: url.path),
           let n = attrs[.size] as? NSNumber {
            oldSize = n.intValue
        }
        if !FileManager.default.fileExists(atPath: url.path) {
            FileManager.default.createFile(atPath: url.path, contents: nil)
        }
        _kfLogHandle = try? FileHandle(forWritingTo: url)
        if oldSize > 5_000_000 {
            try? _kfLogHandle?.truncate(atOffset: 0)   // 覆盖:截断旧日志
        } else {
            _kfLogHandle?.seekToEndOfFile()
        }
        _kfLogSize = min(oldSize, 5_000_000)
        _kfLogHandle?.write(d)
        _kfLogSize += d.count
        return
    }
    if _kfLogSize > 5_000_000 {
        try? _kfLogHandle?.truncate(atOffset: 0)   // 超限:清空重写(诊断日志只关心最近的事)
        _kfLogSize = 0
    }
    _kfLogHandle?.seekToEndOfFile()
    _kfLogHandle?.write(d)
    _kfLogSize += d.count
}

/// 应用装配核心(core 库):@main 入口拆到壳 target(Sources/KingfisherPet/main.swift),
/// 这样 kf-tests 可直接链接 core 做纯逻辑单测(executable 依赖 executable 会双 main 撞链接)。
final public class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    public static let appDelegate = AppDelegate()

    private var statusItem: NSStatusItem!
    var petController: PetWindowController!   // internal:WatchdogService.emergencyReset 经 owner 访问
    private var soundMenuItem: NSMenuItem!
    private var autoLoginMenuItem: NSMenuItem!
    private weak var growthMenuItem: NSMenuItem?
    private var shadowCtl: ShadowController!
    var branchCtl: BranchController!
    var crackCtl: CrackController!
    var poopCtl: PoopController!
    private var settingsWindowController: SettingsWindowController?

    // 独立服务类型(评审待办:AppDelegate 拆分——DND/Update/Watchdog 各自成类,
    // 本类只负责装配与转发;emergencyReset 需要的子系统句柄经 owner 供给)
    private let dnd = DndMonitor()
    private let lan = LanBirds.shared
    private weak var lanStatusItem: NSMenuItem?
    private weak var lanVisitItem: NSMenuItem?
    private weak var lanFishItem: NSMenuItem?
    /// 本会话已问过配对的邻居(拒绝过的不再烦)
    private var lanPairAsked: Set<String> = []
    private let updater = UpdateService()
    typealias Updater = UpdateService   // dev 菜单进度窗样例引用静态 progressWin
    private let watchdog = WatchdogService()
    private let weather = WeatherService.shared   // 天气联动(v1.5.0 B;设置开着才 start)

    private static let kAutoLogin = "kingfisher.autoLogin"

    public func applicationDidFinishLaunching(_ notification: Notification) {
        // 隐藏主菜单(accessory 应用无菜单栏,Cmd+V/Cmd+C/Cmd+A 在文本框没有目标=
        // 设置窗 API Key/城市等全部粘不了,老板实锤)。装上后密钥等价键由系统派发
        installHiddenEditMenu()
        // 加载资源(默认 flat);如保存的主题不是 flat,切过去
        let s = Settings.shared
        if s.theme != SpriteLibrary.shared.currentTheme {
            SpriteLibrary.shared.reload(theme: s.theme)
        }
        SpriteLibrary.shared.soundOn = s.soundOn

        // 设置变化 → 应用到各子系统
        NotificationCenter.default.addObserver(
            self, selector: #selector(settingsChanged(_:)),
            name: Settings.didChangeNotification, object: nil)

        // 成长系统(v1.5.x):亲密度变化 → 刷托盘状态行(状态可见)
        NotificationCenter.default.addObserver(
            self, selector: #selector(growthChanged),
            name: Growth.didChangeNotification, object: nil)

        // 开机自启(v1.7.4 老板令:默认开)。首启无 kingfisher.autoLogin.init 痕迹 →
        // 注册自启+开菜单勾+落标记;此后完全由用户 kAutoLogin 开关决定(关过不再偷开)。
        // 评审 M5:注册成功才落 kAutoLogin(与 toggleAutoLogin 失败语义对齐——否则注册
        // 失败时菜单显示"自启 ✓"而实际未注册)
        if UserDefaults.standard.object(forKey: "kingfisher.autoLogin.init") == nil {
            UserDefaults.standard.set(true, forKey: "kingfisher.autoLogin.init")
            if UserDefaults.standard.object(forKey: Self.kAutoLogin) == nil {
                do {
                    try SMAppService.mainApp.register()
                    UserDefaults.standard.set(true, forKey: Self.kAutoLogin)
                    kfLog("自启:首启默认开启")
                } catch {
                    kfLog("自启:首启注册失败(\(error.localizedDescription)),保持未开启")
                }
            }
        }
        if UserDefaults.standard.bool(forKey: Self.kAutoLogin) {
            do { try SMAppService.mainApp.register() }   // 幂等:确保注册在位
            catch { kfLog("自启:注册失败(\(error.localizedDescription))") }
        }

        // 菜单栏图标
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        configureStatusItem()

        // 宠物
        petController = PetWindowController()
        petController.show()

        // 地面阴影(随太阳)+ 树枝(高处停靠)
        if let win = petController.window {
            shadowCtl = ShadowController(bird: win)
            shadowCtl.start()
            petController.behavior.shadow = shadowCtl
            branchCtl = BranchController(bird: win, behavior: petController.behavior)
            branchCtl.start()
            petController.behavior.branch = branchCtl
            crackCtl = CrackController()
            crackCtl.bird = win
            crackCtl.start()   // bird 先赋值再 start:首帧 sizeToScreen 才能按鸟所在屏布局(评审:副屏裂纹错位)
            petController.behavior.crack = crackCtl
            poopCtl = PoopController()
            poopCtl.start()
            poopCtl.bird = win
            petController.behavior.poopCtl = poopCtl
            // 主题切换:阴影/树枝贴图跟随换主题
            SpriteLibrary.shared.observeThemeChanged { [weak self] in
                self?.shadowCtl.reloadTheme()
                self?.branchCtl.reloadTheme()
            }
        }

        // 勿扰模式(3s 巡检,AX 查询在后台队列):①其他应用全屏(视频/游戏)→ 鸟隐身+静音。
        // 拆分至 DndMonitor(评审:AppDelegate 拆分 + AX 挪后台)。
        // KF_TEST 场景测试禁用:环境里恰好有全屏应用会把鸟隐身,场景 nondeterministic
        // (growth_acts 实测踩到:t+6 进 DND,puff 被守卫挡掉 = 误报 FAIL)
        if ProcessInfo.processInfo.environment["KF_TEST"] == nil {
            dnd.behaviorProvider = { [weak self] in self?.petController?.behavior }
            dnd.start()
        }

        // 局域网小鸟(v1.7.0;默认关,设置开才启动):事件接行为机与托盘
        lan.onEvent = { [weak self] ev in self?.handleLanEvent(ev) }
        if Settings.shared.lanBirds { lan.setEnabled(true) }

        // 多屏:屏幕布局变化(插拔外接屏、分辨率变更)时,裂纹重定位 + 鸟钳制回当前屏
        NotificationCenter.default.addObserver(
            self, selector: #selector(screenParamsChanged),
            name: NSApplication.didChangeScreenParametersNotification, object: nil)

        // 系统睡眠/唤醒:睡眠前停掉一切定时器和特效(防止 asyncAfter 回调积压,唤醒时补发堆积卡死);
        // 唤醒时干净重启。
        NSWorkspace.shared.notificationCenter.addObserver(
            self, selector: #selector(systemWillSleep),
            name: NSWorkspace.willSleepNotification, object: nil)
        NSWorkspace.shared.notificationCenter.addObserver(
            self, selector: #selector(systemDidWake),
            name: NSWorkspace.didWakeNotification, object: nil)

        // 锁屏/解锁:用户离开 → 鸟睡觉;回来 → 赖床醒来(进程不挂起,走分布式通知)
        let dnc = DistributedNotificationCenter.default()
        dnc.addObserver(self, selector: #selector(screenLocked),
                        name: Notification.Name("com.apple.screenIsLocked"), object: nil)
        dnc.addObserver(self, selector: #selector(screenUnlocked),
                        name: Notification.Name("com.apple.screenIsUnlocked"), object: nil)
        // 黑屏/亮屏:合盖只熄屏(外接屏/阻止睡眠场景)不锁屏不睡眠时,鸟也要安静入睡
        NSWorkspace.shared.notificationCenter.addObserver(
            self, selector: #selector(screenDidSleep),
            name: NSWorkspace.screensDidSleepNotification, object: nil)
        NSWorkspace.shared.notificationCenter.addObserver(
            self, selector: #selector(screenDidWake),
            name: NSWorkspace.screensDidWakeNotification, object: nil)

        if ProcessInfo.processInfo.environment["KF_SNAPSHOT"] != nil {
            writeDebugSnapshot()
        }

        // 自动化场景测试:KF_TEST=<场景> 运行,结果写 /tmp/kf_debug.log(tools/run_tests.sh 消费)
        if let scenario = ProcessInfo.processInfo.environment["KF_TEST"] {
            runTestScenario(scenario)
        }
        if ProcessInfo.processInfo.environment["KF_DEMO"] != nil {
            // 调试:2.5s 后自动拉一坨,便于截图看下落/落地
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) { [weak self] in
                self?.petController.behavior.startPoop()
            }
        }
        if ProcessInfo.processInfo.environment["KF_OPEN_SETTINGS"] != nil {
            // 调试:自动弹设置窗(验证新 UI 区块用)
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                self?.showSettings()
            }
        }

        // CPU 自监控:每 15 秒记录进程 CPU% + 线程数 + effect 数 + 当前状态,定位唤醒卡死
        // (间隔 15s:熔断需 3 连击=45s,更频的 fork ps 唤醒太费电;注释此前误写 5s)
        startWatchdogService()
        updater.start()   // 启动 30s + 每 24h 静默查更新(有新版才标注一次)
        // 天气联动(v1.5.0 B):默认关 = 明示纪律,设置开着才启动(开启后即发首个请求)。
        // KF_TEST 场景测试不起天气:与勿扰巡检同理——环境里的天气 / 预警会把鸟拉去躲雨 5–9 秒,
        // 场景的时序断言就不确定了(2026-12-24 实测:挂着预警时 growth_hatch 在 12 秒内轮不到孵化)。
        // 天气动作本身由 weather_acts 场景直接调 behavior 验证,不依赖服务。
        if Settings.shared.weatherEnabled, ProcessInfo.processInfo.environment["KF_TEST"] == nil { weather.start() }
    }

    private func startWatchdogService() {
        watchdog.owner = self
        watchdog.start()
    }

    // MARK: - 自动化场景测试(KF_TEST)
    /// 场景跑完写一行 "TEST <名> PASS/FAIL <细节>" 并退出;runner grep 这行定结果。
    private func runTestScenario(_ name: String) {
        kfLog("TEST-START \(name)")
        func done(_ ok: Bool, _ detail: String) {
            kfLog("TEST \(name) \(ok ? "PASS" : "FAIL") \(detail)")
            writeDebugSnapshot()   // 顺带出快照(正立性由 runner 像素校验)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { NSApp.terminate(nil) }
        }
        switch name {
        case "smoke":
            // 启动→破壳→idle;常驻窗口数稳定;状态在合理集合内
            DispatchQueue.main.asyncAfter(deadline: .now() + 6.0) { [weak self] in
                guard let self = self else { return }
                let st = self.petController?.behavior.currentStateForLog() ?? "?"
                let okStates: Set<String> = ["idle","walk","fly","sing","watch","sun","sleep","eat","peck","poop","happy","hover","hide","shake","puff","shiver","forage"]
                var winCount = -1
                if let infos = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] {
                    let myPID = ProcessInfo.processInfo.processIdentifier
                    winCount = infos.filter { ($0[kCGWindowOwnerPID as String] as? Int32) == myPID }.count
                }
                let ok = okStates.contains(st) && winCount >= 2 && winCount <= 8   // 去 stationary 后隐藏的覆盖层真正离列表,常驻 2-8
                done(ok, "state=\(st) windows=\(winCount)")
            }
        case "sleepwake":
            // 2.5s 入睡(走真实 systemWillSleep 路径)→ 3.5s 唤醒 → 验证苏醒完成/无特效风暴
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) { [weak self] in
                self?.systemWillSleep()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 6.0) { [weak self] in
                self?.systemDidWake()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 14.0) { [weak self] in
                guard let self = self else { return }
                let beh = self.petController?.behavior
                let st = beh?.currentStateForLog() ?? "?"
                let okStates: Set<String> = ["idle","walk","fly","sing","watch","sun","sleep","eat","peck","poop","happy","hide","shake","puff","shiver","forage"]
                let ok = (beh?.isVisible ?? false) && okStates.contains(st) && Effect.active.count <= 3   // 苏醒后 think 已开跑,任意合法状态
                done(ok, "state=\(st) effects=\(Effect.active.count) visible=\(beh?.isVisible ?? false)")
                // 注:唤醒后 refall=0(屎不重落)由 runner 在日志段内 grep 断言
            }
        case "themecycle":
            // 6 主题逐个 reload,帧数一致(抓缺资源/加载失败)
            let themes = SpriteLibrary.themes.map { $0.id }
            var results = ""
            for (i, t) in themes.enumerated() {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5 + Double(i) * 0.9) {
                    SpriteLibrary.shared.reload(theme: t)
                    kfLog("TEST theme=\(t) frames=\(SpriteLibrary.shared.frames.count)")
                    results += "\(t):\(SpriteLibrary.shared.frames.count) "
                    if i == themes.count - 1 {
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
                            // 最后只校验当前帧数 ≥30(逐主题值已在日志,runner 细查)
                            done(SpriteLibrary.shared.frames.count >= 30, "final=\(SpriteLibrary.shared.frames.count) [\(results)]")
                        }
                    }
                }
            }
        case "vis_toggle":
            // 隐藏(死掉掉出)→ 验证不可见+无幽灵特效 → 再显示(破壳)
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) { [weak self] in
                self?.petController?.behavior.fallAway()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 4.5) { [weak self] in
                guard let self = self else { return }
                let beh = self.petController?.behavior
                let hiddenOk = (beh?.isVisible ?? true) == false
                    && !(self.petController?.window?.isVisible ?? true)
                    && Effect.active.count == 0
                kfLog("TEST vis hidden=\(hiddenOk)")
                self.petController?.behavior.hatchIn()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 8.0) { [weak self] in
                guard let self = self else { return }
                let beh = self.petController?.behavior
                let shown = (beh?.isVisible ?? false) && (self.petController?.window?.isVisible ?? false)
                let st = beh?.currentStateForLog() ?? "?"
                // 破壳 1.4s 后 think 已开跑,sleep/walk 等都合法;只要活着+可见+不在 dead
                let alive = ["idle","walk","fly","sing","watch","sun","sleep","eat","peck","poop","happy","hide","shake","puff","shiver","forage","egg"].contains(st)
                done(shown && alive, "visible=\(shown) state=\(st)")
            }
        case "weather_acts":
            // 天气新动作端到端(v1.5.0 B):抖水(shake 序列+水珠粒子)→ 躲雨(飞栖窗+hide 序列)。
            // 素材缺失/序列名错在这里现形(状态不对=帧没渲染);快照正立性由 runner 像素校验
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) { [weak self] in
                self?.petController?.behavior.weatherShake()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 3.0) { [weak self] in
                guard let self = self else { return }
                let st = self.petController?.behavior.currentStateForLog() ?? "?"
                kfLog("TEST wx shake state=\(st)")
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 4.0) { [weak self] in
                self?.petController?.behavior.weatherRetreat()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 9.0) { [weak self] in
                guard let self = self else { return }
                let st = self.petController?.behavior.currentStateForLog() ?? "?"
                let ok = ["hide", "idle", "fly"].contains(st)
                done(ok, "hide-state=\(st)")
            }
        case "growth_acts":
            // 成长新动作端到端:喂鱼(eat→happy)→ 寒颤 → 炸毛(素材缺失=帧不渲染现形)
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) { [weak self] in
                self?.petController?.behavior.feedFish()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 4.5) { [weak self] in
                self?.petController?.behavior.weatherShiver()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 7.0) { [weak self] in
                self?.petController?.behavior.startPuff()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 9.0) { [weak self] in
                guard let self = self else { return }
                let st = self.petController?.behavior.currentStateForLog() ?? "?"
                let ok = st == "puff" || st == "idle"
                done(ok, "state=\(st)(puff 应已渲染)")
            }
        case "growth_hatch":
            // 满级孵化:注入 100 → think 拍触发 → 蹲(poop)→盯(watch)→happy
            // 经济重调后结算=计数+1 且亲密度回落「熟悉」40。测完清注入(别污染宿主机鸟)
            var hatchBefore = 0
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) {
                hatchBefore = Growth.shared.hatchCount
                Growth.shared.intimacy = 100
                kfLog("TEST hatch injected=100 shouldHatch=\(Growth.shared.shouldHatch)")
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 12.0) { [weak self] in
                guard let self = self else { return }
                let ok = !Growth.shared.shouldHatch
                    && Growth.shared.hatchCount == hatchBefore + 1
                    && Growth.shared.intimacy == 40
                UserDefaults.standard.removeObject(forKey: "kingfisher.growth.intimacy")
                UserDefaults.standard.removeObject(forKey: "kingfisher.growth.hatchCount")
                done(ok, "hatch×\(Growth.shared.hatchCount) intimacy=\(Growth.shared.intimacy)(事件应已播+回落40)")
            }
        default:
            done(false, "unknown-scenario")
        }
    }

    /// 调试:把当前视图渲染成 PNG 并记录窗口信息(不经过屏幕录制权限)
    private func writeDebugSnapshot() {
        let view = petController.petView
        let lib = SpriteLibrary.shared
        let info = """
        帧数 = \(lib.frames.count)
        序列 = \(lib.manifest.sequences.keys.sorted().joined(separator: ","))
        窗口 frame = \(petController.window?.frame ?? .zero)
        屏幕 frame = \(NSScreen.main?.frame ?? .zero)
        可见 frame = \(NSScreen.main?.visibleFrame ?? .zero)
        视图 bounds = \(view.bounds)
        """
        try? info.write(toFile: "/tmp/kf_snapshot_debug.log", atomically: true, encoding: .utf8)   // 别覆写主日志(TEST 行会被抹掉)

        let w = Int(view.bounds.width), h = Int(view.bounds.height)
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil,
                                         pixelsWide: max(w, 1), pixelsHigh: max(h, 1),
                                         bitsPerSample: 8, samplesPerPixel: 4,
                                         hasAlpha: true, isPlanar: false,
                                         colorSpaceName: .deviceRGB,
                                         bytesPerRow: 0, bitsPerPixel: 0) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        if let data = rep.representation(using: .png, properties: [:]) {
            try? data.write(to: URL(fileURLWithPath: "/tmp/kf_snapshot.png"))
        }
    }

    // MARK: - 菜单栏
    private func configureStatusItem() {
        let button = statusItem.button
        let icon = SpriteLibrary.shared.frame("idle_0")?.image
        if let icon = icon {
            let sized = NSImage(size: NSSize(width: 18, height: 18))
            sized.lockFocus()
            icon.draw(in: NSRect(x: 0, y: 0, width: 18, height: 18),
                      from: .zero, operation: .sourceOver, fraction: 1)
            sized.unlockFocus()
            sized.isTemplate = false
            button?.image = sized
        }
        button?.toolTip = Language.t("statusitem.tooltip")
        button?.setAccessibilityLabel(Language.t("ax.tooltip"))

        let menu = NSMenu()
        menu.autoenablesItems = false   // 系统自动启用会覆盖 isEnabled(老板实测:无邻居时串门/送鱼不置灰的根因)
        menu.addItem(item(Language.t("menu.callOver"), action: #selector(callOver)))
        menu.addItem(item(Language.t("menu.fish"), action: #selector(doFish)))
        menu.addItem(item(Language.t("menu.sing"), action: #selector(doSing)))
        menu.addItem(item(Language.t("menu.feed"), action: #selector(doFeed)))
        menu.addItem(item(Language.t("menu.perch"), action: #selector(doPerch)))
        menu.addItem(item(Language.t("menu.peck"), action: #selector(doPeck)))
        menu.addItem(item(Language.t("menu.toggleVisibility"), action: #selector(toggleVisibility)))
        // 局域网小鸟(v1.7.0;设置开才显示):状态行 + 串门 + 送鱼
        let lanStatus = NSMenuItem(title: "🐦 " + Language.t("lan.none"), action: nil, keyEquivalent: "")
        lanStatus.isEnabled = false
        lanStatus.isHidden = !Settings.shared.lanBirds
        menu.addItem(lanStatus)
        lanStatusItem = lanStatus
        // v1.7.22 二级子菜单选目标:多只邻居时 串门/送鱼 必须指定给谁;
        // 子菜单项在 menuNeedsUpdate 时按「双向在线邻居」重建
        let lanV = NSMenuItem(title: "  ↳ " + Language.t("lan.visitMenu"), action: nil, keyEquivalent: "")
        let lanVSub = NSMenu(title: "visit")
        lanVSub.delegate = self
        lanV.submenu = lanVSub
        lanV.isHidden = !Settings.shared.lanBirds
        menu.addItem(lanV)
        lanVisitItem = lanV
        let lanF = NSMenuItem(title: "  🐟 " + Language.t("lan.fishMenu"), action: nil, keyEquivalent: "")
        let lanFSub = NSMenu(title: "fish")
        lanFSub.delegate = self
        lanF.submenu = lanFSub
        lanF.isHidden = !Settings.shared.lanBirds
        menu.addItem(lanF)
        lanFishItem = lanF
        refreshLanMenu()
        // AX 未授权提醒行(状态可见纪律):未授权时常驻,点击直达系统设置;授权生效即撤。
        // 菜单切语言重建时按 dnd.axBroken 现值恢复可见性。
        let axItem = item(Language.t("menu.axUnauthorized"), action: #selector(openAccessibilitySettings))
        axItem.isHidden = !dnd.axBroken
        menu.addItem(axItem)
        dnd.axMenuItem = axItem
        // 成长状态行(状态可见纪律):❤ 档位·亲密度;孵化后变「缘定一生(已孵化)」
        let growthItem = NSMenuItem(title: Growth.shared.menuTitle, action: nil, keyEquivalent: "")
        growthItem.isEnabled = false
        menu.addItem(growthItem)
        growthMenuItem = growthItem
        // 天气状态行(状态可见层):禁用项,只展示当前档/预警;天气关时隐藏。
        // 语言切换重建菜单后重新注入并刷新标题。
        let wxItem = NSMenuItem(title: "", action: nil, keyEquivalent: "")
        wxItem.isEnabled = false
        wxItem.isHidden = true
        menu.addItem(wxItem)
        weather.statusMenuItem = wxItem
        weather.refreshMenuTitle()
        menu.addItem(.separator())
        soundMenuItem = item(Language.t("menu.soundOn"), action: #selector(toggleSound))
        menu.addItem(soundMenuItem)
        autoLoginMenuItem = item(Language.t("menu.autoLogin"), action: #selector(toggleAutoLogin))
        menu.addItem(autoLoginMenuItem)
        menu.addItem(item(Language.t("menu.repairScreen"), action: #selector(repairScreen)))
        menu.addItem(item(Language.t("menu.settings"), action: #selector(showSettings)))
        // 语言子菜单:跟随系统 / 中文 / English(切换即时生效)
        let langItem = NSMenuItem(title: Language.t("menu.language"), action: nil, keyEquivalent: "")
        let langMenu = NSMenu()
        for (c, key) in [(Language.Choice.system, "menu.lang.system"),
                         (Language.Choice.zh, "menu.lang.zh"),
                         (Language.Choice.en, "menu.lang.en")] {
            let mi = item(Language.t(key), action: #selector(switchLanguage(_:)))
            mi.representedObject = c.rawValue
            mi.state = (Language.choice == c) ? .on : .off
            langMenu.addItem(mi)
        }
        langItem.submenu = langMenu
        menu.addItem(langItem)
        menu.addItem(.separator())
        let cuItem = item(Language.t("menu.checkUpdate"), action: #selector(checkUpdate))
        menu.addItem(cuItem)
        updater.menuItem = cuItem   // 拆分后由 UpdateService 持有
        if updater.foundVersion != nil {   // 评审 A20:切语言重建菜单,静默发现新版的标注不丢
            cuItem.title = Language.t("update.found")
        }
        menu.addItem(item(Language.t("menu.about"), action: #selector(showAbout)))
        menu.addItem(item(Language.t("menu.quit"), action: #selector(quit)))
        // 开发测试菜单:仅 KF_DEV_MENU=1 启动才注入(发布包 Finder/浏览器启动永远无此环境变量,
        /// 生产绝不出现)。覆盖全部演出/昼夜模拟/亲密度操作/勿扰与锁屏链路——老板验收用。
        if ProcessInfo.processInfo.environment["KF_DEV_MENU"] == "1" {
            kfLog("dev: 测试菜单已启用(KF_DEV_MENU=1)")
            menu.addItem(devMenu())
        }
        // 菜单交互宽限(NSMenuDelegate):用户开菜单=正在跟鸟互动,60s 内勿扰不隐身
        menu.delegate = self
        statusItem.menu = menu
        refreshMenuState()
    }

    /// 🧪 开发测试子菜单(生产无入口)
    private func devMenu() -> NSMenuItem {
        let dev = NSMenuItem(title: "🧪 测试", action: nil, keyEquivalent: "")
        let m = NSMenu()
        func sec(_ title: String) { m.addItem(NSMenuItem.separator()); m.addItem(disabled(title)) }
        func devItem(_ title: String, _ sel: Selector) {
            m.addItem(item(title, action: sel))
        }
        func trig(_ title: String, _ name: String) {
            let mi = item(title, action: #selector(devTriggers(_:)))
            mi.representedObject = name
            m.addItem(mi)
        }
        sec("演出")
        trig("访客小鸟飞过", "visitor")
        trig("主动来访(飞到光标旁)", "visit")
        trig("满级孵化彩蛋", "hatch")
        trig("觅食(叼虫)", "forage")
        trig("躲雨", "hide")
        trig("寒颤", "shiver")
        trig("炸毛", "puff")
        trig("打盹(按当前时段时长)", "sleep")
        trig("太阳浴", "sun")
        trig("俯冲捕鱼", "fish")
        trig("喂鱼(菜单同款)", "feed")
        trig("拉屎", "poop")
        trig("雪幕直出", "snow")
        trig("雨幕直出", "rain")
        sec("昼夜模拟")
        devItem("模拟深夜(0 点·长睡 40–80s)", #selector(devHourDeepNight))
        devItem("模拟清晨(7 点·晨鸣)", #selector(devHourDawn))
        devItem("恢复真实时间", #selector(devHourReal))
        sec("亲密度")
        devItem("+10(绕过每日上限)", #selector(devGrowthPlus))
        devItem("设为 99(差一分孵化)", #selector(devGrowthNear))
        devItem("重置 0", #selector(devGrowthReset))
        sec("勿扰 / 睡眠链路")
        trig("进入勿扰(隐身静音)", "dnd-enter")
        trig("退出勿扰", "dnd-exit")
        trig("模拟锁屏入睡", "lock-sim")
        trig("模拟解锁唤醒(验帧冻结修复)", "wake-sim")
        sec("局域网动作(设置里开启后)")
        trig("广播对唱(PEEP)", "lan-peep")
        trig("请求去串门", "lan-visit")
        trig("给邻居送鱼", "lan-fish")
        sec("弹窗样式")
        devItem("样例:授权引导弹窗", #selector(devDlgAx))
        devItem("样例:发现新版本(三按钮)", #selector(devDlgUpdate))
        devItem("样例:已是最新版本", #selector(devDlgLatest))
        devItem("样例:下载进度窗(0→100%)", #selector(devDlgProgress))
        sec("状态快照(写日志)")
        devItem("打印状态快照", #selector(devSnapshot))
        dev.submenu = m
        return dev
    }

    private func disabled(_ t: String) -> NSMenuItem {
        let mi = NSMenuItem(title: t, action: nil, keyEquivalent: "")
        mi.isEnabled = false
        return mi
    }

    @objc private func devTriggers(_ sender: NSMenuItem) {
        petController?.behavior.devTrigger(sender.representedObject as? String ?? "")
    }
    @objc private func devHourDeepNight() { DayRhythm.devHourOverride = 3; kfLog("dev: 昼夜→深夜(3 点)") }
    @objc private func devHourDawn() { DayRhythm.devHourOverride = 7; kfLog("dev: 昼夜→清晨(7 点)") }
    @objc private func devHourReal() { DayRhythm.devHourOverride = nil; kfLog("dev: 昼夜→真实时间") }
    @objc private func devGrowthPlus() { Growth.shared.add(10, bypassDailyCap: true); kfLog("dev: 亲密度 +10 → \(Growth.shared.intimacy)") }
    @objc private func devGrowthNear() { Growth.shared.intimacy = 99; kfLog("dev: 亲密度=99(再 +1 触发孵化)") }
    @objc private func devGrowthReset() { Growth.shared.intimacy = 0; kfLog("dev: 亲密度重置 0") }
    @objc private func devDlgAx() {
        let p = Bundle.main.bundleURL.path
        KFDialog.show(title: "「翡」需要辅助功能权限",
                      message: "勿扰模式(全屏看片/放音时鸟自动隐身静音)依赖辅助功能。\n\n请到 系统设置 → 隐私与安全性 → 辅助功能,删除旧的「翡」后重新添加并勾选(选择:\(p))",
                      buttons: ["打开系统设置", "稍后"], width: 480) { _ in }
    }
    @objc private func devDlgUpdate() {
        KFDialog.show(title: "发现新版本", message: "当前 v1.5.1。前往下载?",
                      buttons: ["下载并更新", "打开 Releases 页", "稍后"]) { _ in }
    }
    @objc private func devDlgLatest() {
        KFDialog.show(title: "已是最新版本", message: "v1.5.1", buttons: [Language.t("update.ok")]) { _ in }
    }
    private var devProgressTimer: Timer?
    @objc private func devDlgProgress() {
        Updater.progressWin = ProgressWin()
        var pct = 0
        devProgressTimer?.invalidate()
        let t = Timer(timeInterval: 0.1, repeats: true) { [weak self] ti in
            pct += 4
            if pct >= 104 { ti.invalidate(); Updater.progressWin?.close(); Updater.progressWin = nil; self?.devProgressTimer = nil }
            else { Updater.progressWin?.update(pct) }
        }
        RunLoop.main.add(t, forMode: .common)
        devProgressTimer = t
    }
    @objc private func devSnapshot() {
        let b = petController?.behavior
        kfLog("dev: 状态=\(b?.currentStateForLog() ?? "?") 亲密度=\(Growth.shared.intimacy)(\(Growth.shared.stage)) 孵化×\(Growth.shared.hatchCount) 天气=\(WeatherService.shared.now.map { "\($0.main.rawValue)" } ?? "nil") 昼夜h=\(DayRhythm.currentHour())")
    }

    // MARK: - 局域网小鸟事件(v1.7.0)

    private func handleLanEvent(_ ev: LanBirds.Event) {
        switch ev {
        case .peersChanged:
            refreshLanMenu()
            promptPairingForUnknownPeers()
        case .peepReceived:
            guard Settings.shared.lanDuet else { return }   // 对唱开关:关=听不见(不答)
            petController?.behavior.lanAnswerPeep()   // 对唱=环境音,不刷屏
        case .visitRequest(let name, let theme):
            petController?.behavior.lanVisit(from: name, theme: theme)
            flashLanStatus(String(format: Language.t("lan.visitFrom"), name))   // 接收方感知(不看鸟也不错过)
        case .fishReceived(let name):
            petController?.behavior.lanFishGift(from: name)
            flashLanStatus(String(format: Language.t("lan.fishFrom"), name))
        }
    }

    /// 陌生邻居首次上线 → 自绘配对弹窗(允许/不再提示;隐私红线:本机确认)
    private func promptPairingForUnknownPeers() {
        guard lan.isEnabled else { return }
        for name in lan.onlineNames {
            guard !lan.allowed.contains(name), !lan.denied.contains(name),
                  !lanPairAsked.contains(name) else { continue }
            lanPairAsked.insert(name)
            kfLog("lan: 配对弹窗 → \(name)")
            KFDialog.show(title: String(format: Language.t("lan.pairTitle"), name),
                          message: Language.t("lan.pairBody"),
                          buttons: [Language.t("lan.allow"), Language.t("lan.deny")], width: 420) { idx in
                if idx == 0 {
                    self.lan.allowPeer(name)
                } else {
                    self.lan.denyPeer(name)
                }
                self.refreshLanMenu()
            }
            break   // 一次问一个,连上多只排队问(peersChanged 会再触发)
        }
    }

    /// 托盘邻居行刷新(状态可见纪律)
    /// accessory 应用的隐藏主菜单:仅一个 Edit 菜单(剪切/复制/粘贴/全选,标准选择器)
    private func installHiddenEditMenu() {
        let main = NSMenu()
        let editItem = NSMenuItem(title: "Edit", action: nil, keyEquivalent: "")
        let editMenu = NSMenu(title: "Edit")
        let items: [(String, Selector, String)] = [
            ("Cut", #selector(NSText.cut(_:)), "x"),
            ("Copy", #selector(NSText.copy(_:)), "c"),
            ("Paste", #selector(NSText.paste(_:)), "v"),
            ("Select All", #selector(NSText.selectAll(_:)), "a"),
        ]
        for (title, sel, key) in items {
            editMenu.addItem(withTitle: title, action: sel, keyEquivalent: key)
        }
        editItem.submenu = editMenu
        main.addItem(editItem)
        NSApp.mainMenu = main
    }

    // MARK: - LAN 目标子菜单(打开时按双向在线邻居重建)

    public func menuNeedsUpdate(_ menu: NSMenu) {
        let isVisit = menu.title == "visit"
        guard menu.title == "visit" || menu.title == "fish" else { return }
        menu.removeAllItems()
        let dual = lan.onlineNames.filter { lan.isDualPaired($0) }
        if dual.isEmpty {
            let none = NSMenuItem(title: Language.t("lan.noPeer"), action: nil, keyEquivalent: "")
            none.isEnabled = false
            menu.addItem(none)
            return
        }
        for name in dual {
            // 冷却标到鸟上(老板令):该邻居串门冷却中 → 名字后带剩余分钟
            let title = isVisit && !lan.visitCooldownPassed(name)
                ? "\(name) · 串门冷却 \(lan.visitCooldownRemainingMinutes(name)) 分"
                : name
            let it = NSMenuItem(title: title,
                                action: isVisit ? #selector(lanVisitTargetAction) : #selector(lanFishTargetAction),
                                keyEquivalent: "")
            it.target = self
            it.representedObject = name
            menu.addItem(it)
        }
    }

    @objc private func lanVisitTargetAction(_ mi: NSMenuItem) {
        guard let name = mi.representedObject as? String else { return }
        if let why = lan.requestVisit(to: name) {
            let key = why == "visitCooldown" ? "lan.visitCooldownLeft" : (why == "visitNeedDual" ? "lan.needDual" : "lan.noPeer")
            if why == "visitCooldown" {
                flashLanStatus(String(format: Language.t(key), lan.visitCooldownRemainingMinutes(name)))
            } else {
                flashLanStatus(Language.t(key))
            }
            kfLog("lan: 串门未发出(\(why))")
        } else {
            petController?.behavior.lanVisitDepart()
            flashLanStatus(String(format: Language.t("lan.visitSent"), name))
        }
    }

    @objc private func lanFishTargetAction(_ mi: NSMenuItem) {
        guard let name = mi.representedObject as? String else { return }
        if lan.sendFish(to: name) == nil {
            petController?.behavior.startSing(broadcast: false)   // 用户主动:不联动邻居唱
            flashLanStatus(String(format: Language.t("lan.fishSent"), name))
        } else {
            flashLanStatus(Language.t("lan.noPeer"))
        }
    }

    /// 动作反馈文案(非 nil 时状态行临时显示它;5s 恢复——"点了没反应"的解药)
    private var lanStatusFlash: String?
    private var lanFlashTimer: Timer?
    private func flashLanStatus(_ text: String) {
        lanStatusFlash = text
        refreshLanMenu()
        lanFlashTimer?.invalidate()
        lanFlashTimer = Timer.scheduledTimer(withTimeInterval: 5, repeats: false) { [weak self] _ in
            self?.lanStatusFlash = nil
            self?.refreshLanMenu()
        }
    }

    private func refreshLanMenu() {
        guard let status = lanStatusItem else { return }
        let online = lan.onlineNames
        let dual = online.filter { lan.isDualPaired($0) }
        let half = online.filter { lan.allowed.contains($0) && !lan.isDualPaired($0) }
        let pending = online.filter { !lan.allowed.contains($0) && !lan.denied.contains($0) }
        status.isHidden = !Settings.shared.lanBirds
        if let flash = lanStatusFlash {
            status.title = "🐦 " + flash
        } else if !dual.isEmpty {
            status.title = "🐦 " + String(format: Language.t("lan.dual"), dual.joined(separator: "、"))
        } else if !half.isEmpty {
            status.title = "🐦 " + String(format: Language.t("lan.half"), half.joined(separator: "、"))
        } else if !pending.isEmpty {
            status.title = "🐦 " + String(format: Language.t("lan.found"), pending.joined(separator: "、"))
        } else {
            status.title = "🐦 " + Language.t("lan.none")
        }
        // 串门/送鱼按【双向配对】放行(老板令全双向;单向连菜单都是灰的,不再"点了没反应")
        lanVisitItem?.isEnabled = !dual.isEmpty
        lanFishItem?.isEnabled = !dual.isEmpty
    }



    /// 切语言:改设置 → 重建菜单;设置窗口关掉,下次打开按新语言重建
    @objc private func switchLanguage(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String,
              let c = Language.Choice(rawValue: raw), c != Language.choice else { return }
        Language.choice = c
        configureStatusItem()
        settingsWindowController?.closeWindow()
        settingsWindowController = nil
    }

    private func refreshMenuState() {
        soundMenuItem.title = Language.t(Settings.shared.soundOn ? "menu.soundOn" : "menu.soundOff")
        let on = UserDefaults.standard.bool(forKey: Self.kAutoLogin)
        autoLoginMenuItem.state = on ? .on : .off
    }

    private func item(_ title: String, action: Selector) -> NSMenuItem {
        let m = NSMenuItem(title: title, action: action, keyEquivalent: "")
        m.target = self
        return m
    }

    // MARK: - 动作
    @objc private func callOver() {
        let behavior = petController.behavior
        guard behavior.isOnScreen else { return }   // 隐藏时不响应(与 Windows 一致;恢复入口只有显示/隐藏)
        behavior.callOver()
    }

    @objc private func doFish() {
        let behavior = petController.behavior
        guard behavior.isOnScreen else { return }   // 隐藏时不响应(与 Windows 一致;恢复入口只有显示/隐藏)
        behavior.startFish()
    }

    @objc private func doSing() {
        let behavior = petController.behavior
        guard behavior.isOnScreen else { return }   // 隐藏时不响应(与 Windows 一致;恢复入口只有显示/隐藏)
        behavior.startSing(broadcast: false)   // 用户点唱:不联动邻居(老板令)
    }

    @objc private func doFeed() {   // 喂条鱼(成长系统):eat+happy;加分/冷却都在 feedFish 内
        let behavior = petController.behavior
        guard behavior.isOnScreen else { return }
        behavior.feedFish()
    }
    @objc private func growthChanged() {
        growthMenuItem?.title = Growth.shared.menuTitle
    }
    @objc private func doPerch() {
        let behavior = petController.behavior
        guard behavior.isOnScreen else { return }   // 隐藏时不响应(与 Windows 一致;恢复入口只有显示/隐藏)
        behavior.startPerchWindow()
    }

    @objc private func doPeck() {
        let behavior = petController.behavior
        guard behavior.isOnScreen else { return }   // 隐藏时不响应(与 Windows 一致;恢复入口只有显示/隐藏)
        behavior.startPeck()
    }

    @objc private func repairScreen() {
        crackCtl?.clear()
    }

    @objc private func toggleVisibility() {
        petController.behavior.toggleVisibility()
    }

    @objc private func toggleSound() {
        Settings.shared.soundOn.toggle()
    }

    @objc private func showSettings() {
        if settingsWindowController == nil {
            settingsWindowController = SettingsWindowController()
        }
        settingsWindowController?.show()
    }

    /// AX 未授权提醒行的动作:直达系统设置辅助功能页
    @objc private func openAccessibilitySettings() {
        DndMonitor.openAccessibilityPane()
    }

    /// 屏幕布局变化(插拔屏/分辨率):重定位裂纹覆盖层,把鸟钳回当前可见区。
    @objc private func screenParamsChanged() {
        crackCtl?.relocate()
        petController?.behavior.clampToCurrentScreen()
    }

    /// 系统睡眠前:鸟入睡 + 停所有常驻 timer(逐帧/屎/树枝,防唤醒补发堆积卡死)+ 清场 + 隐藏裂纹。
    @objc private func systemWillSleep() {
        kfLog("willSleep effects=\(Effect.active.count)")
        watchdog.stop()
        petController?.behavior.sleepForUserAbsence(systemSleep: true)
        petController?.petView.suspendAnimation()
        poopCtl?.suspend()
        branchCtl?.suspend()
        Effects.clearAll()                     // 清所有特效窗口(太阳/水花/zzz/音符)
        crackCtl?.setVisible(false)            // 裂纹覆盖层也隐藏
        kfLog("willSleep done effects=\(Effect.active.count)")
    }

    /// 系统唤醒:清场(保险)+ 显示裂纹 + 恢复常驻 timer + 鸟赖床 2–4 秒后醒来。
    @objc private func systemDidWake() {
        kfLog("didWake effects=\(Effect.active.count)")
        Effects.clearAll()
        crackCtl?.setVisible(true)
        // 统一恢复入口:3s 延迟 + DarkWake 守卫 + 幂等 + 必重启 watchdog
        resumeAfterWake()
    }

    /// 锁屏:鸟入睡(进程不挂起,自然 sleep + zzz + 禁声)。不清场,特效自然到期。
    @objc private func screenLocked() {
        kfLog("screenLocked effects=\(Effect.active.count)")
        watchdog.stop()
        petController?.behavior.sleepForUserAbsence(systemSleep: false)
        petController?.petView.suspendAnimation()   // 锁屏屏幕黑:停所有常驻 timer,防长时间高 CPU 发烫卡死
        poopCtl?.suspend()
        branchCtl?.suspend()
        // 注意:不 Effects.clearAll()——锁屏屏幕黑,特效看不见;解锁后会自然到期消失。
        // 但如果锁屏很久(系统没真睡,只是锁屏),Effects 的 asyncAfter close 会继续清。
    }

    /// 解锁:鸟赖床 2–4 秒后醒来。
    @objc private func screenUnlocked() {
        kfLog("screenUnlocked effects=\(Effect.active.count)")
        resumeAfterWake()   // 与 didWake 同款:延迟恢复(幂等,timer==nil 守卫)
    }

    /// 黑屏入睡(合盖只熄屏场景):鸟睡 + 停常驻定时器(跟锁屏同一条路)
    @objc private func screenDidSleep() {
        kfLog("screensDidSleep")
        watchdog.stop()
        petController?.behavior.sleepForUserAbsence(systemSleep: false)
        petController?.petView.suspendAnimation()
        poopCtl?.suspend()
        branchCtl?.suspend()
    }

    /// 亮屏:延迟恢复(系统正在点亮面板)
    @objc private func screenDidWake() {
        kfLog("screensDidWake")
        resumeAfterWake()
    }

    /// 显示器是否还睡着(DarkWake:系统醒着维护但屏幕没亮)。
    /// 夜里 UURemote 等会引发 DarkWake↔Sleep 每分钟震荡——真唤醒处理会让鸟
    /// 通宵反复满血活动(实测窗口泄漏+电量狂掉)。DarkWake 一律无视。
    private var displayAsleep: Bool {
        CGDisplayIsAsleep(CGMainDisplayID()) != 0
    }

    /// 唤醒/解锁/亮屏统一恢复入口:3s 宽限 + 幂等(多个信号连发只生效一次)
    private var wakeResumeScheduled = false
    private func resumeAfterWake() {
        guard !wakeResumeScheduled else { return }
        if displayAsleep {
            kfLog("wake skipped: display asleep (DarkWake)")   // 屏还黑:不恢复,维持睡眠态
            return
        }
        wakeResumeScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 3.0) { [weak self] in
            guard let self = self else { return }
            self.wakeResumeScheduled = false
            // 竞态守卫:3 秒窗口内又合盖/黑屏(开盖看了眼就合)→ 屏已灭,不复活任何东西。
            // 之前 v1.4.10 重构丢了这个复查:黑屏上重启 watchdog+30fps timer,状态污染到下次开盖
            if self.displayAsleep {
                kfLog("wake resume cancelled: display asleep in 3s window")
                return
            }
            self.watchdog.start()
            if self.petController?.behavior.isVisible == true,   // 隐藏鸟不空转
               self.petController?.behavior.dndActive == false {   // 评审 A7:勿扰中唤醒也不空转(窗口还 orderOut 着)
                self.poopCtl?.resume()
                self.branchCtl?.resume()
            }
            self.petController?.behavior.wakeFromUserAbsence()
        }
    }

    /// 设置变化:应用到各子系统 + 同步菜单
    @objc private func settingsChanged(_ n: Notification) {
        let key = (n.userInfo?["key"] as? String) ?? ""
        switch key {
        case "kingfisher.settings.soundOn":
            SpriteLibrary.shared.soundOn = Settings.shared.soundOn
            soundMenuItem.title = Language.t(Settings.shared.soundOn ? "menu.soundOn" : "menu.soundOff")
        case "kingfisher.settings.theme":
            SpriteLibrary.shared.reload(theme: Settings.shared.theme)
        case "kingfisher.settings.weatherEnabled", "kingfisher.settings.weatherCity",
             "kingfisher.settings.weatherProvider", "kingfisher.settings.weatherKey",
             "kingfisher.settings.weatherHost":
            weather.settingsChanged()   // 开着 → 重启换源/换城市即刷;关 → stop 清系数
        case "kingfisher.settings.lanBirds":
            LanBirds.shared.setEnabled(Settings.shared.lanBirds)
            lanStatusItem?.isHidden = !Settings.shared.lanBirds
            lanVisitItem?.isHidden = !Settings.shared.lanBirds
            lanFishItem?.isHidden = !Settings.shared.lanBirds
            refreshLanMenu()
        default: break
        }
    }

    @objc private func toggleAutoLogin() {
        let key = Self.kAutoLogin
        let on = UserDefaults.standard.bool(forKey: key)
        if on {
            try? SMAppService.mainApp.unregister()
            UserDefaults.standard.set(false, forKey: key)
        } else {
            do {
                try SMAppService.mainApp.register()
                UserDefaults.standard.set(true, forKey: key)
            } catch {
                // 注册失败(用户未在系统设置允许等):不持久化
            }
        }
        autoLoginMenuItem.state = UserDefaults.standard.bool(forKey: key) ? .on : .off
    }

    public func applicationWillTerminate(_ notification: Notification) {
        petController?.behavior.savePosition()
    }

    /// 托盘菜单刚打开 = 用户正在跟鸟互动:60 秒内勿扰不隐身
    /// (老板实测:点「检查更新」等网络的空档被勿扰收走鸟,弹窗一出又回来,像层级坏了)
    public func menuWillOpen(_ menu: NSMenu) {
        dnd.dndGraceUntil = CACurrentMediaTime() + 60
    }

    @objc private func checkUpdate() {
        updater.checkNow()   // 拆分至 UpdateService(评审:AppDelegate 拆分)
    }

    @objc private func showAbout() {
        let alert = NSAlert()
        alert.messageText = Language.t("about.title")
        let cur = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "dev"
        alert.informativeText = String(format: Language.t("about.version"), cur) + "\n\n" + Language.t("about.body")
        alert.alertStyle = .informational
        alert.addButton(withTitle: Language.t("about.github"))
        alert.addButton(withTitle: Language.t("about.ok"))
        if let img = SpriteLibrary.shared.frame("idle_0")?.image {
            alert.icon = img
        }
        if alert.runModal() == .alertFirstButtonReturn {
            NSWorkspace.shared.open(URL(string: "https://github.com/hizml/KingfisherPet")!)   // 仓库地址
        }
    }

    @objc private func quit() {
        NSApp.terminate(nil)
    }
}
