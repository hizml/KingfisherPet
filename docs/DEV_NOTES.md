# 翡 · KingfisherPet 开发备忘

> 这份文件记录在本机之外也能续上的项目知识:环境、构建、素材、架构、存储、如何扩展。
> (随仓库走,换机器 clone 即可继续。)
>
> 配套文档:[DECISIONS.md](DECISIONS.md)(已拍板的决策与工程纪律)、[PITFALLS.md](PITFALLS.md)(踩坑档案)、
> [TESTING.md](TESTING.md)(测试)、[ACCEPTANCE.md](ACCEPTANCE.md)(验收清单)、[TODO.md](TODO.md)(待办)、
> [PERFORMANCE.md](PERFORMANCE.md)(常驻资源占用)、[PLAN-kf-core.md](PLAN-kf-core.md)(抽脑设计稿,评审中)。
> 跨文件才能看出来的不变量在根目录 [CLAUDE.md](../CLAUDE.md)。

## 环境

- **Mac**:macOS 13+(开发机为 Apple Silicon / macOS 26)。Swift 命令行工具即可(SwiftPM + AppKit,不需要完整 Xcode);
  打包签名用到 `codesign` / `sips` / `iconutil` / `security`,公证用到 `xcrun notarytool`。
- **Windows**:Tauri 2(Rust 后端 + WebView2 前端)。出安装包需要 Windows 机器 + MSVC 工具链 + Node + Rust;
  官方安装包一律由 CI(`release.yml`)产出。Mac 上只做交叉编译检查和单元测试,不打安装包。
- **Python 3 + Pillow(+ numpy)**:只在生成素材时用到;仓库已带产物,可以不装。
- 工具的非交互 shell 里 `npm` / `cargo` 可能不在 PATH,显式 `export PATH` 后再跑。

## 构建 / 运行

### Mac(原生版)

```bash
./build.sh                                       # release 编译 → 组装 build/KingfisherPet.app → 签名 → 关旧实例并启动
KF_NO_LAUNCH=1 ./build.sh                        # 只打包不启动(run_tests.sh 就是这么用的)
bash tools/core.sh                               # 只编 kf-core 静态库(build.sh / run_tests.sh 会自己调)
swift build -c release --product KingfisherPet   # 只编译(不会重编 kf-core:改了 Rust 先跑上一行,否则链的是旧归档)
swift run kf-tests                               # Mac 纯逻辑单测
(cd kf-core && cargo test)                       # 核心单测 + 脑模拟器 + 两端对账用例(117 条)
./tools/run_tests.sh                             # 场景回归(自己会先打包)
./tools/dev.sh                                   # 带测试菜单启动(先 ./build.sh)
```

`build.sh` 干的事:
1. `tools/core.sh`:把 `kf-core/` 编成 `aarch64-apple-darwin` 静态库(源码没变则跳过;所以本机要有 Rust 工具链)
2. `swift build -c release --product KingfisherPet`
3. 组装 `.app`:
   - `Contents/MacOS`(可执行文件)
   - `Contents/Resources/Sprites/<theme>/`:每个主题一个子目录,放 png + `sprites.json` + `colors.json`
     (检查图 `contact.png` 不进包)
   - `Contents/Resources/peep_*.wav`(4 种叫声)
   - `Contents/Resources/AppIcon.icns`(由 `flat/idle_0` 经 iconutil 生成)
   - `Contents/Info.plist`:`LSUIElement=true` 不占 Dock;版本号取 `git describe --tags`(tag 即版本,不手改)
4. 签名,三级择优:钥匙串里有 Developer ID 证书 → 正式签名(`--options runtime --timestamp`);
   没有 → 自签 `KingfisherPet Dev`;再没有 → ad-hoc。自签证书的意义是签名稳定,辅助功能授权不随升级失效。
5. 可选公证:`KF_NOTARIZE=1` 且 `APPLE_ID` / `APPLE_PASSWORD` / `APPLE_TEAM_ID` 齐备时走 CI 同款流程。
6. 启动(除非设了 `KF_NO_LAUNCH`)。

本地化是 `Sources/KingfisherPetCore/Language.swift` 里的运行时字典,仓库没有 `.lproj` 文件。

### Windows(Tauri 版)

```bash
cd windows
npm install
npm test                                     # 纯逻辑单测
npm run build                                # tsc --noEmit + vite build → windows/dist
npm run tauri dev                            # 调试运行(需要在 Windows 机器上)
cd src-tauri
cargo test                                   # Rust 单测
cargo check --target x86_64-pc-windows-gnu   # 在 Mac 上验证 cfg(windows) 代码能编译(必跑)
```

- 安装包(NSIS `setup.exe`、MSI ×2、updater 产物 `latest.json` + 签名)由 CI 的 `release.yml` 产出。
- **版本号三处必须一致**:`windows/src-tauri/tauri.conf.json`、`windows/package.json`、`windows/src-tauri/Cargo.toml`。CI 有一致性门。
- 改过任何 `.html` 内联脚本后跑一次 `npm run build` 和 `bash tools/render_smoke.sh`(`tsc` 不查 html)。
- 测试菜单:`KF_DEV_MENU=1` 环境变量下启动(PowerShell:`$env:KF_DEV_MENU="1"; & "…\KingfisherPet.exe"`)。
  从资源管理器启动的安装包永远没有这个变量,菜单不会出现。
