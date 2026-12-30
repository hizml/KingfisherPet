> 历史开发记录。当前资源、验收和构建说明见 [2.1](2.1.md)。

# 踩坑档案 · 翡 KingfisherPet

> 全是真实踩过的坑(多数各耗过多轮排障),按领域分组。每条:**现象 → 根因 → 做法**。
> 改到对应领域之前扫一眼对应小节,能省掉一次重复排障。
> 纪律层面的规律见 [DECISIONS.md §8](DECISIONS.md);架构与不变量见根目录 [CLAUDE.md](../CLAUDE.md)。

## macOS / AppKit

- **手控菜单项置灰不生效**:`NSMenu.autoenablesItems` 默认 `true`,系统按响应链自动启用会覆盖 `isEnabled = false`
  (现象:动作项照样能点,而无 action 的纯状态行恒灰)。凡手动控制启用态,先 `menu.autoenablesItems = false`。
- **单行输入框容得下换行**:macOS 的单行 `NSTextField` 天生"回车敲不进但粘贴带得进"。
  配方:自定义 `NSFormatter`,`isPartialStringValid` 里遇换行就 `newString?.pointee = 净化串` 并返回 `false`。
  macOS 26 SDK 下这些重写的参数是 Optional 指针(`AutoreleasingUnsafeMutablePointer<NSString?>?`、`Any?`),非 Optional 签名报 cannot override。
- **accessory 应用(不占 Dock)里文本框 Cmd+V / C / A 全部失效**:没有 Edit 菜单 = 快捷键没有派发目标,与控件无关。
  启动时装一个**隐藏的主菜单**,只放一个 Edit 菜单(`cut`/`copy`/`paste`/`selectAll` 标准选择器),不显示但派发链接通。
- **无框按钮白底白字**:`contentTintColor` 在 `isBordered = false` 的按钮上解析不可靠,`.labelColor` 的明暗判定与 `NSColor(name:)` 底色不一致。
  构建时按 `NSApp.effectiveAppearance.bestMatch([.darkAqua, .aqua])` 显式配对文字色。
- **进度条 62% 只画出 2%**:`NSProgressIndicator` 默认 `isIndeterminate = true`,不定态下 `doubleValue` 根本不画。定态进度必须显式置 `false`。
- **自绘窗口"创建即消失"或"进度窗秒没"**:`NSWindow` 不自持,局部变量出作用域即释放。每个自绘窗口都要显式找持有者。
- **自绘弹窗点击无反应**:按钮回调走了 `onClose` 而不是外部挂的 `onAction`。统一按 `(onAction ?? onClose)` 派发。
- **全屏检测取前台应用恒返回空**:`AXUIElementCreateSystemWide` 的 `focusedApplication` 对 Chromium 系(Edge / Chrome / Electron)恒 -25212 NoValue,原生应用正常——
  伪装成"授权问题"的系统坑。取前台一律 `NSWorkspace` 拿 pid 后 `AXUIElementCreateApplication` 直连。
- **系统放音状态拿不到**:GUI 进程内调 MediaRemote,自编二进制恒读 0 / nil,整个被 mediaserverd 屏蔽;只有苹果签名的无身份进程(`osascript`)读得到。
  现行方案:`osascript` 单进程读 rate + 时间戳 + elapsed,吞叫 ⟺ rate > 0 且(时间戳龄 ≤ 180 秒 或 跨叫声快照在推进)。
  JXA 里读 `NSNumber` 必须先 `.js + ""` 再 `parseFloat`,否则 NaN → JSON null。
- **托盘菜单点不动 / 枚举受限**:自动化(A System Events)操作 `NSStatusItem` 菜单不可靠,托盘菜单的点击验收只能靠人。
- **锁屏一次贴图冻在最后一帧**:睡眠 / 锁屏时挂起了逐帧 timer,但正常解锁路径忘了 resume。suspend 与 resume 必须成对审计,别只补异常路径。
- **睡眠 / 锁屏纪律**:锁屏(`screenIsLocked`)不是系统睡眠(进程不挂起),但两者都要 suspend 全部常驻 timer;
  睡眠期间不能留任何待处理 timer / `asyncAfter`,否则唤醒时密集补发,堆出几十个特效卡死。
