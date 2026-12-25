// 主窗渲染器:按 Rust 发来的状态换帧、出声。没有行为判断,没有窗口移动,没有拖拽,没有任何权威状态——
// 这些全在 Rust 壳(kf-core 的脑 + src-tauri 的执行器)里。这里只剩三件事:
//   1. 画:listen("anim" / "face" / "theme" / "settings")→ 按序列逐帧换图;
//   2. 响:sound / mute / media;
//   3. 更新流程:弹更新窗、走更新插件(插件在页面这一侧,所以流程留在页面里;查版本与比较在 Rust)。
// 日志经 emit("log") 发给 Rust 落盘。

import { getCurrentWindow } from "@tauri-apps/api/window";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { emitTo, listen, emit } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { SpriteLibrary } from "./sprite";
import { setupAudio, playPeep, setSoundOn, setSleepMuted, setMediaMuted, stopAllPeeps } from "./audio";
import { warnOnce } from "./log";
import { check as checkUpdate } from "@tauri-apps/plugin-updater";   // v1.6.0 应用内更新
import { relaunch } from "@tauri-apps/plugin-process";

/** 渲染器启动时从 Rust 拉的当前状态(状态在 Rust,页面重载后要能对上) */
interface RendererState {
  anim?: string; facing_right?: boolean; sleeping?: boolean;
  theme?: string; speed?: number; sound?: boolean; zh?: boolean;
}
/** Rust 的更新检查结果(比较逻辑在 kf-core,与 Mac 同一份) */
interface UpdateCheck { latest?: string | null; current: string; has_new: boolean }
/** GitHub 的 release 接口。页面自己只在一个时候碰它:Rust 取不到报文时的兜底运输(见 fetchUpdateCheck) */
const RELEASES_API = "https://api.github.com/repos/hizml/KingfisherPet/releases";

const petWin = getCurrentWindow();
const lib = new SpriteLibrary();
const img = document.getElementById("sprite") as HTMLImageElement;

let state = "egg";            // 页面加载到拿到真值之前先按蛋画(破壳前的第一帧不能是鸟)
let facingRight = false;
let speed = 1;
let sleeping = false;
let animTime = 0;
let last = 0;
let currentFrame = "egg_0";
let zh = true;                // 界面是不是中文(弹窗文案;真值在 Rust)

// 全局错 / 未捕获 promise → emit 给 Rust 落盘
window.addEventListener("error", (e: ErrorEvent) =>
  emit("log", "error: " + (e.error?.stack || e.message)));
window.addEventListener("unhandledrejection", (e: PromiseRejectionEvent) =>
  emit("log", "reject: " + (e.reason?.stack || String(e.reason))));

/** 切到某个状态的第一帧(状态变了才重置动画;同一状态重复下发不动它) */
function setState(s: string, force = false) {
  if (s === state && !force) return;
  state = s; animTime = 0; last = 0;
  // 立刻同步第一帧:窗口显示瞬间必须已是新状态的帧(否则显示旧帧 = 破壳前闪鸟本体)
  const seq0 = lib.sequence(s);
  const f0 = lib.frame(seq0[0]);
  if (f0) { currentFrame = seq0[0]; img.src = f0.img.src; }
}

function setFacing(right: boolean) {
  facingRight = right;
  img.style.transform = right ? "scaleX(-1)" : "none";
}

async function main() {
  try {
    // 老版本把设置 / 位置 / 成长全存在这个窗口的 localStorage 里;状态搬到 Rust 之后,
    // 启动时把它全量交过去,由 Rust 决定搬哪些(只搬一次)
    const dump = JSON.stringify(Object.fromEntries(Object.entries(localStorage)));
    void invoke("migrate_local_storage", { json: dump }).catch((e) => emit("log", "migrate err: " + String(e)));

    const initial = await invoke<RendererState>("renderer_state");
    zh = initial.zh !== false;
    await lib.load(initial.theme || "flat");
    speed = typeof initial.speed === "number" && Number.isFinite(initial.speed) ? initial.speed : 1;
    setSoundOn(initial.sound !== false);
    sleeping = !!initial.sleeping;
    setSleepMuted(sleeping);
    setState(initial.anim || "egg", true);
    setFacing(!!initial.facing_right);
    setupAudio();

    // ── 画 ──
    listen<string>("anim", (e) => setState(e.payload));
    listen<boolean>("face", (e) => setFacing(e.payload));
    listen<string>("theme", async (e) => {   // 原地换装,不整页 reload(鸟不重新破壳、动画状态保留)
      await lib.load(e.payload).catch(() => {});
      setState(state, true);
    });
    listen<{ speed?: number; sound?: boolean }>("settings", (e) => {
      if (typeof e.payload?.speed === "number" && Number.isFinite(e.payload.speed)) speed = e.payload.speed;
      if (typeof e.payload?.sound === "boolean") setSoundOn(e.payload.sound);
    });
    listen<boolean>("sleeping", (e) => { sleeping = e.payload; setSleepMuted(e.payload); });

    // ── 响 ──
    listen("sound", () => playPeep());
    listen("stop-sounds", () => stopAllPeeps());       // 锁屏 / 勿扰:正在播的叫声立即停掉
    listen<boolean>("mute", (e) => setSleepMuted(e.payload));
    listen<boolean>("media", (e) => setMediaMuted(e.payload));   // 听歌 / 看片:鸟不叫

    // 语言切换(设置窗 / 托盘改了;Rust 广播):弹窗文案即时正确
    listen<string>("lang", (e) => {
      zh = e.payload === "zh" || (e.payload === "system" && (navigator.language || "en").toLowerCase().startsWith("zh"));
    });
    // RDP 会话恢复 → 重载自愈(合成器丢了贴图):状态在 Rust,重载后 renderer_state 会把它对上
    listen("session-change", () => location.reload());

    requestAnimationFrame(tick);
    await setupUpdateFlow();
    // 心跳:每 30 秒报一次,Rust 的看门狗据此判断这个渲染器死没死(丢了就重载页面自愈)
    setInterval(() => emit("hb", null).catch(() => {}), 30_000);
  } catch (e) {
    emit("log", "main err: " + (e instanceof Error ? (e.stack || e.message) : String(e)));
  }
}

