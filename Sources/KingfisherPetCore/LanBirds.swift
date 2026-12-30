import Foundation
import Network
import QuartzCore

/// 局域网小鸟(v1.7.0 串门批):Bonjour(_kingfisherpet._tcp)发现同网段的翡,
/// TCP 换行 JSON 通信(HELLO/PEEP/VISIT/FISH/BUSY/BYE),纯本地零账号零服务器。
/// 演出复用 VisitorService;陌生邻居首发消息必须本机确认(隐私红线)。
/// 协议编解码与判定在 kf-core(Rust);Windows 侧的传输是 mdns-sd + std TCP,协议共用同一份。
public final class LanBirds {

    static let shared = LanBirds()

    // MARK: - 协议(纯函数,单测直打)

    public enum Lan {
        public static let protoVersion = 1
        static let serviceType = "_kingfisherpet._tcp"
        public static let maxLine = 1024          // 白名单小消息;超限静默丢弃(防灌包)
        static let heartbeat: TimeInterval = 5
        static let peerTimeout: TimeInterval = 10
        /// 串门冷却:每对邻居 30 分钟,双侧各记对方名,天然对称。【可调】
        static let visitCooldown: TimeInterval = 30 * 60
        /// 随机代号:翠鸟-3F2A(4 位大写十六进制)。不暴露主机名/IP(隐私红线)
        public static func randomCodename() -> String {
            KFCore.codename(UInt32.random(in: 0...0xFFFF))
        }
        public static let types = KFCore.lanTypes

        public static func encode(_ obj: [String: Any]) -> Data? {
            // 先按"整个字典"量一次长度:协议外的键值超限同样拒发(与旧实现同契约);
            // 真正的编码与字段级上限由 kf-core 负责
            guard let raw = try? JSONSerialization.data(withJSONObject: obj),
                  raw.count + 1 <= maxLine else { return nil }
            func str(_ k: String) -> String { obj[k] as? String ?? "" }
            return KFCore.lanEncode(kind: str("t"), name: str("name"), mid: str("mid"),
                                    token: str("token"), theme: str("theme")).map { Data($0.utf8) }
        }

        /// 解析一行:超长/坏 JSON/版本不认识/类型不在白名单 → nil(调用方静默丢弃)
        public static func decode(_ line: String) -> (type: String, v: Int, name: String, mid: String, token: String, theme: String)? {
            guard let m = KFCore.lanDecode(line) else { return nil }
            return (m.type, protoVersion, m.name, m.mid, m.token, m.theme)
        }

        /// A TCP read may split a character or include several messages. Limit
        /// individual lines in wire bytes, and decode only after the delimiter.
        package static func lines(_ bytes: Data, partial: inout Data) -> [String]? {
            var complete = [String]()
            for byte in bytes {
                if byte == 10 {
                    if !partial.isEmpty, let line = String(data: partial, encoding: .utf8) {
                        complete.append(line)
                    }
                    partial.removeAll(keepingCapacity: true)
                } else {
                    guard partial.count < maxLine - 1 else { return nil }
                    partial.append(byte)
                }
            }
            return complete
        }

        package static func target(_ selected: String?, online: [String]) -> String? {
            guard let selected else { return online.first }
            return online.contains(selected) ? selected : nil
        }

        /// 机器指纹:IOPlatformUUID 哈希取 16 位十六进制(稳定/不可逆,不广播原始 UUID)。
        /// 同机多实例握手即断(老板红线:本机的鸟不跟本机的鸟通信,开多少只都不行)
        public static func machineID() -> String {
            let uuid: String = {
                let port = IORegistryEntryFromPath(kIOMainPortDefault, "IOService:/")
                defer { IOObjectRelease(port) }
                guard let cf = IORegistryEntryCreateCFProperty(
                    port, "IOPlatformUUID" as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue(),
                    let s = cf as? String else { return "mac-unknown" }
                return s
            }()
            return KFCore.machineHash(uuid)
        }
    }

    // MARK: - 状态

    struct Peer {
        let conn: NWConnection
        var lastRecv: TimeInterval
        var theme = SpriteLibrary.defaultTheme
    }

