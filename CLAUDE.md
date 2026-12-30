# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 这是什么

翡(KingfisherPet):一只翠鸟桌面宠物,常驻后台,不占 Dock,透明窗口,逐像素点击穿透。

- **macOS**:纯 **Swift + AppKit**(无 Xcode 工程,SwiftPM 托管),`Sources/KingfisherPetCore/`。
- **Windows**:**Tauri 2**(Rust 后端 + WebView2 前端),`windows/`。

两端**没有共享代码**(素材与 `sprites.json` 除外):同一套行为、服务、设置各实现了一遍,靠人工对齐口径。
所以这个仓库里最重要的一条常识是:**改任何行为、服务、设置项,都要两端各改一遍,并两端各自验证。**

所有美术素材由 Python 脚本生成(`tools/gen_sprites.py`),不依赖外部图片。

仓库 `hizml/KingfisherPet`。**动手前先读**:`docs/DECISIONS.md`(已拍板的决策与工程纪律,与它冲突的新想法默认不成立)
→ 本文件(不变量)→ `docs/DEV_NOTES.md`(环境、构建、两端架构、存储)。按需再查:`docs/PITFALLS.md`(踩坑档案)、
`docs/TESTING.md`(测试)、`docs/TODO.md`(待办)。本文件只补充跨文件才能看出来的「承重」知识与必须遵守的不变量。

## 常用命令

```bash
# ---- macOS ----
./build.sh                                       # release 编译 → 组装 build/KingfisherPet.app → 签名 → 关旧实例并启动
KF_NO_LAUNCH=1 ./build.sh                        # 只打包不启动
swift build -c release --product KingfisherPet   # 只编译
swift run kf-tests                               # 纯逻辑单测(零依赖 runner,命令行工具即可跑)
./tools/run_tests.sh [场景...]                   # 场景回归(默认 smoke sleepwake themecycle vis_toggle;共 7 个场景)
./tools/dev.sh                                   # 带测试菜单启动(先 ./build.sh)

# ---- Windows ----
npm --prefix windows test                        # 纯逻辑单测
npm --prefix windows run build                   # tsc --noEmit + vite build
bash tools/render_smoke.sh                       # 页面渲染冒烟(先 build;需要 Chrome)
(cd windows/src-tauri && cargo test)             # Rust 单测
(cd windows/src-tauri && cargo check --target x86_64-pc-windows-gnu)   # cfg(windows) 代码在 Mac 上的编译检查,必跑

# ---- 素材 ----
.venv/bin/python tools/gen_sprites.py            # 重新生成素材(改了 gen_sprites.py 才需要);首次:python3 -m venv .venv && .venv/bin/pip install pillow numpy
```

工具的非交互 shell 里 `npm` / `cargo` 可能不在 PATH,显式 `export PATH` 后再跑。

**验证是分层的**,各层证明什么、不证明什么见 `docs/TESTING.md`。一句话:三套单测只测纯函数,
两端的行为状态机本体没有单元测试,靠 Mac 场景回归和人工观察;汇报"修完"必须写明验证方式,"仅推理"不算验证。
CI(`lint.yml`)在推送 `Sources/`、`Tests/`、`windows/`、`Package.swift`、workflows 时触发,纯文档改动不触发。

### 验证外观(关键坑)

`build.sh` 必须从仓库根目录执行(在别的目录下它会静默失败,之后拿旧包测会出假绿)。

`screencapture` 在本机被屏幕录制权限挡,看不到窗口截图。改了视觉后用:

```bash
KF_SNAPSHOT=1 .build/release/KingfisherPet   # 用 cacheDisplay 自渲染到 /tmp/kf_snapshot.png + 写坐标到 /tmp/kf_debug.log(不经屏幕录制权限)
KF_DEMO=1 .build/release/KingfisherPet       # 2.5s 后自动拉一坨屎,便于截图看下落/落地
KF_OPEN_SETTINGS=1 .build/release/KingfisherPet   # 1.5s 后自动弹设置窗
KF_HOUR_OVERRIDE=3 .build/release/KingfisherPet   # 把时刻钉在 3 点,大白天看深夜行为
```

