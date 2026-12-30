> 历史开发记录。当前资源、验收和构建说明见 [2.1](2.1.md)。

# 设计稿 · 抽脑:把两端共用的逻辑收进一个 Rust 核心(kf-core)

> 状态:**已评审拍板(2026-12-23),实施中**——WP0–WP3 已完成(2026-12-24);WP4(Windows 壳)代码已落地(2026-12-25),
> **真机验收未做**(测试机 离线,见 §11);WP5(美术)**搁置**(2026-12-25:三款样稿老板看后觉得不如原来的好看,美术保持现状)。
> 分支与 PR #2 先放着:老板暂时没有精力验收,`main` 保持 v1.7.29,不发版。决策记录见 §9,落地时定下的契约细节见 §6.1,
> 与原 Mac 实现的有意差异见 §12,Windows 壳落地时定下的做法见 §13。
> 一句话:一步到位做终态——不设过渡形态、不发过渡版本;先 Mac 后 Windows;Windows 真机环境用现有的 Windows 测试机;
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
| **WP4 Windows 壳** | Rust 驱动一切,WebView 只渲染(§10);`behavior.ts` 等逻辑层删除 | `cargo test` / Windows target 的 `cargo check` / `tsc` / build / 渲染冒烟全过;测试机 真机验收 |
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
| WP4 Windows 壳 | 代码完成,真机验收未做 | `windows/src-tauri/src/shell/`:Rust 壳线程接管行为(执行器 / 输入 / 持久化 / 天气 / 屎监测),页面缩成渲染器与表单;壳的单测 87 条(假平台)、Windows 目标交叉编译零警告、页面测试 13 条(边界 5 + Rust↔页面契约 8)、构建与渲染冒烟全过(update / settings 直接渲染,主窗与两个舞台页带 Tauri 桩);这几样 CI 的 `windows-check` 已在真的 Windows runner 上跑过一遍全过。**没在真 Windows 桌面上跑过** |
| WP5 美术 | 搁置 | 2026-12-25 v2 三款样稿(描边贴纸 / 软萌奶油 / Q 版像素)给老板看过,原话"都太丑了,还不如原来的好看"。美术保持现状;没有他认可的新方向之前不再出样稿 |
| 收口 | 等老板有空验收 | 双端真机验收、发版(本文件届时归档到 `history/`)。2026-12-25 老板说暂时没有精力测试:分支与 PR #2 先放着,`main` 保持 v1.7.29 |

## 8. 风险与对策

| 风险 | 对策 |
|---|---|
| 行为回归:宠物"感觉不一样了" | 参数原值迁移;动作逐个对照 `Behavior.swift` 搬,每个动作在模拟器里有覆盖测试;Mac 的 7 个场景回归 + dev 测试菜单真机逐项过 |
| 没有"影子模式"这层真实数据兜底 | 用模拟器长时程(上千虚拟小时)补:找死锁、状态卡死、特效堆积、出屏;再加真机验收。测试机 必须在 WP4 验收前就位 |
| Rust 的 panic 越过 FFI 杀进程 | kf-core 自己的 release 配置用 `panic = "unwind"`,每个 C 入口 `catch_unwind` 返回错误码;核心内部不写会 panic 的路径(不用 `unwrap`,索引先判界)。Windows 壳的 profile 现在是 `panic = "abort"`,WP4 时一起评估 |
| 头文件与实现漂移 | CI 里比对 `include/kf_core.h` 的声明与归档导出的 `kf_*` 符号 |
| 构建链变复杂 | `tools/core.sh` 一条命令串起来;缺归档时给出明确的中文提示,而不是 undefined symbol |
| Windows 真机当时不在线 | WP0–WP3 只依赖 Mac;WP4 的真机验收等机器上线,代码与交叉检查先行 |
| 双会话并行改同一批文件 | 迁移期间冻结 `Behavior.swift` / `behavior.ts` 的功能性改动 |

## 9. 决策记录(2026-12-23)

- **一步到位做终态**。不设"先让 WebView 当执行器"的过渡形态,不发过渡版本;一个分支、一次大版本。
- **不做影子模式**(新旧两颗脑同时跑、新的只记日志随版发出)。理由同上:那是给分批上线用的兜底手段。
- **先 Mac 后 Windows**。Mac 有场景回归与快照工具,能本地闭环;Windows 等 测试机 上线做真机验收。
- **Windows 真机环境用 Windows 测试机**,不装虚拟机。需要它常驻一个桌面会话,并配一条截图回传,让 Windows 侧的改动能被看见。
- **Mac 本地构建多一步 `cargo build`**:并进 `build.sh`,只有从源码构建 Mac 版才需要本机有 Rust。
- **美术:先调研真实翠鸟,再重做**;方向是卡通、可爱。

