> 2.1 版已收敛到单一造型。先看 [当前构建说明](docs/2.1.md)。下文涉及旧主题、旧版生成器及统计数量的部分仅供追溯。

# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 这是什么

翡(KingfisherPet):一只翠鸟桌面宠物,常驻后台,不占 Dock,透明窗口,逐像素点击穿透。

- **macOS**:纯 **Swift + AppKit**(无 Xcode 工程,SwiftPM 托管),`Sources/KingfisherPetCore/`。
- **Windows**:**Tauri 2**(Rust 壳 + WebView2 只渲染),`windows/`。

与平台无关的决策逻辑在 **`kf-core/`(Rust crate,两端共用一份)** 里:行为状态机("脑")、昼夜节律、天气映射、成长规则、
局域网协议、版本比较。两个平台各留一个"壳",只做三件事:把平台事实翻成脑看得懂的 `World`、把脑的命令翻成窗口 / 贴图 / 特效、
把发生的事报给脑。**行为写在脑里一次,两个壳各自接"怎么演"。**

两端各有一个壳,都只是脑的执行器(Mac `Behavior.swift`,Windows `src-tauri/src/shell/`);页面与窗口里没有任何行为判断。
所以最重要的两条常识是:**改行为只改 `kf-core/src/brain/` 一处,两端自动生效**(要新的"怎么演"时才动壳);
**只有壳要新做一件系统的事时,才两端各写一遍**(Mac 在 `Behavior.execute`,Windows 在 `Shell::execute` + `shell/win.rs`)。

所有美术素材由 Python 脚本生成(`tools/gen_sprites.py`),不依赖外部图片。

仓库 `hizml/KingfisherPet`。**动手前先读**:`docs/DECISIONS.md`(已拍板的决策与工程纪律,与它冲突的新想法默认不成立)
→ 本文件(不变量)→ `docs/DEV_NOTES.md`(环境、构建、两端架构、存储)。改行为再读 `docs/PLAN-kf-core.md` §6.1(脑的实际契约)
与 §12(和原 Mac 实现的有意差异);动 Windows 壳再读 §10(Rust 驱动一切的终态清单)与 §13(Windows 壳落地时定下的做法)。按需再查:`docs/PITFALLS.md`(踩坑档案)、`docs/TESTING.md`(测试)、`docs/TODO.md`(待办)。
本文件只补充跨文件才能看出来的「承重」知识与必须遵守的不变量。

## 常用命令

```bash
# ---- macOS ----
./build.sh                                       # release 编译 → 组装 build/KingfisherPet.app → 签名 → 关旧实例并启动
KF_NO_LAUNCH=1 ./build.sh                        # 只打包不启动
swift build -c release --product KingfisherPet   # 只编译
bash tools/core.sh                               # 只编 kf-core 静态库(改了 Rust、又要直接 swift build / swift run 时先跑)
(cd kf-core && cargo test)                       # 核心单测 + 脑模拟器 + 两端对账用例(117 条)
swift run kf-tests                               # Mac 纯逻辑单测(零依赖 runner,命令行工具即可跑;172 条)
./tools/run_tests.sh [场景...]                   # 场景回归(默认全部 7 个;每个场景另做追踪对账)
./tools/dev.sh                                   # 带测试菜单启动(先 ./build.sh)

# ---- Windows(除真机运行外,在 Mac 上都能跑)----
(cd windows/src-tauri && cargo test)             # Rust 单测:壳的执行器 / 输入 / 持久化 / 天气 / 屎监测……(87 条,用假平台)
npm --prefix windows test                        # 页面边界测试(5 条)+ Rust↔页面契约(8 条):事件名 / 命令名 / 载荷键两边对得上
npm --prefix windows run build                   # tsc --noEmit + vite build
bash tools/render_smoke.sh                       # 页面渲染冒烟(先 build;需要 Chrome):update / settings 直接渲染,主窗与两个舞台页带 Tauri 桩
(cd windows/src-tauri && cargo check --target x86_64-pc-windows-gnu --all-targets)   # cfg(windows) 代码在 Mac 上的编译检查,必跑

# ---- 素材 ----
.venv/bin/python tools/gen_sprites.py            # 重新生成素材(改了 gen_sprites.py 才需要);首次:python3 -m venv .venv && .venv/bin/pip install pillow numpy
```

