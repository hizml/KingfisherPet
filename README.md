<h1 align="center">翡 · KingfisherPet</h1>

<p align="center">
  <strong>你忙你的，它在窗边摸鱼。</strong><br>
  一只会唱歌、会串门、偶尔也会捕鱼翻车的桌面翠鸟。
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/showcase/splash.webp">
    <img src="docs/showcase/fishing.webp" width="576" alt="翡歪头盯着水里的小鱼，纵身扑下去。小鱼甩尾溜走，翡顶着一滴水坐了起来。">
  </picture>
</p>

<p align="center">
  <a href="https://hizml.github.io/KingfisherPet/">项目主页</a> · <a href="Resources/miss.wav">翻车原声</a> · <a href="docs/2.1.md">构建与测试</a> · <a href="docs/FEATURE-REGRESSION.md">旧功能复测清单</a> · <a href="#english">English</a>
</p>

## 把翡带到桌面

**2.1.6** 的小毛团有了点脾气。刚认识时，摸一下它会高兴地跳一跳。混熟了，它还会凑过来蹭蹭。要是连着戳个不停，它可会炸毛。

[下载 Windows 安装器](https://github.com/hizml/KingfisherPet/releases/download/v2.1.6/KingfisherPet_2.1.6_x64-setup.exe) · [下载 Mac 版](https://github.com/hizml/KingfisherPet/releases/download/v2.1.6/KingfisherPet-mac-native.zip) · [其他安装包](https://github.com/hizml/KingfisherPet/releases/tag/v2.1.6)

升级前先退出旧版。二代只保留「小毛团」造型，继续读取原有亲密度、孵化记录和声音设置。

| 你的电脑 | 打开方式 | 去哪里找它 |
| --- | --- | --- |
| Apple Silicon Mac，macOS 13 或更高 | 解压后移到「应用程序」，打开 `KingfisherPet.app` | 屏幕顶部菜单栏，不占 Dock |
| Windows x64，需 WebView2 Runtime | 运行 `x64-setup.exe` 安装器，也可选用 MSI | 任务栏右侧的系统托盘，也可能收在上箭头里 |

Windows 启动时先准备小鸟和特效。河畔面板还在加载、窗口响应过慢或电脑可用内存不足 256 MiB 时，点托盘可能先看到系统快捷菜单。可以直接喂鱼、开设置或选「更多互动…」。等内存和窗口响应恢复后，再点托盘会重新尝试打开插图面板。只有源码时，按[下方步骤](#自己构建)自行构建。

> 全新安装首次启动会尝试登记开机自启，可在菜单中关闭。应用会定期检查并自动安装新版。

## 先和翡玩一分钟

1. **晃晃鼠标。** 等翡醒着、闲下来，在它身旁约一只鸟宽的地方，用一秒钟来回晃两下。它会转头、拍着翅膀蹦近一点，给光标留个空。两次蹦跳之间要歇 8 秒，这时再逗它，它也可能看你一眼。手势判断在本机完成。
2. **摸摸脑袋。** 点一下鸟身。到了「熟悉」的 40 点，翡会多蹭一会儿。三秒内连点三到五下，它会炸毛，往旁边挪几步。窗台太窄时，它会用翅膀挡脸。让它缓六秒再玩吧。
3. **让它去捕鱼。** Mac 选「去捕鱼」，Windows 选「去抓条鱼」。等鱼在水里摆尾，翡会一头扎下去，叼着鱼飞回来，吃完再抖掉水珠。换成「捕鱼翻车」，看看这次谁赢。

### 留下五个第一次

Mac 点 **更多 → 成长相册**。Windows 点河畔面板顶图，或选 **更多 → 成长记录**。刚抓到的鱼可以在这里找到。再选「唱一个」和「更多 → 场景 → 捉毛毛虫」，就能添上唱歌和找虫的日子。

还剩两张留给**第一次来访的邻居**和**第一只雏鸟**。邻居要真的从另一台电脑飞来，在翡身边站稳才算。点播「小鸟来访」只看演出。亲密度到 100 点，等翡闲下来，留意那颗摇摇晃晃的蛋。

相册从这个版本开始记录，不补填旧日期。每张只在本机保存首次发生的日期，配图用随应用附带的插画，不截取桌面。

## 陪它过一天

拖着翡换个落脚点。它停在半空时，脚下会伸出一截树枝。落在窗沿或地面上，树枝就收起来了。鼠标许久不动，翡会把脑袋埋进羽毛里打个盹，夜里比白天更容易睡着。

| Mac 菜单栏里的翡 | Windows 托盘里的翡 |
| :---: | :---: |
| <img src="docs/showcase/menu-mac.webp" width="342" alt="Mac 操作面板里有喂鱼、唱歌、捕鱼、停在窗边等六个动作，下方有声音开关和试听按钮"> | <img src="site/media/windows-tray.png" width="360" alt="Windows 河畔托盘面板，包含六个动作、鸟鸣试听、设置和更多入口"> |

- **Windows** 左键或右键点托盘里的翡，打开河畔面板。点顶部的亲密度看成长记录。点「设置」切换日常、天气、邻居，窗口太小时可以向下滚动。语言在「日常」里。中键可打开系统快捷菜单。
- **Mac** 左键点菜单栏里的翡。点「更多」在原面板内翻页，点「返回」回到上一层。语言、开机自启和检查更新都在这里。主菜单和子页会随系统切换深浅色。右键仍可打开系统快捷菜单。
- **想点播小剧场？** 选「更多 → 场景」。晒太阳、躲雨、雨后抖水、雪中打颤、捉毛毛虫、炸毛、打个盹、小鸟来访和便便都能演一次，天气、时段和邻居设置保持原样。
- **它也看天吃饭。** 在「设置 → 天气」里填写城市并开启联动。Open-Meteo 无需密钥。遇上大雨，它会躲一躲，等雨停再抖掉羽毛上的水。
- **隔壁也养了一只？** 在同一局域网里，两边都打开「邻居」并互相允许，就能对唱、串门、送鱼。天气和邻居默认都关闭。
- **想安静一会儿？** 在翡所在的屏幕全屏看视频或玩游戏，它会自动隐身、静音，退出后恢复。普通窗口里检测到其他媒体播放时，它只会暂时安静。

<details>
<summary>看看深色模式下的菜单</summary>

| Mac 菜单栏 | Windows 托盘 |
| :---: | :---: |
| <img src="docs/showcase/night-mac.png" width="342" alt="深色模式下的 Mac 菜单，深青底、暖白字，底部可以打开设置和更多"> | <img src="docs/showcase/night-windows.png" width="360" alt="深色模式下的 Windows 托盘菜单，顶部显示亲密度和天气，下方可以试听鸟鸣"> |

</details>

<details>
<summary>两台电脑怎么串门？看到了邻居却不能送鱼怎么办？</summary>

1. 让两台电脑连上同一个可信的局域网，分别打开「设置 → 邻居」，开启发现。对照两边显示的代号，确认找到了对方。
2. 两边都点「允许」。只在一台电脑上允许时，还不能串门或送鱼。Windows 会在「更多 → 邻居串门与送鱼」中列出双方已确认的在线邻居。
3. 可以先送一条鱼，再试串门。同一对邻居每 30 分钟能串门一次。想听对唱，两边都打开声音和对唱，等翡自己唱起来。手动点「唱一个」只在本机播放。

若一直发现不到对方，先确认两台电脑没有连到隔离的访客网络。Windows 首次连接超时后会自动重试，保留「邻居」开启即可。

</details>

<details>
<summary>Windows 托盘菜单迟迟打不开怎么办？</summary>

点托盘里的翡，等半秒以上。若插图面板还没画出来，再点一次可请求系统快捷菜单。用鼠标中键点托盘图标可以直接打开完整系统菜单。系统繁忙时，菜单和设置窗口都可能延迟出现。若设置提示保存失败，先点「重试」。退出时如果提示可能丢失更改，选「否」返回设置。

</details>

<details>
<summary>为什么刚喂了鱼，亲密度没涨？</summary>

喂鱼每 30 分钟可加 5 点，抚摸每分钟可加 1 点。冷却期间仍会表演，正常互动每天合计最多获得 30 点。孵化后记录增加一次，亲密度回到「熟悉」的 40 点。

</details>

<details>
<summary>翡不见了，或者听不到声音？</summary>

先看看是否开着视频会议。Windows 和 macOS 14.2 及以上版本能识别部分正在使用麦克风的会议应用，如 Zoom、Teams 和腾讯会议。识别后翡也会隐身、静音。翡只查看系统报告的应用与音频活动状态，不录音。网页版会议、其他客户端或 Windows 上非默认通信麦克风可能识别不到。

先退出全屏，检查菜单里的「显示 / 隐藏」和声音开关。再点 Mac 的「试听」或 Windows 的「试听鸟鸣」。Mac 会参考全屏状态和窗口边界。多屏或特殊播放器识别不准时，可在「系统设置 → 隐私与安全性 → 辅助功能」给这份应用授权。上面的动图本身无声，可以单独打开[鸟鸣](Resources/sing.wav)和[入水声](Resources/splash.wav)。

</details>

## 翡的声音与小恶作剧

两端都可以点「更多」里的「啄一下」，看裂线从鸟嘴的落点往外长。再到「更多」里选「修复屏幕」即可清除。裂纹只是透明叠层，不修改桌面文件。自主啄屏偶尔会出现裂纹，关闭「主动啄屏幕」仍可以手动体验。

轻啾和鸣唱采用合成音效，参考[香港观鸟会的普通翠鸟鸣声介绍](https://avifauna.hkbws.org.hk/species/0200/028300)，使用短促、略向下滑的哨声。没有使用野外录音。连续轻啾会换调，光标离得远时声音更轻。入水声也调低了。上面的音频链接播放原始素材，实际桌宠还会按动作调整音量。

## 这只鸟的来历

2018 年，同事给我分享了一只小鸟，Windows 上一个不到 1 MB 的小程序，叫 **尘.exe**。它就躺在我的微信收藏里，一直没删。

工作里无聊的时光，多半是它陪着熬过去的。无聊的时候看它蹦跶两下，心情总会好一点。

后来想再养一只，发现它没有 Mac 版。于是我和 AI 一起写了这只翠鸟，让它能在 Mac 和 Windows 的窗口边上落脚。

这是一封写给老朋友的情书。你心里的那个「尘」，也值得被做出来。

## 自己构建

Mac 和 Windows 共用一套 [Rust 行为核心](kf-core/)。它决定翡何时起飞、去哪里落脚、什么时候打盹。Mac 通过 C 接口接入 Swift 和 AppKit，Windows 直接在 Tauri 中调用 Rust。

仓库已包含 **25 组动作、448 张透明动画帧、15 张特效图和 14 段音效**。第一次构建无需另行渲染。以下命令都从包含 `VERSION` 的项目根目录运行。

**macOS** · 安装 Swift 6 命令行工具和 Rust stable 后执行

```sh
KF_NO_LAUNCH=1 KF_LOCAL_SIGN=1 bash build.sh
open build/KingfisherPet.app
```

**Windows** · 准备 Rust stable、Node.js、WebView2 及 Tauri 所需的 Windows C++ 构建工具后执行

```powershell
npm --prefix windows ci
npm --prefix windows run build
cargo build --locked --release --manifest-path windows/src-tauri/Cargo.toml --features tauri/custom-protocol
```

在 `windows/src-tauri/target/release/` 找到 `kingfisherpet.exe` 和配套的 `WebView2Loader.dll`。打开 `site/index.html` 即可在本地预览主页，下载链接指向 GitHub Releases。

[构建与验证](docs/2.1.md) · [动画与拟音的制作过程](tools/fluff/README.md) · [MIT 许可](LICENSE)

## English

[Windows x64](https://github.com/hizml/KingfisherPet/releases/download/v2.1.6/KingfisherPet_2.1.6_x64-setup.exe) · [Mac (Apple Silicon)](https://github.com/hizml/KingfisherPet/releases/download/v2.1.6/KingfisherPet-mac-native.zip) · [All release files](https://github.com/hizml/KingfisherPet/releases/tag/v2.1.6)

Open **More → Scenes** to play one of nine short scenes. To follow local weather, open Settings → Weather and enter a city. The Open-Meteo option needs no API key. Both weather and neighbor discovery are opt-in.

**Fei** is a tiny desktop kingfisher for Apple Silicon Macs running macOS 13 or later and x64 Windows PCs with WebView2. Click to say hello, drag Fei to a new perch or open the menu bar or tray icon. Pick **Mishap** to see the little fish get away. Choose **Fishing** on Mac or **Catch a fish** on Windows to watch Fei dive and bring it back. Open **More** to peck or repair the screen.

Wave the pointer beside Fei twice. As you grow closer, Fei hops a little farther and lingers for a nuzzle. Too many taps in a row? Give those ruffled feathers a few seconds to settle.

Visit **More → First moments** on Mac or **More → Growth** on Windows to see the first catch, song, bug hunt, visit from a paired neighbor and hatchling. Starting with 2.1.6, Fei saves each date locally and uses built-in illustrations. The album never captures your desktop.

If the Windows tray panel is still loading, try the quick menu or middle-click the tray icon for the full system menu. Fei hides during full-screen playback on its display. Some desktop meeting apps also trigger quiet time when using a microphone on Windows or macOS 14.2 and later.

Version 2.1.6 includes 25 animation sequences, 448 transparent animation frames, 15 effect images and 14 sound effects. The Swift/AppKit and Tauri clients share the same [Rust behavior engine](kf-core/). See the build commands above and the [MIT license](LICENSE).
