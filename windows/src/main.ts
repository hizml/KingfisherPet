// 逐帧渲染 + 拖拽(JS 驱动,macOS 同构)+ 行为状态机。日志通过 emit 发 Rust 终端。

import { getCurrentWindow, LogicalSize, currentMonitor, availableMonitors } from "@tauri-apps/api/window";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { emitTo, listen, emit } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { SpriteLibrary } from "./sprite";
import { setupHitTest, updateHitOrigin } from "./hittest";
import { setupShadow, updateShadow } from "./shadow";
import { setupPoop } from "./poop";
import { clearCracks } from "./crack";   // crack 窗懒创建:首次 crackAt 才建(省一个常驻全屏层)
import { setupBranch } from "./branch";
import { setupTheme, setTheme } from "./theme";
import { setupAudio, playPeep, setSoundOn, setMediaMuted } from "./audio";
import { settings, setSound, setActivity, setSpeed, setPeckScreen,
         setWeatherEnabled, setWeatherCity, setWeatherProvider, setWeatherKey, setWeatherHost } from "./settings";
import { startWeather, stopWeather, weatherSettingsChanged, weather, onWeatherUpdate } from "./weathersvc";
import { growth } from "./growthsvc";   // 成长系统(v1.5.x):启动推托盘状态行
import { warnOnce } from "./log";
import { isNewer } from "./shared.mjs";   // 纯函数抽出,tests/version.test.mjs 直测同一份源码
import { check as checkUpdate } from "@tauri-apps/plugin-updater";   // v1.6.0 应用内更新
import { relaunch } from "@tauri-apps/plugin-process";
import * as behavior from "./behavior";

const lib = new SpriteLibrary();
const petWin = getCurrentWindow();
const img = document.getElementById("sprite") as HTMLImageElement;

let state = "idle";
let facingRight = false;
let animTime = 0;
let last = 0;
let currentFrame = "idle_0";

// 全局错 / 未捕获 promise → emit 给 Rust 终端(我自主看 webview 错)
window.addEventListener("error", (e: ErrorEvent) =>
  emit("log", "error: " + (e.error?.stack || e.message)));
window.addEventListener("unhandledrejection", (e: PromiseRejectionEvent) =>
  emit("log", "reject: " + (e.reason?.stack || String(e.reason))));