## 10. Windows 终态清单

2026-12-25 代码全部落地(真机验收未做,见 §11)。逐项对照:

**Rust 接管**

- [x] 行为:`Brain` 直接调用,不经 IPC。壳线程独占它,别的线程只塞消息。
- [x] 窗口移动:原生 `SetWindowPos` 带 `SWP_NOZORDER | SWP_NOACTIVATE`,不再每动一次就把自己提到最顶;周期性的 Z 序收敛退成兜底。
- [x] 点击命中:光标轮询与实体判定都在壳线程里(每拍一次 `GetCursorPos` + `GetAsyncKeyState`),不再发 IPC;
      每帧的实体格由素材管线生成 `hit.bin`、编译期嵌进二进制。**拖拽也搬进了壳**(原来在页面里用 Pointer Events)。
- [x] 状态持久化:设置、位置、成长、天气配置、串门冷却、时刻覆盖全部进 `%APPDATA%\KingfisherPet\settings.json`;
      localStorage 退出历史舞台(老版本的数据首次启动时迁入,只搬一次)。
- [x] 天气抓取与映射、局域网、系统环、看门狗:收敛成一套(JS 看门狗与"心跳丢失重载主窗"那一层删了)。
      查版本与比较、屎的承载面监测(原来在舞台页里轮询)也搬进了壳。

**WebView 只剩**

- [x] `main`:按 `anim` / `face` 换帧;`sound` / `mute` / `media` 出声。只留更新流程的编排(更新插件在页面这一侧)。
- [x] `poop` / `crack`:舞台绘制,事件由 Rust 发、定向发。
- [x] `settings` / `update` / `about`:表单与弹窗,通过 command 读写 Rust 的状态。

**删除**:`behavior.ts`、`hittest.ts`、`shadow.ts`、`poop.ts`、`crack.ts`、`branch.ts`、`effects.ts`、`lansvc.ts`、`weathersvc.ts`、`growthsvc.ts`、`settings.ts`、`theme.ts`,
以及 `shared.mjs` / `weather.mjs` / `growth.mjs` 与它们的 `.d.mts` 和五个 `tests/*.test.mjs`;`main.ts` 缩成渲染器(572 行 → 302 行)。
页面目录只剩 `main.ts` / `sprite.ts` / `audio.ts` / `log.ts`,`npm test` 守着"页面里不许再长出这些"。

## 11. 验证

- **模拟器**:假时钟 + 种子随机数。不变量:
  - 任何事件序列之后,有限时间内必有下一个决策(不死锁、不卡状态);
  - 活动特效与在途命令有上限,长跑不增长;
  - 隐藏、勿扰、锁屏、睡眠期间不发任何可见命令;
  - 位置不出屏(故意出屏的演出除外,且必然回来);
  - 上千虚拟小时无 panic。
- **动作覆盖**:每个动作在模拟器里至少被触发并完整走完一次。
- **场景回归(Mac)**:现有 7 个场景打到新脑,另补睡眠 / 锁屏 / 勿扰的组合场景。
- **真机**:Mac 用 dev 测试菜单逐项过;测试机 逐项过 `ACCEPTANCE.md`。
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

**WP4 实测(2026-12-25,全部在 Mac 上做的)**:

- Windows 壳单测:`cd windows/src-tauri && cargo test` 87 条全过。除 `win.rs` 外的壳都不碰 Win32,用假平台与脚本化的等待器验:
  命令 → 动作的映射、坐标换算、命中与拖拽、主循环的节拍、舞台没就绪时的补发、设置文件与迁移、天气、屎的承载面监测、舞台包围盒。
  其中埋在二进制里的六个 `hit.bin` 都被解析器原样读回,并有一条守着"嵌进去的 = 磁盘上那份"。
- Windows 目标交叉编译(`cargo check --target x86_64-pc-windows-gnu --all-targets`,debug 与 release):零错误零警告。
  **交叉编译过只证明 Windows 那层能编出来,不算跑过。**
- Rust↔页面契约(`npm test`,8 条):读两边源码,核事件名、命令名、载荷键——25 个 Rust 事件、35 个页面监听、12 个命令、11 处载荷键,
  两个方向都对得上。四种故意制造的不一致都被抓住。
