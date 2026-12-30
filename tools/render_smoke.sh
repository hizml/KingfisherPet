#!/usr/bin/env bash
# html 渲染冒烟(v1.7.27 测试补全批):headless 真渲染 dist 页面断言按钮/控件存在。
# 背景:v1.7.4~24 关于窗无按钮潜伏 8 版——`new URL(x, BASE_URL)` 运行时抛错静默杀脚本,
# build/grep 全绿但页面半死。grep/build 只证"代码在",本脚本证"页面活"。
# 两段:
#   1) update / settings:不在 Tauri 里也要能画出来,直接数按钮 / 控件;
#   2) 主窗渲染器 / 两个舞台页(抽脑后它们一上来就 invoke / listen,离开 Tauri 一步走不了):服务器往页面里
#      注入一个假的 __TAURI_INTERNALS__,按页面把 Rust 会发来的事件演一遍,看画没画出来、抛没抛错
#      (tools/render_smoke.py serve / check + tools/render_smoke_stub.js)。
# 跨平台 Chrome 探测(mac/linux/Windows git-bash);CI(lint.yml)与本地通用。
# 用法:bash tools/render_smoke.sh   (须先 npm run build 出 windows/dist)
set -uo pipefail
cd "$(dirname "$0")/.."

DIST="windows/dist"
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

PORT=8137
ROOT="$(pwd)"
PY=python3; command -v python3 >/dev/null 2>&1 || PY=python   # Windows runner 只有 python
"$PY" "$ROOT/tools/render_smoke.py" serve $PORT "$ROOT/$DIST" >/dev/null 2>&1 &
SRV=$!
sleep 2
trap 'kill $SRV 2>/dev/null' EXIT
cd "$DIST"

dump() { "$CHROME" --headless --disable-gpu --virtual-time-budget=4000 --dump-dom "http://127.0.0.1:$PORT/$1" 2>/dev/null; }
nbtn() { dump "$1" | grep -o '<button' | wc -l | tr -d ' '; }

fail=0
chk() { # $1=描述 $2=实际 $3=期望
  if [ "$2" != "$3" ]; then echo "::error::渲染冒烟:$1 按钮 $2 个,期望 $3"; fail=1; else echo "OK $1($2)"; fi
}

# update.html 六状态:按钮数(v1.7.25 实测口径;checking=瞬态无按钮但标题必须渲染)
chk "update found"  "$(nbtn 'update.html?t=found&cur=1.0.0&latest=9.9.9')" 2
chk "update latest" "$(nbtn 'update.html?t=latest&cur=1.0.0')" 1
chk "update error"  "$(nbtn 'update.html?t=error')" 2
chk "update guide"  "$(nbtn 'update.html?t=guide')" 2
chk "update about"  "$(nbtn 'update.html?t=about&cur=1.0.0')" 3
dump 'update.html?t=checking' | grep -q 'id="t">[^<]' || { echo "::error::渲染冒烟:checking 状态未渲染(脚本死了?)"; fail=1; }
dump 'update.html?t=about&cur=1.7.27' | grep -q '1\.7\.27' || { echo "::error::渲染冒烟:关于窗无版本行(老板令:关于类 UI 必带版本号)"; fail=1; }

# 更新流(v1.7.27 自动更新):手动 install=2 按钮;auto=0 按钮+文案+进度条必须显示——
# auto 页脚本崩=自动更新静默失效(用户永远停在旧版),关于窗按钮潜伏 8 版的同款死法,必须机器拦
chk "update install(手动)" "$(nbtn 'update.html?t=install&latest=9.9.9&cur=1.0.0')" 2
chk "update install auto(自动)" "$(nbtn 'update.html?t=install&auto=1&latest=9.9.9&cur=1.0.0')" 0
dump 'update.html?t=install&auto=1&latest=9.9.9&cur=1.0.0' | grep -q '正在自动更新\|updating automatically' \
  || { echo "::error::渲染冒烟:自动更新窗文案未渲染(脚本死了?)"; fail=1; }
dump 'update.html?t=install&auto=1&latest=9.9.9&cur=1.0.0' | grep -q 'display: block' \
  || { echo "::error::渲染冒烟:自动更新窗进度条未显示"; fail=1; }

# 带 Tauri 桩的三页:页面自己把逐项结论写进 <pre id="kf-report">(JSON),交给 render_smoke.py check 判
kdump() { "$CHROME" --headless --disable-gpu --virtual-time-budget=8000 --dump-dom "http://127.0.0.1:$PORT/$1" 2>/dev/null; }
kcheck() { # $1=页面名 $2=路径
  r=$(kdump "$2" | grep -o '<pre id="kf-report"[^>]*>[^<]*' | sed 's/^[^>]*>//')
  [ -n "$r" ] || { echo "::error::渲染冒烟:$1 页面没交报告(脚本在初始化就死了?)"; fail=1; return; }
  "$PY" "$ROOT/tools/render_smoke.py" check "$1" <<< "$r" || fail=1
}
kcheck index index.html
kcheck poop poop.html
kcheck crack crack.html

# settings.html 关键控件存在(TDZ/脚本死=全失踪)
sdom=$(dump 'settings.html')
for id in lanOn lanDuet wxKeyTest themes langs; do
  echo "$sdom" | grep -q "id=\"$id\"" || { echo "::error::渲染冒烟:settings.html 缺 #$id"; fail=1; }
done
[ $fail -eq 0 ] && echo "渲染冒烟全过(update 六状态+更新流手动/自动 + settings 五控件 + 带桩三页:主窗渲染器 / 特效舞台 / 裂纹舞台)"
exit $fail