入口在 `KingfisherPetApp.writeDebugSnapshot()`,受环境变量门控。**移动项目目录后若 SwiftPM 报 module cache 旧路径错**:`rm -rf .build` 再 `./build.sh`(缓存含绝对路径)。

Windows 页面没有等价的截图手段,用 `bash tools/render_smoke.sh` 做 headless 渲染断言;
真机画面、托盘点击目前只能靠人看(见 `docs/TESTING.md` 手动清单)。

## 架构大图

完整版(目录、两端模块表、事件总线、常驻定时任务、存储位置)在 `docs/DEV_NOTES.md「架构」`。这里只放跨文件才看得出的关系。

### macOS

入口是薄壳 `Sources/KingfisherPet/main.swift`(建 `NSApplication` + accessory 策略),实现全在 core 库 `Sources/KingfisherPetCore/`
——拆分是为了 `kf-tests` 能链接 core 做单测(executable 依赖 executable 会双 main 撞链接)。
`AppDelegate` 装配所有子系统:`PetWindowController`(鸟)+ 四个常驻覆盖层控制器(`Shadow` / `Branch` / `Crack` / `Poop`)
+ 菜单栏 `NSStatusItem` + 设置窗口 + 各服务(`DndMonitor` 勿扰巡检、`UpdateService` 检查更新、`WatchdogService` 熔断看门狗、
`WeatherService`、`LanBirds` 等——各自独立文件持有自身状态)。

**五层窗口分置不同 `level`**(决定谁能超出屏幕、盖过谁):

| 内容 | level | 超屏 |
|---|---|---|
| 鸟 | `statusBar + 1`(26) | 最上,盖一切 |
| 裂纹 / zzz / 音符 / 太阳 | `statusBar`(25) | 可超屏,盖过 Dock/菜单栏 |
| 阴影 / 树枝 / 水花 / 屎 | `floating`(3) | 桌面层,不超 |
| 普通 App | `normal`(0) | — |

**三类覆盖层,生命周期不同**(改特效必读):
- **常驻**:鸟窗口、`ShadowController`、`BranchController`、`CrackController`、`PoopController`(屎舞台)——各自一个透明 click-through `NSWindow`,由 AppDelegate 持有。
- **短命**:`Effects.swift` 里的水花/音符/zzz/鸟屎/雨幕/雪幕/心情符号——用 `Effect` 类包装,靠 `Effect.active` **静态数组**保活,`close(after:)` 到点 `dismiss()` 自撤。太阳硬上限同时 1 个(`sunEffectInstance`,防堆积卡死)。
- **鸟窗**:唯一的交互承载者,`isMovable=false`,所有移动都由 `Behavior` 的动画 timer 调 `setFrameOrigin` 驱动。

### Windows

五个 WebView 窗口:`main`(鸟,160×160)、`poop`(舞台窗,画阴影 / 树枝 / 屎 / 特效 / 访客鸟)、`crack`(裂纹)、`settings`、`update`(弹窗,query 驱动)。
行为、渲染、拖拽、事件路由全在 `main` 这一页的 JS(`windows/src/main.ts` + `behavior.ts`)里;
Rust(`windows/src-tauri/src/`)负责托盘菜单、Win32 窗口与系统状态探测、局域网、看门狗。
窗口层级靠 Rust 周期收敛维持 `poop` > `main` > `crack`。前端与 Rust 之间是 Tauri 事件总线 + 二十余个 command,清单见 `docs/DEV_NOTES.md`。

## `Behavior` 的代际(generation)取消——核心并发原语

`Behavior` 是状态机,`gen: Int` 是它的命脉(Windows 的 `behavior.ts` 里有同款的模块级 `gen`):

