import AppKit
import QuartzCore

/// 访客鸟(v1.5.x batch2):短命 overlay 窗(点击穿透,zzz 池化同款基建),
/// 三种演出:①访客飞过并在本鸟旁对唱 ②孵化彩蛋的蛋摇摆 ③小鸟跟班绕飞。
/// 访客不是第二套行为机——只是一条路径 + 帧序列,播完即收。
/// Windows 侧对称:poop 舞台窗 fx 事件(kind=visitor/egg)。
final class VisitorService {

    static let shared = VisitorService()

    /// 池化窗(一次建好反复用;同时只允许一场演出,后来的顶掉先来的)
    private var win: NSWindow?
    var sceneWindow: NSWindow? { PetRun.isIsolated ? win : nil }
    private var layer: CALayer?
    /// 鸟帧专用子层:翻转(朝向跟随)只作用它——此前名牌是 layer 子层,layer 一镜像文字跟着镜像(老板实锤)
    private var birdLayer: CALayer?
    private var timer: Timer?
    private var visitorToken: UInt32?

    func dismissVisitor(_ token: UInt32) {
        if visitorToken == token { hide() }
    }

    // MARK: - 演出 1:访客飞过(从屏边进 → 本鸟旁停 ~2.2s 对唱 → 飞出)
    /// 与 Windows 共用停靠规则。AppKit 纵轴向上，顶部为名牌留出空间。
    static func visitorStop(near host: CGPoint, in area: CGRect) -> CGPoint {
        let toward: CGFloat = host.x > area.midX ? -1 : 1
        return CGPoint(x: min(max(host.x + toward * 114, area.minX + 90), area.maxX - 90),
                       y: min(max(host.y + 60, area.minY + 86), area.maxY - 114))
    }

    /// birdSings:访客落定开唱时回调(本鸟应答一声;由 Behavior 注入)
    /// nameTag(v1.7.0 局域网串门):停留期间头顶显示邻居代号,读完是谁来了
    /// visitorTheme:对方皮肤(老板令:别的小鸟带着自己的皮肤来串门;空/未知回退本机)
    func visitorPass(token: UInt32, near birdFrame: CGRect, on screen: NSScreen?, birdSings: @escaping () -> Void,
                     nameTag: String? = nil, visitorTheme: String? = nil) {
        let area = screen?.visibleFrame ?? birdFrame
        let fromLeft = Bool.random()
        let enter = CGPoint(x: fromLeft ? area.minX - 160 : area.maxX + 160,
                            y: area.midY + CGFloat.random(in: 40...140))
        let stop = Self.visitorStop(near: CGPoint(x: birdFrame.midX, y: birdFrame.midY), in: area)
        let exit = CGPoint(x: fromLeft ? area.maxX + 160 : area.minX - 160,
                           y: area.midY + CGFloat.random(in: 0...120))
        runFlight(points: [enter, stop, exit], total: 8.0, screen: screen, scale: 1.0,
                  pauseAt: 0.5, pauseDur: 2.2, nameTag: nameTag, visitorTheme: visitorTheme,
                  hostX: birdFrame.midX, onArrivePause: birdSings)
        visitorToken = token
        // 名牌不再用 asyncAfter(0.4) 延时挂:偶现首访丢失(老板实锤),改为 runFlight tick 内确定性创建
    }

