import { getCurrentWindow } from "@tauri-apps/api/window";
import "./window-bar.css";

interface WindowBarOptions {
  kind: "settings" | "update";
  zh: boolean;
  title: string;
  onClose?: () => void | Promise<void>;
}

const marks = {
  minimize: '<path d="M2 8h12"/>',
  maximize: '<rect x="2.5" y="2.5" width="11" height="11" rx="1.6"/>',
  restore: '<path d="M5 4V3q0-1.3 1.3-1.3H13q1.3 0 1.3 1.3v6.7Q14.3 11 13 11h-1"/><rect x="1.7" y="5" width="9.3" height="9.3" rx="1.4"/>',
  close: '<path d="M3 3l10 10M13 3 3 13"/>',
};
type Mark = keyof typeof marks;
const labels: Record<Mark, [string, string]> = {
  minimize: ["最小化", "Minimize"], maximize: ["最大化", "Maximize"],
  restore: ["还原", "Restore"], close: ["关闭", "Close"],
};

/** Shared caption for Fei's two undecorated windows. Buttons never start a drag. */
export function mountWindowBar(options: WindowBarOptions) {
  const native = "__TAURI_INTERNALS__" in window ? getCurrentWindow() : null;
  const host = document.getElementById("windowBar")!;
  const adjustable = options.kind === "settings";
  let chinese = options.zh;
  let maximized = false;
  let closing = false;
  host.dataset.kind = options.kind;
  host.innerHTML = `<div class="win-drag">
    <svg class="win-leaf" viewBox="0 0 30 30" aria-hidden="true">
      <path fill="#19505b" d="M5 21C1 10 12 1 27 3 25 18 17 23 5 21Z"/>
      <path fill="#09978a" d="M6 20C5 11 12 4 27 3 21 8 14 15 6 20Z"/>
      <path d="M4 23 21 8M13 15l.1-4M10 18l6-1" fill="none" stroke="#fff9ed" stroke-width="1.4" stroke-linecap="round"/>
      <path fill="#e97d39" d="M10 23c4-2 8-2 11 1-4 4-8 3-11-1Z"/>
    </svg>
    <span class="win-name"></span>
  </div><div class="win-controls"></div>`;
  const drag = host.querySelector<HTMLElement>(".win-drag")!;
  const controls = host.querySelector<HTMLElement>(".win-controls")!;
  function draw(button: HTMLButtonElement, mark: Mark) {
    const label = labels[mark][chinese ? 0 : 1];
    button.title = label;
    button.setAttribute("aria-label", label);
    button.innerHTML = `<svg aria-hidden="true" viewBox="0 0 16 16">${marks[mark]}</svg>`;
  }
  function control(mark: Mark, fn: () => void | Promise<void>) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "win-" + mark;
    button.addEventListener("click", () => { void Promise.resolve().then(fn).catch(console.warn); });
    controls.append(button);
    return button;
  }
  async function close() {
    if (closing) return;
    closing = true;
    try {
      if (options.onClose) await options.onClose();
      else if (native) await native.close();
      else window.close();
    } finally { closing = false; }
  }
  async function refreshMaximized() {
    if (!native || !maximize) return;
    const value = await native.isMaximized();
    if (value !== maximized) {
      maximized = value;
      draw(maximize, value ? "restore" : "maximize");
    }
  }
  const toggle = async () => {
    if (native && adjustable) {
      await native.toggleMaximize();
      await refreshMaximized();
    }
  };
  const minimize = adjustable ? control("minimize", async () => { await native?.minimize(); }) : null;
  const maximize = adjustable ? control("maximize", toggle) : null;
  const dismiss = control("close", close);
  const update = (zh: boolean, title: string) => {
    chinese = zh;
    document.title = title;
    host.querySelector(".win-name")!.textContent = title;
    if (minimize) draw(minimize, "minimize");
    if (maximize) draw(maximize, maximized ? "restore" : "maximize");
    draw(dismiss, "close");
  };
  update(chinese, options.title);
  drag.addEventListener("mousedown", event => {
    if (!native || event.button !== 0) return;
    event.preventDefault();
    if (event.detail === 2 && adjustable) void toggle().catch(console.warn);
    else void native.startDragging().catch(console.warn);
  });
  if (native && adjustable) {
    void refreshMaximized().catch(console.warn);
    void native.onResized(() => { void refreshMaximized().catch(console.warn); }).catch(console.warn);
  }
  window.addEventListener("keydown", event => {
    if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || event.repeat) return;
    if (event.target instanceof HTMLSelectElement) return;
    event.preventDefault();
    void close().catch(console.warn);
  });
  return { update, close };
}
