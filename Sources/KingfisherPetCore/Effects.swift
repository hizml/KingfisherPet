import AppKit
import QuartzCore

/// 一个短命的透明、置顶、点击穿透窗口,用来承载粒子特效(水花/音符)。
/// 用 `Effect` 包装,靠静态数组保活,播完自动撤窗口。
final class Effect {
    static var active: [Effect] = []
    let window: NSWindow
    private var dismissed = false   // dismiss 幂等:clearAll 与挂起的 close(after:) 可能先后触发,双重 close 会抛异常

    init(centeredAt point: CGPoint, size: CGSize, on screen: NSScreen?,
         level: NSWindow.Level = .floating,
         build: (NSView) -> Void) {
        let rect = NSRect(x: point.x - size.width / 2,
                          y: point.y - size.height / 2,
                          width: size.width, height: size.height)
        // point 已是全局坐标，不能再叠加副屏原点。
        let w = NSWindow(contentRect: rect, styleMask: .borderless,
                         backing: .buffered, defer: false)
        w.isOpaque = false
        w.backgroundColor = .clear
        w.hasShadow = false
        w.level = level
        w.ignoresMouseEvents = true
        w.collectionBehavior = [.canJoinAllSpaces]   // 去 stationary:短命特效必须能真正销毁
        // ARC 下必须 false:true 会让 AppKit 在 close() 时额外 release → 过度释放,
        // 下一次 CA 提交摸到野指针直接段错误(_NSWindowTransformAnimation dealloc 崩溃)
        w.isReleasedWhenClosed = false

        let v = NSView(frame: NSRect(origin: .zero, size: size))
        v.wantsLayer = true
        v.layer = CALayer()
        build(v)
        w.contentView = v
        self.window = w

        Effect.active.append(self)
        kfLog("Effect+ total=\(Effect.active.count)")
        w.orderFrontRegardless()
    }

    func close(after delay: TimeInterval) {
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            guard let self = self else { return }
            self.dismiss()
        }
    }

    /// 彻底撤掉:停动画 + 清 layer + 关窗口(真正释放 WindowServer 资源)+ 移出 active。幂等。
    func dismiss() {
        guard !dismissed else { return }
        dismissed = true
        // 停掉所有 CA 动画(防止无限重复动画在后台渲染占用 GPU)
        if let v = window.contentView {
            v.layer?.removeAllAnimations()
            if let subs = v.layer?.sublayers {
                for s in subs { s.removeAllAnimations(); s.sublayers?.forEach { $0.removeAllAnimations() } }
            }
        }
        window.contentView = nil      // 释放 layer 树
        window.orderOut(nil)
        window.close()                // close 真正断开 WindowServer(orderOut 只隐藏,窗口资源泄漏)
        Effect.active.removeAll { $0 === self }
        kfLog("Effect- total=\(Effect.active.count)")
    }

    /// 立即撤掉所有活着的特效窗口(系统唤醒后清场,彻底释放,避免卡死)
    static func dismissAll() {
        for e in Effect.active { e.dismiss() }
        Effect.active.removeAll()
    }
}

enum Effects {

    /// 按全局动画速度缩放一段时长(快=更短)
    private static func sp(_ s: TimeInterval) -> TimeInterval { s / Settings.shared.speed }

    /// 加载当前主题的特效贴图(太阳/水花/音符/zzz/屎)。主题切换后新建特效自动用新主题。
    /// 统一经 SpriteLibrary.themedImage(评审:AssetLoader 统一)。
    private static func effectImage(_ name: String) -> CGImage? {
        SpriteLibrary.shared.themedImage(name)
    }

    // 同一只鸟只需要一片天气。Effect.active 负责生命周期，换动作时不能留下
    // 上一场的雨幕盖着抖水或让多次点按的粒子相互叠加。
    private static weak var weather: Effect?
    private static var weatherPose: KFCore.Anim?

