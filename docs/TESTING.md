> 历史开发记录。当前资源、验收和构建说明见 [2.1](2.1.md)。

# 测试 · 翡 KingfisherPet

## 分层总览

| 层 | 覆盖什么 | 命令 | 规模 | 在哪跑 |
|---|---|---|---|---|
| **kf-core 单测 + 脑模拟器** | 共享核心:脑的全部动作与不变量(无头模拟器,假时钟 + 种子随机)、成长 / 局域网 / 昼夜 / 天气的纯函数、C ABI;两端原来的对账用例并成一份 | `cd kf-core && cargo test` | 117 条(46 模拟 + 27 单元 + 44 对账) | 本机、`lint.yml`(core-check、mac-check、windows-check)、`release.yml`(native-mac) |
| Mac 纯逻辑单测 | 版本比较、Settings clamp、语言回退、昼夜节律、天气映射、成长的规则与持久化、局域网编解码 / 冷却 / 令牌、和风新版判定;成长一节经 Swift 包装直打真脑 | `swift run kf-tests` | 172 条 | 本机、`lint.yml`(mac-check)、`release.yml`(native-mac) |
| Windows 壳单测 | 壳的执行器(命令 → 窗口 / 舞台事件 / 显隐 / 节拍)、输入(命中掩码、拖拽状态机)、主循环、坐标换算、阴影与树枝规则、舞台没就绪时的补发、设置文件的读写与迁移、天气抓取逻辑、屎的承载面监测;用假平台与脚本化的等待器,在 Mac 上跑 | `cd windows/src-tauri && cargo test` | 87 条 | 本机(Mac / Windows 都行)、`lint.yml`(windows-check,Windows runner 上再跑一遍)、`release.yml`(build) |
| Windows 页面测试 | 页面里不许有行为 / 权威状态 / 移窗 / 点击穿透 / 联网查天气查版本;Rust↔页面的事件名、命令名、载荷键两边对得上(读两边源码) | `npm --prefix windows test` | 13 条(边界 5 + 契约 8) | 本机、`lint.yml`(windows-check)、`release.yml`(build) |
| Mac 场景回归 | 真进程跑剧本,日志断言 + 快照像素校验 + **追踪对账**(脑与壳对"鸟在哪"始终一致、落点在屏内) | `./tools/run_tests.sh [场景…]` | 7 个场景 | 仅本机(需图形会话) |
| HTML 渲染冒烟 | headless 真渲染 `dist` 页面:update / settings 断言按钮 / 控件存在;主窗与两个舞台页带 Tauri 桩,把 Rust 会发的事件演一遍,断言画得出来、零抛错 | `bash tools/render_smoke.sh` | update 七项 + settings 五控件 + 带桩三页 91 项 | 本机、`lint.yml`(windows-check) |
| CI 静态门 | 见下 | 推送即跑 | — | `lint.yml` |

**没被覆盖的**:真实平台——窗口真的动了没、拖拽跟不跟手、特效在屏幕上什么样、系统睡眠唤醒之后活不活。
Mac 有场景回归(带追踪对账)加人工;**Windows 这一层是空的**:壳的逻辑有单测,Rust↔页面的名字有契约测试、页面的"活"有带桩冒烟,
但整个 Rust 壳还没在真 Windows 上跑过(测试机 离线;交叉编译过不等于跑过)。睡眠 / 锁屏 / 勿扰 / 动作打断这些反复出事的**决策**在脑里,由模拟器覆盖;
两个壳把它们"演"出来的部分,靠真机。

## kf-core 单测 + 脑模拟器

`cd kf-core && cargo test`,三类:

- **单元测试**(`src/**` 里的 `#[cfg(test)]`):纯函数的边界;`src/ffi.rs` 的测试直接打 C ABI(头文件与实现一致由 `tools/check_ffi.sh` 另守)。
- **脑模拟器**(`tests/brain_sim.rs`,46 条):用 `brain::sim::Sim`(假时钟、假桌面窗口、会回答查询的假壳)驱动真的 `Brain`。
  6 个种子各跑 2 个虚拟小时,断言不出屏、不停摆、特效不堆积、成长不越界、说不用节拍的那一拍不产生命令、
  显示着的鸟一直要节拍;另有每个动作"能触发、能走完、走完回 idle"的覆盖测试,以及时长随动画速度缩放、同种子同行为等契约细节。
- **两端对账用例**(`tests/win_parity.rs`,44 条):Mac kf-tests 与 Windows node tests 原来的同口径断言并进核心后的那一份。
  实现只剩一份了,漂移无从谈起。

**测试必须打真实现**(纪律 3):模拟器与单元测试调的都是运行时那颗 `Brain`,不是复制品。

## Mac 纯逻辑单测

`Tests/KingfisherPetTests/TestMain.swift`,零依赖 runner(本机命令行工具没有 XCTest / swift-testing),断言失败 exit 1。

## Mac 场景回归

```bash
./tools/run_tests.sh                 # 默认全部 7 个
./tools/run_tests.sh sleepwake       # 单场景
./tools/run_tests.sh weather_acts growth_hatch   # 或点名几个
```

runner 先 `tools/core.sh` 编核心、`swift build`、`KF_NO_LAUNCH=1 ./build.sh` 打包(场景需要 bundle 资源),
然后逐个以 `KF_TRACE=1 KF_TEST=<场景>` 启动真进程,在 `/tmp/kf_debug.log` 里找 `TEST <场景> PASS|FAIL` 行,
对 `/tmp/kf_snapshot.png` 做像素校验,并对这一段追踪做对账(`tools/check_trace.py`)。

| 场景 | 覆盖回归 | 关键断言 |
|---|---|---|
| `smoke` | 启动 / 破壳 / 状态机 / 窗口数 | 状态合法、常驻窗口 2–8 个、快照正立 |
| `sleepwake` | 睡眠唤醒链路:静音 / suspend / 卡顿 / 树枝闪 / 屎雨 | 入睡段有 `PetView suspend`;唤醒后 `POOP refall` = 0;苏醒后可见且特效 ≤ 3 |
| `themecycle` | 6 主题资源完整性 | 每主题帧数 ≥ 30(当前 56 帧在册) |
| `vis_toggle` | 隐藏 / 显示(死掉掉出 / 破壳)+ 幽灵特效 | 隐藏期窗口不可见且 `Effect.active` = 0;复活后状态合法 |
| `weather_acts` | 天气演出端到端(v1.5.0) | 抖水 → 躲雨后状态为 `hide` / `idle` / `fly` |
| `growth_acts` | 成长演出端到端(v1.5.1) | 喂鱼 → 寒颤 → 炸毛,末状态 `puff` / `idle` |
| `growth_hatch` | 满级孵化整链 | 孵化计数 +1、亲密度回落 40、`shouldHatch` 复位 |

- 快照正立校验:按行宽签名判断(头窄在上 = UPRIGHT;`FLIPPED` 即倒鸟回归)。
- **追踪对账**(`tools/check_trace.py`):执行器开 `KF_TRACE=1` 后,脑进出的每条事件 / 命令、节拍开关各记一行日志;
  脚本按行回放,断言每段移动的起点接着上一个已知位置(脑以为鸟在这、窗口实际在那的不一致在这里现形)、
  每个落点都在鸟的活动范围内(死掉掉出屏幕、串门飞出屏幕两类故意的除外)、没有命令循环。场景只断言状态字符串,
  坐标换算与时序靠这一层兜。自然运行也能对账:`KF_TRACE=1` 启动,跑一会儿后
  `.venv/bin/python tools/check_trace.py /tmp/kf_debug.log <启动前的行数> all`。
