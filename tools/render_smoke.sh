#!/usr/bin/env bash
# Render the isolated production bundle. The loopback server injects mock IPC for
# the renderer, effects and tray. Settings and update run in local preview mode.
# Usage after a frontend build: bash tools/render_smoke.sh
set -uo pipefail
if [ "${CODEX_SANDBOX:-}" = seatbelt ]; then
  echo '当前 macOS 沙盒无法启动 Chrome，渲染测试未执行。请在获准的独立测试环境中运行。' >&2
  exit 77
fi
cd "$(dirname "$0")/.."

DIST="${KF_SMOKE_DIST:-windows/dist}"
[ -f "$DIST/update.html" ] || { echo "::error::缺 $DIST/update.html,先 npm run build"; exit 1; }

CHROME="${CHROME_BIN:-}"
if [ -z "$CHROME" ]; then
  for p in "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
           "/c/Program Files/Google/Chrome/Application/chrome.exe" \
           "/c/Program Files (x86)/Google/Chrome/Application/chrome.exe" \
           "/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe" \
           "google-chrome" "chromium"; do
    if command -v "$p" >/dev/null 2>&1 || [ -f "$p" ]; then CHROME="$p"; break; fi
  done
fi
[ -n "$CHROME" ] || { echo "::error::未找到 Chrome/Edge(可 export CHROME_BIN 指定),渲染冒烟无法执行"; exit 1; }
echo "chrome: $CHROME"

PROFILE="$(mktemp -d "${TMPDIR:-/tmp}/kf-smoke.XXXXXXXX")" || exit 1
PROFILE="$(cd "$PROFILE" && pwd -P)" || exit 1
PORT="${KF_SMOKE_PORT:-0}"
ROOT="$(pwd)"
DIST="$(cd "$DIST" && pwd -P)" || exit 1
PY=python3; command -v python3 >/dev/null 2>&1 || PY=python
"$PY" "$ROOT/tools/render_smoke.py" serve "$PORT" "$DIST" "$PROFILE/port" &
SRV=$!
trap 'kill "$SRV" 2>/dev/null || true; wait "$SRV" 2>/dev/null || true; [[ "$PROFILE" == */kf-smoke.* ]] && rm -rf -- "$PROFILE"' EXIT
for _ in {1..80}; do
  if [ -s "$PROFILE/port" ]; then break; fi
  kill -0 "$SRV" 2>/dev/null || break
  sleep 0.1
done
[ -s "$PROFILE/port" ] && kill -0 "$SRV" 2>/dev/null || { echo "::error::独立测试服务器未启动"; exit 1; }
PORT="$(cat "$PROFILE/port")"
[[ "$PORT" =~ ^[0-9]+$ ]] || exit 1
BASE="http://127.0.0.1:$PORT"
OPTIONS=("--user-data-dir=$PROFILE/browser" --headless --disable-gpu --mute-audio
         --disable-background-networking --disable-sync --no-first-run --no-default-browser-check
         "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1")
fail=0
kcheck() {
  local path="$1" page="${1%%.*}" dom r
  echo "Test $path"
  if ! dom=$("$CHROME" "${OPTIONS[@]}" --force-device-scale-factor=1 --virtual-time-budget=10000 --dump-dom "$BASE/$path" 2>"$PROFILE/chrome.log"); then
    echo "::error::浏览器未完成 $path"
    tail -n 3 "$PROFILE/chrome.log"
    fail=1
    return
  fi
  r=$(grep -o '<pre id="kf-report"[^>]*>[^<]*' <<< "$dom" | sed 's/^[^>]*>//')
  [ -n "$r" ] || { echo "::error::渲染冒烟:$path 页面没交报告"; fail=1; return; }
  "$PY" "$ROOT/tools/render_smoke.py" check "$page" <<< "$r" || fail=1
}
for state in found latest error guide about checking install failed; do
  kcheck "update.html?t=$state&cur=1.0.0&latest=9.9.9&lang=zh"
done
for lang in zh en; do
  kcheck "update.html?t=install&auto=1&cur=1.0.0&latest=9.9.9&lang=$lang"
done
for tab in daily weather neighbors; do kcheck "settings.html#$tab"; done
for view in panel index poop crack; do kcheck "$view.html"; done
if [ -n "${KF_SNAPSHOTS:-}" ]; then
  mkdir -p "$KF_SNAPSHOTS" || exit 1
  KF_SNAPSHOTS="$(cd "$KF_SNAPSHOTS" && pwd)"
  capture() {
    "$CHROME" "${OPTIONS[@]}" --hide-scrollbars --force-device-scale-factor=2 \
       --lang="${KF_SNAPSHOT_LANG:-zh-CN}" --virtual-time-budget=3000 --window-size="$2" \
       --screenshot="$KF_SNAPSHOTS/$1.png" "$BASE/$3" >/dev/null 2>&1 || fail=1
    [ -s "$KF_SNAPSHOTS/$1.png" ] || { echo "::error::截图失败 $1"; fail=1; }
  }
  VERSION=$("$PY" -c 'import json; print(json.load(open("windows/package.json"))["version"])') || exit 1
  for tab in daily weather neighbors; do capture "$tab" 520,596 "settings.html#$tab"; done
  for view in about guide latest error checking; do capture "$view" 480,404 "update.html?t=$view&cur=$VERSION"; done
fi
[ $fail -eq 0 ] && echo "渲染冒烟通过（9 种弹窗状态、中英文取消更新、3 个设置页、托盘、主窗及特效舞台）"
exit $fail
