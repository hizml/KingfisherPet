import AppKit
import AVFoundation
import Foundation
import ImageIO

/// sprites.json 结构
struct SpriteManifest: Codable {
    let fps: [String: Double]
    let sequences: [String: [String]]
}

/// 只保留显示用位图及对应的命中缓冲。菜单小图和访客也用这同一份位图。
struct PetFrame {
    let cgImage: CGImage
    let alpha: [UInt8]     // 顶行在前
    var w: Int { cgImage.width }
    var h: Int { cgImage.height }
    var byteCount: Int { cgImage.bytesPerRow * h + alpha.count }
}

/// 清单按主题读取，贴图按需解码。访客和本机共用同一个有上限的缓存。
final public class SpriteLibrary {
    static let shared = SpriteLibrary()
    package static let defaultTheme = "fluff"
    package static let themes = [defaultTheme]

    private struct FrameKey: Hashable {
        let theme: String
        let name: String
    }

    // 按最近使用顺序回收，常用的短循环可整段复用。长演出始终只留最近的一小段。
    static let frameBudget = 16 * 1024 * 1024
    static let frameLimit = 32  // 容纳完整 28 帧待机，避免每轮重复解码
    private var frames: [FrameKey: PetFrame] = [:]
    private var order: [FrameKey] = []
    private(set) var cachedBytes = 0
    var cachedCount: Int { frames.count }
    private var missing: Set<FrameKey> = []
    private var prefetching = false
    private var manifests: [String: SpriteManifest] = [:]
    private(set) var manifest = SpriteManifest(fps: [:], sequences: [:])
    let currentTheme = SpriteLibrary.defaultTheme
    var mishap:AVAudioPlayer?
    var effectPlayer:AVAudioPlayer?
    var lastEffect = ""
    var soundToken:UUID?
    var pendingSound:(()->Void)?
    private var probeID:UUID?

    var soundOn = true {
        didSet { if !soundOn { pauseAllPeeps() } }
    }
    /// 睡眠(锁屏/系统睡眠)期间临时禁声;不影响用户设置 soundOn。由 Behavior 在入睡/醒来时切换。
    var mutedForSleep = false {
        didSet { if mutedForSleep { pauseAllPeeps() } }
    }

    private init() {
        _ = loadTheme(Self.defaultTheme)
    }

    private func resourceURL(_ name: String, ext: String, theme: String) -> URL? {
        guard theme == Self.defaultTheme else { return nil }
        return Bundle.main.url(forResource:name,withExtension:ext,subdirectory:"Sprites/fluff")
    }

    // MARK: - 加载主题
    private func readManifest(_ theme: String) -> SpriteManifest? {
        if let m = manifests[theme] { return m }
        guard Self.themes.contains(theme),
              let url = resourceURL("sprites", ext: "json", theme: theme),
              let data = try? Data(contentsOf: url),
              let m = try? JSONDecoder().decode(SpriteManifest.self, from: data),
              m.sequences["idle"]?.isEmpty == false,
              m.sequences.values.allSatisfy({ !$0.isEmpty }),
              m.fps.values.allSatisfy({ $0.isFinite && $0 > 0 && $0 <= 120 }) else {
            kfLog("sprites: 主题 \(theme) 的清单缺失或损坏")
            return nil
        }
        manifests[theme] = m
        return m
    }

    private func loadTheme(_ theme: String) -> Bool {
        guard let m = readManifest(theme),let first = m.sequences["idle"]?.first,
              frame(FrameKey(theme:theme,name:first)) != nil else { return false }
        manifest = m
        return true
    }
    func sequence(_ state: String) -> [String]? { manifest.sequences[state] }
    func fps(_ state: String) -> Double { manifest.fps[state] ?? 8 }
    var idleName: String { "idle_0" }  // 正常站姿。settle 是刚落地时的压腿帧。

    // A command starts one complete performance. Wait on its last pose for the
    // next command, even when the frame count or the shell's refresh rate changes.
    static let singlePassStates: Set<String> = [
        "eat", "forage", "shake", "puff", "egg", "miss", "dive", "fly_fish", "peck"
    ]
    package static func restartsAnimation(from previous: String, to next: String) -> Bool {
        previous != next || singlePassStates.contains(next)
    }


