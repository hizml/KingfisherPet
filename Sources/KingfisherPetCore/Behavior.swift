import AppKit
import Foundation

/// Translate the instant to the local time axis before computing the civil
/// day. This uses the offset at that instant, including DST, not 24h since
/// a historical midnight or an hour-long cache that can cross midnight.
package func localDay(_ date: Date, in zone: TimeZone = .autoupdatingCurrent) -> Int64 {
    Int64(floor((date.timeIntervalSince1970 + Double(zone.secondsFromGMT(for: date))) / 86400))
}

/// 宠物行为的壳侧执行器。
///
/// 判断全在 kf-core——两端共用的那颗"脑"(设计见 `docs/PLAN-kf-core.md`)。这个类只做三件事:
/// 1. 把平台事实(屏幕、鸟的位置、鼠标、设置)翻译成脑看得懂的 `KFCore.World`;
/// 2. 把脑的命令翻译成窗口移动 / 贴图 / 特效 / 叫声 / 成套的舞台动作;
/// 3. 把发生的事(点击、拖拽、锁屏、勿扰、邻居来访……)报给脑。
///
/// 这里**没有任何行为判断**,也只有**一个**定时器——执行器节拍。它开不开、开多快完全由脑说了算
/// ([`KFCore.Brain.wantsTick`]):锁屏 / 勿扰 / 隐藏 / 拖拽中脑说不用节拍,这里就一个定时器都不留(零空转);
/// 脑排了任何待办,处理完命令后的那一次同步就会把它重新点起来。
///
/// 坐标:脑用"y 向下、原点在鸟所在屏左上角"的本地坐标;这里负责与 NS 坐标互转。
final class Behavior: PetViewDelegate {

    private weak var window: NSWindow?
    private weak var view: PetView?

    /// 脑:判断全在它那里。对外只读(AppDelegate 的测试场景、DndMonitor、看门狗要看状态)
    let brain: KFCore.Brain
    private var weatherObserver: NSObjectProtocol?

    /// 排障追踪(KF_TRACE=1):脑进出的每条事件 / 命令、节拍的开关,各记一行日志,诊断时对账用
    private static let trace = ProcessInfo.processInfo.environment["KF_TRACE"] != nil

    /// 时钟(毫秒):与原实现同款单调钟——系统睡眠时不走,唤醒后不会补出一大段
    private var clock: () -> Int64 = { Int64((CACurrentMediaTime() * 1000).rounded()) }
    /// 最近一次喂给脑的时刻。脑发出移动命令时的"开始时刻"就是它,壳的插值据此对齐
    private var lastNow: Int64 = 0

    /// 进行中的移动(壳按帧插值;轨迹函数与脑共用同一个)
    private var moving: (spec: KFCore.Move, startedAt: Int64)?
    /// 只有普通捕鱼需要单独的水面。翻车的水面已在逐帧画面里。
    private var fishingPond: FishingPond?
    /// 正在跟踪的栖窗(脑用 TrackWindow 命令开关;每个节拍把它的矩形报给脑)
    private var tracked: CGWindowID?
    /// 栖窗矩形的缓存:查一次窗口要问 WindowServer(贵),最多 40ms 查一次。脑每 50ms 才看一眼,够新
    private var trackedCache: (at: Int64, rect: KFCore.Rect?)?

    /// 执行器节拍。平时 30Hz;移动中或栖在窗口上时 60Hz
    /// (栖窗跟随脑里是每 50ms 一查:30Hz 会拖成 66ms,60Hz 下正好 3 拍,与原实现的 20fps 一致)
    private var timer: Timer?
    private var timerFast = false

    /// 脚位基准:Behavior / Branch / PetView 共用(视觉校准为 26)
    static let feetOffsetConst: CGFloat = 26
    private let size = CGSize(width: 160, height: 160)

    weak var shadow: ShadowController?
    weak var crack: CrackController?
    weak var poopCtl: PoopController?
    weak var branch: BranchController?

