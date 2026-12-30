import AppKit
import QuartzCore

/// 隔离的应用内验收。走真实菜单命令、时钟、窗口和图层；天气和邻居只注入已解析的事件。
final class SceneAudit {
    private let name: String
    private let bird: Behavior
    private let view: PetView
    private let done: (Bool, String) -> Void
    private var events = [String]()
    private var errors = [String]()
    private var photos = [String]()
    private var steps = [(time: Double, action: () -> Void)]()
    private var visitor: NSWindow? { VisitorService.shared.sceneWindow }
    private var effects: [NSWindow] { Effect.active.map(\.window) }
    private var pond: NSWindow? { effects.first { $0.frame.size == CGSize(width: 184, height: 124) } }
    private var waterLayer: CALayer? {
        pond?.contentView?.layer?.sublayers?.first?.sublayers?.first { $0.name == "water" }
    }
    private var minnow: CALayer? { waterLayer?.sublayers?.first { $0.name == "minnow" } }

    private init(_ name: String, _ bird: Behavior, _ view: PetView, _ done: @escaping (Bool, String) -> Void) {
        self.name = name
        self.bird = bird
        self.view = view
        self.done = done
    }

    static func start(_ name: String, behavior: Behavior, view: PetView, done: @escaping (Bool, String) -> Void) {
        guard PetRun.isIsolated else { done(false, "isolation required"); return }
        let run = SceneAudit(name, behavior, view, done)
        behavior.sceneObserver = { [weak run] c in run?.events.append(c.trace) }
        switch name {
        case "scene_fish": run.fish()
        case "scene_weather": run.weather()
        case "scene_guests": run.guests()
        default: done(false, "unknown scene"); return
        }
        run.scheduleNext(after: 0)
    }

    private func at(_ delay: Double, _ step: @escaping () -> Void) {
        steps.append((delay, step))
    }

    // 长时间 asyncAfter 的合并唤醒可能让“开始唱”和“采样”落在同一帧。
    // 每一步实际执行后再计下一段，使用与动画相同的主线程 common 模式。
    private func scheduleNext(after previous: Double) {
        guard !steps.isEmpty else { return }
        let step = steps.removeFirst()
        let timer = Timer(timeInterval: step.time - previous, repeats: false) { [self] _ in
            step.action()
            scheduleNext(after: step.time)
        }
        timer.tolerance = 0.003
        RunLoop.main.add(timer, forMode: .common)
    }

    private func check(_ ok: Bool, _ label: String) {
        if !ok { errors.append(label); kfLog("SCENE \(name) missing \(label)") }
    }

    private func ordered(_ expected: String...) {
        var pending = events[...]
        for prefix in expected {
            guard let i = pending.firstIndex(where: { $0.hasPrefix(prefix) }) else {
                check(false, "expected \(prefix)"); break
            }
            pending = pending[pending.index(after: i)...]
        }
        events.removeAll()
    }

    private func finish() {
        bird.sceneObserver = nil
        done(errors.isEmpty, "png=\(photos.joined(separator: ",")) errors=\(errors)")
    }