async function main() {
  try {
    await lib.load(localStorage.getItem("kf_theme") || "flat");

    behavior.setup({
      lib,
      setState: (s) => {
        if (s !== state) {
          state = s; animTime = 0; last = 0;
          // 强制同步第一帧:窗口显示瞬间必须已是新状态的帧(否则显示旧帧=破壳前闪鸟本体)
          const seq0 = lib.sequence(s);
          const f0 = lib.frame(seq0[0]);
          if (f0) { currentFrame = seq0[0]; img.src = f0.img.src; }
        }
      },
      setFacing: (r) => { facingRight = r; img.style.transform = r ? "scaleX(-1)" : "none"; },
      playPeep: playPeep,
      onMoved: (x: number, y: number) => { updateShadow(x, y); updateHitOrigin(x, y); },   // 同步喂 hittest 缓存(零 IPC)
    });
    setupHitTest(lib, () => currentFrame, 160, () => dragging);
    setupShadow(lib);
    setupPoop();
    setupBranch(lib);
    setupTheme(lib);
    setupAudio();
    // 局域网小鸟(v1.7.0)。v1.7.18:先拉 Rust 权威 cfg 再决定启停(此前凭主窗隔离的
    // localStorage 缓存判定,设置窗关掉 LAN 后主窗重启会把陈旧缓存倒灌复活;
    // 「enabled 自赋值」同批删除——推托盘状态交给 setupLan/syncTray)
    void import("./lansvc").then((m) => { m.setupLan(); });
    setSoundOn(settings.soundOn);
    setupDrag();
    listen<string>("menu", (e) => {
      const id = e.payload;
      if (id === "call") behavior.callOver();
      else if (id === "sing") behavior.doSing();
      else if (id === "feed") behavior.feedFish();   // 喂条鱼(成长系统)
      else if (id === "eat") behavior.doEat();
      else if (id === "fish") behavior.doFish();
      else if (id === "diag") {   // 诊断信息:Rust 主报告+记事本 → 前端再追加(v1.7.28 修迁移断链:曾只跑前端半截=按钮"点不动")
        void invoke("diag_cmd").catch((e) => emit("log", "diag_cmd err: " + String(e)));
        collectDiagnostics();
      }
      else if (id === "perch") behavior.doPerch();
      else if (id === "peck") behavior.doPeck();
      else if (id === "show") { behavior.isVisible() ? behavior.fallAway() : behavior.hatchIn(); }   // 显示/隐藏 toggle
      else if (id === "recall") { behavior.dragResetCache(); emit("log", "recall: Rust 出屏找回完成,拖拽缓存已重置"); }   // Rust 看门狗找回后的状态同步
      else if (id === "repair") { clearCracks(); }   // 托盘"修复屏幕"
      else if (id.startsWith("lanvisit:")) { void import("./lansvc").then(({ lan }) => { void lan.act("visit", id.slice("lanvisit:".length)); }); }
      else if (id.startsWith("lanfish:")) { void import("./lansvc").then(({ lan }) => { void lan.act("fish", id.slice("lanfish:".length)); }); }
      else if (id.startsWith("dev:")) { void import("./behavior").then((b) => b.devTrigger(id.slice(4))); }   // 🧪 测试菜单
    });
    listen<string>("theme", (e) => {   // 主题切换(托盘/设置窗)→ 原地换装 + 回推勾选状态
      setTheme(e.payload).then(() => syncSettingsOutlets()).catch(() => {});
    });
    listen<string>("setting", (e) => {
      const v = e.payload;
      if (v.startsWith("sound:")) { const on = v.split(":")[1] === "true"; setSound(on); setSoundOn(on); }
      else if (v.startsWith("peck:")) { setPeckScreen(v.split(":")[1] === "true"); }
      else if (v.startsWith("lan:")) { void import("./lansvc").then(({ lan }) => { lan.enabled = v.split(":")[1] === "true"; }); }   // 设置窗开关 → 服务启停
      else if (v.startsWith("lan_duet:")) { localStorage.setItem("kf_lan_duet", v.split(":")[1] === "true" ? "1" : "0"); }   // 对唱开关(主窗权威存储)
      else if (v.startsWith("activity:")) {   // 畸形载荷(NaN)直接丢弃,不污染行为链
        const n = Number(v.split(":")[1]);
        if (Number.isFinite(n)) setActivity(Math.min(1, Math.max(0, n)));
      }
      else if (v.startsWith("speed:")) {
        const n = Number(v.split(":")[1]);
        if (Number.isFinite(n)) setSpeed(Math.min(1.5, Math.max(0.5, n)));
      }
      // 天气联动(v1.5.0):设置窗载荷,变更即重启天气服务(开着=换源/城市/Key 即刷)
      else if (v.startsWith("weather_on:")) { setWeatherEnabled(v.split(":")[1] === "true"); weatherSettingsChanged(); }
      else if (v.startsWith("weather_city:")) { setWeatherCity(decodeURIComponent(v.slice("weather_city:".length))); weatherSettingsChanged(); }
      else if (v.startsWith("weather_provider:")) { setWeatherProvider(v.split(":")[1]); weatherSettingsChanged(); }
      else if (v.startsWith("weather_key:")) { setWeatherKey(decodeURIComponent(v.slice("weather_key:".length))); weatherSettingsChanged(); }
      else if (v.startsWith("weather_host:")) { setWeatherHost(decodeURIComponent(v.slice("weather_host:".length))); weatherSettingsChanged(); }
      syncSettingsOutlets();   // 回推:托盘勾选(Rust ui-state)+ 设置窗滑杆
    });
    // 设置窗打开/已开 → 推当前真实值。载荷带 Rust 侧权威 lang(settings.json 持久化):
    // 回写 localStorage,kf_lang 不再是只读死键(update.html/zhUI 与设置窗高亮都能取到真值)
    listen<{ lang?: string }>("settings-open", (e) => {
      if (e.payload?.lang) localStorage.setItem("kf_lang", e.payload.lang);
      syncSettingsOutlets();
    });
    // 设置窗切语言(事件广播到所有窗口):本地也记一份,弹窗语言即时正确
    listen<string>("lang", (e) => {
      const l = e.payload;
      if (l === "zh" || l === "en" || l === "system") localStorage.setItem("kf_lang", l);
    });
    function syncSettingsOutlets() {
      const snap = { theme: localStorage.getItem("kf_theme") || "flat",
                     activity: settings.activity, speed: settings.speed, sound: settings.soundOn, peck: settings.peckScreen,
                     lang: localStorage.getItem("kf_lang") || "system",
                     lanDuet: localStorage.getItem("kf_lan_duet") !== "0" };
      emit("ui-state", snap);
      emit("settings-sync", snap);   // 带 lang:设置窗重开时语言按钮高亮真实值(此前永远"跟随系统")
    }
    // 启动上报状态 → Rust 菜单勾选反映真实值
    emit("ui-state", { theme: localStorage.getItem("kf_theme") || "flat",
                      activity: settings.activity, speed: settings.speed, sound: settings.soundOn, peck: settings.peckScreen });
    // 检查更新:GitHub latest 对比当前版本(api.github.com 允许 CORS,零后端)
    // 手动(菜单):总是给反馈;自动(启动 30s + 每 24h):静默,有新版且没提示过才弹一次
    // 自绘弹窗(update.html,设置窗同风格):WebView2 原生 alert/confirm 丑且糊在鸟窗口上,弃用
    let dlgBusy: Promise<void> = Promise.resolve();   // 评审 W5:关旧建新串行化(连点不再赌 150ms 定值)
    async function openUpdateDialog(qs: string, title: string, h = 185) {   // v1.7.4:高度回落(老板:弹框太高)
      const run = dlgBusy.then(async () => {
      const ex = await WebviewWindow.getByLabel("update");   // 单例:旧的先关(参数在 URL 上,复用拿不到新参)
      if (ex) {
        await ex.close().catch(() => {});
        await new Promise(r => setTimeout(r, 150));   // close 是异步销毁,立即重建会撞 label 被 reject——稍等再建(评审:close/new 竞速)
      }
      const uw = new WebviewWindow("update", { url: `update.html?${qs}`, title, width: 380, height: h,
                                               resizable: false });
      uw.once("tauri://error", e => warnOnce("update-win", String(e.payload ?? "创建失败")));   // 创建失败留痕(v2 构造不抛,错误走事件;此前完全无声)
      });
      dlgBusy = run.catch(() => {});
      await run;
    }
    const zhUI = () => (localStorage.getItem("kf_lang") || "system") === "zh"
      || ((localStorage.getItem("kf_lang") || "system") === "system"
          && (navigator.language || "en").toLowerCase().startsWith("zh"));
    async function doCheckUpdate(silent: boolean) {
      // v1.7.2 单窗单框流(老板要求,Mac 同款):手动检查立即开窗「正在检查新版本…」,
      // 结果 emitTo update 窗原地变形;emit 失败(窗没了)回退传统开窗
      const ttCk = zhUI() ? "翡 · 检查更新" : "Fei · Update";
      if (!silent) await openUpdateDialog("t=checking", ttCk, 170).catch(() => {});
      const morph = async (qs: string) => {
        try { await emitTo("update", "update-result", { qs }); }
        catch { await openUpdateDialog(qs, ttCk); }
      };
      // 检查带快重试(老板 N5105 实锤 2026-09-18:系统代理 192.168.31.254:7890 的境外节点抖动,
      // api.github.com 秒断 3 次+15s 超时 1 次,直连 curl 全通——WebView2 全流量走系统代理,节点抖=必挂;
      // HTTP 状态码不重试,只重试网络级失败,重试一次熬过短抖)
      const fetchCheck = async (): Promise<Response> => {
        const url = "https://api.github.com/repos/hizml/KingfisherPet/releases/latest";
        try {
          return await fetch(url, { signal: AbortSignal.timeout(15000) });   // 评审 W4:无超时会挂死弹窗流程
        } catch (e) {
          emit("log", "update: 检查网络失败(" + String(e) + "),3s 后重试一次");
          await new Promise((res) => setTimeout(res, 3000));
          return fetch(url, { signal: AbortSignal.timeout(15000) });
        }
      };
      try {
        const [r, cur] = await Promise.all([
          fetchCheck(),
          getVersion(),
        ]);
        if (!r.ok) throw new Error("HTTP " + r.status);
        const latest = (await r.json())?.tag_name;   // 限流/异常响应无 tag_name → 走 catch,不弹"发现新版本 undefined"
        if (typeof latest !== "string" || !latest) throw new Error("响应无 tag_name");
        const has = isNewer(latest, cur);
        if (silent) {
          invoke("set_update_badge", { on: has }).catch(() => {});
          // 自动更新(老板令:静默检查发现新版直接装,不等用户点):仅 updater 产物可用时走;
          // 不可用(无 latest.json/网络面不通)保持老行为只标菜单,交给手动检查兜底
          if (has && !autoUpdating) {
            let up: Awaited<ReturnType<typeof checkUpdate>> = null;
            try { up = await checkUpdate(); } catch { /* */ }
            if (up?.available) {
              autoUpdating = true;   // 失败不回置:当天不再自动重试(避免打环),菜单标注兜底手动流
              const shown = up.version || latest;
              // 唯一触发=auto 页加载时 emit do-update(与手动点「立即更新」同一条路);
              // 主窗不直接调 runInAppUpdate,否则页面事件+直调双份下载并发
              await openUpdateDialog(`t=install&auto=1&latest=${encodeURIComponent(shown)}&cur=${cur}`,
                zhUI() ? "翡 · 自动更新" : "Fei · Auto Update")
                .catch(() => { autoUpdating = false; });
            }
          }
          return;
        }
        invoke("set_update_badge", { on: false }).catch(() => {});                          // 手动看过详情,清标注
        const tt = zhUI() ? "翡 · 检查更新" : "Fei · Update";
        if (!has) { await morph(`t=latest&cur=${cur}`); return; }
        // v1.6.0:updater 产物可用 → 应用内下载安装重启;不可用(网络/无 latest.json)回退浏览器流
        let up: Awaited<ReturnType<typeof checkUpdate>> = null;
        try { up = await checkUpdate(); } catch { /* updater 探测失败走老路径 */ }
        if (up?.available) {
          // 评审 W10:展示版本取 updater 包版本(latest.json 与 GitHub tag 短暂不一致时,说的=装的)
          const shown = up.version || latest;
          await morph(`t=install&latest=${encodeURIComponent(shown)}&cur=${cur}`);
          return;
        }
        await morph(`t=found&latest=${encodeURIComponent(latest)}&cur=${cur}`);
      } catch (e) {
        emit("log", "update: 检查失败(" + String(e) + (silent ? ",静默)" : ")"));   // 评审 W4:静默路径也留日志
        if (!silent) await morph("t=error");
      }
    }
    // 关于(Mac NSAlert 同款:文案+鸟图标+GitHub 按钮;之前直接跳网页,弃)
    listen("show-about", async () => {
      const cur = await getVersion().catch(() => "dev");
      openUpdateDialog(`t=about&cur=${cur}`, zhUI() ? "关于 翡" : "About Fei", 330).catch(() => {});   // v1.7.22:250 装不下,诊断信息按钮被裁出窗
    });
    // 首启托盘常显引导(Rust emit;原系统 MessageBox 丑且盖鸟,统一自绘)
    listen("tray-guide", () => {
      openUpdateDialog("t=guide", zhUI() ? "翡 · KingfisherPet" : "Fei · KingfisherPet").catch(() => {});
    });
    listen("check-update", () => doCheckUpdate(false));
    // 设置窗拉状态:主窗(唯一权威)回推天气全量——两窗 localStorage 隔离,设置窗
    // 此前读自己那份空白存储=选了和风再开变回默认、Key 丢失(老板实锤)
    listen("settings-need-state", () => {
      emit("settings-weather", {
        on: localStorage.getItem("kf_weather_on") === "1",
        city: localStorage.getItem("kf_weather_city") || "北京",
        provider: localStorage.getItem("kf_weather_provider") === "qweather" ? "qweather" : "open-meteo",
        key: localStorage.getItem("kf_weather_key") || "",
        host: localStorage.getItem("kf_weather_host") || "devapi.qweather.com",
        status: weather.status,   // v1.7.18:设置窗状态行初值由真值驱动(此前恒「未开启」)
      });
    });
    // v1.6.0:弹窗「立即更新」/自动更新 → 下载验签安装 → 自动重启;失败回退浏览器下载
    // 评审 W3:全路径通知弹窗(无包/失败都 emit update-fail)——按钮清空后不能让用户对死屏
    // v1.7.28:下载安装带一次重试——下载同样走系统代理(老板 N5105 实锤代理节点抖动),
    // 一次网络级失败 3s 后整段重来,两连抖概率平方级下降;无包不算网络失败但也无妨多查一次
    let autoUpdating = false;   // 自动更新防重入(24h 周期与手动路径撞车时只跑一份)
    async function runInAppUpdate() {
      const attempt = async (): Promise<boolean> => {
        const up = await checkUpdate();
        if (!up?.available) {
          emit("log", "update: 触发更新但 updater 无可用包");
          return false;
        }
        let received = 0, total = 0;
        await up.downloadAndInstall((ev) => {
          if (ev.event === "Started" && ev.data.contentLength) total = ev.data.contentLength;
          else if (ev.event === "Progress") {
            received += ev.data.chunkLength;
            if (total > 0) {
              emit("update-progress", { pct: Math.min(99, Math.round(received / total * 100)) }).catch(() => {});
            } else {
              // 无 contentLength(代理/缓存剥了头):不定态+已收字节(此前恒 0% 跳 100%)
              emit("update-progress", { pct: -1, mb: received }).catch(() => {});
            }
          }
        });
        emit("update-progress", { pct: 100 }).catch(() => {});
        emit("log", "update: 下载完成,安装器接管(Windows 下进程将退出并由安装器重启)");
        await relaunch().catch(() => {});   // 评审 R6:Windows 常不可达(安装器先 exit);留作其他平台语义兜底
        return true;
      };
      try {
        let ok = false;
        try {
          ok = await attempt();
        } catch (e) {
          emit("log", "update: 下载安装失败(" + String(e) + "),3s 后重试一次");
        }
        if (!ok) {
          await new Promise((res) => setTimeout(res, 3000));
          ok = await attempt();   // 重试仍失败走外层 catch 的浏览器兜底
        }
        if (!ok) {
          emit("update-fail", { why: "no-package" }).catch(() => {});
          return;
        }
      } catch (e) {
        emit("log", "update: 应用内更新失败(" + String(e) + "),回退浏览器下载");
        emit("update-fail", { why: String(e) }).catch(() => {});
        invoke("open_url", { url: "https://github.com/hizml/KingfisherPet/releases/latest" }).catch(() => {});
      } finally {
        // 评审 W3 补底:走到这里还没被 relaunch/安装器接管(4s 仍活着)= 异常路径,恢复弹窗按钮防死屏
        setTimeout(() => emit("update-fail", { why: "unexpected-return" }).catch(() => {}), 4000);
      }
    }
    listen("do-update", () => { void runInAppUpdate(); });
    setTimeout(() => doCheckUpdate(true), 30_000);
    setInterval(() => doCheckUpdate(true), 24 * 3600_000);
    listen("sleep", () => behavior.sleepForUserAbsence());   // Rust 监听到睡眠 → 鸟睡
    listen("wake", () => behavior.wakeFromUserAbsence());     // 唤醒 → 赖床 2–4 秒
    listen("session-change", () => location.reload());   // RDP 会话恢复 → 重载自愈(贴图/合成器丢失)
    listen<boolean>("dnd", (e) => behavior.dndSet(e.payload));         // 全屏应用 → 鸟隐身+静音
    listen<boolean>("media", (e) => setMediaMuted(e.payload));         // 放音中 → 不叫
    // 天气联动(v1.5.0):默认关 = 明示纪律,设置开着才启动(开启后即发首个请求);
    // 状态变化同步设置窗(状态可见:正常/不可用/预警)
    if (settings.weatherEnabled) startWeather();
    onWeatherUpdate(() => emit("wx-state", { status: weather.status }));
    // 成长系统(v1.5.x):启动即推托盘状态行(❤ 档位·亲密度);变化时 growth.syncTray 自推
    growth.syncTray();
    // 评审 W8:dnd 是边沿事件,session-change reload 后前端态复位而窗口实际隐藏——
    // 启动查一次电平同步(看门狗「卡隐身自愈」就不会把鸟强显在全屏应用上)
    invoke<boolean>("get_dnd_state").then(on => { if (on) behavior.dndSet(true); }).catch(() => {});
    await behavior.start();
    requestAnimationFrame(tick);
    // 跨不同 DPI 显示器:窗口物理尺寸不会自动跟着变(160 物理 ≠ 新屏的 160 逻辑),
    // 而坐标全链按新 scale 算 → 脚位/树枝/钳制整体错位。这里重设为 160 逻辑
    petWin.onScaleChanged(async () => {
      try { await petWin.setSize(new LogicalSize(160, 160)); } catch { /* */ }
    });
    // 开机尺寸对账(v1.7.28 修"重启后贴图被裁只剩头部"):登录早期系统缩放常在自启应用
    // 启动后才生效(如 100%→150%),窗口物理尺寸停在开机小值而页面 DPR 已按新 scale
    // 渲染,160px 贴图溢出小窗被裁。onScaleChanged 此场景不总可靠——头 15 秒主动对账,
    // 物理 outerSize ≠ 160×scale(±2px 容差)即重设;看门狗再周期兜底。
    const assertWinSize = async () => {
      try {
        const sc = await petWin.scaleFactor();
        const o = await petWin.outerSize();
        if (Math.abs(o.width - 160 * sc) > 2 || Math.abs(o.height - 160 * sc) > 2) {
          await petWin.setSize(new LogicalSize(160, 160));
          emit("log", `size: 自愈 ${Math.round(o.width)}x${Math.round(o.height)}@${sc} → 160 逻辑(开机裁剪修复)`);
        }
      } catch { /* */ }
    };
    for (const t of [1500, 4000, 8000, 15000]) setTimeout(() => { void assertWinSize(); }, t);
    winAssertSize = assertWinSize;   // 看门狗周期兜底(15s 一查,跨 DPI 拖拽/显示器热插也罩住)
    if (import.meta.env.DEV) {
      // 开发模式:启动 8s 自动收集诊断打到终端(坐标/舞台窗问题本机即可复现)
      setTimeout(async () => {
        await collectDiagnostics();
        const { stageError } = await import("./poop");
        const po = await WebviewWindow.getByLabel("poop");
        const po2 = await import("./poop");
        const pong = await new Promise<string>((res) => {
          const un = listen<string>("stage-pong", (e) => { un.then(f => f()); res(e.payload); });
          emit("stage-ping", null);
          setTimeout(() => { un.then(f => f()); res("TIMEOUT"); }, 1500);
        });
        emit("log", `DEV diag: stage_poop=${po ? "EXISTS" : "NULL"} stageError=${stageError ?? "none"} handshaken=${po2.stageHandshaken} pong=${pong} probe=${localStorage.getItem("kf_poop_probe")} err=${localStorage.getItem("kf_poop_err")}`);
        // 裂纹端到端自测:发一个 crack-at(物理坐标),1s 后读错误探针
        const { crackAt } = await import("./crack");
        await crackAt(400 * window.devicePixelRatio, 300 * window.devicePixelRatio);
        await new Promise(r => setTimeout(r, 1000));
        emit("log", `DEV crack-test: err=${localStorage.getItem("kf_crack_err") ?? "none"} probe=${localStorage.getItem("kf_crack_probe")}`);
      }, 8000);
    }
    setupWatchdog();
    setInterval(() => emit("hb", null).catch(() => {}), 30_000);   // 心跳:Rust 侧看门狗监测主窗死活
  } catch (e) {
    emit("log", "main err: " + (e instanceof Error ? (e.stack || e.message) : String(e)));
  }
}

