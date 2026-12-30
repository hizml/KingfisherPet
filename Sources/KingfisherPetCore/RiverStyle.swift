import AppKit

/// Shared artwork, colours and type for the menu, settings and all in-app notices.
package enum RiverStyle {
    // The painted paper and its typography are one palette. Keep the native
    // context menu adaptive, but never blend these views with a dark material.
    package static let paperAppearance = NSAppearance(named: .aqua)
    package static let cream = color(0xFFF9ED)
    package static let ink = color(0x123F49)
    package static let jade = color(0x087F79)
    static let orange = color(0xE97D39)
    package static let paper = color(0xFFFDF7)
    package static let muted = color(0x436466)
    package static let reed = color(0xD9E5DB)
    package static let mint = color(0xD9EFE6)
    package static let moss = color(0x076865)
    package static let offTrack = color(0x667E81)
    static let sand = color(0xF8E8CE)

    package static func buttonText(dark: Bool, enabled: Bool, normal: NSColor = ink) -> NSColor {
        if dark { return .white }
        return enabled ? normal : muted
    }

    static func symbol(_ name: String, size: CGFloat, weight: NSFont.Weight, tint: NSColor) -> NSImage? {
        let config = NSImage.SymbolConfiguration(pointSize: size, weight: weight)
            .applying(.init(paletteColors: [tint]))
        let icon = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(config)
        icon?.isTemplate = false
        return icon
    }

    // Keep the wash behind the entire label column, including longer English text.
    static func headerWash(in rect: NSRect) {
        NSGradient(colors: [cream.withAlphaComponent(0.98), cream.withAlphaComponent(0.92),
                            cream.withAlphaComponent(0.84), cream.withAlphaComponent(0)])?.draw(in: rect, angle: 0)
    }

    static func color(_ rgb: Int) -> NSColor {
        NSColor(srgbRed: CGFloat((rgb >> 16) & 255)/255, green: CGFloat((rgb >> 8) & 255)/255,
                blue: CGFloat(rgb & 255)/255, alpha: 1)
    }
    static func text(_ zh: String, _ en: String) -> String { Language.current == "zh" ? zh : en }
    static func type(_ size: CGFloat, _ weight: NSFont.Weight = .regular) -> NSFont {
        let base = NSFont.systemFont(ofSize: size, weight: weight)
        return base.fontDescriptor.withDesign(.rounded).flatMap { NSFont(descriptor: $0, size: size) } ?? base
    }
    static func art(_ name: String) -> NSImage? {
        guard let path = Bundle.main.url(forResource: name, withExtension: "png", subdirectory: "Sprites/fluff") else { return nil }
        return NSImage(contentsOf: path)
    }
    static func round(_ rect: NSRect, _ radius: CGFloat, _ fill: NSColor, stroke: NSColor? = nil) {
        let path = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: radius, yRadius: radius)
        fill.setFill()
        path.fill()
        if let stroke {
            path.lineWidth = 1
            stroke.setStroke()
            path.stroke()
        }
    }
    @discardableResult
    static func label(_ text: String, in view: NSView, rect: NSRect, size: CGFloat = 13,
                      weight: NSFont.Weight = .regular, color: NSColor = ink,
                      align: NSTextAlignment = .left, wrap: Bool = false) -> NSTextField {
        let label = wrap ? NSTextField(wrappingLabelWithString: text) : NSTextField(labelWithString: text)
        label.font = type(size, weight)
        label.textColor = color
        label.alignment = align
        label.lineBreakMode = wrap ? .byWordWrapping : .byTruncatingTail
        label.frame = rect
        label.preferredMaxLayoutWidth = rect.width
        view.addSubview(label)
        return label
    }

    static func configure(_ window: NSWindow) {
        window.appearance = paperAppearance
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.titlebarSeparatorStyle = .none
        window.isMovableByWindowBackground = true
        window.isReleasedWhenClosed = false
        window.backgroundColor = cream
        window.standardWindowButton(.zoomButton)?.isHidden = true
        window.standardWindowButton(.miniaturizeButton)?.isHidden = true
    }
}