    private static func present(_ effect: Effect, during pose: KFCore.Anim) {
        weather?.dismiss()
        weather = effect
        weatherPose = pose
    }

    static func poseChanged(to pose: KFCore.Anim) {
        if pose != weatherPose { weather?.dismiss() }
    }

    /// 清场:撤掉所有短命特效(太阳/水花/zzz/音符等)。唤醒后调用。
    static func clearAll() { Effect.dismissAll(); dismissZzz() }

    /// 入水与返落都锚定同一片水。使用已有水面小窗，保留可见的前景水花。
    static func splash(in layer: CALayer, at c: CGPoint) {
        guard let ringImage = effectImage("splash_ring"), let dropImage = effectImage("splash_drop") else { return }
        func ripple(_ point: CGPoint, width: CGFloat, delay: Double, duration: Double) {
            let ring = CALayer()
            ring.bounds = CGRect(x: 0, y: 0, width: width, height: width * 0.34)
            ring.position = point
            ring.contents = ringImage
            ring.opacity = 0
            layer.addSublayer(ring)
            let size = CABasicAnimation(keyPath: "transform.scale")
            size.fromValue = 0.15
            size.toValue = 1
            let fade = CABasicAnimation(keyPath: "opacity")
            fade.fromValue = 0.95
            fade.toValue = 0
            size.duration = sp(duration)
            fade.duration = size.duration
            let group = CAAnimationGroup()
            group.animations = [size, fade]
            group.beginTime = ring.convertTime(CACurrentMediaTime(), from: nil) + sp(delay)
            group.duration = size.duration
            ring.add(group, forKey: "ripple")
        }
        ripple(c, width: 144, delay: 0, duration: 0.78)
        ripple(c, width: 121, delay: 0.16, duration: 0.88)
        for i in 0..<11 {
            let angle = CGFloat.pi * (0.09 + CGFloat(i) * 0.082)
            let dx = 65 * cos(angle)
            let height = sin(angle) * CGFloat(51 + i%4 * 7) * 0.62
            let fall = 0.38 + Double(height)*0.004
            let side: CGFloat = 6 + CGFloat(i%4) * 1.6
            let drop = CALayer()
            drop.bounds = CGRect(x: 0, y: 0, width: side, height: side*1.14)
            drop.position = c
            drop.contents = dropImage
            drop.opacity = 0
            layer.addSublayer(drop)
            let path = CAKeyframeAnimation(keyPath: "position")
            path.values = (0...16).map { j -> CGPoint in
                let t = CGFloat(j)/16
                return CGPoint(x: c.x + dx*t, y: c.y + 4*height*t*(1-t))
            }
            let spin = CABasicAnimation(keyPath: "transform.rotation")
            spin.fromValue = -dx*0.022
            spin.toValue = dx*0.022
            let fade = CAKeyframeAnimation(keyPath: "opacity")
            fade.values = [1, 1, 0]
            fade.keyTimes = [0, 0.92, 1]
            for animation in [path, spin, fade] {
                animation.duration = sp(fall)
                drop.add(animation, forKey: animation.keyPath)
            }
            ripple(CGPoint(x: c.x + dx, y: c.y), width: 18, delay: fall, duration: 0.25)
        }
    }

