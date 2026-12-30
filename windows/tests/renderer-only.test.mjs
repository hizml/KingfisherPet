// Windows 的页面只是渲染器与表单:行为判断、状态、窗口移动、联网查天气 / 查版本都在 Rust 壳里
// (src-tauri/src/shell + kf-core)。两端原来的纯逻辑单测(版本比较 / 昼夜 / 天气 / 成长 / 局域网)
// 已并进 kf-core 的 cargo test;这里守的是"页面别又长回执行器"这条边界——
// 页面里一旦出现行为、权威状态或移窗,测试当场红。
import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const pages = readdirSync(root).filter((f) => f.endsWith(".html"));
const modules = readdirSync(join(root, "src")).filter((f) => f.endsWith(".ts") || f.endsWith(".mjs"));
const read = (f) => readFileSync(join(root, f), "utf8");
const all = [...pages.map((f) => [f, read(f)]), ...modules.map((f) => ["src/" + f, read(join("src", f))])];

test("页面模块仅含渲染、音频、日志与面板视图", () => {
  assert.deepEqual([...modules].sort(), ["audio.ts", "log.ts", "main.ts", "panel.ts", "sprite.ts", "update.mjs", "visitor.ts", "vite-env.d.ts", "window-bar.ts"]);
});

test("页面不移动窗口、不改点击穿透、不轮询光标", () => {
  const banned = /setPosition|setIgnoreCursorEvents|startDragging|outerPosition\(\)\s*\.\s*then|cursor_pos_cmd|front_perch_cmd|window_at_point_cmd|window_rect_cmd|surfaces_below_cmd|work_area_cmd|anim_guard|assert_z_cmd|stage_visibility|show_no_activate/;
  for (const [f, raw] of all) {
    const s = f === "src/window-bar.ts" ? raw.replace("native.startDragging()", "windowBarDrag()") : raw;
    assert.ok(!banned.test(s), `${f} 里不该再有:${banned.exec(s)?.[0]}`);
  }
});

test("页面不持有权威状态(localStorage 只许启动时读一次做迁移)", () => {
  for (const [f, s] of all) {
    assert.ok(!/localStorage\.(setItem|removeItem)\s*\(/.test(s), `${f} 不该再往 localStorage 写`);
    assert.ok(!/localStorage\.getItem\s*\(/.test(s), `${f} 不该再从 localStorage 读(状态在 Rust,问命令)`);
  }
  // 迁移那一下是只读的
  assert.ok(read("src/main.ts").includes('invoke("migrate_local_storage"'), "老版本的 localStorage 迁移不能丢");
});

test("页面不自己联网查天气或查版本(都在 Rust;只留两处例外)", () => {
  // 例外一:设置窗的和风 Key 测试
  for (const [f, s] of all) {
    if (f !== "src/main.ts") {
      assert.ok(!/api\.open-meteo\.com|geocoding-api\.open-meteo\.com|ipapi\.co|api\.github\.com/.test(s), `${f} 里不该有联网地址`);
    }
    assert.ok(!/api\.open-meteo\.com|geocoding-api\.open-meteo\.com|ipapi\.co/.test(s), `${f} 里不该再查天气`);
  }
  assert.ok(read("settings.html").includes("qweatherapi.com") || read("settings.html").includes("fetch("), "设置窗的 Key 测试保留");
  // 例外二:主窗在 Rust 取不到 GitHub 报文时(Rust 的 HTTP 库不认 PAC 代理),用自己的网络栈把报文取回来交给 Rust。
  // 只运输、不判断:解析与比较在 Rust 的 update_check,所以报文必须原样交回去
  const main = read("src/main.ts");
  assert.equal((main.match(/api\.github\.com/g) ?? []).length, 1, "GitHub 地址只许出现在兜底运输这一处");
  assert.equal((main.match(/\bfetch\(/g) ?? []).length, 1, "主窗只许 fetch 这一次");
  assert.ok(main.includes('invoke<UpdateCheck>("update_check", { json:'), "兜底取回的报文必须交给 Rust 解析与比较");
});

test("页面里没有行为状态机(帧序列名只从 Rust 的 anim 事件来)", () => {
  for (const [f, s] of all) {
    assert.ok(!/scheduleThink|beginAction|thinkBands|napSeconds|dayFactors|feedAllowed|petAllowed/.test(s), `${f} 里不该有行为逻辑`);
  }
});
