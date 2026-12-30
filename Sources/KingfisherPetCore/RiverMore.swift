import AppKit

/// One page of the status popover. The rows refer to the same objects as
/// the right-click menu, so selectors, peer IDs and enabled states agree.
final class RiverMore: RiverView {
    struct Entry {
        let id: String
        let item: NSMenuItem
        let title: String
        let icon: String
        let detail: String
        init(_ id: String, _ item: NSMenuItem, icon: String, title: String? = nil, detail: String = "") {
            self.id = id
            self.item = item
            self.icon = icon
            self.title = title ?? item.title
            self.detail = detail
        }
    }
    let page: String
    let backButton: PanelButton
    private let onBack: () -> Void
    private let onSelect: (Entry) -> Void
    private var controls = [RiverListButton]()
    private let header: RiverHeader
    private var groups = [RiverView]()
    private var separators = [RiverView]()
    private var focusList: [NSButton] { [backButton] + controls.filter { $0.isEnabled } }
    private let scroll = NSScrollView()
    private var pressSequence = 0

    init(frame: NSRect, page: String, title: String, detail: String, bird: String,
         groups: [[Entry]], back: @escaping () -> Void, select: @escaping (Entry) -> Void) {
        typealias R = RiverStyle
        self.page = page
        onBack = back
        onSelect = select
        let groups = groups.filter { !$0.isEmpty }
        let count = groups.reduce(0) { $0 + $1.count }
        let headerHeight: CGFloat = page == "language" ? 136 : (count > 7 ? 98 : 110)
        header = RiverHeader(width:frame.width, height:headerHeight, bird:bird, title:title, detail:detail, caption:"")
        backButton = PanelButton(R.text("  返回", "  Back"),
            frame: NSRect(x: 20, y: headerHeight/2-42, width: 82, height: 27),
            style: .secondary, target: NSApp, action: #selector(goBack))
        super.init(frame: frame)
        addSubview(header)
        backButton.target = self
        backButton.setAccessibilityLabel(R.text("返回", "Back"))
        addSubview(backButton)

        scroll.frame = NSRect(x: 0, y: headerHeight, width: bounds.width, height: bounds.height - headerHeight)
        scroll.drawsBackground = false
        scroll.scrollerStyle = .overlay
        scroll.autohidesScrollers = true
        scroll.hasHorizontalScroller = false
        let gaps = CGFloat(max(0, groups.count-1)) * 9
        let available = scroll.bounds.height - 25 - gaps
        let rowHeight = max(page == "scenes" ? 28 : 35, min(51, floor(available / CGFloat(max(1,count)))))
        let document = RiverView(frame: NSRect(x: 0, y: 0, width: bounds.width,
                                               height: rowHeight * CGFloat(count) + 25 + gaps))
        var y: CGFloat = 11
        for group in groups {
            let box = document.box(NSRect(x: 14, y: y, width: bounds.width - 28,
                                          height: rowHeight * CGFloat(group.count)))
            self.groups.append(box)
            for (i,entry) in group.enumerated() {
                let top = CGFloat(i)*rowHeight
                if i > 0 {
                    separators.append(box.box(NSRect(x:44,y:top,width:box.bounds.width-60,height:1),
                                              R.reed, radius:0, stroke:nil))
                }
                let control = RiverListButton(entry, frame: NSRect(x: 3, y: top+1.5,
                    width: box.bounds.width-6, height: rowHeight-3))
                control.target = self
                control.action = #selector(tapped(_:))
                controls.append(control)
                box.addSubview(control)
            }
            y += box.frame.height + 9
        }
        scroll.hasVerticalScroller = document.bounds.height > scroll.bounds.height
        scroll.documentView = document
        addSubview(scroll)
        scroll.contentView.scroll(to: .zero)
        scroll.reflectScrolledClipView(scroll.contentView)
    }
    required init?(coder: NSCoder) { nil }
    func apply(_ palette: RiverMenuPalette) {
        fill = palette.background
        header.menuPalette = palette
        backButton.menuPalette = palette
        scroll.scrollerKnobStyle = palette.night ? .light : .dark
        for group in groups {
            group.fill = palette.card
            group.stroke = palette.border
        }
        for line in separators { line.fill = palette.border }
        for button in controls { button.apply(palette) }
    }
    @objc private func goBack() { onBack() }
    @objc private func tapped(_ sender: RiverListButton) {
        guard sender.isEnabled, sender.entry.item.isEnabled, !sender.entry.item.isHidden else { return }
        onSelect(sender.entry)
    }
    func button(_ id: String) -> NSButton? {
        controls.first { $0.entry.id == id }
    }
    func confirmRepair() {
        guard let control = controls.first(where: { $0.entry.id == "repair" }) else { return }
        pressSequence += 1
        let sequence = pressSequence
        control.confirmed = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.6) { [weak self, weak control] in
            if self?.pressSequence == sequence { control?.confirmed = false }
        }
    }
    func navigate(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.intersection([.command,.option,.control]).isEmpty else { return false }
        switch event.keyCode {
        case 53, 123: goBack(); return true
        case 125, 126:
            let choices = focusList
            let down = event.keyCode == 125
            let index = choices.firstIndex { window?.firstResponder === $0 } ?? 0
            let button = choices[(index + (down ? 1 : choices.count-1)) % choices.count]
            window?.makeFirstResponder(button)
            button.scrollToVisible(button.bounds)
            return true
        case 36, 76, 124:
            guard let choice = focusList.first(where: { window?.firstResponder === $0 }),
                  event.keyCode != 124 || (choice as? RiverListButton)?.entry.item.submenu != nil else { return false }
            choice.performClick(nil)
            return true
        default: return false
        }
    }
}