- 排障入口:关于窗 →「诊断信息」(Rust 生成 Win32 侧报告 + 追加 WebView 侧数据,用记事本打开);日志在
  `%APPDATA%\KingfisherPet\kf.log`。

## 目录结构

```
KingfisherPet/
├── CLAUDE.md                       # 给 AI 协作者的入口:不变量与承重知识
├── Package.swift                   # SwiftPM:KingfisherPetCore(库)+ KingfisherPet(薄壳)+ kf-tests(单测 runner)
├── kf-core/                        # 共享核心(Rust crate):行为状态机"脑"+ 两端共用的纯函数 + C ABI
│   ├── src/brain/                  # 脑:事件进、命令出;sim.rs 是无头模拟器
│   ├── src/{growth,lan,rhythm,version,weather}.rs   # 成长 / 局域网协议 / 昼夜节律 / 版本比较 / 天气映射
│   ├── ffi/include/kf_core.h       # C ABI 头文件(两端壳都经由它调用;check_ffi.sh 核对它与实现一致)
│   └── tests/                      # brain_sim.rs(模拟器)+ win_parity.rs(两端对账用例)
├── build.sh                        # Mac:编译(先编 kf-core)+ 打包 + 签名 + 启动
├── docs/                           # 开发备忘 / 决策 / 踩坑 / 测试 / 验收 / 待办;history/ 是归档
├── tools/
│   ├── gen_sprites.py              # 生成 6 主题素材、sprites.json、colors.json、4 种叫声
│   ├── core.sh                     # 把 kf-core 编成 Mac 静态库(build.sh / run_tests.sh 会调;直接 swift build 前要手动跑)
│   ├── check_ffi.sh                # 核对 kf_core.h 的声明与归档导出一致
│   ├── run_tests.sh                # Mac 场景回归(每个场景另做追踪对账)
│   ├── check_trace.py              # KF_TRACE 追踪对账:移动连续、落点在屏内
│   ├── render_smoke.sh             # Windows 页面渲染冒烟
│   ├── dev.sh                      # Mac 带测试菜单启动
│   └── certs/                      # Apple G2 中介证书(公开物),CI 与本机签名都要
├── Resources/
│   ├── Sprites/<theme>/            # 6 个主题:各状态帧 png + sprites.json + colors.json
│   └── peep_0..3.wav
├── Sources/
│   ├── KingfisherPet/main.swift    # 入口薄壳
│   └── KingfisherPetCore/          # 全部实现(25 个文件,见「架构 · macOS」)
├── Tests/KingfisherPetTests/       # Mac 纯逻辑单测
├── windows/                        # Windows 版(Tauri 2)
│   ├── index.html                  # 鸟主窗
│   ├── poop.html                   # 舞台窗:阴影 / 树枝 / 屎 / 特效 / 访客鸟
│   ├── crack.html                  # 裂纹窗
│   ├── settings.html               # 设置窗
│   ├── update.html                 # 弹窗:检查更新 / 引导 / 关于 / 下载进度
│   ├── src/                        # 前端 TS(+ 三个 .mjs 纯函数模块)
│   ├── tests/                      # 纯逻辑单测(node --test)
│   ├── public/Sprites/             # 素材镜像,由 gen_sprites.py 自动同步,不要手拷
│   └── src-tauri/                  # Rust 后端(src/、capabilities/、icons/、tauri.conf.json)
└── .github/workflows/              # lint.yml(推送检查)、release.yml(发版)
```

## 素材生成

```bash
python3 -m venv .venv && .venv/bin/pip install pillow numpy   # numpy 是程序化色检依赖;缺它 ink 主题中途崩且镜像不执行=双树不一致
.venv/bin/python tools/gen_sprites.py
```

- 输出 `Resources/Sprites/<theme>/*.png`(各状态帧,256×256 透明,4× 超采样抗锯齿)——**每个主题一个子目录**
- 输出 `Resources/Sprites/<theme>/sprites.json`(序列与帧率,所有主题序列一致,只是帧内容不同)
- 输出 `Resources/Sprites/<theme>/colors.json`(特效颜色:屎 / zzz / 音符 / 太阳 / 水花 / 裂纹,随主题走)
- 输出 `Resources/Sprites/<theme>/{shadow,branch}.png`(阴影 / 树枝贴图)
- 输出 `Resources/peep_0..3.wav`(4 种叫声:短啾 / 长颤 / 低咕 / 兴奋,代码合成,不随主题)
- 每个主题输出一张 `contact.png` 检查图(不进包)
- **自动镜像到 `windows/public/Sprites/`**(Windows 打包时从那里取)——这是为了消除手动拷贝造成的双树漂移