    private(set) var peers: [String: Peer] = [:]     // 邻居名 → 连接
    private var connNames: [ObjectIdentifier: String] = [:]   // 连接 → 邻居名(入向连接收 HELLO 才知道)
    private var lineBuf: [ObjectIdentifier: Data] = [:]
    private var backupSince: [String:TimeInterval] = [:]
    private var waiting: [ObjectIdentifier: (conn: NWConnection, name: String?, since: TimeInterval)] = [:]
    var onlineNames: [String] { peers.keys.sorted() }

    /// 事件回调(主线程;KingfisherPetApp 注入:配对弹窗/演出/托盘刷新)
    var onEvent: ((Event) -> Void)?
    private var peepAnswerAt: [String: Double] = [:]   // 对唱应答冷却(每邻居 10s)
    enum Event {
        case peersChanged                       // 托盘刷新
        case peepReceived(String)               // 对唱:对方叫了一声(我们应答)
        case visitRequest(String, String)       // 串门请求(名, 对方皮肤——访客穿它;已配对才走到这)
        case fishReceived(String)               // 收到送鱼
    }

    // MARK: - 配对(隐私红线)。v1.7.20 全双向:PAIR/UNPAIR 同步"对方允许了我",
    // 双向配对 = allowed(我允许了对方)&& inbound(对方允许了我)——串门/送鱼按双向放行

    private static let kAllowed = "kingfisher.lan.allowed"       // [String]
    private static let kDenied = "kingfisher.lan.denied"         // [String]
    private static let kInbound = "kingfisher.lan.inbound"       // [String] 对方端已允许了我(PAIR 同步)
    private static let kMyToken = "kingfisher.lan.token"          // 本机身份令牌(随机 16 hex,一次生成)
    private static let kTokens = "kingfisher.lan.tokens"          // [String:String] 邻居名→对方令牌(PAIR 首次落账)
    var allowed: [String] { PetRun.defaults.stringArray(forKey: Self.kAllowed) ?? [] }
    var denied: [String] { PetRun.defaults.stringArray(forKey: Self.kDenied) ?? [] }
    var inbound: [String] { PetRun.defaults.stringArray(forKey: Self.kInbound) ?? [] }
    /// 本机身份令牌(所有出站消息携带;代号可被冒名,令牌不能)
    var myToken: String {
        if let t = PetRun.defaults.string(forKey: Self.kMyToken), !t.isEmpty { return t }
        let t = String(format: "%016llx", UInt64.random(in: UInt64.min...UInt64.max))
        PetRun.defaults.set(t, forKey: Self.kMyToken)
        return t
    }
    private var tokens: [String: String] {
        PetRun.defaults.dictionary(forKey: Self.kTokens) as? [String: String] ?? [:]
    }
    /// 令牌落账(first-wins:已存不同=疑似假冒抢注 → false)
    @discardableResult
    private func rememberToken(_ name: String, _ token: String) -> Bool {
        guard !token.isEmpty else { return false }
        var all = tokens
        if let t = all[name] { return t == token }
        all[name] = token
        PetRun.defaults.set(all, forKey: Self.kTokens)
        return true
    }
    private func tokenMatches(_ name: String, _ token: String) -> Bool {
        guard let t = tokens[name] else { return true }   // 未落账(还没交换过)不拦:动作另有 allowed 墙
        return t == token
    }
    func allowPeer(_ name: String) {
        if !allowed.contains(name) {
            PetRun.defaults.set(allowed + [name], forKey: Self.kAllowed)
        }
        PetRun.defaults.set(denied.filter { $0 != name }, forKey: Self.kDenied)   // 允许即解除拒绝
        notifyPair(name, paired: true)
    }
    func denyPeer(_ name: String) {
        if !denied.contains(name) {
            PetRun.defaults.set(denied + [name], forKey: Self.kDenied)
        }
        PetRun.defaults.set(allowed.filter { $0 != name }, forKey: Self.kAllowed)
        notifyPair(name, paired: false)
    }
    /// 名单管理:移除「我已允许」(取消授权;不改变拒绝态)
    func removePeer(_ name: String) {
        PetRun.defaults.set(allowed.filter { $0 != name }, forKey: Self.kAllowed)
        PetRun.defaults.set(denied.filter { $0 != name }, forKey: Self.kDenied)
        PetRun.defaults.set(inbound.filter { $0 != name }, forKey: Self.kInbound)
        notifyPair(name, paired: false)
    }
    /// 双向已配对(串门/送鱼的放行条件)
    func isDualPaired(_ name: String) -> Bool { allowed.contains(name) && inbound.contains(name) }
    /// 我方配对决定 → 在线即通知对端(离线则等重连握手时补发)
    private func notifyPair(_ name: String, paired: Bool) {
        guard let p = peers[name] else { return }
        send(p.conn, obj: ["t": paired ? "PAIR" : "UNPAIR", "v": Lan.protoVersion, "name": myName])
    }
    /// 串门冷却(每邻居名持久化;双向各自记对方名=每对邻居一个冷却)
    private static func visitKey(_ name: String) -> String { "kingfisher.lan.visit.\(name)" }
    func visitCooldownPassed(_ name: String) -> Bool {
        visitCooldownRemainingMinutes(name) == 0
    }
    func markVisit(_ name: String) {
        PetRun.defaults.set(Date(), forKey: Self.visitKey(name))
    }
    /// 串门冷却剩余分钟(纯函数,0=可串/过期;剩不足 1 分按 1 计)。
    /// 曾用 max(1,…) 永远 ≥1:过期后菜单永远挂着「冷却 1 分」、从未串过的也显示 1(Win 同款病同日修)
    public static func visitCdMinutes(elapsed: TimeInterval) -> Int {
        elapsed < 0 ? 0 : Int(KFCore.visitCdMinutes(elapsed: elapsed))
    }
    /// 串门冷却剩余分钟(0=可串;反馈文案用——老板两连撞冷却,只说"冷却中"等于没说)
    func visitCooldownRemainingMinutes(_ name: String) -> Int {
        let last = PetRun.defaults.object(forKey: Self.visitKey(name)) as? Date ?? .distantPast
        return LanBirds.visitCdMinutes(elapsed: Date().timeIntervalSince(last))
    }

