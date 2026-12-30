import { defineConfig } from "vite";
import { resolve } from "path";
import { readFileSync } from "node:fs";

// One WebView load gives the stage enough real artwork for all three phases,
// even if later image requests must wait on a busy Windows UI thread.
const visitorFrames = Object.fromEntries(
  ["visitor_fly_2", "visitor_fly_8", "visitor_idle_0", "visitor_sing_1", "visitor_sing_6"]
    .map(name => {
      const file = resolve(__dirname, "public/Sprites/fluff", name + ".png");
      return [name, "data:image/png;base64," + readFileSync(file).toString("base64") + "#" + name + ".png"];
    })
);

// Tauri 推荐的 vite 配置:固定端口、不清屏(看 tauri 输出)、es2022 目标(弹窗脚本用顶层 await)
export default defineConfig({
  define: {
    __FEI_VISITOR__: JSON.stringify(visitorFrames),
    __FEI_FRAMES__: readFileSync(resolve(__dirname, "public/Sprites/fluff/sprites.json"), "utf8"),
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  envPrefix: ["VITE_", "TAURI_"],
  build: {
    target: "es2022",
    assetsDir: ".",
    // 多入口:crack/poop 是独立 webview 窗口,不写进 input 的话 vite build 只打 index.html,
    // 打包后这两个窗口 404(裂纹/屎不渲染)
    rollupOptions: {
      input: {
        panel: resolve(__dirname, "panel.html"),
        main: resolve(__dirname, "index.html"),
        crack: resolve(__dirname, "crack.html"),
        poop: resolve(__dirname, "poop.html"),
        settings: resolve(__dirname, "settings.html"),
        update: resolve(__dirname, "update.html"),
      },
    },
  },
});