let tickCount = 0; let lastTickLog = 0;
function tick(now?: number) {
  tickCount++;
  if (performance.now() - lastTickLog > 60000) {   // 活体证据:每 60s 一行(贴图消失排障:消失时刻=断流时刻)
    emit("log", `tick-alive: frames=${tickCount} state=${state} dpr=${window.devicePixelRatio} vis=${document.visibilityState}`);
    lastTickLog = performance.now();
  }
  if (behavior.isSleeping()) {   // 睡眠:停 RAF,降为 1Hz 慢轮询(省电;wake 时 RAF 自然恢复)
    last = 0;
    setTimeout(tick, 1000);
    return;
  }
  if (now === undefined) { requestAnimationFrame(tick); return; }   // 1Hz 慢轮询唤醒 RAF
  if (last === 0) last = now;
  animTime += (now - last) / 1000 * settings.speed;   // 帧速受全局动画速度影响(macOS 同款)
  last = now;
  const seq = lib.sequence(state);
  const f = Math.max(1, lib.fps(state));
  const idx = Math.floor(animTime * f) % seq.length;
  const fr = lib.frame(seq[idx]);
  if (fr) {
    currentFrame = seq[idx];
    if (img.src !== fr.img.src) img.src = fr.img.src;
  }
  requestAnimationFrame(tick);
}

