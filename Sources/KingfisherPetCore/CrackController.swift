import AppKit
import QuartzCore

/// 透明穿透层只绘制裂纹。喙尖命中时在同一块固定的玻璃上逐步揭开分叉。
/// 层级 statusBar:可超出屏幕、盖过 Dock/菜单栏;鸟用更高层级盖在裂纹上。
final class CrackController {

    private let overlay: NSWindow
    private var cracks: [Crack] = []
    private var origin = CGPoint.zero
    private let maxCracks = 8
    private let maxRadius: CGFloat = 180
    /// 鸟所在窗口,用来确定裂纹覆盖哪个屏(多屏跟随鸟)
    weak var bird: NSWindow?

    init() {
        overlay = NSWindow(contentRect: .zero, styleMask: .borderless,
                           backing: .buffered, defer: false)
        overlay.isOpaque = false
        overlay.backgroundColor = .clear
        overlay.hasShadow = false
        overlay.level = .statusBar
        overlay.ignoresMouseEvents = true
        overlay.collectionBehavior = [.canJoinAllSpaces]   // 去 stationary(隐藏后残留列表)
        overlay.isReleasedWhenClosed = false
        let v = NSView()
        v.wantsLayer = true
        v.layer = CALayer()
        overlay.contentView = v
    }

    private var hasCracks = false

    func start() {
        sizeToScreen()   // 布局先备好;没有裂纹不前置(空的全屏层不进合成器)
    }

    func setVisible(_ visible: Bool) {
        if visible {
            guard hasCracks, let layer = overlay.contentView?.layer else { return }
            // 熔断 purgeLayers 后 sublayer 树已空:恢复时把裂纹数据重新挂回(评审 B1——
            // 原实现只 orderFront,老裂纹永久隐形但数据/窗口僵尸)
            for c in cracks where c.container.superlayer == nil { layer.addSublayer(c.container) }
            overlay.orderFrontRegardless()
        } else { overlay.orderOut(nil) }
    }

    private func sizeToScreen() {
        // 跟随鸟所在屏;无鸟则主屏
        guard let scr = bird?.screen ?? NSScreen.main else { return }
        origin = scr.frame.origin
        overlay.setFrame(scr.frame, display: true)
    }

    /// 屏幕布局变化(外接屏插拔等)时重定位覆盖层
    func relocate() {
        followBirdScreenIfNeeded()
    }

    /// 评审 A10:覆盖层只盖建层时鸟所在屏,鸟换屏后啄的裂纹画在层外不可见。
    /// 换屏时保留裂纹在当前显示器内的相对位置。
    private func followBirdScreenIfNeeded() {
        guard let scr = bird?.screen ?? NSScreen.main else { return }
        guard scr.frame != overlay.frame else { return }   // 同屏不动
        let old = overlay.frame.size
        origin = scr.frame.origin
        overlay.setFrame(scr.frame, display: true)
        guard old.width > 0, old.height > 0 else { return }
        for c in cracks {
            c.migrate(dx: c.center.x * (scr.frame.width / old.width - 1),
                      dy: c.center.y * (scr.frame.height / old.height - 1))
        }
    }

    /// 熔断:移除所有裂纹 layer 树(释放 GPU 合成开销),保留裂纹数据。
    /// 下次 peck/setVisible 时会重建。
    func purgeLayers() {
        guard let layer = overlay.contentView?.layer else { return }
        layer.sublayers?.forEach { $0.removeFromSuperlayer() }
    }

    /// 啄一下:附近(55px 内)有裂纹就扩大,否则新建一道;老裂纹始终保留,直到"修复屏幕"
    func peck(at point: CGPoint) {
        guard let layer = overlay.contentView?.layer else { return }
        if overlay.frame.width == 0 { sizeToScreen() }
        followBirdScreenIfNeeded()   // 评审 A10:换屏后新裂纹落在覆盖层内
        for mark in cracks where mark.container.superlayer == nil { layer.addSublayer(mark.container) }
        let c = CGPoint(x: point.x - origin.x, y: point.y - origin.y)

        // 取「最近」而非「最新」:按距离排序后取第一条命中的(评审 C8;last(where) 在旧裂纹在近处时会错过)
        if let near = cracks.min(by: { hypot($0.center.x - c.x, $0.center.y - c.y) < hypot($1.center.x - c.x, $1.center.y - c.y) }),
           hypot(near.center.x - c.x, near.center.y - c.y) < 55 {
            // 熔断 purgeLayers 后 container 脱离了 layer 树:扩展前先挂回去
            if near.container.superlayer == nil { layer.addSublayer(near.container) }
            near.grow()
            return
        }
        guard cracks.count < maxCracks else { return }
        let cr = Crack(center: c, radius: 44, max: maxRadius)
        layer.addSublayer(cr.container)
        cracks.append(cr)
        if !hasCracks {
            hasCracks = true
            sizeToScreen()
            overlay.orderFrontRegardless()   // 首条裂纹才显示覆盖层
        }
    }

    /// 修复屏幕:清空所有裂纹
    func clear() {
        cracks.forEach { $0.container.removeFromSuperlayer() }
        cracks.removeAll()
        hasCracks = false
        overlay.orderOut(nil)   // 空了就撤层
    }
}

/// Keep the etched plate and the impact point fixed for its entire lifetime.
/// A circular mask exposes only the new length of each fracture.
final class Crack {
    private static let glass = SpriteLibrary.shared.themedImage("crack")
    let container = CALayer()
    private let aperture = CAShapeLayer()
    private(set) var center: CGPoint
    private var radius: CGFloat = 0
    private let maxRadius: CGFloat

    init(center: CGPoint, radius: CGFloat, max: CGFloat) {
        self.center = center
        self.maxRadius = max
        container.actions = ["bounds": NSNull(), "position": NSNull(), "transform": NSNull(), "mask": NSNull()]
        container.contents = Self.glass
        container.bounds = CGRect(x: 0, y: 0, width: max*2, height: max*2)
        container.position = center
        container.contentsScale = 2
        container.setAffineTransform(CGAffineTransform(rotationAngle: .random(in: 0..<(2 * CGFloat.pi))))
        aperture.frame = container.bounds
        aperture.contentsScale = 2
        aperture.actions = ["path": NSNull()]
        aperture.fillColor = NSColor.black.cgColor
        container.mask = aperture
        reveal(to: radius)
    }
    func migrate(dx: CGFloat, dy: CGFloat) {
        center = CGPoint(x:center.x + dx, y:center.y + dy)
        container.position = center
    }
    private func opening(_ r: CGFloat) -> CGPath {
        CGPath(ellipseIn: CGRect(x: maxRadius-r, y: maxRadius-r, width: 2*r, height: 2*r), transform: nil)
    }
    private func reveal(to next: CGFloat) {
        let target = min(maxRadius, next)
        guard target > radius else { return }
        let start = aperture.presentation()?.path ?? opening(radius == 0 ? target * 0.65 : radius)
        let end = opening(target)
        radius = target
        aperture.path = end
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
        let reveal = CABasicAnimation(keyPath: "path")
        reveal.fromValue = start
        reveal.toValue = end
        reveal.duration = 0.115
        reveal.timingFunction = CAMediaTimingFunction(name: .easeOut)
        aperture.add(reveal, forKey: "impact")
    }
    func grow() { reveal(to: radius + 18) }
}
