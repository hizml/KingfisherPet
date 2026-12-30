import Foundation
import ServiceManagement
import KingfisherPetCore

/// 零依赖测试 runner(CLT 无 XCTest/swift-testing):swift run kf-tests
/// 断言失败打印定位并 exit 1;全过 exit 0。CI 与本地通用。
// swiftlint:disable:next force_unwrapping
var failures = 0
var passed = 0

func expect(_ name: String, _ cond: Bool, _ detail: @autoclosure () -> String = "") {
    if cond {
        passed += 1
        print("  ✔ \(name)")
    } else {
        failures += 1
        print("  ✘ \(name)  \(detail())")
    }
}

@main
enum TestMain {
    static func main() {
        guard PetRun.isIsolated else { fatalError("测试需要独立的偏好域，请设置 KF_ISOLATED=1") }
        defer { PetRun.clearIsolatedDefaults() }
        print("== kf-tests 核心纯逻辑(正常流正确、边界态也要正确)==")

        for style in VisitorDuet.Style.allCases {
            var duet = VisitorDuet(style: style)
            var beats: [Int] = []
            var bounded = true
            for i in 0..<220 {
                let t = Double(i) / 100
                let p = duet.pose(at: t)
                bounded = bounded && abs(p.tilt) <= 0.15 && (0...9).contains(p.lift) && p.phase >= 0
                if duet.shouldAnswer(at: t, singing: p.sequence == "visitor_sing", visible: true) {
                    beats.append(i)
                }
            }
            expect("访客 \(style) 只在首句应答一次", beats == [style == .hop ? 44 : 30])
            let end = duet.pose(at: 2.19)
            expect("访客 \(style) 收回姿态再起飞", bounded && end.tilt == 0 && end.lift == 0)
        }
        var stalledGuest = VisitorDuet(style: .echo)
        expect("未显示、首帧和晚到的访客均不抢答",
               !stalledGuest.shouldAnswer(at: 0.35, singing: true, visible: false)
               && !stalledGuest.shouldAnswer(at: 0.42, singing: true, visible: true)
               && !stalledGuest.shouldAnswer(at: 1.65, singing: true, visible: true))

        let contrastIssues = RiverContrast.check()
        expect("浅色与深色外观的菜单、悬停、按下及禁用文字对比度", contrastIssues.isEmpty,
               contrastIssues.joined(separator: ", "))

        // MARK: - 版本比较(UpdateService.isNewer)
        print("[版本比较]")
        expect("新版提示 v1.4.64 > 1.4.63", UpdateService.isNewer("v1.4.64", than: "1.4.63"))
        expect("大版本 v1.5.0 > 1.4.99", UpdateService.isNewer("v1.5.0", than: "1.4.99"))
        expect("同版本不提示", !UpdateService.isNewer("v1.4.63", than: "1.4.63"))
        // 测试机 实锤场景:本地装未发布的 1.4.63,线上 latest 是 v1.4.59 → 不得误报
        expect("本地比线上新不误报(实锤场景 v1.4.59 vs 1.4.63)",
               !UpdateService.isNewer("v1.4.59", than: "1.4.63"))
        expect("明显旧版不提示", !UpdateService.isNewer("v1.4.0", than: "1.4.63"))
        expect("逐段数值:10 > 9(字典序会判反)", UpdateService.isNewer("v1.4.10", than: "1.4.9"))
        expect("段数不齐 v2.0 > 1.9.9", UpdateService.isNewer("v2.0", than: "1.9.9"))
        expect("畸形 tag 保守不更新", !UpdateService.isNewer("garbage", than: "1.4.63"))
        expect("空串保守不更新", !UpdateService.isNewer("", than: "1.4.63"))

        print("[更新下载离线回归]")
        do {
            let packageBytes = Data(repeating: 7, count: 1_000_001)
            typealias Reply = (Data?, Int?)
            func verify(_ label: String, _ replies: [Reply], _ expected: UpdateDownload,
                        cancelAt: String = "", waits: Int = 0) {
                let attempt = UpdateAttempt()
                var tries = 0, pauses = 0
                if cancelAt == "start" { attempt.cancel() }
                let result = UpdateDownload.fetch(cancelled: { attempt.cancelled }, pause: {
                    pauses += 1
                    if cancelAt == "pause" { attempt.cancel() }
                }, request: {
                    tries += 1
                    if cancelAt == "request" { attempt.cancel() }
                    return tries <= replies.count ? replies[tries - 1] : (nil, nil)
                })
                expect(label, tries == replies.count && pauses == waits && result == expected,
                       "请求 \(tries) 次，等待 \(pauses) 次")
            }
            let ok: Reply = (packageBytes, 200)
            verify("首次下载完成直接交给后续校验", [ok], .downloaded(packageBytes))
            verify("网络中断后重试一次", [(nil, nil), ok], .downloaded(packageBytes), waits: 1)
            verify("下载数据不完整时重新取包", [(Data([1]), 200), ok], .downloaded(packageBytes), waits: 1)
            verify("连续两次 HTTP 错误只报告最后一次", [(nil, 502), (nil, 503)], .failed(503), waits: 1)
            verify("两次均离线停止重试", [(nil, nil), (nil, nil)], .failed(nil), waits: 1)
            verify("开始前关闭不发请求", [], .cancelled, cancelAt: "start")
            verify("关闭后丢弃晚到的下载数据", [ok], .cancelled, cancelAt: "request")
            verify("等待重试时关闭不再下载", [(nil, 503)], .cancelled, cancelAt: "pause", waits: 1)
        }
        print("[更新取消与开机登录]")
        do {
            let cancelled = UpdateAttempt()
            var stops = 0
            expect("首次下载可绑定取消", cancelled.attach { stops += 1 })
            expect("关闭下载窗口只取消一次", cancelled.cancel() && !cancelled.cancel() && stops == 1)
            expect("取消后不能进入替换阶段", !cancelled.beginReplacement())
            let early = UpdateAttempt()
            early.cancel()
            expect("在网络任务创建前取消也有效", !early.attach { stops += 1 })
            let retry = UpdateAttempt()
            expect("上次取消不影响重试", !retry.cancelled && retry.beginReplacement())
            expect("开始替换后不能重复替换或显示已取消", !retry.cancel() && !retry.beginReplacement())
            expect("只在全新用户第一次启动时默认登记",
                   firstLoginRegistration(initialized: false, saved: nil, status: .notRegistered))
            expect("已初始化或旧偏好存在时不重复登记",
                   !firstLoginRegistration(initialized: true, saved: nil, status: .notRegistered) &&
                   !firstLoginRegistration(initialized: false, saved: false, status: .notRegistered) &&
                   !firstLoginRegistration(initialized: true, saved: true, status: .notRegistered))
            expect("系统已启用或等待审批时不发起登记",
                   !firstLoginRegistration(initialized: false, saved: nil, status: .enabled) &&
                   !firstLoginRegistration(initialized: false, saved: nil, status: .requiresApproval))
            expect("副屏 AX 矩形转到左上原点", screenInAXCoordinates(
                CGRect(x:1440,y:0,width:1280,height:720),primaryTop:900) == CGRect(x:1440,y:180,width:1280,height:720))
            expect("主屏上方的副屏 AX 坐标为负", screenInAXCoordinates(
                CGRect(x:0,y:900,width:1280,height:720),primaryTop:900).minY == -720)
        }

        print("[全屏勿扰与预览隔离]")
        do {
            let active = ["KF_ISOLATED":"1", "KF_PREVIEW_SERVICES":"1", "KF_AUDIO":"1"]
            expect("正式版启用系统检测", PetRun.servicesAllowed([:], process:"KingfisherPet"))
            expect("手工有声预览可启用全屏和系统播放检测",
                   PetRun.servicesAllowed(active, process:"KingfisherPet"))
            expect("普通隔离不查询前台",
                   !PetRun.servicesAllowed(["KF_ISOLATED":"1"], process:"KingfisherPet"))
            expect("自动化进程忽略预览服务开关",
                   !PetRun.servicesAllowed(active,process:"kf-tests") &&
                   !PetRun.servicesAllowed(active.merging(["KF_TEST":"audio"]) { _,v in v },process:"KingfisherPet"))
            let screen = CGRect(x: -1440, y: -200, width: 1440, height: 900)
            let work = screen.insetBy(dx: 0, dy: 24)
            func match(_ frames:[CGRect], displays:Int = 2, fullscreen:Bool = false,
                       hiddenMenu:Bool = false, autohide:Bool = false) -> Bool {
                FullscreenEvidence.matches(screen:screen, visible:autohide ? screen : work,
                    screens:displays, systemFullscreen:fullscreen, hidesMenu:hiddenMenu, windows:frames)
            }
            expect("单屏原生全屏即使只剩 33 点窗边也能命中",
                   match([CGRect(x: -1440,y: -200,width:1440,height:33)], displays:1, fullscreen:true))
            expect("多屏时只响应鸟所在屏的全屏",
                   !match([screen.offsetBy(dx:1440,dy:0)], fullscreen:true) && match([screen],fullscreen:true))
            expect("无边框覆盖整屏可进入勿扰", match([screen]))
            expect("普通最大化、跨屏大窗口、缺窗口均不误判",
                   !match([work]) && !match([screen.insetBy(dx:-200,dy:0)]) && !match([]))
            expect("自动隐藏 Dock 和菜单栏时不靠最大化几何猜测",
                   !match([screen],autohide:true) && match([screen],hiddenMenu:true,autohide:true))
        }

        // MARK: - Settings clamp(写入/读取/NaN)
        print("[Settings clamp]")
        Settings.shared.activity = 5
        expect("activity 上钳 5→1", Settings.shared.activity == 1.0)
        Settings.shared.activity = -3
        expect("activity 下钳 -3→0", Settings.shared.activity == 0.0)
        Settings.shared.speed = 99
        expect("speed 上钳 99→1.5", Settings.shared.speed == 1.5)
        Settings.shared.activity = .nan
        expect("activity NaN→默认0.5", Settings.shared.activity == 0.5)
        Settings.shared.speed = .infinity
        expect("speed Inf→默认1.0", Settings.shared.speed == 1.0)
        // 脏存储:getter 也必须钳(直接塞 UserDefaults 模拟脏 plist)
        PetRun.defaults.set(Double.nan, forKey: "kingfisher.settings.activity")
        expect("脏存储 NaN 读取钳制", Settings.shared.activity == 0.5)
        PetRun.defaults.set(42.0, forKey: "kingfisher.settings.speed")
        expect("脏存储越界读取钳制 42→1.5", Settings.shared.speed == 1.5)
        // 还原,别污染宿主机设置
        Settings.shared.activity = 0.5
        Settings.shared.speed = 1.0

        print("[二代主题与动画]")
        let themes = SpriteLibrary.themes
        expect("只保留小毛团",themes == ["fluff"] && Settings.shared.theme == "fluff")
        for key in ["kingfisher.settings.theme","kingfisher.settings.themeV2"] {
            PetRun.defaults.set("ink",forKey:key)
            expect("忽略旧主题 \(key)", Settings.shared.theme == "fluff")
            expect("原偏好键不被重写",PetRun.defaults.string(forKey:key)=="ink")
            PetRun.defaults.removeObject(forKey:key)
        }
        func cue(_ state:String, _ request:Bool, _ splash:Bool, _ manual:Bool, _ repeated:String? = nil) -> String? {
            SpriteLibrary.cueName(state:state,requested:request,splashed:splash,manualFlight:manual,repeatedCue:repeated)
        }
        expect("连续点唱仍是歌声", cue("",true,false,true,"sing") == "sing")
        expect("连续点击和喂食各有自己的声音", cue("",true,false,true,"happy") == "happy" &&
               cue("",true,false,true,"eat") == "eat")
        expect("未收到发声命令的重复请求不误响", cue("",false,false,true,"sing") == nil)
        expect("点击打招呼",cue("happy",true,false,false)=="happy")
        expect("点唱只发一声",cue("sing",true,false,false)=="sing")
        expect("吃鱼音效",cue("eat",true,false,false)=="eat")
        expect("翻车独立音轨",cue("miss",false,false,false)=="miss")
        expect("入水优先",cue("fly_fish",false,true,false)=="splash")
        expect("手动呼唤拍翅",cue("fly",false,false,true)=="fly")
        expect("自主飞行安静",cue("fly",false,false,false)==nil)
        expect("第一份快照不算媒体推进",!SpriteLibrary.mediaAdvanced(nil,12,changedTitle:true))
        expect("冻结播放不压制",!SpriteLibrary.mediaAdvanced(4,4.001,changedTitle:false))
        expect("播放中压制", SpriteLibrary.mediaAdvanced(4,4.11,changedTitle:false))
        for lang in ["en", "zh"] {
            PetRun.defaults.set(lang, forKey: "kingfisher.language")
            expect("小毛团本地化 \(lang)", themes.allSatisfy { Language.t("theme." + $0) != "theme." + $0 })
            expect("菜单与小毛团文案 \(lang)", Language.t("menu.miss") == (lang == "zh" ? "捕鱼翻车" : "Fishing mishap")
                   && Language.t("theme.fluff") == (lang == "zh" ? "小毛团" : "Fluff"))
        }
        PetRun.defaults.removeObject(forKey: "kingfisher.language")
        let index = SpriteLibrary.frameIndex
        expect("翻车播完保持尾帧", index("miss", 6.6, 15, 99) == 98 && index("miss", 8, 15, 99) == 98)
        for action in ["eat","forage","shake","puff","egg","miss","dive","fly_fish"] {
            expect("\(action) 在不同帧数下都能停在最后一帧", [1,8,17,31].allSatisfy { count in
                index(action, 0, 12, count) == 0 &&
                index(action, Double(count)/12, 12, count) == count - 1 &&
                index(action, 100, 12, count) == count - 1
            })
            expect("\(action) 重复进入从头开始", SpriteLibrary.restartsAnimation(from:action,to:action))
        }
        expect("正常循环不会被重复指令打断", !SpriteLibrary.restartsAnimation(from:"fly",to:"fly") &&
               !SpriteLibrary.restartsAnimation(from:"idle",to:"idle") &&
               SpriteLibrary.restartsAnimation(from:"fly_fish",to:"idle"))
        expect("日常动作仍循环", index("idle", 1, 4, 4) == 0 && index("walk", 0.625, 8, 4) == 1)
        for (name, count, lead) in [("fly",14,4), ("idle",31,3), ("sleep",13,3)] {
            expect("\(name) 过渡姿势只在开头播放一次",
                   index(name, 0, 8, count) == 0 &&
                   index(name, Double(count)/8, 8, count) == lead &&
                   index(name, Double(2*count-lead)/8, 8, count) == lead)
        }
        expect("异常时间与空序列有兜底", index("miss", .nan, 15, 99) == 0 && index("idle", 1, 4, 0) == 0)

        let pixel = SpriteLibrary.pixelIndex
        expect("左右镜像命中同一羽毛", pixel(0, 0, 8, 8, false) == 0 && pixel(0.999, 0, 8, 8, true) == 0)
        expect("命中贴图末行", pixel(0, 0.999, 8, 8, true) == 63)
        expect("窗口右下边界和无效坐标点透", pixel(1, 0, 8, 8, false) == nil && pixel(0, 1, 8, 8, true) == nil && pixel(.nan, 0, 8, 8, false) == nil)

        // MARK: - Language 回退
        print("[Language 回退]")
        expect("未知键回退键名本身", Language.t("no.such.key") == "no.such.key")
        expect("已知键命中", Language.t("menu.settings").contains("设置") || Language.t("menu.settings").contains("Settings"))

        // MARK: - 放音勿扰探针判定 v4.1(rate + 双路活性)
        print("[探针判定 v4.1]")
        let sw = SpriteLibrary.shouldSwallowChirp
        expect("在播且时间戳新鲜 → 吞", sw(1, 5, false))
        expect("倍速在播(rate=2)且新鲜 → 吞", sw(2, 10, false))
        expect("暂停(rate=0)→ 照叫", !sw(0, 5, true))
        expect("无会话(age=nil)→ 照叫", !sw(1, nil, false))
        expect("时间戳恰好当前(age=0 合法新鲜)→ 吞", sw(1, 0, false))
        expect("僵尸会话(ts 过期且快照没动)→ 照叫(咪咕实锤)", !sw(1, 3600, false))
        expect("临界:恰好 180s → 吞(闭区间)", sw(1, 180, false))
        expect("负 age(时钟异常)→ 照叫", !sw(1, -3, false))
        expect("活性②路:ts 过期但跨探针快照变了 → 吞(慢刷新播放器)", sw(1, 600, true))
        expect("双路皆死且暂停 → 照叫", !sw(0, 9999, false))
        expect("无时间戳但快照在推进 → 吞(活性②路独立成立)", sw(1, nil, true))

        // MARK: - 昼夜节律(DayRhythm;Windows tests/dayrhythm.test.mjs 同一用例口径)
        print("[昼夜节律]")
        let day = DayRhythm.thinkBands(activity: 0.5, hour: 12)
        expect("白天基准 idleBand=11", day.idleBand == 11, "got \(day.idleBand)")
        expect("白天基准 walkEnd=21", day.walkEnd == 21, "got \(day.walkEnd)")
        expect("白天 k≈1.177(原归一公式不变)", abs(day.k - 73.0 / 62.0) < 1e-9, "got \(day.k)")
        expect("白天 sleep 兜底≈7.2(原公式原语义:带宽和 61,/62 余量进兜底)",
               abs(day.sleepShare - (100.0 - 21.0 - 61.0 * 73.0 / 62.0)) < 1e-9, "got \(day.sleepShare)")
        let deep = DayRhythm.thinkBands(activity: 0.5, hour: 3)
        expect("深夜 sing/fish/dart 带归零", deep.widths[1...3].allSatisfy { $0 == 0 })
        expect("深夜 k=白天×0.35", abs(deep.k - day.k * 0.35) < 1e-9)
        expect("深夜 sleep 份额>50(节律压过活跃度)", deep.sleepShare > 50, "got \(deep.sleepShare)")
        let dawn = DayRhythm.thinkBands(activity: 0.5, hour: 7)
        expect("清晨晨鸣 sing×1.5", abs(dawn.widths[2] - 7 * 1.5) < 1e-9)
        let dusk = DayRhythm.thinkBands(activity: 0.5, hour: 19)
        expect("黄昏 k=白天×0.85", abs(dusk.k - day.k * 0.85) < 1e-9)
        expect("黄昏晒夕阳 sun×1.3", abs(dusk.widths[5] - 7 * 1.3) < 1e-9)
        let night23 = DayRhythm.thinkBands(activity: 0.5, hour: 23)
        expect("夜 k=白天×0.5", abs(night23.k - day.k * 0.5) < 1e-9)
        // 边界小时落段(5 深夜/6、8 清晨/9、16 白天/17、21 黄昏/22、23 夜)
        expect("h5 落深夜", DayRhythm.factors(hour: 5).overall == 0.35)
        expect("h6 落清晨", DayRhythm.factors(hour: 6).sing == 1.5)
        expect("h8 落清晨", DayRhythm.factors(hour: 8).sing == 1.5)
        expect("h9 落白天", DayRhythm.factors(hour: 9) == DayRhythm.Factors.base)
        expect("h16 落白天", DayRhythm.factors(hour: 16) == DayRhythm.Factors.base)
        expect("h17 落黄昏", DayRhythm.factors(hour: 17).overall == 0.85)
        expect("h21 落黄昏", DayRhythm.factors(hour: 21).overall == 0.85)
        expect("h22 落夜", DayRhythm.factors(hour: 22).overall == 0.5)
        // 打盹时长随昼夜(此前全天 5–9,深夜秒醒后 idle 睁眼发呆像"睁眼睡觉")
        expect("白天打盹 5–9(原行为)", DayRhythm.napSeconds(hour: 12) == 5...9)
        expect("深夜打盹 40–80(长睡)", DayRhythm.napSeconds(hour: 3) == 40...80)
        expect("清晨打盹 8–14(刚醒小盹)", DayRhythm.napSeconds(hour: 7) == 8...14)
        expect("黄昏打盹 7–12", DayRhythm.napSeconds(hour: 19) == 7...12)
        expect("夜打盹 25–50(渐长)", DayRhythm.napSeconds(hour: 23) == 25...50)
        expect("napSeconds 时段边界与 factors 对齐(h5 深/h6 清/h17 黄/h22 夜)",
               DayRhythm.napSeconds(hour: 5) == 40...80 && DayRhythm.napSeconds(hour: 6) == 8...14
               && DayRhythm.napSeconds(hour: 17) == 7...12 && DayRhythm.napSeconds(hour: 22) == 25...50)
        expect("h23 落夜", DayRhythm.factors(hour: 23).overall == 0.5)
        // sleep 份额排序:深夜 > 夜 > 黄昏 > 白天(越夜越困);清晨最精神(晨鸣吃掉 doze)
        let seg = { (h: Int) in DayRhythm.thinkBands(activity: 0.5, hour: h).sleepShare }
        expect("sleep 份额 深夜>夜>黄昏>白天", seg(3) > seg(23) && seg(23) > seg(19) && seg(19) > seg(12),
               "deep=\(seg(3)) n23=\(seg(23)) dusk=\(seg(19)) day=\(seg(12))")
        expect("清晨最精神(sleep<白天)", seg(7) < seg(12), "dawn=\(seg(7)) day=\(seg(12))")
        // 24h × 3 活跃度全扫:布局守恒(idle/walk 并入 walkEnd + 动作带×k + sleep = 100)
        var conserveOK = true
        for h in 0...23 {
            for a in [0.2, 0.5, 0.8] {
                let p = DayRhythm.thinkBands(activity: a, hour: h)
                let actionTotal: Double = p.widths.reduce(0.0, +) * p.k
                let total = Double(p.walkEnd) + actionTotal + p.sleepShare
                if abs(total - 100) > 0.01 { conserveOK = false }
            }
        }
        expect("24h×3 活跃度布局守恒(和=100)", conserveOK)

        print("[天气调度和本地日期]")
        do {
            var completions = [([String: Any]?) -> Void]()
            let service = WeatherService(fetch: { _, reply in
                completions.append(reply)
                return nil
            })
            let defaults = PetRun.defaults
            let prefix = "kingfisher.settings.weather"
            defer {
                service.stop()
                for key in ["Provider","Key","City"] { defaults.removeObject(forKey: prefix + key) }
            }
            defaults.set("qweather", forKey: prefix + "Provider")
            defaults.set("", forKey: prefix + "Key")
            service.start()
            expect("和风缺少密钥只等五分钟重试，不发请求", service.status == .unavailable && completions.isEmpty
                   && abs((service.secondsUntilRefresh ?? 0) - 300) < 3)
            defaults.set("open-meteo", forKey: prefix + "Provider")
            defaults.set("北京", forKey: prefix + "City")
            service.start()
            let geo: [String:Any] = ["results": [["name":"北京", "latitude":39.9, "longitude":116.4]]]
            completions.first?(geo)
            expect("查到经纬度后继续查询天气", completions.count == 2)
            let stale = completions.last
            defaults.set("杭州", forKey: prefix + "City")
            service.start()
            completions.last?(["results":[["name":"杭州","latitude":30.2,"longitude":120.2]]])
            completions.last?(["current":["weather_code":0,"temperature_2m":20]])
            stale?(nil)
            expect("旧城市请求失败不覆盖新城市结果", service.now?.main == .sunny && service.lastFail.isEmpty
                   && abs((service.secondsUntilRefresh ?? 0) - 1800) < 3)
            defaults.set("北京", forKey: prefix + "City")
            service.start()
            service.stop()
            let sent = completions.count
            completions.last?(geo)
            expect("关闭天气后迟到的定位不触发网络请求和重试", completions.count == sent
                   && service.status == .off && service.now == nil && service.secondsUntilRefresh == nil)
        }
        do {
            let local = TimeZone(secondsFromGMT: 8*3600)!
            let rollover = Date(timeIntervalSince1970: 16*3600)
            expect("午夜前后立即换日", localDay(rollover.addingTimeInterval(-0.01), in: local) == 0 &&
                   localDay(rollover, in: local) == 1)
            expect("时区切换后不沿用旧日期", localDay(rollover, in: TimeZone(secondsFromGMT:0)!) == 0)
            if let pacific = TimeZone(identifier:"America/Los_Angeles") {
                let iso = ISO8601DateFormatter()
                let start = iso.date(from:"2026-03-08T08:00:00Z")!
                let next = iso.date(from:"2026-03-09T07:00:00Z")!
                expect("夏令时切换当天 23 小时后换日", localDay(next, in:pacific) == localDay(start, in:pacific) + 1)
            }
        }

        // MARK: - 天气归一化(WeatherService;Windows tests/weather.test.mjs 同一映射同一用例口径)
        print("[天气归一化]")
        // Open-Meteo WMO 码表(逐码断言;未知码→nil)
        expect("OM 0/1/2 晴", [0, 1, 2].allSatisfy { WeatherService.mainFromOpenMeteo(code: $0, windSpeed: 0) == .sunny })
        expect("OM 3 阴", WeatherService.mainFromOpenMeteo(code: 3, windSpeed: 0) == .overcast)
        expect("OM 45/48 雾", [45, 48].allSatisfy { WeatherService.mainFromOpenMeteo(code: $0, windSpeed: 0) == .fog })
        expect("OM 毛雨/冻毛雨/小雨/阵雨轻 → 小雨",
               [51, 53, 56, 57, 61, 80].allSatisfy { WeatherService.mainFromOpenMeteo(code: $0, windSpeed: 0) == .rainLight })
        expect("OM 密毛雨/中大雨/冻雨/阵雨强 → 大雨",
               [55, 63, 65, 66, 67, 81, 82].allSatisfy { WeatherService.mainFromOpenMeteo(code: $0, windSpeed: 0) == .rainHeavy })
        expect("OM 95/96/99 雷暴", [95, 96, 99].allSatisfy { WeatherService.mainFromOpenMeteo(code: $0, windSpeed: 0) == .thunder })
        expect("OM 71/77/85 小雪", [71, 77, 85].allSatisfy { WeatherService.mainFromOpenMeteo(code: $0, windSpeed: 0) == .snowLight })
        expect("OM 73/75/86 大雪", [73, 75, 86].allSatisfy { WeatherService.mainFromOpenMeteo(code: $0, windSpeed: 0) == .snowHeavy })
        expect("OM 未知码 nil", WeatherService.mainFromOpenMeteo(code: 42, windSpeed: 0) == nil)
        // 风速并档:>10.8 m/s → wind,与码位主档取更凶
        expect("OM 风 10.9 覆盖晴", WeatherService.mainFromOpenMeteo(code: 0, windSpeed: 10.9) == .wind)
        expect("OM 风 10.8 边界不触发", WeatherService.mainFromOpenMeteo(code: 0, windSpeed: 10.8) == .sunny)
        expect("OM 雷暴压过风", WeatherService.mainFromOpenMeteo(code: 95, windSpeed: 30) == .thunder)
        expect("OM 大雨压过风", WeatherService.mainFromOpenMeteo(code: 63, windSpeed: 20) == .rainHeavy)
        expect("OM 阴+风 → 风", WeatherService.mainFromOpenMeteo(code: 3, windSpeed: 15) == .wind)
        // 和风码表(v7 官方对照;302–304 才是雷阵雨,313 是冻雨)
        expect("QW 100–103,150–153 晴",
               ([Int](100...103) + [Int](150...153)).allSatisfy { WeatherService.mainFromQWeather(code: $0, windScale: 0) == .sunny })
        expect("QW 104 阴", WeatherService.mainFromQWeather(code: 104, windScale: 0) == .overcast)
        expect("QW 500–515 雾霾沙 → fog(能见度类)",
               [502, 507, 515].allSatisfy { WeatherService.mainFromQWeather(code: $0, windScale: 0) == .fog })
        expect("QW 阵雨/小中雨/毛毛雨/夜阵雨 → 小雨",
               [300, 301, 305, 306, 309, 350, 351].allSatisfy { WeatherService.mainFromQWeather(code: $0, windScale: 0) == .rainLight })
        expect("QW 大/暴/特大暴雨/跨级雨/冻雨 → 大雨",
               [307, 308, 310, 311, 312, 313, 314, 316, 318].allSatisfy { WeatherService.mainFromQWeather(code: $0, windScale: 0) == .rainHeavy })
        expect("QW 302/303/304 雷阵雨 → 雷暴", [302, 303, 304].allSatisfy { WeatherService.mainFromQWeather(code: $0, windScale: 0) == .thunder })
        expect("QW 小中雪/雨夹雪/阵雪/夜阵雪 → 小雪",
               [400, 401, 404, 405, 406, 407, 408, 457].allSatisfy { WeatherService.mainFromQWeather(code: $0, windScale: 0) == .snowLight })
        expect("QW 大雪/暴雪/跨级雪 → 大雪",
               [402, 403, 409, 410, 456].allSatisfy { WeatherService.mainFromQWeather(code: $0, windScale: 0) == .snowHeavy })
        expect("QW 399 未知雨保守轻档", WeatherService.mainFromQWeather(code: 399, windScale: 0) == .rainLight)
        expect("QW 499 未知雪保守轻档", WeatherService.mainFromQWeather(code: 499, windScale: 0) == .snowLight)
        expect("QW 900 热归晴", WeatherService.mainFromQWeather(code: 900, windScale: 0) == .sunny)
        expect("QW 901 冷归阴", WeatherService.mainFromQWeather(code: 901, windScale: 0) == .overcast)
        expect("QW windScale≥6 → wind", WeatherService.mainFromQWeather(code: 100, windScale: 6) == .wind)
        expect("QW windScale=5 不触发", WeatherService.mainFromQWeather(code: 100, windScale: 5) == .sunny)
        expect("QW 雷暴压过风", WeatherService.mainFromQWeather(code: 304, windScale: 9) == .thunder)
        // 温度副档
        expect("温度 33→热", WeatherService.tempFlags(tempC: 33).hot && !WeatherService.tempFlags(tempC: 33).cold)
        expect("温度 32 边界不热", !WeatherService.tempFlags(tempC: 32).hot)
        expect("温度 4→冷", WeatherService.tempFlags(tempC: 4).cold && !WeatherService.tempFlags(tempC: 4).hot)
        expect("温度 5 边界不冷", !WeatherService.tempFlags(tempC: 5).cold)
        expect("温度 nil 双 false", { let f = WeatherService.tempFlags(tempC: nil); return !f.hot && !f.cold }())

        // MARK: - 天气权重表 + 昼夜×天气合成(PLAN-B 权重映射)
        print("[天气权重]")
        expect("sunny sun×1.6 watch×1.2", {
            let f = WeatherFactors.factors(main: .sunny, hot: false, cold: false)
            return f.sun == 1.6 && f.watch == 1.2 && f.overall == 1
        }())
        expect("overcast 全不干预", WeatherFactors.factors(main: .overcast, hot: false, cold: false) == .neutral)
        expect("rainLight 外出×0.7 栖窗×1.3", {
            let f = WeatherFactors.factors(main: .rainLight, hot: false, cold: false)
            return f.fly == 0.7 && f.fish == 0.7 && f.dart == 0.7 && f.perch == 1.3
        }())
        expect("rainHeavy 外出×0.3 栖窗×1.6", {
            let f = WeatherFactors.factors(main: .rainHeavy, hot: false, cold: false)
            return f.fly == 0.3 && f.perch == 1.6
        }())
        expect("thunder 整体×0.3 外出=0 watch 保留", {
            let f = WeatherFactors.factors(main: .thunder, hot: false, cold: false)
            return f.overall == 0.3 && f.fly == 0 && f.fish == 0 && f.dart == 0 && f.watch == 1
        }())
        expect("snowLight walk×0.8 watch×1.5", {
            let f = WeatherFactors.factors(main: .snowLight, hot: false, cold: false)
            return f.walk == 0.8 && f.watch == 1.5
        }())
        expect("snowHeavy 外出×0.4 栖窗/watch×1.5", {
            let f = WeatherFactors.factors(main: .snowHeavy, hot: false, cold: false)
            return f.fly == 0.4 && f.perch == 1.5 && f.watch == 1.5
        }())
        expect("fog fly×0.5 watch×1.5", {
            let f = WeatherFactors.factors(main: .fog, hot: false, cold: false)
            return f.fly == 0.5 && f.watch == 1.5
        }())
        expect("wind fly×0.3 栖窗×1.5", {
            let f = WeatherFactors.factors(main: .wind, hot: false, cold: false)
            return f.fly == 0.3 && f.perch == 1.5
        }())
        expect("hot 副档叠乘(sunny+hot: sun 1.6×0.5, fish×1.2)", {
            let f = WeatherFactors.factors(main: .sunny, hot: true, cold: false)
            return abs(f.sun - 0.8) < 1e-9 && abs(f.fish - 1.2) < 1e-9
        }())
        expect("cold 副档叠乘(sunny+cold: sun 1.6×1.6, fly×0.8)", {
            let f = WeatherFactors.factors(main: .sunny, hot: false, cold: true)
            return abs(f.sun - 2.56) < 1e-9 && abs(f.fly - 0.8) < 1e-9
        }())
        // 合成:昼夜 × 天气在同一 thinkBands 相乘
        let plainDay = DayRhythm.thinkBands(activity: 0.5, hour: 12)
        let thunderDay = DayRhythm.thinkBands(activity: 0.5, hour: 12,
                                              weather: WeatherFactors.factors(main: .thunder, hot: false, cold: false))
        expect("雷暴白天 k=×0.3 且外出带=0", abs(thunderDay.k - plainDay.k * 0.3) < 1e-9
               && thunderDay.widths[0] == 0 && thunderDay.widths[1] == 0 && thunderDay.widths[3] == 0)
        expect("雷暴白天 sleep 兜底 >50", thunderDay.sleepShare > 50, "got \(thunderDay.sleepShare)")
        let rainLightDay = DayRhythm.thinkBands(activity: 0.5, hour: 12,
                                                weather: WeatherFactors.factors(main: .rainLight, hot: false, cold: false))
        expect("小雨 fly带宽 7×0.7,栖窗带宽 6×1.3", abs(rainLightDay.widths[0] - 7 * 0.7) < 1e-9
               && abs(rainLightDay.widths[7] - 6 * 1.3) < 1e-9)
        let snowLightDay = DayRhythm.thinkBands(activity: 0.5, hour: 12,
                                                weather: WeatherFactors.factors(main: .snowLight, hot: false, cold: false))
        expect("小雪 walkEnd 收缩 21→19(walk×0.8)", snowLightDay.walkEnd == 19, "got \(snowLightDay.walkEnd)")
        var wxConserveOK = true
        for h in [3, 8, 12, 19, 23] {
            for main in [WeatherKind.sunny, .rainHeavy, .thunder, .snowLight, .wind, .fog] {
                let f = WeatherFactors.factors(main: main, hot: main == .sunny, cold: false)
                let p = DayRhythm.thinkBands(activity: 0.5, hour: h, weather: f)
                let actionTotal: Double = p.widths.reduce(0.0, +) * p.k
                let total = Double(p.walkEnd) + actionTotal + p.sleepShare
                // 守恒;唯一例外:增益叠加(清晨晨鸣×晴天等)带宽和超 100 → sleep 钳 0,
                // 尾部桶(poop)变不可达——结构无害,鸟只是那个时段特别精神
                if !(abs(total - 100) <= 0.01 || (p.sleepShare == 0 && total >= 100)) { wxConserveOK = false }
            }
        }
        expect("昼夜×天气 6 档×5 时段布局守恒(或增益叠加钳 0)", wxConserveOK)

        // MARK: - 成长系统(状态与规则都在 kf-core 的脑里;Windows tests/growth.test.mjs 同一用例口径)
        // 这里经 Swift 包装直打真脑(走 C ABI,与运行时同一条路),不是另抄一份规则。
        print("[成长系统]")
        expect("档位换算:19 陌生/20 相识/39 相识/40 熟悉/59 熟悉/60 亲近/80 亲密/100 缘定一生", {
            Growth.Stage.of(intimacy: 19) == .stranger && Growth.Stage.of(intimacy: 20) == .acquainted
            && Growth.Stage.of(intimacy: 39) == .acquainted && Growth.Stage.of(intimacy: 40) == .familiar
            && Growth.Stage.of(intimacy: 59) == .familiar && Growth.Stage.of(intimacy: 60) == .close
            && Growth.Stage.of(intimacy: 80) == .intimate && Growth.Stage.of(intimacy: 100) == .bonded
        }())
        expect("档位换算越界防御:-1/999", Growth.Stage.of(intimacy: -1) == .stranger
               && Growth.Stage.of(intimacy: 999) == .bonded)
        expect("来访概率单调升且 stranger=0", {
            let ps = [Growth.Stage.stranger, .acquainted, .familiar, .close, .intimate, .bonded].map { $0.affectionChance }
            return ps[0] == 0 && ps == ps.sorted() && ps.last! <= 0.05
        }())

        // —— 脑里的成长规则(经 Swift 包装)——
        // 只在需要时才 tick:think 排了也不会自己触发,每一步的结果都是确定的
        func world(_ unixMs: Int64 = 0) -> KFCore.World {
            KFCore.World(screen: KFCore.Screen(w: 1440, h: 900, visible: KFCore.Rect(x: 0, y: 25, w: 1440, h: 805)),
                         origin: KFCore.Point(x: 1250, y: 671), cursor: KFCore.Point(x: 700, y: 500),
                         hour: 12, today: 20_000, unixMs: unixMs, activity: 0.5, speed: 1, peckScreen: true,
                         lanEnabled: false, lanDuet: true, perchedRect: nil)
        }
        func growthCommands(_ cmds: [KFCore.Command]) -> [KFCore.Growth] {
            cmds.compactMap { if case .growth(let g) = $0 { return g } else { return nil } }
        }
        do {
            expect("翻车 FFI 编号", KFCore.MenuAction.miss.rawValue == 8 && KFCore.Anim.miss.rawValue == 21
                   && KFCore.Anim.miss.name == "miss")
            let fish = KFCore.Brain(seed: 7)
            var ground = world()
            ground.origin = KFCore.Point(x: 1250, y: 696)
            fish.send(.launch(saved: nil), now: 0, world: ground)
            fish.tick(now: 1600, world: ground)
            _ = fish.takeCommands()
            fish.send(.menu(.miss), now: 1800, world: ground)
            expect("菜单翻车经 C ABI 进入动画", fish.anim == .miss &&
                   fish.takeCommands().contains { if case .anim(.miss) = $0 { return true }; return false })
            fish.tick(now: 8399, world: ground)
            expect("6.6 秒前仍在播放", fish.anim == .miss)
            fish.tick(now: 8400, world: ground)
            expect("6.6 秒后回到待机，不加亲密度", fish.anim == .idle && fish.growth.intimacy == 0)
        }
        do {
            let replay = KFCore.Brain(seed: 11)
            replay.send(.launch(saved: nil), now: 0, world: world())
            replay.tick(now: 1600, world: world())
            _ = replay.takeCommands()
            let actions: [(KFCore.BrainEvent, KFCore.Anim)] = [
                (.menu(.feed), .eat), (.dev(.shake), .shake), (.dev(.puff), .puff)
            ]
            for (n, pair) in actions.enumerated() {
                let (event, action) = pair
                for i in 0...1 {
                    replay.send(event, now: Int64(1800 + n*500 + i*200), world: world())
                    let starts = replay.takeCommands().filter {
                        if case .anim(let a) = $0 { return a == action }
                        return false
                    }
                    expect("\(action.name) 第\(i+1)次触发经 C ABI 收到一次播放指令", starts.count == 1)
                }
            }
        }
        let brain = KFCore.Brain(seed: 7)
        brain.send(.launch(saved: nil), now: 1000, world: world())
        let launchCmds = brain.takeCommands()
        expect("启动:亲密度 / 孵化次数从 0 起,破壳而出", brain.growth.intimacy == 0 && brain.growth.hatchCount == 0
               && launchCmds.contains { if case .cue(.hatch) = $0 { return true } else { return false } })
        expect("启动后脑要节拍(破壳计时)", brain.wantsTick)
        brain.tick(now: 2600, world: world())
        expect("破壳 1.4s 后回到 idle", brain.anim == .idle && !brain.isBusy)
        // 把进程时钟与日历时钟错开，避免测试掩盖持久化时钟混用。
        let restarted = KFCore.Brain(seed: 7)
        restarted.send(.launch(saved: nil), now: 0, world: world(1_728_000_000_000))
        restarted.send(.menu(.feed), now: 1600, world: world(1_728_000_001_600))
        expect("跨进程冷却写入 Unix 时间", restarted.growth.lastFeedMs == 1_728_000_001_600)
        // 抚摸(点击)冷却 60 秒(防狂点秒满)
        brain.send(.click, now: 2700, world: world(2700))
        // 这次点击发两条成长通知(占冷却时刻一条、加分一条);壳每条都原样落盘,看最后一条即可
        expect("抚摸:首点 +1,并通知壳持久化", brain.growth.intimacy == 1 && brain.growth.lastPetMs == 2700
               && growthCommands(brain.takeCommands()).last
                   == KFCore.Growth(intimacy: 1, lastPetMs: 2700, day: 20_000, dayGain: 1))
        brain.tick(now: 3600, world: world())   // happy 0.8s 结束
        brain.send(.click, now: 2700 + 59_000, world: world(2700 + 59_000))
        expect("抚摸冷却:t+59s 只害羞不计分", brain.growth.intimacy == 1 && brain.growth.lastPetMs == 2700)
        brain.send(.click, now: 2700 + 61_000, world: world(2700 + 61_000))
        expect("抚摸冷却:t+61s 放行", brain.growth.intimacy == 2 && brain.growth.lastPetMs == 2700 + 61_000)
        // 喂鱼冷却 30 分钟(经济重调,原 10 分钟)
        brain.send(.menu(.feed), now: 70_000, world: world(70_000))
        expect("喂鱼:首喂 +5", brain.growth.intimacy == 7 && brain.growth.lastFeedMs == 70_000)
        brain.send(.menu(.feed), now: 70_000 + 29 * 60_000, world: world(70_000 + 29 * 60_000))
        expect("喂鱼冷却:t+29min 只播吃不给分", brain.growth.intimacy == 7 && brain.growth.lastFeedMs == 70_000)
        brain.send(.menu(.feed), now: 70_000 + 1_800_000, world: world(70_000 + 1_800_000))
        expect("喂鱼冷却:t+30min 放行", brain.growth.intimacy == 12 && brain.growth.lastFeedMs == 70_000 + 1_800_000)
        brain.send(.menu(.feed), now: 70_000, world: world(70_000))
        expect("冷却时钟回拨不锁死(评审 A9):回拨后照常可喂", brain.growth.intimacy == 17 && brain.growth.lastFeedMs == 70_000)
        // 每日获取上限 30(经济重调:防几小时养满)
        brain.overrideGrowth(KFCore.Growth(intimacy: 10, day: 20_000))
        brain.send(.screenChanged, now: 5_000_000, world: world())   // 让脑认下"今天"
        let capped1 = brain.addGrowth(30, bypassDailyCap: false)
        let capped2 = brain.addGrowth(5, bypassDailyCap: false)
        expect("每日上限:10+30 → 生效 30(恰满),再加分 0 生效", capped1 == 30 && capped2 == 0 && brain.growth.intimacy == 40)
        var tomorrow = world()
        tomorrow.today = 20_001
        brain.send(.screenChanged, now: 5_000_001, world: tomorrow)
        let rolled = brain.addGrowth(5, bypassDailyCap: false)
        expect("跨天滚动:上限重置再 +5", rolled == 5 && brain.growth.intimacy == 45 && brain.growth.dayGain == 5)
        brain.overrideGrowth(KFCore.Growth(intimacy: 95, day: 20_001, dayGain: 5))
        let clamped = brain.addGrowth(8, bypassDailyCap: true)
        expect("add 钳制到 100:95+8 → 100(实际生效 5;绕过日限)", clamped == 5 && brain.growth.intimacy == 100)
        expect("shouldHatch:满级即待演(不再一次性)", brain.growth.intimacy >= 100 && brain.growth.hatchCount == 0)
        // 满级后下一次 think 触发孵化彩蛋:计数 +1、亲密度回落「熟悉」40,并通知壳
        brain.send(.forceIdle, now: 6_000_000, world: world())
        brain.tick(now: 6_010_000, world: world())
        expect("孵化结算(think 拍触发):回落「熟悉」40 + 计数+1", brain.growth.hatchCount == 1
               && brain.growth.intimacy == 40 && brain.anim == .poop
               && growthCommands(brain.takeCommands()).contains(brain.growth))

        // —— App 侧门面:没有执行器时读的是持久化值;读写是纯函数(独立 suite,不碰宿主机鸟)——
        let suiteName = "kf-tests.growth.\(UUID().uuidString)"
        guard let ud = UserDefaults(suiteName: suiteName) else { fatalError("无法建立成长测试偏好域") }
        defer { ud.removePersistentDomain(forName: suiteName) }
        GrowthAlbum.mark("fish", at: Date(timeIntervalSince1970:1_709_000_000), in:ud)
        let albumDay=GrowthAlbum.date("fish",in:ud)
        GrowthAlbum.mark("fish", at: Date(timeIntervalSince1970:1_809_000_000), in:ud)
        GrowthAlbum.mark("unknown", at: Date(), in:ud)
        expect("成长相册只记第一次，不接收自定义名字",albumDay != nil && albumDay==GrowthAlbum.date("fish",in:ud) && GrowthAlbum.date("unknown",in:ud)==nil)
        expect("会议客户端活动才隐身", MeetingActivity.matches("com.tencent.meeting",active:true) &&
            !MeetingActivity.matches("us.zoom.xos",active:false) && !MeetingActivity.matches("unrelated",active:true))
        let near=SpriteLibrary.clipVolume("splash",distance:0,speed:1)
        let distant=SpriteLibrary.clipVolume("splash",distance:1400,speed:1)
        expect("入水声随距离衰减，拍翅限幅",near<=0.61 && distant<near && distant>0.42 &&
            SpriteLibrary.clipVolume("fly",distance:0,speed:1.5)<=0.27)
        let gDay: Int64 = 20_000
        expect("持久化:没存过 → 全 0", Growth.load(from: ud, today: gDay)
               == KFCore.Growth(intimacy: 0, hatchCount: 0, day: gDay, dayGain: 0))
        ud.set(true, forKey: "kingfisher.growth.hatched")
        expect("持久化:旧版一次性孵化标志迁移成计数 1", Growth.load(from: ud, today: gDay).hatchCount == 1)
        let g = KFCore.Growth(intimacy: 33, hatchCount: 2, lastFeedMs: 1_000, lastPetMs: 2_000, day: gDay, dayGain: 9)
        expect("持久化:写入回报「有变化」", Growth.save(g, to: ud))
        let back = Growth.load(from: ud, today: gDay)
        expect("持久化:往返一致(含冷却时刻 / 日期 / 每日获取量)", back == g, "\(back) vs \(g)")
        expect("持久化:原样再写回报「无变化」(不重复广播)", !Growth.save(g, to: ud))
        let nextDay = Growth.load(from: ud, today: gDay + 1)
        expect("持久化:隔天读回仍是那天的账(脑按日期判跨天后清零)", nextDay == g, "\(nextDay)")
        ud.set(150, forKey: "kingfisher.growth.intimacy")
        ud.set(-3, forKey: "kingfisher.growth.hatchCount")
        let dirty = Growth.load(from: ud, today: gDay)
        expect("持久化:脏数据钳回合法范围", dirty.intimacy == 100 && dirty.hatchCount == 0)
        expect("持久化:日期戳解析不了 → 每日获取量从 0 起、日期记为今天",
               { ud.set("not-a-date", forKey: "kingfisher.growth.dayStamp")
                   let broken = Growth.load(from: ud, today: gDay + 9)
                   return broken.dayGain == 0 && broken.day == gDay + 9 }())
        // 门面(无执行器):读持久化值;写操作无主,安全空转
        expect("门面:没有执行器时加分 0 生效、不崩", Growth.shared.add(5) == 0)

        // MARK: - 局域网小鸟协议(v1.7.0;Windows 侧对称实现同口径)
        print("[局域网协议]")
        do {
            let ok = LanBirds.Lan.encode(["t": "PEEP", "v": 1, "name": "翠鸟-3F2A"])
            expect("encode 产出带换行 JSON", ok != nil && ok!.last == 0x0A
                   && (try? JSONSerialization.jsonObject(with: ok!.dropLast())) != nil)
            expect("decode 合法 PEEP", LanBirds.Lan.decode("{\"t\":\"PEEP\",\"v\":1,\"name\":\"翠鸟-00FF\"}")?.type == "PEEP")
            expect("decode 缺 name 容忍(空串)", LanBirds.Lan.decode("{\"t\":\"PING\",\"v\":1}")?.name == "")
            expect("decode 白名单外类型拒绝", LanBirds.Lan.decode("{\"t\":\"PWN\",\"v\":1}") == nil)
            expect("decode 版本不符拒绝", LanBirds.Lan.decode("{\"t\":\"PEEP\",\"v\":2}") == nil)
            expect("decode 坏 JSON 拒绝", LanBirds.Lan.decode("{oops") == nil)
            let long = String(repeating: "a", count: 2000)
            expect("decode 超长行拒绝(防灌包)", LanBirds.Lan.decode("{\"t\":\"PEEP\",\"v\":1,\"x\":\"\(long)\"}") == nil)
            let tooBig = LanBirds.Lan.encode(["t": "PEEP", "v": 1, "x": long])
            expect("encode 超限拒发", tooBig == nil)
            let names = (0..<50).map { _ in LanBirds.Lan.randomCodename() }
            expect("随机代号格式 翠鸟-XXXX(4 位大写十六进制)且随机",
                   names.allSatisfy { $0.range(of: "^翠鸟-[0-9A-F]{4}$", options: .regularExpression) != nil }
                   && Set(names).count > 1)
            expect("全部消息类型在白名单(v1.7.20 含 PAIR/UNPAIR)", LanBirds.Lan.types.count == 10
                   && LanBirds.Lan.types.contains("PAIR") && LanBirds.Lan.types.contains("UNPAIR"))
            // v1.7.26 串门体验批:协议携带皮肤(访客穿对方皮肤——老板令)
            expect("decode 携带 theme 解析", LanBirds.Lan.decode("{\"t\":\"HELLO\",\"v\":1,\"theme\":\"ink\"}")?.theme == "ink")
            expect("decode 缺 theme 容忍(空串)", LanBirds.Lan.decode("{\"t\":\"HELLO\",\"v\":1}")?.theme == "")
        }

        // MARK: - 局域网语义(v1.7.26 测试补全批;Win shared.mjs 同口径)
        print("[局域网语义]")
        do {
            var buffer = Data()
            let hello = LanBirds.Lan.encode(["t":"HELLO","name":"翠鸟-1234"])!
            var reassembled = [String]()
            for byte in hello {
                reassembled += LanBirds.Lan.lines(Data([byte]), partial:&buffer) ?? []
            }
            expect("中文代号可按字节拆包再拼接", reassembled.count == 1 &&
                   reassembled.first.flatMap(LanBirds.Lan.decode)?.name == "翠鸟-1234" && buffer.isEmpty)
            let row = String(repeating:"翡", count:300) + "\n"
            expect("两条独立消息总长过限也应读取", LanBirds.Lan.lines(Data((row+row).utf8), partial:&buffer)?.count == 2)
            expect("单行限额按字节计算", LanBirds.Lan.lines(Data(String(repeating:"翡", count:350).utf8), partial:&buffer) == nil)
            expect("指定的邻居掉线时不发送给别人", LanBirds.Lan.target("甲", online:["乙"]) == nil)
            expect("未指定目标时使用首位", LanBirds.Lan.target(nil, online:["甲","乙"]) == "甲")
            expect("冷却期间时钟回拨不锁死", LanBirds.visitCdMinutes(elapsed:-60) == 0)
            // 串门冷却剩余分钟(真 bug 回归:曾 max(1,…) 过期后永远显示「冷却 1 分」)
            expect("冷却:刚串=30 分", LanBirds.visitCdMinutes(elapsed: 0) == 30)
            expect("冷却:剩不足 1 分按 1 计", LanBirds.visitCdMinutes(elapsed: 29 * 60 + 1) == 1)
            expect("冷却:整点边界归零", LanBirds.visitCdMinutes(elapsed: 30 * 60) == 0)
            expect("冷却:过期归零(不挂死 1 分)", LanBirds.visitCdMinutes(elapsed: 31 * 60) == 0)
            expect("冷却:从未串过(distantPast)归零", LanBirds.visitCdMinutes(elapsed: 6.4e9) == 0)
            // 对唱应答冷却(每邻居 10s)
            expect("应答:首见放行", LanBirds.answerCdOk(last: nil, now: 100))
            expect("应答:9.9s 内不答", LanBirds.answerCdOk(last: 100, now: 109.9) == false)
            expect("应答:整 10s 放行", LanBirds.answerCdOk(last: 100, now: 110))
            // 访客皮肤白名单(与 Win LAN_THEMES 同口径)
            expect("只允许本机素材", SpriteLibrary.themes.allSatisfy(LanBirds.guestThemeValid))
            expect("不接受已移除的主题",!LanBirds.guestThemeValid("ink"))
            expect("皮肤:空串拒绝", LanBirds.guestThemeValid("") == false)
            expect("皮肤:垃圾值拒绝(路径注入)", LanBirds.guestThemeValid("../../etc") == false)
            expect("皮肤:大小写敏感不认", LanBirds.guestThemeValid("FLAT") == false)
        }

        // MARK: - 和风新版 API 判定(2025+ 专属 *.qweatherapi.com;Win shared.mjs 同口径)
        expect("新API:专属域判定", WeatherService.qwIsNewAPI("p663yvpkgn.re.qweatherapi.com") == true)
        expect("新API:大小写不敏感", WeatherService.qwIsNewAPI("ABC.RE.QWEATHERAPI.COM") == true)
        expect("老API:devapi 判 false", WeatherService.qwIsNewAPI("devapi.qweather.com") == false)
        expect("老API:geoapi 判 false", WeatherService.qwIsNewAPI("geoapi.qweather.com") == false)
        expect("裸域 qweatherapi.com 不算(须子域)", WeatherService.qwIsNewAPI("qweatherapi.com") == false)
        expect("空串安全", WeatherService.qwIsNewAPI("") == false)

        // MARK: - 和风 Host 清洗(评审 A4:用户输入防强解包)
        print("[Host 清洗]")
        expect("常规 host 通过", WeatherService.sanitizedHost("devapi.qweather.com") == "devapi.qweather.com")
        expect("误粘协议剥掉", WeatherService.sanitizedHost("https://devapi.qweather.com") == "devapi.qweather.com")
        expect("空白修剪", WeatherService.sanitizedHost("  abc.re.qweather.com \n") == "abc.re.qweather.com")
        expect("空串拒绝", WeatherService.sanitizedHost("") == nil)
        expect("带空格拒绝", WeatherService.sanitizedHost("bad host") == nil)
        expect("异字符拒绝", WeatherService.sanitizedHost("a<b>c/") == nil)
        expect("和风专属域名放行", WeatherService.sanitizedHost("a-b.c9.qweatherapi.com") == "a-b.c9.qweatherapi.com")
        expect("无关站点不接收天气密钥", WeatherService.sanitizedHost("a-b.c9") == nil)
        expect("服务域名必须完整匹配", WeatherService.sanitizedHost("api.qweather.com.example") == nil)

        // MARK: - 结果
        print("== \(passed) passed, \(failures) failed ==")
        if failures > 0 { PetRun.clearIsolatedDefaults(); exit(1) }
    }
}
