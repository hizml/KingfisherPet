# 设计稿 · 抽脑:把两端共用的逻辑收进一个 Rust 核心(kf-core)

> 状态:**已评审拍板(2026-12-23),实施中**——WP0–WP3 已完成(2026-12-24,见 §7 进度与 §11 实测),
> 剩 WP4(Windows 壳)与 WP5(美术)。决策记录见 §9,落地时定下的契约细节见 §6.1,与原 Mac 实现的有意差异见 §12。
> 一句话:一步到位做终态——不设过渡形态、不发过渡版本;先 Mac 后 Windows;Windows 真机环境用现有的 N5105 小主机;
> 质量靠无头模拟器 + 场景回归 + 双端真机验收来保证。

## 1. 要解决的问题

同一颗"脑"现在手写了两遍,靠人工对齐:

| 逻辑 | macOS | Windows |
|---|---|---|
| 行为状态机 | `Behavior.swift`(1376 行 / 84 个方法) | `behavior.ts`(1272 行 / 84 个顶层函数) |
| 昼夜节律 | `DayRhythm.swift` | `shared.mjs` |
| 天气映射 | `WeatherService.swift` 的静态函数 | `weather.mjs` |
| 亲密度 | `Growth.swift` | `growth.mjs` |
| 局域网协议 | `LanBirds.swift` | `shared.mjs` + `lan.rs` |
| 版本比较 | `UpdateService.isNewer` | `shared.mjs` |

后果:

- 一个功能改两遍、测两遍;Windows 侧漏修是常态,「迁移只搬 UI 不搬调用」这类事故出过两次。
- 状态机本体没有任何单元测试(三套单测 212 条全在测纯函数),睡眠 / 锁屏 / 勿扰 / 代际取消这些反复出事的地方只能靠场景脚本和人工观察。
- 定时器与代际取消散在平台代码里,两端各有一套,睡眠唤醒的"补发堆积"修过多次。
- Windows 侧还在跟 WebView 较劲:窗口每被 JS 移动一次就被提到最顶,要靠周期性的 Z 序收敛补救;
  点击穿透每 33 毫秒发一次 IPC;两个 WebView 窗口的 localStorage 互不相通,状态被迫搬到 Rust,但只搬了一半。

## 2. 目标与非目标

**目标**

1. 与平台无关的决策逻辑只有一份实现、一套测试。
2. 这份逻辑可以在没有窗口、没有屏幕的环境里被测:假时钟 + 种子随机数,跑几千个虚拟小时。
3. 两端的壳只剩两件事:执行核心给的命令,把发生的事上报给核心。
4. Windows 侧由 Rust 统一驱动,WebView 只负责画(终态清单见 §10)。

**非目标(这一轮不做)**

- 不换 UI 技术栈:Mac 仍是 Swift + AppKit,Windows 仍是 Tauri + WebView2。
- 不重写窗口、图层、托盘、更新器、签名这些平台代码里与行为无关的部分。
- 不加新功能;行为参数(动作时长、权重、冷却……)迁移期间保持原值,以现有实现为准。
- 局域网的传输层(Bonjour / mdns-sd、TCP 连接)不动,只把协议编解码与判定搬进核心。

## 3. 分层

```
        ┌──────────────────── kf-core(Rust,纯逻辑,不依赖任何平台 API)────────────────────┐
        │ version · rhythm(昼夜)· weather(映射)· growth(亲密度)· lan(编解码 / 冷却 / 令牌)  │
        │ brain(行为状态机:事件进、命令出,tick 驱动,内部不持有任何定时器)                │
        └──────────────┬───────────────────────────────────────────┬───────────────────────┘
             C ABI(静态库 libkf_core.a)                      直接调用(同一个进程)
        ┌──────────────┴────────────────┐              ┌──────────┴────────────────────────┐
        │ macOS 壳                      │              │ Windows 壳                       │
        │ 执行器:动画、特效、系统通知   │              │ Rust:窗口、命中测试、状态、局域网  │
        │ AppKit 窗口 / CALayer / 托盘  │              │ WebView:只负责画                 │
        │ 自研更新器                    │              │ 更新器                            │
        └───────────────────────────────┘              └─────────────────────────────────┘
```

依赖方向只有一个:**壳依赖核心,核心不知道壳的存在**。核心的输入输出全是普通数据(数字、布尔、枚举、矩形、点)。

## 4. 仓库布局