工具的非交互 shell 里 `npm` / `cargo` 可能不在 PATH,显式 `export PATH` 后再跑。

**验证是分层的**,各层证明什么、不证明什么见 `docs/TESTING.md`。一句话:脑的决策有无头模拟器
(假时钟 + 种子随机,长时程不变量 + 每个动作的覆盖),纯函数与 Windows 壳的逻辑有单测;**真实平台**——窗口、拖拽、多屏、
特效在屏幕上的样子、系统睡眠唤醒——只有 Mac 场景回归(带追踪对账)和人工观察,Windows 连场景回归都没有(等 测试机)。
Windows 在 Mac 上能做的有三层:壳的单测(假平台)、Rust↔页面的契约对账(读两边源码)、带 Tauri 桩的页面渲染冒烟
(headless Chrome 里把 Rust 会发的事件演一遍——证"页面活",不证真实渲染节奏,更不证 Win32)。
汇报"修完"必须写明验证方式,"仅推理""交叉编译过"不算验证过行为。CI(`lint.yml`)在 **PR 和 `main` 的推送**上触发
(只推分支不触发——想让 CI 跑分支就得有 PR;2026-12-25 等了半天才想起来),路径过滤 `kf-core/`、`Sources/`、`Tests/`、
`windows/`、`tools/`、`Package.swift`、workflows,纯文档改动不触发。`windows-check` 在真的 Windows runner 上跑页面测试、
渲染冒烟和壳的全部单测——它是"Windows 目标上编译过、逻辑测试过"的证据,不是"在 Windows 桌面上跑过"的证据。

### 验证外观(关键坑)

`build.sh` 必须从仓库根目录执行(在别的目录下它会静默失败,之后拿旧包测会出假绿)。

`screencapture` 在本机被屏幕录制权限挡,看不到窗口截图。改了视觉后用:

```bash
KF_SNAPSHOT=1 .build/release/KingfisherPet   # 用 cacheDisplay 自渲染到 /tmp/kf_snapshot.png + 写坐标到 /tmp/kf_debug.log(不经屏幕录制权限)
KF_DEMO=1 .build/release/KingfisherPet       # 2.5s 后自动拉一坨屎,便于截图看下落/落地
KF_OPEN_SETTINGS=1 .build/release/KingfisherPet   # 1.5s 后自动弹设置窗
KF_HOUR_OVERRIDE=3 .build/release/KingfisherPet   # 把时刻钉在 3 点,大白天看深夜行为
KF_TRACE=1 .build/release/KingfisherPet          # 行为追踪:脑进出的每条事件 / 命令、节拍开关记进日志,跑完用 tools/check_trace.py 对账
# Windows 同理:KF_TRACE=1 启动,追踪进 %APPDATA%\KingfisherPet\kf.log(与 Mac 同一套词)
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
- **鸟窗**:唯一的交互承载者,`isMovable=false`,所有移动都由执行器 `Behavior` 的节拍调 `setFrameOrigin` 驱动。
- **`Behavior.swift` 是执行器,不是状态机**:一个定时器(30Hz,移动中 / 栖窗时 60Hz),开关只听脑的 `wantsTick`。
  它把平台事实翻成 `KFCore.World`、把 `KFCore.Command` 翻成窗口 / 贴图 / 特效 / 舞台动作。

### 共享核心 kf-core(`kf-core/`,Rust)

- **脑**(`src/brain/`):`event(ev, now, world)` 进、`tick(now, world)` 推进、`take_commands()` 出。没有定时器、不查系统、不 panic。
- **节拍开关在脑手里**:`Brain::wants_tick()` 为假时壳必须停掉执行器定时器;壳每次处理完命令问一次,不自己猜。
- **坐标**:y 向下、原点在鸟所在屏左上角、逻辑点;`Point` 指鸟窗时是**左上角**。Mac 壳负责与 NS 坐标互转。
- **C ABI**:`ffi.rs` + `ffi/include/kf_core.h`;枚举"声明顺序即协议",新增只能追加;`tools/check_ffi.sh` 核对头文件与导出。
  Mac 经 `KFCore.swift` 用,Windows 直接当 Rust 依赖。
- **改了 Rust 先 `bash tools/core.sh`**:直接 `swift build` 不会重编核心,会静默链上旧归档。

### Windows

**Rust 驱动一切,WebView 只渲染。**
- `shell/`(`windows/src-tauri/src/shell/`)是脑的执行器,与 Mac 的 `Behavior.swift` 对称:`Shell` 把平台事实翻成 `World`、
  把命令翻成窗口移动 / 舞台事件 / 叫声 / 舞台指令,并自己做输入(命中 + 拖拽)。除 `win.rs` 外都不碰 Win32——
  系统交互全走 `Platform` 这一个小接口,所以执行器的逻辑能在 Mac 上用假平台单测(`shell/tests.rs`,用假的等待器连主循环一起测)。
- **壳线程独占 `Shell`**。托盘菜单、系统环、局域网读线程、天气线程、设置窗一律经 `ShellHandle` 塞消息,绝不跨线程抢它的锁。
  主线程只跑 Tauri 事件循环。
- 五个 WebView 窗口:`main`(鸟,160×160;只按 `anim` / `face` 换帧、按 `sound` / `mute` 出声、走更新插件)、`poop`(舞台窗,
  只管画阴影 / 树枝 / 屎 / 特效 / 访客鸟)、`crack`(裂纹)、`settings`(一张表单)、`update`(弹窗,query 驱动)。
- 窗口层级:鸟窗自己移动用 `SWP_NOZORDER`,不再把提到最顶;`assert_z`(crack → main → poop)只是兜底收敛。
- 模块表、事件清单、线程、存储见 `docs/DEV_NOTES.md「架构 · Windows」`。

## 脑与壳的契约——改行为前必读

Mac 的 `Behavior.swift` 是执行器,不是状态机:它没有行为判断,只有一个定时器。判断全在 `kf-core/src/brain/`。

- **"等一会儿再做下一阶段"是具名续体,不是闭包**:`hold(秒, HoldNext::Xxx)` 记一条带截止时刻的待办,`tick` 到点调 `on_hold(Xxx)`;
  移动同理(`MoveNext` / `on_move_done`)。两个枚举都是穷尽匹配——加一枚续体,编译器会逼着写怎么接。
- **新动作先 `begin_action()`**:清掉进行中的等待 / 移动 / 查询 / 排程,并对壳发 `CancelMove`(这就是原来的代际 bump)。
  **它故意不清栖窗状态**(`perch`):原地动作(看 / 唱 / 晒 / 睡 / 啄 / 拉)停在窗口上时要继续踩在窗口;真正移动的动作走 `move_to`,
  那里面自己 `leave_perch()`。
- **脑不查系统**。屏幕、鸟的位置、鼠标、设置由壳在每个 `World` 里喂;贵的查询脑发 `QueryPerch` / `QueryOcclusion`,壳用事件回答,
  1 秒没回答按"没有"处理。新增"脑要知道的平台事实"= 加进 `World`(壳每次都给)或加一对查询命令 / 回答事件,别让脑直接碰平台 API。
- **移动是命令不是过程**:脑说"飞到 (x, y),1.2 秒",自己按时钟认定到达;壳用同一个 `path_point()` 插值。
  两边用同一个轨迹函数,"脑以为鸟在哪"与"窗口实际在哪"由构造保证一致——别在壳里自己算轨迹或改终点。
- **串门回家的重试(`away`)不受 `begin_action` 取消**:它必须活过勿扰和任何打断,鸟才会自己回来。
- **新增一种"壳会做而脑还不会说"的事**:`cmd.rs` 加命令 → `ffi.rs` + `kf_core.h` 加编码 → `KFCore.swift` 加 Swift 枚举 → 执行器 `execute` 接上。
  步骤与加新行为的完整清单见 `docs/DEV_NOTES.md「如何加新行为」`。
- **壳里不留任何行为相关的定时器**(think / zzz / 延时拉屎 / 栖窗跟随全在脑的 `tick` 里)。要"过一会儿做某事"一律进脑。
- 两个壳的做法逐条对应(Mac `Behavior.swift` ↔ Windows `shell/mod.rs`):节拍开关、移动插值、查询回答、舞台指令、
  "跟鸟走"的特效锚点都一样。改了一个壳的"怎么演",去看另一个壳是不是也该改。

## 主题系统(资源 fan-out)

资源按主题分目录打包:`Contents/Resources/Sprites/<theme>/{*.png, sprites.json, colors.json}`
(Windows 是 `windows/public/Sprites/<theme>/`,由 `gen_sprites.py` 自动镜像,**不要手拷**)。切换主题时 `SpriteLibrary.reload(theme:)` 重载帧缓存,
再通过 `observeThemeChanged { }` 广播给监听者(`PetView` 清帧名重画、`ShadowController`/`BranchController`/`ThemeColors` 重取贴图/取色)。**切换瞬时,运行时不重新生成图。**

特效颜色不走 sprites.json,走 **`colors.json`**(`ThemeColors.shared.color("poop_white", fallback:)`),这样屎/zzz/音符/太阳/水花/裂纹能跟主题走。

## 设置 fan-out

- **Mac**:`Settings` 单例 → UserDefaults(`kingfisher.settings.*`)→ `NotificationCenter` 发 `didChangeNotification`(userInfo["key"] = 改的字段)。
  `AppDelegate.settingsChanged` 把声音/主题应用到 `SpriteLibrary`;活跃度/速度由执行器在每个 `World` 里报给脑
  (活跃度决定 think 间隔与 idle 权重,速度缩放脑给出的时长);`PetView.tick`(`animTime *= speed`)和 `Effects.sp()` 直接读 `Settings.shared`。
- **Windows**:全在 `%APPDATA%\KingfisherPet\settings.json`(`src-tauri/src/prefs.rs` 落盘,规则与校验在 `shell/prefs.rs`)。
  设置窗改一项就 `settings_set` 交一项,Rust 钳回合法范围后整份推给壳(`Msg::Settings`);主题真的变了才另发 `Msg::Theme`(连命中掩码一起换)。
  页面不持有状态。

## 素材管线(`tools/gen_sprites.py` 是事实之源)

**几何绘制对所有主题一致**(`draw_kingfisher()`/`draw_egg()` 只通过调色板 `pal` 取色),风格差异靠**后处理器** `post_*()` 作用在 flat 成品帧上。
所有主题共用同一份 `sprites.json` 序列(`sequences`/`fps`),只是帧内容不同。两端的渲染都由 `sprites.json` 驱动:给已有状态**加帧**只改数据,不改代码。

- **加新主题**:登记点共七处(生成器三处 + Mac 一处 + Windows 三处),清单见 `docs/DEV_NOTES.md「素材生成」`。
- **加新行为**:写在脑里一次(`kf-core/src/brain/act.rs` + 模拟器覆盖测试),步骤见 `docs/DEV_NOTES.md「如何加新行为」`;
  两个壳只有在"要新做一件系统的事"时才各接一行。

## 必须遵守的不变量(踩过坑,违反会静默出 bug)

### macOS

- **粒子层 `opacity` 必须 = 0**:CA 动画播完后图层会回弹到模型属性的初始位置,不置 0 就闪一下(鬼影)。`Effect` 里每个粒子层都显式设 `opacity = 0`。
- **`CALayer.contents` 去重用帧名字符串**,不要写 `contents as? CGImage`(Swift 报"对 CF 类型条件向下转换永远成功")。`PetView.applyFrame` 靠 `lastName` 去重避免每帧重设。
- **阴影无自身定时器**:`ShadowController.tick()` 只由 `Behavior` 在鸟移动/拖拽时调 `shadow?.updateNow()` 触发(零延迟)。给阴影加独立 timer 会引入合成差。
- **睡眠/唤醒/锁屏纪律**:`AppDelegate` 监听 `willSleepNotification`/`didWakeNotification`(`NSWorkspace`)+ `com.apple.screenIsLocked`/`screenIsUnlocked`(`DistributedNotificationCenter`)。入睡统一报给脑(`Behavior.sleepForUserAbsence(systemSleep:)` → `Event::UserAway`):锁屏(`false`)只打断当前动作;系统睡眠(`true`)走 `suspend`,清空脑里的全部待办。唤醒/解锁报 `UserBack`(赖床 2–4s)。睡觉期间 `SpriteLibrary.mutedForSleep=true` 禁声。
  **睡眠期间不能有任何待处理 timer/asyncAfter**——现在由结构保证:脑里没有定时器,壳的定时器在脑说不要节拍时全停。别往壳里加回任何行为相关的延时回调
  (访客演出停稳的回调是壳的一次性回调,只用来回答脑,不在里面做判断)。
- **逐帧动画的停与起必须成对**:`AppDelegate` 在锁屏 / 睡眠时 `suspendAnimation()`,恢复由脑发 `Cue::ResumeFrames` / `Hatch` / `DndExit` 等舞台指令、执行器照做。
  曾只在异常路径里恢复了逐帧 timer,正常解锁路径漏了,锁屏一次贴图就冻在最后一帧——所以"恢复逐帧动画"只写在舞台指令里,别散在别处。
- **执行器定时器只听脑的**:`syncTimer()` 按 `Brain.wantsTick` 开关。不要在执行器里手动停 / 起定时器
  ——"这个路径忘了起、那个路径忘了停"就是以前定时器事故的病根。
- **自绘窗口必须有持有者**:`NSWindow` 不自持,局部变量创建的窗口出作用域即释放("窗口秒没")。每个自绘窗口都要显式交给一个长命对象。
- **手控菜单项启用态前先 `menu.autoenablesItems = false`**:默认 `true` 时系统按响应链自动启用,会覆盖 `isEnabled = false`。
- **多屏跟随**:鸟在哪个屏(`bird?.screen ?? NSScreen.main`),屎/裂纹/阴影跟哪个屏;`didChangeScreenParametersNotification` → 裂纹 `relocate()` + 鸟 `clampToCurrentScreen()`。拖拽起点屏单独记(`PetView.dragScreen`),拖拽 clamp 跟它,别用主屏。

### Windows

**页面只是渲染器与表单**(`npm test` 守着这条边界):

- **页面里不许有行为、权威状态、移窗、点击穿透、联网查天气 / 查版本**。这些全在 Rust 壳;页面只接事件、画、出声、调命令。
- **页面不碰 localStorage**:状态只在 `settings.json`;老版本存在 localStorage 的东西由 `main.ts` 启动时全量交给 Rust 迁移(只此一处,只读)。
- **`invoke` 必须传全部参数,`Option<T>` 也不例外**;被 `.catch(() => {})` 吞掉时表现为"状态永远存不上且零报错"。承载型调用的 `catch` 至少 `emit("log", …)`。
- **不在 Tauri 里打开页面时(直接用浏览器开 `dist`;`render_smoke.sh` 里 update / settings 两页就是这么测的)`invoke` / `listen` 是同步抛的**,
  `.catch(() => …)` 接不住,整页脚本当场死、按钮全不渲染。页面里的命令调用一律包成 `Promise.resolve().then(() => invoke(...)).catch(...)`。
  主窗与两个舞台页离开 Tauri 一步走不了,冒烟给它们注入一个假的 `__TAURI_INTERNALS__`(`tools/render_smoke_stub.js`)。
- **`.html` 内联脚本是纯 JS**:不能带 TS 语法;`const` 声明前的立即调用会 TDZ 崩掉整个脚本——初始化调用一律放全部声明之后。
- **资产路径用模板串 `${import.meta.env.BASE_URL}Sprites/…`**,禁止 `new URL(x, import.meta.env.BASE_URL)`(运行时抛错,静默杀掉后面所有 DOM 创建)。**关键控件先创建,装饰放最后。**
- **CSP 只在打包版注入**:页面联网只有两处——设置窗的和风 Key 测试,主窗在 Rust 取不到 GitHub 报文时的兜底运输
  (`fetchUpdateCheck`)。查版本与查天气的判断都在 Rust;新增外部请求域名必须同步 `tauri.conf.json` 的 `connect-src`,dev 下测不出来。

**Rust 壳**(`windows/src-tauri/src/`):

- **壳线程独占 `Shell`;别的线程只塞消息**(`ShellHandle::send`)。任何会等主线程的调用(`SetWindowPos`、显示窗口)都只在壳线程或后台线程上做,
  主线程绝不反过来等壳——否则死锁。
- **同步命令(`#[tauri::command] fn`)跑在主线程上**:里面不许联网、不许等。联网的放 `async fn` + `spawn_blocking`(reqwest 的 blocking 客户端不能进异步上下文)。
- **新 `WebviewWindow` 必须登记到 `capabilities/default.json` 的 `windows` 列表**,否则整窗 IPC 不通,且静默。
- **事件定向发**(`emit_to`):`app.emit` 会落到每一个 WebView 里(主窗、两个舞台、设置窗、弹窗)。`Platform` 接口上只有 `emit_to`,
  壳想广播也广播不了;真要每个窗口都知道的只有 `theme` 与 `lang`(在 `lib.rs` 里发)。阴影 / 树枝这类"每拍都可能变"的事件,变了才发。