    private static let kX = "kingfisher.lastX"
    private static let kY = "kingfisher.lastY"
    init(view: PetView, window: NSWindow) {
        self.view = view
        self.window = window
        brain = KFCore.Brain(seed: UInt64.random(in: 0...UInt64.max))
        view.delegate = self
        view.onMoved = { [weak self] in self?.shadow?.updateNow() }
        // 成长状态的所有者是脑:启动前把持久化的灌进去,并让 Growth 门面认得这个执行器
        brain.setGrowth(Growth.shared.stored())
        Growth.shared.owner = self
        // 天气快照更新 → 脑重算权重、处理迁移彩蛋 / 预警(主线程;服务侧已保证)
        weatherObserver = NotificationCenter.default.addObserver(
            forName: WeatherService.didUpdate, object: nil, queue: .main
        ) { [weak self] _ in self?.send(.weather(Self.weatherSnap())) }
    }

    deinit {
        fishingPond?.dismiss()
        timer?.invalidate()
        if let o = weatherObserver { NotificationCenter.default.removeObserver(o) }
    }

    // MARK: - 对外入口(AppDelegate / DndMonitor / Watchdog / Branch / Growth 在用)
    // 读状态直接问脑;每个方法只是"报一件事给脑",不做判断。

    var onWindow: Bool { brain.isOnWindow }
    var dragging: Bool { brain.isDragging }
    var isOnScreen: Bool { brain.isOnScreen }
    var isVisible: Bool { brain.isOnScreen }
    var isSleeping: Bool { brain.isUserSleeping }
    var dndActive: Bool { brain.isDnd }
    func currentStateForLog() -> String { brain.anim.name }
    func isResting() -> Bool { brain.isResting }
    var birdScreen: NSScreen? {
        // orderOut can clear NSWindow.screen. Moving focus to a different
        // display must not change which full-screen window hides this bird.
        if let window, window.screen == nil {
            let center = CGPoint(x:window.frame.midX, y:window.frame.midY)
            if let match = NSScreen.screens.first(where: { $0.frame.contains(center) }) { return match }
        }
        return screen
    }

    func enterDnd() { send(.dnd(on: true, active: true)) }
    func exitDnd() { send(.dnd(on: false, active: true)) }
    /// 勿扰退出时鸟本来就隐藏着:只清标志,不把鸟拉出来
    func clearDndFlag() { send(.dnd(on: false, active: false)) }

    /// 彻底暂停:系统睡眠前,或看门狗熔断(随后 `forceIdle` 恢复)
    func suspend() { send(.userAway(systemSleep: true)) }
    func forceIdle() { send(.forceIdle) }

    func sleepForUserAbsence(systemSleep: Bool) { send(.userAway(systemSleep: systemSleep)) }
    func wakeFromUserAbsence() { send(.userBack) }

    func startPoop() { send(.dev(.poop)) }
    func weatherShake() { send(.dev(.shake)) }
    func weatherRetreat() { send(.dev(.hide)) }
    func weatherShiver() { send(.dev(.shiver)) }
    func startPuff() { send(.dev(.puff)) }
    func feedFish() { send(.menu(.feed)) }
    func startFish() { send(.menu(.fish)) }
    func performScene(_ action: KFCore.MenuAction) { send(.menu(action)) }
    func startMiss() { send(.menu(.miss)) }
    func callOver() { send(.menu(.callOver)) }
    func startPerchWindow() { send(.menu(.perch)) }
    func startPeck() { send(.menu(.peck)) }
    func toggleVisibility() { send(.menu(.toggleVisibility)) }

    /// 隐藏:死掉 → 掉出屏幕。已经隐藏着就不动
    func fallAway() { if brain.isOnScreen { toggleVisibility() } }
    /// 显示:破壳而出。显示着就不动
    func hatchIn() { if !brain.isOnScreen { toggleVisibility() } }

