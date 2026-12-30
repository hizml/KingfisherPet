import AppKit

/// All notices share one AppKit window per flow. The first button is the
/// main action. The close button and Esc both use the cancellation path.
final class KFDialog: NSObject, NSWindowDelegate {

    private var window: NSWindow?
    private var onClose: ((Int) -> Void)?
    /// Same-window deformation path: externally replaceable callback (for the single-window update flow; takes priority over onClose)
    var onAction: ((Int) -> Void)?
    private var closed = false
    private var installing = false

    private static var live: [KFDialog] = []   // 保活:闭包持有自己直到关闭

    private var width: CGFloat = 464
    private var noAutoClose: Int? = nil
    private var progressWin: ProgressPanel?
    private var customIcon: NSImage?

    func bringToFront() {
        let opening = window?.isVisible != true
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
        if opening { window?.makeFirstResponder(nil) }
    }

    @discardableResult
    static func show(title: String, message: String, buttons: [String],
                     width: CGFloat = 380, noAutoCloseButton: Int? = nil, icon: NSImage? = nil,
                     onClose: @escaping (Int) -> Void) -> KFDialog {
        let d = KFDialog()
        d.onClose = onClose
        d.width = max(464, width)
        d.customIcon = icon
        d.noAutoClose = noAutoCloseButton
        d.build(title: title, message: message, buttons: buttons)
        live.append(d)
        return d
    }

    // MARK: - 同窗变形(检查中→结果→下载进度全程一个窗,不消失)

    /// 原地换内容(窗口不关不重建,无感知延迟)
    func refresh(title: String, message: String, buttons: [String],
                 noAutoCloseButton: Int? = nil) {
        guard !closed else { return }
        noAutoClose = noAutoCloseButton
        build(title: title, message: message, buttons: buttons)
    }

    /// 进度态:同窗切「标题+进度条+百分比」;updateProgress 刷新
    func enterProgress(title: String) {
        guard !closed else { return }
        let p = ProgressPanel(title: title, width: width)
        swapContent(to: p, newHeight: ProgressPanel.height)
        progressWin = p
        p.onCancel = { [weak self] in self?.finish(-1) }
    }

    func updateProgress(_ pct: Int) {
        progressWin?.update(pct)
    }

    func markInstalling() {
        guard !closed else { return }
        installing = true
        window?.standardWindowButton(.closeButton)?.isEnabled = false
        refresh(title: RiverStyle.text("正在安装更新", "Installing update"),
                message: RiverStyle.text("安装完成后，翡会重新启动。", "Fei will restart when installation is complete."),
                buttons: [])
    }

    /// 调用方主动关(进度结束/失败转场)
    func close() {
        finish(-2)
    }

    /// Esc 等价键入口(KFDialogWindow 回调;等价关闭钮 → -1)
    func finishFromKeyEquivalent() { if !installing { finish(-1) } }

    // MARK: - 内部

    var previewView: NSView? { window?.contentView }

    /// The offscreen previews cannot exercise AppKit's key-window focus selection.
    /// Give this isolated About panel a local callback only. No URL is opened.
    static func checkKeyWindow(in directory: URL, completion: @escaping (Bool) -> Void) {
        guard PetRun.isIsolated else { completion(false); return }
        var result: Int?
        let about = show(title: Language.t("about.title"), message: Language.t("about.body"),
                         buttons: [Language.t("about.ok"), Language.t("about.github")]) { result = $0 }
        func inspect(remaining: Int) {
            guard let w = about.window, let view = w.contentView else {
                about.close(); completion(false); return
            }
            if !w.isKeyWindow && remaining > 0 {
                DispatchQueue.main.asyncAfter(deadline: .now()+0.1) { inspect(remaining: remaining-1) }
                return
            }
            let buttons = view.subviews.compactMap { $0 as? PanelButton }
            func save(_ state: String) -> Data? {
                view.layoutSubtreeIfNeeded()
                w.displayIfNeeded()
                guard let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
                view.cacheDisplay(in: view.bounds, to: bitmap)
                guard let data = bitmap.representation(using: .png, properties: [:]) else { return nil }
                do {
                    try data.write(to: directory.appendingPathComponent("ui-about-" + state + ".png"), options: .atomic)
                    return data
                } catch { return nil }
            }
            func move(forward: Bool) -> PanelButton? {
                for _ in 0..<8 {
                    if forward { w.selectNextKeyView(nil) } else { w.selectPreviousKeyView(nil) }
                    if let button = w.firstResponder as? PanelButton { return button }
                }
                return nil
            }
            let neutral = w.isKeyWindow && !(w.firstResponder is RiverControlButton)
            let muted = buttons.count == 2 && buttons.allSatisfy {
                $0.focusRingType == .none && $0.cell?.focusRingType == NSFocusRingType.none && !$0.showsKeyboardFocus
            }
            let initial = save("key")
            let first = move(forward: true)
            let tab = first?.showsKeyboardFocus == true
            let keyboard = save("tab")
            let second = move(forward: true)
            let switched = first !== second && second?.showsKeyboardFocus == true && first?.showsKeyboardFocus == false
            let back = move(forward: false)
            let reversed = back === first && back?.showsKeyboardFocus == true
            let painted = initial != nil && keyboard != nil && initial != keyboard
            let cleared = w.makeFirstResponder(nil) && buttons.allSatisfy { !$0.showsKeyboardFocus }
            let ok = neutral && muted && tab && switched && reversed && cleared && painted && result == nil
            kfLog("ui focus: key=\(w.isKeyWindow) neutral=\(neutral) noSystemRing=\(muted) tab=\(tab) switched=\(switched) back=\(reversed) cleared=\(cleared) painted=\(painted)")
            about.close()
            completion(ok)
        }
        DispatchQueue.main.asyncAfter(deadline: .now()+0.15) { inspect(remaining: 15) }
    }