- **Rust↔页面的名字是契约**(`windows/tests/contract.test.mjs`,`npm test` 里):事件名打错一个字母、载荷少一个键,页面不报错、
  只是永远不动——假平台的单测查不出。加 / 改事件、命令、载荷键之后它对着两边源码逐个名字核:谁发的谁得听、谁听的得有人发、
  取的键得有人给。事件名 / 命令名必须写成字面量(动态拼的它看不清,出现即红)。
- **舞台窗启动时就去建**(壳的 `launch`):建窗与握手是异步的(几百毫秒),这期间发往舞台的事件会丢。按事件分三类:
  阴影 / 树枝在舞台就绪之前**不记"已发"缓存**,就绪后那一拍补发(`update_shadow` / `apply_branch` 先问 `ensure_stage`);
  裂纹是累积式的,走 `stage_or_queue` 记下来、就绪后按序补发(丢了第一下 = 裂纹晚一次啄击才出现);
  屎与特效是一次性的,丢了不补。
- **舞台窗的显示 / 隐藏走 tauri 的 `show()` / `hide()`**(`shell/stage.rs`),不能只做原生 `SetWindowPos`:窗口亮了但 WebView2 控制器不恢复,页面全空。
- **置顶带里任何一次 TOPMOST 断言都会打乱层级**:统一由 `assert_z` 按 crack → main → poop 的顺序收敛;鸟窗移动带 `SWP_NOZORDER`,不要在别处单独 raise。
- **前端资源在生产包里是嵌进程序的,运行时磁盘上没有**:Rust 要用的资源(命中掩码 `hit.bin`)在编译期 `include_bytes!` 嵌进来
  (`shell/masks.rs`)。开发时读得到、装好之后读不到——这种"开发对、发布坏"必须从结构上排除。