/// Only the status popover follows the app's drawing appearance. Keep the
/// artwork in settings and dialogs on the original paper palette.
package struct RiverMenuPalette {
    private typealias R = RiverStyle
    package let night: Bool
    package let background, card, border, text, detail, disabled, icon, accent, thumb, off: NSColor
    package let hover, pressed, chip, warning, amber: NSColor
    package static let headerOpacity: CGFloat = 0.88

    package init(appearance: NSAppearance?) {
        night = appearance?.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        background = night ? R.color(0x102930) : R.cream
        card = night ? R.color(0x1A3941) : R.paper
        border = night ? R.color(0x496D75) : R.reed
        text = night ? R.cream : R.ink
        detail = night ? R.color(0xC6DEDD) : R.muted
        disabled = night ? R.color(0xB2C9C9) : R.muted
        icon = night ? R.color(0x77E3D0) : R.moss
        accent = night ? icon : R.jade
        thumb = night ? background : .white
        off = night ? R.color(0x93AFB2) : R.offTrack
        hover = night ? R.color(0x214C50) : R.mint
        pressed = night ? R.color(0x28585A) : R.reed
        chip = night ? R.color(0x235454) : R.color(0xE9EEE3)
        warning = night ? R.color(0x52392A) : R.sand
        amber = night ? R.color(0xFFB878) : R.orange
    }

    func wash(in rect: NSRect) {
        guard night else { R.headerWash(in: rect); return }
        // Text ends within the first two thirds. The portrait is drawn after the wash.
        NSGradient(colors: [background, background.withAlphaComponent(0.96),
                            background.withAlphaComponent(Self.headerOpacity),
                            background.withAlphaComponent(0.29)])?.draw(in: rect, angle: 0)
    }
}

/// Manual layout is in points with the origin at the top left.
class RiverView: NSView {
    override var allowsVibrancy: Bool { false }
    var fill: NSColor = .clear { didSet { needsDisplay = true } }
    var stroke: NSColor? { didSet { needsDisplay = true } }
    var radius: CGFloat = 0
    override var isFlipped: Bool { true }
    override func draw(_ dirtyRect: NSRect) {
        if radius == 0 {
            fill.setFill()
            bounds.fill()
        } else {
            RiverStyle.round(bounds, radius, fill, stroke: stroke)
        }
    }
    @discardableResult
    func box(_ rect: NSRect, _ color: NSColor = RiverStyle.paper, radius: CGFloat = 14,
             stroke: NSColor? = RiverStyle.reed) -> RiverView {
        let v = RiverView(frame: rect)
        v.fill = color
        v.radius = radius
        v.stroke = stroke
        addSubview(v)
        return v
    }
    func divider(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat) {
        box(NSRect(x: x, y: y, width: width, height: 1), RiverStyle.reed, radius: 0, stroke: nil)
    }
}

/// Paint the landscape as a single full-bleed strip. Gradients keep the text
/// readable even on a very detailed background. The bird always retains its aspect.
final class RiverHeader: RiverView {
    private let scene = RiverStyle.art("river")
    private var bird: NSImage?
    private var peer: NSImage?
    private var cap: NSTextField!
    private var titleLabel: NSTextField!
    private var detailLabel: NSTextField!
    var menuPalette: RiverMenuPalette? {
        didSet {
            cap.textColor = menuPalette?.icon ?? RiverStyle.moss
            titleLabel.textColor = menuPalette?.text ?? RiverStyle.ink
            detailLabel.textColor = menuPalette?.night == true ? menuPalette?.detail : RiverStyle.ink
            needsDisplay = true
        }
    }

