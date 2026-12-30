import AppKit

/// The same buttons used by the menu-bar popover are rendered in the isolated UI test.
/// All list pages remain in this view's popover. The status item still
/// presents its native shortcut menu on a right click.
final class RiverMenu: NSView {
    enum Choice: String {
        case call, feed, sing, fish, mishap, perch, peck
        case sound, audition, visibility, settings, more, quit, access
    }
    private let usesChinese = Language.current == "zh"
    private let bg = RiverStyle.art("river")
    private let portrait = RiverStyle.art("idle_2")
    private let onChoose: (Choice,NSButton) -> Void
    private var cards = [Choice:RiverButton]()
    private var pages = [RiverMore]()
    var currentPage: RiverMore? { pages.last }
    private let status: String
    private let visible: Bool
    private let showAccess: Bool
    private var audioOn: Bool
    private var palette = RiverMenuPalette(appearance: nil)
    private var appearanceObserver: NSKeyValueObservation?
    private var settingsY: CGFloat { 303 + (status.isEmpty ? 0 : 24) + (showAccess ? 32 : 0) }
    override var isFlipped: Bool { true }
    override var allowsVibrancy: Bool { false }

    init(visible: Bool, status: String, needsAccess: Bool, popover: NSPopover, onChoose: @escaping (Choice,NSButton)->Void) {
        self.status = status
        self.visible = visible
        self.showAccess = needsAccess
        self.audioOn = Settings.shared.soundOn
        self.onChoose = onChoose
        super.init(frame: NSRect(x: 0,y: 0,width: 348,height: 1))
        setFrameSize(NSSize(width: 348,height: settingsY + 102))
        let zh = usesChinese
        let actions: [(Choice, String, String)] = [
            (.call,zh ? "过来" : "Come here","walk_4"),
            (.feed,zh ? "喂条鱼" : "Feed","eat_7"),
            (.sing,zh ? "唱一个" : "Sing","sing_3"),
            (.fish,zh ? "去捕鱼" : "Fishing","fly_fish_3"),
            (.mishap,zh ? "捕鱼翻车" : "Mishap","miss_45"),
            (.perch,zh ? "停在窗边" : "Perch","watch_3")
        ]
        for (i,a) in actions.enumerated() {
            let frame = NSRect(x:16 + 108*(i%3),y:112 + 90*(i/3), width:100, height:84)
            let b = add(a.0, a.1, frame, icon: RiverStyle.art(a.2), kind: .picture)
            b.isEnabled = visible
            if a.0 == .mishap { b.toolTip = Language.t("menu.missHint") }
        }

        if needsAccess {
            _ = add(.access, zh ? "辅助功能可改善全屏识别  ›" : "Improve full-screen detection  ›",
                    NSRect(x:16,y:settingsY-35,width:316,height:26),kind:.warning)
        }
        let row = settingsY
        _ = add(.sound, "", NSRect(x:16,y:row,width:195,height:36),kind:.toggle)
        _ = add(.audition,zh ? "试听" : "Preview",NSRect(x:222,y:row,width:110,height:36),
                symbol:"waveform",kind:.chip)
        let bottom: [(Choice,String,String,CGFloat)] = [
            (.settings,zh ? "设置" : "Settings","slider.horizontal.3",87),
            (.visibility,visible ? (zh ? "隐藏" : "Hide") : (zh ? "显示" : "Show"),
             visible ? "eye.slash" : "eye",76),
            (.more,zh ? "更多" : "More","ellipsis.circle",77),
            (.quit,zh ? "退出" : "Quit","power",76)
        ]
        var x: CGFloat = 16
        for e in bottom {
            _ = add(e.0,e.1,NSRect(x:x,y:row+55,width:e.3,height:31),symbol:e.2)
            x += e.3
        }
        updateAudio()
        // A status item can use the opposite appearance for wallpaper contrast.
        // Observe the application instead and update any open subpages in place.
        let applyAppearance = { [weak self, weak popover] in
            guard let self else { return }
            let appAppearance = NSApp.effectiveAppearance
            popover?.appearance = appAppearance
            self.appearance = appAppearance
            self.palette = RiverMenuPalette(appearance: appAppearance)
            for button in self.cards.values { button.palette = self.palette }
            for page in self.pages { page.apply(self.palette) }
            self.needsDisplay = true
        }
        applyAppearance()
        appearanceObserver = NSApp.observe(\.effectiveAppearance, options: [.new]) { _,_ in
            DispatchQueue.main.async { applyAppearance() }
        }
    }
    required init?(coder: NSCoder) { nil }
    private func add(_ key: Choice, _ title: String, _ frame: NSRect, icon: NSImage? = nil,
                     symbol: String? = nil, kind: RiverButton.Kind = .plain) -> RiverButton {
        let b = RiverButton(frame:frame)
        b.kind = kind
        b.key = key
        b.isBordered = false
        b.setButtonType(.momentaryChange)
        b.title = title
        b.image = icon
        b.symbol = symbol
        b.setAccessibilityLabel(title)
        b.bezelStyle = .regularSquare
        b.target = self
        b.action = #selector(clicked(_:))
        b.configureFocus()
        b.toolTip = title
        cards[key] = b
        addSubview(b)
        return b
    }
    @objc private func clicked(_ button: RiverButton) {
        onChoose(button.key,button)
    }
    func activate(_ key: Choice) -> Bool {
        guard let b = cards[key], !b.isHidden, b.isEnabled else { return false }
        b.performClick(nil)
        return true
    }
    var moreButton: NSButton? { cards[.more] }
    func push(_ page: RiverMore) {
        if pages.isEmpty {
            for control in cards.values { control.isHidden = true }
        } else { currentPage?.isHidden = true }
        page.apply(palette)
        pages.append(page)
        addSubview(page)
        window?.recalculateKeyViewLoop()
        window?.makeFirstResponder(page.backButton)
    }
    func pop() {
        guard let page = pages.popLast() else { return }
        page.removeFromSuperview()
        if let currentPage {
            currentPage.isHidden = false
        } else {
            for control in cards.values { control.isHidden = false }
        }
        window?.recalculateKeyViewLoop()
        window?.makeFirstResponder(currentPage?.backButton ?? moreButton)
    }
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if currentPage?.navigate(event) == true { return true }
        return super.performKeyEquivalent(with:event)
    }
    func updateAudio() {
        audioOn = Settings.shared.soundOn
        let button = cards[.sound]
        button?.toggled = audioOn
        button?.title = usesChinese ? "动作与鸣叫" : "Sound effects"
        button?.symbol = audioOn ? "speaker.wave.2.fill" : "speaker.slash"
        let label = Language.t(audioOn ? "menu.soundOn" : "menu.soundOff")
        button?.setAccessibilityLabel(label)
        button?.toolTip = label
        button?.needsDisplay = true
        cards[.audition]?.isEnabled = audioOn
        cards[.audition]?.toolTip = audioOn ? Language.t("menu.previewSound") :
            (usesChinese ? "先打开声音" : "Turn sound on first")
    }

    override func draw(_ dirtyRect: NSRect) {
        palette.background.setFill()
        bounds.fill()
        let h = NSRect(x:0,y:0,width:bounds.width,height:104)
        bg?.draw(in:h,from:.zero,operation:.sourceOver,fraction:1,respectFlipped:true,hints:nil)
        palette.wash(in: h)
        portrait?.draw(in:NSRect(x:206,y:-10,width:131,height:131),from:.zero,
                       operation:.sourceOver,fraction:1,respectFlipped:true,hints:nil)
        let n = Growth.shared.intimacy
        let stage = Language.t("growth.stage." + ["stranger","acquainted","familiar","close","intimate","bonded"][Growth.shared.stage.rawValue])
        let title = usesChinese ? "翡" : "Fei"
        let name = (usesChinese ? "小毛团" : "Fluff") + "  ·  " + stage
        riverLabel(title,NSRect(x:20,y:12,width:49,height:32),size:25,weight:.bold,color:palette.text)
        riverLabel(name,NSRect(x:usesChinese ? 58 : 67,y:21,width:162,height:20),size:13,weight:.semibold,color:palette.text)
        let relation = usesChinese ? "亲密度   \(n) / 100" : "Bond   \(n) / 100"
        riverLabel(relation,NSRect(x:21,y:51,width:177,height:19),size:12,weight:.semibold,color:palette.text)
        (palette.night ? palette.border : NSColor.white).setFill()
        NSBezierPath(roundedRect:NSRect(x:21,y:74,width:152,height:6),xRadius:3,yRadius:3).fill()
        if n>0 {
            palette.amber.setFill()
            NSBezierPath(roundedRect:NSRect(x:21,y:74,width:152*CGFloat(n)/100,height:6),xRadius:3,yRadius:3).fill()
        }
        if !status.isEmpty {
            riverLabel(status,NSRect(x:18,y:294,width:312,height:23),size:12,weight:.medium,color:palette.detail)
        }
        palette.border.setFill()
        NSRect(x:19,y:settingsY+46,width:310,height:1).fill()
    }
}