```
kf-core/                              新 crate,与 windows/ 平级
├── Cargo.toml                        crate-type = ["staticlib", "rlib"]
├── include/kf_core.h                 C ABI 头,手写;CI 校验它与导出符号一致
└── src/
    ├── lib.rs                        C ABI 导出层:每个入口 catch_unwind,panic 不越过边界
    ├── version.rs · rhythm.rs · weather.rs · growth.rs · lan.rs     纯函数
    └── brain/
        ├── mod.rs                    Brain:状态、事件、tick → Vec<Command>
        └── sim.rs                    无头模拟器(测试与回归用)
Sources/KFCore/                        SwiftPM 的 C 目标:头文件 + 链接参数(把 libkf_core.a 链进来)
Sources/KingfisherPetCore/KFCore.swift Swift 侧薄封装:裸指针 → Swift 类型
windows/src-tauri/Cargo.toml           加一行 kf-core = { path = "../../kf-core" }
```

## 5. 已验证:Mac 端的链接方式(2026-12-23 spike)

结论:**可行**。从零 clean 构建通过,`--options runtime` 加固运行时签名有效,签名后照常运行;
产物 468 KB(链接器只从 17 MB 的 Rust 归档里取用到的目标文件)。

做法(与仓库现有 `Package.swift` 的"库 + 薄壳 + 测试 runner"结构兼容):

1. `cargo build --release --target aarch64-apple-darwin`,产物在 `kf-core/target/aarch64-apple-darwin/release/libkf_core.a`。
2. `Package.swift` 加一个 C 目标:`publicHeadersPath: "include"`(SwiftPM 自动生成 clang module),
   `linkerSettings: [.linkedLibrary("kf_core"), .unsafeFlags(["-L", <归档目录>])]`。
   路径只能走 `unsafeFlags`——根包可用;作为依赖被别的包引用时不允许(本项目用不到)。
3. 其余 Swift 目标 `import` 这个 C 目标即可。manifest 里用到 `Foundation` 要显式 `import Foundation`。

代价与注意:

- **`swift build` 之前必须先有 `libkf_core.a`**。`tools/core.sh` 把"cargo build → swift build"串起来,
  `build.sh` 与 `run_tests.sh` 都走它;只有从源码构建 Mac 版才需要本机装着 Rust,CI 发版自动处理。
- **Apple 自带的 `nm` 读不了 Rust 1.97 产出的归档**(每个目标文件报一行 `Unknown attribute kind (105)`),
  不影响链接、签名、运行,只是用 `nm` 看符号时会刷屏。
- spike 里验证过的调用形态:值进值出、结构体出参、堆串出参配 `free`、不透明指针承载有状态对象、十万次 tick。

## 6. 行为状态机的契约

```rust
enum Event { Click, DragBegin, DragEnd { at }, MoveDone { id }, CallOver, Menu(MenuAction),
             Weather(WeatherNow), Growth(GrowthState), Lan(LanEvent),
             UserSleep, UserWake, Lock, Unlock, Dnd(bool), … }

struct World { screen: Rect, ground_y: f64, bird: Point, facing_right: bool,
               perch: Option<Rect>, surface_below: Option<f64>,
               hour: u8, activity: f64, speed: f64, hidden: bool,
               growth: GrowthState, weather: Option<WeatherNow>, lan: LanState, … }

enum Command { Move { id, to, dur_ms, path: PathKind, face }, Anim(State), Face(bool), Sound(SoundKind),
               Effect { kind, at }, Hide, ShowHatch, SavePos, LayEgg, Poop, PeckScreen,
               Lan(LanAction), Growth(Gain), … }

brain.event(ev, now_ms);                       // 壳:发生了什么
for c in brain.tick(now_ms, &world) { … }      // 壳:按固定节拍推进,拿到要执行的命令
```

设计要点:

- **一个时钟**。壳按固定节拍调 `tick`(挂在主线程,30Hz;睡眠 / 隐藏 / 勿扰时不调),
  核心用 `now_ms` 自己判断"该想了没""这一阶段到点没"。核心里不出现任何定时器,
  "睡眠期间不能有待处理 timer"这条纪律从"靠人守"变成"结构上不可能违反"。
- **代际取消变成显式的命令 id**。新动作开始时核心自己作废旧命令;壳只执行最新 id 的移动。
  现在那套隐式的 `gen` 规则,变成核心里可以单测的状态转移。
- **移动是命令,不是过程**。核心说"0.6 秒飞到 (x, y),走弧线",壳负责插值和移动窗口,
  结束(或被新命令打断)后上报 `MoveDone` / `MoveCancelled`。
- **平台事实由壳喂进来**。屏幕范围、落点面、停窗矩形、勿扰、锁屏……核心不查询系统。
  贵的查询(窗口枚举)由壳按降频节拍填进 `World`,核心只消费结果。