- **`defaults delete` 后键复活**:运行中的应用退出时会把缓存回写。清理测试机的 defaults 先 `pkill` 应用再删。
- **布局早期取尺寸差一倍**:`contentView.bounds` 在窗口布局早期返回过 640×560(2 倍假值)。布局几何一律用与 `contentRect` 一致的字面常量。
- **改容器尺寸后控件"滚到底也看不到"**:视图 frame 变了,已布好的子视图坐标系不会跟着重映射。改坐标系前先安排旧子视图。
- **改了"数据文件"没生效**:先 grep 谁在读它。没有消费方的文件改了等于没改,还会制造"已修"的假象。
- **`CALayer.contents` 比较**:不要写 `contents as? CGImage`(Swift 报"对 CF 类型条件向下转换永远成功")。用帧名字符串去重。
- **从终端 / `.command` 启动的 GUI 子进程会随会话被 SIGHUP 整组带走**。启动器用 `nohup … & disown`;验证法是对进程组 `kill -HUP` 后 `pgrep` 仍活。
- **锁屏 / 熄屏下跑自动化场景全是假阴性**:`.optionOnScreenOnly` 在锁屏会话里数不到普通窗口。
  跑之前先查屏:`swift -e 'import CoreGraphics; print(CGDisplayIsAsleep(CGMainDisplayID()))'`;`caffeinate -u` 只唤醒面板、不解锁。

## 签名 / 公证 / 钥匙串

- **辅助功能授权随升级失效的根因是签名不稳定**。本地与 CI 统一用同一个签名身份,授权一次就一直有效;
  开发期反复重编译换了签名会让授权失效,表现为引导弹窗反复出现。
- **导入 Developer ID 证书后 `find-identity` 仍是 0 valid**(`CSSMERR_TP_NOT_TRUSTED`)= 缺 Apple G2 中介证书。
  CI runner 镜像同样缺。G2 是公开物,已入库 `tools/certs/`,CI 导入临时钥匙串。
  注意从 Apple 官网下载时的文件名:错误的 URL 返回的是一张 HTML 页面。
- **`openssl pkcs12` 导出的 p12 钥匙串导入报 MAC verification failed**:新版 OpenSSL 默认的 PKCS12 参数与 macOS 钥匙串不兼容,加 `-legacy`。
  CI Secrets 里的 p12 报同样的错,多半是内容与本地实证过的不是同一份,而不是命令写错。
- **钥匙串首次触达会弹 GUI 要密码**:脚本内首次 `codesign` 可能因此失败(退回自签),手工直跑一次同命令并选"始终允许"即可;
  CI 临时钥匙串用 `set-key-partition-list` 预授权。
- **熄屏唤醒(dark wake)下 `security export` 直接拒绝**("In dark wake, no UI possible")。导出前先 `caffeinate -u`;别把流程建立在 export 上。
- **`security` 命令的小坑**:`find-certificate -c 名 -a -Z` 取 SHA-1 再按 `-Z` 删,否则同名证书 ambiguous;
  `list-keychains` 没有 `-r` 选项(`set -e` 下会挂);`set-key-partition-list` 的 `-s` 是无效参数,命令失败后 codesign 拿不到私钥会静默回退。
- **公证是发版承诺,不出半吊子产物**:`notarytool` 失败要 `exit 1`;`staple` 失败只警告(在线公证仍有效)。
  发版验证三件:下载产物 `spctl -a -vv` → accepted / Notarized Developer ID;`xcrun stapler validate` 通过;`Info.plist` 版本正确。

## SwiftPM / 命令行工具