    package static func frameIndex(state: String, time: Double, fps: Double, count: Int) -> Int {
        let index = time * fps
        guard count > 0, index.isFinite, index >= 0, index < Double(Int.max) else { return 0 }
        let phase = Int(index)
        if singlePassStates.contains(state) { return min(phase, count - 1) }
        // 起跳、落脚、合眼只做一次。以后只循环拍翅和呼吸，与两端命中表一致。
        let intro: Int
        switch (state, count) {
        case ("fly", 14): intro = 4
        case ("idle", 31), ("sleep", 13): intro = 3
        default: intro = 0
        }
        return phase < intro ? phase : intro + (phase - intro) % (count - intro)
    }

    // Coordinates are top-down and half-open, just like the pixel buffer and the view.
    package static func pixelIndex(x: Double, y: Double, width: Int, height: Int, facingRight: Bool) -> Int? {
        guard x >= 0, x < 1, y >= 0, y < 1, width > 0, width <= 2048, height > 0, height <= 2048 else { return nil }
        let column = Int(x * Double(width))
        return Int(y * Double(height)) * width + (facingRight ? width - 1 - column : column)
    }

    /// 菜单栏与关于窗口使用待机首帧。
    func portrait(theme: String, size: CGFloat) -> NSImage? {
        guard readManifest(theme)?.sequences["idle"]?.contains(idleName) == true,
              let f = frame(FrameKey(theme: theme, name: idleName)) else { return nil }
        return NSImage(cgImage: f.cgImage, size: NSSize(width: size, height: size))
    }

    func frame(_ name: String, state: String = "") -> PetFrame? {
        frame(FrameKey(theme: currentTheme, name: name))
    }

    private func frame(_ key: FrameKey) -> PetFrame? {
        if let old = frames[key] {
            // A visitor animating next to a resident must not displace every hot idle frame.
            if order.last != key, let i=order.firstIndex(of:key) {
                order.remove(at:i)
                order.append(key)
            }
            return old
        }
        guard !missing.contains(key) else { return nil }
        guard let url = resourceURL(key.name, ext: "png", theme: key.theme),
              let f = Self.decode(url) else {
            missing.insert(key)
            kfLog("sprites: 缺少或无法解码 \(key.theme)/\(key.name).png")
            return nil
        }
        store(f, for: key)
        return f
    }

    private func store(_ f: PetFrame, for key: FrameKey) {
        guard frames[key] == nil, f.byteCount <= Self.frameBudget else { return }
        while cachedBytes + f.byteCount > Self.frameBudget || order.count >= Self.frameLimit {
            if let old = frames.removeValue(forKey: order.removeFirst()) { cachedBytes -= old.byteCount }
        }
        frames[key] = f
        order.append(key)
        cachedBytes += f.byteCount
    }