- **坐标系**:核心统一用"y 向下、原点在鸟所在屏左上角"的逻辑点(与贴图、Windows 一致);Mac 壳负责与 NS 坐标互转。
- **随机数可注入**。核心持有一个种子化的 RNG,测试里可复现。

### 6.1 实际落地的契约(与上面草图的差异)

实现见 `kf-core/src/brain/`(`cmd.rs` 是事件与命令的全部定义)。与 §6 草图不同的几处,都是落地时定下来的:

- **命令用 `take_commands()` 取,不是 `tick` 的返回值**:C ABI 那边要分批拷进调用方的缓冲,取走即清空。
- **移动没有 `MoveDone` 上报**。脑发出 `Move { from, to, dur_ms, path }` 后按自己的时钟认定到达;
  壳用同一个 `path_point()` 插值(轨迹只有直线与贝塞尔飞行两种),模拟器也是同一个函数——"脑以为鸟在哪"与
  "窗口实际在哪"由构造保证一致。真机上用 `KF_TRACE` 追踪逐条对账(`tools/check_trace.py`:每段移动的起点必须接着上一个位置)。
- **代际取消 = `begin_action()`**:清掉进行中的等待 / 移动 / 查询 / 排程,并对壳发 `CancelMove`。
  原来散在闭包里的 `done` 回调,现在是具名续体 `HoldNext` / `MoveNext`(枚举,穷尽匹配;新增一种续体编译器会逼着写)。
- **贵的查询一问一答**:脑发 `QueryPerch` / `QueryOcclusion`(带 token),壳用 `PerchFound` / `Occlusion` 回答;
  壳 1 秒内没回答就按"没有"处理,鸟不会卡在等答案上。
- **节拍开关在脑手里**:`Brain::wants_tick()` 为假(没启动 / 系统睡眠挂起 / 勿扰中 / 隐藏着且不在串门 / 锁屏后到用户回来之前 / 拖拽中)
  时壳应当停掉执行器定时器。壳每次处理完命令问一次,不自己猜什么时候该停该起——原来"这个路径忘了 resume、那个路径忘了 suspend"
  的一类事故,从结构上没了。
- **串门回家的重试(`away`)不受 `begin_action` 取消**:原实现里它是不挂代际的 asyncAfter,进勿扰 / 被打断都打不断,鸟才会自己回来。
- **特效锚点算在核心里**(头顶符号 / 音符 / zzz / 屎 / 蛋相对鸟窗左上角的偏移):两端只负责加,不会再各写一个常数而对不上。
- **排障日志是 `&'static CStr`**:壳拿到的是裸指针、按 NUL 取长;Rust 的 `&str` 字面量没有 NUL,会一路读进相邻的日志条目(踩过)。

## 7. 工作包(一个分支,一次大版本)

| 包 | 内容 | 完成标准 |
|---|---|---|
| **WP0 地基** | kf-core crate、C ABI、SwiftPM 链接目标、`tools/core.sh`、CI 的 mac job 装 Rust;两端各调一个无足轻重的函数(诊断信息里打印核心版本) | 三套测试全绿;用户可见行为零变化 |
| **WP1 纯函数** | 版本比较、昼夜节律、天气映射与权重、亲密度、局域网编解码 / 冷却 / 代号 / 令牌判定迁入;Mac 删掉 Swift 孪生;Windows 的 `lan.rs` 改用核心 | 两端现有断言合并成一份 `cargo test`,**断言数不减** |
| **WP2 脑与模拟器** | 按 §6 实现 Brain 的全部动作(以 `Behavior.swift` 为基准逐个搬);无头模拟器 | §11 的不变量与动作覆盖测试全绿 |
| **WP3 Mac 壳** | 新增执行器承接命令;`Behavior.swift` 删除;场景回归打到新脑 | 场景回归全绿;快照正立;常驻 CPU 不高于现状 |
| **WP4 Windows 壳** | Rust 驱动一切,WebView 只渲染(§10);`behavior.ts` 等逻辑层删除 | `cargo test` / Windows target 的 `cargo check` / `tsc` / build / 渲染冒烟全过;N5105 真机验收 |
| **WP5 美术** | 调研真实翠鸟 → 新骨架与新画法 → 全部状态的帧(更高分辨率、更多帧)→ 六个主题的取舍 | 两端实机外观验收 |
| **收口** | 文档对账、双端验收清单、发版 | 验收清单逐项过 |

包与包之间不向用户发版;每个包在分支上是一个或几个可独立回看的提交。WP3 做完即可在 Mac 上整体验收,
不必等 WP4。