private final class RiverListButton: RiverControlButton {
    private typealias R = RiverStyle
    let entry: RiverMore.Entry
    private var icon: NSImage?
    private var chevron: NSImage?
    private var palette = RiverMenuPalette(appearance: nil)
    private let picture: Bool
    private var area: NSTrackingArea?
    private var hovering = false
    var confirmed = false {
        didSet {
            needsDisplay = true
            setAccessibilityLabel(confirmed ? R.text("屏幕已修复", "Screen repaired") : entry.title)
        }
    }
    override var isFlipped: Bool { true }
    init(_ entry: RiverMore.Entry, frame: NSRect) {
        self.entry = entry
        picture = entry.icon.contains("_")
        if picture { icon = R.art(entry.icon) }
        super.init(frame:frame)
        setButtonType(.momentaryPushIn)
        isBordered = false
        title = entry.title
        isEnabled = entry.item.isEnabled && (entry.item.submenu != nil || entry.item.action != nil)
        toolTip = entry.title
        setAccessibilityLabel(entry.title)
        if entry.id == "login" || entry.id.hasPrefix("lang-") {
            setAccessibilityValue(entry.item.state == .on)
        } else if !entry.detail.isEmpty {
            setAccessibilityValue(entry.detail)
        }
        configureFocus()
    }
    required init?(coder: NSCoder) { nil }

    override func updateTrackingAreas() {
        if let area { removeTrackingArea(area) }
        super.updateTrackingAreas()
        let a = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self)
        addTrackingArea(a)
        area = a
    }
    override func mouseEntered(with event: NSEvent) { hovering = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovering = false; needsDisplay = true }
    override func resetCursorRects() {
        if isEnabled { addCursorRect(bounds, cursor: .pointingHand) }
    }
    func apply(_ palette: RiverMenuPalette) {
        self.palette = palette
        if !picture {
            icon = R.symbol(entry.icon, size: 15, weight: .semibold, tint: palette.icon)
        }
        if entry.item.submenu != nil {
            chevron = R.symbol("chevron.right", size: 15, weight: .semibold, tint: palette.icon)
        }
        needsDisplay = true
    }
    private func paint(_ img: NSImage?, x: CGFloat, size: CGFloat) {
        guard let img else { return }
        let scale = size / max(1, max(img.size.width, img.size.height))
        let w = img.size.width*scale, h = img.size.height*scale
        img.draw(in:NSRect(x:x-w/2,y:bounds.midY-h/2,width:w,height:h),from:.zero,
                 operation:.sourceOver,fraction:isEnabled || (entry.id.hasPrefix("memory-") && entry.detail.contains("-")) ? 1 : 0.52,respectFlipped:true,hints:nil)
    }
    private func label(_ text: String, font: NSFont, color: NSColor, from x: CGFloat, to end: CGFloat) {
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        let attributes: [NSAttributedString.Key:Any] = [.font:font,.foregroundColor:color,.paragraphStyle:style]
        let height = ceil((text as NSString).size(withAttributes: attributes).height)
        (text as NSString).draw(in:NSRect(x:x,y:floor(bounds.midY-height/2),width:end-x,height:height+2),withAttributes:attributes)
    }
    override func draw(_ dirtyRect: NSRect) {
        if confirmed || isEnabled && (isHighlighted || hovering) {
            R.round(bounds,10,isHighlighted ? palette.pressed : palette.hover)
        }
        paint(icon,x:20,size:picture ? min(38,bounds.height+1) : 17)
        var end = bounds.maxX - 10
        if entry.item.submenu != nil {
            paint(chevron,x:end-8,size:12)
            end -= 23
        } else if entry.id == "login" {
            let on = entry.item.state == .on
            let track = NSRect(x:end-35,y:bounds.midY-10,width:35,height:20)
            R.round(track,10,on ? palette.accent : palette.off)
            palette.thumb.setFill()
            NSBezierPath(ovalIn:NSRect(x:track.minX+(on ? 18 : 3),y:track.minY+3,width:14,height:14)).fill()
            end -= 40
        } else if confirmed || entry.item.state == .on {
            let center = NSPoint(x:end-9,y:bounds.midY)
            palette.accent.setFill()
            NSBezierPath(ovalIn:NSRect(x:center.x-8.5,y:center.y-8.5,width:17,height:17)).fill()
            let check = NSBezierPath()
            check.move(to:NSPoint(x:center.x-4,y:center.y))
            check.line(to:NSPoint(x:center.x-1,y:center.y+3))
            check.line(to:NSPoint(x:center.x+4,y:center.y-3))
            check.lineWidth = 1.8
            check.lineJoinStyle = .round
            check.lineCapStyle = .round
            palette.thumb.setStroke()
            check.stroke()
            end -= 24
        }
        if !entry.detail.isEmpty {
            let font = R.type(12,.medium)
            let w = ceil((entry.detail as NSString).size(withAttributes:[.font:font]).width)+3
            label(entry.detail,font:font,color:palette.detail,from:end-w,to:end)
            end -= w+6
        }
        let text = confirmed ? R.text("屏幕已修复","Screen repaired") : title
        let width = (text as NSString).size(withAttributes:[.font:R.type(13.5,.semibold)]).width
        label(text,font:R.type(width > end-43 ? 12 : 13.5,.semibold),
              color:isEnabled || entry.id.hasPrefix("memory-") ? palette.text : palette.disabled,from:41,to:end)
        drawKeyboardFocus(radius:10,dark:palette.night)
    }
}
