import AppKit
import QuartzCore

protocol PetViewDelegate: AnyObject {
    func petViewWasClicked()
    func petViewDidBeginDrag()
    func petViewDidEndDrag()
}

/// 宠物精灵视图:CALayer 逐帧播放 + 按像素 alpha 做点击穿透 + 鼠标拖拽
final class PetView: NSView {

    weak var delegate: PetViewDelegate?

    /// 窗口被移动时同步调用(让阴影等跟随,零延迟)
    var onMoved: (() -> Void)?

    /// Single-pass Anim commands also restart when the previous pose has the same name.
    var state: String = "idle" {
        didSet {
            guard SpriteLibrary.restartsAnimation(from: oldValue, to: state) else { return }
            animTime = 0
            lastTick = CACurrentMediaTime()
            lastName = ""
            if SpriteLibrary.singlePassStates.contains(state) { applyFrame() }
        }
    }

    /// 朝向:false=默认朝左;true=翻转朝右
    var facingRight = false {
        didSet { updateTransform() }
    }

    private let spriteLayer = CALayer()
    private var timer: Timer?
    private(set) var animTime: CFTimeInterval = 0
    private var lastTick: CFTimeInterval = 0
    private(set) var lastName: String = ""
    var didDisplayFrame: (() -> Void)?   // 仅 KF_TEST 演出采样

    // 拖拽状态
    private var mouseDownPoint = CGPoint.zero
    private var mouseDownWindowOrigin = CGPoint.zero
    private var didDrag = false
    private var dragScreen: NSScreen?    // 拖拽起点所在屏(多屏跟随)