let tickCount = 0; let lastTickLog = 0;
function tick(now?: number) {
  tickCount++;
  if (performance.now() - lastTickLog > 60000) {   // 活体证据:每 60s 一行(贴图消失排障:消失时刻 = 断流时刻)
    emit("log", `tick-alive: frames=${tickCount} state=${state} dpr=${window.devicePixelRatio} vis=${document.visibilityState}`).catch(() => {});
    lastTickLog = performance.now();
  }
  if (sleeping) {   // 睡着:停 RAF,降为 1Hz 慢轮询(省电;Rust 说醒了就恢复)
    last = 0;
    setTimeout(tick, 1000);
    return;
  }
  if (now === undefined) { requestAnimationFrame(tick); return; }   // 1Hz 慢轮询唤醒 RAF
  if (last === 0) last = now;
  animTime += (now - last) / 1000 * speed;   // 帧速受全局动画速度影响(macOS 同款)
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

// ───────── 更新流程(查版本与比较在 Rust 的 update_check;这里只管弹窗、走更新插件,以及 Rust 取不到时的兜底运输)─────────

async function setupUpdateFlow() {
  // 手动(托盘):总是给反馈;自动(Rust 定时叫):静默,有新版且没提示过才弹一次
  let autoUpdating = false;   // 自动更新防重入(周期检查与手动路径撞车时只跑一份)
  let dlgBusy: Promise<void> = Promise.resolve();   // 评审 W5:关旧建新串行化(连点不再赌 150ms 定值)
  async function openUpdateDialog(qs: string, title: string, h = 185) {
    const run = dlgBusy.then(async () => {
      const ex = await WebviewWindow.getByLabel("update");   // 单例:旧的先关(参数在 URL 上,复用拿不到新参)
      if (ex) {
        await ex.close().catch(() => {});
        await new Promise(r => setTimeout(r, 150));   // close 是异步销毁,立即重建会撞 label 被 reject——稍等再建
      }
      const uw = new WebviewWindow("update", { url: `update.html?${qs}`, title, width: 380, height: h,
                                               resizable: false });
      uw.once("tauri://error", e => warnOnce("update-win", String(e.payload ?? "创建失败")));   // 创建失败留痕
    });
    dlgBusy = run.catch(() => {});
    await run;
  }
  const zhUI = () => zh;
  /** 查更新:先让 Rust 查(比较逻辑只有它那一份)。Rust 的网络库取不到时,改由页面的网络栈把报文取回来交给 Rust 解析。
   *  留这条兜底是因为 Windows 的"自动配置脚本"(PAC)代理只有浏览器的网络栈认,Rust 的 HTTP 库只读"手动代理服务器"那一项,
   *  PAC 模式下等于直连。页面只运输,不判断 */
  async function fetchUpdateCheck(): Promise<UpdateCheck> {
    try {
      return await invoke<UpdateCheck>("update_check");
    } catch (e) {
      emit("log", "update: Rust 侧没取到(" + String(e) + "),改由页面网络栈兜底").catch(() => {});
      const res = await fetch(`${RELEASES_API}/latest`, {
        headers: { Accept: "application/vnd.github+json" },
        signal: AbortSignal.timeout(15_000),
      });
      if (!res.ok) throw new Error("HTTP " + res.status);
      return await invoke<UpdateCheck>("update_check", { json: await res.text() });
    }
  }
  async function doCheckUpdate(silent: boolean) {
    // 单窗单框流(老板要求,Mac 同款):手动检查立即开窗「正在检查新版本…」,
    // 结果 emitTo update 窗原地变形;emit 失败(窗没了)回退传统开窗
    const ttCk = zhUI() ? "翡 · 检查更新" : "Fei · Update";
    if (!silent) await openUpdateDialog("t=checking", ttCk, 170).catch(() => {});
    const morph = async (qs: string) => {
      try { await emitTo("update", "update-result", { qs }); }
      catch { await openUpdateDialog(qs, ttCk); }
    };
    try {
      const r = await fetchUpdateCheck();
      if (!r.latest) throw new Error("响应无 tag_name");   // 限流 / 异常响应:走 catch,不弹"发现新版本 undefined"
      if (silent) {
        invoke("set_update_badge", { on: r.has_new }).catch(() => {});
        // 自动更新(老板令:静默检查发现新版直接装,不等用户点):仅 updater 产物可用时走;
        // 不可用(无 latest.json / 网络面不通)保持老行为只标菜单,交给手动检查兜底
        if (r.has_new && !autoUpdating) {
          let up: Awaited<ReturnType<typeof checkUpdate>> = null;
          try { up = await checkUpdate(); } catch { /* */ }
          if (up?.available) {
            autoUpdating = true;   // 失败不回置:当天不再自动重试(避免打环),菜单标注兜底手动流
            const shown = up.version || r.latest;
            // 唯一触发 = auto 页加载时 emit do-update(与手动点「立即更新」同一条路);
            // 主窗不直接调 runInAppUpdate,否则页面事件 + 直调双份下载并发
            await openUpdateDialog(`t=install&auto=1&latest=${encodeURIComponent(shown)}&cur=${r.current}`,
                                   zhUI() ? "翡 · 自动更新" : "Fei · Auto Update")
              .catch(() => { autoUpdating = false; });
          }
        }
        return;
      }
      invoke("set_update_badge", { on: false }).catch(() => {});   // 手动看过详情,清标注
      const tt = ttCk;
      if (!r.has_new) { await morph(`t=latest&cur=${r.current}`); return; }
      // updater 产物可用 → 应用内下载安装重启;不可用(网络 / 无 latest.json)回退浏览器流
      let up: Awaited<ReturnType<typeof checkUpdate>> = null;
      try { up = await checkUpdate(); } catch { /* updater 探测失败走老路径 */ }
      if (up?.available) {
        // 评审 W10:展示版本取 updater 包版本(latest.json 与 GitHub tag 短暂不一致时,说的 = 装的)
        const shown = up.version || r.latest;
        await morph(`t=install&latest=${encodeURIComponent(shown)}&cur=${r.current}`);
        return;
      }
      await morph(`t=found&latest=${encodeURIComponent(r.latest)}&cur=${r.current}`);
    } catch (e) {
      emit("log", "update: 检查失败(" + String(e) + (silent ? ",静默)" : ")"));   // 评审 W4:静默路径也留日志
      if (!silent) await morph("t=error");
    }
  }
  // 关于(Mac NSAlert 同款:文案 + 鸟图标 + GitHub 按钮)
  listen("show-about", async () => {
    const cur = await getVersion().catch(() => "dev");
    openUpdateDialog(`t=about&cur=${cur}`, zhUI() ? "关于 翡" : "About Fei", 330).catch(() => {});   // 250 装不下,诊断信息按钮被裁出窗
  });
  // 首启托盘常显引导(Rust emit;原系统 MessageBox 丑且盖鸟,统一自绘)
  listen("tray-guide", () => {
    openUpdateDialog("t=guide", zhUI() ? "翡 · KingfisherPet" : "Fei · KingfisherPet").catch(() => {});
  });
  listen("check-update", () => doCheckUpdate(false));
  listen("check-update-silent", () => doCheckUpdate(true));
  // 关于窗「诊断信息」:Rust 出主报告并用记事本打开;这里追加 webview 视角的数据
  listen<string>("menu", (e) => {
    if (e.payload !== "diag") return;
    void invoke("diag_cmd").catch((err) => emit("log", "diag_cmd err: " + String(err)));
    void collectDiagnostics();
  });
  // 弹窗「立即更新」/ 自动更新 → 下载验签安装 → 自动重启;失败回退浏览器下载
  // 评审 W3:全路径通知弹窗(无包 / 失败都 emit update-fail)——按钮清空后不能让用户对死屏
  // v1.7.28:下载安装带一次重试——同样走系统代理(老板 N5105 实锤代理节点抖动),
  // 一次网络级失败 3s 后整段重来,两连抖概率平方级下降;无包不算网络失败但也无妨多查一次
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
            // 无 contentLength(代理 / 缓存剥了头):不定态 + 已收字节(此前恒 0% 跳 100%)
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
      // 评审 W3 补底:走到这里还没被 relaunch / 安装器接管(4s 仍活着)= 异常路径,恢复弹窗按钮防死屏
      setTimeout(() => emit("update-fail", { why: "unexpected-return" }).catch(() => {}), 4000);
    }
  }
  listen("do-update", () => { void runInAppUpdate(); });
}

/// 诊断:收集 webview 侧的坐标 / DPI 状态 → Rust 追加进诊断文件
/// (主报告由 Rust 生成并打开记事本;这里每字段独立容错,一处失败不影响其余)
async function collectDiagnostics() {
  const g = async <T,>(_k: string, f: () => Promise<T>): Promise<T | string> => {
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
  try { await invoke("diag_append", { payload: JSON.stringify(report, null, 2) }); }
  catch (e) { emit("log", "diag append err: " + String(e)); }
}

main();