- **本机 CommandLineTools 既无 XCTest 也无 swift-testing**。单测用零依赖 runner(`Tests/KingfisherPetTests`,断言失败 exit 1),CLT 与 CI 通用。
- **executable 依赖 executable 会双 main 撞链接**(能编译、链接死)。拆成 core 库 + 薄壳,测试 runner 链接 core。
  被测符号需要 `public`;供测试调用的 `static` 必须显式 `public`。
- **`grep` 管道会吞掉上游失败**:`swift build | grep -E "error"` 匹配到错误行反而 exit 0,后面的 `&&` 照跑。
  闸门必须判真实退出码,或亲见 `Build complete` 再提交。
- **移动项目目录后 SwiftPM 报 module cache 旧路径错**:`rm -rf .build` 再编(缓存含绝对路径)。
- **工具的非交互 shell 里 `npm` / `cargo` 可能不在 PATH**(nvm 与 `~/.cargo/env` 只在交互 shell 里加载)。显式 `export PATH` 再跑。
- **`strings` 默认只提 ASCII**:验证二进制里的中文字符串用 `grep -ac` 直接搜。
- **`getbbox()` 对 RGBA 差异图可能返回 None**:像素级比对要先把差值图二值化再统计;视觉判定要多倍放大、多轮交叉。
- **Rust 静态库接进 SwiftPM**(2026-12-23 spike 验证):C 目标 + `publicHeadersPath` + `linkerSettings([.linkedLibrary(…), .unsafeFlags(["-L", …])])`,
  做法见 [PLAN-kf-core.md §5](PLAN-kf-core.md)。`swift build` 之前必须先 `cargo build`,否则是一屏 undefined symbol。
  Apple 自带的 `nm` 读不了 Rust 1.97 产出的归档(每个目标文件报一行 `Unknown attribute kind (105)`),不影响链接与运行。

## Tauri 2 / WebView2 / vite(Windows)

- **CSP 只在打包版注入**。dev(`devUrl`)下不注入,前端 `fetch` 外部 API 全正常,生产被 `default-src 'self'` 兜底拦掉——"只在发布版坏"的一整类问题。
  新增外部请求必须同步 `tauri.conf.json` 的 `connect-src`,并打一次包实测。
- **新建的 `WebviewWindow` 必须加进 `capabilities/default.json` 的 `windows` 列表**,否则整窗 IPC 不通(含 `invoke`),而且静默。
- **权限缺失时 IPC 调用被 deny**:新增 `invoke` 前对账 permissions(如 `setSize` 要 `core:window:allow-set-size`,updater 要 `updater:default` + `process:allow-restart`)。
- **Tauri v2 的 `invoke` 必须传全部参数,`Option<T>` 也不例外**:JS 侧只传一个键,对 `fn cmd(on: Option<bool>, allow: Option<String>, …)` 会直接报错;
  被 `.catch(() => {})` 吞掉 = 状态永远存不上且零报错。多参数命令每次全键显式传,用不到的传 `null`;`catch` 里至少 `emit("log", …)`。
- **`.html` 里的内联脚本是纯 JS**:TS 语法(类型标注、`as`、`!`)直接 Build failed;目标 es2021 没有顶层 await,用动态 `import().then()` 链。
  `tsc --noEmit` 不查 html,**改完内联脚本必须跑一次 `npm run build`**。
- **TDZ(暂时性死区)一声崩掉整个脚本**:`const` 声明前立即调用一个内部引用了后声明 `const` 的函数 → `ReferenceError`,
  后面全部事件绑定都没挂上,"一因多症"。初始化调用一律放在全部 `const` 声明之后(文件末尾)。同一个坑修过两次,第二次是修复自己引入的。
- **`new URL(x, import.meta.env.BASE_URL)` 运行时抛 Invalid URL**:vite 的 `BASE_URL` 是 `"/"`,不是合法 base。排在后面的 DOM 创建全灭。
  资产路径一律模板串拼接 `${import.meta.env.BASE_URL}Sprites/…`;**关键控件先创建,装饰性元素放最后**。