    /// 用户主动唱(菜单)。用户点的永远不联动邻居——这条判断在脑里(`MenuAction.sing`);
    /// 参数只为兼容旧调用点,已无意义。
    func startSing(broadcast: Bool = false) { send(.menu(.sing)) }

    func lanAnswerPeep() { send(.lanPeep) }
    func lanVisit(from name: String, theme: String = "") { send(.lanVisit(name: name, theme: theme)) }
    func lanFishGift(from name: String) { send(.lanFish(name: name)) }
    func lanVisitDepart() { send(.lanDepart) }

    /// 屏幕布局变化:把鸟钳回当前屏可见区
    func clampToCurrentScreen() { send(.screenChanged) }

    // MARK: - 启动 / 位置记忆

    /// 启动:把记住的位置交给脑(还能用就回到那里,否则脑会放到右下角),然后破壳而出
    func start() {
        if Self.trace {
            // 屏幕尺寸(本地坐标)记在追踪开头:tools/check_trace.py 拿它核对每条移动的落点
            let s = makeWorld(now: clock()).screen
            kfLog("screen \(Int(s.w))×\(Int(s.h)) visible (\(Int(s.visible.x)),\(Int(s.visible.y)),\(Int(s.visible.w)),\(Int(s.visible.h)))")
        }
        var saved: KFCore.Point?
        let d = PetRun.defaults
        if let x = (d.object(forKey: Self.kX) as? NSNumber)?.doubleValue,
           let y = (d.object(forKey: Self.kY) as? NSNumber)?.doubleValue,
           x.isFinite, y.isFinite, let scr = NSScreen.screens.first(where: {
               $0.frame.contains(CGPoint(x: x + size.width / 2, y: y + size.height / 2))
           }) {
            // Restore on the original display before deriving local coordinates.
            window?.setFrameOrigin(CGPoint(x:x, y:y))
            // 记的是 NS 坐标的窗口原点(左下);脑要的是左上角的本地坐标
            saved = toLocal(CGPoint(x:x, y:y + size.height), on: scr)
        }
        send(.launch(saved: saved))
    }

    func savePosition() {
        guard let w = window, brain.isOnScreen, let scr = w.screen,
              scr.frame.contains(CGPoint(x:w.frame.midX, y:w.frame.midY)) else { return }
        PetRun.defaults.set(Double(w.frame.origin.x), forKey: Self.kX)
        PetRun.defaults.set(Double(w.frame.origin.y), forKey: Self.kY)
    }

    // MARK: - 执行器节拍

    private var screen: NSScreen? { window?.screen ?? NSScreen.main }

    /// 同步节拍:脑说不用就停表;要用就保证定时器在跑,且快慢档对得上。每次处理完命令后调一次。
    private func syncTimer() {
        let fast = moving != nil || brain.isOnWindow
        guard brain.wantsTick else {
            if timer != nil, Self.trace { kfLog("tick off") }
            timer?.invalidate()
            timer = nil
            return
        }
        if timer == nil || fast != timerFast {
            if Self.trace { kfLog("tick on \(fast ? "60Hz" : "30Hz")\(timer == nil ? "" : "(换档)")") }
            timer?.invalidate()
            let t = Timer(timeInterval: fast ? 1.0 / 60.0 : 1.0 / 30.0, repeats: true) { [weak self] _ in self?.step() }
            t.tolerance = fast ? 0.002 : 0.01   // 允许系统合并唤醒,省电;对时长的影响在 10ms 内
            RunLoop.main.add(t, forMode: .common)
            timer = t
            timerFast = fast
        }
    }

    /// 一拍:先按帧推进进行中的移动,再让脑推进,最后执行它给的命令
    private func step() {
        let n = clock()
        lastNow = n
        if let m = moving {
            let t = Double(n - m.startedAt) / Double(max(1, m.spec.durMs))
            setBirdTopLeft(KFCore.pathPoint(from: m.spec.from, to: m.spec.to, flight: m.spec.flight,
                                            durMs: m.spec.durMs, t: t))
            if t >= 1 { moving = nil }
        }
        brain.tick(now: n, world: makeWorld(now: n))
        drain()
        syncTimer()
    }