    /// 仅合成自身窗口。鸟用 AppKit 保留 flipped 坐标，粒子取 CA 正在展示的帧。
    private func photo(_ label: String, state: String? = nil) {
        if let state {
            check(view.state == state && view.lastName.hasPrefix(state + "_"), "frame \(label) \(view.lastName)")
        }
        guard let host = view.window, host.isVisible,
              let sprite = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
            check(false, "host \(label)"); return
        }
        view.cacheDisplay(in: view.bounds, to: sprite)
        guard let hostImage = sprite.cgImage else { check(false, "image \(label)"); return }
        let overlays = (effects + [visitor, Effects.sceneZzzWindow].compactMap { $0 }).filter(\.isVisible)
        let box = overlays.reduce(host.frame) { $0.union($1.frame) }.insetBy(dx: -8, dy: -8).integral
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(box.width),
                     pixelsHigh: Int(box.height), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                     isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
              let context = NSGraphicsContext(bitmapImageRep: rep) else { check(false, label); return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        let cg = context.cgContext
        cg.translateBy(x: -box.minX, y: -box.minY)
        NSColor(calibratedRed: 0.95, green: 0.96, blue: 0.90, alpha: 1).setFill()
        box.fill()
        for window in (overlays + [host]).sorted(by: { $0.level.rawValue < $1.level.rawValue }) {
            if window === host {
                // NSBitmapImageRep.draw(in:) 会复制透明区域，抹去下方背景和粒子。
                cg.saveGState()
                cg.setBlendMode(.normal)
                cg.draw(hostImage, in: host.frame)
                cg.restoreGState()
            } else if let layer = window.contentView?.layer {
                cg.saveGState()
                cg.translateBy(x: window.frame.minX, y: window.frame.minY)
                (layer.presentation() ?? layer).render(in: cg)
                cg.restoreGState()
            }
        }
        NSGraphicsContext.restoreGraphicsState()
        let x = Int((host.frame.minX - box.minX).rounded())
        let y = Int((box.maxY - host.frame.maxY).rounded())
        kfLog("SCENE PHOTO \(label) frame=\(view.lastName) origin=\(x),\(y) right=\(view.facingRight)")
        check((rep.colorAt(x: x + 2, y: y + 2)?.alphaComponent ?? 0) > 0.99, "opaque \(label)")
        do {
            guard let png = rep.representation(using: .png, properties: [:]) else { check(false, label); return }
            try png.write(to: PetRun.debugDirectory.appendingPathComponent("\(name)-\(label).png"), options: .atomic)
            photos.append(label)
        } catch { check(false, "\(label) \(error)") }
    }

    private func sampleContact() {
        guard let host = view.window, let screen = host.screen, let pond, let water = waterLayer, let minnow else {
            check(false, "missing contact layers"); return
        }
        let ground = screen.visibleFrame.minY
        let edge = water.frame.offsetBy(dx: pond.frame.minX, dy: pond.frame.minY)
        let position = (minnow.presentation() ?? minnow).position
        let fish = CGPoint(x: edge.minX + position.x, y: edge.minY + position.y)
        let beak = CGPoint(x: host.frame.minX + (view.facingRight ? 120 : 40), y: host.frame.maxY - 122)
        check(pond.level.rawValue < host.level.rawValue && water.mask != nil, "visible beak and clipped fish")
        check(abs(edge.minY - ground - 4) <= 1 && abs(edge.maxY - ground - 30) <= 1 &&
              edge.width == 156, "shallow pond")
        check(view.lastName == "dive_8" && hypot(beak.x - fish.x, beak.y - fish.y) <= 2 &&
              abs(beak.y - ground - 19) <= 1, "bill at fish")
        kfLog("SCENE WATER ground=\(ground) edge=\(edge) fish=\(fish) beak=\(beak)")
        photo("contact", state: "dive")
    }

    private func fish() {
        var first: NSWindow?
        var initial = 0
        at(2) { [self] in
            initial = Growth.shared.intimacy
            bird.startFish()
        }
        at(3.38) { [self] in
            first = pond
            check(pond?.isVisible == true && pond?.ignoresMouseEvents == true &&
                  minnow?.animation(forKey: "swim") != nil, "swimming")
            photo("hover", state: "hover")
        }
        at(3.98) { [self] in
            photo("dive", state: "dive")
            // 用真实落点决定采样时机，不能把飞到一半的俯冲帧误当成触水。
            let timer = Timer(timeInterval: 1.0/120, repeats: true) { [self] timer in
                if view.state != "dive" { timer.invalidate(); return }
                if bird.brain.isMoving { return }
                timer.invalidate()
                sampleContact()
            }
            RunLoop.main.add(timer, forMode: .common)
        }
        at(4.56) { [self] in
            let water = pond?.contentView?.layer?.sublayers?.first
            check(pond === first && water?.animation(forKey: "recede") != nil &&
                  minnow == nil && photos.contains("contact"), "single splash")
            photo("catch", state: "fly_fish")
        }
        at(5.9) { [self] in
            ordered("anim hover", "anim dive", "anim fly_fish", "fx splash", "anim eat", "growth ")
            check(pond == nil && first?.isVisible == false && Growth.shared.intimacy == initial + 1, "catch +1")
            photo("eat", state: "eat")
        }
        at(7) { [self] in bird.performScene(.sceneForage) }
        at(9) { [self] in photo("forage", state: "forage") }
        at(12) { [self] in bird.devTrigger("visit") }
        at(13.9) { [self] in photo("watch", state: "watch") }
        at(16) { [self] in
            ordered("anim forage", "anim fly", "anim watch", "anim happy")
            bird.startPeck()
        }
        at(16.72) { [self] in photo("peck", state: "peck") }
        at(19) { [self] in
            check((3...5).contains(events.filter { $0.hasPrefix("crack ") }.count), "peck cracks")
            bird.performScene(.scenePoop)
        }
        at(21) { [self] in
            ordered("anim peck", "crack ", "anim poop", "poop ")
            bird.startFish()
        }
        at(22.37) { [self] in
            check(pond?.isVisible == true, "repeat pond")
            bird.startSing()
            check(pond == nil, "cancel pond")
        }
        at(24.5) { [self] in ordered("anim hover", "anim sing", "fx notes"); finish() }
    }