    /// 抖水水珠:鸟身周围一圈小水滴向外甩出淡出(shake 序列配套,复用 splash_drop 贴图)
    static func droplets(at point: CGPoint, on screen: NSScreen?) {
        let size = CGSize(width: 200, height: 200)
        let e = Effect(centeredAt: point, size: size, on: screen) { v in
            guard let layer = v.layer else { return }
            let c = CGPoint(x: size.width / 2, y: size.height / 2)
            let n = 14
            for i in 0..<n {
                let ang = CGFloat(i) / CGFloat(n) * 2 * .pi + .random(in: -0.2...0.2)
                let dist: CGFloat = .random(in: 52...76)
                let drop = CALayer()
                let ds: CGFloat = .random(in: 6...9)
                drop.bounds = CGRect(x: 0, y: 0, width: ds, height: ds)
                drop.position = c
                drop.contents = effectImage("splash_drop")
                drop.contentsGravity = .resize
                let pos = CABasicAnimation(keyPath: "position")
                pos.fromValue = NSValue(point: CGPoint(x: c.x + cos(ang) * 10, y: c.y + sin(ang) * 10))
                pos.toValue = NSValue(point: CGPoint(x: c.x + cos(ang) * dist,
                                                     y: c.y + sin(ang) * dist * 0.8))
                pos.duration = sp(0.5)
                pos.timingFunction = CAMediaTimingFunction(name: .easeOut)
                let op = CABasicAnimation(keyPath: "opacity")
                op.fromValue = 0.95; op.toValue = 0; op.duration = sp(0.55)
                drop.opacity = 0
                drop.add(pos, forKey: "p"); drop.add(op, forKey: "o")
                layer.addSublayer(drop)
            }
        }
        e.close(after: sp(0.7))
    }

    /// 音符:在 point(屏幕坐标,鸟头上方)处 ♪ 上浮淡出
    /// 雨幕(躲雨环境动画,老板实测"躲雨时天上不下雨"):鸟上方一柱雨丝下落 6s
    static func rain(above point: CGPoint, on screen: NSScreen?) {
        let size = CGSize(width: 420, height: 420)
        let e = Effect(centeredAt: CGPoint(x: point.x, y: point.y + size.height / 2 - 60),
                       size: size, on: screen, level: .floating) { v in
            guard let layer = v.layer else { return }
            let drop = effectImage("rain")
            for _ in 0..<27 {
                let r = CALayer()
                r.bounds = CGRect(x:0, y:0, width:6, height:.random(in:14...21))
                r.contents = drop
                r.setAffineTransform(CGAffineTransform(rotationAngle: -0.16))
                r.position = CGPoint(x: CGFloat.random(in: 6..<size.width - 6),
                                     y: CGFloat.random(in: 40..<size.height))
                let fall = CABasicAnimation(keyPath: "position.y")
                fall.fromValue = r.position.y
                fall.toValue = -20
                fall.duration = sp(Double.random(in: 0.5...0.8))
                fall.repeatCount = .infinity  // 高倍速下也持续下雨，直至环境窗口收起
                r.add(fall, forKey: "fall")
                let op = CABasicAnimation(keyPath: "opacity")
                op.fromValue = 0.0; op.toValue = 0.7
                op.duration = 0.4
                r.add(op, forKey: "in")
                layer.addSublayer(r)
            }
        }
        present(e, during: .hide)
        e.close(after: sp(6.0))
        // active 登记 init 已做(评审 M9:双重 append 计数虚高一倍)
    }

    /// LAN 事件气泡(收到鱼/来串门):鸟旁浮动文字 3s——托盘行只在开菜单时可见,等于没通知
    static func toast(_ text: String, at point: CGPoint, on screen: NSScreen?) {
        let font = NSFont.systemFont(ofSize: 12.5, weight: .medium)
        let tw = (text as NSString).size(withAttributes: [.font: font]).width + 24
        let e = Effect(centeredAt: CGPoint(x: point.x, y: point.y + 26), size: CGSize(width: tw, height: 36), on: screen) { v in
            v.layer?.cornerRadius = 17
            v.layer?.borderWidth = 1
            v.layer?.borderColor = NSColor(calibratedRed: 0.69, green: 0.89, blue: 0.8, alpha: 0.9).cgColor
            v.layer?.backgroundColor = NSColor(calibratedRed: 0.05, green: 0.27, blue: 0.29, alpha: 0.96).cgColor
            let label = NSTextField(labelWithString: text)
            label.font = font
            label.textColor = .white
            label.sizeToFit()
            label.frame.origin = CGPoint(x: (v.bounds.width - label.frame.width) / 2,
                                         y: (v.bounds.height - label.frame.height) / 2)
            v.addSubview(label)
        }
        e.close(after: 3.0)   // 实例引用收尾(不猜 active 末位,避免误关并发特效)
    }