// 拖拽:JS 驱动(macOS 同构)。弃用 Tauri 原生 startDragging——那是 Win32 模态
// 移动循环,窗口直接跟鼠标走,我们只能事后追着纠正,永远堵不住出界。
// 这里用 Pointer Events + 指针捕获:每次移动都先钳到允许范围再落位,
// 窗口物理上不可能出界(拖到边界外 = 鸟顶在边界线上,"框住范围")。
// 捕获保证 pointerup 必达(光标离开窗口也不丢),不再需要任何模态循环补丁。
let dragging = false;
let movedDuringDrag = false;                                 // 拖拽中是否真的移动过(判点击)
let dragStartPos: { x: number; y: number } | null = null;   // 按下时窗口位置(判点击/拖拽)
let dragOrigin = { x: 0, y: 0 };   // 窗口当前原点(我们自己设的,物理;每帧滚动更新)
let grabGX = 0, grabGY = 0;        // 按下时 全局光标−窗口原点(物理;拖拽期间保持)
let dragSc = 1;                    // 拖拽期间缩放(本地 CSS → 全局物理)
let dragTickBusy = false;          // 落位在途时跳过本帧(下一帧补上)

function setupDrag() {
  img.draggable = false;
  img.addEventListener("pointerdown", async (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    try { img.setPointerCapture(e.pointerId); } catch { /* */ }
    try {
      const p = await petWin.outerPosition();
      const sc = await petWin.scaleFactor();
      const cur = await invoke<[number, number] | null>("cursor_pos_cmd");
      dragSc = sc;
      dragStartPos = { x: p.x, y: p.y };
      dragOrigin = { x: p.x, y: p.y };
      const gx = cur ? cur[0] : p.x + 80 * sc;
      const gy = cur ? cur[1] : p.y + 80 * sc;
      grabGX = gx - p.x; grabGY = gy - p.y;
    } catch { dragStartPos = null; }
    behavior.dragBegin();
    behavior.dragResetCache();
    dragging = true;
    movedDuringDrag = false;
    dragTickBusy = false;
  });
  img.addEventListener("pointermove", async (e: PointerEvent) => {
    if (!dragging || !dragStartPos || dragTickBusy) return;
    dragTickBusy = true;
    try {
      // 全局光标 = 窗口原点(自维护)+ 本地 CSS × 缩放(零 IPC)
      const gx = dragOrigin.x + e.clientX * dragSc;
      const gy = dragOrigin.y + e.clientY * dragSc;
      const t = await behavior.dragMoveTo(gx - grabGX, gy - grabGY);   // 钳制+落位
      dragOrigin = t;
      if (Math.hypot(t.x - dragStartPos.x, t.y - dragStartPos.y) > 3) movedDuringDrag = true;
    } catch { /* */ } finally { dragTickBusy = false; }
  });
  const up = () => { if (dragging) endDrag(); };
  img.addEventListener("pointerup", up);
  img.addEventListener("pointercancel", up);
  window.addEventListener("blur", up);   // 焦点被抢走等极端场景兜底收尾
}