    /// 对唱应答冷却判定(纯函数,每邻居 10s:恶意刷叫防线的轻量修法)
    public static func answerCdOk(last: TimeInterval?, now: TimeInterval) -> Bool {
        KFCore.answerCdOk(nowMs: Int64((now * 1000).rounded()),
                          lastMs: last.map { Int64(($0 * 1000).rounded()) })
    }

    /// 访客皮肤白名单(纯函数,实现在 kf-core):
    /// 只认本机支持的主题 id,空/未知回退本机(访客穿自己的皮肤——老板令)
    public static func guestThemeValid(_ theme: String) -> Bool {
        KFCore.themeValid(theme)
    }

    // MARK: - 生命周期

    private var browser: NWBrowser?
    private var listener: NWListener?
    private var heartbeatTimer: Timer?
    private(set) var myName: String = ""
    private let myMid: String = Lan.machineID()

    var isEnabled: Bool { listener != nil }

    /// 开启:昵称(首次生成随机代号并记住)+ 注册服务 + 浏览;关闭:全撤
    func setEnabled(_ on: Bool) {
        if on { start() } else { stop() }
    }

    private func start() {
        guard listener == nil else { return }
        myName = PetRun.defaults.string(forKey: "kingfisher.lan.name") ?? Lan.randomCodename()
        PetRun.defaults.set(myName, forKey: "kingfisher.lan.name")
        do {
            let l = try NWListener(using: .tcp, on: .any)
            l.service = NWListener.Service(name: myName, type: Lan.serviceType)
            l.newConnectionHandler = { [weak self, weak l] c in
                guard let self, let l, self.listener === l else { c.cancel(); return }
                self.connect(c, peerName: nil)
            }
            l.serviceRegistrationUpdateHandler = { [weak self, weak l] _ in
                guard let self, let l, self.listener === l else { return }
                self.browse()
            }
            l.stateUpdateHandler = { [weak self, weak l] state in
                guard let self, let l, self.listener === l else { return }
                switch state {
                case .ready: kfLog("lan: listener ready")
                case .waiting(let error): kfLog("lan: listener waiting \(error)")
                case .failed(let error): kfLog("lan: listener failed \(error)")
                default: break
                }
            }
            listener = l
            l.start(queue: .main)
            // Browsing can work even when the local registration is delayed.
            browse()
            heartbeatTimer?.invalidate()
            let t = Timer(timeInterval: Lan.heartbeat, repeats: true) { [weak self] _ in
                self?.heartbeat()
            }
            RunLoop.main.add(t, forMode: .common)
            heartbeatTimer = t
        } catch {
            kfLog("lan: 监听失败 \(error)")
        }
    }

