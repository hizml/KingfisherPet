// 只缓存帧表与播放点附近的 PNG。点击穿透仍由 Rust 使用对应的 frames-hit.bin 判定。
export interface SpriteManifest {
  fps: Record<string, number>;
  sequences: Record<string, string[]>;
}

declare const __FEI_FRAMES__: SpriteManifest | undefined;
const base = `${import.meta.env.BASE_URL}Sprites/`;
const fallback = "fluff";
const manifests = new Map<string, Promise<SpriteManifest>>();

/** 壳只下发白名单中的主题。主窗、来访小鸟与孵化特效都以同一份帧表为准。 */
export function manifestFor(_theme: string): Promise<SpriteManifest> {
  const theme = fallback;
  let pending = manifests.get(theme);
  if (!pending) {
    // Build the sheet into the renderer so first paint needs no manifest IPC.
    pending = typeof __FEI_FRAMES__ !== "undefined" ? Promise.resolve(__FEI_FRAMES__) : fetch(`${base}${theme}/sprites.json`).then(async res => {
      if (!res.ok) throw new Error(`${theme}/sprites.json: ${res.status}`);
      return (await res.json()) as SpriteManifest;
    }).catch(err => {
      manifests.delete(theme);  // 临时失败允许下次重试
      throw err;
    });
    manifests.set(theme, pending);
  }
  return pending;
}

// Mirror shell/input.rs. A new anim event starts a fresh take. Without a new
// event these clips hold their last frame, including on slow ticks and reload.
const oneShots = new Set(["egg", "miss", "eat", "forage", "shake", "puff", "dive", "fly_fish", "peck"]);
export function playsOnce(state: string): boolean {
  return oneShots.has(state);
}

// Intro cels in the 2.1.6 sheet are not part of the breathing/wingbeat loop.
// Match the Rust hit mask and Mac SpriteLibrary for reloads and speed changes.
function loopIndex(state: string, frame: number, length: number): number {
  const intro = state === "fly" && length === 14 ? 4 :
    (state === "idle" && length === 31) || (state === "sleep" && length === 13) ? 3 : 0;
  return frame < intro ? frame : intro + (frame - intro) % (length - intro);
}

function indexFor(sheet: SpriteManifest, state: string, time: number, length: number): number {
  const frame = Math.floor((Number.isFinite(time) ? Math.max(0, time) : 0) * Math.max(1, sheet.fps[state] ?? 8));
  return playsOnce(state) ? Math.min(frame, length - 1) : loopIndex(state, frame, length);
}

export function spriteURL(_theme: string, name: string): string {
  const theme = fallback;
  return `${base}${theme}/${name}.png`;
}

/** 舞台用短序列。帧表送达前保留调用方已画出的首帧。 */
export function stagePlayer(img: HTMLImageElement, theme: string, embedded?: Record<string, string>) {
  let pending: HTMLImageElement | undefined;
  let ready: { state: string; src: string } | undefined;
  let shownState = "";
  let externalShown = false;
  function visitorFrame(state: string, seconds: number, url?: string) {
    if (!embedded) return;
    const phase = Math.floor(seconds * 6) % 2;
    const key = state === "visitor_fly" ? (phase ? "visitor_fly_8" : "visitor_fly_2")
      : state === "visitor_sing" ? (phase ? "visitor_sing_6" : "visitor_sing_1")
      : "visitor_idle_0";
    if (shownState !== state) {
      shownState = state;
      externalShown = false;
    }
    // Only put a fully decoded frame on the visible bird. A slow request can
    // span landing or takeoff, so never allow it to replace a different pose.
    if (ready && ready.state === state) {
      img.src = ready.src;
      externalShown = true;
    } else if (!externalShown && img.getAttribute("src") !== embedded[key]) {
      img.src = embedded[key];
    }
    ready = undefined;
    if (!url || pending || img.getAttribute("src") === url) return;
    const loader = pending = new Image();
    loader.decoding = "async";
    loader.src = url;
    void loader.decode().then(() => {
      ready = { state, src: url };
    }).catch(() => {}).finally(() => { pending = undefined; });
  }
  let sheet: SpriteManifest | undefined;
  let lead: HTMLImageElement | undefined;
  let nextURL = "";
  void manifestFor(theme).then(value => { sheet = value; }).catch(e => console.warn("舞台帧表", e));
  return (state: string, seconds: number, duration?: number) => {
    const frames = sheet?.sequences[state];
    if (!sheet || !frames?.length) {
      if (embedded && state.startsWith("visitor_")) visitorFrame(state, seconds);
      return;
    }
    const phase = duration && duration > 0
      ? seconds / duration * frames.length / Math.max(1, sheet.fps[state] ?? 8)
      : seconds;
    const index = indexFor(sheet, state, phase, frames.length);
    const url = spriteURL(theme, frames[index]);
    if (state.startsWith("visitor_")) {
      if (embedded) return visitorFrame(state, seconds, url);
      // Never replace an outstanding request every animation tick. Under memory
      // pressure that can leave a moving nameplate with no decoded bird.
      if (img.complete === false && img.getAttribute("src")) return;
      const next = spriteURL(theme, frames[(index + 1) % frames.length]);
      if (next !== nextURL) {
        nextURL = next;
        lead = new Image();
        lead.decoding = "async";
        lead.src = next;
        void lead.decode().catch(() => {});
      }
    }
    if (img.getAttribute("src") !== url) img.src = url;
  };
}