    init(width: CGFloat, height: CGFloat, bird: String, title: String, detail: String,
         caption: String, pair: Bool = false, customImage: NSImage? = nil) {
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: height))
        self.bird = customImage ?? RiverStyle.art(bird)
        if pair { peer = RiverStyle.art("visitor_idle_0") }
        let proposed = Self.textWidth(width: width, height: height, pair: pair)
        let titleSize: CGFloat = min(24, height / 5.6)
        let weight: NSFont.Weight = .bold
        // Rounded system fonts change their optical metrics with point size.
        // Measure the final type, reserving both cell insets, before displaying.
        var titleFont = titleSize
        while titleFont > 15 {
            let font = RiverStyle.type(titleFont, weight)
            if (title as NSString).size(withAttributes: [.font: font]).width <= proposed - 10 { break }
            titleFont = max(15, titleFont - 0.5)
        }
        let mid = height * 0.50
        cap = RiverStyle.label(caption, in: self, rect: NSRect(x: 45, y: mid - 34, width: proposed, height: 18),
                               size: 11.5, weight: .bold, color: RiverStyle.moss)
        titleLabel = RiverStyle.label(title, in: self, rect: NSRect(x: 26, y: mid - 14, width: proposed, height: 34),
                                      size: titleFont, weight: weight)
        detailLabel = RiverStyle.label(detail, in: self, rect: NSRect(x: 27, y: mid + 21, width: proposed + 16, height: 21),
                                       size: 12.5, weight: .medium, color: RiverStyle.ink)
    }

    required init?(coder: NSCoder) { fatalError() }

    static func textWidth(width: CGFloat, height: CGFloat, pair: Bool) -> CGFloat {
        width - 55 - height * (pair ? 1.60 : 1.10)
    }

    override func draw(_ dirtyRect: NSRect) {
        typealias R = RiverStyle
        R.mint.setFill()
        bounds.fill()
        let width = bounds.width, height = bounds.height
        let opts: [NSImageRep.HintKey: Any] = [.interpolation: NSImageInterpolation.high.rawValue]
        if let scene {
            let h = max(height, width * scene.size.height / max(1, scene.size.width))
            let w = max(width, h * scene.size.width / max(1, scene.size.height))
            scene.draw(in: NSRect(x: width - w, y: (height-h)*0.5, width: w, height: h), from: .zero,
                       operation: .sourceOver, fraction: 1, respectFlipped: true, hints: opts)
        }
        if let menuPalette { menuPalette.wash(in: bounds) } else { R.headerWash(in: bounds) }
        let feather = NSBezierPath()
        feather.move(to: NSPoint(x: 28, y: height*0.5 - 22))
        feather.curve(to: NSPoint(x: 41, y: height*0.5 - 31), controlPoint1: NSPoint(x: 27, y: height*0.5 - 31),
                      controlPoint2: NSPoint(x: 37, y: height*0.5 - 30))
        feather.curve(to: NSPoint(x: 28, y: height*0.5 - 22), controlPoint1: NSPoint(x: 38, y: height*0.5 - 24),
                      controlPoint2: NSPoint(x: 34, y: height*0.5 - 21))
        (menuPalette?.amber ?? R.orange).setFill()
        feather.fill()
        let size = height * 1.24
        let rect = NSRect(x: width - size - 18, y: height - size*0.903, width: size, height: size)
        if let peer {
            let small = size * 0.61
            NSGraphicsContext.saveGraphicsState()
            let t = NSAffineTransform()
            t.translateX(by: rect.minX + size*0.25, yBy: height * 0.90 - small * 0.84)
            t.scaleX(by: -1, yBy: 1)
            t.concat()
            peer.draw(in: NSRect(x: 0, y: 0, width: small, height: small), from: .zero,
                      operation: .sourceOver, fraction: 1, respectFlipped: true, hints: opts)
            NSGraphicsContext.restoreGraphicsState()
        }
        R.ink.withAlphaComponent(0.11).setFill()
        NSBezierPath(ovalIn: NSRect(x: rect.midX - size * 0.24, y: rect.minY + size*0.81, width: size*0.52, height: 6)).fill()
        bird?.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: opts)
    }
}

/// Use AppKit's actual responder chain, but paint keyboard focus inside the
/// rounded face. A window becoming key isn't itself a keyboard gesture.
class RiverControlButton: NSButton {
    override var allowsVibrancy: Bool { false }
    private var keyboardSelection = false { didSet { needsDisplay = true } }

    func configureFocus() {
        focusRingType = .none
        cell?.focusRingType = NSFocusRingType.none
    }

    override var acceptsFirstResponder: Bool { isEnabled }
    override func becomeFirstResponder() -> Bool {
        let traversal = (window?.keyViewSelectionDirection ?? .directSelection) != .directSelection
        guard super.becomeFirstResponder() else { return false }
        keyboardSelection = traversal || NSApp.currentEvent?.type == .keyDown
        return true
    }
    override func resignFirstResponder() -> Bool {
        guard super.resignFirstResponder() else { return false }
        keyboardSelection = false
        return true
    }
    override func mouseDown(with event: NSEvent) {
        keyboardSelection = false
        super.mouseDown(with: event)
    }
    override func keyDown(with event: NSEvent) {
        keyboardSelection = true
        super.keyDown(with: event)
    }

    var showsKeyboardFocus: Bool {
        isEnabled && keyboardSelection && window?.isKeyWindow == true && window?.firstResponder === self
    }
    func drawKeyboardFocus(radius: CGFloat, dark: Bool) {
        guard showsKeyboardFocus else { return }
        let radius = max(1, radius - 2)
        let ring = NSBezierPath(roundedRect: bounds.insetBy(dx: 2, dy: 2), xRadius: radius, yRadius: radius)
        ring.lineWidth = NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast ? 2.5 : 1.75
        (dark ? RiverStyle.mint : RiverStyle.jade).setStroke()
        ring.stroke()
    }
}

