# 测试 · 翡 KingfisherPet

## 分层总览

| 层 | 覆盖什么 | 命令 | 规模 | 在哪跑 |
|---|---|---|---|---|
| **kf-core 单测 + 脑模拟器** | 共享核心:脑的全部动作与不变量(无头模拟器,假时钟 + 种子随机)、成长 / 局域网 / 昼夜 / 天气的纯函数、C ABI;两端原来的对账用例并成一份 | `cd kf-core && cargo test` | 117 条(46 模拟 + 27 单元 + 44 对账) | 本机、`lint.yml`(core-check、mac-check、windows-check)、`release.yml`(native-mac) |
| Mac 纯逻辑单测 | 版本比较、Settings clamp、语言回退、昼夜节律、天气映射、成长的规则与持久化、局域网编解码 / 冷却 / 令牌、和风新版判定;成长一节经 Swift 包装直打真脑 | `swift run kf-tests` | 172 条 | 本机、`lint.yml`(mac-check)、`release.yml`(native-mac) |
| Windows 纯逻辑单测 | 与 Mac 同口径的纯函数(`windows/src/*.mjs`) | `npm --prefix windows test` | 40 条 | 本机、`lint.yml`(windows-check)、`release.yml`(build) |
| Rust 单测 | `lan.rs` 的纯函数:主机名派生、令牌判定、虚拟网卡判据、主题消毒 | `cd windows/src-tauri && cargo test` | 4 条 | 本机、`lint.yml`(windows-check) |
| Mac 场景回归 | 真进程跑剧本,日志断言 + 快照像素校验 + **追踪对账**(脑与壳对"鸟在哪"始终一致、落点在屏内) | `./tools/run_tests.sh [场景…]` | 7 个场景 | 仅本机(需图形会话) |
| HTML 渲染冒烟 | headless 真渲染 `dist` 页面,断言按钮 / 控件存在 | `bash tools/render_smoke.sh` | update 全部状态 + settings 五控件 | 本机、`lint.yml`(windows-check) |
| CI 静态门 | 见下 | 推送即跑 | — | `lint.yml` |

**没被覆盖的**:壳层——窗口、拖拽、多屏、特效的真实呈现,两端都只有场景回归和人工观察;Windows 的行为
(`behavior.ts`)在它接上脑之前(WP4)仍然没有任何单元测试。睡眠 / 锁屏 / 勿扰 / 动作打断这些反复出事的**决策**现在在脑里,
由模拟器覆盖;它们在真机上"演得对不对"仍要靠场景与真人。

## 纯逻辑单测(三套)

- **Mac**:`Tests/KingfisherPetTests/main.swift`,零依赖 runner(本机命令行工具没有 XCTest / swift-testing),断言失败 exit 1。
- **Windows**:`windows/tests/*.test.mjs`,node --test。被测的纯函数放在 `.mjs` 里,测试直接 import 同一份源码。
  `package.json` 的 test script 是显式文件列表,**新增测试文件要同步清单**。
- **Rust**:`windows/src-tauri/src/lan.rs` 的 `#[cfg(test)] mod tests`。

**kf-core**:`kf-core/tests/brain_sim.rs` 用 `brain::sim::Sim`(假时钟、假桌面窗口、会回答查询的假壳)驱动真的 `Brain`:
6 个种子各跑 2 个虚拟小时,断言不出屏、不停摆、特效不堆积、成长不越界、说不用节拍的那一拍不产生命令、
显示着的鸟一直要节拍;另有每个动作"能触发、能走完、走完回 idle"的覆盖测试,以及时长随动画速度缩放、同种子同行为等契约细节。
`tests/win_parity.rs` 是两端原来的对账用例(Mac kf-tests 与 Windows node tests 的同口径断言)并进核心后的那一份。
`src/ffi.rs` 的单元测试直接打 C ABI。

**Windows**:行为接脑之前,`windows/src/*.mjs` 里仍有一份纯函数实现(`shared.mjs` / `weather.mjs` / `growth.mjs`),
与核心各一份、断言同一组用例——WP4 删掉它们之后,双实现就只剩历史。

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

## HTML 渲染冒烟(Windows)

```bash
npm --prefix windows run build     # 先出 windows/dist
bash tools/render_smoke.sh         # 需要 Chrome / Edge,可用 CHROME_BIN 指定
```

脚本在 `dist` 起一个本地 http 服务,用 headless Chrome `--dump-dom` 真渲染后断言:
`update.html` 的 found / latest / error / guide / about / install(手动、自动)各状态的按钮数与文案、
关于窗的版本行、`settings.html` 的 `lanOn` / `lanDuet` / `wxKeyTest` / `themes` / `langs` 五个控件。

**为什么需要它**:Windows 关于窗的按钮从 v1.7.4 到 v1.7.24 没渲染出来过,而 build 和 grep 一直是绿的。
build 只证明代码在,这里证明页面活。改过任何 `.html` 内联脚本都应该跑一次。

**本地手验 dist 页面必须走 http**:`file://` 下 module 脚本被 CORS 拦掉,会误判成"整页脚本没跑"。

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
- ✅ 快照过(像素校验,保证渲染)
- ⚠️ 仅推理(静态读码,**不算验证**)

"已知问题清零" ≠ "没有 bug";禁止把推理当验证汇报,禁止 commit 声称未经验证的修复。