    static func notes(at point: CGPoint, on screen: NSScreen?) {
        let size = CGSize(width: 120, height: 120)
        let e = Effect(centeredAt: point, size: size, on: screen, level: .statusBar) { v in
            guard let layer = v.layer else { return }
            let c = CGPoint(x: size.width / 2, y: size.height / 2)
            for i in 0..<3 {
                let t = CALayer()
                t.bounds = CGRect(x: 0, y: 0, width: 40, height: 40)
                t.contents = effectImage("note")
                t.contentsGravity = .resize
                t.position = CGPoint(x: c.x + CGFloat(i - 1) * 14, y: c.y)
                let now = CACurrentMediaTime()
                let stagger = sp(0.25)
                let pos = CABasicAnimation(keyPath: "position")
                pos.fromValue = NSValue(point: t.position)
                pos.toValue = NSValue(point: CGPoint(x: t.position.x, y: t.position.y + 40))
                pos.duration = sp(1.2)
                pos.beginTime = now + Double(i) * stagger
                pos.fillMode = .forwards
                let op = CAKeyframeAnimation(keyPath: "opacity")
                op.values = [0, 1, 1, 0]
                op.keyTimes = [0, 0.15, 0.7, 1]
                op.duration = sp(1.2)
                op.beginTime = now + Double(i) * stagger
                op.fillMode = .forwards
                t.opacity = 0
                t.add(pos, forKey: "p"); t.add(op, forKey: "o")
                layer.addSublayer(t)
            }
        }
        e.close(after: sp(1.78))
    }

    /// 睡眠 zzz(池化窗口):打盹每 0.9s 一个 z,原来每 tick 新建 NSWindow——
    /// 夜间 DarkWake 高频活动时窗口泄漏堆积几十个(实测 3 分钟 7→98),把机器拖死。
    /// 改为一个常驻复用窗口:每次只重建动画层,空闲 3s 自动 orderOut(窗口保留复用)。
    private static let zzzSize = CGSize(width: 90, height: 130)
    private static var zzzWin: NSWindow?
    static var sceneZzzWindow: NSWindow? { PetRun.isIsolated ? zzzWin : nil }
    private static var zzzLastAt: CFTimeInterval = 0
    private static var zzzIdleTimer: Timer?

    /// 立即收掉打盹气泡(醒来的语义):不再等动画飘完+3s 空闲。
    /// 此前睡醒回 idle(睁眼)后最后一颗 z 还要飘 ~2s,被看成"睁眼睡觉"(老板实锤)。
    static func dismissZzz() {
        zzzIdleTimer?.invalidate()
        zzzIdleTimer = nil
        zzzWin?.contentView?.layer?.sublayers = nil
        zzzWin?.orderOut(nil)
    }