    private func build(title: String, message: String, buttons: [String]) {
        typealias R = RiverStyle
        progressWin = nil
        let about = title == Language.t("about.title")
        let access = title == AccessNotice.title
        let failure = title == Language.t("update.failed")
        let latest = title == Language.t("update.latest")
        let update = title.hasPrefix(Language.t("update.found")) || latest || failure || title == Language.t("menu.checkUpdate")
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev"
        let isPair = title.hasPrefix(String(Language.t("lan.pairTitle").prefix(4)))
        let caption = about ? R.text("关于翡", "About Fei") :
            access ? R.text("全屏勿扰", "Full-screen focus") :
            isPair ? R.text("附近的翠鸟", "Nearby birds") :
            update ? R.text("软件更新", "Software update") : R.text("翡", "Fei")
        let bird = about ? "idle_2" : access ? "sleep_2" : failure ? "miss_88" :
            latest ? "happy_5" : isPair ? "idle_6" : "watch_1"
        let sub = about ? R.text("小毛团", "Fluff") + "   ·   v" + version :
            latest ? "v" + version : R.text("翡  ·  翠鸟桌宠", "Fei  ·  Desktop Kingfisher")
        let headerHeight: CGFloat = 136
        let m: CGFloat = 24
        let gap: CGFloat = 9
        let minButton: CGFloat = 78
        let maxWidth = (NSScreen.main?.visibleFrame.width ?? 780) - 40
        let font = R.type(13, .semibold)
        let widths: [CGFloat] = buttons.map {
            max(minButton, ceil(($0 as NSString).size(withAttributes: [.font: font]).width)+32)
        }
        let rowWidth = widths.reduce(0,+) + CGFloat(max(0,buttons.count-1))*gap
        width = min(maxWidth, max(width, rowWidth + m*2))
        let stacked = rowWidth > width-m*2
        let rowHeight: CGFloat = buttons.isEmpty ? 20 : (stacked ? CGFloat(buttons.count)*45 - 9 : 36)
        let textWidth = width - m*2
        let titleCap = RiverHeader.textWidth(width: width, height: headerHeight, pair: isPair)
        let titleLong = (title as NSString).size(withAttributes: [.font: R.type(15, .bold)]).width > titleCap - 10
        let portrait = about ? R.art("idle_2") ?? customIcon : customIcon
        let shortTitle = titleLong ? caption : title
        var body = about ? Language.t("about.body") : latest ? R.text("正在使用最新版本的翡。", "Your copy of Fei is up to date.") : message
        if titleLong { body = title + "\n\n" + body }
        let label = NSTextField(wrappingLabelWithString: body)
        label.font = R.type(14, .medium)
        label.textColor = R.ink
        label.lineBreakMode = .byWordWrapping
        label.preferredMaxLayoutWidth = textWidth
        label.isSelectable = true
        let attr = NSMutableParagraphStyle()
        attr.lineSpacing = 3
        attr.lineBreakMode = .byWordWrapping
        label.attributedStringValue = NSAttributedString(string: body, attributes: [
            .font: R.type(14, .medium), .foregroundColor: R.ink, .paragraphStyle: attr
        ])
        let measured = label.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: textWidth, height: 6000)).height ?? 0
        let lines = max(measured, label.attributedStringValue.boundingRect(
            with: NSSize(width: textWidth-6, height: 6000), options: [.usesLineFragmentOrigin,.usesFontLeading]).height)
        let bodyHeight = max(24, ceil(lines)+5)
        let available = NSScreen.main?.visibleFrame.height ?? 650
        let bodyLimit = max(65, available-headerHeight-rowHeight-125)
        let textHeight = min(bodyHeight, bodyLimit)
        let height = headerHeight + 20 + textHeight + 15 + rowHeight + 21
        let root = RiverView(frame: NSRect(x: 0, y: 0, width: width, height: height))
        root.fill = R.cream
        let head = RiverHeader(width: width, height: headerHeight, bird: bird, title: shortTitle,
                               detail: sub, caption: titleLong ? R.text("翡", "Fei") : caption,
                               pair: isPair, customImage: portrait)
        root.addSubview(head)
        let textRect = NSRect(x: m, y: headerHeight+20, width: textWidth, height: textHeight)
        if textHeight < bodyHeight {
            let pane = NSScrollView(frame: textRect)
            pane.hasVerticalScroller = true
            pane.scrollerStyle = .overlay
            pane.drawsBackground = false
            let doc = RiverView(frame: NSRect(x: 0, y: 0, width: textWidth, height: bodyHeight))
            label.frame = doc.bounds
            doc.addSubview(label)
            pane.documentView = doc
            root.addSubview(pane)
        } else {
            label.frame = textRect
            root.addSubview(label)
        }
        var right = width - m
        for (i, title) in buttons.enumerated() {
            let bw = stacked ? textWidth : widths[i]
            let y = height - 21 - 36 - (stacked ? CGFloat(i)*45 : 0)
            let button = PanelButton(title, frame: NSRect(x: stacked ? m : right-bw, y: y, width: bw, height: 36),
                                     style: i == 0 ? .primary : .secondary, target: self, action: #selector(tapped(_:)))
            button.tag = 100+i
            if i == 0 && !isPair { button.keyEquivalent = "\r" }
            right -= bw + gap
            root.addSubview(button)
        }
        if buttons.isEmpty {
            let spinner = NSProgressIndicator(frame: NSRect(x: m, y: height - 43, width: 18, height: 18))
            spinner.style = .spinning
            spinner.controlSize = .small
            spinner.isIndeterminate = true
            root.addSubview(spinner)
            spinner.startAnimation(nil)
        }
        if let window {
            window.title = title
            swapContent(to: root, newHeight: height)
        } else {
            let w = KFDialogWindow(contentRect: root.bounds, styleMask: [.titled, .closable, .fullSizeContentView],
                                   backing: .buffered, defer: false)
            R.configure(w)
            w.title = title
            w.escDialog = self
            w.delegate = self
            w.contentView = root
            w.initialFirstResponder = nil
            w.recalculateKeyViewLoop()
            w.center()
            window = w
            if !RiverPreview.isCapturing { bringToFront() }
        }
    }

    /// Resize in place, preserving the center unless it would be off-screen.
    private func swapContent(to root: NSView, newHeight: CGFloat) {
        guard let w = window else { return }
        let old = w.frame
        let ideal = NSRect(x: old.midX-width/2, y: old.midY-newHeight/2, width: width, height: newHeight)
        w.setFrame(w.constrainFrameRect(ideal, to: w.screen), display: false)
        w.contentView = root
        w.recalculateKeyViewLoop()
        w.makeFirstResponder(nil)
        w.displayIfNeeded()
    }

    @objc private func tapped(_ b: NSButton) {
        let idx = b.tag - 100
        if noAutoClose == idx {
            (onAction ?? onClose)?(idx)   // 同窗流程回调在 onAction(refresh 后重挂);此处曾是 onClose=点击无声(老板实锤)
            return
        }
        finish(idx)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool { !installing }

    func windowWillClose(_ notification: Notification) {
        finish(-1)
    }

    private func finish(_ idx: Int) {
        guard !closed else { return }
        closed = true
        window?.orderOut(nil)
        Self.live.removeAll { $0 === self }
        if idx != -2 { (onAction ?? onClose)?(idx) }
        // 清回调断环(评审 M8:UpdateService 的 handler 强捕获 dlg,dlg→onAction→dlg
        // 自环让整棵窗口对象图在关窗后滞留——每次「检查更新」泄漏一份)
        onAction = nil
        onClose = nil
    }
}