    private func weather() {
        let wx = bird.injectSceneWeather
        at(2) { wx(.rainLight, []); wx(.rainHeavy, []); wx(.sunny, []) }
        at(2.35) { [self] in photo("dry", state: "shake") }
        at(4.35) { [self] in bird.performScene(.sceneSun) }
        at(5.25) { [self] in
            ordered("anim shake", "fx droplets", "anim happy", "anim sun", "fx sun")
            check(effects.contains { $0.isVisible && $0.frame.width == 120 }, "sun")
            photo("sun", state: "sun")
        }
        at(6) { [self] in bird.enterDnd(); check(effects.isEmpty, "dnd sun") }
        at(6.5) { [self] in bird.exitDnd() }
        at(7) { wx(.snowLight, []) }
        at(7.75) { [self] in wx(.snowHeavy, []); bird.weatherShiver() }
        at(8.55) { [self] in
            ordered("anim watch", "fx mood snowflake", "fx snow", "anim shiver")
            particles(24)
            photo("snow", state: "shiver")
        }
        at(10) { [self] in wx(.cold, []); bird.weatherShiver() }
        at(11) { [self] in
            check(!events.contains("fx snow") && !effects.contains { $0.frame.width == 460 }, "dry cold")
            ordered("fx mood snowflake", "anim shiver")
            photo("cold", state: "shiver")
        }
        at(12) { wx(.fog, []); wx(.wind, []); wx(.hot, []); wx(.overcast, []); wx(.thunder, []) }
        at(15) { [self] in
            ordered("query perch", "fx rain", "anim hide")
            particles(27)
            photo("storm", state: "hide")
            // 从躲雨切到抖水，再用预警打断。持续躲雨时不会重复发送同名动画命令。
            bird.performScene(.sceneShake)
            check(!effects.contains { $0.frame.width == 420 }, "storm interrupted")
        }
        at(16) { wx(.thunder, [17]); wx(.thunder, [17]) }
        at(19) { [self] in
            check(events.filter { $0.hasPrefix("query perch") }.count == 1, "alert once")
            particles(27)
            photo("alert", state: "hide")
            wx(.overcast, [])
            check(!effects.contains { $0.frame.width == 420 }, "rain stopped")
        }
        at(21.5) { [self] in
            ordered("anim shake", "fx droplets", "query perch", "fx rain", "anim hide",
                    "anim shake", "fx droplets", "anim happy")
            bird.performScene(.sceneSleep)
        }
        at(23.65) { [self] in
            check(Effects.sceneZzzWindow?.isVisible == true, "sleep mark")
            photo("nap", state: "sleep")
            bird.startSing()
            check(Effects.sceneZzzWindow?.isVisible == false, "awake")
        }
        at(24.1) { [self] in
            ordered("anim sleep", "fx zzz ", "fx zzzClear", "anim sing", "fx notes")
            photo("song", state: "sing")
            bird.enterDnd()
            check(effects.isEmpty, "dnd notes")
            bird.exitDnd()
        }
        at(25) { [self] in bird.performScene(.scenePuff) }
        at(25.55) { [self] in photo("puff", state: "puff") }
        at(27) { [self] in check(events.contains { $0.hasPrefix("fx mood anger") }, "anger"); finish() }
    }