    static func zzz(at point: CGPoint, on screen: NSScreen?) {
        let size = zzzSize
        let w: NSWindow
        if let existing = zzzWin {
            w = existing
            w.setFrameOrigin(CGPoint(x: point.x - size.width / 2, y: point.y))
        } else {
            w = NSWindow(contentRect: NSRect(x: point.x - size.width / 2, y: point.y,
                                             width: size.width, height: size.height),
                         styleMask: .borderless, backing: .buffered, defer: false)
            w.isOpaque = false
            w.backgroundColor = .clear
            w.hasShadow = false
            w.level = .statusBar
            w.ignoresMouseEvents = true
            w.collectionBehavior = [.canJoinAllSpaces]   // 去 stationary(池化 zzz 窗也要能收干净)
            w.isReleasedWhenClosed = false
            let v = NSView(frame: NSRect(origin: .zero, size: size))
            v.wantsLayer = true
            v.layer = CALayer()
            w.contentView = v
            zzzWin = w
        }
        guard let layer = w.contentView?.layer else { return }
        w.orderFrontRegardless()

        // 重建动画层(旧的丢弃)
        layer.sublayers?.forEach { $0.removeFromSuperlayer() }
        let sz = CGFloat.random(in: 28...40)
        let z = CALayer()
        z.bounds = CGRect(x: 0, y: 0, width: sz, height: sz)
        z.contents = effectImage("zzz")
        z.contentsGravity = .resize
        let startX = size.width / 2 + CGFloat.random(in: -12...12)
        let startY: CGFloat = 14                        // 窗口底部 ≈ 鸟头
        z.position = CGPoint(x: startX, y: startY)

        let pos = CABasicAnimation(keyPath: "position")
        pos.fromValue = NSValue(point: CGPoint(x: startX, y: startY))
        pos.toValue = NSValue(point: CGPoint(x: startX + CGFloat.random(in: -18...18),
                                             y: size.height - 14))
        pos.duration = sp(1.8)
        let op = CAKeyframeAnimation(keyPath: "opacity")
        op.values = [0, 1, 1, 0]
        op.keyTimes = [0, 0.12, 0.7, 1]
        op.duration = sp(1.8)
        z.opacity = 0
        z.add(pos, forKey: "p"); z.add(op, forKey: "o")
        layer.addSublayer(z)

        // 空闲 3s(打盹结束)→ 收窗口(隐藏,保留复用)
        zzzLastAt = CACurrentMediaTime()
        if zzzIdleTimer == nil {
            let t = Timer(timeInterval: 1.0, repeats: true) { _ in
                if CACurrentMediaTime() - Effects.zzzLastAt > 3.0 {
                    Effects.zzzWin?.orderOut(nil)
                    Effects.zzzIdleTimer?.invalidate()
                    Effects.zzzIdleTimer = nil
                }
            }
            RunLoop.main.add(t, forMode: .common)
            zzzIdleTimer = t
        }
    }