/// A real NSButton retains keyboard, VoiceOver, tab focus and target/action semantics.
final class PanelButton: RiverControlButton {
    enum Style { case primary, secondary, quiet, selectedTab, tab, toggle }
    var style: Style = .secondary { didSet { needsDisplay = true } }
    var menuPalette: RiverMenuPalette? { didSet { needsDisplay = true } }
    private var hovering = false
    private var tracking: NSTrackingArea?

    init(_ name: String, frame: NSRect, style: Style, target: AnyObject, action: Selector) {
        super.init(frame: frame)
        self.style = style
        title = name
        self.target = target
        self.action = action
        isBordered = false
        setButtonType(style == .toggle ? .pushOnPushOff : .momentaryPushIn)
        setAccessibilityLabel(name)
        configureFocus()
        font = RiverStyle.type(13, .semibold)
    }
    required init?(coder: NSCoder) { fatalError() }

    override func updateTrackingAreas() {
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self, userInfo: nil)
        addTrackingArea(area)
        tracking = area
        super.updateTrackingAreas()
    }
    override func mouseEntered(with event: NSEvent) { hovering = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovering = false; needsDisplay = true }
    override func resetCursorRects() {
        if isEnabled { addCursorRect(bounds, cursor: .pointingHand) }
    }
    override func draw(_ dirtyRect: NSRect) {
        typealias R = RiverStyle
        let down = isHighlighted && isEnabled
        if style == .toggle {
            let on = state == .on
            let base = on ? R.jade : R.offTrack
            let color = down ? R.ink : base.withAlphaComponent(isEnabled ? 1 : 0.4)
            R.round(bounds, bounds.height/2, color)
            let d = bounds.height - 7
            let thumb = NSRect(x: on ? bounds.width-d-3.5 : 3.5, y: 3.5, width: d, height: d)
            NSColor.white.setFill()
            NSBezierPath(ovalIn: thumb).fill()
            drawKeyboardFocus(radius: bounds.height/2, dark: on)
            return
        }
        let strong = style == .primary || style == .selectedTab
        let textColor: NSColor
        let fill: NSColor
        if let p = menuPalette {
            textColor = isEnabled ? p.icon : p.disabled
            fill = down ? p.pressed : hovering && isEnabled ? p.hover : p.card
        } else {
            textColor = R.buttonText(dark: strong, enabled: isEnabled, normal: style == .tab ? R.muted : R.moss)
            fill = strong ? (!isEnabled ? R.muted : down ? R.ink : hovering ? R.moss : R.jade)
                : (down || (hovering && isEnabled) ? R.mint : style == .secondary ? R.paper : .clear)
        }
        R.round(bounds, min(12, bounds.height / 2), fill, stroke: style == .secondary ? menuPalette?.border ?? R.reed : nil)
        let attrs: [NSAttributedString.Key: Any] = [.foregroundColor: textColor, .font: font ?? R.type(13, .semibold)]
        let size = (title as NSString).size(withAttributes: attrs)
        (title as NSString).draw(at: NSPoint(x: round(bounds.midX - size.width/2), y: round(bounds.midY - size.height/2)),
                                 withAttributes: attrs)
        drawKeyboardFocus(radius: min(12, bounds.height / 2), dark: strong || menuPalette?.night == true)
    }
}

/// Sliders are native continuous controls with a coloured track and a round grip.
final class RiverSliderCell: NSSliderCell {
    override func drawBar(inside rect: NSRect, flipped: Bool) {
        let line = NSRect(x: rect.minX, y: rect.midY - 3.5, width: rect.width, height: 7)
        let value = CGFloat((doubleValue-minValue) / max(0.01, maxValue-minValue))
        RiverStyle.round(line, 4, RiverStyle.reed)
        RiverStyle.round(NSRect(x: line.minX, y: line.minY, width: max(2, line.width*value), height: 7), 4, RiverStyle.jade)
    }

    override func drawKnob(_ knobRect: NSRect) {
        let circle = NSRect(x: knobRect.midX-8.5, y: knobRect.midY-8.5, width: 17, height: 17)
        RiverStyle.jade.setFill()
        NSBezierPath(ovalIn: circle).fill()
        NSColor.white.setFill()
        NSBezierPath(ovalIn: circle.insetBy(dx: 3, dy: 3)).fill()
    }
}