- `beginAction()` 做 `gen &+= 1` 并停掉 think/zzz/poop timer。**任何**新动作、点击、拖拽、`callOver()` 都先 `beginAction()`。
- `hold(t){ done }`、`animateWindow/animateFlight/animateArc` 的 timer 回调都**捕获调用时的 `gen`**,回调里 `guard self.gen == g else { 作废 }`。代际一 bump,所有进行中的 hold/动画自动失效、不再推进。
- **含义**:写新动作必须用 `hold`/`animateWindow` 串阶段,不要用裸 `DispatchQueue.asyncAfter` 或独立 `Timer` 不挂代际——否则旧动作被抢占后还会推进,造成鬼影/位置错乱。
- `beginAction()` **故意不清** `onWindow`/`leavePerch`:原地静态动作(watch/sing/sun/sleep/peck/poop)停在窗口上时要继续踩在窗口、不出树枝;真正移动的动作(walk/fly/dart)自己调 `leavePerch()`。
- Windows 侧同理:被代际打断的动画,完成回调**永远不会被调用**,`await` 它的代码必须自带超时兜底。

## 主题系统(资源 fan-out)

资源按主题分目录打包:`Contents/Resources/Sprites/<theme>/{*.png, sprites.json, colors.json}`
(Windows 是 `windows/public/Sprites/<theme>/`,由 `gen_sprites.py` 自动镜像,**不要手拷**)。切换主题时 `SpriteLibrary.reload(theme:)` 重载帧缓存,
再通过 `observeThemeChanged { }` 广播给监听者(`PetView` 清帧名重画、`ShadowController`/`BranchController`/`ThemeColors` 重取贴图/取色)。**切换瞬时,运行时不重新生成图。**

特效颜色不走 sprites.json,走 **`colors.json`**(`ThemeColors.shared.color("poop_white", fallback:)`),这样屎/zzz/音符/太阳/水花/裂纹能跟主题走。

## 设置 fan-out

- **Mac**:`Settings` 单例 → UserDefaults(`kingfisher.settings.*`)→ `NotificationCenter` 发 `didChangeNotification`(userInfo["key"] = 改的字段)。
  `AppDelegate.settingsChanged` 把声音/主题应用到 `SpriteLibrary`;活跃度/速度由 `Behavior`(`scheduleThink`/`think` 权重、`sp()` 时长缩放)
  和 `PetView.tick`(`animTime *= speed`)和 `Effects.sp()` 直接读 `Settings.shared`。
- **Windows**:主窗的 localStorage 是权威;设置窗的改动经 `setting` 事件(`"键:值"` 字符串)发给主窗,主窗再 `settings-sync` 回推;
  语言、局域网配置在 Rust 的 `settings.json`(跨窗口状态一律 Rust 权威,网页存储只作单窗缓存)。

## 素材管线(`tools/gen_sprites.py` 是事实之源)

**几何绘制对所有主题一致**(`draw_kingfisher()`/`draw_egg()` 只通过调色板 `pal` 取色),风格差异靠**后处理器** `post_*()` 作用在 flat 成品帧上。
所有主题共用同一份 `sprites.json` 序列(`sequences`/`fps`),只是帧内容不同。两端的渲染都由 `sprites.json` 驱动:给已有状态**加帧**只改数据,不改代码。

- **加新主题**:登记点共七处(生成器三处 + Mac 一处 + Windows 三处),清单见 `docs/DEV_NOTES.md「素材生成」`。
- **加新行为**:两端步骤见 `docs/DEV_NOTES.md「如何加新行为」`。

## 必须遵守的不变量(踩过坑,违反会静默出 bug)

### macOS