**主题架构**(`gen_sprites.py`):
- `BASE_PALETTE` / `THEME_PALETTES`:调色板(flat 用基础色,其余主题覆盖部分色)
- `draw_kingfisher()` / `draw_egg()`:几何绘制对所有主题一致,只通过 `pal`(调色板)取色
- 后处理器 `post_*()`:作用在 flat 成品帧上做风格转换
  - `clay`(粘土)、`pixel`(像素)、`neon`(霓虹)、`ink`(水墨)、`watercolor`(水彩)
- 主题清单见 `THEME_NAMES`(id + 中文名)。
- **加新主题要登记的地方**:`gen_sprites.py` 的 `THEME_PALETTES` / `POSTPROCESSORS` / `THEME_NAMES` 三处 → 重跑生成 →
  Mac 的 `SpriteLibrary.themes` → Windows 的 `settings.html`(`NAMES`)、`src-tauri/src/lib.rs`(`themes` 数组与 `match`)、
  `shared.mjs` 的 `LAN_THEMES`(访客皮肤白名单)。

改美术 = 改 `tools/gen_sprites.py` 的 `draw_kingfisher()`、调色板或后处理器后重跑,再 `./build.sh`。
两端的渲染都由 `sprites.json` 驱动,帧名对上即可;给已有状态**加帧**只改数据,不需要改代码。

## 架构

### 总览:一颗脑,两个壳

与平台无关的决策逻辑在 **`kf-core/`(Rust crate)** 里,两端共用一份:行为状态机("脑")、昼夜节律、天气映射与权重、
成长规则、局域网协议、版本比较。设计、契约与落地差异见 [PLAN-kf-core.md](PLAN-kf-core.md)(§6.1 是实际的契约)。

**现状(迁移中,一步到位)**:Mac 端已经整体接上脑——`Behavior.swift` 只是执行器。
Windows 端目前只有纯函数与局域网协议走了核心,**行为仍是它自己的 `src/behavior.ts`**,要等 WP4(Rust 驱动一切)才接脑。
所以在 WP4 完成之前:**改行为 = 改 `kf-core/src/brain/` + 改 `behavior.ts`,两端各验一遍**;改纯函数只改核心一处。

| 能力 | macOS(`Sources/KingfisherPetCore/`) | Windows(`windows/`) |
|---|---|---|
| 行为状态机 | **kf-core 的脑**;`Behavior.swift` 是执行器(事件进 / 命令出) | `src/behavior.ts`(WP4 前仍是独立实现;之后同样接脑) |
| 渲染与点击穿透 | `PetView` / `PetWindowController`(CALayer 逐帧) | `index.html` + `main.ts`(`<img>` 逐帧)+ `hittest.ts` |
| 窗口与栖窗探测 | `WindowTracker`(CGWindowList) | `src-tauri/src/windows.rs`(Win32 枚举) |
| 特效与覆盖层 | `Effects` / `PoopController` / `CrackController` / `ShadowController` / `BranchController` | `poop.html` 舞台窗 + `crack.html`;`src/effects.ts` 等负责发事件 |
| 访客与孵化演出 | `VisitorService` | `poop.html` 里的 visitor / child 演出 |
| 勿扰 / 睡眠 / 锁屏 | `DndMonitor` + AppDelegate 的睡眠与锁屏通知 | `src-tauri/src/system.rs`(2 秒系统环) |
| 天气 | `WeatherService.swift` | `src/weathersvc.ts` + `weather.mjs` |
| 昼夜节律 | **kf-core** `rhythm.rs`(`DayRhythm.swift` 只是包装) | `shared.mjs`(`dayFactors` / `thinkBands` / `napSeconds`;WP4 时删) |
| 成长 | **kf-core**(规则在 `growth.rs`,状态归脑);`Growth.swift` 是门面 + 持久化 | `src/growthsvc.ts` + `growth.mjs`(WP4 时删) |
| 局域网 | `LanBirds.swift`(Bonjour + TCP;编解码走 **kf-core** `lan.rs`) | `src-tauri/src/lan.rs`(mdns-sd + TCP,编解码走 **kf-core**)+ `src/lansvc.ts` + `shared.mjs` |
| 更新 | `UpdateService.swift`(自研)+ `KFDialog` | `main.ts` + `update.html` + Tauri updater 插件 |
| 弹窗 | `KFDialog`(自绘,同窗变形) | `update.html`(自绘,query 驱动) |
| 设置 | `Settings.swift`(单例 + 设置窗口) | `settings.html` + `src/settings.ts` |
| 托盘菜单 | AppDelegate(`NSStatusItem`) | `src-tauri/src/lib.rs`(`build_menu`) |
| 看门狗 | `WatchdogService` | `main.ts` 的 JS 看门狗 + `lib.rs` 的 Rust 看门狗 |
| 纯函数 | 版本比较、天气映射、昼夜节律、成长、局域网协议都在 **kf-core** | 同左(已接的:`lan.rs`;其余 WP4 时接) |