- **"跟鸟走"的坐标要加上鸟窗原点**:脑给的 `Effect` 偏移是相对鸟窗左上角的,不是屏幕本地坐标(`Shell::bird_point`)。
- **Rust 的 HTTP 库不认 PAC 代理**:reqwest 的 `system-proxy` 在 Windows 上只读注册表的 `ProxyEnable` / `ProxyServer` / `ProxyOverride`
  (hyper-util `client/proxy/matcher.rs`),不读 `AutoConfigURL`——系统代理用"自动配置脚本"时等于直连。WebView2 的网络栈两种都认。
  所以查更新是:页面先问 Rust,取不到再用自己的网络栈把报文取回来交给 Rust 解析(`update_check(json)`);判断仍只有 Rust 那一份。
  把联网从页面搬进 Rust 时,凡是用户可能走 PAC 的请求都要留这条兜底(天气没留:PAC 下走直连,国内源反而更快)。
- **看门狗只有 Rust 一套**(`lib.rs`,15 秒):页面的看门狗随 `behavior.ts` 删了,自愈项一条没少,全在 Rust——含"主窗渲染器
  心跳丢失 → 重载页面"(页面每 30 秒报一次;只在它该活着时判,隐藏期间 WebView2 把定时器节流到近乎停,拿那一刻的心跳定罪会误杀)
  与"泄漏窗清理"。往里加自愈项时想想旧页面看门狗有没有对应的那条,别漏。

