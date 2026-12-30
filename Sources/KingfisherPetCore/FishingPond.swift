import AppKit
import QuartzCore

/// 一次捕鱼只用一扇点击穿透小窗。水面、游鱼和水花共用同一个入水点。
final class FishingPond {
    // 与 kf-core 的 POND_CONTACT_HEIGHT、dive_beak_x、DIVE_BEAK_Y 对齐。
    static let contactHeight: CGFloat = 19
    static func beakX(_ right: Bool) -> CGFloat { right ? 120 : 40 }
    private static let size = CGSize(width: 184, height: 124)
    static let center = CGPoint(x: 92, y: 17)
    private let effect: Effect
    private let surface = CALayer()
    private let pool = CALayer()
    private let fish = CALayer()

    init(impact: CGPoint, facingRight: Bool) {
        let size = Self.size
        let point = CGPoint(x: impact.x, y: impact.y + size.height / 2 - Self.center.y)
        let surface = self.surface
        surface.frame = CGRect(origin: .zero, size: size)
        // 已经是全局屏幕坐标，不再相对于副屏原点放置。
        effect = Effect(centeredAt: point, size: size, on: nil,
                        level: .statusBar) { view in
            view.layer?.addSublayer(surface)
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        addWater()
        addFish(facingRight: facingRight)
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.toValue = 1
        fade.duration = 0.16 / Settings.shared.speed
        surface.add(fade, forKey: "appear")
        CATransaction.commit()
        // 即使动作链意外中断，窗口也有独立的生命周期上限。
        effect.close(after: 7)
    }

    func dismiss() { effect.dismiss() }

    func splash() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        // 同一拍的 flyFish 帧已在喙上画鱼，水里不再保留第二条。
        fish.removeFromSuperlayer()
        Effects.splash(in: surface, at: Self.center)
        let fade = CAKeyframeAnimation(keyPath: "opacity")
        fade.values = [1, 1, 0]
        fade.keyTimes = [0, 0.7, 1]
        fade.duration = 1.12 / Settings.shared.speed
        surface.opacity = 0
        surface.add(fade, forKey: "recede")
        CATransaction.commit()
        effect.close(after: fade.duration + 0.03)
    }

    private func color(_ rgb: Int, _ alpha: CGFloat = 1) -> CGColor {
        CGColor(red: CGFloat(rgb >> 16) / 255, green: CGFloat((rgb >> 8) & 255) / 255,
                blue: CGFloat(rgb & 255) / 255, alpha: alpha)
    }

    @discardableResult
    private func oval(_ parent: CALayer, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat,
                      _ fill: CGColor) -> CAShapeLayer {
        let layer = CAShapeLayer()
        layer.bounds = CGRect(x: 0, y: 0, width: w, height: h)
        layer.position = CGPoint(x: x, y: y)
        layer.path = CGPath(ellipseIn: layer.bounds, transform: nil)
        layer.fillColor = fill
        parent.addSublayer(layer)
        return layer
    }

