#!/usr/bin/env bash
# Mac 自动化回归:KF_TEST 场景 + 日志断言 + 快照正立像素校验。
# 用法:./tools/run_tests.sh [场景...]  (默认全部 7 个)
# 每个场景都开 KF_TRACE:执行器把脑进出的每条事件 / 命令记进日志,跑完由 tools/check_trace.py 对账
# (每段移动接着上一个位置、落点都在屏内、没有命令循环)——场景只断言状态字符串,坐标换算和时序靠对账兜。
# 退出码 0=全过;非 0=有失败(CI/发版前跑)。
set -uo pipefail
cd "$(dirname "$0")/.."

BIN=".build/release/KingfisherPet"
APP_BIN="build/KingfisherPet.app/Contents/MacOS/KingfisherPet"
LOG="/tmp/kf_debug.log"
SNAP="/tmp/kf_snapshot.png"
PY=".venv/bin/python3"
TIMEOUT=40

# 断言 helper:在 [start行,end行) 日志段内 grep
seg_grep() { # $1=start_marker $2=end_marker $3=pattern
  awk -v s="$1" -v e="$2" '$0~s{f=1;next} $0~e{f=0} f' "$LOG" | grep -c "$3" || true
}

run_one() {
  local name="$1"
  local start_line="TEST-START $name"
  local before; before=$(wc -l < "$LOG" 2>/dev/null || echo 0); before=${before:-0}
  echo "── 场景 $name"
  KF_TRACE=1 KF_TEST="$name" "$BIN" >/dev/null 2>&1 &
  local pid=$!
  local result=""
  for i in $(seq 1 $TIMEOUT); do
    sleep 1
    result=$(tail -n +"$((before+1))" "$LOG" 2>/dev/null | grep -E "TEST $name (PASS|FAIL)" | tail -1 || true)
    [ -n "$result" ] && break
    kill -0 $pid 2>/dev/null || { sleep 1; result=$(tail -n +"$((before+1))" "$LOG" 2>/dev/null | grep -E "TEST $name (PASS|FAIL)" | tail -1 || true); break; }
  done
  kill $pid 2>/dev/null; wait $pid 2>/dev/null
  if [ -z "$result" ]; then echo "  ❌ TIMEOUT(无 TEST 结果行)"; return 1; fi
  echo "  $result"
  local rc=0
  echo "$result" | grep -q " FAIL " && rc=1   # 结果行本身 FAIL 也计入
  case "$name" in
    sleepwake)
      # 唤醒段(didWake 后)不应有屎重落——只统计【本次运行】日志段
      # (全文件扫描会把上次真实唤醒后的正常白天屎重落计入,误报)
      local refalls=$(tail -n +"$((before+1))" "$LOG" | awk '/didWake effects=/{f=1} /TEST sleepwake/{f=0} f' | grep -c "POOP refall" || true)
      if [ "$refalls" -gt 0 ]; then echo "  ❌ 唤醒后屎重落 x$refalls(屎雨回归!)"; rc=1
      else echo "  ✅ 唤醒后 0 重落"; fi
      # 入睡段必须有 suspend(定时器全停)
      local susp=$(seg_grep "TEST-START sleepwake" "didWake effects=" "PetView suspend")
      [ "$susp" -ge 1 ] && echo "  ✅ 睡眠 suspend" || { echo "  ❌ 睡眠未 suspend"; rc=1; }
      ;;
    themecycle)
      # 每主题帧数都 ≥30(缺资源回归);只看本次运行段(评审 B7:全量日志会把历史低帧行混进来误报)
      local bad=$(tail -n +"$((before+1))" "$LOG" | grep "TEST theme=" | awk -F'frames=' '$2+0<30' | wc -l | tr -d ' ')
      [ "$bad" -eq 0 ] && echo "  ✅ 6 主题帧数齐全" || { echo "  ❌ $bad 个主题帧数不足"; rc=1; }
      ;;
  esac

  # 追踪对账(脑与壳对"鸟在哪"始终一致、落点在屏内)
  if [ -x "$PY" ]; then
    "$PY" tools/check_trace.py "$LOG" "$before" all || rc=1
  fi

  # 快照正立校验(鸟头窄在上;倒立则上宽下窄)——针对之前的倒鸟回归
  if [ -f "$SNAP" ] && [ -x "$PY" ]; then
    local orient=$("$PY" - "$SNAP" <<'EOF'
import sys, numpy as np
from PIL import Image
try:
    im = np.array(Image.open(sys.argv[1]).convert('RGBA'))[...,3]
    rows = (im > 16).sum(axis=1); ys = np.where(rows > 0)[0]
    if len(ys) < 10: print("EMPTY"); raise SystemExit
    band = rows[ys[0]:ys[-1]+1]; n = len(band)//3
    top, mid = band[:n].mean(), band[n:2*n].mean()
    print("UPRIGHT" if top < mid * 0.9 else "FLIPPED")
except Exception as e:
    print("ERR", e)
EOF
)
    case "$orient" in
      UPRIGHT) echo "  ✅ 快照正立" ;;
      FLIPPED) echo "  ❌ 快照倒立(倒鸟回归!)"; rc=1 ;;
      EMPTY)   echo "  ⚠️ 快照为空(状态无内容,人工看)" ;;
      *)       echo "  ⚠️ 快照校验异常: $orient" ;;
    esac
  fi
  return $rc
}

# 判编译自身退出码(之前 grep "^error":非该格式的失败——段错误/非标准输出——会漏过,
# 拿旧二进制继续测还全绿)
# kf-core(Rust 核心)先编出静态库,SwiftPM 才链接得上
if ! bash tools/core.sh; then echo "❌ kf-core 编译失败,中止"; exit 1; fi

if ! swift build -c release --product KingfisherPet > /tmp/kf_test_build.log 2>&1; then
  echo "编译失败:"; grep -E "error" /tmp/kf_test_build.log | head -20
  exit 1
fi
# 打包(不启动):场景需要 bundle 资源(裸二进制帧数=0,快照会空)
# 评审 B6:退出码必查——打包失败拿旧 .app 继续测会全绿假象(与「旧二进制全绿」同构)
if ! KF_NO_LAUNCH=1 ./build.sh >/dev/null 2>&1; then
  echo "❌ build.sh 打包失败(拿旧包测会出假绿,中止)"
  exit 1
fi
BIN="$APP_BIN"

# 注意必须 "${SCENARIOS[@]}":此前的 `for s in $SCENARIOS` 只展开数组首元素——
# 显式传多个场景名时只跑第一个(不带参数时靠字符串拆分碰巧跑全),2026-12-23 实跑时暴露
SCENARIOS=("${@:-smoke sleepwake themecycle vis_toggle weather_acts growth_acts growth_hatch}")
FAILED=0
for s in ${SCENARIOS[*]}; do
  run_one "$s" || FAILED=1
done
echo "════════"
[ $FAILED -eq 0 ] && echo "✅ 全部通过" || echo "❌ 有失败"
exit $FAILED