private func riverLabel(_ title: String, _ rect: NSRect, size: CGFloat,
                        weight: NSFont.Weight, centered: Bool = false, color: NSColor) {
    let paragraph = NSMutableParagraphStyle()
    paragraph.lineBreakMode = .byTruncatingTail
    paragraph.alignment = centered ? .center : .left
    (title as NSString).draw(in:rect,withAttributes:[
        .font:NSFont.systemFont(ofSize:size,weight:weight),
        .foregroundColor:color,
        .paragraphStyle:paragraph
    ])
}

private final class RiverButton: RiverControlButton {
    enum Kind { case picture, plain, chip, toggle, warning }
    var kind:Kind = .plain
    var key:RiverMenu.Choice = .call
    var palette = RiverMenuPalette(appearance: nil) { didSet { updateIcon(); needsDisplay = true } }
    var symbol: String? { didSet { updateIcon() } }
    private func updateIcon() {
        guard let symbol else { return }
        let tint = palette.night && key == .quit ? palette.amber : palette.icon
        image = RiverStyle.symbol(symbol, size: 13, weight: .medium, tint: tint)
    }
    var toggled=false
    private var hover = false
    private var area:NSTrackingArea?
    override var isFlipped: Bool { true }
    override func updateTrackingAreas(){
        if let area { removeTrackingArea(area) }
        super.updateTrackingAreas()
        let item=NSTrackingArea(rect:.zero,options:[.mouseEnteredAndExited,.activeAlways,.inVisibleRect],owner:self)
        addTrackingArea(item)
        area=item
    }
    override func mouseEntered(with event:NSEvent){ hover=true;needsDisplay=true }
    override func mouseExited(with event:NSEvent){ hover=false;needsDisplay=true }
    override func draw(_ dirtyRect: NSRect) {
        let active = isEnabled && (hover || isHighlighted)
        let card = kind == .picture
        let main = key == .mishap && isEnabled && !palette.night
        let color = !isEnabled ? palette.disabled : main ? NSColor.white : palette.text
        let fill:NSColor
        if main { fill = active ? RiverStyle.jade : RiverStyle.ink }
        else if active { fill = isHighlighted ? palette.pressed : palette.hover }
        else if kind == .chip { fill = palette.chip }
        else if kind == .warning { fill = palette.warning }
        else if card { fill = palette.card }
        else { fill = .clear }
        RiverStyle.round(bounds, card ? 15 : 10, fill, stroke: palette.night && card ? (active ? palette.icon : palette.border) : nil)
        let alpha:CGFloat = isEnabled ? 1 : (palette.night ? 0.60 : 0.43)
        if card {
            image?.draw(in:NSRect(x:13,y:-7,width:74,height:74),from:.zero,
                        operation:.sourceOver,fraction:alpha,respectFlipped:true,hints:nil)
            riverLabel(title,NSRect(x:2,y:60,width:bounds.width-4,height:21),
                       size:13,weight:.semibold,centered:true,color:color)
        } else {
            let width=(title as NSString).size(withAttributes:[.font:NSFont.systemFont(ofSize:13,weight:.semibold)]).width
            let start:CGFloat = kind == .toggle ? 7 : max(2,round((bounds.width-width-(image == nil ? 0:23))/2))
            if let image {
                let scale=min(16/max(image.size.width,1),16/max(image.size.height,1))
                let w=scale*image.size.width,h=scale*image.size.height
                image.draw(in:NSRect(x:start+(16-w)/2,y:(bounds.height-h)/2,width:w,height:h),
                           from:.zero,operation:.sourceOver,fraction:alpha,respectFlipped:true,hints:nil)
            }
            let tx=start+(image == nil ? 0:22)
            riverLabel(title,NSRect(x:tx,y:(bounds.height-18)/2,width:bounds.width-tx,height:21),
                       size:13,weight:.semibold,color:color)
            if kind == .toggle {
                let x=bounds.maxX-44
                (toggled ? palette.accent : palette.off).setFill()
                NSBezierPath(roundedRect:NSRect(x:x,y:7,width:37,height:22),xRadius:11,yRadius:11).fill()
                palette.thumb.setFill()
                NSBezierPath(ovalIn:NSRect(x:x+(toggled ? 18 : 3),y:10,width:16,height:16)).fill()
            }
        }
        drawKeyboardFocus(radius: card ? 15 : 10, dark: main || palette.night)
    }
}