- **`KF_TEST` 运行期间勿扰检测与天气服务都不启动**:环境里恰好有全屏应用时鸟会隐身、动作被守卫挡掉;
  挂着天气预警时鸟会在启动 0.15 秒后被拉去躲雨 5–9 秒——两者都让时序断言不确定(2026-12-24 `growth_hatch` 实测踩到后者)。
  天气动作本身由 `weather_acts` 场景直接调 `behavior` 验证,不依赖服务。
- **跑之前确认屏幕亮着且未锁屏**:锁屏 / 熄屏下 `.optionOnScreenOnly` 数不到普通窗口,窗口计数全为 0 / 1(假阴性)。
- **加新场景**:在 `KingfisherPetApp.runTestScenario` 加 `case`,埋点用 `kfLog`,需要额外断言就在 runner 里加。

其余调试用环境变量(Mac):`KF_TRACE=1` 行为追踪(见上)、`KF_SNAPSHOT=1` 出快照、`KF_DEMO=1` 2.5 秒后自动拉一坨、
`KF_OPEN_SETTINGS=1` 自动弹设置窗、`KF_HOUR_OVERRIDE=<0-23>` 模拟时刻、`KF_DEV_MENU=1` 测试菜单。

## Windows 壳的单测(`cd windows/src-tauri && cargo test`,87 条)

壳(`src-tauri/src/shell/`)除 `win.rs` 外都不碰 Win32:系统交互全走 `Platform` 这一个小接口。测试用一个**假平台**
(`shell/test_support.rs`):记下壳让它干的每件事、按物理坐标挪"窗口"、提供几个假桌面窗口。所以壳的全部逻辑在 Mac 上就能验,
Win32 那层只剩薄薄的取事实、调系统。

| 文件 | 条数 | 验什么 |
|---|---|---|
| `shell/tests.rs` | 29 | 脑的命令 → 壳的动作:启动落位与破壳、保存位置只在贴地时恢复、点击 / 隐藏掉出屏幕 / 移动轨迹连续且 60Hz、命中与拖拽(钳制、松手吸附、空中松手飞走)、停窗跟随、勿扰 / 锁屏 / 系统睡眠的显隐与停表、屎落到最近的表面并在窗口消失后重落(重落只发舞台)、访客停稳后对唱、主题换装、追踪词汇、事件定向发(舞台事件只发舞台,渲染器事件只发主窗)、阴影与树枝变了才发、**舞台还没就绪时**:阴影不记"已发"缓存 / 就绪后补发一次,裂纹记下来 / 就绪后按序补发、攒着有上限 |
| `shell/geom.rs` | 7 | 物理像素 ↔ 本地逻辑点;阴影随高度变大变淡;树枝的预显 / 到达接管 / 0.3 秒延迟 / 拖拽即收 / 贴地面不出 |
| `shell/input.rs` | 7 | 命中掩码的解析与坏文件;按下不动 = 点击、过了阈值 = 拖拽且保持抓取偏移、松手结束;**拿仓库里真实的 `hit.bin` 对一遍**(生成器与解析器是一对契约) |
| `shell/prefs.rs` | 6 | `settings.json` 的往返、老键共存、脏数据钳回、从老版本 localStorage 逐键迁移(只搬一次、脏值回默认)、日期戳按日历算 |
| `shell/clock.rs` | 4 | 系统睡过一觉,脑的时钟不走;时钟回拨不倒退 |
| `shell/weather.rs` | 7 | 两个数据源、和风新旧两版协议(请求头 vs query key)、城市缓存、预警收集与托盘文案、失败静默降级与 5 分钟重试 |
| `shell/poop.rs` | 9 | 承载面监测:连续 3 次不在才重落、枚举抖一下不作数、下落中 / 唤醒宽限 / 锁屏期间不查、每秒至多一次、高 DPI 下容差按逻辑点 |
| `shell/stage.rs` | 4 | 舞台包围盒 = 工作区并集,按第一块显示器的缩放算,负坐标与坏 DPI 不出 NaN |
| `shell/runtime.rs` | 5 | 主循环:闲着 30Hz、移动 60Hz、隐藏后无限期等消息;快照对别的线程可读 |
| `shell/masks.rs` | 2 | 六个主题的掩码都嵌进来了,每个状态都有实体也都有空处;嵌的确实是素材管线写出来的那份 |
| `src/lib.rs` | 2 | 从 GitHub release 报文里取 tag 并交给 kf-core 比较(页面兜底取回的报文与自己取的走同一个解析);拿不到 tag = 当没有新版 |
| `src/prefs.rs`、`src/lan.rs` | 5 | 落盘与老键共用一个 JSON 根;虚拟网卡判据 |