### 共享核心 kf-core(Rust)

`kf-core/` 是 `staticlib + rlib` 的 crate,只依赖 `serde_json`;没有平台 API、没有定时器、不 `unwrap`(不 panic)。

- **脑**(`src/brain/`):`Brain::event(ev, now, world)` 报告发生了什么,`Brain::tick(now, world)` 按节拍推进,
  `Brain::take_commands()` 取走它要壳做的事。脑不查系统——屏幕、鸟的位置、鼠标、设置由壳在 `World` 里喂;
  贵的查询(枚举窗口)脑发 `QueryPerch` / `QueryOcclusion`,壳用事件回答,1 秒没回答按"没有"处理。
- **节拍开关**:`Brain::wants_tick()` 为假时壳必须停掉执行器定时器(零空转)。壳每次处理完命令问一次。
- **坐标系**:y 向下、原点在鸟所在屏左上角、逻辑点;`Point` 表示鸟窗时指左上角。Mac 壳负责与 NS 坐标互转。
- **随机数**:种子化(xoshiro256**),同样的种子 + 同样的事件序列 = 同样的行为链;模拟器与测试靠它复现。
- **C ABI**(`ffi.rs` + `ffi/include/kf_core.h`):Mac 经 SwiftPM 的 C 目标 `CKFCore` 链接静态库,Swift 侧包装在 `KFCore.swift`
  (`KFCore.Brain` 是句柄,`KFCore.Command` / `BrainEvent` 是枚举)。Windows 直接当 Rust 依赖用,不走 C ABI。
  枚举的整数编码"声明顺序即协议",新增只能追加;`tools/check_ffi.sh` 核对头文件与导出一致。
- **构建**:`tools/core.sh` 编出 `kf-core/target/aarch64-apple-darwin/release/libkf_core.a`;`build.sh` 与 `run_tests.sh` 会调它。
  **直接敲 `swift build` / `swift run` 不会重编核心**——改了 Rust 先跑 `bash tools/core.sh`,否则链的是旧归档、改动静默不生效。
- **模拟器**(`brain/sim.rs`):假时钟 + 假桌面 + 会回答查询的假壳,用与真实壳相同的方式驱动脑。
  `tests/brain_sim.rs` 用它跑长时程不变量与每个动作的覆盖。
- **排障**:`KF_TRACE=1` 启动 Mac 版,执行器把脑进出的每条事件 / 命令、节拍开关记进 `/tmp/kf_debug.log`;
  `tools/check_trace.py <日志> <起始行>` 回放对账。

### macOS(Swift + AppKit)

入口是薄壳 `Sources/KingfisherPet/main.swift`,实现全在 core 库 `Sources/KingfisherPetCore/`
(拆分是为了 `kf-tests` 能链接 core 做单测:executable 依赖 executable 会双 main 撞链接)。`AppDelegate` 装配所有子系统:

| 文件 | 职责 |
|---|---|
| `KingfisherPetApp.swift` | AppDelegate:装配、状态栏菜单、设置窗口托管、睡眠 / 锁屏通知、场景测试(`runTestScenario`)、测试菜单 |
| `PetWindowController` / `PetView` | 透明置顶窗口;CALayer 逐帧动画;按 alpha 重写 `hitTest` 做点击穿透;鼠标拖拽 |
| `Behavior.swift` | 执行器:把平台事实翻成 `KFCore.World`,把脑的命令翻成窗口移动 / 贴图 / 特效 / 舞台动作;对外的状态读取与事件入口 |
| `KFCore.swift` | kf-core 的 Swift 包装:纯函数(`KFCore.xxx`)与脑(`KFCore.Brain` / `Command` / `BrainEvent`) |
| `SpriteLibrary` / `ThemeColors` | 按主题加载 png / sprites.json / colors.json;叫声;主题切换广播 |
| `WindowTracker` | CGWindowList 找普通窗口上沿(停靠 / 落屎 / 遮挡检测),无状态 |
| `Effects` | 短命特效窗:水花 / 音符 / zzz / 鸟屎 / 太阳 / 雨幕 / 雪幕 / 心情符号 |
| `PoopController` / `CrackController` / `ShadowController` / `BranchController` | 四个常驻透明 click-through 覆盖层,跟随鸟所在屏 |
| `VisitorService` | 访客鸟、孵化小鸟、绕飞演出(池化窗口) |
| `DndMonitor` | 勿扰:全屏应用检测(AX)、系统放音检测、辅助功能授权状态 |
| `WeatherService` / `DayRhythm` / `Growth` | 天气联动(映射与权重走核心)、昼夜节律(核心的包装)、成长门面(状态归脑,这里只管持久化与广播) |
| `LanBirds` | 局域网小鸟:Bonjour 发现、TCP、协议编解码、配对状态 |
| `UpdateService` / `KFDialog` / `ProgressWin` | 自研更新器;自绘弹窗(支持同窗变形);进度窗(现在只有测试菜单的样例在用) |
| `WatchdogService` | 15 秒巡检:CPU / 内存采样、卡死熔断、自我重启 |
| `Settings` / `Language` | 设置单例(UserDefaults + 通知)与设置窗口;运行时双语字典 |

