import AppKit
import ApplicationServices

package func screenInAXCoordinates(_ frame: CGRect, primaryTop: CGFloat) -> CGRect {
    CGRect(x: frame.minX, y: primaryTop - frame.maxY, width: frame.width, height: frame.height)
}

/// NSApplication reports the active app's presentation options, not the screen it occupies.
/// On multiple monitors require a matching window on the bird's screen. When Dock and
/// menu bar both auto-hide, a maximized window alone is ambiguous.
package enum FullscreenEvidence {
    package static func covers(_ screen: CGRect, window: CGRect) -> Bool {
        !screen.isEmpty && !window.isEmpty &&
        abs(window.minX - screen.minX) <= 1 && abs(window.maxX - screen.maxX) <= 1 &&
        abs(window.minY - screen.minY) <= 1 && abs(window.maxY - screen.maxY) <= 1
    }

    package static func matches(screen: CGRect, visible: CGRect, screens: Int,
                                systemFullscreen: Bool, hidesMenu: Bool, windows: [CGRect]) -> Bool {
        guard screens > 0, !screen.isEmpty else { return false }
        // Full-screen Spaces may expose only a narrow strip of their window to Core Graphics.
        if screens == 1 && systemFullscreen { return true }
        guard systemFullscreen || hidesMenu || (!visible.isEmpty && !covers(screen, window: visible))
            else { return false }
        return windows.contains { covers(screen, window: $0) }
    }

    /// Only owner and frame metadata, no pixels, window titles or application names.
    static func frames(pid: Int32) -> [CGRect] {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        let windows = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String:Any]] ?? []
        return windows.compactMap { info in
            guard info[kCGWindowOwnerPID as String] as? Int32 == pid,
                  info[kCGWindowLayer as String] as? Int == 0,
                  (info[kCGWindowAlpha as String] as? CGFloat ?? 1) > 0,
                  let bounds = info[kCGWindowBounds as String] as? [String:CGFloat] else { return nil }
            return CGRect(dictionaryRepresentation: bounds as CFDictionary)
        }
    }
}

/// Two matching samples filter animations while switching Spaces. A stalled AX
/// client must never block menu input or queue old decisions across displays.
final class DndMonitor {
    var behaviorProvider: () -> Behavior? = { nil }
    private var timer: Timer?
    private var spaceObserver: NSObjectProtocol?
    private var checking = false
    private var fsOnStreak = 0, fsOffStreak = 0
    private var graceUntil: CFTimeInterval = 0
    private(set) var axBroken = false
    weak var axMenuItem: NSMenuItem?
    private let axQueue = DispatchQueue(label: "kf.dnd.ax", qos: .utility)

    func menuInteracted() {
        // A minute-long blanket exemption used to let Fei obscure a video right after a click.
        graceUntil = CACurrentMediaTime() + 1
    }

    deinit {
        timer?.invalidate()
        if let observer = spaceObserver { NSWorkspace.shared.notificationCenter.removeObserver(observer) }
    }

    /// 深链系统设置辅助功能页(菜单提醒行与引导弹窗共用)
    static func openAccessibilityPane() {
        let deep = URL(string: "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility")!
        if !NSWorkspace.shared.open(deep) {
            NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!)
        }
    }

    func start() {
        guard timer == nil, PetRun.canUseServices else { return }
        let t = Timer(timeInterval: 2, repeats: true) { [weak self] _ in self?.check() }
        RunLoop.main.add(t, forMode: .common)
        timer = t
        spaceObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.activeSpaceDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in self?.check() }
        kfLog("dnd: monitor started accessibility=\(AXIsProcessTrusted())")
        check()
    }

    private func check() {
        guard !checking, let behavior = behaviorProvider(), let screen = behavior.birdScreen else { return }
        // Never request Accessibility or show a dialog during playback. A menu item
        // offers an explicit opt-in if the user wants better multi-display detection.
        let trusted = AXIsProcessTrusted()
        if axBroken != !trusted {
            axBroken = !trusted
            axMenuItem?.isHidden = trusted
        }
        guard let frontPid = NSWorkspace.shared.frontmostApplication?.processIdentifier,
              frontPid != ProcessInfo.processInfo.processIdentifier else {
            fsOnStreak = 0
            return
        }
        let displays = NSScreen.screens
        let count = displays.count
        let top = displays.first?.frame.maxY ?? 0
        let frame = screen.frame
        let rect = screenInAXCoordinates(frame, primaryTop: top)
        let visible = screenInAXCoordinates(screen.visibleFrame, primaryTop: top)
        let options = NSApp.currentSystemPresentationOptions
        let fullscreen = options.contains(.fullScreen)
        let hidesMenu = options.contains(.hideMenuBar)
        checking = true
        axQueue.async { [weak self] in
            let direct = fullscreen && count == 1
            let viaAX = !direct && trusted && Self.queryFullscreen(scrFrame: rect, frontPid: frontPid)
            let conference = !direct && !viaAX && MeetingActivity.running()
            let detected = direct || viaAX || conference || FullscreenEvidence.matches(screen: rect, visible: visible,
                screens: count, systemFullscreen: fullscreen, hidesMenu: hidesMenu,
                windows: FullscreenEvidence.frames(pid: frontPid))
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.checking = false
                guard let behavior = self.behaviorProvider(),
                      behavior.birdScreen?.frame == frame,
                      NSWorkspace.shared.frontmostApplication?.processIdentifier == frontPid else {
                    self.fsOnStreak = 0
                    self.fsOffStreak = 0
                    return
                }
                self.fsOnStreak = detected ? self.fsOnStreak + 1 : 0
                self.fsOffStreak = detected ? 0 : self.fsOffStreak + 1
                if !behavior.dndActive && self.fsOnStreak >= 2 &&
                    CACurrentMediaTime() >= self.graceUntil {
                    let source = conference ? "meeting" : direct ? "presentation" : viaAX ? "AX" : "bounds"
                    kfLog("dnd: 进入勿扰，鸟隐身+静音 source=\(source)")
                    behavior.enterDnd()
                } else if behavior.dndActive && self.fsOffStreak >= 2 {
                    kfLog("dnd: 结束勿扰，恢复")
                    if behavior.isOnScreen && !behavior.isSleeping { behavior.exitDnd() }
                    else { behavior.clearDndFlag() }
                }
            }
        }
    }

    private static func queryFullscreen(scrFrame: CGRect, frontPid: Int32) -> Bool {
        let appEl = AXUIElementCreateApplication(frontPid)
        AXUIElementSetMessagingTimeout(appEl, 0.3)
        var winsRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(appEl, kAXWindowsAttribute as CFString, &winsRef) == .success,
              let wins = winsRef as? [AXUIElement] else { return false }
        for win in wins {
            guard let rect = axFrame(win), scrFrame.contains(CGPoint(x:rect.midX,y:rect.midY)) else { continue }
            var fs: CFTypeRef?
            if AXUIElementCopyAttributeValue(win, "AXFullScreen" as CFString, &fs) == .success,
               (fs as? Bool) == true { return true }
            // Borderless video is covered by the same conservative geometry check as
            // public fallback. Do not assume a window of maximized size is a player.
        }
        return false
    }

    /// AX 窗口矩形(kAXPosition + kAXSize,AXValue 解包)
    private static func axFrame(_ win: AXUIElement) -> CGRect? {
        var posRef: CFTypeRef?; var sizeRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(win, kAXPositionAttribute as CFString, &posRef) == .success,
              AXUIElementCopyAttributeValue(win, kAXSizeAttribute as CFString, &sizeRef) == .success,
              let pr = posRef, let sr = sizeRef else { return nil }
        var p = CGPoint.zero; var sz = CGSize.zero
        guard AXValueGetValue(pr as! AXValue, .cgPoint, &p),
              AXValueGetValue(sr as! AXValue, .cgSize, &sz) else { return nil }
        return CGRect(origin: p, size: sz)
    }

}