    override var isFlipped: Bool { true }   // 左上角原点,与图像像素行一致

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setup()
    }
    required init?(coder: NSCoder) {
        super.init(coder: coder)
        setup()
    }

    private func setup() {
        wantsLayer = true
        layer = CALayer()
        // Swap sprite cels immediately. Core Animation must not blend the previous pose
        // into a dive or a fast head turn, or the visible shape disagrees with hit testing.
        spriteLayer.actions = ["contents": NSNull(), "bounds": NSNull(), "position": NSNull(),
                               "contentsScale": NSNull(), "transform": NSNull()]
        spriteLayer.contentsGravity = .resize
        spriteLayer.anchorPoint = CGPoint(x: 0.5, y: 0.5)
        layer?.addSublayer(spriteLayer)
        // 无障碍:把宠物本身暴露为一个可交互元素
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel(Language.t("ax.petName"))
        setAccessibilityHelp(Language.t("ax.petHelp"))
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil, timer == nil {
            let t = Timer(timeInterval: 1.0 / 60.0, repeats: true) { [weak self] _ in
                self?.tick()
            }
            RunLoop.main.add(t, forMode: .common)
            timer = t
        } else if window == nil {
            timer?.invalidate()   // 脱离窗口即停(评审 🟢:60fps 空转到进程结束)
            timer = nil
        }
    }

    deinit {
        timer?.invalidate()
    }

    /// 系统睡眠前停逐帧 timer(防唤醒补发堆积卡死);唤醒后 resumeAnimation 恢复。
    func suspendAnimation() { timer?.invalidate(); timer = nil; didDrag = false; kfLog("PetView suspend") }  // didDrag 清:睡眠时正拖着,唤醒后幽灵 mouseUp 不误判
    func resumeAnimation() {
        guard timer == nil, window != nil else { return }
        lastTick = 0   // 重置:防止睡眠期间 CACurrentMediaTime 没停(只锁屏没睡眠)导致 animTime 爆炸
        let t = Timer(timeInterval: 1.0 / 60.0, repeats: true) { [weak self] _ in self?.tick() }
        RunLoop.main.add(t, forMode: .common)
        timer = t
        kfLog("PetView resume")
    }

    override func layout() {
        super.layout()
        spriteLayer.bounds = CGRect(origin: .zero, size: bounds.size)
        spriteLayer.position = CGPoint(x: bounds.midX, y: bounds.midY)
        updateTransform()
    }

    private func updateTransform() {
        var t = CGAffineTransform.identity
        if facingRight { t = t.scaledBy(x: -1, y: 1) }
        spriteLayer.setAffineTransform(t)
    }

    // MARK: - 动画
    private func tick() {
        let now = CACurrentMediaTime()
        if lastTick == 0 { lastTick = now }
        // 动画速度:全局设置加速/减速帧推进(不影响刷新率)
        animTime += (now - lastTick) * Settings.shared.speed
        lastTick = now
        applyFrame()
    }

    private func applyFrame() {
        let lib = SpriteLibrary.shared
        let seq = lib.sequence(state) ?? [lib.idleName]
        let idx = SpriteLibrary.frameIndex(state: state, time: animTime, fps: lib.fps(state), count: seq.count)
        let name = seq[idx]
        guard lastName != name else { return }
        let next = min(idx + 1, seq.count - 1)
        if next > idx { lib.prefetch(seq[next], state: state) }
        let selected = lib.frame(name, state: state)
        guard let frame = selected ?? lib.frame(lib.idleName) else { return }
        lastName = selected != nil ? name : lib.idleName
        spriteLayer.contents = frame.cgImage
        spriteLayer.contentsScale = window?.backingScaleFactor ?? 2
        currentFrame = frame
        didDisplayFrame?()
    }

    /// 立即刷到当前状态的第一帧(用于重新显示前,避免闪现上一状态残影)
    func applyNow() {
        animTime = 0
        lastTick = 0
        lastName = ""
        applyFrame()
    }

    private var currentFrame: PetFrame?

    // MARK: - 点击穿透(透明像素点透传到后面的 App)
    override func hitTest(_ point: NSPoint) -> NSView? {
        // point 位于父视图坐标系,转到本视图
        let local = self.convert(point, from: superview)
        if alphaAt(local) > 16 { return self }
        return nil
    }

    private func alphaAt(_ p: NSPoint) -> UInt8 {
        guard let f = currentFrame, f.w > 0, f.h > 0 else { return 0 }
        guard bounds.width > 0, bounds.height > 0 else { return 0 }
        guard let offset = SpriteLibrary.pixelIndex(x: (p.x - bounds.minX) / bounds.width,
                                                   y: (p.y - bounds.minY) / bounds.height,
                                                   width: f.w, height: f.h, facingRight: facingRight) else { return 0 }
        return f.alpha[offset]
    }

    // MARK: - 鼠标
    override func mouseDown(with event: NSEvent) {
        mouseDownPoint = NSEvent.mouseLocation
        mouseDownWindowOrigin = window?.frame.origin ?? .zero
        didDrag = false
    }

    override func mouseDragged(with event: NSEvent) {
        let now = NSEvent.mouseLocation
        let dx = now.x - mouseDownPoint.x
        let dy = now.y - mouseDownPoint.y
        if !didDrag, hypot(dx, dy) > 4 {
            didDrag = true
            dragScreen = window?.screen ?? NSScreen.main
            delegate?.petViewDidBeginDrag()
        }
        guard didDrag else { return }
        var o = mouseDownWindowOrigin
        o.x += dx
        o.y += dy
        // The cursor chooses the target before clamping. Constraining to the
        // window's current display would prevent it ever crossing a seam.
        let screens = NSScreen.screens
        dragScreen = screens.first(where: { $0.frame.contains(now) })
            ?? screens.first(where: { $0 === dragScreen }) ?? window?.screen ?? NSScreen.main
        if let a = dragScreen?.visibleFrame, let win = window {
            o.x = min(max(o.x, a.minX), a.maxX - win.frame.width)
            o.y = min(max(o.y, a.minY - Behavior.feetOffsetConst), a.maxY - win.frame.height)   // 脚踩 Dock 顶
        }
        window?.setFrameOrigin(o)
        onMoved?()
    }

    override func mouseUp(with event: NSEvent) {
        if didDrag {
            delegate?.petViewDidEndDrag()
        } else {
            delegate?.petViewWasClicked()
        }
    }
}
