// 渲染冒烟用的 Tauri 桩。tools/render_smoke.py serve 把它注入 /index.html、/poop.html、/crack.html 的 <head> 里,
// 先于页面自己的模块脚本执行。headless Chrome 里没有 Tauri:这里伪造 window.__TAURI_INTERNALS__
// (接口与 @tauri-apps/api/mocks.js 一致),让页面以为自己跑在 Tauri 里;然后按页面把"Rust 会发来的事件"演一遍。
//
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
  const ANSWERS = {
    index: {
      migrate_local_storage: () => null,
      renderer_state: () => ({ anim: "idle", facing_right: true, sleeping: false, theme: "flat", speed: 1, sound: true, zh: true }),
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
      "plugin:app|version": () => "1.0.0",
      "plugin:updater|check": () => Promise.reject(new Error("桩:没有更新包")),   // 探测失败 → 页面走"前往下载"那种结果
    },
  };

  // 页面网络栈兜底那次 fetch 不许真的出网:拦下来,给一份 GitHub 样式的报文
  const realFetch = window.fetch;
  window.fetch = (input, init) => {
    const url = typeof input === "string" ? input : input.url;
    if (!url.startsWith("https://api.github.com/")) return realFetch(input, init);
    report.fetches.push({ url, accept: (init && init.headers && init.headers.Accept) ?? null });
    return Promise.resolve({ ok: true, status: 200, text: async () => JSON.stringify({ tag_name: "v9.9.9" }) });
  };

  window.__TAURI_INTERNALS__ = {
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

  // ───────── 主窗渲染器 ─────────
  async function main() {
    const img = document.getElementById("sprite");
    const src = () => img.getAttribute("src") || "";
    await until(() => /\/flat\/idle_/.test(src()));
    check("init: 按 renderer_state 画出第一帧", /\/flat\/idle_/.test(src()), src());
    check("init: 朝右 = 镜像", img.style.transform === "scaleX(-1)", img.style.transform);
    check("init: 老版本 localStorage 迁移命令调过一次", report.calls.filter((c) => c === "migrate_local_storage").length === 1);
    mustListen(["anim", "face", "theme", "settings", "sleeping", "sound", "stop-sounds", "mute", "media", "lang",
                "session-change", "show-about", "tray-guide", "check-update", "check-update-silent", "menu", "do-update"]);
    // 脑会发的 21 种动画状态(Anim::name),素材表里都得有这个序列,渲染器才换得出帧
    // (帧名不等于状态名:hover 借 fly 的帧,dead 只有一张 dead.png——所以对着 sprites.json 判,不拼名字)
    const manifest = await (await fetch("/Sprites/flat/sprites.json")).json();
    const anims = ["idle", "walk", "fly", "hover", "dive", "fly_fish", "eat", "sing", "watch", "sun", "sleep", "happy", "egg",
                   "dead", "poop", "peck", "hide", "shake", "puff", "shiver", "forage"];
    for (const anim of anims) {
      deliver("anim", anim);
      await sleep(40);
      const frames = (manifest.sequences[anim] || []).map((n) => `/flat/${n}.png`);
      check("anim " + anim, frames.length > 0 && frames.some((f) => src().endsWith(f)), src() + "(素材表:" + frames.length + " 帧)");
    }
    deliver("face", false);
    await sleep(40);
    check("face false(朝左不镜像)", img.style.transform === "none", img.style.transform);
    deliver("theme", "ink");   // 原地换装:不整页 reload
    await until(() => src().includes("/ink/"));
    check("theme: 原地换装", src().includes("/ink/"), src());
    deliver("anim", "sleep");
    deliver("settings", { speed: 2, sound: false });
    deliver("sleeping", true);
    deliver("mute", true);
    deliver("media", true);
    deliver("sound", null);   // 睡着 + 静音时来了叫声:不该出声,更不该抛错
    deliver("stop-sounds", null);
    deliver("lang", "en");
    await sleep(300);
    check("anim sleep(换装后照样换帧)", src().includes("/ink/sleep_"), src());
    deliver("sleeping", false);
    deliver("anim", "walk");
    deliver("settings", { speed: 1, sound: true });
    deliver("mute", false);
    deliver("media", false);
    deliver("sound", null);
    deliver("lang", "zh");
    await sleep(200);
    check("醒来回 walk", src().includes("/ink/walk_"), src());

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
    check("check-update: 结果发给弹窗", !!result && result.payload.qs === "t=found&latest=v9.9.9&cur=1.0.0", JSON.stringify(result && result.payload));
  }

  // ───────── 特效舞台(阴影 / 树枝 / 屎 / 特效 / 访客)─────────
  async function poop() {
    check("握手: 报了 child-ready", report.emits.some((e) => e.event === "child-ready" && e.payload === "poop"));
    mustListen(["theme", "poop-drop", "poop-redrop", "fx", "branch", "shadow", "stage-origin"]);
    deliver("stage-origin", { x: 0, y: 0 });
    deliver("theme", "flat");

    // 阴影 / 树枝:发一次就该画出来(位置照载荷),发隐藏就该收掉
    deliver("shadow", { show: true, x: 980, y: 1036, w: 150, h: 40, opacity: 0.8, theme: "flat" });
    const shadow = imgs(/\/flat\/shadow\.png$/)[0];
    check("shadow: 画在载荷说的位置", !!shadow && shadow.style.display === "block" && shadow.style.left === "905px"
      && shadow.style.top === "1016px" && shadow.style.opacity === "0.8", shadow && shadow.style.cssText);
    deliver("shadow", { show: false });
    check("shadow: 收掉", !!shadow && shadow.style.display === "none");
    deliver("branch", { show: true, x: 980, y: 534, theme: "flat" });
    const branch = imgs(/\/flat\/branch\.png$/)[0];
    check("branch: 枝面中线托住脚", !!branch && branch.style.display === "block" && branch.style.left === "900px"
      && branch.style.top === "504px", branch && branch.style.cssText);
    deliver("branch", { show: false });
    check("branch: 收掉", !!branch && branch.style.display === "none");

    // 特效:每一种都该当场往页面上加东西
    const count = () => document.querySelectorAll("img, div").length;
    const fx = (payload) => {
      const before = count();
      const n = deliver("fx", Object.assign({ x: 500, y: 500, dur: 0, spd: 1 }, payload));
      return { n, added: count() - before };
    };
    const kinds = [
      { kind: "splash" }, { kind: "droplets" }, { kind: "notes" }, { kind: "zzz" },
      { kind: "mood", sym: "💢" }, { kind: "sun", x: 500, y: 300, dur: 2 },
      { kind: "snow" }, { kind: "rain" },
      { kind: "toast", tag: "🐦 小翠 来串门了" },
      { kind: "egg" },
      { kind: "visitor", tag: "小翠", theme: "ink" },
      { kind: "child", ex: 480, ey: 530 },
    ];
    for (const k of kinds) {
      const r = fx(k);
      check("fx " + k.kind, r.n > 0 && r.added > 0, "监听 " + r.n + " 个,新增 " + r.added + " 个元素");
    }
    fx({ kind: "zzz_clear" });   // 只收不加:不抛错就行
    // 访客穿自己的皮肤:第一帧就得是来客主题的图
    check("visitor: 首帧穿来客皮肤", imgs(/\/ink\/visitor_fly_2\.png$/).length === 1);
    await sleep(400);   // 让 visitor / child / egg 的逐帧动画跑几拍(它们的 step 抛错会自清并写日志)
    check("visitor / child 跑动中无异常", !report.emits.some((e) => e.event === "log" && /异常自清/.test(e.payload)),
      JSON.stringify(report.emits.filter((e) => e.event === "log")));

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
    check("握手: 报了 child-ready", report.emits.some((e) => e.event === "child-ready" && e.payload === "crack"));
    mustListen(["theme", "crack-at", "crack-clear", "stage-origin"]);
    deliver("stage-origin", { x: 0, y: 0 });
    deliver("theme", "flat");
    const cv = document.getElementById("c");
    const ink = () => {
      const d = cv.getContext("2d").getImageData(0, 0, cv.width, cv.height).data;
      let n = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i]) n++;
      return n;
    };
    check("初始: 没有裂纹", ink() === 0, ink());
    deliver("crack-at", { x: 500, y: 300 });
    const one = ink();
    check("啄一下: 有裂纹", one > 100, one);
    deliver("crack-at", { x: 505, y: 302 });   // 近处:长在同一处裂纹上
    deliver("crack-at", { x: 900, y: 600 });   // 远处:新的一处
    const three = ink();
    check("再啄两下: 裂纹变多(累积)", three > one * 1.5, one + " → " + three);   // 裂纹的形状带随机,只看"明显变多"
    deliver("theme", "ink");
    deliver("crack-clear");
    check("crack-clear: 擦干净", ink() === 0, ink());
  }

  const drivers = { index: main, poop, crack };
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