### 两端通用

- **外部数据先防反方向与畸形值**:比较/解析来自外部的数据(版本号、API 字段、存储值)必须先问"反过来/坏了会怎样"——版本比较曾用严格不等,本地比线上新就误报,两轮 review 全漏、真机才暴露(2026-09-08 修+建单测)。数值一律 isFinite/clamp,纯逻辑写成可单测函数(`swift run kf-tests` / `npm test` 各加用例)。
- **跨 FFI 的字符串必须以 NUL 结尾**:Rust 的 `&'static str` 字面量没有 NUL、在只读段里首尾相接,壳按 C 串读会一路读进相邻条目。
    给壳的静态串用 `&'static CStr`(`c"..."` 字面量),让类型系统保证。
- **双端行为以 Mac 为基准**;Windows 的菜单结构与 Mac 同构。
- **Windows 壳里不碰 Win32 的部分(`shell/` 除 `win.rs`)必须有假平台单测**:能在 Mac 上跑的逻辑不放过去。
  Win32 那层只能靠交叉编译检查,所以要保持薄——判断越少越好。

## 易重犯的坑(历史修过 ≥2 次,改脑的行为 / BranchController 前必读)

- **树枝显隐只用 `onWindow` 标志,绝不实时探测窗口**:`BranchController.tick` 的 `wantsBranch` 用 `beh.isResting() && !beh.onWindow && !onGround`,**不能**改成实时查。实时探测会让"窗口拖过鸟脚下"时结果变化 → 树枝闪烁/消失;`onWindow`(脑的"栖着某个窗口"状态)只在主动停窗 / 拖拽吸附时成立,窗口移动不改它。**这条历史上修过 3 次(`ee2d2c0`/`290a611`/再一次),别再改成实时探测。**
- **树枝必须起飞前预显,不能靠 tick 滞后检测**:所有"飞到某处落下"的路径,脑都会在发移动命令前 `branch_if_needed(dest)`(`→ Command::BranchShow`,执行器调 `branch.showAt` 在落点提前显树枝,鸟到了无缝接管)。`BranchController.tick` 的 `eligibleAt + 0.3s` 只是兜底。加新的落地动作时记得调它。
- **悬空判断用 `nearestSurface`**(脚附近最近的窗口上沿/Dock,上下都找),在拖拽松手那一刻由执行器现场查、随 `DragEnd` 事件报给脑。不要用 `frontWindowAt`(2D 矩形包含会把"悬空在窗口前方"误判成"在窗口上");也不要用 `landingSpot`(只找脚正下方,鸟踩窗台上沿时漏判悬空)。
- **停窗 / 吸附落点用 `clamp_perch`,日常活动用 `clamp_origin`**(都在脑里):后者的上界是工作区顶,会把停高窗口的鸟压进窗口内部;前者上界放宽到物理屏顶(鸟可盖菜单栏),脚精确踩窗台。落点会头超屏的过高窗口由 `would_overshoot` 判定后直接飞走,别硬停。
- **功能搬家要搬整条调用链**:同一类事故两次——`set_lan_menu` 在重构中丢了调用、`diag_run` 挪进关于窗时没暴露成 command。迁移后 grep 旧调用链每一环;Rust 侧对每个 `#[tauri::command]` 反查调用方。