    /// 报一件事给脑,并执行它由此产生的命令
    private func send(_ e: KFCore.BrainEvent) {
        let n = clock()
        lastNow = n
        if Self.trace { kfLog("ev \(e.trace)") }
        brain.send(e, now:n, world:makeWorld(now:n))
        let manual: Bool
        var repeatedCue: String?
        switch e {
        case .menu(.sing): manual = true; repeatedCue = "sing"
        case .menu(.feed): manual = true; repeatedCue = "eat"
        case .click: manual = true; repeatedCue = "happy"
        case .menu: manual = true
        default: manual = false
        }
        drain(direct: manual, repeatedCue: repeatedCue)
        syncTimer()
    }

    /// 回答脑的查询。用当下的时刻——回调可能在停表很久之后才来,不能拿旧时刻把脑的时钟拨回去。
    /// 不在这里执行命令:外层的 drain 循环会接着取。
    private func answer(_ e: KFCore.BrainEvent) {
        let n = clock()
        lastNow = n
        if Self.trace { kfLog("ev \(e.trace)") }
        brain.send(e, now: n, world: makeWorld(now: n))
    }

    /// 把脑攒下的命令全部执行完。执行中脑可能又产生新命令(比如查询的回答),所以循环到取空为止。
    private func drain(direct: Bool = false, repeatedCue: String? = nil) {
        defer {
            // 俯冲随时可能被拖拽、菜单或睡眠打断。出水那拍先执行 splash 再做检查。
            if let pond = fishingPond,
               (brain.anim != .hover && brain.anim != .dive) || brain.isDragging ||
                brain.isUserSleeping || brain.isDnd || !brain.isOnScreen {
                pond.dismiss()
                fishingPond = nil
            }
        }
        var rounds = 0
        while true {
            let cmds = brain.takeCommands()
            if cmds.isEmpty { return }
            for c in cmds { execute(c) }
            SpriteLibrary.shared.renderAudio(cmds, view: view, direct: direct, repeatedCue: repeatedCue)
            rounds += 1
            if rounds > 50 {
                // 不该发生:命令与回答互相触发不止。丢掉剩余的,留日志
                kfLog("brain: 命令循环不止(\(rounds) 轮),中止本轮")
                _ = brain.takeCommands()
                return
            }
        }
    }

    // MARK: - 平台事实 → 脑的世界

    private func makeWorld(now n: Int64) -> KFCore.World {
        let scr = screen
        let frame = scr?.frame ?? .zero
        let vis = scr?.visibleFrame ?? NSScreen.main?.visibleFrame ?? .zero
        let s = Settings.shared
        let cursor = scr.map { toLocal(NSEvent.mouseLocation, on: $0) } ?? KFCore.Point(x: 0, y: 0)
        var perched: KFCore.Rect?
        if let id = tracked {
            if trackedCache == nil || n - trackedCache!.at >= 40 {
                let cg = WindowTracker.frameOfWindow(id: id)
                trackedCache = (n, scr.flatMap { sc in cg.map { toLocal(rect: cgToNS($0), on: sc) } })
            }
            perched = trackedCache?.rect
        } else {
            trackedCache = nil
        }
        let wallTime = Date()
        return KFCore.World(
            screen: KFCore.Screen(w: frame.width, h: frame.height,
                                 visible: KFCore.Rect(x: vis.minX - frame.minX, y: frame.maxY - vis.maxY, w: vis.width, h: vis.height)),
            origin: birdTopLeftLocal(),
            cursor: cursor,
            hour: DayRhythm.currentHour(),
            today: localDay(wallTime),
            unixMs: Int64((wallTime.timeIntervalSince1970 * 1000).rounded()),
            activity: s.activity,
            speed: s.speed,
            peckScreen: s.peckScreen,
            lanEnabled: LanBirds.shared.isEnabled,
            lanDuet: s.lanDuet,
            perchedRect: perched)
    }