- **vite 入口里用 `emit` / `listen` 必须 `import`**:vite 不查未定义的全局标识符,build 过、运行时 ReferenceError。改完 grep 自检"用了什么 → import 了什么"。
- **headless 验证 dist 页面必须走 http,不能 `file://`**:module 脚本在 `file://` 下被 CORS 全拦,症状是"整页脚本没跑",与真实产品缺陷无关。
- **同名 `.ts` / `.mjs` 歧义**:`import from "./x"` 在 `x.ts` 与 `x.mjs` 并存时 vite 解析到 `.mjs`。纯函数放 `.mjs` 供 node --test 直测时,服务层文件命名 `*svc.ts`。
- **CSS `hidden` 属性被类样式压过**:`.wxrow { display: flex }` 让 `hidden` 失效。全局补 `[hidden] { display: none !important }`。
- **逐像素点击穿透**:`setIgnoreCursorEvents(true)` 后 webview 收不到任何 `mousemove`(Tauri #6164)。做法是轮询全局光标位置
  (Rust `GetCursorPos`),换算到本地坐标查实体格。实体格(`Sprites/<theme>/hit.bin`,80×80)由 `tools/gen_sprites.py` 随帧生成、
  **编译期 `include_bytes!` 嵌进二进制**(`shell/masks.rs`)——Rust 不解码 PNG,而前端资源在生产包里是嵌进程序的,运行时磁盘上没有可读的文件
  (开发时读得到,装好之后读不到,"开发对、发布坏")。
- **不要用 Tauri 原生 `startDragging`**:那是 Win32 模态移动循环,窗口直接跟鼠标走,只能事后追着纠正,永远堵不住出界。
  现在拖拽整个在 Rust 壳里(`GetAsyncKeyState` 轮询左键 + 光标,`shell/input.rs`),页面是穿透的、不参与。
- **Rust 的 HTTP 库在 Windows 上不认 PAC 代理**:reqwest 的 `system-proxy`(hyper-util `client/proxy/matcher.rs`)只读注册表的
  `ProxyEnable` / `ProxyServer` / `ProxyOverride`,`ProxyEnable = 0` 就当没代理,不读 `AutoConfigURL`。Clash 一类工具的"PAC 模式"
  正是只写 `AutoConfigURL`,于是 Rust 直连、WebView2 走代理——同一段时间里浏览器能通、Rust 不通(2026-12-25 把查版本搬进 Rust 时带进来,
  对着库的源码才确认)。联网从页面搬进 Rust 时,用户可能走 PAC 的请求要留"页面网络栈兜底"那条路。更新插件自己下载包时同理,
  PAC 下会失败并回退浏览器(老版本就这样)。
- **`app.emit` 是广播,会落到每一个 WebView 里**(主窗、两个舞台、设置窗、弹窗),不只是发件人以为的那个窗口。
  发给某个窗口用 `emit_to`;两个舞台都监听同名事件时(握手时的 `stage-origin`),广播会让先就绪的被后到的改写。
- **舞台窗的建窗与握手是异步的**(几百毫秒),这期间发往舞台的事件直接丢。发完就记进"已发"缓存的话,那一帧永远补不回来
  (2026-12-25:启动那一拍的阴影发给了还不存在的舞台并记了缓存,鸟不动就永远没阴影;裂纹的第一次啄击也被丢掉,
  而旧实现是等握手完才发的)。就绪之前不记缓存,或把事件记下来等就绪后补发。
- **不在 Tauri 里打开页面时 `invoke` / `listen` 是同步抛的**(直接用浏览器开 `dist`),`.catch(() => …)` 接不住,整页脚本当场死。
  页面里的命令调用包成 `Promise.resolve().then(() => invoke(...)).catch(...)`;`.html` 里别用顶层 `await invoke(...)`。
  要在 headless 里测"离开 Tauri 一步走不了"的页面(主窗、舞台),注入一个假的 `window.__TAURI_INTERNALS__`
  (接口与 `@tauri-apps/api/mocks.js` 一致;`tools/render_smoke_stub.js`)。
- **headless Chrome 的 `--virtual-time-budget` 只快进定时器,不出合成帧**:`requestAnimationFrame` 整个过程只触发一次
  (2026-12-25 实测:定时器 157 次,rAF 1 次)。靠"下一帧再动"的页面逻辑(屎下落、访客逐帧飞)在冒烟里根本没执行,而冒烟是绿的。
  桩里把 rAF 换成按定时器走;读回来的 `style.transition` 是浏览器序列化过的写法(逗号后带空格),别拿页面写的原串去比。
- **Windows 上 Python 的标准输入输出默认不是 UTF-8**(Git Bash 的 runner 上是 cp1252):打印一句带中文的"通过"就
  `UnicodeEncodeError`(2026-12-25 冒烟脚本第一次上 CI:三个页面其实都过了,死在打印结论那一行);读 UTF-8 的 JSON 则是
  `UnicodeDecodeError`(发版版本门踩过)。脚本入口把 `sys.stdin / stdout / stderr` 一律 `reconfigure(encoding="utf-8")`,
  文件读写显式写 `encoding="utf-8"`。本地 macOS 永远是 UTF-8,测不出来。
- **`npm test` 的脚本里不能用通配符,也不能用目录参数**:`node --test tests/*.test.mjs` 在 Mac 上由 zsh 展开、本地绿;
  Windows 上 npm 经 cmd 跑脚本,cmd 不展开,CI 钉的 Node 20 也不自己展开 → `Could not find '…\*.test.mjs'`,CI 必红
  (2026-12-25 一度改成了通配符,写踩坑档案时才对着 CI 的 Node 版本与 shell 看出来)。目录参数 `node --test tests`
  在 Node 26 又是 MODULE_NOT_FOUND。显式文件列表能跑但新增文件时容易忘了登记(漏了 = 那份测试静默不跑)。
  所以入口是 `tests/run.mjs`:自己列目录下的 `*.test.mjs` 再交给 `node --test`。改 `package.json` 的 test 脚本前,
  先看 `lint.yml` 的 `windows-check` 用的是哪个 Node、哪种 shell。
- **`show()` 会抢前台焦点**:显示用 `SetWindowPos(SWP_SHOWWINDOW | SWP_NOACTIVATE)`。
  但舞台窗的隐藏 / 显示必须走 tauri 的 `show()` / `hide()`——只做原生 `SetWindowPos` 的话窗口亮了、wry 仍认为它隐藏,WebView2 控制器不恢复,页面全空。
- **置顶带内"谁刚置顶谁在上"**:JS 每次 `setPosition` 内部都会 `SetWindowPos(HWND_TOPMOST)`,把鸟窗抬到舞台窗之上(树枝被鸟盖住)。
  任何一次 TOPMOST 断言都会打乱层级,所以统一收敛:**先 crack、再 main、最后 poop**(顺序反了裂纹就盖住鸟),由看门狗周期重排。
- **开机后贴图被裁只剩头部**:登录早期系统缩放常在自启应用启动之后才生效(100% → 150%),窗口物理尺寸停在开机小值,页面已按新 DPR 渲染。
  启动头 15 秒主动对账 4 次 + 看门狗周期兜底,物理尺寸 ≠ 160 × scale 就重设为 160 逻辑。
- **跨不同 DPI 的显示器拖动**窗口物理尺寸不会自动跟着变。监听 `onScaleChanged` 重设逻辑尺寸。
- **主窗 WebView 崩死时 JS 看门狗同归于尽**,必须有 Rust 侧兜底:心跳丢失 > 120 秒重载主窗页面;窗口跑出所有显示器则拉回。
- **RDP 断开重连、窗口最小化后会话无前台窗口**,合成器可能已丢,表现为贴图消失。检测到会话回前台就重载主窗页面自愈。
- **WebView2 的全部流量走系统代理**,`curl.exe` 不走。查 WebView2 的网络问题要看注册表 `HKCU\Internet Settings` 的 `ProxyEnable` / `ProxyServer`,
  并用走系统代理的工具复现;`curl` 全通不说明 WebView2 能通。
- **Win11 默认把新托盘图标收进溢出区**,没有安装器可用的"指定常显"API。唯一受支持路径是引导用户去任务栏设置里手动打开,所以做了一次性引导。
- **托盘菜单刚关闭就立即 `set_menu`**,下次打开会显示异常(缩成一小块)。重建延迟 250 毫秒并防抖。
- **NSIS 自定义图**(`installerIcon` / `headerImage` 150×57 / `sidebarImage` 164×314)必须是 24 位 BMP(无 alpha);`displayLanguageSelector: false` = 语言随系统。
  验证:`7z` 解开 setup.exe 后找 `modern-wizard.bmp` / `modern-header.bmp`。

## Rust / Windows crate

- **`cfg(windows)` 门住的代码在 Mac 上 `cargo check` 静默跳过**。Mac 上必须跑
  `cargo check --target x86_64-pc-windows-gnu`(CI lint 同款),否则 Windows 专属的编译错要等 tag 触发 release 才暴露。
- **crate 根有 `mod windows` 时,裸名 `windows` 解析到本地模块**,遮蔽外部 crate。显式写 `::windows::…`。
- **`windows` crate 0.61 的类型常搬家**:`GetProcessMemoryInfo` / `PROCESS_MEMORY_COUNTERS` 在 `Win32::System::ProcessStatus`(不在 Diagnostics::Debug);
  `PCWSTR` 在 `windows::core`(不在 Foundation)。以真编结果为准。
- **`mdns-sd` 0.11 的实际签名与 docs.rs 概要有出入**:`register()` 强制 host 以 `.local.` 结尾(裸计算机名会被拒);
  `ServiceInfo::new` 是 6 参泛型且返回 `Result`;IP 传 `IpAddr`;`.enable_addr_auto()` 在 `?` 之后调;resolved 服务名取 `get_fullname()`。
  泛型报错时直接去 `~/.cargo/registry/src/*/mdns-sd-0.11*/src/` 读 impl。
- **多网卡主机上 mDNS 的组播源地址不稳定**:WSL / Hyper-V 内部交换机会抢组播源,接收端按 RFC 6762 当成异网段包丢弃,双端互不可见。
  注册时排除虚拟网卡(按 IfType 与名称标识)。
- **网络服务的并发三条**:锁内绝不做网络 IO(持锁写 TCP = 一个坏邻居冻结全局);资源先 bind / 注册成功再置 running(否则失败残留 = 永久假启动);
  stop 完整回收(广播 BYE → 逐个 shutdown → 关 listener,心跳线程按代际退出)。
- **读层行长上限要在读时强制**:整行读入后再查是马后炮,无换行的垃圾流能撑爆内存。
- **跨线程共享的状态别用 `thread_local`**(另一个线程读不到,守护从未生效);用 `static Atomic*`。
- **`Box::leak` 做字符串常量每次调用泄漏一小块**。用 `Mutex<String>` 持有。
- **壳线程独占 `Shell`,别的线程只塞消息**:壳线程会调 `SetWindowPos`,那要等主线程处理消息;主线程(Tauri 事件循环、同步命令)
  若反过来等壳的锁就死锁。同步命令(`#[tauri::command] fn`)跑在主线程上,里面不许联网、不许等;reqwest 的 blocking 客户端
  不能进异步上下文——联网的命令写 `async fn` + `spawn_blocking`。
- **两个闭包同时可变借用同一个平台会编译不过**(屎的监测要把壳自己递给监测器,同时还得发事件):抽一个小 trait
  (`PoopDesktop`)把要用的两个方法收进去,给平台类型一个 blanket impl,监测器只认这个 trait。
- **`cargo check` 连跑两次,第二次是缓存的 0 秒**:先 `grep -c warning` 再 `tail` 的写法里,真正编译的是第一次。
  改完代码要重新数警告时先 `touch` 源文件,别把第二次的空输出当成"零警告"。
- **在 Mac 上交叉编译 Windows exe 验证行为是可行的**:mingw 链接 cdylib 会报 "export ordinal too large",临时把 crate-type 摘到只剩 `--bin` 即可(不进仓库);
  debug exe 运行需要同目录有 `WebView2Loader.dll`。

## kf-core(共享核心 / 脑 / C ABI)

- **`swift build` 不会重编 kf-core**:改了 Rust 直接 `swift build`,链的是旧归档,新增的标志位、改过的行为静默不生效
  (2026-12-24:给脑加了 `wants_tick` 标志后直接编 App,标志位永远是 0,节拍永远起不来)。`build.sh` / `run_tests.sh` 会先调 `tools/core.sh`;
  自己敲 `swift build` / `swift run` 之前先跑它。
- **Rust 的 `&'static str` 过 FFI 不能当 C 字符串**:`str` 字面量没有 NUL、在只读段里首尾相接,壳那边 `String(cString:)`
  会一路读进相邻的下一条。2026-12-24 真机追踪里看到日志"预警首现满级孵化彩蛋 rainStop 触发…"粘成一串才发现——
  一开始还误判成日志器并发写坏了,单独复现才排除。给壳的静态串一律 `&'static CStr`(`c"..."` 字面量),
  并给 FFI 加"读出来正好等于原文"的回归测试。
- **C 的东西导入 Swift 后长得不一样**:匿名枚举的常量是 `Int`(要先 `Int32(...)` 才能按位或);`#define` 宏不会导入
  (`KF_NONE` 得在头文件里改成 `enum { KF_NONE = -1 }`);`typedef struct KfBrain KfBrain` 是 `OpaquePointer`;
  `char name[48]` 是 48 个 `Int8` 的元组(长度不一,要用泛型 + `withUnsafeBytes` 读);同一头文件里的类型名
  别和 Swift 侧已有的类型重名(`WeatherKind` 撞过)。**成员不写 `public` 就是 internal**:放在 `public extension` 里的
  `struct`,它的属性与 `init` 默认仍是 internal,别的模块(test target)构造不了。
- **执行器"隐藏就停表"会把鸟冻在外面**:串门离家期间脑把 `on_screen` 置 false,但回家的计时还要走。壳不该自己猜什么时候要节拍——
  现在由 `Brain::wants_tick()` 说了算,模拟器有两条不变量守着(说不要节拍的那一拍不许产生命令;显示着的鸟必须一直要节拍)。
- **回答脑的查询不能用过期的时刻**:访客停稳的回调可能在停表很久之后才来,拿上一次节拍的时刻当"现在"会把脑的时钟拨回去。
  回答时重新取时钟。
- **用脚本批量改文件,改完核对数量**:2026-12-23 一次改写把 `growth.rs` 的内容写进了 `tests/win_parity.rs`,44 条对账用例只剩 1 条,
  `cargo test` 照样全绿;第二天对文档里的测试数才看出来。改测试文件后比对 `#[test]` / `expect(` 的数量。
- **场景测试的时序会被环境打破**:Mac 上挂着天气预警时,鸟启动 0.15 秒后被"预警首现"拉去躲雨 5–9 秒,`growth_hatch` 在 12 秒内
  轮不到孵化(时好时坏)。`KF_TEST` 下现在与勿扰巡检一样不起天气服务;`weather_acts` 场景直接调 `behavior`,不依赖服务。
- **追踪行里命令顺序≠日志顺序**:`launch` 的追踪行记在 `TEST-START` 之前(场景名是启动之后才打印的),
  按日志段对账要从进程启动前记下的行数开始,不要从 `TEST-START` 开始。

## GitHub Actions

- **`name:` 值里出现裸的 `": "`(冒号 + 空格)** 会被当成嵌套 mapping,workflow push 即 0 秒红。name 值一律加引号。
- **`run: |` 块里嵌 shell heredoc 时,heredoc 主体和终结符必须缩进到块标量层级**,顶格写会截断块标量,整个 workflow 不可解析。
  这种坏法在 lint 不解析该文件、又没推 tag 时**完全隐形**,唯一报警是「0s completed failure、log not found」的幽灵 run——别当 GitHub 抽风忽略。
  防线:`lint.yml` 的 workflows-yaml job 用 ruby psych 逐个 parse。
- **Windows runner 的 python 默认 cp1252**:`open()` 读含中文的 JSON / TOML 抛 UnicodeDecodeError,本地 macOS(UTF-8)测不出。`open(…, encoding="utf-8")`。
- **action pin 到 commit SHA 后 `with:` 输入一个都不能少**:`dtolnay/rust-toolchain` 的 SHA 形式不带默认 `toolchain`,缺了 23 秒即败。
- **job 级 `env` 里的 secrets 会被该 job 每个 `uses:` 的第三方 action 进程看到**。secrets 下沉到具体 step 的 `env`。
- **`|| echo "::error::…"` 不改变退出码**:annotation 只在界面上标红,job 照样成功。该失败就 `exit 1`。
- **把 draft 改成已发布时不传 `make_latest` 不会抢到 latest 标记**:`gh api … -X PATCH -f draft=false -f make_latest=true`。
  latest 端点还有 CDN 缓存尾巴,验证 latest 必须多路交叉;直链 `releases/latest/download/…` 在翻转前拿到的是旧包。
- **长轮询的 `gh run view` 别放后台任务**(实测多次空返回 + exit 1),前台直查。
- **本机推 GitHub 偶发 `SSL_ERROR_SYSCALL` / HTTP2 framing 错误**:等 30–60 秒重试;再不行 `git -c http.version=HTTP/1.1 push`。
  tag 推成而分支推挂时,tag 已带着提交上去了,补推分支引用即可。
- **复合命令里某一步失败会 `&&` 短路掉后面的 `git add`**:staging 类操作之后必须 `git status` 亲见再 commit。

## 网络

- **在开着代理(TUN / 系统代理)的机器上测外部可达性,不代表 App 可达**,也不代表裸网可达。
  代理境外节点会抖动:`api.github.com` 偶发 7 秒以上的尾部慢请求、TLS 握手间歇失败。
  对策是足够的超时余量 + 网络级失败快速重试一次,而不是加镜像。
- **和风是国内服务**,代理若把它的域名甩给境外节点,会间歇握手失败;代理规则里让它直连即可。
  同时代理开着时按 IP 定位会定位到节点所在地——这是砍掉 IP 定位的原因之一。
- **远程 Windows 的日志**在 `%APPDATA%\KingfisherPet\kf.log`(5 MB 封顶,超限保尾部 2 MB);Mac 在 `/tmp/kf_debug.log`(超限从头写)。
  两端都会定期写一行 `PERF` / `WATCHDOG`(CPU、RSS),用户报"卡 / 费电"直接要日志。

## 远程 Windows 测试机

- **ssh 会话里起的 GUI 进程随连接断开被收割**。常驻验证必须同一条 ssh 里"启动 → 等待 → 读日志 → 按自己记下的 PID 停掉"一条龙做完。
  停进程前必须确认目标是自己的测试实例,不是别人的。
- **`schtasks /run` 对「仅交互」任务在锁屏 / 无桌面会话时不执行**(`Last result` 267011 = 尚未运行,"成功:尝试运行"不可信)。
  锁屏且无交互会话时托盘点不了、画面看不到——这是 Windows 端一直缺少可交互验证的根因。
- **远端中文输出是 GBK**:`| iconv -f GBK -t UTF-8` 再看。
- **本地 zsh 会吞远端 PowerShell 的 `$env:`**(双引号里被展开为空,读到根目录假路径)。转义 `\$env:`,或整段用 `-EncodedCommand`(UTF-16LE base64)。
- **清理试验路由时 `route delete` 必须带 mask**:不带 mask 会按目的地址匹配所有掩码,一口气删光整段路由。
  动手前 `route print` 快照,误删按快照逐条 `route add` 恢复(重启也会自动重生成)。