export class SpriteLibrary {
  private manifest?: SpriteManifest;
  private generation = 0;
  private ahead = new Map<string, HTMLImageElement>();
  private lastURL = "";
  private lastIndex = -1;
  private lastState = "";

  /** 切换过程中继续使用旧帧表，加载完成后一次换好。快速连点只提交最后一次请求。 */
  async load(theme: string): Promise<boolean> {
    const generation = ++this.generation;
    const manifest = await manifestFor(theme);
    if (generation !== this.generation) return false;
    this.manifest = manifest;
    this.lastIndex = -1;
    this.ahead.clear();
    return true;
  }

  /** Next frame boundary in wall time. A single-shot stops at its last frame.
   * Keep the same timebase as frameURL even after a late wake-up or rate change. */
  delayMs(state: string, seconds: number, speed: number): number | undefined {
    const sheet = this.manifest;
    if (!sheet || state === "pre-hide") return;
    const frames = sheet.sequences[state] ?? sheet.sequences.idle;
    if (!frames || frames.length < 2) return;
    const fps = Math.max(1, sheet.fps[state] ?? 8);
    const at = Math.max(0, seconds) * fps;
    if (playsOnce(state) && at >= frames.length - 1) return;
    const remaining = (Math.floor(at) + 1 - at) / fps;
    return Math.max(2, Math.ceil(1000 * remaining / Math.max(0.5, speed)));
  }

  /** 返回当前帧的 URL，切动作可当场赋给主图，不等待所有图片解码。 */
  frameURL(state: string, seconds: number): string | undefined {
    const sheet = this.manifest;
    if (!sheet) return;
    const theme = fallback;
    const frames = sheet.sequences[state] ?? sheet.sequences.idle;
    if (!frames?.length) return;
    const idx = indexFor(sheet, state, seconds, frames.length);
    if (idx === this.lastIndex && state === this.lastState) return this.lastURL;
    this.lastIndex = idx;
    this.lastState = state;
    this.lastURL = spriteURL(theme, frames[idx]);

    // 15fps 即使在 1.5 倍速也有约 0.27 秒提前量。含当前帧最多保留 7 张 320² 图像。
    const next = new Map<string, HTMLImageElement>();
    const ahead = Math.min(7, playsOnce(state) ? frames.length - idx : frames.length);
    for (let i = 0; i < ahead; i++) {
      const url = spriteURL(theme, frames[loopIndex(state, idx + i, frames.length)]);
      if (next.has(url)) continue;
      let img = this.ahead.get(url);
      if (!img) {
        img = new Image();
        img.decoding = "async";
        img.src = url;
        void img.decode().catch(() => console.warn("缺帧", url));
      }
      next.set(url, img);
    }
    this.ahead = next;
    return this.lastURL;
  }
}
