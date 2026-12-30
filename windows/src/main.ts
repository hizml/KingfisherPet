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
import { SpriteLibrary, playsOnce } from "./sprite";
import { setProximity, setupAudio, playAction, playPeep, playMiss, stopMiss, setMissSpeed, setSoundOn, setSleepMuted, setMediaMuted, stopAllPeeps } from "./audio";
import { warnOnce } from "./log";
import { check as checkUpdate } from "@tauri-apps/plugin-updater";   // v1.6.0 应用内更新


/** 渲染器启动时从 Rust 拉的当前状态(状态在 Rust,页面重载后要能对上) */
interface RendererState {
  anim?: string; facing_right?: boolean; sleeping?: boolean; dnd?: boolean;
  theme?: string; speed?: number; sound?: boolean; zh?: boolean;
  anim_elapsed_ms?: number; miss_elapsed_ms?: number; media?: boolean;
}
/** Rust 的更新检查结果(比较逻辑在 kf-core,与 Mac 同一份) */
interface UpdateCheck { latest?: string | null; current: string; has_new: boolean }
/** GitHub 的 release 接口。页面自己只在一个时候碰它:Rust 取不到报文时的兜底运输(见 fetchUpdateCheck) */
const RELEASES_API = "https://api.github.com/repos/hizml/KingfisherPet/releases";

const petWin = getCurrentWindow();
const lib = new SpriteLibrary();
const img = document.getElementById("sprite") as HTMLImageElement;

// 仅补报主窗实际收到的短按。命中、拖拽和去重都由壳判断。
function bindShortTap() {
  if (typeof img?.addEventListener !== "function") return;
  img.draggable = false;
  let press: { id: number; time: number; travel: number } | undefined;
  img.addEventListener("pointerdown", e => {
    if (!e.isTrusted || !e.isPrimary || e.button !== 0) return;
    press = { id: e.pointerId, time: e.timeStamp, travel: 0 };
  });
  img.addEventListener("pointermove", e => {
    if (press && e.pointerId === press.id) {
      press.travel += Math.hypot(e.movementX, e.movementY);
      if (press.travel > 4) press = undefined;
    }
  });
  const cancel = () => { press = undefined; };
  img.addEventListener("pointercancel", cancel);
  img.addEventListener("pointerleave", cancel);
  img.addEventListener("pointerup", e => {
    if (!press || e.pointerId !== press.id) return;
    const start = press.time;
    press = undefined;
    if (!e.isTrusted || !e.isPrimary || e.button !== 0 || document.hidden ||
        e.timeStamp < start || e.timeStamp - start > 50) return;
    void invoke("sprite_tap", {
      startMs: Math.floor(performance.timeOrigin + start),
      endMs: Math.floor(performance.timeOrigin + e.timeStamp),
    }).catch(() => {});
  });
}
bindShortTap();

let state = "egg";            // 页面加载到拿到真值之前先按蛋画(破壳前的第一帧不能是鸟)
let facingRight = false;
let speed = 1;
let sleeping = false;
let commandMuted = false;
let animTime = 0;
let last = performance.now();
let frameTimer = 0;
let rendererReady = false;
let currentFrame = "";
let zh = true;                // 界面是不是中文(弹窗文案;真值在 Rust)

// 全局错 / 未捕获 promise → emit 给 Rust 落盘
window.addEventListener("error", (e: ErrorEvent) =>
  emit("log", "error: " + (e.error?.stack || e.message)));
window.addEventListener("unhandledrejection", (e: PromiseRejectionEvent) =>
  emit("log", "reject: " + (e.reason?.stack || String(e.reason))));

/** 重复的单次动作从头演，循环姿态保持相位。重载时用壳发来的实际进度。 */
function setState(s: string, force = false, elapsed = 0) {
  if (s === state && !force && !playsOnce(s)) return;
  if (state === "miss") stopMiss();
  if (!force && (s === "miss" || s === "sing" || s === "fly_fish")) {
    void emit("log", "anim: " + s).catch(() => {});
  }
  state = s; animTime = elapsed; last = performance.now();
  // 立刻同步第一帧:窗口显示瞬间必须已是新状态的帧(否则显示旧帧 = 破壳前闪鸟本体)
  paintFrame();
  scheduleFrame();
  if (s === "miss") playMiss(speed, elapsed);
  else if (s !== "sing" && (!force || s === "egg")) playAction(s, speed, elapsed);
}