    /// 每次换帧只提前解码下一张，不排队积压，也不让后台线程读写主线程的缓存。
    func prefetch(_ name: String, state: String) {
        guard !prefetching else { return }
        let key = FrameKey(theme: currentTheme, name: name)
        guard frames[key] == nil, !missing.contains(key),
              let url = resourceURL(name, ext: "png", theme: key.theme) else { return }
        prefetching = true
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let decoded = Self.decode(url)
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.prefetching = false
                if let decoded, self.currentTheme == key.theme {
                    self.store(decoded, for: key)
                }
            }
        }
    }

    /// 场景测试才逐帧验收，避免把按需加载的缓存数量当作资源数量。
    func validateThemeFrames() -> (loaded: Int, total: Int) {
        let names = Set(manifest.sequences.values.joined())
        let loaded = names.reduce(0) { $0 + (frame($1) == nil ? 0 : 1) }
        return (loaded, names.count)
    }

    func themedImage(_ name: String) -> CGImage? {
        guard let url = resourceURL(name, ext: "png", theme: currentTheme),
              let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        return CGImageSourceCreateImageAtIndex(source, 0, nil)
    }

    // Remote peers from an older version never select a local file or directory.
    func visitorTheme(_ id: String?) -> String? { currentTheme }
    func visitorImage(_ state: String,time: Double,theme: String? = nil) -> CGImage? {
        guard let seq = sequence(state), !seq.isEmpty else { return nil }
        let idx = Self.frameIndex(state:state,time:time,fps:fps(state),count:seq.count)
        return frame(seq[idx])?.cgImage
    }

    /// 直接在 Core Graphics 管理的位图上清掉半透明光晕。不要翻转 CTM，
    /// 内存首行就是图片顶行，与 PetView.isFlipped 的命中坐标一致。
    private static func decode(_ url: URL) -> PetFrame? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let cg = CGImageSourceCreateImageAtIndex(source, 0, nil) else { return nil }
        let w = cg.width, h = cg.height
        guard w > 0, h > 0, w <= 2048, h <= 2048,
              let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8,
                                  bytesPerRow: 4 * w, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
              let bytes = ctx.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
        ctx.setBlendMode(.copy)
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
        var alpha = [UInt8](repeating: 0, count: w * h)
        for i in 0..<(w * h) {
            let a = bytes[i * 4 + 3]
            if a <= 16 {
                // 极淡边缘也得真正透明，否则窗口服务器仍可能吞掉背后应用的点击。
                if a != 0 { bytes[i * 4] = 0; bytes[i * 4 + 1] = 0; bytes[i * 4 + 2] = 0; bytes[i * 4 + 3] = 0 }
            } else {
                alpha[i] = a
            }
        }
        guard let cleaned = ctx.makeImage() else { return nil }
        return PetFrame(cgImage: cleaned, alpha: alpha)
    }

    func whenMediaIsQuiet(_ play: @escaping () -> Void) {
        // 放音勿扰·叫前查:鸟想叫这一刻 spawn osascript 问一次 Now Playing,
        // 在播就吞掉这声。不轮询——spawn 有成本,叫的频率分钟级,150ms 探针延迟无感,
        // 零空转(此前 9s 轮询方案被否:太激进)。
        // 为什么子进程代查:GUI app 进程内所有 MediaRemote 路径拿不到全局状态
        // (macOS 15.4+ 本机实测),无 bundle 身份的 osascript 才能拿到。
        // 失败/超时/探针未回 → 照叫(fail-open,勿扰优先级低于功能可用)。
        guard PetRun.canUseServices else { play(); return }
        pendingSound = play
        guard probeID == nil else { return }
        let id = UUID()
        probeID = id
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.55) { [weak self] in
            guard let self, self.probeID == id else { return }
            self.probeID = nil
            kfLog("media: 探针超时,照叫(fail-open)")
            self.pendingSound?()
            self.pendingSound = nil
        }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
        proc.arguments = ["-l", "JavaScript", "-e", SpriteLibrary.mediaProbeJS]
        let out = Pipe(); proc.standardOutput = out; proc.standardError = Pipe()
        do {
            try proc.run()
            let h = out.fileHandleForReading
            proc.terminationHandler = { [weak self] _ in
                let txt = (try? h.readToEnd()).flatMap { String(data: $0, encoding: .utf8) }?
                    .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                DispatchQueue.main.async {
                    guard self?.probeID == id else { return }
                    self?.probeID = nil
                    defer { self?.pendingSound = nil }
                    // 解析 "r=<rate> t=<tsEpoch> e=<elapsed> n=<title>";畸形输出按"没播"处理(fail-open)
                    var rate = 0.0
                    var age: TimeInterval? = nil
                    var elapsed = 0.0
                    var title = ""
                    let parts = txt.split(separator: " ")
                    for p in parts {
                        if p.hasPrefix("r=") { rate = Double(p.dropFirst(2)) ?? 0 }
                        if p.hasPrefix("t=") {
                            if let t = Double(p.dropFirst(2)), t > 0 {
                                age = Date().timeIntervalSince1970 - t
                            }
                        }
                        if p.hasPrefix("e=") { elapsed = Double(p.dropFirst(2)) ?? 0 }
                        if p.hasPrefix("n=") { title = String(p.dropFirst(2)) }
                    }
                    // 活性第②路:与上一次叫声的快照比(进度走动/换歌 = 会话在推进)
                    let snap = SpriteLibrary.ProbeSnapshot(elapsed: elapsed, title: title)
                    let previous = SpriteLibrary.lastProbeSnapshot
                    let changed = Self.mediaAdvanced(previous?.elapsed,elapsed,
                                                     changedTitle:previous?.title != title)
                    SpriteLibrary.lastProbeSnapshot = snap
                    if SpriteLibrary.shouldSwallowChirp(rate: rate, sessionAgeSeconds: age,
                                                         snapshotChangedSinceLastProbe: changed) {
                        kfLog("media: 系统在播(rate=\(rate) 会话龄=\(age.map { Int($0) }.map { "\($0)s" } ?? "?")),吞掉这声叫")
                    } else {
                        if !SpriteLibrary.probeOK { SpriteLibrary.probeOK = true; kfLog("media: 叫前探针链路可用") }
                        kfLog("media: 照叫(rate=\(rate) 会话龄=\(age.map { Int($0) }.map { "\($0)s" } ?? "无"))")
                        self?.pendingSound?()
                    }
                }
            }
        } catch {
            probeID = nil
            pendingSound?()
            pendingSound = nil
        }
    }

    /// AVAudioPlayer does not publish a Now Playing session. Looking at a
    /// real media session, rather than the output device peak, avoids self-mute.
    static let mediaProbeJS = """
        const b = $.NSBundle.bundleWithPath("/System/Library/PrivateFrameworks/MediaRemote.framework");
        b.load;
        const request = $.NSClassFromString("MRNowPlayingRequest");
        const item = request.localNowPlayingItem;
        if (!item) { "nil" }
        else {
            const rate = parseFloat(item.nowPlayingInfo.valueForKey("kMRMediaRemoteNowPlayingInfoPlaybackRate").js + "");
            const ts = item.nowPlayingInfo.valueForKey("kMRMediaRemoteNowPlayingInfoTimestamp");
            const epoch = ts ? Math.floor(Date.parse(ts.js + "")) / 1000 : 0;
            "r=" + rate + " t=" + epoch + " e=" + (item.nowPlayingInfo.valueForKey("kMRMediaRemoteNowPlayingInfoElapsedTime") ?? 0).js + " n=" + ((item.nowPlayingInfo.valueForKey("kMRMediaRemoteNowPlayingInfoTitle") ?? "") + "").replace(/ /g, "_")
        }
        """

    /// 会话时间戳活性上限:Owner(播放器)超过此时长没刷新上报 = 时间戳这条路失效。
    /// 窗口 180s:僵尸解冻延迟 ≤3 分钟(叫声分钟级,无感)。
    public static let maxSessionAgeSeconds: TimeInterval = 180

    /// 探针信号 → 是否吞掉这声叫(纯函数,kf-tests 覆盖)。
    /// 活性双保险(实测各播放器上报习惯不一:浏览器暂停也刷 ts、咪咕僵尸全冻):
    ///   ① 时间戳新鲜(≤180s)——主人刚上报过;
    ///   ② 跨探针快照有变化(进度走动/换了歌)——两次叫声之间会话仍在推进。
    /// 吞 ⟺ rate>0 且(①或②);其余(暂停/无会话/双路皆死)一律照叫——fail-open。
    public static func shouldSwallowChirp(rate: Double, sessionAgeSeconds: TimeInterval?,
                                         snapshotChangedSinceLastProbe: Bool) -> Bool {
        guard rate > 0 else { return false }
        if let age = sessionAgeSeconds, age >= 0, age <= maxSessionAgeSeconds { return true }
        return snapshotChangedSinceLastProbe
    }
    private static var probeOK = false
    /// 上一次叫声时的会话快照(活性第②路:跨探针对比;仅主线程读写)
    fileprivate struct ProbeSnapshot: Equatable { let elapsed: Double; let title: String }
    fileprivate static var lastProbeSnapshot: ProbeSnapshot?
}