    /// 名牌:小圆角气泡 + 代号文本,挂在访客窗顶部
    private var nameTagLayer: CATextLayer?
    private func showNameTag(_ text: String) {
        guard let win, let layer else { return }
        let t = CATextLayer()
        t.string = text
        t.font = NSFont.systemFont(ofSize: 11, weight: .medium)
        t.fontSize = 11
        t.foregroundColor = NSColor(calibratedRed:0.07, green:0.25, blue:0.29, alpha:1).cgColor
        t.backgroundColor = NSColor(calibratedRed:1, green:0.976, blue:0.93, alpha:0.97).cgColor
        t.borderColor = NSColor(calibratedRed:0.47, green:0.76, blue:0.69, alpha:1).cgColor
        t.borderWidth = 1
        t.cornerRadius = 7
        t.masksToBounds = true
        t.alignmentMode = .center
        t.contentsScale = win.backingScaleFactor
        let w = CGFloat((text as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: 11, weight: .medium)]).width + 14)
        t.frame = CGRect(x: 80 - w / 2, y: 140, width: w, height: 18)
        layer.addSublayer(t)
        nameTagLayer = t
    }

    // MARK: - 演出 2:孵化彩蛋的蛋(原地摇摆 2.6 动画秒，再接小鸟)
    private var eggPosition: CGPoint?

    func dismissEgg() {
        if eggPosition != nil { hide() }
    }

    func eggWobble(at point: CGPoint, on screen: NSScreen?) {
        // 主鸟在 statusBar + 1，蛋从尾羽下方探出时必须完整露在前面。
        prepareWindow(screen: screen, level: .init(rawValue: NSWindow.Level.statusBar.rawValue + 2))
        guard layer != nil else { return }
        eggPosition = point
        placeWindow(center: point, size: 70, screen: screen, scale: 1.0)   // 蛋改小(老板实测太大)
        let lib = SpriteLibrary.shared
        let fps = max(1, lib.fps("egg"))
        let count = lib.sequence("egg")?.count ?? 1
        // 与核心 HoldNext::EggFly 一样，变速仅影响剩余时段。
        let duration = 2.6
        birdLayer?.contents = lib.visitorImage("egg", time: 0)
        startTimer(min(1.0/30, duration / Double(count))) { [weak self] elapsed in
            guard let self else { return false }
            // 两个时钟相差一帧时仍保留末帧和蛋的位置，由 childFlight 接手。
            if elapsed >= duration + 0.3 { self.hide(); return false }
            let phase = min(elapsed / duration, 1) * Double(count) / fps
            birdLayer?.contents = lib.visitorImage("egg", time: phase)
            return true
        }
    }

    // MARK: - 演出 3:小鸟跟班(0.6×,绕本鸟两圈后飞走;从蛋坐标破壳起飞)
    func childFlight(fromEgg egg: CGPoint, around birdFrame: CGRect, on screen: NSScreen?) {
        let c = CGPoint(x: birdFrame.midX, y: birdFrame.midY)
        let r: CGFloat = 130
        // 先从蛋位爬升入圈,再两圈(每 15° 一点),结尾拉远飞出
        var pts: [CGPoint] = [eggPosition ?? egg, CGPoint(x: c.x, y: c.y + r * 0.9)]
        for i in 0..<48 {
            let a = CGFloat(i) / 48.0 * 4 * .pi
            pts.append(CGPoint(x: c.x + cos(a) * r, y: c.y + sin(a) * r * 0.7))
        }
        pts.append(CGPoint(x: c.x + r * 2.4, y: c.y + r * 1.5))
        runFlight(points: pts, total: 5.5, screen: screen, scale: 0.6,
                  pauseAt: nil, pauseDur: 0, onArrivePause: nil)
    }

    // MARK: - 路径飞行基建(单停留点语义,当前所有演出最多一处停留)

    /// 沿折线匀速飞;总时长 total;pauseAt(飞行进度 0–1, nil=不停留)处停留 pauseDur 秒,
    /// 停留开始后调 onArrivePause(本鸟应答口)。停留期间播 idle/sing,飞行播 fly 帧。
    /// nameTag:起飞 0.4s 后在 tick 里创建(挂根层,不随鸟翻转)——不依赖 asyncAfter,演出被顶掉时随 tick 一同失效
    /// visitorTheme:邻居皮肤(老板令)——帧优先取对方主题的 visitor 序列,未知/缺帧回退本机
    private func runFlight(points: [CGPoint], total: CFTimeInterval, screen: NSScreen?,
                           scale: CGFloat, pauseAt: Double?, pauseDur: CFTimeInterval,
                           nameTag: String? = nil, visitorTheme: String? = nil,
                           hostX: CGFloat? = nil,
                           onArrivePause: (() -> Void)?) {
        prepareWindow(screen: screen)
        guard layer != nil, let birdLayer, points.count >= 2 else { return }
        placeWindow(center: points[0], size: 160, screen: screen, scale: scale)
        let flyDur = max(0.1, total - pauseDur)
        let pauseStart: CFTimeInterval? = pauseAt.map { $0 * flyDur }
        let lib = SpriteLibrary.shared
        let gTheme = lib.visitorTheme(visitorTheme)
        var reachedPerch = false
        var duet = VisitorDuet(style: VisitorDuet.Style.allCases.randomElement() ?? .bow)
        var tagShown = false
        let dt = 1.0 / 30.0
        var lastX = points[0].x
        var facingRight = points[1].x > points[0].x
        func face(_ right: Bool, tilt: Double = 0, lift: Double = 0) {
            facingRight = right
            // The nameplate stays upright. Flip the bird and its local tilt together.
            let transform = CGAffineTransform(translationX: 0, y: lift)
                .scaledBy(x: right ? -1 : 1, y: 1)
                .rotated(by: -tilt)
            if birdLayer.affineTransform() != transform { birdLayer.setAffineTransform(transform) }
        }
        face(points[1].x > points[0].x)
        birdLayer.contents = lib.visitorImage("visitor_fly", time: 0, theme: gTheme)
        startTimer(dt) { [weak self] t in
            guard let self else { return false }
            if t >= total { self.hide(); return false }
            if let nameTag, !tagShown, t >= 0.4 {   // 名牌:起飞半拍后出现,随窗收走
                tagShown = true
                self.showNameTag(nameTag)
            }
            let inPause = pauseStart.map { t >= $0 && t < $0 + pauseDur } ?? false
            if inPause, let pauseAt, let pauseStart {
                let local = t - pauseStart
                let pose = duet.pose(at: local)
                let stop = self.interpolate(points: points, t: pauseAt)
                if !reachedPerch {
                    reachedPerch = true
                    self.moveWindow(center: stop)
                }
                face(hostX.map { stop.x < $0 } ?? facingRight, tilt: pose.tilt, lift: pose.lift)
                lastX = stop.x
                birdLayer.contents = lib.visitorImage(pose.sequence, time: pose.phase, theme: gTheme)
                let visible = self.win?.isVisible == true && birdLayer.contents != nil
                if duet.shouldAnswer(at: local, singing: pose.sequence == "visitor_sing", visible: visible) {
                    onArrivePause?()
                }
            } else {
                let tt = inPauseIsBehind(t: t, pauseStart: pauseStart, pauseDur: pauseDur)
                let prog = min(1.0, tt / flyDur)
                let c = self.interpolate(points: points, t: prog)
                self.moveWindow(center: c)
                face(abs(c.x - lastX) > 0.1 ? c.x > lastX : facingRight)
                lastX = c.x
                birdLayer.contents = lib.visitorImage("visitor_fly", time: t, theme: gTheme)
            }
            return true
        }
    }

    /// 当前时刻对应的飞行时长(停留段不推进;停留结束后把暂停时长扣除)
    private func inPauseIsBehind(t: CFTimeInterval, pauseStart: CFTimeInterval?, pauseDur: CFTimeInterval) -> CFTimeInterval {
        guard let ps = pauseStart, t >= ps + pauseDur else { return t }
        return t - pauseDur
    }

    private func interpolate(points: [CGPoint], t: Double) -> CGPoint {
        let n = points.count - 1
        let f = max(0, min(1, t)) * Double(n)
        let i = min(n - 1, Int(f))
        let seg = CGFloat(f - Double(i))
        return CGPoint(x: points[i].x + (points[i+1].x - points[i].x) * seg,
                       y: points[i].y + (points[i+1].y - points[i].y) * seg)
    }

    // MARK: - 窗与定时器

    private func prepareWindow(screen: NSScreen?, level: NSWindow.Level = .floating) {
        cancelTimer()
        visitorToken = nil
        eggPosition = nil
        // 池化窗复用前清残影:上次演出的最后一帧会先闪一帧(老板实锤"蛋出来前闪过鸟")
        birdLayer?.contents = nil
        birdLayer?.setAffineTransform(.identity)
        nameTagLayer?.removeFromSuperlayer()
        nameTagLayer = nil
        if win == nil {
            let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 160, height: 160),
                             styleMask: .borderless, backing: .buffered, defer: false, screen: screen)
            w.isOpaque = false
            w.backgroundColor = .clear
            w.hasShadow = false
            w.ignoresMouseEvents = true  // 点击穿透:访客是风景,不是交互对象
            w.collectionBehavior = [.canJoinAllSpaces]
            w.isReleasedWhenClosed = false
            let v = NSView(frame: NSRect(x: 0, y: 0, width: 160, height: 160))
            v.wantsLayer = true
            let l = CALayer()
            l.frame = CGRect(x: 0, y: 0, width: 160, height: 160)
            let bl = CALayer()
            bl.actions = ["contents": NSNull(), "transform": NSNull(), "position": NSNull(), "bounds": NSNull()]
            bl.frame = l.bounds
            bl.contentsGravity = .resize
            l.addSublayer(bl)
            v.layer = l
            w.contentView = v
            layer = l
            birdLayer = bl
            win = w
        }
        // 中途直接顶掉上一场不会经过 hide，每个新演出都要重设层级。
        win?.level = level
        win?.orderFrontRegardless()
    }

    private func placeWindow(center: CGPoint, size: CGFloat, screen: NSScreen?, scale: CGFloat) {
        let s = size * scale
        win?.setFrame(CGRect(x: center.x - s / 2, y: center.y - s / 2, width: s, height: s),
                      display: false)
        layer?.frame = CGRect(x: 0, y: 0, width: s, height: s)
        birdLayer?.frame = layer?.bounds ?? .zero
        // 缩放靠 contentsGravity=resize 拉伸帧(素材 256²,缩 0.6 质量足够)
    }

    private func moveWindow(center: CGPoint) {
        guard let f = win?.frame else { return }
        win?.setFrameOrigin(CGPoint(x: center.x - f.width / 2, y: center.y - f.height / 2))
    }

    private func startTimer(_ interval: TimeInterval, _ step: @escaping (TimeInterval) -> Bool) {
        // 访客路径、翅膀、停留和对唱用同一条动画时间，滑杆中途变速也不会跳帧或倒放。
        var previous = CACurrentMediaTime()
        var elapsed: TimeInterval = 0
        let t = Timer(timeInterval: interval, repeats: true) { [weak self] tm in
            guard let self, self.timer === tm else { tm.invalidate(); return }
            let current = CACurrentMediaTime()
            elapsed += (current - previous) * Settings.shared.speed
            previous = current
            if !step(elapsed) {
                tm.invalidate()
                if self.timer === tm { self.timer = nil }
            }
        }
        RunLoop.main.add(t, forMode: .common)
        timer = t
    }

    private func cancelTimer() {
        timer?.invalidate()
        timer = nil
    }

    func hide() {
        visitorToken = nil
        win?.orderOut(nil)
        win?.level = .floating
        eggPosition = nil
        cancelTimer()
        nameTagLayer?.removeFromSuperlayer()
        nameTagLayer = nil
    }
}