    private func particles(_ count: Int) {
        check(effects.contains { w in
            guard w.isVisible, w.ignoresMouseEvents, let layers = w.contentView?.layer?.sublayers,
                  layers.count == count else { return false }
            return layers.allSatisfy { $0.contents != nil && $0.animation(forKey: "fall") != nil }
        }, "particles \(count)")
    }

    private func guest(_ label: String, width: CGFloat, tag: String? = nil) {
        let layers = visitor?.contentView?.layer?.sublayers ?? []
        let text = layers.compactMap { $0 as? CATextLayer }.first?.string as? String
        if label == "egg" {
            check((visitor?.level.rawValue ?? 0) > (view.window?.level.rawValue ?? 0), "egg in front")
        } else {
            check(visitor?.level == .floating, "\(label) layer reset")
        }
        check(visitor?.isVisible == true && visitor?.ignoresMouseEvents == true &&
              visitor?.frame.width == width && layers.first?.contents != nil && text == tag, label)
        photo(label)
    }

    private func guests() {
        var initial = 0
        var hatch = 0
        var parked: CGRect?
        at(2) { [self] in bird.lanVisit(from: "Fei-QA", theme: "fluff") }
        at(5.7) { [self] in
            guest("duet", width: 160, tag: "Fei-QA")
            if let visitor, let host = view.window {
                check(abs(visitor.frame.midX - host.frame.midX) < 190, "guest stayed beside host")
            }
            check(events.filter { $0 == "visitor landed" }.count == 1, "single landing")
            ordered("toast visit Fei-QA", "visitor", "visitor landed", "anim sing", "fx notes", "sound")
            check(GrowthAlbum.date("visit") != nil, "guest in album")
        }
        at(10.7) { [self] in
            check(visitor?.isVisible == false, "visitor left")
            check(!events.contains("visitor landed"), "no duplicate late landing")
            initial = Growth.shared.intimacy
            bird.lanFishGift(from: "Fei-QA")
        }
        at(11.45) { [self] in
            check(Growth.shared.intimacy == initial + 2, "gift +2")
            photo("gift", state: "eat")
        }
        at(14) { [self] in
            ordered("toast fish Fei-QA", "growth ", "anim eat", "anim happy")
            hatch = Growth.shared.hatchCount
            bird.devTrigger("hatch")
        }
        at(16.4) { [self] in guest("egg", width: 70) }
        at(19.25) { [self] in
            guest("chick", width: 96)
            ordered("growth 40/100", "anim poop", "visitor", "anim watch", "visitor", "anim happy")
            check(Growth.shared.hatchCount == hatch + 1, "hatch count")
        }
        at(24.5) { [self] in
            check(visitor?.isVisible == false, "chick left")
            // 直接顶掉正在播放的摆蛋，覆盖未经过 hide 的池化窗复用。
            if let host = view.window {
                VisitorService.shared.eggWobble(at: CGPoint(x: host.frame.midX, y: host.frame.midY), on: host.screen)
                check((visitor?.level.rawValue ?? 0) > host.level.rawValue, "second egg in front")
            } else { check(false, "missing host") }
            bird.performScene(.sceneVisitor)
            check(visitor?.level == .floating, "interrupted egg layer reset")
        }
        at(25) { Settings.shared.speed = 1.5 }
        // 0.5 秒后加速，2.45 秒时应已停稳。若沿用固定速度，此时仍在飞入。
        at(26.95) { [self] in parked = visitor?.frame }
        at(27.25) { [self] in
            check(parked != nil && visitor?.frame == parked, "visitor speed change")
            guest("pass", width: 160)
            Settings.shared.speed = 1
            bird.enterDnd()
            check(visitor?.isVisible == false && effects.isEmpty, "dnd guest")
            bird.exitDnd()
        }
        at(28) { [self] in
            events.removeAll()
            bird.devTrigger("hatch")
        }
        at(29.7) { [self] in
            check(visitor?.isVisible == true && visitor?.frame.width == 70, "egg before interruption")
            bird.startSing()
            ordered("anim poop", "visitor", "anim watch", "anim sing")
            check(visitor?.isVisible == false && visitor?.level == .floating, "egg cleared immediately")
        }
        at(32.4) { [self] in
            check(visitor?.isVisible == false && !events.contains("visitor"), "cancelled egg has no chick")
            finish()
        }
    }
}