    private func stop() {
        browser?.cancel(); browser = nil
        listener?.cancel(); listener = nil
        heartbeatTimer?.invalidate(); heartbeatTimer = nil
        let had = !peers.isEmpty
        // 先广播 BYE 再断(对端立即感知,不再干等 10s 无包超时;与 Win v1.7.18 同款)
        for (_, p) in peers {
            send(p.conn, obj: ["t": "BYE", "v": Lan.protoVersion, "name": myName])
            p.conn.cancel()
        }
        for pending in waiting.values { pending.conn.cancel() }
        waiting.removeAll()
        backupSince.removeAll()
        peers.removeAll(); connNames.removeAll(); lineBuf.removeAll()
        if had { onEvent?(.peersChanged) }
        kfLog("lan: 已关闭")
    }

    // Network.framework handles I/O. Serialize its small state callbacks on
    // main with the menus, settings and timers, and ignore retired connections.
    private func browse() {
        guard isEnabled, browser == nil else { return }
        let params = NWParameters()
        params.includePeerToPeer = false
        let b = NWBrowser(for: .bonjour(type: Lan.serviceType, domain: nil), using: params)
        b.browseResultsChangedHandler = { [weak self, weak b] results, _ in
            guard let self, let b, self.browser === b else { return }
            self.discover(results)
        }
        b.stateUpdateHandler = { [weak self, weak b] state in
            guard let self, let b, self.browser === b else { return }
            switch state {
            case .ready: kfLog("lan: discovery ready")
            case .waiting(let e): kfLog("lan: discovery waiting \(e)")
            case .failed(let e): kfLog("lan: discovery failed \(e)")
            default: break
            }
        }
        browser = b
        b.start(queue: .main)
    }

    private func discover(_ results: Set<NWBrowser.Result>) {
        let now = CACurrentMediaTime()
        var nearby = Set<String>()
        for result in results {
            guard case let .service(name, _, _, _) = result.endpoint, name != myName,
                  !name.isEmpty, name.utf8.count <= 64, peers[name] == nil else { continue }
            nearby.insert(name)
            guard !waiting.values.contains(where: { $0.name == name }) else { continue }
            // Prefer just one initiator. Some networks only deliver one side's
            // advertisement. Let the other end dial after a grace period.
            if name < myName {
                if backupSince[name] == nil { backupSince[name] = now }
                if now - (backupSince[name] ?? now) < 2.5 { continue }
            }
            connect(NWConnection(to: result.endpoint, using: .tcp), peerName: name)
        }
        backupSince = backupSince.filter { nearby.contains($0.key) }
    }

    private func connect(_ c: NWConnection, peerName: String?) {
        let id = ObjectIdentifier(c)
        waiting[id] = (c, peerName, CACurrentMediaTime())
        c.stateUpdateHandler = { [weak self, weak c] state in
            guard let self, let c else { return }
            switch state {
            case .ready:
                if peerName != nil, self.waiting[id] != nil { self.sayHello(c) }
            case .failed(let e): kfLog("lan: connection failed \(e)"); self.disconnect(c)
            case .cancelled: self.disconnect(c)
            default: break
            }
        }
        c.start(queue: .main)
        receiveLoop(c)
    }