    private func addWater() {
        // 水面贴近工作区底边，保持 6:1 的透视。池体与 Windows 共用同一轮廓，
        // 仅原点和 y 轴方向不同。鱼和水滴保持原始比例。
        pool.frame = CGRect(x: 14, y: 2, width: 156, height: 26)
        pool.name = "water"
        let edge = CGMutablePath()
        edge.move(to: CGPoint(x: 0, y: 14))
        edge.addCurve(to: CGPoint(x: 72, y: 26), control1: CGPoint(x: 1, y: 20), control2: CGPoint(x: 32, y: 27))
        edge.addCurve(to: CGPoint(x: 156, y: 13), control1: CGPoint(x: 115, y: 27), control2: CGPoint(x: 158, y: 22))
        edge.addCurve(to: CGPoint(x: 83, y: 0), control1: CGPoint(x: 156, y: 5), control2: CGPoint(x: 124, y: -1))
        edge.addCurve(to: CGPoint(x: 0, y: 14), control1: CGPoint(x: 39, y: -1), control2: CGPoint(x: 1, y: 4))
        edge.closeSubpath()
        let mask = CAShapeLayer()
        mask.frame = pool.bounds
        mask.path = edge
        pool.mask = mask
        let border = CAShapeLayer()
        border.frame = pool.frame
        border.path = edge
        border.fillColor = color(0x388e98)
        border.strokeColor = color(0xddfff7, 0.85)
        border.lineWidth = 1.5
        surface.addSublayer(border)
        surface.addSublayer(pool)
        let river = SpriteLibrary.shared.themedImage("river")
        pool.contents = river?.cropping(to: CGRect(x: 310, y: 225, width: 565, height: 135))
        let tint = CAGradientLayer()
        tint.frame = pool.bounds
        tint.colors = [color(0x0d678c, 0.5), color(0x92f6ec, 0.36)]
        pool.addSublayer(tint)
        for i in 0..<8 {
            let streak = oval(pool, CGFloat(15+i*18), CGFloat(22-i*7%19), 9, 0.85, color(0xe0fffb, 0.8))
            let drift = CABasicAnimation(keyPath: "transform.scale.x")
            drift.fromValue = 0.4
            drift.toValue = 1.5
            drift.duration = (0.29 + Double(i%4)*0.13) / Settings.shared.speed
            drift.autoreverses = true
            drift.repeatCount = .infinity
            streak.add(drift, forKey: "shimmer")
        }
    }

    private func addFish(facingRight: Bool) {
        let speed = Settings.shared.speed
        let direction: CGFloat = facingRight ? 1 : -1
        let c = CGPoint(x: Self.center.x - pool.frame.minX, y: Self.center.y - pool.frame.minY)
        fish.position = c
        fish.name = "minnow"
        fish.setAffineTransform(CGAffineTransform(scaleX: direction, y: 1))
        // 鱼与水纹一起受池岸遮罩约束，收尾时鱼心正好对准喙尖。
        pool.addSublayer(fish)
        let wake = oval(fish, -4, -1, 32, 7.5, color(0x000000, 0))
        wake.strokeColor = color(0xeafff4, 0.64)
        oval(fish, -1, -5, 30, 4, color(0x0b607b, 0.36))
        let tail = CAShapeLayer()
        let outline = CGMutablePath()
        outline.move(to: CGPoint(x: 2, y: 0))
        outline.addLine(to: CGPoint(x: -8, y: -6))
        outline.addLine(to: CGPoint(x: -6, y: 0))
        outline.addLine(to: CGPoint(x: -8, y: 6))
        outline.closeSubpath()
        tail.path = outline
        tail.position = CGPoint(x: -9, y: 0)
        tail.fillColor = color(0xf5af59)
        fish.addSublayer(tail)
        let beat = CABasicAnimation(keyPath: "transform.rotation")
        beat.fromValue = -0.48
        beat.toValue = 0.48
        beat.duration = 0.13 / speed
        beat.autoreverses = true
        beat.repeatCount = .infinity
        tail.add(beat, forKey: "beat")
        let body = CAGradientLayer()
        body.frame = CGRect(x: -11, y: -5, width: 22, height: 10)
        let shape = CAShapeLayer()
        shape.frame = body.bounds
        shape.path = CGPath(ellipseIn: body.bounds, transform: nil)
        body.mask = shape
        body.colors = [color(0xd9ac6f), color(0xfff8d8), color(0x7fc0ce), color(0x155f81)]
        fish.addSublayer(body)
        oval(fish, 6, 1, 4, 4, color(0xffeab6))
        oval(fish, 6.4, 1, 2.6, 2.6, color(0x163241))
        oval(fish, -2, -2, 6, 2, color(0xf5c16f))
        oval(fish, 0, -3.5, 28, 4.4, color(0x32aab9, 0.34))
        oval(fish, -3, -2.6, 18, 1.1, color(0xdbfffb, 0.8))
        let swim = CAKeyframeAnimation(keyPath: "position")
        swim.values = (0...28).map { i -> CGPoint in
            let u = CGFloat(i) / 28
            let distance = 40 * (1 - u * u * (3 - 2 * u))
            return CGPoint(x: c.x-direction*distance, y: c.y-(2 + sin(u*9)*1.4)*(1-u))
        }
        swim.duration = 1.12 / speed
        fish.add(swim, forKey: "swim")
    }
}