**这些测试证明不了 Win32 调用本身对不对**(`SetWindowPos` 的标志、`MonitorFromWindow` 的结果、`GetAsyncKeyState` 的读数、
Tauri 从非主线程发事件 / 建窗的行为)。那部分见下面的「Windows 真机」。

## Windows 页面测试(`npm --prefix windows test`,13 条)

**页面边界(5 条,`windows/tests/renderer-only.test.mjs`)**:读页面源码,断言页面里没有移窗 / 穿透 / 轮询光标 / 读写 localStorage /
自己联网查天气查版本 / 行为逻辑,模块只剩渲染器、叫声与日志。这是"WebView 只渲染"那条边界的机器闸门——
页面里一旦又长回执行器,当场红。

**Rust↔页面契约(8 条,`windows/tests/contract.test.mjs`)**:抽脑之后 Rust 发事件、页面照着画,两边的名字只要对不上一个字母,
页面就不报错、只是永远不动——壳的单测用的是假平台,查不出这种错。所以这组测试剥掉注释、读两边的源码,逐个名字核:

- 页面监听的每个事件都有人发;Rust 发的每个事件都有页面在听(两个方向都抓打错字与上一次改造留下的死发射);
- 页面发给 Rust 的事件 Rust 都在听;页面调的命令都在 `generate_handler!` 里,注册的命令也都有页面在调;
- 页面从载荷里取的每个键,Rust(经由 `json!` 字面量,或 `fx` 这类包装函数的调用点)都给了;
- 两边都不许出现动态拼出来的事件名 / 命令名(测试看不清,出现即红);两边都读到了足够多的东西(解析失效时不许静默变绿)。

它只认源码里的字面量,所以**加 / 改事件、命令、载荷键之后必跑**。反向验证过:事件名打错、载荷少一个键、命令不注册、
页面多取一个键,四种都被抓住。

## HTML 渲染冒烟(Windows)

```bash
npm --prefix windows run build     # 先出 windows/dist
bash tools/render_smoke.sh         # 需要 Chrome / Edge,可用 CHROME_BIN 指定
```

脚本用 `tools/render_smoke.py serve` 在 `dist` 起一个本地 http 服务,用 headless Chrome `--dump-dom` 真渲染后断言,分两段。

**一、不在 Tauri 里也要能画的(直接渲染)**:`update.html` 的 found / latest / error / guide / about / install(手动、自动)
各状态的按钮数与文案、关于窗的版本行、`settings.html` 的 `lanOn` / `lanDuet` / `wxKeyTest` / `themes` / `langs` 五个控件。

**二、带 Tauri 桩的三页(主窗渲染器 `index.html`、特效舞台 `poop.html`、裂纹舞台 `crack.html`)**:这三页一上来就
`invoke` / `listen`,离开 Tauri 一步走不了。服务器往它们的 `<head>` 里注入 `tools/render_smoke_stub.js`:伪造
`window.__TAURI_INTERNALS__`(与 `@tauri-apps/api/mocks.js` 同一套接口),按页面把 Rust 会发的事件演一遍,
页面自己把逐项结论写进 `<pre id="kf-report">`,`tools/render_smoke.py check` 读走判定。

