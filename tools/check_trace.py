#!/usr/bin/env python3
"""KF_TRACE 追踪对账:一段日志里,脑与壳对"鸟在哪"必须始终一致。

执行器开 KF_TRACE=1 后,脑进出的每条事件 / 命令都记一行。这里按行回放,查三件事:

1. 连续:每条 move 的起点 = 上一个已知位置(上一条的终点 / 瞬移目标 / 拖拽松手的位置)。
   对不上 = 脑以为鸟在这、窗口实际在那——坐标换算或时序出错的典型症状。
2. 在屏内:每条 move / teleport 的落点都在鸟的活动范围内(横向不出工作区,
   纵向从屏顶到 Dock 顶)。两类故意出屏的除外:死掉掉出屏幕(隐藏)、串门飞出屏幕。
3. 没有命令循环。

用法:check_trace.py <日志> <起始行号>      只查起始行到下一个 TEST-START 之前
     check_trace.py <日志> <起始行号> all   查到文件末尾(不带场景的自然运行)
退出码 0 = 通过;非 0 = 有问题,逐条打印。
"""
import re
import sys

SIZE = 160          # 鸟窗边长(逻辑点)
FEET_FROM_TOP = 134  # 脚到鸟窗顶边的距离:鸟窗顶边的最低位置 = Dock 顶 - 这个值
TOL = 1.01          # 追踪里的坐标取了整,留 1 的误差

R_TIME = r"(\d+\.\d+) "
R_SCREEN = re.compile(r"screen (\d+)×(\d+) visible \((-?\d+),(-?\d+),(\d+),(\d+)\)")
R_MOVE = re.compile(r"cmd move (fly|line) \((-?\d+),(-?\d+)\)→\((-?\d+),(-?\d+)\) (\d+)ms")
R_TELEPORT = re.compile(r"cmd teleport \((-?\d+),(-?\d+)\)")
R_ANIM = re.compile(r"cmd anim (\w+)")
R_CUE = re.compile(r"cmd cue (\w+)")
R_DRAG_END = re.compile(r"ev dragEnd \((-?\d+),(-?\d+)\)")
R_LOOP = re.compile(r"brain: 命令循环不止")


def check(lines):
    """返回问题列表(空 = 通过)与统计"""
    problems = []
    stats = {"move": 0, "teleport": 0, "max_speed": 0.0}
    screen = None          # (visible.x, visible.y, visible.w, visible.h)
    pos = None             # 上一个已知位置(本地坐标)
    last_anim = None
    away = False           # 串门离家途中:飞出屏幕是故意的
    for raw in lines:
        m = R_SCREEN.search(raw)
        if m:
            screen = tuple(int(v) for v in m.groups()[2:])
            continue
        if R_LOOP.search(raw):
            problems.append(("命令循环", raw.strip()))
        m = R_ANIM.search(raw)
        if m:
            last_anim = m.group(1)
        m = R_CUE.search(raw)
        if m and m.group(1) in ("hidden", "returnHome"):
            away = False
        if m and m.group(1) == "away":
            away = True
        if "ev lanDepart" in raw:
            away = True
        m = R_DRAG_END.search(raw)
        if m:
            pos = (int(m.group(1)), int(m.group(2)))
            continue
        m = R_MOVE.search(raw)
        if m:
            frm = (int(m.group(2)), int(m.group(3)))
            to = (int(m.group(4)), int(m.group(5)))
            stats["move"] += 1
            dur = max(1, int(m.group(6)))
            dist = ((to[0] - frm[0]) ** 2 + (to[1] - frm[1]) ** 2) ** 0.5
            stats["max_speed"] = max(stats["max_speed"], dist / dur * 1000)
            if pos is not None and (abs(frm[0] - pos[0]) > TOL or abs(frm[1] - pos[1]) > TOL):
                problems.append(("起点对不上", f"{raw.strip()}  上一个已知位置 {pos}"))
            # 掉出屏幕(隐藏)与飞出屏幕(串门)是故意的
            falling = last_anim == "dead" and m.group(1) == "line"
            if not falling and not away and not in_bounds(to, screen):
                problems.append(("落点出屏", f"{raw.strip()}  活动范围 {bounds_text(screen)}"))
            pos = to
            continue
        m = R_TELEPORT.search(raw)
        if m:
            to = (int(m.group(1)), int(m.group(2)))
            stats["teleport"] += 1
            if not away and not in_bounds(to, screen):
                problems.append(("瞬移出屏", f"{raw.strip()}  活动范围 {bounds_text(screen)}"))
            pos = to
    return problems, stats


def in_bounds(p, screen):
    if screen is None:
        return True   # 没有屏幕信息(老日志):不判
    vx, vy, vw, vh = screen
    return (vx - TOL <= p[0] <= vx + vw - SIZE + TOL
            and -TOL <= p[1] <= vy + vh - FEET_FROM_TOP + TOL)


def bounds_text(screen):
    if screen is None:
        return "未知"
    vx, vy, vw, vh = screen
    return f"x∈[{vx},{vx + vw - SIZE}] y∈[0,{vy + vh - FEET_FROM_TOP}]"


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        return 2
    path, start = sys.argv[1], int(sys.argv[2])
    with open(path, encoding="utf-8", errors="replace") as f:
        all_lines = f.read().split("\n")
    seg = all_lines[start:]  # 起始行(1 基)之后的内容
    if len(sys.argv) < 4 or sys.argv[3] != "all":
        for i, ln in enumerate(seg):
            if i > 0 and "TEST-START" in ln:
                seg = seg[:i]
                break
    if not any("ev launch" in ln for ln in seg):
        print("  ⚠️ 这段日志没有追踪行(不是开 KF_TRACE 跑的),跳过对账")
        return 0
    problems, stats = check(seg)
    print(f"  追踪对账:move {stats['move']} teleport {stats['teleport']} "
          f"峰值速度 {stats['max_speed']:.0f} 点/秒")
    for kind, detail in problems:
        print(f"  ❌ {kind}:{detail}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