    private static func weatherSnap() -> KFCore.WeatherSnap? {
        let svc = WeatherService.shared
        guard let now = svc.now else { return nil }
        return KFCore.WeatherSnap(main: now.main, hot: now.hot, cold: now.cold,
                                 alertIds: svc.alerts.map { UInt64(KFCore.machineHash($0.id), radix: 16) ?? 0 })
    }

    // MARK: - 坐标互转(NS:y 向上、原点在主屏左下 → 本地:y 向下、原点在鸟所在屏左上角)

    private func toLocal(_ p: CGPoint, on scr: NSScreen) -> KFCore.Point {
        KFCore.Point(x: p.x - scr.frame.minX, y: scr.frame.maxY - p.y)
    }

    private func toLocal(rect r: CGRect, on scr: NSScreen) -> KFCore.Rect {
        KFCore.Rect(x: r.minX - scr.frame.minX, y: scr.frame.maxY - r.maxY, w: r.width, h: r.height)
    }

    private func toNS(_ p: KFCore.Point, on scr: NSScreen) -> CGPoint {
        CGPoint(x: p.x + scr.frame.minX, y: scr.frame.maxY - p.y)
    }

    /// 鸟窗左上角(本地)→ NS 窗口原点(左下)
    private func windowOrigin(_ p: KFCore.Point, on scr: NSScreen) -> CGPoint {
        CGPoint(x: p.x + scr.frame.minX, y: scr.frame.maxY - p.y - size.height)
    }

    /// 鸟窗左上角的本地坐标
    private func birdTopLeftLocal() -> KFCore.Point {
        let f = window?.frame ?? .zero
        guard let scr = screen else { return KFCore.Point(x: f.minX, y: -f.maxY) }
        return toLocal(CGPoint(x: f.minX, y: f.maxY), on: scr)
    }

    /// 把鸟窗左上角放到本地点(并刷新阴影)
    private func setBirdTopLeft(_ p: KFCore.Point) {
        guard let scr = screen else { return }
        window?.setFrameOrigin(windowOrigin(p, on: scr))
        shadow?.updateNow()
    }

    /// WindowTracker 给的是 CG 坐标(y 向下、原点在主屏左上)→ NS。锚定主屏(`screens[0]`),与 WindowTracker 同一口径
    private func cgToNS(_ r: CGRect) -> CGRect {
        let mainH = NSScreen.screens.first?.frame.height ?? 0
        return CGRect(x: r.minX, y: mainH - r.maxY, width: r.width, height: r.height)
    }

    // MARK: - 脑的命令 → 平台动作

    // KF_TEST 只在命令完成后观察状态，不另建一套行为机。
    var sceneObserver: ((KFCore.Command) -> Void)?
    func injectSceneWeather(_ kind: WeatherKind, alerts: [UInt64] = []) {
        guard PetRun.isIsolated else { return }
        send(.weather(.init(main: kind, hot: kind == .hot, cold: kind == .cold, alertIds: alerts)))
    }