## 评审自查清单(都是评审漏过、后来真机才炸的类型)

- **同文件两种写法**:一处乘了 `_scale`、另一处没乘(空中拉屎 X 错位)。看到某个换算,搜同文件有没有第二处。
- **"开发时对、发布后坏"**:运行时去读前端资源里的文件(生产包里嵌在程序里,磁盘上没有)。Rust 要用的资源编译期嵌进去。
- **字符串判等当枚举用**:叫前探针判据只认 `"1"`,倍速返回 `"2"`/`"0.5"` 时照叫。判等前想全取值。
- **依赖库的入参契约**:静态看不见(`mdns-sd` 的 `register()` 要求 host 以 `.local.` 结尾,被拒后错误又被 `let _ =` 吞掉)。用到库的校验行为时追进依赖源码。
- **正常流对、边界态静默错**的逻辑,一律补单测。
- **声称的修复 ↔ 代码逐条对账**:commit message 里写的每一条,都要能在 diff 里指出来。
- **用脚本批量改文件后,核对每个被改文件的测试数 / 函数数没变**:一次改写把 `growth.rs` 的内容写进了 `tests/win_parity.rs`,
  44 条对账用例只剩 1 条,`cargo test` 照样全绿,隔了一天才从"测试数量对不上"看出来。测试全绿不等于测试都在。
- **`swift build` 不会重编 kf-core**:改了 Rust 直接 `swift build`,链的是旧归档——新增的标志位、改过的行为静默不生效。先 `bash tools/core.sh`。

## 性能与卡死红线(改 timer / 特效 / 窗口前必读)

桌面宠物常驻多个 60/30/20fps timer + 多个透明窗口,CPU 累积会拖垮整机。这几条是排查「睡眠/锁屏唤醒后整机卡死」得出的硬规矩。
现行的周期任务全表在 `docs/DEV_NOTES.md「常驻定时任务」`,新增之前先对照;轮询纪律见 `docs/DECISIONS.md §2`。

