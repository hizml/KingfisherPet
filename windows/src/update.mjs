// Keep download and close in the same event loop. Tauri exposes no abort for
// download(), so invalidate the attempt immediately, then release its signed
// bytes when it settles. Never hand a cancelled download to the installer.
export function updateSession({ check, progress, installing, relaunch, retryMs = 3000 }) {
  let phase = "idle";
  let timer, resume;
  const wait = () => new Promise(resolve => {
    resume = resolve;
    timer = setTimeout(resolve, retryMs);
  });
  function cancel() {
    if (phase === "installing") return false;
    phase = "cancelled";
    clearTimeout(timer);
    resume?.();
    return true;
  }
  async function run(version) {
    if (phase !== "idle") return phase;
    phase = "download";
    for (let i = 0; i < 2; i++) {
      if (i) await wait();
      if (phase === "cancelled") return phase;
      let update, live = true;
      try {
        update = await check({ timeout: 15000 });
        if (phase === "cancelled") return phase;
        if (!update || (version && update.version !== version)) throw new Error("Release changed");
        let received = 0, total = 0;
        progress({ pct: -1 });
        await update.download(ev => {
          if (!live || phase !== "download") return;
          if (ev.event === "Started") total = ev.data.contentLength || 0;
          if (ev.event === "Progress") {
            received += ev.data.chunkLength;
            progress(total ? { pct: Math.min(99, Math.round(received / total * 100)) }
              : { pct: -1, mb: received });
          }
        }, { timeout: 180000 });
        if (phase === "cancelled") return phase;
        // No await between this final guard, locking the controls, and install.
        phase = "installing";
        installing();
        await update.install();
        await relaunch();
        return "installed";
      } catch {
        if (phase === "cancelled") return phase;
        // Retrying an installer could launch two copies.
        if (phase === "installing" || i) {
          phase = "failed";
          return phase;
        }
      } finally {
        live = false;
        if (update) await update.close().catch(() => {});
      }
      if (phase === "cancelled") return phase;
    }
  }
  return { run, cancel };
}