关键实现点:
- **透明置顶**:`NSWindow` borderless + `isOpaque=false` + `backgroundColor=.clear` + `level=statusBar+1`,
  无 Dock(`LSUIElement` + `setActivationPolicy(.accessory)`)。`collectionBehavior` 含 `canJoinAllSpaces` / `fullScreenAuxiliary` / `ignoresCycle`
  (stationary 已全线移除——close / orderOut 后需要真正离开窗口列表)。
- **点击穿透**:每帧预计算 `[UInt8]` alpha(顶行在前);`PetView.hitTest(_:)` 把父坐标转本视图坐标采样,
  透明像素返回 `nil`,事件落到后面的应用。
- **逐帧**:60fps Timer 推进 `animTime`,`applyFrame()` 按 `sprites.json` 的序列 + fps 选当前帧,
  赋给 `CALayer.contents`(按帧名去重避免重设)。`animTime` 累加受全局 `Settings.speed` 倍率影响。
- **转向**:`facingRight` → `spriteLayer.setAffineTransform(scaleX:-1)`,水平翻转。
- **主题系统**:资源按主题分目录;`SpriteLibrary.reload(theme:)` 清空帧缓存重载,
  通过 `observeThemeChanged` 通知 PetView(清 lastName 重画)、Shadow / Branch / Crack(reloadTheme 重取贴图)。切换瞬时,无重新生成。
- **设置**:`Settings` 单例持久化到 UserDefaults,变化发 `didChangeNotification`;AppDelegate 监听并应用到 SpriteLibrary(声音 / 主题)。
  活跃度与速度由执行器在每个 `World` 里报给脑(活跃度决定 think 间隔与 idle 权重,速度缩放脑给出的时长);速度另影响 `animTime`、Poop 下落、Effects 时长。
- **多屏**:`WindowTracker` / `Poop` / `Crack` 用 `bird?.screen ?? NSScreen.main` 跟随鸟所在屏;
  `didChangeScreenParametersNotification` 监听插拔屏 → 裂纹 `relocate()` + 鸟 `clampToCurrentScreen()`。拖拽起点屏单独记(`dragScreen`)。

贴图序列(脑的 `Anim`,都对应 `sprites.json` 里的序列;**声明顺序即 C ABI 的编码,新增只能追加**):
idle / walk / fly / hover / dive / fly_fish / eat / sing / watch / sun / sleep / happy / egg / dead / poop / peck / hide / shake / puff / shiver / forage。
另有 `visitor_idle` / `visitor_fly` / `visitor_sing` 三个序列只给访客演出用,不是脑的状态。

执行器 `Behavior` 只有一个定时器:平时 30Hz,移动中或栖在窗口上时 60Hz(栖窗跟随脑里每 50ms 一查)。
每一拍先按帧推进进行中的移动(`KFCore.pathPoint`,与脑共用同一个轨迹函数),再 `brain.tick`,再执行取到的命令,
最后按 `brain.wantsTick` 决定定时器留不留。这里没有任何行为判断;新增一种"壳会做而脑还不会说"的事,
要在 `kf-core/src/brain/cmd.rs` 加命令、`ffi.rs` + `kf_core.h` 加编码、`KFCore.swift` 加 Swift 枚举,再在这里的 `execute` 里接上。

特效(`Effects.swift`):水花 / 音符 / 鸟屎 / zzz 是**独立的短命透明 click-through 窗口**
(`Effect` 类,靠 `Effect.active` 静态数组保活,播完 `orderOut` 自撤),因为宠物主窗口只有 160×160、装不下屏幕底的水花。
**注意**:所有粒子层模型 `opacity` 必须 = 0,否则动画播完后图层回弹到初始位置闪现一下(鬼影 bug)。

`ShadowController` 与 `BranchController` 读鸟窗口位置,但阴影**无自身定时器**,
只在鸟移动 / 拖拽时由 Behavior 调 `updateNow()` 同步刷新 → 零延迟。阴影固定在 Dock 上边、正对鸟下方,鸟飞高变大变淡。
`BranchController`:鸟停到屏幕上 40% 区域且歇脚(非拖拽 / 非停窗)时,脚下出现 `branch.png`。

**窗口层级(谁能超出屏幕)**:

| 内容 | level | 超屏 |
|---|---|---|
| 鸟 | statusBar+1 (26) | 最上,盖一切 |
| 裂纹 / zzz / 音符 | statusBar (25) | 可超屏,盖过 Dock / 菜单栏 |
| 阴影 / 树枝 / 水花 / 屎 | floating (3) | 桌面层,不超 |
| 普通 App | normal (0) | — |

鸟永远 > 裂纹,保证鸟盖在裂纹上。

