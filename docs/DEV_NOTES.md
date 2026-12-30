> 历史开发记录。当前资源、验收和构建说明见 [2.1](2.1.md)。

# 翡 · KingfisherPet 开发备忘

> 这份文件记录在本机之外也能续上的项目知识:环境、构建、素材、架构、存储、如何扩展。
> (随仓库走,换机器 clone 即可继续。)
>
> 配套文档:[DECISIONS.md](DECISIONS.md)(已拍板的决策与工程纪律)、[PITFALLS.md](PITFALLS.md)(踩坑档案)、
> [TESTING.md](TESTING.md)(测试)、[ACCEPTANCE.md](ACCEPTANCE.md)(验收清单)、[TODO.md](TODO.md)(待办)、
> [PERFORMANCE.md](PERFORMANCE.md)(常驻资源占用)、[PLAN-kf-core.md](PLAN-kf-core.md)(抽脑的设计与进度:脑、两个壳都已落地,Windows 壳等真机验收)。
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
npm test                                     # 页面边界测试 + Rust↔页面契约(事件名 / 命令名 / 载荷键);纯逻辑单测都在 cargo test 里
npm run build                                # tsc --noEmit + vite build → windows/dist
npm run tauri dev                            # 调试运行(需要在 Windows 机器上)
cd src-tauri
cargo test                                   # Rust 单测:壳的执行器 / 输入 / 持久化 / 天气……(在 Mac 上也能跑)
cargo check --target x86_64-pc-windows-gnu --all-targets   # 在 Mac 上验证 cfg(windows) 代码能编译(必跑)
```

- 安装包(NSIS `setup.exe`、MSI ×2、updater 产物 `latest.json` + 签名)由 CI 的 `release.yml` 产出。
- **版本号三处必须一致**:`windows/src-tauri/tauri.conf.json`、`windows/package.json`、`windows/src-tauri/Cargo.toml`。CI 有一致性门。
- 改过任何 `.html` 内联脚本后跑一次 `npm run build` 和 `bash tools/render_smoke.sh`(`tsc` 不查 html)。
  冒烟分两段:update / settings 两页不在 Tauri 里也要能画出来,直接渲染数控件;主窗与两个舞台页离开 Tauri 一步走不了,
  由 `tools/render_smoke.py serve` 往页面里注入一个假的 `__TAURI_INTERNALS__`(`tools/render_smoke_stub.js`),按 Rust 会发的事件演一遍。
  改了页面的事件处理,记得把桩里对应的"演一遍"补上(新命令要在桩里给返回值,否则冒烟报 `unknown`)。
- 测试菜单:`KF_DEV_MENU=1` 环境变量下启动(PowerShell:`$env:KF_DEV_MENU="1"; & "…\KingfisherPet.exe"`)。
  从资源管理器启动的安装包永远没有这个变量,菜单不会出现。
- 排障入口:关于窗 →「诊断信息」(Rust 生成 Win32 侧报告 + 壳状态,追加 WebView 侧数据,用记事本打开);日志在
  `%APPDATA%\KingfisherPet\kf.log`。
- **行为不对劲,先看追踪**:`KF_TRACE=1` 启动,`kf.log` 里脑进出的每条事件 / 命令各一行(与 Mac 同一套词,
  `tools/check_trace.py` 一样能对账:把 `kf.log` 里启动之后的那一段存出来再喂给它)。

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
│   ├── gen_sprites.py              # 生成 6 主题素材、sprites.json、colors.json、4 种叫声、点击穿透的命中掩码 hit.bin
│   ├── core.sh                     # 把 kf-core 编成 Mac 静态库(build.sh / run_tests.sh 会调;直接 swift build 前要手动跑)
│   ├── check_ffi.sh                # 核对 kf_core.h 的声明与归档导出一致
│   ├── run_tests.sh                # Mac 场景回归(每个场景另做追踪对账)
│   ├── check_trace.py              # KF_TRACE 追踪对账:移动连续、落点在屏内
│   ├── render_smoke.sh             # Windows 页面渲染冒烟(入口)
│   ├── render_smoke.py             # 冒烟的两个零件:带 Tauri 桩的静态服务器(serve)/ 判页面交上来的报告(check)
│   ├── render_smoke_stub.js        # 冒烟用的 Tauri 桩:伪造 __TAURI_INTERNALS__,按页面把 Rust 会发的事件演一遍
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
│   ├── src/                        # 页面:main.ts 渲染器、sprite.ts、audio.ts、log.ts(没有任何行为与状态)
│   ├── tests/                      # 页面边界测试 + Rust↔页面契约测试(node --test)
│   ├── public/Sprites/             # 素材镜像,由 gen_sprites.py 自动同步,不要手拷
│   └── src-tauri/                  # Rust 壳(src/shell/ 执行器 + lib.rs 装配;capabilities/、icons/、tauri.conf.json)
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
  `kf-core/src/lan.rs` 的 `LAN_THEMES`(访客皮肤白名单)、`tools/gen_sprites.py` 的命中掩码主题表(`shell/masks.rs` 里 `include_bytes!` 的清单)。

改美术 = 改 `tools/gen_sprites.py` 的 `draw_kingfisher()`、调色板或后处理器后重跑,再 `./build.sh`。
两端的渲染都由 `sprites.json` 驱动,帧名对上即可;给已有状态**加帧**只改数据,不需要改代码。

## 架构

### 总览:一颗脑,两个壳

与平台无关的决策逻辑在 **`kf-core/`(Rust crate)** 里,两端共用一份:行为状态机("脑")、昼夜节律、天气映射与权重、
成长规则、局域网协议、版本比较。设计、契约与落地差异见 [PLAN-kf-core.md](PLAN-kf-core.md)(§6.1 是实际的契约)。

**两端各有一个壳,都只是脑的执行器**:Mac 是 `Behavior.swift`,Windows 是 `src-tauri/src/shell/`。
所以最重要的两条常识是:**改行为只改 `kf-core/src/brain/` 一处,两端自动生效**(要新的"怎么演"时才动壳);
**只有壳要新做一件系统的事时,才两端各写一遍**(Mac 在 `Behavior.execute`,Windows 在 `Shell::execute` + `win.rs`)。

| 能力 | macOS(`Sources/KingfisherPetCore/`) | Windows(`windows/`) |
|---|---|---|
| 行为状态机 | **kf-core 的脑**;`Behavior.swift` 是执行器(事件进 / 命令出) | 同一颗脑;`src-tauri/src/shell/` 是执行器 |
| 渲染与点击穿透 | `PetView` / `PetWindowController`(CALayer 逐帧;运行时读帧 alpha) | `index.html` + `main.ts`(`<img>` 逐帧);命中由 Rust 壳按编译期嵌入的掩码判定 |
| 窗口与栖窗探测 | `WindowTracker`(CGWindowList) | `src-tauri/src/windows.rs`(Win32 枚举) |
| 特效与覆盖层 | `Effects` / `PoopController` / `CrackController` / `ShadowController` / `BranchController` | `poop.html` 舞台窗 + `crack.html` 只管画;阴影 / 树枝 / 屎的规则与事件在壳 |
| 访客与孵化演出 | `VisitorService` | `poop.html` 里的 visitor / child 演出(壳发事件) |
| 勿扰 / 睡眠 / 锁屏 | `DndMonitor` + AppDelegate 的睡眠与锁屏通知 | `src-tauri/src/system.rs`(2 秒系统环 → 报给壳) |
| 天气 | `WeatherService.swift` | `shell/weather.rs` + `weathersvc.rs` |
| 昼夜节律 | **kf-core** `rhythm.rs`(`DayRhythm.swift` 只是包装) | **kf-core** |
| 成长 | **kf-core**(规则在 `growth.rs`,状态归脑);`Growth.swift` 是门面 + 持久化 | **kf-core**;持久化在 `shell/prefs.rs` |
| 局域网 | `LanBirds.swift`(Bonjour + TCP;编解码走 **kf-core** `lan.rs`) | `lan.rs`(mdns-sd + TCP 传输)+ `lib.rs`(配对状态与动作 → 报给脑) |
| 更新 | `UpdateService.swift`(自研)+ `KFDialog` | `lib.rs`(查版本与比较)+ `update.html` + Tauri updater 插件 |
| 弹窗 | `KFDialog`(自绘,同窗变形) | `update.html`(自绘,query 驱动) |
| 设置 | `Settings.swift`(单例 + 设置窗口) | `settings.json` + `settings.html`(表单) |
| 托盘菜单 | AppDelegate(`NSStatusItem`) | `src-tauri/src/lib.rs`(`build_menu`) |
| 看门狗 | `WatchdogService` | `src-tauri/src/lib.rs` 的 Rust 看门狗 |
| 纯函数 | 版本比较、天气映射、昼夜节律、成长、局域网协议都在 **kf-core** | 同左 |

### 共享核心 kf-core(Rust)

`kf-core/` 是 `staticlib + rlib` 的 crate,只依赖 `serde_json`;没有平台 API、没有定时器、不 `unwrap`(不 panic)。

- **脑**(`src/brain/`):`Brain::event(ev, now, world)` 报告发生了什么,`Brain::tick(now, world)` 按节拍推进,
  `Brain::take_commands()` 取走它要壳做的事。脑不查系统——屏幕、鸟的位置、鼠标、设置由壳在 `World` 里喂;
  贵的查询(枚举窗口)脑发 `QueryPerch` / `QueryOcclusion`,壳用事件回答,1 秒没回答按"没有"处理。
- **节拍开关**:`Brain::wants_tick()` 为假时壳必须停掉执行器定时器(零空转)。壳每次处理完命令问一次。
- **坐标系**:y 向下、原点在鸟所在屏左上角、逻辑点;`Point` 表示鸟窗时指左上角。Mac 壳负责与 NS 坐标互转,
  Windows 壳负责与物理像素互转(`shell/geom.rs`)。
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

### Windows(Tauri 2:Rust 壳 + WebView2 渲染)

**Rust 驱动一切,WebView 只渲染。** 行为判断在 kf-core 的脑里;`src-tauri/src/shell/` 是它的执行器
(与 Mac 的 `Behavior.swift` 对称);页面里没有任何状态与判断。

**五个 WebView 窗口**。每个都必须登记在 `src-tauri/capabilities/default.json` 的 `windows` 列表里,否则该窗 IPC 不通:

| label | 页面 | 作用 |
|---|---|---|
| `main` | `index.html` | 鸟本体,160×160 透明置顶。只做三件事:按 Rust 发来的 `anim` / `face` 逐帧换图、按 `sound` / `mute` / `media` 出声、走更新插件(查版本与比较在 Rust) |
| `poop` | `poop.html` | 舞台窗:覆盖所有显示器**工作区的并集**,透明、置顶、点击穿透。画阴影、树枝、屎、各类特效、访客鸟与名牌、toast;Rust 发事件,它只负责画 |
| `crack` | `crack.html` | 裂纹窗(canvas),首次啄屏才创建 |
| `settings` | `settings.html` | 设置窗(300×330),一张表单:打开时 `settings_get` 拉真值,改一项 `settings_set` 交一项 |
| `update` | `update.html` | 弹窗(380 宽,单例),query `t=` 决定显示哪一种:checking / latest / found / error / guide / about / install |

- **层级**:鸟窗自己移动不再动层级(`SWP_NOZORDER`),所以不再有"每动一次就把自己提到最顶"的打架。
  `assert_z`(crack → main → poop)只是兜底:系统环每 2 秒、看门狗每 15 秒、舞台显示时各收敛一次。
- **舞台窗的创建握手**(`shell/stage.rs`):启动时就去建 `poop`(阴影是第一个发往舞台的事件);
  先在屏幕外创建(WebView2 对隐藏窗不保证加载页面),等子页 `child-ready` 握手后设穿透、发 `stage-origin`、
  发当前主题、归位、显示不抢焦点。握手没走完之前发往舞台的事件会丢,所以按事件分三类:
  阴影 / 树枝在就绪之前不记"已发"缓存,就绪后那一拍补发;裂纹是累积式的,记下来等就绪后按序补发(`Shell::stage_or_queue`);
  屎与特效是一次性的,丢了不补。
  用工作区并集而不是整屏:整屏覆盖的置顶窗会被 Windows 当成全屏应用,任务栏被压下去、舞台自身还会闪白。

**壳(`src-tauri/src/shell/`;除 `win.rs` 外都不碰 Win32,在 Mac 上用假平台单测)**:

| 模块 | 职责 |
|---|---|
| `mod.rs` | `Shell`:脑的执行器。平台事实 → 脑的 `World`;脑的命令 → 窗口移动 / 舞台事件 / 叫声 / 舞台指令;输入(命中 + 拖拽)喂脑。`Platform` 是它唯一的系统出口(只有定向的 `emit_to`,没有广播) |
| `runtime.rs` | 壳线程的消息队列(`ShellHandle`)、给别的线程读的状态快照、主循环(节拍完全听脑的) |
| `geom.rs` | 物理像素 ↔ 脑的本地逻辑点;阴影与树枝的显隐规则(Mac 两个控制器的公式) |
| `input.rs` | 命中掩码的解析;按下 / 拖拽 / 松手 / 点击的状态机 |
| `masks.rs` | 六个主题的命中掩码,编译期嵌进二进制(`include_bytes!`) |
| `poop.rs` | 屎落下后的承载面监测(窗口移走 / 消失就重落到下一个表面) |
| `clock.rs` | 把"系统睡过一觉"从脑的时钟里抹掉 |
| `weather.rs` / `weathersvc.rs` | 天气:抓两个数据源的报文、归一化(在 kf-core)、按周期刷新、托盘状态行 |
| `prefs.rs` | `settings.json` 的读 / 写 / 校验 / 从老版本 localStorage 迁移(纯逻辑;落盘在 `src/prefs.rs`) |
| `stage.rs` | 舞台窗的包围盒、建窗与握手 |
| `win.rs` | `Platform` 的 Windows 实现(Win32 取事实、移窗、穿透;Tauri 发事件 / 显窗)与壳线程的启动 |

**线程**:壳线程**独占** `Shell`。托盘菜单、系统环、局域网读线程、天气线程、设置窗一律经 `ShellHandle` 塞消息——
绝不跨线程抢它的锁(壳线程会调 `SetWindowPos`,那要等主线程处理消息;主线程若反过来等壳的锁就死锁)。
主线程只跑 Tauri 事件循环;**同步命令里不许做联网或任何会等的事**(联网的放 `spawn_blocking`)。

**其余 Rust 模块(`src-tauri/src/`)**:

| 模块 | 职责 |
|---|---|
| `lib.rs` | `run()`:插件注册、命令(设置 / 迁移 / 更新检查 / 局域网 / 诊断)、托盘菜单(`build_menu`,与 Mac 同构)、看门狗、局域网的托盘状态与动作 |
| `prefs.rs` | `settings.json` 的落盘(全进程一把锁,读-改-写) |
| `windows.rs` | Win32:鸟窗事实(所在屏 / 工作区 / 缩放 / 光标)、栖窗与窗口枚举、显示不激活、Z 序提升、出生定位、出屏找回、全屏应用检测、音频活跃检测、诊断 |
| `system.rs` | 2 秒系统环:系统睡眠唤醒(`GetTickCount64` 跳变)、锁屏(`OpenInputDesktop`)、勿扰(全屏应用 / 放音,带去抖)、RDP 会话状态与后台化检测。只把"系统层面发生了什么"报给壳,不做决定 |
| `lan.rs` | 局域网传输:mdns-sd 发现与注册、TCP 换行 JSON、心跳与超时、虚拟网卡排除、令牌校验(编解码在 kf-core);收到邻居消息交给 `lib.rs` 判配对、报给脑 |
| `kflog.rs` | 滚动日志(5 MB 封顶,保尾部 2 MB) |

**事件**(Tauri event,全部由 Rust 发;除 `theme`、`lang` 之外一律定向发——广播会落到每一个 WebView 里):

- → `main`:`anim`、`face`、`sleeping`、`sound`、`stop-sounds`、`mute`、`media`、`settings`、`check-update`、`check-update-silent`、`show-about`、`tray-guide`、`session-change`
- → `poop`:`fx`、`poop-drop`、`poop-redrop`、`branch`、`shadow`;握手后另发 `stage-origin` 与当前主题
- → `crack`:`crack-at`、`crack-clear`;握手后另发 `stage-origin` 与当前主题
- → `settings`:`lan-peers-changed`、`wx-state`
- 广播(每个窗口都要知道):`theme`、`lang`
- 页面 → Rust:`log`、`hb`(主窗每 30 秒一次心跳)、`child-ready`(舞台握手)
- 页面 ↔ 页面:`menu`(关于窗 → 主窗,主窗再调诊断命令);主窗 ↔ `update` 弹窗的 `update-result`、`update-progress`、`update-fail`、`do-update`
- 这些名字是契约:`windows/tests/contract.test.mjs` 对着两边源码核事件名、命令名、载荷键——谁发的谁得听,谁听的得有人发

**状态存在哪**:`%APPDATA%\KingfisherPet\settings.json`,只有这一份(设置、位置、成长、天气配置、串门冷却、
语言、局域网配置、首启标记)。页面不持有任何权威状态;老版本存在主窗 localStorage 里的东西,首次启动时
页面全量交给 Rust(`migrate_local_storage`),Rust 决定搬哪些、只搬一次。

**一个看门狗**(`lib.rs`,15 秒;页面的看门狗随 `behavior.ts` 删了,自愈项一条没少,全在 Rust):壳线程 5 秒没跑一拍 → 熔断;
鸟显示着、醒着,脑却 60 秒没有任何待办 → 熔断;卡隐身自愈;窗口尺寸对账;出屏找回;主窗渲染器心跳丢失
(页面每 30 秒报一次;丢了 120 秒 → 重载页面。只在它该活着的时候判:隐藏期间 WebView2 把定时器节流到近乎停,拿那一刻的心跳定罪会误杀);
泄漏窗清理(本程序只有五个窗口,多出来的关掉);性能采样。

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
| Windows | 渲染 tick(`main` 页) | rAF(睡着时 1Hz) | 睡眠 / 隐藏 |
| Windows | `Shell` 执行器节拍(脑的全部计时 + 光标轮询做命中与拖拽 + 屎的承载面监测每秒一次) | 30Hz;移动中 / 拖拽中 / 栖窗时 60Hz | 脑说不要节拍时全停:睡眠 / 锁屏 / 隐藏 / 勿扰(串门离家时照走) |
| Windows | Rust 系统环(含 Z 序兜底) | 2 秒 | 不挂起 |
| Windows | Rust 看门狗 | 15 秒 | 不挂起 |
| Windows | 主窗渲染器心跳(页面 `setInterval`,给看门狗判死活) | 30 秒 | 页面隐藏时被 WebView2 节流(那段时间看门狗不判) |
| Windows | 窗口尺寸对账 | 启动后 1.5 / 4 / 8 / 15 秒,之后随看门狗 | 不挂起 |
| Windows | 天气刷新 / 更新检查 / 局域网心跳 | 30 分钟 / 24 小时 / 5 秒 | 功能关闭时不运行(条件变量等到点,不轮询) |

### 存储与日志

| | macOS | Windows |
|---|---|---|
| 设置 | UserDefaults:`kingfisher.settings.*` | `settings.json` 的 `state.ui` |
| 语言 | `kingfisher.language` | `settings.json` 的 `lang`(老格式的扁平字符串键) |
| 位置 | `kingfisher.lastX` / `lastY` | `settings.json` 的 `state.pos`(物理像素) |
| 成长 | `kingfisher.growth.*` | `settings.json` 的 `state.growth` |
| 局域网 | `kingfisher.lan.*` | `settings.json` 的 `lan_cfg` 与 `state.lan_visits`(串门冷却) |
| 首启标记 | `kingfisher.autoLogin.init`、`kingfisher.axPromptPath` | `settings.json`:`autostart_init`、`tray_tip_done_any` |
| 老版本的状态 | — | 以前存在主窗 localStorage 里(`kf_*` 键);首次启动由页面全量交给 Rust 迁移,只搬一次(回滚到老版本时老键还在) |
| 日志 | `/tmp/kf_debug.log`(超 5 MB 清空重写) | `%APPDATA%\KingfisherPet\kf.log`(超 5 MB 保尾部 2 MB) |
| 诊断 | 测试菜单 → 状态快照;`KF_SNAPSHOT=1` 快照;`KF_TRACE=1` 行为追踪 | 关于窗 →「诊断信息」→ `%APPDATA%\KingfisherPet\diagnostics.txt`;`KF_TRACE=1` 行为追踪进 `kf.log` |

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

行为写在脑里一次,两个壳各自接"怎么演"。

1. **素材**:在 `tools/gen_sprites.py` 加新帧(新状态序列),重跑生成 png,更新 `sprites.json` 的 `sequences` / `fps`。
2. **脑**(`kf-core/src/brain/`):`types.rs` 的 `Anim` **末尾追加**新序列;`act.rs` 加 `start_xxx()`,参考 `start_watch()`(原地动作)
   或 `start_dart()`(移动动作):先 `begin_action()`,再 `enter(Anim::Xxx)`;要等一下再做下一阶段用 `hold(秒数, HoldNext::…)`
   (续体在 `mod.rs` 的 `HoldNext` / `MoveNext` 里加一枚,`on_hold` / `on_move_done` 是穷尽匹配,编译器会逼着补);
   要进 think 的权重带改 `think()`。然后在 `tests/brain_sim.rs` 加一条"能触发、能走完、走完回到 idle"的覆盖测试。
3. **新命令**(只有当壳需要做一件脑还不会说的事时):`cmd.rs` 的 `Command` 加变体 → `ffi.rs` 加编码 + `kf_core.h` 同步
   (`bash tools/check_ffi.sh` 核对)→ Mac 的 `KFCore.swift` 加 Swift 枚举与解码 → `Behavior.execute` 里接上;
   Windows 在 `shell/mod.rs` 的 `Shell::execute` 里接上,要新的系统调用就给 `Platform` 加方法(`shell/win.rs` 实现、
   测试里的假平台 `shell/test_support.rs` 补一个)。现有命令够用就什么都不用加(两端自动生效)。
4. **菜单触发**:`cmd.rs` 的 `MenuAction` / `DevAction` 末尾追加 → Mac 在 `AppDelegate.configureStatusItem()` 加菜单项,
   调 `behavior` 上对应的一行入口(形如 `send(.menu(.xxx))`);Windows 在 `src-tauri/src/lib.rs` 的 `build_menu` 里加,
   `on_menu_event` 里 `tell(Event::Menu(.xxx))`。测试菜单同理走 `devTrigger` / `dev_trigger`。
5. **页面要"多画一样东西"时**(新特效、新访客演出):Windows 只动 `poop.html`(接壳发来的新事件),Mac 动对应的
   `Effects` / `VisitorService`。页面里不写任何判断。新事件的名字与载荷键两头对不上时页面不会报错、只是永远不动,
   所以加完事件跑 `npm test`(契约测试),并在 `tools/render_smoke_stub.js` 里让桩把它演一遍。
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