enum AccessNotice {
    static var title: String { RiverStyle.text("允许检测全屏应用", "Detect full-screen apps") }

    @discardableResult
    static func show(path: String, onClose: @escaping (Int) -> Void) -> KFDialog {
        let message = RiverStyle.text(
            "开启辅助功能权限后，全屏播放时翡会自动隐身。也可以稍后再开。\n\n在「系统设置 → 隐私与安全性 → 辅助功能」中添加并启用这份应用。若旧版仍在列表里，请先移除旧条目。\n\n",
            "Allow Accessibility so Fei can hide when you go full screen. You can also do this later.\n\nOpen System Settings → Privacy & Security → Accessibility. Remove an older entry if present, then add and enable this app.\n\n")
        return KFDialog.show(title: title, message: message + path,
                             buttons: [RiverStyle.text("打开系统设置", "Open System Settings"),
                                       Language.t("update.later")], width: 480, onClose: onClose)
    }
}

import CoreAudio

// Read only application and activity metadata. Never open a capture device or
// collect audio, call titles or participants. No permission prompt is needed.
package enum MeetingActivity {
    package static func matches(_ bundle: String, active: Bool) -> Bool {
        guard active else { return false }
        return ["us.zoom.xos", "com.microsoft.teams", "com.microsoft.teams2",
                "com.tencent.meeting", "com.tencent.wemeet", "com.tencent.voovmeeting",
                "com.apple.facetime", "com.cisco.webexmeetingsapp", "com.cisco.webex2",
                "com.bytedance.macos.feishu", "com.bytedance.macos.lark",
                "com.alibaba.dingtalkmac"].contains(bundle.lowercased())
    }

    static func running() -> Bool {
        guard #available(macOS 14.2, *) else { return false }
        let system = AudioObjectID(kAudioObjectSystemObject)
        func address(_ key: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
            AudioObjectPropertyAddress(mSelector:key, mScope:kAudioObjectPropertyScopeGlobal,
                                       mElement:kAudioObjectPropertyElementMain)
        }
        func scalar(_ id:AudioObjectID,_ key:AudioObjectPropertySelector)->UInt32 {
            var a=address(key), value:UInt32=0, length:UInt32=4
            guard AudioObjectGetPropertyData(id,&a,0,nil,&length,&value)==noErr, length==4 else {return 0}
            return value
        }
        var size:UInt32=0, a=address(kAudioHardwarePropertyProcessObjectList)
        guard AudioObjectGetPropertyDataSize(system,&a,0,nil,&size)==noErr,
              size>=4, size<=65536, size%4==0 else { return false }
        var ids=[AudioObjectID](repeating:0,count:Int(size)/4)
        let ok=ids.withUnsafeMutableBytes { buf in
            AudioObjectGetPropertyData(system,&a,0,nil,&size,buf.baseAddress!)
        }
        guard ok==noErr else {return false}
        for id in ids.prefix(Int(size)/4) where scalar(id,kAudioProcessPropertyIsRunningInput) == 1 {
            let pid=Int32(bitPattern:scalar(id,kAudioProcessPropertyPID))
            guard pid>0, let name=NSRunningApplication(processIdentifier:pid)?.bundleIdentifier else {continue}
            if matches(name,active:true) {return true}
        }
        return false
    }
}