    /// 日光浴的太阳:在 point 处一个旋转光芒 + 脉冲的太阳盘,持续 duration 秒
    static func sun(at point: CGPoint, on screen: NSScreen?, duration: TimeInterval) {
        let size = CGSize(width: 120, height: 120)
        let e = Effect(centeredAt: point, size: size, on: screen, level: .statusBar) { v in
            guard let layer = v.layer else { return }
            let c = CGPoint(x: size.width / 2, y: size.height / 2)

            // 太阳 = 光芒 + 圆盘 一体:container 整体脉冲(光芒+圆盘一起呼吸,不错位),光芒额外旋转
            let container = CALayer()
            container.bounds = CGRect(origin: .zero, size: size)
            container.position = c

            let rays = CALayer()
            rays.bounds = CGRect(origin: .zero, size: size)
            rays.position = CGPoint(x: size.width / 2, y: size.height / 2)
            rays.contents = effectImage("sun_rays")
            rays.contentsGravity = .resize
            let rot = CABasicAnimation(keyPath: "transform.rotation.z")
            rot.fromValue = 0.0
            rot.toValue = 2.0 * Double.pi
            rot.duration = 14
            rot.repeatCount = .infinity
            rays.add(rot, forKey: "r")

            let disk = CALayer()
            disk.bounds = CGRect(x: 0, y: 0, width: 58, height: 58)
            disk.position = CGPoint(x: size.width / 2, y: size.height / 2)
            disk.contents = effectImage("sun_disk")
            disk.contentsGravity = .resize

            container.addSublayer(rays)
            container.addSublayer(disk)

            // 整体脉冲(container scale → 光芒+圆盘一起放大缩小)
            let pulse = CABasicAnimation(keyPath: "transform.scale")
            pulse.fromValue = 0.95
            pulse.toValue = 1.1
            pulse.duration = 1.4
            pulse.autoreverses = true
            pulse.repeatCount = .infinity
            pulse.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            container.add(pulse, forKey: "p")

            layer.addSublayer(container)
        }
        present(e, during: .sun)
        e.close(after: sp(duration))
    }

/// 状态图标(zzz 同款"一眼可读"纪律,老板实测:寒颤/炸毛看不出是什么状态):
/// 鸟头上方浮起 2 个符号缓慢上飘淡出。symbol 传 emoji(❄ 寒颤/💢 炸毛)。
static func mood(_ symbol: String, above point: CGPoint, on screen: NSScreen?) {
    let size = CGSize(width: 110, height: 110)
    for i in 0..<2 {
        let p = CGPoint(x: point.x + CGFloat(i - 1) * 22, y: point.y)
        let e = Effect(centeredAt: p, size: size, on: screen, level: .floating) { v in
            guard let layer = v.layer else { return }
            let t = CALayer()
            t.contents = effectImage(symbol.hasPrefix("❄") ? "snowflake" : "anger")
            t.bounds = CGRect(x:0, y:0, width:32, height:32)
            t.position = CGPoint(x:55, y:34)
            t.opacity = 0
            let now = CACurrentMediaTime()
            let rise = CABasicAnimation(keyPath: "position.y")
            rise.fromValue = 34; rise.toValue = 74
            rise.duration = sp(1.6)
            rise.beginTime = now + sp(Double(i) * 0.5)
            rise.fillMode = .forwards
            rise.isRemovedOnCompletion = false
            t.add(rise, forKey: "rise")
            let op = CAKeyframeAnimation(keyPath: "opacity")
            op.values = [0, 1, 1, 0]
            op.keyTimes = [0, 0.15, 0.7, 1]
            op.duration = sp(1.6)
            op.beginTime = now + sp(Double(i) * 0.5)
            t.add(op, forKey: "o")
            layer.addSublayer(t)
        }
        e.close(after: sp(1.8 + Double(i) * 0.5))
        // active 登记 init 已做(评审 M9:双重 append 计数虚高一倍)
    }
}

/// 雪幕(雪天环境动画,与 rain 同款;雪丝更慢更飘,带横向摆动)
static func snow(above point: CGPoint, on screen: NSScreen?) {
    let size = CGSize(width: 460, height: 460)
    let e = Effect(centeredAt: CGPoint(x: point.x, y: point.y + size.height / 2 - 60),
                   size: size, on: screen, level: .floating) { v in
        guard let layer = v.layer else { return }
        let snowflake = effectImage("snowflake")
        for _ in 0..<24 {
            let r = CALayer()
            let side = CGFloat.random(in:8...16)
            r.bounds = CGRect(x:0, y:0, width:side, height:side)
            r.contents = snowflake
            let x0 = CGFloat.random(in: 8..<size.width - 8)
            r.position = CGPoint(x: x0, y: CGFloat.random(in: 40..<size.height))
            let fall = CABasicAnimation(keyPath: "position.y")
            fall.fromValue = r.position.y
            fall.toValue = -16
            fall.duration = sp(Double.random(in: 2.2...3.4))   // 雪比雨慢得多
            fall.repeatCount = .infinity
            r.add(fall, forKey: "fall")
            let sway = CABasicAnimation(keyPath: "position.x")
            sway.fromValue = x0 - 14
            sway.toValue = x0 + 14
            sway.autoreverses = true
            sway.repeatCount = .greatestFiniteMagnitude
            sway.duration = sp(Double.random(in: 1.4...2.2))
            r.add(sway, forKey: "sway")
            layer.addSublayer(r)
        }
    }
    present(e, during: .shiver)
    e.close(after: sp(7.0))
    // active 登记 init 已做(评审 M9:双重 append 计数虚高一倍)
}
}