    private func execute(_ c: KFCore.Command) {
        defer { sceneObserver?(c) }
        if Self.trace { kfLog("cmd \(c.trace)") }
        let scr = screen
        let wf = window?.frame ?? .zero
        switch c {
        case .move(let spec):
            moving = (spec, lastNow)
            setBirdTopLeft(KFCore.pathPoint(from: spec.from, to: spec.to, flight: spec.flight, durMs: spec.durMs, t: 0))
        case .teleport(let p):
            // 只挪位置,不动进行中的移动:脑要停会另发 cancelMove
            setBirdTopLeft(p)
        case .cancelMove:
            moving = nil
        case .anim(let a):
            // 离开盯蛋动作时撤掉被打断的蛋。正常孵化先发 childFlight，
            // 它已接管池化窗，后续的 happy 不会误收小鸟或其他访客。
            if a != .watch { VisitorService.shared.dismissEgg() }
            Effects.poseChanged(to: a)
            view?.state = a.name
            switch a {
            case .flyFish: GrowthAlbum.mark("fish")
            case .sing: GrowthAlbum.mark("sing")
            case .forage: GrowthAlbum.mark("forage")
            default: break
            }
            if a == .hover, let scr = scr {
                fishingPond?.dismiss()
                // dive_8 的喙尖落在 160 点鸟窗的 (40, 122)，朝右时镜像。
                let right = brain.isFacingRight
                let point = CGPoint(x: wf.minX + FishingPond.beakX(right),
                                    y: scr.visibleFrame.minY + FishingPond.contactHeight)
                fishingPond = FishingPond(impact: point, facingRight: right)
            }
        case .face(let right):
            view?.facingRight = right
        case .sound:
            break // paired with the animation by renderAudio after draining
        case .stopSounds:
            SpriteLibrary.shared.pauseAllPeeps()
        case .mute(let on):
            SpriteLibrary.shared.mutedForSleep = on
            if on { VisitorService.shared.hide(); Effects.clearAll() }
        case .effect(let e):
            executeEffect(e)
        case .dropPoop(let at):
            if let scr = scr { poopCtl?.dropPoop(at: toNS(at, on: scr)) }
        case .peckCrack(let at):
            if let scr = scr { crack?.peck(at: toNS(at, on: scr)) }
        case .branchShow(let feet):
            if let scr = scr { branch?.showAt(toNS(feet, on: scr)) }
        case .trackWindow(let id):
            tracked = id.map(CGWindowID.init)
            trackedCache = nil
        case .queryPerch(let token):
            // 最前面那个够大的普通窗口 + 它的实时矩形
            var perch: KFCore.Perch?
            if let scr = scr, let p = WindowTracker.frontPerch(birdWidth: size.width),
               let cg = WindowTracker.frameOfWindow(id: p.id) {
                perch = KFCore.Perch(id: UInt64(p.id), rect: toLocal(rect: cgToNS(cg), on: scr))
            }
            answer(.perchFound(token: token, perch: perch))
        case .queryOcclusion(let token, let at):
            let front = scr.flatMap { WindowTracker.frontWindowAt(nsPoint: toNS(at, on: $0)) }
            answer(.occlusion(token: token, front: front.map(UInt64.init)))
        case .cue(let cue):
            executeCue(cue)
        case .growth(let g):
            Growth.shared.persist(g)
        case .lanSendPeep:
            LanBirds.shared.sendPeep()
        case .visitor(let v):
            executeVisitor(v)
        case .toast(let t):
            switch t {
            case .visit(let name):
                kfLog("lan: 邻居串门 \(name)")
                Effects.toast(String(format: Language.t("lan.visitFrom"), name), at: CGPoint(x: wf.midX, y: wf.maxY), on: scr)
            case .fishGift(let name):
                kfLog("lan: 收到 \(name) 送的鱼")
                Effects.toast(String(format: Language.t("lan.fishFrom"), name), at: CGPoint(x: wf.midX, y: wf.maxY), on: scr)
            }
        case .log(let text):
            if !text.isEmpty { kfLog(text) }
        }
    }