| 页面 | 项数 | 演什么 |
|---|---|---|
| 主窗渲染器 | 49 | 按 `renderer_state` 画出第一帧与朝向;17 个监听都挂上了;脑的 21 种动画状态在素材表里都有序列、渲染器换得出帧;朝向、原地换装、速度 / 声音 / 睡眠 / 静音 / 媒体 / 语言事件;**整条手动检查更新的流程**:开弹窗 → 先问 Rust → Rust 连不上 → 页面网络栈兜底取回报文(桩里拦下这次 fetch,不出网)→ 交给 Rust → 结果发给弹窗 |
| 特效舞台 | 33 | 握手报 `child-ready`;阴影与树枝画在载荷说的位置、发隐藏就收;12 种特效当场加东西;访客首帧穿来客皮肤;屎落下、落定、重落;`stage-origin` 平移 |
| 裂纹舞台 | 9 | 握手;啄一下有裂纹、再啄变多(累积)、清屏擦干净 |

反向验证过:页面在初始化就死 → 报"没交报告";处理函数抛错 → 带堆栈报出来;少挂一个监听 → 报出来。

**它证的是"页面逻辑活"**:初始化跑完、该挂的监听挂上、事件来了画得出来、全程不抛错。
**它不证**:真实渲染节奏(headless 的虚拟时间只快进定时器、不出合成帧,桩里把 `requestAnimationFrame` 换成了按定时器走)、
WebView2 的真实行为、Win32 那一侧、坐标在真屏幕上对不对。

**为什么需要它**:Windows 关于窗的按钮从 v1.7.4 到 v1.7.24 没渲染出来过,而 build 和 grep 一直是绿的。
build 只证明代码在,这里证明页面活。改过任何 `.html` 内联脚本都应该跑一次。

**本地手验 dist 页面必须走 http**:`file://` 下 module 脚本被 CORS 拦掉,会误判成"整页脚本没跑"。

## Windows 真机(待补)

Rust 壳还没在真 Windows 上跑过:开发机是 Mac,测试机 在这一批工作期间一直离线。
交叉编译过、单测过、页面冒烟过,都不等于"装上能跑"。机器上线后按下面的顺序过一遍,前一步不过不看后一步:

1. **起来**:装包 → 进程在、托盘在、鸟出现在右下角并破壳;`kf.log` 里有 `stage: poop 就绪`;地面有阴影。
2. **交互**:光标到鸟身上能点(害羞 + 叫),别处点击穿透;拖拽跟手、钳在工作区内;在窗口上沿附近松手吸附并跟随;空中松手飞走。
3. **行为**:等 2 分钟,飞 / 捕鱼 / 唱 / 打盹 / 日光浴 / 啄屏 / 停窗各出现至少一次;`KF_TRACE=1` 的追踪与 Mac 的同一套词。
4. **显隐与电源**:显示 / 隐藏往返;勿扰(全屏视频)隐身与恢复;锁屏停表、解锁赖床后恢复;合盖再开盖不卡、不补发。
5. **设置窗**:六个控件在;每项改了立刻生效(拖活跃度、切主题、换语言);老版本的 localStorage 设置迁进来(升级安装后主题 / 活跃度 / 城市 / 亲密度都在)。
6. **更新**:旧版本点「检查更新…」走完整条流程。
7. **常驻**:任务管理器里 CPU、内存、窗口数跑 1 小时不涨;隐藏 / 锁屏时接近 0。

逐项的完整验收见 [ACCEPTANCE.md](ACCEPTANCE.md)。

## CI 静态门(`.github/workflows/lint.yml`)

推送和 PR 触发(路径过滤:`kf-core/**`、`windows/**`、`Sources/**`、`Tests/**`、`tools/**`、`Package.swift`、workflows),四个 job:

| job | 门 |
|---|---|
| `workflows-yaml` | 每个 workflow 文件可被 YAML 解析(heredoc 顶格写坏 release.yml 的事故防线) |
| `core-check`(ubuntu) | `kf-core` 的 `cargo test`;C ABI 头文件与导出函数一致(`tools/check_ffi.sh`) |
| `windows-check`(windows-latest) | 禁 `as any` / `: any`;禁 `new URL(…, import.meta.env.BASE_URL)`;`npm test`;`npm run build`;渲染冒烟;`cargo test`;`kf-core` 的 `cargo test`;版本号三处一致;`cargo check` |
| `mac-check`(macos-latest) | `kf-core` 的 `cargo test`;`swift build`;`swift run kf-tests` |

发版流水线(`release.yml`,推 `v*` tag 触发)另有两道测试门:native-mac 跑 `kf-tests`,Windows 跑 `npm test`。

## 手动回归清单(发版前)

> 自动化覆盖不了的部分。**Windows 端目前没有可交互的自动化环境**,这一节对 Windows 尤其重要:
> 跨平台编译 + ssh 只能验日志,托盘点击、窗口画面都要真人看。

1. **交互**:点击 = 害羞 + 叫;拖动跟手;拖到窗口上沿 / 任务栏附近松手 → 吸附;空中松手 → 飞走
2. **行为**:等 2 分钟,走(只在地面)/ 飞 / 捕鱼(悬停 - 俯冲 - 水花 - 叼鱼 - 吞)/ 唱(音符)/ 打盹(zzz)/ 日光浴 / 啄屏(裂纹)/ 停窗(跟随窗口移动,窗口关了飞走)
3. **屎**:吃完几秒后拉;落在窗口上沿;窗口移走屎重新掉;8 坨上限
4. **树枝**:悬空歇脚时**树枝先到**;窗口从脚下扫过树枝不闪
5. **主题**:切 6 个主题,鸟 / 阴影 / 树枝 / 屎 / 特效全跟;切完主题拉屎 + 裂纹还在
6. **显示 / 隐藏**:隐藏 = 翻肚掉出;显示 = 破壳;隐藏状态锁屏一夜不耗电
7. **睡眠唤醒(重点)**:合盖 10 分钟 → 开盖:不卡、不叫、树枝稳、坐屎不动、鸟赖床几秒再醒
8. **托盘**:左键开菜单;各项可用;开机自启勾选状态正确;不可用的动作是灰的
9. **多屏**(有条件):副屏拖鸟,屎 / 裂纹 / 特效在副屏可见
10. **连续运行 1 小时**:任务管理器 CPU < 5%、内存平稳、窗口数不涨
11. **高 DPI(125% / 150%,重点)**:飞 / 捕鱼全程在屏内不出右缘;阴影贴任务栏不悬空;屎落在窗口上沿;
    召唤过来时树枝正在脚下;拖拽吸附距离跟 100% 时手感一致;开机登录后鸟是完整的(不是只剩头部)
12. **更新**:旧版本点「检查更新…」→ 发现新版 → 下载并更新 → 自动重启进新版;断网时失败框可读

逐版本的完整验收项见 [ACCEPTANCE.md](ACCEPTANCE.md)。

## 措辞纪律(对 AI 自己)

汇报"修完"必须附**验证方式**,四档明说:

- ✅ 编译过(tsc / swift / cargo,只保证语法)
- ✅ 单测过(纯函数行为)
- ✅ 场景过(run_tests.sh,保证时序行为)
- ✅ 交叉编译过(只保证 Windows 那层能编出来;**不算跑过**,不能当"Windows 上已验证"报)
- ✅ 快照过(像素校验,保证渲染)
- ⚠️ 仅推理(静态读码,**不算验证**)

"已知问题清零" ≠ "没有 bug";禁止把推理当验证汇报,禁止 commit 声称未经验证的修复。