function paintFrame() {
  const url = state === "pre-hide" ? lib.frameURL("egg", 0) : lib.frameURL(state, animTime);
  if (url && url !== currentFrame) {
    currentFrame = url;
    img.src = url;
  }
}

function setFacing(right: boolean) {
  facingRight = right;
  img.style.transform = right ? "scaleX(-1)" : "none";
}

async function main() {
  try {
    // 老版本把设置 / 位置 / 成长全存在这个窗口的 localStorage 里;状态搬到 Rust 之后,
    // 启动时把它全量交过去,由 Rust 决定搬哪些(只搬一次)
    try {
      const dump = JSON.stringify(Object.fromEntries(Object.entries(localStorage)));
      await invoke("migrate_local_storage", { json: dump });
    } catch {
      // A transient WebView storage error must not strand the renderer on a blank frame.
      void emit("log", "prefs: legacy storage unavailable, retry on next launch").catch(() => {});
    }

    // A lock or wake transition can arrive while the initial snapshot is in flight.
    // The shell only emits changes, so retain the newest transition over that snapshot.
    let starting = true;
    let startupSleep: boolean | undefined;
    await listen<boolean>("sleeping", (e) => {
      if (starting) { startupSleep = e.payload; return; }
      advanceClock();
      sleeping = e.payload;
      setSleepMuted(sleeping || commandMuted);
      syncFrame();
    });
    const initial = await invoke<RendererState>("renderer_state");
    zh = initial.zh !== false;
    const initialLoad = lib.load(initial.theme || "fluff");
    speed = typeof initial.speed === "number" && Number.isFinite(initial.speed) ? initial.speed : 1;
    setupAudio(() => clockAt(performance.now()), error => { void emit("log", error).catch(() => {}); });
    setSoundOn(initial.sound !== false);
    sleeping = startupSleep ?? !!initial.sleeping;
    starting = false;
    commandMuted = !!initial.dnd;
    setSleepMuted(sleeping || commandMuted);
    setMediaMuted(!!initial.media);
    setState(initial.anim || "egg", true, (initial.anim_elapsed_ms ?? initial.miss_elapsed_ms ?? 0) / 1000);
    setFacing(!!initial.facing_right);

    // ── 画 ──
    listen<number>("sound-range", e => setProximity(e.payload));
    listen<string>("anim", (e) => setState(e.payload));
    listen("pre-hide", () => { stopAllPeeps(); setState("pre-hide"); });
    listen<boolean>("face", (e) => setFacing(e.payload));
    listen<string>("theme", async (e) => {   // 原地换装,不整页 reload(鸟不重新破壳、动画状态保留)
      try {
        if (await lib.load(e.payload)) syncFrame();
      } catch (err) { void emit("log", "theme: " + String(err)); }
    });
    listen<{ speed?: number; sound?: boolean }>("settings", (e) => {
      if (typeof e.payload?.speed === "number" && Number.isFinite(e.payload.speed)) {
        advanceClock();
        speed = e.payload.speed;
        setMissSpeed(speed);
        syncFrame();
      }
      if (typeof e.payload?.sound === "boolean") setSoundOn(e.payload.sound);
    });

    // ── 响 ──
    // The core may emit Sound just before Anim. Coalesce the pair into one cue.
    let pendingPeep = 0;
    listen("sound", () => {
      clearTimeout(pendingPeep);
      // Sing can be retriggered without a second Anim event. Its Sound cue
      // always follows the pose and rewinds the same voice, never layering it.
      if (state === "sing") playAction("sing", speed);
      else pendingPeep = window.setTimeout(() => playPeep(), 45);
    });
    listen("audition", () => playPeep(true));
    listen("stop-sounds", () => { clearTimeout(pendingPeep); stopAllPeeps(); });       // 锁屏 / 勿扰:正在播的叫声立即停掉
    listen<boolean>("mute", (e) => { commandMuted = e.payload; setSleepMuted(sleeping || commandMuted); });
    listen<boolean>("media", (e) => setMediaMuted(e.payload));   // 听歌 / 看片:鸟不叫

    // 语言切换(设置窗 / 托盘改了;Rust 广播):弹窗文案即时正确
    listen<string>("lang", (e) => {
      zh = e.payload === "zh" || (e.payload === "system" && (navigator.language || "en").toLowerCase().startsWith("zh"));
    });
    // RDP 会话恢复 → 重载自愈(合成器丢了贴图):状态在 Rust,重载后 renderer_state 会把它对上
    listen("session-change", () => location.reload());

    // 先挂监听再等帧表，避免慢启动时破壳、换装等事件在加载期间丢失。
    await initialLoad;
    rendererReady = true;
    document.addEventListener("visibilitychange", syncFrame);
    syncFrame();
    setInterval(() => {
      if (document.hidden || sleeping) return;
      emit("log", `tick-alive: frames=${tickCount} state=${state} dpr=${window.devicePixelRatio} vis=${document.visibilityState}`).catch(() => {});
    }, 60000);
    await setupUpdateFlow();
    // 心跳:每 30 秒报一次,Rust 的看门狗据此判断这个渲染器死没死(丢了就重载页面自愈)
    setInterval(() => emit("hb", null).catch(() => {}), 30_000);
  } catch (e) {
    emit("log", "main err: " + (e instanceof Error ? (e.stack || e.message) : String(e)));
  }
}