**进度(2026-12-24)**:

| 包 | 状态 | 落点 |
|---|---|---|
| WP0 地基 | 完成 | `kf-core/` crate + C ABI + SwiftPM 链接;`tools/core.sh`;CI 装 Rust |
| WP1 纯函数 | 完成 | 版本比较 / 昼夜节律 / 天气映射与权重 / 成长 / 局域网协议进核心;Mac 的 Swift 孪生与 Windows `lan.rs` 改走核心;两端对账用例并成 `kf-core/tests/win_parity.rs`(44 条) |
| WP2 脑与模拟器 | 完成 | `kf-core/src/brain/`(`mod.rs` 状态与 think、`act.rs` 全部动作与续体、`perch.rs` 栖窗跟随、`cmd.rs` 契约、`types.rs`、`rng.rs`、`sim.rs` 无头模拟器)+ `ffi.rs` 的脑 ABI;`tests/brain_sim.rs` 46 条(6 种子 × 2 小时长跑不变量 + 每个动作的覆盖) |
| WP3 Mac 壳 | 完成 | `Behavior.swift` 从 1376 行状态机改写为执行器(事件进 / 命令出,一个由 `wantsTick` 开关的定时器);`Growth.swift` 改成脑的门面 + 可单测的持久化纯函数;场景回归 7 项打到新脑并加追踪对账 |
| WP4 Windows 壳 | 未开始 | §10;**在此之前 Windows 仍跑自己的 `behavior.ts`,改行为要同时改脑和它** |
| WP5 美术 | 样稿阶段 | v2 三款样稿待拍板 |
| 收口 | 未开始 | 文档对账(本文件届时归档到 `history/`)、双端验收、发版 |

## 8. 风险与对策

| 风险 | 对策 |
|---|---|
| 行为回归:宠物"感觉不一样了" | 参数原值迁移;动作逐个对照 `Behavior.swift` 搬,每个动作在模拟器里有覆盖测试;Mac 的 7 个场景回归 + dev 测试菜单真机逐项过 |
| 没有"影子模式"这层真实数据兜底 | 用模拟器长时程(上千虚拟小时)补:找死锁、状态卡死、特效堆积、出屏;再加真机验收。N5105 必须在 WP4 验收前就位 |
| Rust 的 panic 越过 FFI 杀进程 | kf-core 自己的 release 配置用 `panic = "unwind"`,每个 C 入口 `catch_unwind` 返回错误码;核心内部不写会 panic 的路径(不用 `unwrap`,索引先判界)。Windows 壳的 profile 现在是 `panic = "abort"`,WP4 时一起评估 |
| 头文件与实现漂移 | CI 里比对 `include/kf_core.h` 的声明与归档导出的 `kf_*` 符号 |
| 构建链变复杂 | `tools/core.sh` 一条命令串起来;缺归档时给出明确的中文提示,而不是 undefined symbol |
| Windows 真机当时不在线 | WP0–WP3 只依赖 Mac;WP4 的真机验收等机器上线,代码与交叉检查先行 |
| 双会话并行改同一批文件 | 迁移期间冻结 `Behavior.swift` / `behavior.ts` 的功能性改动 |

## 9. 决策记录(2026-12-23)

- **一步到位做终态**。不设"先让 WebView 当执行器"的过渡形态,不发过渡版本;一个分支、一次大版本。
- **不做影子模式**(新旧两颗脑同时跑、新的只记日志随版发出)。理由同上:那是给分批上线用的兜底手段。
- **先 Mac 后 Windows**。Mac 有场景回归与快照工具,能本地闭环;Windows 等 N5105 上线做真机验收。
- **Windows 真机环境用 N5105 小主机**,不装虚拟机。需要它常驻一个桌面会话,并配一条截图回传,让 Windows 侧的改动能被看见。
- **Mac 本地构建多一步 `cargo build`**:并进 `build.sh`,只有从源码构建 Mac 版才需要本机有 Rust。
- **美术:先调研真实翠鸟,再重做**;方向是卡通、可爱。

## 10. Windows 终态清单

**Rust 接管**

- 行为:`Brain` 直接调用,不经 IPC。
- 窗口移动:原生移动时带 `SWP_NOZORDER`,不再每动一次就把自己提到最顶——从根上消掉 Z 序打架,周期性的 Z 序收敛退成兜底。
- 点击命中:光标轮询与帧 alpha 判定都在 Rust 里做,不再每 33 毫秒发一次 IPC。
- 状态持久化:设置、位置、成长、天气配置、串门冷却全部进 `%APPDATA%\KingfisherPet\settings.json`;localStorage 退出历史舞台。
- 天气抓取与映射、局域网、系统环、看门狗:收敛成一套(现在 JS 与 Rust 各有一套看门狗)。