    /// 特效。带绝对坐标的直接换算;带偏移的加在鸟窗左上角上(跟着鸟走)
    private func executeEffect(_ e: KFCore.Effect) {
        let scr = screen
        let wf = window?.frame ?? .zero
        func anchored(_ o: KFCore.Point) -> CGPoint { CGPoint(x: wf.minX + o.x, y: wf.maxY - o.y) }
        let center = CGPoint(x: wf.midX, y: wf.midY)
        switch e {
        case .splash(let at):
            if let pond = fishingPond {
                pond.splash()
                fishingPond = nil
            } else if let scr = scr {
                let p = toNS(at, on: scr)
                FishingPond(impact: p, facingRight: brain.isFacingRight).splash()
            }
        case .droplets:
            Effects.droplets(at: center, on: scr)
        case .rain:
            Effects.rain(above: center, on: scr)
        case .snow:
            Effects.snow(above: center, on: scr)
        case .sun(let at, let durMs):
            if let scr = scr { Effects.sun(at: toNS(at, on: scr), on: scr, duration: Double(durMs) / 1000) }
        case .notes(let offset):
            Effects.notes(at: anchored(offset), on: scr)
        case .mood(let mood, let offset):
            Effects.mood(mood == .snowflake ? "❄️" : "💢", above: anchored(offset), on: scr)
        case .zzz(let offset):
            Effects.zzz(at: anchored(offset), on: scr)
        case .zzzClear:
            Effects.dismissZzz()
        }
    }

    /// 成套的舞台指令。顺序照搬原实现——恢复顺序(裂纹 → 屎 → 鸟)是踩过坑的,别调
    private func executeCue(_ cue: KFCore.Cue) {
        switch cue {
        case .hatch:
            // 破壳而出:显示鸟窗与阴影,恢复帧动画 / 树枝 / 屎的定时器
            crack?.setVisible(true)
            poopCtl?.setAllHidden(false)
            view?.applyNow()
            shadow?.setVisible(true)
            window?.makeKeyAndOrderFront(nil)
            view?.resumeAnimation()
            branch?.resume()
            poopCtl?.resume()
        case .returnHome:
            // 串门回家:鸟已被脑放到屏幕边缘
            crack?.setVisible(true)
            poopCtl?.setAllHidden(false)
            view?.resumeAnimation()
            branch?.resume()
            poopCtl?.resume()
            window?.orderFrontRegardless()
            shadow?.updateNow()
            shadow?.setVisible(true)
        case .hidden, .away, .dndEnter:
            // 主窗离场后不能留下悬空的树枝、裂纹或冻结的落物。串门仍由脑通知回家。
            VisitorService.shared.hide()
            Effects.clearAll()
            window?.orderOut(nil)
            if case .hidden = cue {
                view?.state = "egg"
                view?.applyNow()
            }
            shadow?.setVisible(false)
            branch?.hideNow()
            poopCtl?.setAllHidden(true)
            crack?.setVisible(false)
            view?.suspendAnimation()
            branch?.suspend()
            poopCtl?.suspend()
        case .dndExit:
            // 恢复顺序从低到高:裂纹 → 屎 → 鸟(树枝由 tick 按需自动回来)
            crack?.setVisible(true)
            poopCtl?.setAllHidden(false)
            window?.orderFrontRegardless()
            view?.resumeAnimation()
            branch?.resume()
            poopCtl?.resume()
            shadow?.updateNow()
            shadow?.setVisible(true)
        case .resumeFrames:
            // 解锁必恢复逐帧动画:锁屏路径停过它
            view?.resumeAnimation()
        }
    }

    /// 访客演出由访客服务播放;它停稳时回来告诉脑(查询回答,不是新事件)
    private func executeVisitor(_ v: KFCore.Visitor) {
        let wf = window?.frame ?? .zero
        switch v {
        case .landed:
            GrowthAlbum.mark("visit")
        case .dismiss(let token):
            VisitorService.shared.dismissVisitor(token)
        case .pass(let token, let name, let theme):
            guard let scr = screen, window?.isVisible == true else {
                answer(.visitorFailed(token: token))
                return
            }
            // 邻居来串门(带名牌、穿对方皮肤)时本鸟应答一声;路过的访客停稳后本鸟若闲着也对一句
            let tagged = name != nil
            VisitorService.shared.visitorPass(token: token, near: wf, on: scr, birdSings: { [weak self] in
                guard let self = self else { return }
                self.answer(.visitorSettled(token: token, tagged: tagged))
                self.drain()
                self.syncTimer()
            }, nameTag: name, visitorTheme: theme)
        case .eggWobble(let at):
            guard let scr = screen else { return }
            VisitorService.shared.eggWobble(at: toNS(at, on: scr), on: scr)
        case .childFlight(let from):
            GrowthAlbum.mark("hatch")
            guard let scr = screen else { return }
            VisitorService.shared.childFlight(fromEgg: toNS(from, on: scr), around: wf, on: scr)
        }
    }