- **粒子层 `opacity` 必须 = 0**:CA 动画播完后图层会回弹到模型属性的初始位置,不置 0 就闪一下(鬼影)。`Effect` 里每个粒子层都显式设 `opacity = 0`。
- **`CALayer.contents` 去重用帧名字符串**,不要写 `contents as? CGImage`(Swift 报"对 CF 类型条件向下转换永远成功")。`PetView.applyFrame` 靠 `lastName` 去重避免每帧重设。
- **阴影无自身定时器**:`ShadowController.tick()` 只由 `Behavior` 在鸟移动/拖拽时调 `shadow?.updateNow()` 触发(零延迟)。给阴影加独立 timer 会引入合成差。
- **睡眠/唤醒/锁屏纪律**:`AppDelegate` 监听 `willSleepNotification`/`didWakeNotification`(`NSWorkspace`)+ `com.apple.screenIsLocked`/`screenIsUnlocked`(`DistributedNotificationCenter`)。入睡统一走 `Behavior.sleepForUserAbsence(systemSleep:)`:锁屏(`false`)用 `beginAction`+`startZzz` 自然睡(进程不挂起);系统睡眠(`true`)走 `suspend` 停所有 timer + 代际 bump(进程将挂起,防唤醒补发堆积卡死)。唤醒/解锁走 `wakeFromUserAbsence()`(赖床 2–4s 再 `finish`)。睡觉期间 `SpriteLibrary.mutedForSleep=true` 禁声。**睡眠期间不能有任何待处理 timer/asyncAfter**,否则唤醒密集补发堆出几十个特效卡死(反复修过的顽疾)。
- **suspend 与 resume 必须成对**:曾只在异常路径(勿扰 / 隐藏 / 熔断)里恢复了逐帧 timer,正常解锁路径漏了,锁屏一次贴图就冻在最后一帧。
- **自绘窗口必须有持有者**:`NSWindow` 不自持,局部变量创建的窗口出作用域即释放("窗口秒没")。每个自绘窗口都要显式交给一个长命对象。
- **手控菜单项启用态前先 `menu.autoenablesItems = false`**:默认 `true` 时系统按响应链自动启用,会覆盖 `isEnabled = false`。
- **多屏跟随**:鸟在哪个屏(`bird?.screen ?? NSScreen.main`),屎/裂纹/阴影跟哪个屏;`didChangeScreenParametersNotification` → 裂纹 `relocate()` + 鸟 `clampToCurrentScreen()`。拖拽起点屏单独记(`PetView.dragScreen`),拖拽 clamp 跟它,别用主屏。

### Windows

- **新 `WebviewWindow` 必须登记到 `capabilities/default.json` 的 `windows` 列表**,否则整窗 IPC 不通,且静默。
- **`invoke` 必须传全部参数,`Option<T>` 也不例外**;被 `.catch(() => {})` 吞掉时表现为"状态永远存不上且零报错"。承载型调用的 `catch` 至少 `emit("log", …)`。
- **`.html` 内联脚本是纯 JS**:不能带 TS 语法,没有顶层 await;`const` 声明前的立即调用会 TDZ 崩掉整个脚本——初始化调用一律放全部声明之后。
- **资产路径用模板串 `${import.meta.env.BASE_URL}Sprites/…`**,禁止 `new URL(x, import.meta.env.BASE_URL)`(运行时抛错,静默杀掉后面所有 DOM 创建)。**关键控件先创建,装饰放最后。**
- **舞台窗的显示 / 隐藏走 tauri 的 `show()` / `hide()`**(`stage_visibility`),不能只做原生 `SetWindowPos`:窗口亮了但 WebView2 控制器不恢复,页面全空。
- **置顶带里任何一次 TOPMOST 断言都会打乱层级**:统一由 `assert_z_cmd` 按 crack → main → poop 的顺序收敛,不要在别处单独 raise。
- **"故意出屏"的动画期间调 `anim_guard`**,否则 Rust 看门狗会把鸟中途拽回。
- **CSP 只在打包版注入**:新增外部请求域名必须同步 `tauri.conf.json` 的 `connect-src`,dev 下测不出来。