飞行轨迹在核心里(`brain::path_point`):直线 = 匀速;飞行 = 三次贝塞尔(先平后升、顶端拉平)+ 拍翅起伏。
执行器每帧算一个点 `setFrameOrigin`(窗口不能直接 CAKeyframe)。俯冲捕鱼的动作链在 `act.rs`:飞到屏顶 → 悬停 → 直线俯冲 → 叼鱼飞回 → 吞。

### Windows(Tauri 2:Rust 后端 + WebView2 前端)

**五个 WebView 窗口**。每个都必须登记在 `src-tauri/capabilities/default.json` 的 `windows` 列表里,否则该窗 IPC 不通:

| label | 页面 | 作用 |
|---|---|---|
| `main` | `index.html` | 鸟本体,160×160 透明置顶。行为、渲染、拖拽、事件路由都在这一页的 JS 里 |
| `poop` | `poop.html` | 舞台窗:覆盖所有显示器**工作区的并集**,透明、置顶、点击穿透。画阴影、树枝、屎、各类特效、访客鸟与名牌、toast。主窗发事件,它只负责画 |
| `crack` | `crack.html` | 裂纹窗(canvas),首次啄屏才创建 |
| `settings` | `settings.html` | 设置窗(300×330),常驻复用 |
| `update` | `update.html` | 弹窗(380 宽,单例),query `t=` 决定显示哪一种:checking / latest / found / error / guide / about / install |

- **层级**:三个置顶窗靠 Rust 周期收敛维持 `poop`(舞台)> `main`(鸟)> `crack`(裂纹)。
  Windows 的置顶带里"谁刚置顶谁在上",而 JS 每次移动窗口都会把自己提到最顶。
- **舞台窗的创建握手**:先在屏幕外创建(WebView2 对隐藏窗不保证加载页面),等子页 `child-ready` 握手后
  再发 `stage-origin` 并归位;主窗收到 `kf-poop-ready` 才发树枝事件(3 秒兜底)。
  用工作区并集而不是整屏:整屏覆盖的置顶窗会被 Windows 当成全屏应用,任务栏被压下去、舞台自身还会闪白。

**前端(`windows/src/`)**:

| 模块 | 职责 |
|---|---|
| `main.ts` | 入口:渲染 tick(`<img>` 换 src,睡眠时降到 1Hz)、JS 驱动的拖拽、托盘 / 设置事件路由、检查更新与自动更新流、JS 看门狗、心跳、窗口尺寸对账 |
| `behavior.ts` | 状态机(模块级全局状态 + `gen` 代际取消);窗口移动靠 `setPosition` |
| `sprite.ts` | 加载 `sprites.json`、预载帧、每帧 alpha 缓冲 |
| `hittest.ts` | 点击穿透:每 33ms 轮询一次全局光标位置,查当前帧 alpha 决定是否 `setIgnoreCursorEvents` |
| `poop.ts` / `crack.ts` / `branch.ts` / `shadow.ts` / `effects.ts` | 向舞台窗发事件的薄封装 |
| `settings.ts` / `weathersvc.ts` / `growthsvc.ts` / `lansvc.ts` | 设置、天气、成长、局域网的服务层 |
| `theme.ts` / `audio.ts` / `log.ts` | 主题切换、叫声、`warnOnce` 留痕 |
| `shared.mjs` / `weather.mjs` / `growth.mjs` | 纯函数,供 node --test 直接 import。`.d.mts` 是给 tsc 的类型声明,**加导出必须同步** |

**Rust 后端(`windows/src-tauri/src/`)**:

| 模块 | 职责 |
|---|---|
| `lib.rs` | `run()`:插件注册(updater / process / autostart)、二十余个 `#[tauri::command]`、托盘菜单(`build_menu`,与 Mac 同构)、持久化小设置、Rust 看门狗 |
| `windows.rs` | Win32:栖窗与窗口枚举、工作区、光标、显示不激活、Z 序提升、全屏应用检测、音频活跃检测、DPI / 显示器诊断 |
| `system.rs` | 2 秒系统环:Z 序收敛、系统睡眠唤醒(`GetTickCount64` 跳变)、锁屏(`OpenInputDesktop`)、勿扰(全屏应用 / 放音,带去抖)、RDP 会话状态与后台化检测;以事件通知前端 |
| `lan.rs` | 局域网:mdns-sd 发现与注册、TCP 换行 JSON、心跳与超时、虚拟网卡排除、令牌校验 |
| `kflog.rs` | 滚动日志(5 MB 封顶,保尾部 2 MB) |

**事件总线**(Tauri event,双向):

- 前端 → Rust:`log`、`ui-state`、`hb`、`lang`、`autostart`、`settings-need-state`、`do-update`
- Rust → 前端:`menu`、`theme`、`setting`、`check-update`、`show-about`、`sleep`、`wake`、`dnd`、`media`、`session-change`、`tray-guide`、`settings-open`
- 主窗 → 舞台窗:`fx`、`poop-drop`、`poop-grace`、`branch`、`shadow`、`crack-at`、`crack-clear`、`stage-origin`、`stage-ping`
- `setting` 与 `menu` 事件的载荷是 `"键:值"` 字符串,在 `main.ts` 里按前缀分发。