    // MARK: - PetViewDelegate(拖拽优先级最高)

    func petViewWasClicked() {
        send(.click)
    }

    func petViewDidBeginDrag() {
        send(.dragBegin)
    }

    /// 拖拽松手。离脚最近的可踩表面与"是否悬空"在这一刻现场查,随事件一起报给脑
    func petViewDidEndDrag() {
        guard let w = window, let scr = screen else {
            send(.dragEnd(origin: birdTopLeftLocal(), snapY: 0, snapWin: nil, snapRect: nil, airborne: false))
            return
        }
        let feetY = w.frame.minY + Self.feetOffsetConst
        let ground = scr.visibleFrame.minY
        // 吸附:找离鸟脚最近的表面(窗口上沿 / Dock 顶),上下方都找
        let (surfY, surfID) = WindowTracker.nearestSurface(atX: w.frame.midX, feetY: feetY, groundY: ground)
        // 悬空判定:同一查询,地面抬高 6,差超过 30 即悬空
        let (airY, _) = WindowTracker.nearestSurface(atX: w.frame.midX, feetY: feetY, groundY: ground + 6)
        var snapRect: KFCore.Rect?
        if let id = surfID, let cg = WindowTracker.frameOfWindow(id: id) {
            snapRect = toLocal(rect: cgToNS(cg), on: scr)
        }
        send(.dragEnd(origin: birdTopLeftLocal(),
                      snapY: Double(scr.frame.maxY - surfY),
                      snapWin: surfID.map(UInt64.init),
                      snapRect: snapRect,
                      airborne: abs(airY - feetY) > 30))
    }

    // MARK: - 开发测试触发(KF_DEV_MENU 菜单专用;生产构建无入口)
    /// 按名触发演出 / 状态,绕过随机概率与部分前置(孵化不需要满级)。
    func devTrigger(_ name: String) {
        kfLog("dev: 触发 \(name)")
        switch name {
        case "visitor": send(.dev(.visitor))
        case "visit": send(.dev(.visit))
        case "hatch": send(.dev(.hatch))
        case "forage": send(.dev(.forage))
        case "hide": send(.dev(.hide))
        case "shiver": send(.dev(.shiver))
        case "puff": send(.dev(.puff))
        case "sleep": send(.dev(.sleep))
        case "sun": send(.dev(.sun))
        case "poop": send(.dev(.poop))
        case "fish": send(.dev(.fish))
        case "feed": send(.dev(.feed))
        case "dnd-enter": enterDnd()
        case "dnd-exit": if brain.isDnd { exitDnd() }
        case "snow", "rain":
            // 纯环境动画(不走脑):鸟窗没准备好时落在屏中央
            let wf = window?.frame ?? .zero
            let at = wf == .zero ? CGPoint(x: 200, y: 400) : CGPoint(x: wf.midX, y: wf.midY)
            if name == "snow" { Effects.snow(above: at, on: screen) } else { Effects.rain(above: at, on: screen) }
        case "lan-peep": LanBirds.shared.sendPeep()
        case "lan-visit": _ = LanBirds.shared.requestVisit()
        case "lan-fish": _ = LanBirds.shared.sendFish()
        case "lock-sim": sleepForUserAbsence(systemSleep: false)
        case "wake-sim": wakeFromUserAbsence()
        default: kfLog("dev: 未知触发 \(name)")
        }
    }
}