### 两端通用

- **外部数据先防反方向与畸形值**:比较/解析来自外部的数据(版本号、API 字段、存储值)必须先问"反过来/坏了会怎样"——版本比较曾用严格不等,本地比线上新就误报,两轮 review 全漏、真机才暴露(2026-09-08 修+建单测)。数值一律 isFinite/clamp,纯逻辑写成可单测函数(`swift run kf-tests` / `npm test` 各加用例)。
- **双端同口径的纯函数**(昼夜节律、天气映射、成长公式、局域网编解码)任改一处必须同步另一端和两边的测试。
- **双端行为以 Mac 为基准**;Windows 的菜单结构与 Mac 同构。

## 易重犯的坑(历史修过 ≥2 次,改 Behavior/BranchController 前必读)

- **树枝显隐只用 `onWindow` 标志,绝不实时探测窗口**:`BranchController.tick` 的 `wantsBranch` 用 `beh.isResting() && !beh.onWindow && !onGround`,**不能**改成 `beh.isAirborne()`/`frontWindowAt`/`landingSpot` 实时查。实时探测会让"窗口拖过鸟脚下"时结果变化 → 树枝闪烁/消失;`onWindow` 只在主动停窗(`startPerchWindow`)/拖拽吸附时设 true,窗口移动不改它。**这条历史上修过 3 次(`ee2d2c0`/`290a611`/再一次),别再改成实时探测。**
- **树枝必须起飞前预显,不能靠 tick 滞后检测**:所有"飞到某处落下"的路径(`startFly`/`callOver`/`diveFish`/`dart`)都要调 `perchBranchIfNeeded(at:)`(`→ branch.showAt` 在落点提前显树枝,鸟到了无缝接管)。`tick` 的 `eligibleAt + 0.3s` 只是兜底,不能当主要方式,否则"鸟落下后才冒树枝"。
- **悬空判断 `isPointAirborne` 用 `nearestSurface`**(脚附近最近的窗口上沿/Dock,上下都找)。不要用 `frontWindowAt`(2D 矩形包含会把"悬空在窗口前方"误判成"在窗口上",半空也不出树枝);也不要用 `landingSpot`(只找脚正下方,鸟踩窗台上沿时漏判悬空、冒树枝)。
- **停窗/吸附落点用 `clampPerch`,不要用通用 `clamp`**:通用 `clamp` 的 `maxY = visibleFrame.maxY - 鸟高` 会把停高窗口的鸟压进窗口内部;`clampPerch` 上界放宽到物理屏顶(鸟可盖菜单栏),脚精确踩窗台。落点会头超屏的过高窗口用 `wouldOvershootTop` 判定后直接飞走,别硬停。
- **功能搬家要搬整条调用链**:同一类事故两次——`set_lan_menu` 在重构中丢了调用、`diag_run` 挪进关于窗时没暴露成 command。迁移后 grep 旧调用链每一环;Rust 侧对每个 `#[tauri::command]` 反查调用方。

## 评审自查清单(都是评审漏过、后来真机才炸的类型)

- **同文件两种写法**:一处乘了 `_scale`、另一处没乘(空中拉屎 X 错位)。看到某个换算,搜同文件有没有第二处。
- **字符串判等当枚举用**:叫前探针判据只认 `"1"`,倍速返回 `"2"`/`"0.5"` 时照叫。判等前想全取值。
- **依赖库的入参契约**:静态看不见(`mdns-sd` 的 `register()` 要求 host 以 `.local.` 结尾,被拒后错误又被 `let _ =` 吞掉)。用到库的校验行为时追进依赖源码。
- **正常流对、边界态静默错**的逻辑,一律补单测。
- **声称的修复 ↔ 代码逐条对账**:commit message 里写的每一条,都要能在 diff 里指出来。