async function endDrag() {
  dragging = false;
  // 点击 vs 拖拽:没移动过 或 位移 <5px(物理)→ 害羞+啾(macOS 同款)
  try {
    if (!movedDuringDrag && dragStartPos) {
      const p = await petWin.outerPosition();
      if (Math.hypot(p.x - dragStartPos.x, p.y - dragStartPos.y) < 5) {
        behavior.happyAction();
        void behavior.perchBranchHere();   // mousedown 已 dragBegin 收枝:没拖成=抚摸,真空中的枝补回来(老板实锤抚摸后枝消失)
        return;
      }
    }
  } catch { /* */ }
  behavior.dragDidEnd();
}

/// 诊断:收集前端可见的坐标/DPI 状态 → Rust 追加进诊断文件
/// (主报告由 Rust 生成并打开记事本;这里每字段独立容错,一处失败不影响其余)
async function collectDiagnostics() {
  const g = async <T>(k: string, f: () => Promise<T>): Promise<T | string> => {
    try { return await f(); } catch (e) { return "ERR: " + String(e); }
  };
  const report: Record<string, unknown> = { time: new Date().toISOString() };
  report.devicePixelRatio = window.devicePixelRatio;
  report.screen_css = { w: screen.width, h: screen.height };
  report.scaleFactor_api = await g("sf", () => petWin.scaleFactor());
  report.outerPosition = await g("pos", async () => {
    const p = await petWin.outerPosition(); return { x: p.x, y: p.y };
  });
  report.outerSize = await g("size", async () => {
    const s = await petWin.outerSize(); return { w: s.width, h: s.height };
  });
  report.currentMonitor = await g("mon", () => currentMonitor());
  report.availableMonitors = await g("mons", () => availableMonitors());
  report.work_area_cmd = await g("wa", () => invoke("work_area_cmd"));
  report.cursor_pos_cmd = await g("cur", () => invoke("cursor_pos_cmd"));
  report.stage_poop = await g("poop", async () => {
    const po = await WebviewWindow.getByLabel("poop");
    if (!po) return null;
    const p = await po.outerPosition(); const s = await po.outerSize();
    return { pos: { x: p.x, y: p.y }, size: { w: s.width, h: s.height }, scale: await po.scaleFactor() };
  });
  report.stage_poop_error = (await import("./poop")).stageError;   // 创建失败原因(之前静默)
  report.stage_handshaken = (await import("./poop")).stageHandshaken;   // 舞台页面是否在听(页面活着与否)
  report.stage_pong = await g("pong", async () => {   // 实锤探针:发 ping 等 pong(页面渲染/事件链是否通)
    await (await import("./poop")).ensurePoopStage();
    return await new Promise<string>((res) => {
      const un = listen<string>("stage-pong", (e) => { un.then(f => f()); res(e.payload); });
      emit("stage-ping", null);
      setTimeout(() => { un.then(f => f()); res("TIMEOUT"); }, 1500);
    });
  });
  {   // 当前栖的窗口实测矩形(验证"停窗脚位"):鸟脚 Y 应≈窗口上沿
    const h = behavior.getPerchedHwnd();
    report.perched = h == null ? null : await g("perched", () => invoke("window_rect_cmd", { hwndVal: h }));
  }
  report.stage_probe = { poop: localStorage.getItem("kf_poop_probe"), poop_err: localStorage.getItem("kf_poop_err"),
                         crack: localStorage.getItem("kf_crack_probe"), crack_err: localStorage.getItem("kf_crack_err") };
  report.saved_pos = { x: localStorage.getItem("kf_x"), y: localStorage.getItem("kf_y") };
  try { await invoke("diag_append", { payload: JSON.stringify(report, null, 2) }); }
  catch (e) { emit("log", "diag append err: " + String(e)); }
}

