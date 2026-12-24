// 加载当前主题的 sprites.json + 预加载所有帧 png。
// 对应 macOS SpriteLibrary(帧)。逐像素 alpha 不在这里算:Windows 的点击穿透由 Rust 判定,
// 读的是素材里随帧生成的 hit.bin(tools/gen_sprites.py)。

export interface SpriteManifest {
  fps: Record<string, number>;
  sequences: Record<string, string[]>;
}

/** 单帧:图像 */
export interface Frame {
  img: HTMLImageElement;
  w: number;
  h: number;
}

export class SpriteLibrary {
  manifest: SpriteManifest = { fps: {}, sequences: {} };
  frames: Map<string, Frame> = new Map();
  theme = "flat";

  async load(theme: string) {
    this.theme = theme;
    const base = `${import.meta.env.BASE_URL}Sprites/${theme}`;
    const res = await fetch(`${base}/sprites.json`);
    if (!res.ok) {
      console.error("sprites.json 加载失败", res.status);
      return;
    }
    this.manifest = await res.json();
    const names = new Set<string>();
    Object.values(this.manifest.sequences).forEach(seq => seq.forEach(n => names.add(n)));
    await Promise.all([...names].map(n => new Promise<void>(resolve => {
      const img = new Image();
      img.src = `${base}/${n}.png`;
      img.onload = () => {
        this.frames.set(n, { img, w: img.naturalWidth, h: img.naturalHeight });
        resolve();
      };
      img.onerror = () => { console.warn("缺帧", n); resolve(); };
    })));
  }

  frame(name: string): Frame | undefined { return this.frames.get(name); }
  sequence(state: string): string[] { return this.manifest.sequences[state] ?? ["idle_0"]; }
  fps(state: string): number { return this.manifest.fps[state] ?? 8; }
}
