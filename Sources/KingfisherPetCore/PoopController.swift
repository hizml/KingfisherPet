import AppKit
import QuartzCore

/// 屎物理系统:屎从鸟处下落,落在途径的窗口上沿或 Dock 上;停靠一会儿后消失。
/// 若落在某窗口上、该窗口移走(不再托住),屎重新落到 Dock / 下一窗口。
/// 屎窗口层级高于 Dock(能落在 Dock 上)、低于鸟。
final class PoopController {

    private var poops: [Poop] = []
    /// 勿扰(全屏应用):屎窗口全部撤下(否则全屏看片时屎盖在视频上);退出恢复
    func setAllHidden(_ hidden: Bool) {
        for p in poops {
            if hidden { p.window.orderOut(nil) } else { p.window.orderFrontRegardless() }
        }
    }
    private var timer: Timer?
    private var lastTime: CFTimeInterval = 0
    /// 鸟所在窗口,用来确定屎落在哪个屏(多屏时屎跟随鸟的屏,而非死主屏)
    weak var bird: NSWindow?

    func start() {
        lastTime = CACurrentMediaTime()
        // 30fps:内容 8-14fps 足够,省一半常驻唤醒
        let t = Timer(timeInterval: 1.0 / 30.0, repeats: true) { [weak self] _ in self?.update() }
        RunLoop.main.add(t, forMode: .common)
        timer = t
    }

    /// 系统睡眠前停屎物理 timer(防唤醒补发堆积);唤醒后 resume。
    /// 评审 A12:fading 中的半透明屎一并清场——timer 停了它不会继续淡出,
    /// 不清会以半透明形态常驻屏幕直到唤醒。
    func suspend() {
        timer?.invalidate(); timer = nil
        let fading = poops.filter { $0.isFading }
        fading.forEach { $0.window.close() }
        poops.removeAll { $0.isFading }
        if !fading.isEmpty { kfLog("Poop suspend(清场 fading x\(fading.count))") }
        else { kfLog("Poop suspend") }
    }
    /// 唤醒宽限:此刻前 sitting 屎不做承载检查(窗口层级未稳,否则满屏屎同时重新下落)
    private var graceUntil: CFTimeInterval = 0

    func resume() {
        guard timer == nil else { return }
        lastTime = CACurrentMediaTime()
        graceUntil = CACurrentMediaTime() + 3.0
        // 30fps:内容 8-14fps 足够,省一半常驻唤醒
        let t = Timer(timeInterval: 1.0 / 30.0, repeats: true) { [weak self] _ in self?.update() }
        RunLoop.main.add(t, forMode: .common)
        timer = t
        kfLog("Poop resume")
    }

    /// 解析屎应使用的屏:鸟所在屏,否则主屏
    private var screen: NSScreen? { bird?.screen ?? NSScreen.main }

    func dropPoop(at point: CGPoint) {
        // 上限:防 sitting 屎堆积放大 30fps 全窗口枚举。超出时移除最老的(已 sit 一阵,移除不突兀)。
        if poops.count >= 8 {
            let old = poops.removeFirst()
            old.window.close()   // 真正释放(orderOut 只隐藏会泄漏窗口)
        }
        let p = Poop(start: point)
        poops.append(p)
        if let scr = screen {
            let groundY = scr.visibleFrame.minY
            let (ly, id) = WindowTracker.landingSpot(belowX: point.x, fromY: point.y,
                                                     groundY: groundY)
            p.landingY = ly
            p.landedID = id
        }
    }

    private func update() {
        let now = CACurrentMediaTime()
        let dt = lastTime == 0 ? 1.0 / 30.0 : min(0.05, now - lastTime)
        lastTime = now
        guard !poops.isEmpty else { return }   // 99% 的时间没有屎:跳过屏幕查询(WindowServer IPC)
        guard let scr = screen else { return }
        let ground = scr.visibleFrame.minY
        let sh = scr.frame.height
        let inGrace = CACurrentMediaTime() < graceUntil
        for p in poops { p.update(dt: dt, ground: ground, screenH: sh, inGrace: inGrace) }
        let gone = poops.filter { $0.dead }
        // close() 真正释放窗口(orderOut 只隐藏,窗口对象+WindowServer 资源永远累积 → 泄漏)
        gone.forEach { $0.window.close() }
        poops.removeAll { $0.dead }
    }
}

private final class Poop {
    enum State { case falling, sitting, fading }
    let window: NSWindow
    private let blob = CALayer()
    let x: CGFloat
    var y: CGFloat
    private var fallStartY: CGFloat
    private var fallElapsed: CGFloat = 0
    var landingY: CGFloat
    var landedID: CGWindowID?
    var state: State = .falling
    var isFading: Bool { state == .fading }
    var sitRemain: TimeInterval = 0
    var badStreak = 0   // 承载检查坏判定连击(迟滞)
    var opacity: CGFloat = 1
    var dead = false
    private var occludeFrame = 0   // 遮挡检测降频计数(frontWindowAt 全窗口枚举,贵)

    // 两端共用同一张带细小飞点的 38 × 11 贴图。最大横向铺展 43.3 pt，
    // 最大下落高度 15.4 pt，底边为落点，全程不穿过承载面。
    private static let winW: CGFloat = 48
    private static let winH: CGFloat = 20
    private static let stretched = CATransform3DMakeScale(0.36, 1.40, 1)
    private static let resting = CATransform3DIdentity