/// 看门狗(15s 巡检;macOS watchdog 同款自愈哲学:假设自己会坏)
/// 1) busy 卡死:动作最长 ~9s,>120s 必是卡死 → 熔断复位
/// 2) 心跳丢失:不 busy 且无排程持续 >60s(思考链断了)→ 重排
/// 3) 窗口数熔断:常驻 main/poop/crack(+settings),>8 或出现陌生窗 → 关掉(5min 冷却)
let wdLastAlive = 0;
let wdLeakCooldownUntil = 0;
/// 窗口尺寸对账(启动时赋值;看门狗每 15s 调一次兜底)——开机缩放晚生效时窗口物理
/// 尺寸停在开机小值,页面按新 DPR 渲染 → 贴图溢出被裁("只剩头部")
let winAssertSize: (() => Promise<void>) | null = null;
let wdLastZ = 0;
function setupWatchdog() {
  wdLastAlive = performance.now();
  setInterval(async () => {
    try {
      if (behavior.isSleeping() || !behavior.isVisible() || behavior.isDnd()) { wdLastAlive = performance.now(); return; }   // 睡眠/隐藏/勿扰是正常静止
      const st = behavior.watchdogState();
      if (st.busy && st.busySince && performance.now() - st.busySince > 120_000) {
        emit("log", "watchdog: busy 卡死 >120s,熔断复位");
        behavior.watchdogKick();
        wdLastAlive = performance.now();
        return;
      }
      if (st.busy || st.thinkArmed) {
        wdLastAlive = performance.now();   // 行为链正常运转
      } else if (performance.now() - wdLastAlive > 60_000) {
        emit("log", "watchdog: 思考心跳丢失 >60s,重排");
        behavior.watchdogKick();
        wdLastAlive = performance.now();
      }
      if (performance.now() > wdLastZ) {
        // 卡隐身自愈:状态认为可见但窗口实际隐藏(显示竞速失败等)→ 立即显示。
        // 之前此状态无人救:点动作全部隐形执行 = "鸟消失",只能手动点两次显示/隐藏
        if (behavior.isVisible() && !behavior.isSleeping() && !behavior.isDnd()) {
          try {
            const vis = await petWin.isVisible();
            if (!vis) { emit("log", "watchdog: 卡隐身(状态可见/窗口隐藏),自愈显示"); await invoke("show_no_activate"); }
          } catch { /* */ }
        }
        invoke("assert_z_cmd").catch(() => {});   // z 序收敛(5s):poop(树枝)> main > crack
        wdLastZ = performance.now() + 5000;
      }
      if (performance.now() > wdLeakCooldownUntil) {
        const all = await WebviewWindow.getAll();
        const legal = new Set(["main", "poop", "crack", "settings", "update"]);
        const stray = all.filter(w => !legal.has(w.label));
        if (all.length > 8 || stray.length > 0) {
          emit("log", `watchdog: 窗口异常(共 ${all.length},陌生 ${stray.length}),关闭泄漏窗`);
          for (const w of stray) { w.close().catch(() => {}); }
          wdLeakCooldownUntil = performance.now() + 300_000;
        }
      }
      if (winAssertSize) { void winAssertSize(); }   // 尺寸对账兜底(开机缩放晚生效/显示器热插)
    } catch { /* */ }
  }, 15000);
}

main();