/// 弹窗宿主窗口:Esc = 关闭钮语义(头注释承诺的 onClose(-1),此前无实现)
final class KFDialogWindow: NSWindow {
    weak var escDialog: KFDialog?
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.keyCode == 53, let d = escDialog {   // 53 = Esc
            d.finishFromKeyEquivalent()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

final class ProgressPanel: RiverView {
    static let height: CGFloat = 252
    private var label: NSTextField!
    private var track: RiverView!
    private var progress: RiverView!
    var onCancel: (() -> Void)?

    init(title: String, width: CGFloat) {
        typealias R = RiverStyle
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: Self.height))
        fill = R.cream
        addSubview(RiverHeader(width: width, height: 136, bird: "fly_fish_3", title: title,
                                detail: R.text("下载完成后会安装并重新启动。", "Fei will install and restart when ready."),
                                caption: R.text("软件更新", "Software update")))
        track = box(NSRect(x: 24, y: 164, width: width-102, height: 10), R.reed, radius: 5, stroke: nil)
        progress = track.box(track.bounds, R.jade, radius: 5, stroke: nil)
        label = R.label("0%", in: self, rect: NSRect(x: width-75, y: 157, width: 50, height: 24), size: 15,
                        weight: .bold, color: R.moss, align: .right)
        addSubview(PanelButton(R.text("取消更新", "Cancel update"), frame: NSRect(x: width-161, y: 199, width: 137, height: 32),
                               style: .secondary, target: self, action: #selector(cancel)))
        update(0)
    }

    @objc private func cancel() { onCancel?() }

    func update(_ pct: Int) {
        let value = min(100, max(0, pct))
        progress.frame.size.width = track.bounds.width * CGFloat(value)/100
        progress.isHidden = value == 0
        progress.needsDisplay = true
        label.stringValue = "\(value)%"
    }

    required init?(coder: NSCoder) { fatalError() }
}