    init(start: CGPoint) {
        x = start.x
        y = start.y
        fallStartY = start.y
        landingY = start.y
        let w = Poop.winW, h = Poop.winH
        // 窗口底边对齐 y(屎落地底边);窗口比 blob 大,blob 在窗口底部居中
        window = NSWindow(contentRect: NSRect(x: start.x - w / 2, y: start.y, width: w, height: h),
                          styleMask: .borderless, backing: .buffered, defer: false)
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        window.level = NSWindow.Level(rawValue: 21)      // 高于 Dock、低于鸟
        window.ignoresMouseEvents = true
        window.collectionBehavior = [.canJoinAllSpaces]   // 去 stationary:屎 close 后残留列表(夜间堆积)
        window.isReleasedWhenClosed = false   // Poop 持有引用;close() 已断开 WindowServer,对象随 Poop 释放

        let v = NSView(frame: NSRect(x: 0, y: 0, width: w, height: h))
        v.wantsLayer = true
        let root = CALayer()
        root.masksToBounds = false          // 不裁:blob 放大时超出 root bounds 也不切
        v.layer = root
        buildBlob()
        root.addSublayer(blob)
        window.contentView = v
        window.orderFrontRegardless()
    }

    private func buildBlob() {
        blob.bounds = CGRect(x: 0, y: 0, width: 38, height: 11)
        blob.anchorPoint = CGPoint(x: 0.5, y: 0)
        blob.position = CGPoint(x: Poop.winW / 2, y: 0)
        blob.contents = SpriteLibrary.shared.themedImage("poop")
        blob.contentsGravity = .resize
        blob.minificationFilter = .trilinear
        present(CATransform3DMakeScale(0.45, 1.12, 1))
    }

    // 下落用物理时钟逐帧驱动，禁用 CALayer 默认的渐变，否则会拖后落点。
    private func present(_ transform: CATransform3D) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        blob.transform = transform
        CATransaction.commit()
    }

    func update(dt: TimeInterval, ground: CGFloat, screenH: CGFloat, inGrace: Bool) {
        switch state {
        case .falling:
            // 仍然按 220 pt/s 的平均速度到达，随设置即时调速。
            // 近似浏览器 ease-in 曲线，先收拢拉长，接触前加速。
            fallElapsed += CGFloat(dt) * CGFloat(Settings.shared.speed)
            let distance = fallStartY - landingY
            let t: CGFloat = distance > 0 ? min(1, fallElapsed * 220 / distance) : 1
            let ease = t * t * (1.45 - 0.45 * t)
            y = fallStartY - distance * ease
            if t < 1 {
                present(CATransform3DMakeScale(0.45 - 0.09 * t, 1.12 + 0.28 * t, 1))
            } else {
                y = landingY
                state = .sitting
                sitRemain = Double.random(in: 8...15)
                splat()
            }
            applyOrigin()
        case .sitting:
            // 落在窗口上时,跟着窗口上沿;窗口移走/消失/被盖住 → 重新下落到 Dock / 下一窗口
            // 承载窗口查询(frameOfWindow = WindowServer 往返)降到 3fps(每 10 物理帧):
            // 窗口不会在 160ms 内消失,60fps 查纯属烧 CPU
            if let id = landedID {
                if inGrace { sitRemain -= dt; if sitRemain <= 0 { state = .fading }; return }   // 唤醒宽限:只倒计时
                occludeFrame += 1
                if occludeFrame % 10 != 0 { sitRemain -= dt; if sitRemain <= 0 { state = .fading }; return }
                if let b = WindowTracker.frameOfWindow(id: id) {
                    let topNS = (NSScreen.screens.first?.frame.height ?? screenH) - b.minY   // CG 锚定主屏(评审 A6)
                    let off = x < b.minX || x > b.maxX || topNS < y - 12
                    // 遮挡检测与承载窗口查询同频(每 10 帧一次)
                    let occluded = WindowTracker.frontWindowAt(nsPoint: CGPoint(x: x, y: y)) != id
                    if off || occluded {
                        resumeFall(ground: ground)   // 窗口移开/下沉/被盖 → 重新掉
                    }
                    // 不再 y=topNS 跟窗口上沿:屎落地固定,窗口一动就掉(还原"抖一下就掉")
                } else {
                    resumeFall(ground: ground)            // 窗口不见了
                }
            }
            sitRemain -= dt
            if sitRemain <= 0 { state = .fading }
        case .fading:
            opacity -= CGFloat(dt) * 1.2
            window.alphaValue = max(0, opacity)
            if opacity <= 0 { dead = true }
        }
    }

    private func applyOrigin() {
        // y 是屎的底边 → 窗口底贴地;x 居中用 winW/2
        window.setFrameOrigin(CGPoint(x: x - Poop.winW / 2, y: y))
    }

    /// 重新下落(窗口移走/消失):重新计算落点(Dock / 下一窗口)
    private func resumeFall(ground: CGFloat) {
        kfLog("POOP refall y=\(Int(y))")   // 测试断言用:唤醒宽限期内不应出现
        state = .falling
        fallStartY = y
        fallElapsed = 0
        blob.removeAnimation(forKey: "splat")
        present(CATransform3DMakeScale(0.45, 1.12, 1))
        let (ly, nid) = WindowTracker.landingSpot(belowX: x, fromY: y, groundY: ground)
        landingY = ly
        landedID = nid
    }

    // 接触后约 50ms 摊开，短促回弹；模型层提前写入最终尺寸。
    private func splat() {
        present(Self.resting)
        let s = CAKeyframeAnimation(keyPath: "transform")
        let transforms = [Self.stretched, CATransform3DMakeScale(1.14, 0.62, 1),
                          CATransform3DMakeScale(0.97, 1.03, 1), Self.resting]
        s.values = transforms.map { NSValue(caTransform3D: $0) }
        s.keyTimes = [0, 0.28, 0.68, 1]
        s.duration = 0.18
        s.timingFunctions = Array(repeating: CAMediaTimingFunction(name: .easeOut), count: 3)
        blob.add(s, forKey: "splat")
    }
}