## 性能与卡死红线(改 timer / 特效 / 窗口前必读)

桌面宠物常驻多个 60/30/20fps timer + 多个透明窗口,CPU 累积会拖垮整机。这几条是排查「睡眠/锁屏唤醒后整机卡死」得出的硬规矩。
现行的周期任务全表在 `docs/DEV_NOTES.md「常驻定时任务」`,新增之前先对照;轮询纪律见 `docs/DECISIONS.md §2`。

- **锁屏(`screenIsLocked`)和系统睡眠(`willSleep`)都要 suspend 所有常驻 timer**——`PetView`(60fps)、`PoopController`(30fps)、`BranchController`(30fps)、`Behavior`(think/zzz/poop/perch)。**锁屏不是系统睡眠**(macOS 关屏默认走 `screenIsLocked`,进程不挂起),但锁屏时屏幕黑、timer 全跑 = 纯浪费 + 发烫,长时间会卡死。`screenLocked`/`screenUnlocked` 必须配对调用 `petView.suspendAnimation()`/`poopCtl.suspend()`/`branchCtl.suspend()` 和对应 resume,与 `systemWillSleep`/`systemDidWake` 对称。
- **`WindowTracker.frontWindowAt` / `CGWindowListCopyWindowInfo` 是全窗口枚举,贵——不能在每帧(60/30/20fps)回调里直接调**。栖窗遮挡(`checkPerch`)和屎遮挡(`Poop.sitting`)都用计数器(`perchOccludeFrame`/`occludeFrame`)降到每 10 帧一次;每帧只做单查 `frameOfWindow(id)`(按 id,便宜)。新增"每帧跑的逻辑"前,先想这一步有没有系统枚举。Windows 侧同理:高频回调里不要发 IPC。
- **凡会累积的对象必须有上限**:`poops`(屎,上限 8,超出移除最老)、`Effect.active`(短命特效,靠 close/dismiss 回收)、`CrackController.cracks`(上限 8)、`sunEffectInstance`(同时 1 个)。新建窗口/特效/屎前检查上限。
- **鸟隐藏(`fallAway`)必须停 timer**:`orderOut` 后调 `view?.suspendAnimation()` + `branch?.suspend()`,否则 PetView/Branch 空转;`hatchIn` 重新显示时 resume。
- **单例静态引用(`sunEffectInstance`)在 `clearAll`/`dismiss` 后必须置 nil**,否则已 orderOut 的空窗口对象常驻内存。
- **常驻 timer 的回调必须轻**:任何加入 `RunLoop.main.add(.common)` 的高频 timer,其回调里禁止同步长操作/系统枚举/锁;重活降频或挪到一次性触发。

## 坐标系

- **macOS**:全程 NS 坐标(原点左下)。唯一例外:`PetView.isFlipped = true`,使 alpha 缓冲顶行 == 图像顶行,与 `hitTest` 点击穿透采样一致。`WindowTracker` 用 `screen.frame.height - y` 在 NS-y 与 CG-y(左上原点)间换算。鸟窗 160×160;`feetOffset=26` 是脚到窗口底的基准。
- **Windows**:窗口位置、屏幕坐标一律**物理像素**(Rust 命令返回的也是物理);页面内部是 CSS 逻辑像素,换算靠 `scaleFactor` / `devicePixelRatio`。舞台窗契约:对坐标 `/DPR`、对尺寸直用(见 `poop.html` 头注)。

## 代码规范

遵循用户全局 CLAUDE.md(`~/.claude/CLAUDE.md`):中文注释、英文标识符、不用 emoji、函数职责单一、消除重复、命名语义化(布尔 `is/has/should`、函数动词+名词)。本仓代码已按此风格——新代码请读周围代码保持一致。

提交相关:显式 `git add <files>`,禁用 `-a` / `-A`;commit message 前缀 `[mac]` / `[win]` 标归属;细节见 `docs/DECISIONS.md §9`。