- 页面渲染冒烟:update 七项、settings 五控件直接渲染;主窗渲染器 49 项、特效舞台 33 项、裂纹舞台 9 项带 Tauri 桩演了一遍(主窗那 49 项里有整条手动检查更新的流程),
  连跑六次全绿。故意弄死页面、让处理函数抛错、漏挂监听,三种都被抓住。
- CI(`lint.yml` 的 `windows-check`,PR #2,真的 Windows runner + MSVC):这 87 条壳单测、kf-core 117 条、页面测试 13 条、
  渲染冒烟 91 项全部跑过且全过,编译零警告。这证明的是"Windows 目标上编得出来、逻辑测试过",**不是**"在 Windows 桌面上跑过"。
  (第一轮红过一次:冒烟脚本在 Windows 上打印中文时编码崩了,本地 macOS 测不出来;已修。)
- **全没验的:在真 Windows 桌面上跑起来。** Win32 调用本身(`SetWindowPos` 的标志、`MonitorFromWindow`、`GetAsyncKeyState`)、
  Tauri 从非主线程发事件 / 移窗 / 建窗的行为、WebView2 从隐藏恢复后的渲染、托盘——这些只有真机能证明。
  清单在 `docs/TESTING.md「Windows 真机」`,测试机 上线后逐项过。**在此之前不要发 Windows 版。**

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
原实现相同。要不要改成"首个快照只建基线、不触发彩蛋"——**老板 2026-12-25 拍板:不改**,保持原样(下雨天一打开就能看到躲雨)。

## 13. Windows 壳落地时定下的做法

原则只有一条:**Windows 壳和 Mac 壳是同一颗脑的两个执行器,逐条对应**(节拍开关、移动插值、查询回答、舞台指令、
"跟鸟走"的特效锚点都一样)。原 Windows 实现里与 Mac 不一致的地方(拖拽中也开始动作、屎的落点、访客皮肤的处理……)
随 `behavior.ts` 的删除一并消失——不是逐个改的,是"只剩一份"的自然结果。

**结构**

- **壳线程独占 `Shell`**(`windows/src-tauri/src/shell/mod.rs`)。托盘菜单、系统环、局域网读线程、天气线程、设置窗
  一律经 `ShellHandle` 塞消息,绝不跨线程抢它的锁——壳线程会调 `SetWindowPos`,那要等主线程处理消息;
  主线程若反过来等壳的锁就死锁。主线程只跑 Tauri 事件循环;同步命令里不许联网或等任何东西(`update_check` 放 `spawn_blocking`)。
- **`Platform` 是壳唯一的系统出口**(取事实、移窗、穿透、发事件、显窗、查窗口)。`win.rs` 是它唯一的真实实现,
  薄到只有 Win32 调用;所以壳的其余逻辑都能在 Mac 上用假平台单测(`shell/tests.rs`),连主循环都是(脚本化的等待器)。
- **主循环的节拍完全听脑的**(`runtime.rs`):`wants_tick()` 说停就无限期等消息,说 33 / 16 毫秒就等到点。
  光标轮询(命中与拖拽)搭在同一个节拍上,所以"隐藏 / 锁屏 / 勿扰"时一个定时器都不剩。

**与原 Windows 实现不同、值得知道的**

| # | 做法 | 为什么 |
|---|---|---|
| 1 | 鸟窗移动带 `SWP_NOZORDER`,从壳线程直接 `SetWindowPos` | 以前每次移动都经 tauri 的 `setPosition`,窗口每动一次就把自己提到最顶,要靠周期收敛补救;现在层级根本不动 |
| 2 | 拖拽在壳里:`GetAsyncKeyState` 轮询左键 + 光标 | 不依赖窗口收到鼠标消息(穿透模式下 WebView 收不到),拖拽全程由壳自己看着光标与左键 |
| 3 | 命中用素材管线生成的 80×80 实体格(`hit.bin`),编译期 `include_bytes!` 嵌进二进制 | Rust 不解码 PNG;前端资源在生产包里是嵌进程序的,运行时磁盘上没有它可读(开发时读得到——"开发对、发布坏")。阈值仍是 alpha > 16,按序列各帧取并集 |
| 4 | 舞台窗启动时就去建;建好之前发往舞台的事件会丢,按事件分三类 | 建窗与握手是异步的(几百毫秒)。阴影 / 树枝:就绪之前不记"已发"缓存,就绪后那一拍补发(记了缓存 = 鸟不动就永远没阴影);裂纹是累积式的:记下来等就绪后按序补发(旧实现是等握手的,第一下不能丢);屎与特效是一次性的,丢了不补 |
| 5 | 事件一律定向发(`Platform` 接口上只有 `emit_to`),阴影 / 树枝变了才发 | 广播会落到每一个 WebView 里(主窗、两个舞台、设置窗、弹窗);以前阴影每秒约 20 次不管变没变。真要每个窗口都知道的只有 `theme` 与 `lang` |
| 6 | 屎的承载面监测在壳里:每秒看一眼承载窗口,连续 3 次不在才重落,只重落一次 | 以前在舞台页的 JS 里每 350 毫秒一跳、三跳查一次 Rust 的命令;新落点找原落点下方最近的表面(原实现的找法有笔误,实际总是掉 600 像素) |
| 7 | 脑的时钟抹平"系统睡过一觉"(`clock.rs`) | `GetTickCount64` 把睡眠时间算进去,唤醒瞬间钟跳几小时,脑会以为所有待办都到期了;抹平后和 Mac 的时钟一个行为 |
| 8 | 状态全在 `settings.json`;老版本的 localStorage 首次启动时由页面全量交给 Rust 迁移,只搬一次 | 页面不再持有任何状态,两个 WebView 的存储互不相通的老问题随之消失。**代价**:升级后的第一次启动出生在右下角而不是上次的位置(迁移发生在壳启动之后);第二次起恢复 |
| 9 | 查版本与比较在 Rust(`update_check`),页面只管弹窗与走更新插件;Rust 取不到报文时页面用自己的网络栈兜底运输 | 版本比较只有核心那一份。Rust 的 HTTP 库只读系统代理的"手动代理服务器",不执行"自动配置脚本"(PAC),PAC 下等于直连;WebView2 的网络栈认。所以页面先问 Rust,取不到再自己取回报文交给 Rust 解析(判断仍只有一份)。更新插件自己下载包时仍有同样的限制:PAC 下下载会失败,回退浏览器 |
| 10 | 页面权限收回移窗 / 穿透 / 设尺寸 / 隐藏(`capabilities/default.json`) | 页面只是渲染器与表单;`npm test` 另外从源码上守着这条边界 |
| 11 | 看门狗只剩 Rust 一套(15 秒),自愈项一条没少 | 页面的看门狗随 `behavior.ts` 删了。Rust 这套:壳线程 5 秒没跑一拍 → 熔断;鸟醒着却没有待办 60 秒 → 熔断;卡隐身自愈;尺寸对账;出屏找回;主窗渲染器心跳丢失 120 秒 → 重载页面(只在它该活着时判);泄漏窗清理 |
| 12 | Rust↔页面的名字由测试对账(`windows/tests/contract.test.mjs`) | 两边只要有一个字母对不上,页面不报错、只是永远不动;假平台的单测查不出,Mac 上又没有真机。读两边源码逐个名字核,动态拼的名字一律不许 |
| 13 | 页面渲染冒烟带 Tauri 桩(`tools/render_smoke_stub.js`) | 主窗与两个舞台页离开 Tauri 一步走不了,原来的冒烟根本没碰它们。伪造 `__TAURI_INTERNALS__`,把 Rust 会发的事件演一遍——证"页面逻辑活",不证真实渲染节奏(headless 的虚拟时间不出合成帧) |

**核对文档时发现并修掉的(2026-12-25,写完上面的表回头对着代码逐条核的结果)**:

- 启动那一拍的阴影发给了还不存在的舞台,却记进了"已发"缓存——鸟不动就永远没阴影(表里第 4 行原来写的"每拍补发"并不成立);
- 裂纹舞台的第一次啄击被丢掉:旧实现等握手完才发,重写时变成了"没就绪就丢",是行为回退;
- 看门狗从两层收敛成一层时,漏掉了"主窗心跳丢失 → 重载页面"与"泄漏窗清理"两条自愈,`assert_z` 的注释把层级方向写反了;
- `poop-redrop`、`stage-origin`、`settings`、`check-update` 等九处只有一个窗口在听的事件走了广播;舞台页里还留着没人发的
  `stage-ping` 探针;`lan.rs` 里有个已经不发事件的 `emit_event`;`Platform` 接口上留着一个壳从不该用的广播方法。

教训:文档里每一句"做到了"都要回代码里指着那一行核一遍,核不上的要么改文档、要么改代码——这次全是代码的问题。

**真机验收时要重点看的(单测证明不了的)**:`SetWindowPos` 的标志位是否如预期不抢焦点、不动层级;壳线程跨线程移窗时主线程不卡;
舞台握手在真机上是否稳定(`kf.log` 的 `stage: poop 就绪`);命中掩码的手感(2 点一格够不够细);
WebView2 从隐藏恢复后的第一帧;高 DPI(125% / 150%)下全链坐标。