**状态存在哪**:主窗的 localStorage 是设置、位置、成长、天气配置、串门冷却的权威
(每个 WebView 窗口的 localStorage 彼此隔离,所以设置窗要靠主窗 `settings-sync` / `settings-weather` 回推真实值);
语言、局域网配置和首启标记在 Rust 写的 `%APPDATA%\KingfisherPet\settings.json`。

**两个看门狗**:JS(`main.ts`,15 秒:busy 卡死 >120 秒熔断、思考心跳丢失 >60 秒重排、卡隐身自愈、Z 序收敛、窗口数熔断、尺寸对账)
与 Rust(`lib.rs`,30 秒:性能采样、心跳丢失 >120 秒重载主窗页面、窗口出屏找回)。
主窗 WebView 崩死时 JS 看门狗一起死,所以必须有 Rust 层兜底。

### 常驻定时任务

两端都已论证过的周期任务。新增任何周期任务之前先对照这张表,并遵守 [DECISIONS.md §2](DECISIONS.md) 关于轮询的纪律。

| 平台 | 任务 | 节拍 | 何时挂起 |
|---|---|---|---|
| Mac | `PetView` 逐帧 | 60fps | 睡眠 / 锁屏 / 隐藏 / 勿扰 |
| Mac | `PoopController`、`BranchController` | 30fps | 睡眠 / 锁屏 / 隐藏 |
| Mac | `Behavior` 执行器节拍(脑的全部计时都在它的 `tick` 里:动作阶段、think、栖窗跟随、zzz) | 30Hz;移动中 / 栖窗时 60Hz | 脑说不要节拍时全停:睡眠 / 锁屏 / 隐藏 / 勿扰 / 拖拽中(串门离家时照走) |
| Mac | `DndMonitor` 全屏与放音检查 | 3 秒 | 不挂起(鸟睡眠 / 隐藏时在检查内部跳过) |
| Mac | `WatchdogService` | 15 秒 | 不挂起 |
| Mac | 天气刷新 / 更新检查 / 局域网心跳 | 30 分钟 / 24 小时 / 5 秒 | 功能关闭时不运行 |
| Windows | 渲染 tick | rAF(睡眠时 1Hz) | 睡眠 |
| Windows | 光标轮询(点击穿透,IPC) | 33ms | 睡眠 / 隐藏时归零 |
| Windows | 栖窗跟随(IPC) | 20fps | 仅停窗时运行 |
| Windows | JS 看门狗(内含 5 秒一次 Z 序收敛) | 15 秒 | 不挂起 |
| Windows | 心跳上报 Rust | 30 秒 | 不挂起 |
| Windows | Rust 系统环 | 2 秒 | 不挂起 |
| Windows | Rust 看门狗 | 30 秒 | 不挂起 |
| Windows | 窗口尺寸对账 | 启动后 1.5 / 4 / 8 / 15 秒,之后随 JS 看门狗 | 不挂起 |
| Windows | 天气刷新 / 更新检查 / 局域网心跳 | 30 分钟 / 24 小时 / 5 秒 | 功能关闭时不运行 |

### 存储与日志

| | macOS | Windows |
|---|---|---|
| 设置 | UserDefaults:`kingfisher.settings.*` | 主窗 localStorage:`kf_activity` / `kf_speed` / `kf_sound` / `kf_peck` / `kf_theme` / `kf_weather_*` |
| 语言 | `kingfisher.language` | Rust `settings.json` 的 `lang`(回写 `kf_lang` 供页面读) |
| 位置 | `kingfisher.lastX` / `lastY` | `kf_x` / `kf_y` |
| 成长 | `kingfisher.growth.*` | `kf_intimacy` / `kf_hatchcount` / `kf_lastfeed` / `kf_lastpet` / `kf_daystamp` / `kf_daygain` |
| 局域网 | `kingfisher.lan.*` | Rust `settings.json` 的 `lan_cfg`;对唱开关 `kf_lan_duet` |
| 首启标记 | `kingfisher.autoLogin.init`、`kingfisher.axPromptPath` | Rust `settings.json`:`autostart_init`、`tray_tip_done_any` |
| 日志 | `/tmp/kf_debug.log`(超 5 MB 清空重写) | `%APPDATA%\KingfisherPet\kf.log`(超 5 MB 保尾部 2 MB) |
| 诊断 | 测试菜单 → 状态快照;`KF_SNAPSHOT=1` 快照 | 关于窗 →「诊断信息」→ `%APPDATA%\KingfisherPet\diagnostics.txt` |

## 已知坑

完整的踩坑档案(按 macOS / 签名 / SwiftPM / Tauri / Rust / CI / 网络 / 远程测试机分组)见 [PITFALLS.md](PITFALLS.md)。
改到哪个领域之前扫一眼对应小节。和开发循环直接相关的三条:

- **`screencapture` 被屏幕录制权限挡**(报 `could not create image from display`)。验证窗口外观用快照:
  设环境变量 `KF_SNAPSHOT=1` 直接跑二进制,App 会用 `cacheDisplay` 自渲染视图到 `/tmp/kf_snapshot.png`,
  并把窗口 / 屏幕坐标写到 `/tmp/kf_debug.log`。代码在 `KingfisherPetApp.writeDebugSnapshot`。
- **行为不对劲,先看追踪**:`KF_TRACE=1` 启动,日志里脑进出的每条事件 / 命令、节拍开关各一行;
  `.venv/bin/python tools/check_trace.py /tmp/kf_debug.log <起始行>` 回放对账(移动是否连续、落点是否在屏内)。
- **移动项目目录后 SwiftPM 报 module cache 旧路径错**:`rm -rf .build` 再 `./build.sh`。缓存里含绝对路径。
- **`build.sh` 必须从仓库根执行**:在其他目录下 `cd` 滑掉时它会静默失败,拿旧包继续测会出假绿。
  跑完确认末尾有 `完成:` 回显。

## 如何加新行为

行为写在脑里一次,两个壳各自接"怎么演"。(WP4 之前 Windows 还没接脑,见下面第 5 步的过渡办法。)

1. **素材**:在 `tools/gen_sprites.py` 加新帧(新状态序列),重跑生成 png,更新 `sprites.json` 的 `sequences` / `fps`。
2. **脑**(`kf-core/src/brain/`):`types.rs` 的 `Anim` **末尾追加**新序列;`act.rs` 加 `start_xxx()`,参考 `start_watch()`(原地动作)
   或 `start_dart()`(移动动作):先 `begin_action()`,再 `enter(Anim::Xxx)`;要等一下再做下一阶段用 `hold(秒数, HoldNext::…)`
   (续体在 `mod.rs` 的 `HoldNext` / `MoveNext` 里加一枚,`on_hold` / `on_move_done` 是穷尽匹配,编译器会逼着补);
   要进 think 的权重带改 `think()`。然后在 `tests/brain_sim.rs` 加一条"能触发、能走完、走完回到 idle"的覆盖测试。
3. **新命令**(只有当壳需要做一件脑还不会说的事时):`cmd.rs` 的 `Command` 加变体 → `ffi.rs` 加编码 + `kf_core.h` 同步
   (`bash tools/check_ffi.sh` 核对)→ Mac 的 `KFCore.swift` 加 Swift 枚举与解码 → 执行器 `Behavior.execute` 里接上。
   现有命令够用就什么都不用加(Mac 侧自动生效)。
4. **菜单触发**:`cmd.rs` 的 `MenuAction` / `DevAction` 末尾追加 → Mac 在 `AppDelegate.configureStatusItem()` 加菜单项,
   调 `behavior` 上对应的一行入口(形如 `send(.menu(.xxx))`);测试菜单同理走 `devTrigger`。
5. **Windows**(WP4 之前的过渡办法):`src/behavior.ts` 加同名函数(同样走 `beginAction` / `gen` 代际与 busy 标记);
   菜单项在 `src-tauri/src/lib.rs` 的 `build_menu` 里加;涉及特效就在 `src/effects.ts` 发事件、`poop.html` 里画。
   WP4 之后这一步变成"在 Rust 执行器里接新命令",和 Mac 的第 3 步对称。
6. **文案**:Mac 进 `Language.swift` 的中英两份字典;Windows 托盘文案在 `build_menu` 的 `t(zh, en)`,页面文案在各 html 的 `applyLang`。

## 发布

发版流程、版本号纪律、签名与更新链路的决策全部在 [DECISIONS.md §6–7](DECISIONS.md),这里不重复。
发版前跑一遍 [TESTING.md](TESTING.md) 的各层;用户可见的改动逐项记入 [ACCEPTANCE.md](ACCEPTANCE.md)。

## API 使用纪律

### 禁止 `as any`(CI 机器强制,grep 到即红)

2026-08-20 事故:Windows 端把 `currentMonitor` / `availableMonitors` 当成 Window 的方法调用(实际是模块级函数),
`as any` 绕过类型检查 + `catch` 静默吞错,导致缩放系数自启动起永远 = 1,200% 缩放屏全链坐标错位,连蒙四个版本才靠诊断数据破案。

1. API 不确定存在时,写正确类型让 TS 检查;类型对不上 = 大概率调错了,去查装的包而不是 cast 绕过。
2. **API 以装的包为准,不以记忆 / 文档为准**:去读 `windows/node_modules/@tauri-apps/api/` 的实际实现
   (读完整个文件再下结论:WebviewWindow 的方法混入在文件末尾的 `applyMixins`,读一半会冤枉好人)。
3. **`catch` 不许全静默**:承载型失败(舞台窗 / 坐标 / IPC)用 `src/log.ts` 的 `warnOnce` 留痕(每个 key 只报第一次);
   热路径轮询可静默,但首次异常要能被发现。
4. Rust 侧 `cfg(windows)` 代码必须过 Windows target 的 `cargo check`。