- **锁屏(`screenIsLocked`)和系统睡眠(`willSleep`)都要 suspend 所有常驻 timer**——`PetView`(60fps)、`PoopController`(30fps)、`BranchController`(30fps);`Behavior` 的执行器节拍由脑自动关掉(`wantsTick` 为假)。**锁屏不是系统睡眠**(macOS 关屏默认走 `screenIsLocked`,进程不挂起),但锁屏时屏幕黑、timer 全跑 = 纯浪费 + 发烫,长时间会卡死。`screenLocked`/`screenUnlocked` 必须配对调用 `petView.suspendAnimation()`/`poopCtl.suspend()`/`branchCtl.suspend()` 和对应 resume,与 `systemWillSleep`/`systemDidWake` 对称。
- **`WindowTracker.frontWindowAt` / `frontPerch` / `CGWindowListCopyWindowInfo` 是全窗口枚举,贵——不能在每帧(60/30Hz)回调里直接调**。现在它们只在脑发查询命令时才调:栖窗遮挡每 10 次检查(约 0.5 秒)一次,停窗查询按需;被跟踪窗口的矩形用 `frameOfWindow(id)`(按 id,便宜)且最多 40ms 查一次(执行器有缓存)。新增"每帧跑的逻辑"前,先想这一步有没有系统枚举。Windows 侧同理:高频回调里不要发 IPC。
- **执行器每拍都会构造一个 `World`**(读设置、取鼠标位置):里面不要放贵的东西。Windows 壳每拍开头取一次平台事实、移窗之后
  再确认一次(`Win::facts`:所在屏 / 工作区 / 窗口矩形 / 缩放 / 光标,都是便宜的 Win32 调用),别再加窗口枚举。
- **凡会累积的对象必须有上限**:`poops`(屎,上限 8,超出移除最老)、`Effect.active`(短命特效,靠 close/dismiss 回收)、`CrackController.cracks`(上限 8)、`sunEffectInstance`(同时 1 个)。新建窗口/特效/屎前检查上限。
- **鸟隐藏(`fallAway`)必须停 timer**:`orderOut` 后调 `view?.suspendAnimation()` + `branch?.suspend()`,否则 PetView/Branch 空转;`hatchIn` 重新显示时 resume。
- **单例静态引用(`sunEffectInstance`)在 `clearAll`/`dismiss` 后必须置 nil**,否则已 orderOut 的空窗口对象常驻内存。
- **常驻 timer 的回调必须轻**:任何加入 `RunLoop.main.add(.common)` 的高频 timer,其回调里禁止同步长操作/系统枚举/锁;重活降频或挪到一次性触发。

## 坐标系

- **脑(kf-core)**:y 向下、原点在**鸟所在屏**左上角、逻辑点;`Point` 指鸟窗时是左上角。鸟窗 160×160;脚到窗顶 134(`FEET_FROM_TOP`)。
- **macOS**:壳层全程 NS 坐标(原点左下),与脑的互转只在 `Behavior.swift` 的一组小函数里(`toLocal` / `toNS` / `windowOrigin` / `cgToNS`)。
  `PetView.isFlipped = true`,使 alpha 缓冲顶行 == 图像顶行,与 `hitTest` 点击穿透采样一致。`WindowTracker` 用主屏高在 NS-y 与 CG-y(左上原点)间换算。`feetOffset=26` 是脚到窗口底的基准。
- **Windows**:Win32 与窗口位置一律**物理像素**;与脑的本地逻辑点互转只在 `shell/geom.rs`(乘除缩放、加显示器原点)。
  舞台窗事件的坐标是物理像素,页面内部是 CSS 逻辑像素,舞台对坐标 `/DPR`、对尺寸直用。阈值(拖拽判定、吸附、悬空、承载面容差)都按逻辑点算,再乘缩放。

## 代码规范

遵循用户全局 CLAUDE.md(`~/.claude/CLAUDE.md`):中文注释、英文标识符、不用 emoji、函数职责单一、消除重复、命名语义化(布尔 `is/has/should`、函数动词+名词)。本仓代码已按此风格——新代码请读周围代码保持一致。

提交相关:显式 `git add <files>`,禁用 `-a` / `-A`;commit message 前缀 `[mac]` / `[win]` 标归属;细节见 `docs/DECISIONS.md §9`。