**WebView 只剩**

- `main`:按 Rust 发来的"当前动画状态 / 朝向 / 缩放"循环换帧;收到"叫"的事件播叫声。
- `poop` / `crack`:舞台绘制,事件改由 Rust 发。
- `settings` / `update` / `about`:表单与弹窗,通过 command 读写 Rust 的状态。

**删除**:`behavior.ts`、`hittest.ts`、`shadow.ts`、`poop.ts`、`crack.ts`、`branch.ts`、`effects.ts`、`lansvc.ts`、`weathersvc.ts`、`growthsvc.ts`、`settings.ts`,
以及 `shared.mjs` / `weather.mjs` / `growth.mjs` 与它们的 `.d.mts`;`main.ts` 缩成渲染器。

## 11. 验证

- **模拟器**:假时钟 + 种子随机数。不变量:
  - 任何事件序列之后,有限时间内必有下一个决策(不死锁、不卡状态);
  - 活动特效与在途命令有上限,长跑不增长;
  - 隐藏、勿扰、锁屏、睡眠期间不发任何可见命令;
  - 位置不出屏(故意出屏的演出除外,且必然回来);
  - 上千虚拟小时无 panic。
- **动作覆盖**:每个动作在模拟器里至少被触发并完整走完一次。
- **场景回归(Mac)**:现有 7 个场景打到新脑,另补睡眠 / 锁屏 / 勿扰的组合场景。
- **真机**:Mac 用 dev 测试菜单逐项过;N5105 逐项过 `ACCEPTANCE.md`。
- **性能**:常驻 CPU 不高于现状(Mac 均值 0.9%),看门狗少一套。

**WP2 / WP3 实测(2026-12-24)**:

- 核心:`cargo test` 117 条全过(27 单元 + 46 模拟 + 44 对账)。模拟器长跑断言的不变量比 §11 多两条:
  "说不用节拍的那一拍不许产生命令"(否则壳一停表命令就丢)、"显示着的醒着的鸟必须一直要节拍"(否则壳一停表它就冻住)。
- Mac 单测:`swift run kf-tests` 172 条(成长一节改为经 Swift 包装直打真脑,走的是运行时同一条 C ABI)。
- Mac 场景回归:7 个场景全过,连跑两轮;每个场景另做追踪对账(落点在屏内、移动连续、无命令循环)。
- 真机追踪(锁屏会话里跑的,只能看日志):启动落位 / 破壳、隐藏掉出屏幕后定时器全停(勿扰中看门狗采样 CPU 0.0%)、
  再显示、系统睡眠停表与唤醒续帧,逐条与预期一致。
- **还没验的**(需要人在电脑前):拖拽与吸附、停到真实窗口上跟随、多屏、串门、实际观感与常驻 CPU 的肉眼对比。
  这是 WP3"可在 Mac 上整体验收"里欠着的部分,见 `docs/TODO.md`。

## 12. 与原 Mac 实现的有意差异

行为参数(时长、权重、冷却)逐项原值迁移;下面是逻辑上有意不一样的地方,都在代码注释里标了"与原实现的差异":

| # | 差异 | 原因 |
|---|---|---|
| 1 | 栖窗"坏判定"连击在窗口恢复后清零 | 原实现从不清零,窗口闪烁几次累计起来就被判成消失 |
| 2 | 访客飞过后,到点照常排下一个动作 | 原实现完全依赖访客停稳的回调来续上 think;回调丢了鸟就停摆 |
| 3 | 串门到家时用户锁屏 / 系统睡眠 → 等他回来再回 | 原实现只看勿扰:锁屏期间照样把鸟放出来,还会被 callOver 惊醒、解除静音接着活动 |
| 4 | 飞行途中屏幕布局变了、落点出屏 → 落地时钳回屏内 | 原实现(和脑的第一版)会停在屏外,直到下一次飞行 |
| 5 | 拍翅起伏的方向以 Mac 为准 | 原 Windows 实现与 Mac 相反(同一公式、坐标系相反);现在两端必然一致 |

**没改、但值得老板知道的一处现状**(不是这次重构引入的):启动时若天气服务带着生效中的预警,
鸟会在破壳 0.15 秒后被"预警首现"彩蛋拉去躲雨 5–9 秒——预警期间每次启动都这样,破壳动画基本看不到。
原实现相同。要不要改成"首个快照只建基线、不触发彩蛋",属于产品决定,待拍板。