let tickCount = 0;
function clockAt(now: number) {
  return animTime + (sleeping ? 0 : Math.max(0, now - last) * speed / 1000);
}
function advanceClock() {
  const now = performance.now();
  animTime = clockAt(now);
  last = now;
}
// Only wake when the PNG actually changes. Animated states keep their original
// FPS. Explicit state changes still draw the first frame synchronously.
function scheduleFrame() {
  window.clearTimeout(frameTimer);
  if (!rendererReady || sleeping || document.hidden) return;
  const delay = lib.delayMs(state, animTime, speed);
  if (delay !== undefined) frameTimer = window.setTimeout(syncFrame, delay);
}
function syncFrame() {
  advanceClock();
  if (!document.hidden) { ++tickCount; paintFrame(); }
  scheduleFrame();
}

// ───────── 更新流程(查版本与比较在 Rust 的 update_check;这里只管弹窗、走更新插件,以及 Rust 取不到时的兜底运输)─────────

async function setupUpdateFlow() {
  // 手动(托盘):总是给反馈;自动(Rust 定时叫):静默,有新版且没提示过才弹一次
  let autoUpdating = false;   // 自动更新防重入(周期检查与手动路径撞车时只跑一份)
  // WebView2 may keep a closed label alive for seconds. Reuse the one
  // renderer, and wait for its content acknowledgement before showing it.
  let dlgBusy: Promise<void> = Promise.resolve();
  let presented = "";
  let serial = 0;
  let active = "";
  await listen<{ view: string; busy: boolean }>("update-activity", e => {
    if (e.payload.busy) {
      active = e.payload.view;
      autoUpdating = true; // A delayed automatic check cannot restart a cancelled update.
    } else if (active === e.payload.view) active = "";
  });
  await listen<string>("update-presented", e => { presented = e.payload; });
  async function openUpdateDialog(qs: string, title: string) {
    const id = Date.now().toString(36) + "-" + (++serial);
    const run = dlgBusy.then(async () => {
      const query = qs + "&view=" + id + "&lang=" + (zh ? "zh" : "en");
      let dialog = await WebviewWindow.getByLabel("update");
      if (active && dialog) {
        await dialog.show();
        await dialog.setFocus().catch(() => {});
        return;
      }
      if (!dialog) {
        dialog = new WebviewWindow("update", {
          url: "update.html?" + query, title, center: true, visible: false,
          decorations: false, resizable: false, maximizable: false, minimizable: false,
          width: Math.max(310, Math.min(480, screen.availWidth - 18)),
          height: Math.max(250, Math.min(404, screen.availHeight - 20)),
        });
        await dialog.once("tauri://error", e => warnOnce("update-win", String(e.payload ?? "创建失败")));
      }
      for (let i = 0; presented !== id && i < 50; i++) {
        if (i === 0 || i % 3 === 0) await emitTo("update", "update-view", { qs: query }).catch(() => {});
        await new Promise(resolve => setTimeout(resolve, 80));
      }
      if (presented !== id) {
        warnOnce("update-win", "The dialog renderer did not become ready.");
        await dialog.close().catch(() => {});
        throw new Error("update renderer unavailable");
      }
      await dialog.unminimize().catch(() => {});
      await dialog.show();
      if (qs.includes("auto=1")) await emitTo("update", "update-shown", id);
      await dialog.setFocus().catch(() => {});
    });
    dlgBusy = run.catch(() => {});
    await run;
    return id;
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
  let deferred = false, checkEpoch = 0;
  function deferIfBusy():boolean {
    if (!sleeping && !commandMuted && !document.hidden) return false;
    if (!deferred) {
      deferred=true;
      window.setTimeout(()=>{ deferred=false; void doCheckUpdate(true); },60_000);
    }
    return true;
  }
  async function doCheckUpdate(silent: boolean) {
    if (silent && deferIfBusy()) return;
    const epoch=++checkEpoch;

    // Results belong only to the check that created the visible view.
    const title = zhUI() ? "翡 · 检查更新" : "Fei · Update";
    if (active) {
      if (!silent) await WebviewWindow.getByLabel("update").then(w => w?.setFocus()).catch(() => {});
      return;
    }
    const request = silent ? "" : await openUpdateDialog("t=checking", title).catch(() => "");
    if (!silent && !request) return;
    const morph = async (qs: string) => {
      await emitTo("update", "update-result", { qs, request }).catch(() => {});
    };
    try {
      const r = await fetchUpdateCheck();
      if (!r.latest) throw new Error("响应无 tag_name");   // 限流 / 异常响应:走 catch,不弹"发现新版本 undefined"
      if (silent) {
        if(epoch!==checkEpoch || active) return;
        invoke("set_update_badge", { on: r.has_new }).catch(() => {});
        // 自动更新(老板令:静默检查发现新版直接装,不等用户点):仅 updater 产物可用时走;
        // 不可用(无 latest.json / 网络面不通)保持老行为只标菜单,交给手动检查兜底
        if (r.has_new && !autoUpdating) {
          let up: Awaited<ReturnType<typeof checkUpdate>> = null;
          try { up = await checkUpdate({timeout:15000}); } catch { /* */ }
          if (up) await up.close().catch(() => {});
          if (up && !autoUpdating && epoch===checkEpoch && !active && !deferIfBusy()) {
            autoUpdating = true;   // 失败不回置:当天不再自动重试(避免打环),菜单标注兜底手动流
            const shown = up.version || r.latest;
            await openUpdateDialog(`t=install&auto=1&latest=${encodeURIComponent(shown)}&cur=${r.current}`,
                                   zhUI() ? "翡 · 自动更新" : "Fei · Auto Update")
              .catch(() => { autoUpdating = false; });
          }
        }
        return;
      }
      invoke("set_update_badge", { on: false }).catch(() => {});   // 手动看过详情,清标注
      if (!r.has_new) { await morph(`t=latest&cur=${r.current}`); return; }
      // updater 产物可用 → 应用内下载安装重启;不可用(网络 / 无 latest.json)回退浏览器流
      let up: Awaited<ReturnType<typeof checkUpdate>> = null;
      try { up = await checkUpdate({timeout:15000}); } catch { /* updater 探测失败走老路径 */ }
      if (up) {
        await up.close().catch(() => {});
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
    openUpdateDialog(`t=about&cur=${encodeURIComponent(cur)}`, zhUI() ? "关于翡" : "About Fei").catch(() => {});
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