    private func sayHello(_ c: NWConnection) {
        send(c, obj: ["t": "HELLO", "v": Lan.protoVersion, "name": myName,
                      "mid": myMid, "theme": SpriteLibrary.defaultTheme])
    }

    private func disconnect(_ c: NWConnection) {
        let id = ObjectIdentifier(c)
        waiting[id] = nil
        lineBuf[id] = nil
        if let name = connNames[id], peers[name]?.conn === c {
            drop(name)
        } else { c.cancel() }
    }

    // MARK: - 收发

    private func send(_ c: NWConnection, obj: [String: Any]) {
        var o = obj
        o["token"] = myToken   // 身份令牌:接收端比对(冒名代号即丢)
        guard let d = Lan.encode(o) else { return }
        c.send(content: d, completion: .contentProcessed { _ in })
    }

    private func receiveLoop(_ c: NWConnection) {
        c.receive(minimumIncompleteLength: 1, maximumLength: Lan.maxLine) { [weak self, weak c] data, _, eof, err in
            guard let self, let c, self.isEnabled else { return }
            let id = ObjectIdentifier(c)
            guard self.waiting[id] != nil || self.connNames[id] != nil else { return }
            if let bytes = data {
                guard let lines = Lan.lines(bytes, partial: &self.lineBuf[id, default: Data()]) else {
                    self.disconnect(c)
                    return
                }
                for line in lines {
                    if let message = Lan.decode(line) { self.handle(message, conn: c) }
                    if self.waiting[id] == nil && self.connNames[id] == nil { return }
                }
            }
            if eof || err != nil { self.disconnect(c) }
            else { self.receiveLoop(c) }
        }
    }

    private func handle(_ m: (type: String, v: Int, name: String, mid: String, token: String, theme: String), conn c: NWConnection) {
        let key = ObjectIdentifier(c)
        if m.type == "HELLO" {
            // Promote both connection directions only after HELLO. An outgoing
            // TCP connection alone must never make a bird appear online.
            guard let pending = waiting[key] else { return }
            let n = m.name
            guard !n.isEmpty, n != myName, m.mid.isEmpty || m.mid != myMid,
                  pending.name == nil || pending.name == n, peers[n] == nil,
                  tokenMatches(n, m.token) else {
                disconnect(c)
                return
            }
            waiting[key] = nil
            peers[n] = Peer(conn: c, lastRecv: CACurrentMediaTime())
            connNames[key] = n
            if pending.name == nil { sayHello(c) }
            if allowed.contains(n) { notifyPair(n, paired: true) }
            else if denied.contains(n) { notifyPair(n, paired: false) }
            onEvent?(.peersChanged)
            kfLog("lan: 邻居上线 \(n)")
            return
        }
        guard let n = connNames[key], peers[n]?.conn === c else { return }
        peers[n]?.lastRecv = CACurrentMediaTime()
        switch m.type {
        case "PING": send(c, obj: ["t": "PONG", "v": Lan.protoVersion, "name": myName])
        case "PONG": break
        case "PAIR", "UNPAIR":
            // 令牌 first-wins 落账;已存不同令牌=疑似假冒抢注,整条丢弃
            if !rememberToken(n, m.token) {
                kfLog("lan: \(m.type) 令牌不符(\(n)),疑似假冒,已丢弃")
                return
            }
            let on = m.type == "PAIR"
            let cur = inbound
            let next = on ? (cur.contains(n) ? cur : cur + [n]) : cur.filter { $0 != n }
            PetRun.defaults.set(next, forKey: Self.kInbound)
            onEvent?(.peersChanged)   // 菜单/设置窗刷新(对方刚允许了我=单向变双向)
        
        case "PEEP":
            guard !denied.contains(n) else { send(c, obj: ["t": "BUSY", "v": Lan.protoVersion, "name": myName]); return }
            guard tokenMatches(n, m.token) else {
                kfLog("lan: PEEP 令牌不符(\(n)),疑似假冒,已丢弃"); return
            }
            // 对唱应答冷却(每邻居 10s:恶意刷叫防线的轻量修法)
            let now = CACurrentMediaTime()
            if !LanBirds.answerCdOk(last: peepAnswerAt[n], now: now) { return }
            peepAnswerAt[n] = now
            onEvent?(.peepReceived(n))
        case "VISIT":
            guard tokenMatches(n, m.token) else {
                kfLog("lan: VISIT 令牌不符(\(n)),疑似假冒,已丢弃"); return
            }
            // 冷却只由发送端守(每对一个钟,发送方记);接收端曾双重拦截=串门"没鸟飞过来"的一半真相
            guard allowed.contains(n) else {
                send(c, obj: ["t": "BUSY", "v": Lan.protoVersion, "name": myName]); return
            }
            onEvent?(.visitRequest(n, peers[n]?.theme ?? ""))
        case "FISH":
            guard tokenMatches(n, m.token) else {
                kfLog("lan: FISH 令牌不符(\(n)),疑似假冒,已丢弃"); return
            }
            guard allowed.contains(n) else { send(c, obj: ["t": "BUSY", "v": Lan.protoVersion, "name": myName]); return }
            onEvent?(.fishReceived(n))
        case "BYE":
            guard tokenMatches(n, m.token) else {
                kfLog("lan: BYE 令牌不符(\(n)),疑似假冒,已丢弃"); return
            }
            drop(n)
        default: break
        }
    }

