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
    let url = PetRun.debugDirectory.appendingPathComponent("kf_debug.log")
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

// First launch retains the original default. Never re-register a previous
// installation from an old preference when macOS says it is off.
package func firstLoginRegistration(initialized: Bool, saved: Bool?, status: SMAppService.Status) -> Bool {
    !initialized && saved == nil && status == .notRegistered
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
    private var menuModel = NSMenu()
    private let riverPopover = NSPopover()
    private weak var menuFace: RiverMenu?
    private weak var previewMenuItem: NSMenuItem?
    private var interactionItems: [NSMenuItem] = []
    private var sceneMenu: NSMenuItem?
    private var scenes: [(action: KFCore.MenuAction, title: String, image: String)] {
        let t = RiverStyle.text
        return [
            (.sceneSun, t("晒太阳","Sunbathe"), "sun_3"),
            (.sceneRain, t("躲雨","Shelter from rain"), "hide_3"),
            (.sceneShake, t("雨后抖水","Shake off water"), "shake_3"),
            (.sceneSnow, t("雪中打颤","Snow flurry"), "shiver_3"),
            (.sceneForage, t("捉毛毛虫","Find a caterpillar"), "forage_3"),
            (.scenePuff, t("炸毛","Puff up"), "puff_3"),
            (.sceneSleep, t("打个盹","Take a nap"), "sleep_3"),
            (.sceneVisitor, t("小鸟来访","A visitor flies by"), "visitor_fly_3"),
            (.scenePoop, t("便便","Droppings"), "poop_3")
        ]
    }

    @objc private func playScene(_ item: NSMenuItem) {
        guard let action = scenes.first(where: { Int($0.action.rawValue) == item.tag })?.action,
              let behavior = petController?.behavior, behavior.isOnScreen else { return }
        behavior.performScene(action)
    }
    private weak var aboutDialog: KFDialog?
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
        let s = Settings.shared
        if PetRun.isIsolated {
            let env = ProcessInfo.processInfo.environment
            if let lang = env["KF_LANG"].flatMap(Language.Choice.init(rawValue:)) { Language.choice = lang }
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

        if !PetRun.isIsolated {
            let defaults = PetRun.defaults
            let marker = "kingfisher.autoLogin.init"
            let first = firstLoginRegistration(initialized: defaults.object(forKey: marker) != nil,
                saved: defaults.object(forKey: Self.kAutoLogin) as? Bool, status: SMAppService.mainApp.status)
            if defaults.object(forKey: marker) == nil { defaults.set(true, forKey: marker) }
            if first {
                do {
                    try SMAppService.mainApp.register()
                    defaults.set(true, forKey: Self.kAutoLogin)
                } catch {
                    kfLog("login: initial registration failed \(error.localizedDescription)")
                }
            }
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

        }

        // 手工预览与正式版遵守同一全屏策略。自动化场景不读取系统状态。
        if PetRun.canUseServices {
            dnd.behaviorProvider = { [weak self] in self?.petController?.behavior }
            dnd.start()
        }

        // 局域网小鸟(v1.7.0;默认关,设置开才启动):事件接行为机与托盘
        lan.onEvent = { [weak self] ev in self?.handleLanEvent(ev) }
        if !PetRun.isIsolated, Settings.shared.lanBirds { lan.setEnabled(true) }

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
        guard !PetRun.isIsolated else { return }
        startWatchdogService()
        updater.shouldDefer = { [weak self] in
            guard let b=self?.petController?.behavior else { return true }
            return b.isSleeping || b.dndActive || !b.isOnScreen
        }
        updater.start()   // 启动 30s + 每 24h 静默查更新(有新版才标注一次)
        // 天气联动(v1.5.0 B):默认关 = 明示纪律,设置开着才启动(开启后即发首个请求)。
        // KF_TEST 场景测试不起天气:与勿扰巡检同理——环境里的天气 / 预警会把鸟拉去躲雨 5–9 秒,
        // 场景的时序断言就不确定了(2026-12-24 实测:挂着预警时 growth_hatch 在 12 秒内轮不到孵化)。
        // 天气动作本身由 weather_acts 场景直接调 behavior 验证,不依赖服务。
        if Settings.shared.weatherEnabled { weather.start() }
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
                let okStates: Set<String> = ["idle","walk","fly","sing","watch","sun","sleep","eat","peck","poop","happy","hover","hide","shake","puff","shiver","forage","miss"]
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
                let okStates: Set<String> = ["idle","walk","fly","sing","watch","sun","sleep","eat","peck","poop","happy","hide","shake","puff","shiver","forage","miss"]
                let ok = (beh?.isVisible ?? false) && okStates.contains(st) && Effect.active.count <= 3   // 苏醒后 think 已开跑,任意合法状态
                done(ok, "state=\(st) effects=\(Effect.active.count) visible=\(beh?.isVisible ?? false)")
                // 注:唤醒后 refall=0(屎不重落)由 runner 在日志段内 grep 断言
            }
        case "menubar":
            runMenuBarTest(done)
        case "more":
            runMoreTest(done)
        case "ui":
            DispatchQueue.main.asyncAfter(deadline:.now()+1.65) {
                let face = self.makeMenuFace()
                let vc = NSViewController()
                vc.view = face
                let panel = NSPanel(contentRect:face.bounds,styleMask:[.borderless],backing:.buffered,defer:false)
                panel.appearance = face.appearance
                panel.contentViewController = vc
                panel.isReleasedWhenClosed = false
                face.layoutSubtreeIfNeeded()
                var saved = false
                if let r = face.bitmapImageRepForCachingDisplay(in:face.bounds) {
                    face.cacheDisplay(in:face.bounds,to:r)
                    if let d = r.representation(using:.png,properties:[:]),d.count>10000 {
                        do {
                            try d.write(to:PetRun.debugDirectory.appendingPathComponent("ui-menu.png"),options:.atomic)
                            saved = true
                        } catch { kfLog("test: menu snapshot failed") }
                    }
                }
                let dialogs = RiverPreview.capture(in:PetRun.debugDirectory)
                let controls = face.subviews.compactMap { $0 as? RiverControlButton }
                let menuFocus = !controls.isEmpty && controls.allSatisfy {
                    $0.focusRingType == .none && $0.cell?.focusRingType == NSFocusRingType.none
                }
                KFDialog.checkKeyWindow(in: PetRun.debugDirectory) { focus in
                    let clicked = face.activate(.mishap)
                    DispatchQueue.main.asyncAfter(deadline:.now()+1.15) {
                        let active = self.petController.petView.state == "miss"
                        done(saved && dialogs && clicked && active && menuFocus && focus,
                             "menu=\(saved) panels=\(dialogs) trigger=\(active) menuFocus=\(menuFocus) focus=\(focus)")
                    }
                }
            }
        case "audio":
            runAudioTest(done)
        case "themecycle", "assets":
            DispatchQueue.main.asyncAfter(deadline:.now()+0.6) {
                let lib = SpriteLibrary.shared
                let (loaded,total) = lib.validateThemeFrames()
                let states = KFCore.Anim.allCases.map { $0.name } + ["visitor_idle","visitor_fly","visitor_sing"]
                let root = Bundle.main.resourceURL?.appendingPathComponent("Sprites")
                let dirs = root.flatMap { try? FileManager.default.contentsOfDirectory(atPath:$0.path) } ?? []
                let ok = dirs.filter { !$0.hasPrefix(".") } == ["fluff"] && lib.currentTheme == "fluff"
                    && loaded == total && total == lib.manifest.sequences.values.reduce(0, { $0 + $1.count })
                    && Set(states) == Set(lib.manifest.sequences.keys) && Set(states) == Set(lib.manifest.fps.keys)
                    && states.allSatisfy { lib.sequence($0)?.isEmpty == false }
                    && lib.sequence("miss")?.count == 99 && lib.fps("miss") == 15
                    && lib.cachedBytes <= SpriteLibrary.frameBudget && lib.cachedCount <= SpriteLibrary.frameLimit
                kfLog("TEST theme=fluff frames=\(loaded) total=\(total) cached=\(lib.cachedCount) bytes=\(lib.cachedBytes) ok=\(ok)")
                done(ok,"fluff:\(loaded)/\(total)")
            }
        case "miss":
            let lib = SpriteLibrary.shared
            let view = petController.petView
            let theme = Settings.shared.theme
            let items = menuModel
            guard let index = items.items.firstIndex(where: { $0.action == #selector(doMiss) }),
                  let seq = lib.sequence("miss"), seq.count == 99, lib.fps("miss") == 15 else {
                done(false, "menu or sequence missing")
                return
            }
            var samples = Set<String>()
            var restored = false
            var captures = 0
            view.didDisplayFrame = { [weak self, weak view] in
                guard let self, let view else { return }
                if view.state == "miss", let frame = seq.firstIndex(of: view.lastName) {
                    samples.insert(view.lastName)
                    if captures < 6, frame >= [0, 18, 37, 52, 72, 92][captures] {
                        self.writeDebugSnapshot("kf_miss_\(captures)")
                        captures += 1
                    }
                } else if !samples.isEmpty, view.state == "idle", lib.sequence("idle")?.contains(view.lastName) == true {
                    restored = true
                }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.7) {
                self.writeDebugSnapshot("kf_before")
                items.performActionForItem(at: index)
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 9.8) {
                view.didDisplayFrame = nil
                let ok = captures == 6 && restored && lib.currentTheme == theme && lib.cachedCount <= SpriteLibrary.frameLimit
                    && lib.cachedBytes <= SpriteLibrary.frameBudget && samples.count >= min(70, Set(seq).count)
                done(ok, "theme=\(theme) distinct=\(samples.count) restored=\(restored) snapshots=\(captures) cached=\(lib.cachedCount) bytes=\(lib.cachedBytes)")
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
                let alive = ["idle","walk","fly","sing","watch","sun","sleep","eat","peck","poop","happy","hide","shake","puff","shiver","forage","miss","egg"].contains(st)
                done(shown && alive, "visible=\(shown) state=\(st)")
            }
        case "scene_fish", "scene_weather", "scene_guests":
            SceneAudit.start(name, behavior: petController.behavior, view: petController.petView, done: done)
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
            DispatchQueue.main.asyncAfter(deadline: .now() + 12.0) {
                let ok = !Growth.shared.shouldHatch
                    && Growth.shared.hatchCount == hatchBefore + 1
                    && Growth.shared.intimacy == 40
                PetRun.defaults.removeObject(forKey: "kingfisher.growth.intimacy")
                PetRun.defaults.removeObject(forKey: "kingfisher.growth.hatchCount")
                done(ok, "hatch×\(Growth.shared.hatchCount) intimacy=\(Growth.shared.intimacy)(事件应已播+回落40)")
            }
        default:
            done(false, "unknown-scenario")
        }
    }

    /// KF_AUDIO opts into actual, brief output. Check progression in AVAudioPlayer,
    /// rejoining mid-scene, changing rate and cancellation against the real menu actions.
    private func runAudioTest(_ finish:@escaping (Bool,String)->Void) {
        guard PetRun.isIsolated,PetRun.canPlayAudio else { finish(false,"KF_AUDIO=1 required"); return }
        let lib=SpriteLibrary.shared
        var errors=[String]()
        var prior=0.0
        func check(_ ok:Bool,_ label:String) {
            kfLog("audio test \(label) playing=\(lib.liveCue) at=\(lib.cueElapsed) rate=\(lib.cueRate) ok=\(ok)")
            if !ok { errors.append(label) }
        }
        func after(_ delay:TimeInterval,_ block:@escaping ()->Void) {
            DispatchQueue.main.asyncAfter(deadline:.now()+delay,execute:block)
        }
        after(1.65) { self.doSing() }
        after(1.79) { check(lib.liveCue=="sing" && lib.cueElapsed>0,"sing") }
        after(1.84) { self.doSing() }
        after(2.02) { check(lib.liveCue=="sing" && lib.cueElapsed>0,"repeat-sing") }
        after(2.1) { self.doMiss() }
        after(3.45) {
            check(lib.liveCue=="miss" && lib.cueElapsed>0,"miss")
            prior=lib.cueElapsed
            Settings.shared.speed=1.25
        }
        after(3.8) {
            check(lib.cueElapsed>prior+0.2 && abs(lib.cueRate-1.25)<0.01,"speed")
            prior=lib.cueElapsed
            self.toggleSound()
        }
        after(3.96) {
            check(lib.liveCue.isEmpty,"mute")
            self.toggleSound()
        }
        after(4.23) {
            check(lib.liveCue=="miss" && lib.cueElapsed>prior,"resume")
            Settings.shared.speed=1
            self.petController.behavior.petViewWasClicked()
        }
        after(4.35) {
            check(lib.liveCue=="happy" && lib.cueElapsed>0,"click")
            lib.mutedForSleep=true
            self.previewSound()
            check(lib.liveCue.isEmpty,"sleep")
            lib.mutedForSleep=false
        }
        after(4.65) { self.previewSound() }
        after(4.73) {
            check(lib.liveCue=="peep_0","preview")
            lib.pauseAllPeeps()
            finish(errors.isEmpty,"failures=\(errors)")
        }
    }

    /// 调试:把当前视图渲染成 PNG 并记录窗口信息(不经过屏幕录制权限)
    private func writeDebugSnapshot(_ name: String = "kf_snapshot") {
        let view = petController.petView
        let lib = SpriteLibrary.shared
        let info = """
        主题 = \(lib.currentTheme)
        动作 = \(view.state)
        当前帧 = \(view.lastName)
        缓存 = \(lib.cachedCount) 张 / \(lib.cachedBytes) 字节
        序列 = \(lib.manifest.sequences.keys.sorted().joined(separator: ","))
        窗口 frame = \(petController.window?.frame ?? .zero)
        屏幕 frame = \(NSScreen.main?.frame ?? .zero)
        可见 frame = \(NSScreen.main?.visibleFrame ?? .zero)
        视图 bounds = \(view.bounds)
        """
        let dir = PetRun.debugDirectory
        try? info.write(to: dir.appendingPathComponent(name + "_debug.log"), atomically: true, encoding: .utf8)
        view.layoutSubtreeIfNeeded()
        // Use the view's AppKit coordinates, including the flipped geometry and backing scale.
        // A raw CALayer.render(in:) into a y-up bitmap reverses this layer-backed NSView.
        guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        if let data = rep.representation(using: .png, properties: [:]) {
            try? data.write(to: dir.appendingPathComponent(name + ".png"), options: .atomic)
        }
    }

    // MARK: - 菜单栏
    /// Exercise the real status-item popover, including the time in which a
    /// transient popover would normally dismiss. No screen capture is required.
    private func runMoreTest(_ done: @escaping (Bool, String) -> Void) {
        guard PetRun.isIsolated, let sender = statusItem.button, let crack = crackCtl else {
            done(false,"no status button or crack controller")
            return
        }
        let originalBird = crack.bird
        var errors = [String]()
        func verify(_ ok: Bool, _ reason: String) { if !ok { errors.append(reason) } }
        func finish() {
            self.riverPopover.performClose(nil)
            crack.clear()
            crack.bird = originalBird
            done(errors.isEmpty,errors.isEmpty ? "plain=ok crack=ok language=ok back=ok repair=ok" :
                    errors.joined(separator:","))
        }
        func snapshot(_ view: NSView, _ name: String) -> Bool {
            view.layoutSubtreeIfNeeded()
            guard let rep = view.bitmapImageRepForCachingDisplay(in:view.bounds) else { return false }
            view.cacheDisplay(in:view.bounds,to:rep)
            guard let bytes = rep.representation(using:.png,properties:[:]), bytes.count > 10000 else { return false }
            do {
                try bytes.write(to:PetRun.debugDirectory.appendingPathComponent(name+".png"),options:.atomic)
                return true
            } catch { return false }
        }
        func hasImpact(_ point: NSPoint) -> Bool {
            NSApp.windows.contains { win in
                guard win.level == .statusBar, win.isVisible, win.ignoresMouseEvents, win.frame.contains(point) else { return false }
                let p = win.convertPoint(fromScreen:point)
                return win.contentView?.layer?.sublayers?.contains(where: {
                    $0.mask is CAShapeLayer && hypot($0.position.x-p.x,$0.position.y-p.y) < 3
                }) == true
            }
        }
        func check(_ withCrack: Bool) {
            let tag = withCrack ? "crack" : "plain"
            guard let face = self.menuFace, let win = face.window, let more = face.moreButton,
                  self.riverPopover.isShown, win.isVisible else {
                verify(false,tag+"-not-open")
                finish()
                return
            }
            func stillOpen() -> Bool {
                self.riverPopover.isShown && self.riverPopover.contentViewController?.view === face &&
                face.window === win && win.isVisible
            }
            func usable(_ button: NSButton?) -> Bool {
                guard let button, button.isEnabled, !button.isHiddenOrHasHiddenAncestor,
                      !button.visibleRect.isEmpty, button.window === win else { return false }
                let center = NSPoint(x:button.bounds.midX,y:button.bounds.midY)
                return face.hitTest(button.convert(center,to:face.superview)) === button
            }
            let point = win.convertPoint(toScreen:more.convert(NSPoint(x:more.bounds.midX,y:more.bounds.midY),to:nil))
            if withCrack {
                // Match the menu's display even when the pet lives on another monitor.
                crack.bird = win
                crack.peck(at:point)
            }
            verify(hasImpact(point) == withCrack, tag+"-overlay")
            verify(usable(more),tag+"-more-hit")
            verify(face.activate(.more),tag+"-more")
            DispatchQueue.main.asyncAfter(deadline:.now()+0.34) {
                guard stillOpen(), let page = face.currentPage, page.page == "more" else {
                    verify(false,tag+"-lost-popover")
                    finish()
                    return
                }
                verify(snapshot(face,withCrack ? "ui-more-crack" : "ui-more"),tag+"-png")
                verify(usable(page.backButton) && usable(page.button("repair")),tag+"-hit")
                verify(usable(page.button("language")),tag+"-language-hit")
                verify(usable(page.button("album")),tag+"-album-hit")
                page.button("album")?.performClick(nil)
                if let album=face.currentPage, album.page=="album" {
                    verify(stillOpen() && GrowthAlbum.keys.allSatisfy { album.button("memory-"+$0) != nil },tag+"-album")
                    if !withCrack { verify(snapshot(face,"ui-album"),"album-png") }
                    album.backButton.performClick(nil)
                } else { verify(false,tag+"-no-album") }
                verify(usable(page.button("scenes")),tag+"-scenes-hit")
                page.button("scenes")?.performClick(nil)
                if let child = face.currentPage, child.page == "scenes" {
                    verify(stillOpen() && (9...17).allSatisfy { child.button("scene-\($0)")?.isEnabled == true },tag+"-scenes")
                    if !withCrack { verify(snapshot(face,"ui-scenes"),"scene-png") }
                    child.backButton.performClick(nil)
                } else { verify(false,tag+"-no-scenes") }
                page.button("language")?.performClick(nil)
                if let child = face.currentPage, child.page == "language" {
                    verify(stillOpen() && usable(child.button("lang-system")),tag+"-language")
                    if !withCrack { verify(snapshot(face,"ui-more-language"),"language-png") }
                    child.backButton.performClick(nil)
                } else { verify(false,tag+"-no-language") }
                verify(face.currentPage === page && stillOpen(),tag+"-nested-back")
                if withCrack {
                    verify(hasImpact(point),"lost-impact")
                    page.button("repair")?.performClick(nil)
                    verify(stillOpen() && !hasImpact(point),"repair")
                    verify(snapshot(face,"ui-more-repaired"),"repair-png")
                }
                page.backButton.performClick(nil)
                verify(stillOpen() && face.currentPage == nil && usable(more),tag+"-back")
                if withCrack {
                    verify(snapshot(face,"ui-more-back"),"back-png")
                    finish()
                } else {
                    check(true)
                }
            }
        }
        DispatchQueue.main.asyncAfter(deadline:.now()+1.15) {
            crack.clear()
            self.presentRiverMenu(sender)
            DispatchQueue.main.asyncAfter(deadline:.now()+0.50) { check(false) }
        }
    }

    private func makeMenuFace() -> RiverMenu {
        let status = [weather.statusMenuItem, lanStatusItem]
            .compactMap { row -> String? in
                guard let row, !row.isHidden else { return nil }
                return row.title
            }.joined(separator:"  ·  ")
        let ui = RiverMenu(visible:petController?.behavior.isOnScreen == true,
                           status:status,needsAccess:dnd.axBroken,popover:riverPopover) { [weak self] choice,source in
            guard let self else { return }
            if choice == .more {
                if let face = source.superview as? RiverMenu { self.openMore(in:face) }
                return
            }
            if choice == .sound { self.toggleSound(); return }
            if choice == .audition { self.previewSound(); return }
            self.riverPopover.performClose(nil)
            switch choice {
            case .call: self.callOver()
            case .sing: self.doSing()
            case .mishap: self.doMiss()
            case .feed: self.doFeed()
            case .fish: self.doFish()
            case .perch: self.doPerch()
            case .peck: self.doPeck()
            case .visibility: self.toggleVisibility()
            case .settings: self.showSettings()
            case .quit: self.quit()
            case .access: self.openAccessibilitySettings()
            case .sound,.audition,.more: break
            }
        }
        menuFace = ui
        return ui
    }

    // Present additional actions as pages of the existing popover. Opening
    // an NSMenu from a transient popover starts a second tracking session and
    // can dismiss the popover, particularly when a glass overlay is present.
    private func openMore(in face: RiverMenu) {
        typealias E = RiverMore.Entry
        let t = RiverStyle.text
        menuNeedsUpdate(menuModel)
        func entry(_ id: String, _ action: Selector, _ icon: String) -> E? {
            guard let it = menuModel.items.first(where: { $0.action == action && !$0.isHidden }) else { return nil }
            return E(id, it, icon: icon)
        }
        var groups = [[E]]()
        groups.append([
            sceneMenu.map { E("scenes",$0,icon:"sun_3") },
            entry("peck",#selector(doPeck),"peck_3"),
            entry("repair",#selector(repairScreen),"bandage")
        ].compactMap { $0 })
        let album = NSMenuItem(title:t("成长相册","First moments"), action:nil, keyEquivalent:"")
        album.submenu = NSMenu(title: album.title)
        groups.append([E("album", album, icon:"photo.on.rectangle", detail:"\(GrowthAlbum.count) / 5")])
        var neighbors = [E]()
        if let it = lanVisitItem, !it.isHidden {
            neighbors.append(E("visit",it,icon:"visitor_fly_4",title:Language.t("lan.visitMenu")))
        }
        if let it = lanFishItem, !it.isHidden {
            neighbors.append(E("fish",it,icon:"fly_fish_3",title:Language.t("lan.fishMenu")))
        }
        groups.append(neighbors)
        var preferences = [E]()
        if let login = autoLoginMenuItem {
            let text = login.title == Language.t("menu.autoLogin") ? login.title :
                t("在系统设置中允许自启…","Allow login in System Settings…")
            preferences.append(E("login", login, icon:"sunrise", title:text))
        }
        if let it = menuModel.items.first(where: { $0.submenu?.items.first?.action == #selector(switchLanguage(_:)) }) {
            let current = it.submenu?.items.first { $0.state == .on }?.title ?? ""
            preferences.append(E("language",it,icon:"globe",detail:current))
        }
        groups.append(preferences)
        var info = [
            entry("update",#selector(checkUpdate),"arrow.triangle.2.circlepath"),
            entry("about",#selector(showAbout),"info.circle")
        ].compactMap { $0 }
        if let dev = menuModel.items.first(where: { $0.submenu != nil && $0.title.hasPrefix("🧪") }) {
            info.append(E("developer",dev,icon:"hammer",title:t("开发测试","Developer tools")))
        }
        groups.append(info)
        presentMorePage(in: face, id:"more", title:t("更多","More"),
                        subtitle:t("翡 · 小毛团","Fei · Fluff"), bird:"watch_3", groups:groups)
    }

    private func presentMorePage(in face: RiverMenu, id: String, title: String, subtitle: String,
                                 bird: String, groups: [[RiverMore.Entry]]) {
        let page = RiverMore(frame:face.bounds,page:id,title:title,detail:subtitle,bird:bird,groups:groups,
            back: { [weak face] in face?.pop() },
            select: { [weak self,weak face] row in
                guard let self, let face else { return }
                self.chooseMore(row, in:face)
            })
        face.push(page)
    }

    private func chooseMore(_ entry: RiverMore.Entry, in face: RiverMenu) {
        let item = entry.item
        guard !item.isHidden, item.isEnabled else { return }
        dnd.menuInteracted()
        if let submenu = item.submenu {
            if entry.id == "album" {
                let rows=GrowthAlbum.items.map { moment in
                    let item=NSMenuItem(title:moment.title, action:nil, keyEquivalent:"")
                    return RiverMore.Entry("memory-"+moment.id,item,icon:moment.art,
                           detail:GrowthAlbum.date(moment.id) ?? RiverStyle.text("待收集","To discover"))
                }
                let g = Growth.shared
                let detail = RiverStyle.text("亲密度","Bond") + " \(g.intimacy)/100 · " + RiverStyle.text("孵化","Hatched") + " \(g.hatchCount)"
                presentMorePage(in:face,id:"album",title:entry.title,subtitle:detail,
                                bird:"happy_2",groups:[rows])
                return
            }
            if entry.id == "scenes" {
                let rows = zip(scenes, submenu.items).map { choice, menuItem in
                    RiverMore.Entry("scene-\(choice.action.rawValue)",menuItem,icon:choice.image)
                }
                presentMorePage(in:face,id:"scenes",title:entry.title,
                                subtitle:RiverStyle.text("点播一次，不改变天气设置","Play once · weather stays on auto"),
                                bird:"sun_3",groups:[Array(rows.prefix(4)),Array(rows.dropFirst(4))])
                return
            }
            let language = entry.id == "language"
            let peer = entry.id == "visit" || entry.id == "fish"
            if peer { menuNeedsUpdate(submenu) }
            var groups = [[RiverMore.Entry]()]
            for (index,child) in submenu.items.enumerated() where !child.isHidden {
                if child.isSeparatorItem {
                    groups.append([])
                    continue
                }
                let id = language ? "lang-" + (child.representedObject as? String ?? "") : "item-\(index)"
                let icon = language ? (id == "lang-system" ? "globe" : "character.bubble") :
                    (peer ? "visitor_idle_0" : "hammer")
                groups[groups.count-1].append(RiverMore.Entry(id,child,icon:icon))
            }
            let title = entry.id == "fish" ? RiverStyle.text("给邻居送条鱼","Share a fish") : entry.title
            let subtitle = language ? RiverStyle.text("选择界面语言","Choose a language") :
                peer ? RiverStyle.text("选择已配对的邻居","Choose a paired neighbor") : ""
            presentMorePage(in:face,id:entry.id,title:title,subtitle:subtitle,
                            bird:peer ? "visitor_idle_0" : "sing_4",groups:groups)
            return
        }
        guard let action = item.action else { return }
        // A repair can be acknowledged in place. Only a final action that
        // leaves the menu (e.g. peck, update, language change) needs dismissal.
        if entry.id == "repair" {
            if NSApp.sendAction(action,to:item.target,from:item) { face.currentPage?.confirmRepair() }
            return
        }
        riverPopover.performClose(nil)
        NSApp.sendAction(action,to:item.target,from:item)
    }

    @objc private func openRiverMenu(_ sender: NSStatusBarButton) {
        if riverPopover.isShown { riverPopover.performClose(nil); return }
        dnd.menuInteracted()
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true {
            showNativeMenu(sender)
            return
        }
        presentRiverMenu(sender)
    }

    private func showNativeMenu(_ sender: NSStatusBarButton) {
        menuModel.popUp(positioning:nil,at:NSPoint(x:0,y:sender.bounds.maxY),in:sender)
    }

    private func presentRiverMenu(_ sender: NSStatusBarButton) {
        let vc = NSViewController()
        vc.view = makeMenuFace()
        vc.preferredContentSize = vc.view.frame.size
        riverPopover.contentViewController = vc
        riverPopover.contentSize = vc.view.frame.size
        riverPopover.behavior = .transient
        riverPopover.animates = true
        riverPopover.show(relativeTo:sender.bounds,of:sender,preferredEdge:.minY)
        // Keep translucent status-bar-level artwork below this menu.
        if let window = vc.view.window, window.level.rawValue < NSWindow.Level.popUpMenu.rawValue {
            window.level = .popUpMenu
        }
        vc.view.window?.makeFirstResponder(nil)
    }

    @objc private func previewSound() { SpriteLibrary.shared.previewSound() }

    private func configureStatusItem() {
        let menu = NSMenu()
        menu.autoenablesItems = false
        interactionItems.removeAll()
        func interaction(_ key: String, _ symbol: String, _ action: Selector) {
            let mi = item(Language.t(key), action: action)
            mi.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            if key == "menu.miss" { mi.toolTip = Language.t("menu.missHint") }
            interactionItems.append(mi)
            menu.addItem(mi)
        }
        interaction("menu.callOver", "hand.wave", #selector(callOver))
        interaction("menu.fish", "fish", #selector(doFish))
        interaction("menu.miss", "water.waves", #selector(doMiss))
        interaction("menu.sing", "music.note", #selector(doSing))
        interaction("menu.feed", "heart", #selector(doFeed))
        interaction("menu.perch", "macwindow", #selector(doPerch))
        interaction("menu.peck", "cursorarrow.click", #selector(doPeck))
        let scene = NSMenuItem(title: RiverStyle.text("场景","Scenes"), action:nil, keyEquivalent:"")
        let list = NSMenu()
        list.autoenablesItems = false
        for option in scenes {
            let choice = item(option.title,action:#selector(playScene(_:)))
            choice.tag = Int(option.action.rawValue)
            list.addItem(choice)
        }
        scene.submenu = list
        sceneMenu = scene
        interactionItems.append(scene)
        menu.addItem(scene)
        menu.addItem(.separator())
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
        if let button = statusItem.button {
            let icon = RiverStyle.art("tray") ?? SpriteLibrary.shared.portrait(theme:"fluff",size:21)
            icon?.size = NSSize(width:21,height:21)
            icon?.isTemplate = false
            button.image = icon
            button.toolTip = Language.t("statusitem.tooltip")
            button.setAccessibilityLabel(Language.t("ax.tooltip"))
            button.target = self
            button.action = #selector(openRiverMenu(_:))
            button.sendAction(on:[.leftMouseUp,.rightMouseUp])
        }
        soundMenuItem = item(Language.t("menu.soundOn"), action: #selector(toggleSound))
        menu.addItem(soundMenuItem)
        let testSound = item(Language.t("menu.previewSound"),action:#selector(previewSound))
        previewMenuItem = testSound
        menu.addItem(testSound)
        autoLoginMenuItem = item(Language.t("menu.autoLogin"), action: #selector(toggleAutoLogin))
        autoLoginMenuItem.isEnabled = !PetRun.isIsolated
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
        cuItem.isEnabled = !PetRun.isIsolated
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
        menuModel = menu
        for it in menu.items {
            let icons: [Selector:String] = [
                #selector(quit):"power", #selector(toggleAutoLogin):"sunrise",
                #selector(checkUpdate):"arrow.triangle.2.circlepath",#selector(showAbout):"info.circle",
                #selector(repairScreen):"bandage",#selector(showSettings):"slider.horizontal.3",
                #selector(toggleVisibility):"eye",#selector(previewSound):"waveform"
            ]
            if let tag=it.action,let name=icons[tag] { it.image = NSImage(systemSymbolName:name,accessibilityDescription:nil) }
        }
        langItem.image = NSImage(systemSymbolName:"globe",accessibilityDescription:nil)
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
        AccessNotice.show(path: Bundle.main.bundleURL.path) { _ in }
    }
    @objc private func devDlgUpdate() {
        KFDialog.show(title: "发现新版本", message: "当前 v2.1.1。前往下载?",
                      buttons: ["下载并更新", "打开 Releases 页", "稍后"]) { _ in }
    }
    @objc private func devDlgLatest() {
        KFDialog.show(title: "已是最新版本", message: "v2.1.1", buttons: [Language.t("update.ok")]) { _ in }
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
            settingsWindowController?.neighborsChanged()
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
        if menu === menuModel {
            refreshLoginItem()
            let visible = petController?.behavior.isOnScreen == true
            for mi in interactionItems { mi.isEnabled = visible }
            return
        }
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
                ? name + " · " + String(format: Language.t("lan.visitCooldownLeft"), lan.visitCooldownRemainingMinutes(name))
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
        soundMenuItem.image = NSImage(systemSymbolName:Settings.shared.soundOn ? "speaker.wave.2" : "speaker.slash",accessibilityDescription:nil)
        previewMenuItem?.isEnabled = Settings.shared.soundOn
        menuFace?.updateAudio()
        refreshLoginItem()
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

    @objc private func doMiss() {
        guard petController.behavior.isOnScreen else { return }
        petController.behavior.startMiss()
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
        poopCtl?.setAllHidden(true)
        branchCtl?.hideNow()
        kfLog("willSleep done effects=\(Effect.active.count)")
    }

    /// 先清场，确认屏幕亮起且未处于全屏勿扰后再恢复各层。
    @objc private func systemDidWake() {
        kfLog("didWake effects=\(Effect.active.count)")
        Effects.clearAll()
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
            if !PetRun.isIsolated { self.watchdog.start() }
            if self.petController?.behavior.isVisible == true,   // 隐藏鸟不空转
               self.petController?.behavior.dndActive == false {   // 评审 A7:勿扰中唤醒也不空转(窗口还 orderOut 着)
                self.crackCtl?.setVisible(true)
                self.poopCtl?.setAllHidden(false)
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
            refreshMenuState()
            if Settings.shared.soundOn {
                if let view=petController?.petView,view.state=="miss" {
                    SpriteLibrary.shared.syncMishap(with:view)
                } else { SpriteLibrary.shared.previewSound() }
            }
        case "kingfisher.settings.speed":
            SpriteLibrary.shared.updateMishapRate()
        case "kingfisher.settings.weatherEnabled", "kingfisher.settings.weatherCity",
             "kingfisher.settings.weatherProvider", "kingfisher.settings.weatherKey",
             "kingfisher.settings.weatherHost":
            if PetRun.canUseServices { weather.settingsChanged() }
        case "kingfisher.settings.lanBirds":
            if PetRun.canUseServices { LanBirds.shared.setEnabled(Settings.shared.lanBirds) }
            lanStatusItem?.isHidden = !Settings.shared.lanBirds
            lanVisitItem?.isHidden = !Settings.shared.lanBirds
            lanFishItem?.isHidden = !Settings.shared.lanBirds
            refreshLanMenu()
        default: break
        }
    }

    private func refreshLoginItem() {
        guard !PetRun.isIsolated else { return }
        let status = SMAppService.mainApp.status
        autoLoginMenuItem.state = status == .enabled ? .on : .off
        autoLoginMenuItem.title = status == .requiresApproval
            ? RiverStyle.text("在系统设置中允许开机自启…", "Allow launch at login in System Settings…")
            : Language.t("menu.autoLogin")
    }

    @objc private func toggleAutoLogin() {
        guard !PetRun.isIsolated else { return }
        let service = SMAppService.mainApp
        defer { refreshLoginItem() }
        do {
            switch service.status {
            case .enabled:
                try service.unregister()
                PetRun.defaults.set(false, forKey: Self.kAutoLogin)
            case .notRegistered:
                try service.register()
                PetRun.defaults.set(true, forKey: Self.kAutoLogin)
                if service.status == .requiresApproval { SMAppService.openSystemSettingsLoginItems() }
            default:
                SMAppService.openSystemSettingsLoginItems()
            }
        } catch {
            kfLog("login: \(error.localizedDescription)")
            KFDialog.show(title: Language.t("menu.autoLogin"), message: error.localizedDescription,
                          buttons: [RiverStyle.text("打开系统设置", "Open System Settings"), Language.t("update.later")]) { index in
                if index == 0 { SMAppService.openSystemSettingsLoginItems() }
            }
        }
    }

    public func applicationWillTerminate(_ notification: Notification) {
        petController?.behavior.savePosition()
        PetRun.clearIsolatedDefaults()
    }

    /// 忽略菜单切换的短时窗口变化。真正进入全屏后应立即让出屏幕。
    public func menuWillOpen(_ menu: NSMenu) {
        dnd.menuInteracted()
    }

    @objc private func checkUpdate() {
        updater.checkNow()   // 拆分至 UpdateService(评审:AppDelegate 拆分)
    }

    @objc private func showAbout() {
        if let aboutDialog { aboutDialog.bringToFront(); return }
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev"
        let lib = SpriteLibrary.shared
        let subtitle = String(format: Language.t("about.version"), version) + " · " + Language.t("theme." + lib.currentTheme)
        aboutDialog = KFDialog.show(
            title: Language.t("about.title"), message: subtitle + "\n\n" + Language.t("about.body"),
            buttons: [Language.t("about.ok"), Language.t("about.github")], width: 400,
            icon: lib.portrait(theme: lib.currentTheme, size: 72)
        ) { index in
            if index == 1, let url = URL(string: "https://github.com/hizml/KingfisherPet") {
                NSWorkspace.shared.open(url)
            }
        }
    }

    @objc private func quit() {
        NSApp.terminate(nil)
    }
}

extension AppDelegate {
    /// Isolated status-item integration test. Only the test application's appearance
    /// changes. Save its own live popover content without capturing the desktop.
    private func runMenuBarTest(_ done: @escaping (Bool, String) -> Void) {
        guard PetRun.isIsolated, let sender = statusItem.button else {
            done(false, "missing isolated status item")
            return
        }
        let original = NSApp.appearance
        func dark(_ a: NSAppearance) -> Bool {
            a.bestMatch(from:[.darkAqua, .aqua]) == .darkAqua
        }
        let systemDark = dark(NSApp.effectiveAppearance)
        func stop(_ reason: String) {
            self.riverPopover.performClose(nil)
            NSApp.appearance = original
            done(false, reason)
        }
        func native() {
            // Observe the same NSMenu used by the right-click action. Verify
            // tracking, not just whether the command objects were allocated.
            let menu = self.menuModel
            let center = NotificationCenter.default
            var began = false
            let token = center.addObserver(forName: NSMenu.didBeginTrackingNotification,
                                           object: menu, queue: nil) { _ in began = true }
            let stopTracking = Timer(timeInterval: 0.55, repeats: false) { _ in menu.cancelTracking() }
            RunLoop.main.add(stopTracking, forMode: .common)
            self.showNativeMenu(sender)
            stopTracking.invalidate()
            center.removeObserver(token)
            let commands = menu.items.filter { !$0.isHidden && $0.isEnabled && $0.action != nil }
            let ok = began && !commands.isEmpty && commands.allSatisfy { !$0.title.isEmpty && $0.attributedTitle == nil }
            done(ok,"status=\(sender.window?.isVisible == true) systemDark=\(systemDark) appearanceSwitch=ok nativeTracking=\(began) nativeActions=\(commands.count)")
        }
        func capture(_ face: RiverMenu, _ label: String, expected: Bool) -> Bool {
            guard self.riverPopover.isShown, face.window?.isVisible == true,
                  face === self.menuFace, dark(face.effectiveAppearance) == expected else { return false }
            face.layoutSubtreeIfNeeded()
            face.displayIfNeeded()
            guard let bitmap = face.bitmapImageRepForCachingDisplay(in:face.bounds) else { return false }
            face.cacheDisplay(in:face.bounds, to:bitmap)
            guard let data = bitmap.representation(using:.png, properties:[:]) else { return false }
            let path = PetRun.debugDirectory.appendingPathComponent(label + ".png")
            do { try data.write(to:path, options:.atomic); return true } catch { return false }
        }
        func next(_ face: RiverMenu, _ i: Int) {
            let modes = [true, false, true]
            if i == modes.count {
                self.riverPopover.performClose(nil)
                NSApp.appearance = original
                DispatchQueue.main.asyncAfter(deadline:.now()+0.45) { native() }
                return
            }
            let expected = modes[i]
            NSApp.appearance = NSAppearance(named:expected ? .darkAqua : .aqua)
            DispatchQueue.main.asyncAfter(deadline:.now()+0.30) {
                guard let page = face.currentPage, page.page == "more",
                      capture(face, "more-\(i)", expected: expected) else { stop("more-\(i)"); return }
                page.backButton.performClick(nil)
                guard face.currentPage == nil, capture(face,"menu-\(i)", expected: expected),
                      face.activate(.more) else { stop("menu-\(i)"); return }
                next(face,i+1)
            }
        }
        DispatchQueue.main.asyncAfter(deadline:.now()+1.05) {
            sender.performClick(nil)
            DispatchQueue.main.asyncAfter(deadline:.now()+0.52) {
                guard let face = self.menuFace, capture(face,"system",expected:systemDark),
                      face.activate(.more) else { stop("system"); return }
                next(face,0)
            }
        }
    }
}
