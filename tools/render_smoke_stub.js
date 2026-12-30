// Injected only by the isolated smoke server. Settings and update use their
// local preview mode, with no Tauri IPC or real updater present.
// 证的是"页面活":初始化跑完、该挂的监听挂上了、事件来了画得出来、全程不抛错。
// 证不了的是 Win32 那一侧(窗口真的移动、WebView2 真的收到事件)——那要真机。
//
// 结论(逐项通过与否、页面抛的错、调过的命令、发给外界的事件)写成一行 JSON 放进 <pre id="kf-report">,
// 由 tools/render_smoke.py check 读走。

(() => {
  const page = (location.pathname.split("/").pop() || "index.html").replace(/\.html$/, "");
  const report = { page, checks: [], errors: [], unknown: [], calls: [], emits: [], listens: [], windows: [], updates: [], fetches: [] };
  const check = (name, ok, detail) => {
    report.checks.push({ name, ok: !!ok, detail: detail === undefined ? "" : String(detail) });
  };
  const listens = {};            // 事件名 → 回调 id 列表(页面 listen 挂上来的)
  const callbacks = new Map();   // 回调 id → 页面的处理函数
  let nextId = 1;

  window.addEventListener("error", (e) => report.errors.push("error: " + ((e.error && e.error.stack) || e.message)));
  window.addEventListener("unhandledrejection", (e) => report.errors.push("reject: " + ((e.reason && e.reason.stack) || e.reason)));

  // 各页面会调的命令与返回值(照 Rust 那边的真值写;没列的命令一律拒绝并记进 unknown)
  let panelTicket = 0;
  const panelReceipts = [];
  const ANSWERS = {
    poop: { visitor_landed: () => null },
    panel: {
      panel_rendered: ({ ticket, probe }) => {
        panelReceipts.push({ ticket, probe });
        return null;
      },
      panel_state: () => ({ ticket:panelTicket, ready:true, dev:[], zh:true, visible:true, dnd:false,
        sound:true, login:false, bond:52, stage:2, hatches:3, daily:5,
        weather:"晴 · 18°", neighbors:true, peers:[{name:"Test",cooldown:2}], update:false }),
    },
    index: {
      migrate_local_storage: () => null,
      renderer_state: () => ({ anim: "idle", facing_right: true, sleeping: false, theme: "fluff", speed: 1, sound: true, zh: true }),
      // 更新检查:不带报文 = 让 Rust 自己联网,桩里模拟"连不上"(PAC 代理下 Rust 的 HTTP 库就是这个结果);
      // 带报文 = 页面网络栈兜底取回来的,照 Rust 的 update_check 解析 tag 再交给 kf-core 比较
      update_check: (args) => {
        if (args.json === undefined) return Promise.reject(new Error("网络失败(桩:Rust 的 HTTP 库连不上)"));
        const tag = JSON.parse(args.json).tag_name ?? null;
        return Promise.resolve({ latest: tag, current: "1.0.0", has_new: tag === "v9.9.9" });
      },
      set_update_badge: () => null,
      "plugin:window|get_all_windows": () => [],                       // 还没有弹窗 → 新建
      "plugin:webview|create_webview_window": (args) => { report.windows.push(args.options.label); return null; },
      "plugin:window|show": () => null,
      "plugin:window|unminimize": () => null,
      "plugin:window|set_focus": () => null,
      "plugin:app|version": () => "1.0.0",
      "plugin:updater|check": () => Promise.reject(new Error("桩:没有更新包")),   // 探测失败 → 页面走"前往下载"那种结果
    },
  };

  // 页面网络栈兜底那次 fetch 不许真的出网:拦下来,给一份 GitHub 样式的报文
  const realFetch = window.fetch;
  window.fetch = (input, init) => {
    const url = typeof input === "string" ? input : input.url;
    if (new URL(url, location.href).origin === location.origin) return realFetch(input, init);
    if (page !== "index" || url !== "https://api.github.com/repos/hizml/KingfisherPet/releases/latest") {
      report.errors.push("unexpected external request");
      return Promise.reject(new Error("external request disabled in smoke"));
    }
    report.fetches.push({ url, accept: (init && init.headers && init.headers.Accept) ?? null });
    return Promise.resolve({ ok: true, status: 200, text: async () => JSON.stringify({ tag_name: "v9.9.9" }) });
  };

  if (page !== "settings" && page !== "update") window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: page }, currentWebview: { windowLabel: page, label: page } },
    callbacks,
    transformCallback(cb, once) {
      const id = nextId++;
      callbacks.set(id, (data) => { if (once) callbacks.delete(id); return cb && cb(data); });
      return id;
    },
    unregisterCallback(id) { callbacks.delete(id); },
    runCallback(id, data) { const c = callbacks.get(id); if (c) c(data); },
    convertFileSrc: (p) => p,
    invoke(cmd, args) {
      if (cmd === "plugin:event|listen") {
        (listens[args.event] ||= []).push(args.handler);
        return Promise.resolve(args.handler);
      }
      if (cmd === "plugin:event|unlisten") return Promise.resolve(null);
      if (cmd === "plugin:event|emit" || cmd === "plugin:event|emit_to") {
        report.emits.push({ event: args.event, payload: args.payload });
        if (args.event === "update-view") {
          const id = new URLSearchParams(args.payload.qs).get("view");
          queueMicrotask(() => deliver("update-presented", id));
        }
        return Promise.resolve(null);
      }
      report.calls.push(cmd);
      if (cmd === "update_check") report.updates.push({ json: args.json });
      const table = ANSWERS[page] || {};
      if (Object.hasOwn(table, cmd)) return Promise.resolve(table[cmd](args));
      report.unknown.push(cmd);
      return Promise.reject(new Error("kf-stub: 没给命令 " + cmd + " 准备返回值"));
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };

  // headless Chrome 的 --virtual-time-budget 只快进定时器,不出合成帧:requestAnimationFrame 整个过程只触发一次。
  // 页面里"下一帧再动"(屎下落、重落、访客逐帧飞)全靠它,所以换成按定时器走(16 毫秒一帧,跟着虚拟时间快进)。
  // 这验的是页面逻辑,不是真实渲染节奏
  const rafTimers = new Map();
  let rafId = 1;
  window.requestAnimationFrame = (cb) => {
    const id = rafId++;
    rafTimers.set(id, setTimeout(() => { rafTimers.delete(id); cb(performance.now()); }, 16));
    return id;
  };
  window.cancelAnimationFrame = (id) => { clearTimeout(rafTimers.get(id)); rafTimers.delete(id); };

  // 把一个"Rust → 页面"的事件交给页面的监听(同步跑完;抛错记下来)。返回处理它的监听个数
  const deliver = (event, payload) => {
    const ids = (listens[event] || []).slice();
    for (const id of ids) {
      try {
        window.__TAURI_INTERNALS__.runCallback(id, { event, id: 1, payload });
      } catch (e) {
        report.errors.push("handler " + event + ": " + (e.stack || e));
      }
    }
    return ids.length;
  };

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  // 等到条件成立(最多 `rounds` 轮 × 50 毫秒)。素材是从本地服务器真加载的,不能只等固定时间
  async function until(cond, rounds = 200) {
    for (let i = 0; i < rounds && !cond(); i++) await sleep(50);
    return cond();
  }
  const mustListen = (names) => {
    for (const e of names) check("listen " + e, (listens[e] || []).length > 0, "挂了 " + (listens[e] || []).length + " 个");
  };
  const imgs = (re) => [...document.querySelectorAll("img")].filter((i) => re.test(i.src));
  // The crack stage signals readiness only after its sprite has decoded.
  // Require the actual IPC event before sending any simulated stage events.
  async function stageReady(label) {
    const ready = await until(() => report.emits.some(e =>
      e.event === "child-ready" && e.payload === label), 60);
    check("收到特效层就绪通知 " + label, ready);
  }

  // ───────── 主窗渲染器 ─────────
  async function main() {
    const img = document.getElementById("sprite");
    const src = () => img.getAttribute("src") || "";
    await until(() => /\/fluff\/idle_/.test(src()));
    check("init: 按 renderer_state 画出第一帧", /\/fluff\/idle_/.test(src()), src());
    check("init: 朝右 = 镜像", img.style.transform === "scaleX(-1)", img.style.transform);
    check("init: 老版本 localStorage 迁移命令调过一次", report.calls.filter((c) => c === "migrate_local_storage").length === 1);
    mustListen(["pre-hide", "anim", "face", "theme", "settings", "sleeping", "sound", "audition", "stop-sounds", "mute", "media", "lang",
                "session-change", "show-about", "tray-guide", "check-update", "check-update-silent", "menu", "update-presented", "update-activity"]);
    // 唯一主题的 22 种动画状态(Anim::name),素材表里都得有这个序列,渲染器才换得出帧
    // (帧名不等于状态名:hover 借 fly 的帧,dead 只有一张 dead.png——所以对着 sprites.json 判,不拼名字)
    const manifest = await (await fetch("/Sprites/fluff/sprites.json")).json();
    const anims = ["idle", "walk", "fly", "hover", "dive", "fly_fish", "eat", "sing", "watch", "sun", "sleep", "happy", "egg",
                   "dead", "poop", "peck", "hide", "shake", "puff", "shiver", "forage", "miss"];
    for (const anim of anims) {
      deliver("anim", anim);
      await sleep(40);
      const frames = (manifest.sequences[anim] || []).map((n) => `/fluff/${n}.png`);
      check("anim " + anim, frames.length > 0 && frames.some((f) => src().endsWith(f)), src() + "(素材表:" + frames.length + " 帧)");
    }
    deliver("anim", "miss");
    await until(() => src().includes("/fluff/miss_"), 18);
    check("miss playback", src().includes("/fluff/miss_"), src());
    const launch = src();
    await sleep(180);
    check("miss advances", src().includes("/fluff/miss_") && launch !== src(), src());
    deliver("anim", "idle");
    deliver("theme", "fluff");
    await until(() => src().includes("/fluff/idle_"), 18);
    check("fluff idle", src().includes("/fluff/idle_"), src());
    deliver("anim","miss");
    await sleep(160);
    check("fluff fishing", src().includes("/fluff/miss_"), src());
    deliver("anim","idle");
    check("翻车中断后立即收翅", src().endsWith("/fluff/settle_0.png"), src());
    check("收翅后回到待机", await until(() => src().includes("/fluff/idle_"), 20), src());
    deliver("pre-hide", null);
    check("隐藏时停在静态蛋", src().includes("/fluff/egg_0"));
    deliver("anim", "egg"); await sleep(185);
    check("再显示会重新破壳", src().includes("/fluff/egg_") && !src().includes("/fluff/egg_0."));
    deliver("face", false);
    await sleep(40);
    check("face false(朝左不镜像)", img.style.transform === "none", img.style.transform);
    deliver("theme", "retired");   // 旧指令不再切换主题:不整页 reload
    await until(() => src().includes("/fluff/"));
    check("theme: 旧指令不再切换主题", src().includes("/fluff/"), src());
    deliver("anim", "sleep");
    deliver("settings", { speed: 2, sound: false });
    deliver("sleeping", true);
    const frozen = src();
    deliver("mute", true);
    deliver("media", true);
    deliver("sound", null);   // 睡着 + 静音时来了叫声:不该出声,更不该抛错
    deliver("stop-sounds", null);
    deliver("lang", "en");
    await sleep(300);
    check("暂停时停在缩头帧", frozen.endsWith("/fluff/drowse_0.png") && src() === frozen, src());
    deliver("sleeping", false);
    check("恢复后播完缩头再进入睡眠循环", await until(() => src().includes("/fluff/sleep_"), 20), src());
    deliver("anim", "walk");
    deliver("settings", { speed: 1, sound: true });
    deliver("mute", false);
    deliver("media", false);
    deliver("sound", null);
    deliver("lang", "zh");
    await sleep(200);
    check("醒来回 walk", src().includes("/fluff/walk_"), src());

    // 更新流程(手动检查):开弹窗 → 先问 Rust → Rust 的网络库连不上(模拟 PAC 代理)→ 页面网络栈兜底取回报文
    // → 交给 Rust 解析比较 → 结果发给弹窗。更新插件的探测在桩里失败,所以是"前往下载"那种结果
    const before = report.emits.length;
    deliver("check-update", null);
    await until(() => report.emits.slice(before).some((e) => e.event === "update-result"));
    const asked = report.updates.map((a) => (a.json === undefined ? "rust" : "json:" + JSON.parse(a.json).tag_name));
    check("check-update: 先问 Rust,取不到才由页面兜底运输", asked.join(" → ") === "rust → json:v9.9.9", asked.join(" → "));
    check("check-update: 兜底只取 release 接口,带 GitHub 要的 Accept 头", report.fetches.length === 1
      && report.fetches[0].url === "https://api.github.com/repos/hizml/KingfisherPet/releases/latest"
      && report.fetches[0].accept === "application/vnd.github+json", JSON.stringify(report.fetches));
    check("check-update: 开了更新弹窗", report.windows.includes("update"), JSON.stringify(report.windows));
    const result = report.emits.slice(before).find((e) => e.event === "update-result");
    const view = report.emits.slice(before).find(e => e.event === "update-view");
    const id = view && new URLSearchParams(view.payload.qs).get("view");
    check("check-update: 查询绑定当前弹窗", id && result?.payload?.request === id);
    check("check-update: 结果发给弹窗", !!result && result.payload.qs === "t=found&latest=v9.9.9&cur=1.0.0", JSON.stringify(result && result.payload));
  }

  // ───────── 特效舞台(阴影 / 树枝 / 屎 / 特效 / 访客)─────────
  async function poop() {
    await stageReady("poop");
    mustListen(["visitors-clear", "visitor-speed", "visitor-dismiss", "poop-drop", "poop-redrop", "fx", "branch", "shadow", "stage-origin"]);
    deliver("stage-origin", { x: 0, y: 0 });
    deliver("theme", "fluff");

    // 阴影 / 树枝:发一次就该画出来(位置照载荷),发隐藏就该收掉
    deliver("shadow", { show: true, x: 980, y: 1036, w: 150, h: 40, opacity: 0.8, theme: "fluff" });
    const shadow = imgs(/\/fluff\/shadow\.png$/)[0];
    check("shadow: 画在载荷说的位置", !!shadow && shadow.style.display === "block" && shadow.style.left === "905px"
      && shadow.style.top === "1016px" && shadow.style.opacity === "0.8", shadow && shadow.style.cssText);
    deliver("shadow", { show: false });
    check("shadow: 收掉", !!shadow && shadow.style.display === "none");
    deliver("branch", { show: true, x: 980, y: 534, theme: "fluff" });
    const branch = imgs(/\/fluff\/branch\.png$/)[0];
    check("branch: 枝面中线托住脚", !!branch && branch.style.display === "block" && branch.style.left === "900px"
      && branch.style.top === "504px", branch && branch.style.cssText);
    deliver("branch", { show: false });
    check("branch: 收掉", !!branch && branch.style.display === "none");

    // Simple effects add elements. Pond and hatch reuse or replace a surface.
    const count = () => document.querySelectorAll("img, div").length;
    const fx = (payload) => {
      const before = count();
      const n = deliver("fx", Object.assign({ x: 500, y: 500, dur: 0, spd: 1 }, payload));
      return { n, added: count() - before };
    };
    // Fishing shares one canvas from approach to impact. The gold tail
    // belongs inside the pool. Water droplets must rise above its top edge.
    fx({kind:"pond", right:true, scale:1, elapsed:240});
    const pool = document.querySelector("canvas");
    const pixels = () => {
      const rgba = pool.getContext("2d").getImageData(0,0,pool.width,pool.height).data;
      let gold=0, airborne=0, top=pool.height, bottom=-1;
      for (let i=0; i<rgba.length; i+=4) {
        if (rgba[i+3]<40) continue;
        const y=Math.floor(i/(pool.width*4));
        if (y<90) airborne++;
        top=Math.min(top,y);
        bottom=Math.max(bottom,y);
        if (rgba[i]>225 && rgba[i+1]>=145 && rgba[i+1]<195 && rgba[i+2]<120) gold++;
      }
      return {gold,airborne,top,bottom};
    };
    const before = pixels();
    check("捕鱼:鱼在池中", before.gold>8 && before.airborne===0, JSON.stringify(before));
    check("捕鱼:水面贴近底边", before.top>=94 && before.top<=97 && before.bottom>=120 && before.bottom<=123, JSON.stringify(before));
    fx({kind:"splash",scale:1});
    await sleep(260);
    const hit = pixels();
    check("入水:同一画布弹起水珠", document.querySelector("canvas")===pool && hit.airborne>10, JSON.stringify(hit));
    check("水波贴图已加载", performance.getEntriesByType("resource").some(r => r.name.endsWith("/fluff/splash_ring.png")));
    fx({kind:"pond_clear"});
    check("捕鱼中断收起水面", !pool.isConnected);
    const kinds = [
      { kind: "droplets" }, { kind: "notes" }, { kind: "zzz" },
      { kind: "mood", sym: "💢" }, { kind: "sun", x: 500, y: 300, dur: 2 },
      { kind: "snow" }, { kind: "rain" },
      { kind: "toast", tag: "🐦 小翠 来串门了" },
      { kind: "egg" },
      { kind: "visitor", token: 77, tag: "小翠", theme: "retired" },

    ];
    for (const k of kinds) {
      const r = fx(k);
      check("fx " + k.kind, r.n > 0 && r.added > 0, "监听 " + r.n + " 个,新增 " + r.added + " 个元素");
    }
    check("孵化:蛋已出现", !!document.querySelector('[data-visitor="egg"]'));
    const guest = document.querySelector('[data-visitor="visitor"]');
    check("访客首帧", /(?:#|\/fluff\/)visitor_fly_2\.png$/.test(guest?.src));
    deliver("visitor-speed", 1.5);
    deliver("visitor-dismiss", 76);
    check("旧场次不能清走当前访客", guest?.isConnected);
    fx({kind:"child",ex:480,ey:530});
    check("破壳:幼鸟接替蛋", !document.querySelector('[data-visitor="egg"]') &&
      document.querySelectorAll('[data-visitor="child"]').length === 1);
    check("新动作贴图", ["anger","rain","snowflake","splash_drop","note"].every(name => [...document.images].some(i => i.src.endsWith("/fluff/"+name+".png"))));
    fx({ kind: "zzz_clear" });   // 只收不加:不抛错就行
    check("幼鸟接手舞台时取消旧访客", !guest?.isConnected &&
      imgs(/(?:#|\/fluff\/)visitor_fly_2\.png$/).length === 1);
    await sleep(400);   // 让 visitor / child / egg 的逐帧动画跑几拍(它们的 step 抛错会自清并写日志)
    check("visitor / child 跑动中无异常", !report.emits.some((e) => e.event === "log" && /异常自清/.test(e.payload)),
      JSON.stringify(report.emits.filter((e) => e.event === "log")));

    check("取消的访客不应答", !report.calls.includes("visitor_landed"));
    deliver("visitors-clear", null);
    await sleep(40);
    check("隐藏后访客与名牌已清理", !document.querySelector("[data-visitor]"));
    // 屎:从屁股(顶边 1008)落下,底边贴到落点 1030;承载面没了 → 重落到底边 1040
    deliver("poop-drop", { id: 1, x: 1860, y: 1008, landingY: 1030, fallSec: 0.15, spd: 1, sitMs: 8000 });
    let p = null;
    await until(() => !!(p = document.querySelector('img[data-poop="1"]')));
    check("poop-drop: 画出来,水平居中在载荷的 x 上", !!p && p.style.left === (1860 - 19) + "px", p && p.style.cssText);
    const topPx = () => parseFloat(p.style.top);
    check("poop-drop: 下落时长 = fallSec ÷ spd(读回来的是浏览器序列化过的写法)", p.style.transition === "top 0.15s ease-in, opacity 1.2s", p.style.transition);
    await until(() => topPx() !== 1008);   // 下一帧起落,到底边贴住 landingY(屎贴图的高度由素材裁出来,这里只看落点附近)
    const landed = topPx();
    check("poop-drop: 底边贴到 landingY", landed < 1030 && landed > 1000, landed);
    deliver("poop-redrop", { id: 1, x: 1860, from: 1030, to: 1040, fallSec: 0.2, spd: 1 });
    check("poop-redrop: 按 Rust 给的时长重落", p.style.transition === "top 0.2s ease-in, opacity 1.2s", p.style.transition);
    await until(() => topPx() !== landed);
    check("poop-redrop: 底边改贴到新落点(下移 10)", Math.abs(topPx() - landed - 10) < 0.01, landed + " → " + topPx());
    // 坐标是物理像素,页面按 devicePixelRatio 换算成 CSS 像素
    check("物理 → CSS 换算按 DPR", p.style.left === (1860 / (window.devicePixelRatio || 1) - 19) + "px", "dpr=" + window.devicePixelRatio);
    // 舞台原点:页面把 body 平移回虚拟桌面原点
    deliver("stage-origin", { x: -1280, y: 0 });
    check("stage-origin: body 平移", document.body.style.transform === "translate(1280px, 0px)", document.body.style.transform);
  }

  // ───────── 裂纹舞台 ─────────
  async function crack() {
    await stageReady("crack");
    check("裂纹贴图解码成功", !report.emits.some(e =>
      e.event === "log" && String(e.payload).startsWith("crack art:")));
    mustListen(["crack-at", "crack-clear", "stage-origin"]);
    deliver("stage-origin", { x: 0, y: 0 });
    deliver("theme", "fluff");
    const cv = document.getElementById("c");
    const ink = () => {
      const d = cv.getContext("2d").getImageData(0, 0, cv.width, cv.height).data;
      let n = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i]) n++;
      return n;
    };
    check("初始: 没有裂纹", ink() === 0, ink());
    const hit = async (x,y) => {
      deliver("crack-at", {x,y});
      await sleep(180);  // The crack reveal takes 115 ms plus frame scheduling.
      return ink();
    };
    check("empty plate uses one pixel",cv.width===1&&cv.height===1);
    const x = Math.floor(innerWidth*devicePixelRatio*.25), y = Math.floor(innerHeight*devicePixelRatio*.5);
    const one = await hit(x, y);
    check("首次接触有裂纹", one>100, one);
    const near = await hit(x+5,y+2);
    check("近处接触原裂纹扩大", near>one, one+" → "+near);
    const three = await hit(3*x,y);
    check("远处接触新增裂纹", three>near+one*.65, near+" → "+three);
    deliver("theme", "retired");
    deliver("crack-clear");
    check("crack-clear: 擦干净", ink() === 0, ink());
    check("repair released canvas", cv.width===1&&cv.height===1);
  }

  async function update() {
    await until(() => document.body.dataset.mode, 40);
    const args = new URLSearchParams(location.search);
    const state = args.get("auto") === "1" ? "progress" : args.get("t");
    const count = {found:2, latest:1, error:2, guide:2, about:3, checking:1, install:2, progress:1, failed:2};
    const buttons = [...document.querySelectorAll("#b button")];
    const meter = document.querySelector("#meter");
    const title = document.querySelector("#t")?.textContent;
    const english = args.get("lang") === "en";
    check(state + ": 视图与标题", document.body.dataset.mode === state && !!title, title);
    check("操作按钮", buttons.length === count[state] && buttons.every(b => b.textContent.trim()), buttons.length);
    check("标题栏", document.querySelectorAll("#windowBar button").length === 1 &&
      document.querySelector("#windowBar .win-close")?.getAttribute("aria-label") === (english ? "Close" : "关闭"));
    check("进度条显隐", !!meter && meter.hidden === !["checking","progress"].includes(state));
    if (state === "progress") {
      check("取消更新", buttons[0].textContent.trim() === (english ? "Cancel update" : "取消更新"));
      check("下载时关闭即取消", document.querySelector("#m").textContent.includes(english ? "cancel the update" : "关闭窗口将取消"));
      check("下载阶段", document.querySelector("#phase").textContent === (english ? "Downloading" : "正在下载"));
    }
    if (state === "about") check("版本号", document.querySelector("#version")?.textContent === "v"+args.get("cur"));
    if (state === "guide") check("托盘示例", !document.querySelector("#trayExample").hidden);
    check("无原生安装调用", !window.__TAURI_INTERNALS__ && !report.calls.length && !report.fetches.length);
  }

  async function settings() {
    const tab = location.hash.slice(1) || "daily";
    await until(() => document.querySelector('[aria-pressed="true"]'), 40);
    for (const id of ["lanOn","lanDuet","wxKeyTest","dailyTab","weatherTab","neighborsTab","audition","langs","pose","sndStatus","peck","wxStat"]) {
      check("settings #" + id, !!document.getElementById(id));
    }
    check("已初始化", document.querySelector('[aria-pressed="true"]') && !window.__TAURI_INTERNALS__);
    check("设置页签 " + tab, !document.getElementById(tab).hidden && document.getElementById(tab+"Tab").getAttribute("aria-selected") === "true");
    check("无旧主题", !document.getElementById("themes"));
    for (const control of ["minimize","maximize","close"]) {
      check("标题栏 "+control, !!document.querySelector("#windowBar .win-"+control)?.getAttribute("aria-label"));
    }
  }

  async function panel() {
    const q = s => document.querySelector(s);
    const act = name => q('[data-action="'+name+'"]');
    await until(() => act("more"), 40);
    mustListen(["panel-open","panel-refresh"]);
    check("预热控件回执", panelReceipts.some(r => r.ticket === 0 && r.probe === 0));
    panelTicket = 17;
    deliver("panel-open", panelTicket);
    check("本次打开收到独立绘制回执", await until(() =>
      panelReceipts.some(r => r.ticket === panelTicket && r.probe === undefined), 20));
    window.dispatchEvent(new CustomEvent("kf-panel-show", { detail: panelTicket }));
    await sleep(50);
    check("重复唤醒只回执一次", panelReceipts.filter(r => r.ticket === panelTicket).length === 1);
    check("托盘 6 个动作", q("#actions").children.length === 6 && act("miss").textContent === "捕鱼翻车");
    check("声音和亲密度", q("#sound").getAttribute("aria-checked") === "true" && q("#bond").textContent.includes("52 / 100"));
    check("天气状态", q("#top").textContent === "晴 · 18°");
    act("more").click();
    check("更多菜单", !q("#sub").hidden && act("checkupdate") && act("about"));
    act("scenes").click();
    check("场景图库", q("#gallery").children.length === 9 && act("scene:rain") && act("scene:forage"));
    check("场景贴图", await until(() => [...document.querySelectorAll("#gallery img")].every(i => i.complete && i.naturalWidth > 0),40));
    q("#back").click();
    act("neighbors").click();
    check("邻居访问冷却", act("lanvisit:Test").disabled && !act("lanfish:Test").disabled);
    q("#back").click();
    act("growth").click();
    check("成长页", q("#stages").children.length === 6 && q("#stages .now"));
    q("#back").click();
    check("返回托盘首页", !q("#home").hidden && !report.calls.includes("panel_action"));
  }

  const drivers = { index: main, poop, crack, update, settings, panel };
  (async () => {
    await sleep(700);   // 等页面自己的模块脚本跑完初始化、把监听挂上
    try {
      if (drivers[page]) {
        await drivers[page]();
      } else {
        check("认识的页面", false, page);
      }
    } catch (e) {
      report.errors.push("driver: " + (e.stack || e));
    }
    report.listens = Object.keys(listens);
    const pre = document.createElement("pre");
    pre.id = "kf-report";
    pre.hidden = true;
    pre.textContent = JSON.stringify(report);
    document.body.appendChild(pre);
  })();
})();