    private func heartbeat() {
        let now = CACurrentMediaTime()
        // 先收集后删除(R9 修复:遍历字典期间 drop 原地 removeValue 是未定义行为)
        let timedOut = peers.filter { now - $0.value.lastRecv > Lan.peerTimeout }.map(\.key)
        for n in timedOut { drop(n) }
        let expired = waiting.values.filter { now - $0.since > Lan.peerTimeout }
        for pending in expired { disconnect(pending.conn) }
        // Bonjour does not always publish a change after a transient TCP loss.
        if let browser { discover(browser.browseResults) }
        for (_, p) in peers {
            send(p.conn, obj: ["t": "PING", "v": Lan.protoVersion, "name": myName])
        }
    }

    private func drop(_ name: String) {
        guard let p = peers.removeValue(forKey: name) else { return }
        let key = ObjectIdentifier(p.conn)
        connNames[key] = nil
        lineBuf[key] = nil
        p.conn.cancel()
        kfLog("lan: 邻居离线 \(name)")
        onEvent?(.peersChanged)   // 调用方已在主线程(R8 收敛后)
    }

    // MARK: - 主动动作(App/Behavior 调)

    func sendPeep() {
        for (n, p) in peers where allowed.contains(n) {
            send(p.conn, obj: ["t": "PEEP", "v": Lan.protoVersion, "name": myName])
        }
    }
    /// 请求去对方屏幕串门(双向配对才放行;to=指定目标(子菜单),nil=第一个双向在线;
    /// 返回 nil=已发出,否则=失败原因码)
    func requestVisit(to want: String? = nil) -> String? {
        let dualOnline = onlineNames.filter { isDualPaired($0) }
        let target = Lan.target(want, online: dualOnline)
        guard let target else {
            if let want, !onlineNames.contains(want) { return "visitNoPeer" }
            return onlineNames.contains(where: allowed.contains) ? "visitNeedDual" : "visitNoPeer"
        }
        guard visitCooldownPassed(target) else { return "visitCooldown" }
        guard let p = peers[target] else { return "visitNoPeer" }
        markVisit(target)
        send(p.conn, obj: ["t": "VISIT", "v": Lan.protoVersion, "name": myName])
        return nil
    }
    /// 给邻居送鱼(双向配对才放行;to=指定目标)
    func sendFish(to want: String? = nil) -> String? {
        let dualOnline = onlineNames.filter { isDualPaired($0) }
        let target = Lan.target(want, online: dualOnline)
        guard let target, let p = peers[target] else { return "fishNoPeer" }
        send(p.conn, obj: ["t": "FISH", "v": Lan.protoVersion, "name": myName])
        return nil
    }
}
