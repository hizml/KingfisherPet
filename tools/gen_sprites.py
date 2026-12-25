#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
翠鸟(翡)桌面宠物 sprite 生成器 · 多主题版

几何绘制路径(draw_kingfisher / draw_egg)对所有主题一致,只换调色板;
再叠加每个主题的"后处理器"(对 flat 成品帧做风格转换)。

输出到 ../Resources/Sprites/<theme>/{*.png, sprites.json, hit.bin},
以及 ../Resources/peep_*.wav(多种叫声,不随主题变)。

hit.bin 是点击穿透用的命中掩码:只有 Windows 用(它的壳在 Rust 里,不解码 PNG);
Mac 的 PetView 在运行时读帧的 alpha,不需要它。加了帧记得重跑(或 `gen_sprites.py --hit-only`)。
Windows 侧不镜像这个文件:src-tauri 在编译期用 include_bytes! 把六个主题的掩码嵌进二进制
(前端资源在生产包里是嵌进程序的,运行时磁盘上没有它可读)。

主题清单见 THEMES:flat / clay / pixel / neon / ink / watercolor。
"""
import math, os, json, wave, struct, random
from PIL import Image, ImageDraw, ImageFont, ImageFilter, ImageOps

RES = os.path.normpath(os.path.join(os.path.dirname(__file__), "..", "Resources"))
OUT_BASE = os.path.join(RES, "Sprites")
SS = 4            # 几何超采样倍数
SIZE = 256        # 输出尺寸

# ---- 基础调色板(flat 主题直接用)----
# 键名即绘制函数里 C("name") 取的色名;色值是 RGBA。
BASE_PALETTE = {
    "TEAL":     (22, 166, 179, 255),
    "TEAL_D":   (15, 120, 132, 255),
    "ORANGE":   (240, 145, 59, 255),
    "ORANGE_D": (214, 110, 36, 255),
    "WHITE":    (253, 246, 230, 255),
    "BEAK":     (26, 26, 26, 255),
    "BEAK_D":   (40, 40, 40, 255),   # 下喙
    "BEAK_HI":  (70, 70, 70, 255),   # 喙基高光
    "EYE":      (24, 28, 32, 255),
    "LEG":      (224, 96, 48, 255),
    "BLUSH":    (244, 122, 142, 180),
    "HEART":    (235, 84, 110, 255),
    "ZCOLOR":   (150, 196, 206, 255),
    "FISH_BODY":(202, 214, 222, 255),
    "FISH_DARK":(150, 168, 180, 255),
    "EGG_SHELL":(252, 244, 224, 255),
    "EGG_SPCK": (196, 158, 96, 255),
    "BELLY":    (255, 196, 120, 255),
    "MOUTH":    (230, 120, 70, 255),
    "TONGUE":   (235, 110, 130, 255),
    "SWEAT":    (120, 200, 230, 255),
    "WORM":     (108, 172, 74, 255),    # 觅食毛毛虫(绿;老板实测粉色像舌头)
    "WORM_D":   (74, 134, 48, 255),
    "BRANCH":   (104, 70, 40, 255),
    "BRANCH_L": (140, 98, 56, 255),
    "BRANCH_D": (90, 60, 34, 255),
    "LEAF":     (88, 168, 78, 255),
    "LEAF_D":   (60, 128, 56, 255),
}

# ---- 主题调色板(只列要覆盖的键;未列出的沿用 BASE_PALETTE)----
THEME_PALETTES = {
    "flat": {},   # 完全用基础
    "clay": {},   # 几何色不变,靠后处理加软 3D
    "pixel": {},  # 靠后处理量化
    "neon": {
        "TEAL":     (0, 229, 255, 255),
        "TEAL_D":   (0, 170, 200, 255),
        # synthwave 双色:青身 + 品红腹/冠(经典霓虹青+品红,不再单青)
        "ORANGE":   (255, 50, 160, 255),
        "ORANGE_D": (210, 30, 130, 255),
        "WHITE":    (210, 245, 255, 255),
        "BEAK":     (40, 40, 60, 255),
        "BEAK_D":   (20, 20, 36, 255),
        "BEAK_HI":  (90, 90, 120, 255),
        "EYE":      (10, 10, 20, 255),
        "LEG":      (255, 90, 120, 255),
        "HEART":    (255, 60, 160, 255),
        "ZCOLOR":   (0, 229, 255, 255),
        "BELLY":    (255, 90, 180, 255),    # 品红腹
        # 道具/蛋/嘴腔补齐(评审 R6:此前 13 键 flat 残留,米色蛋/棕枝/灰鱼破坏双色设计)
        "EGG_SHELL":(16, 16, 34, 255),      # 深蓝底
        "EGG_SPCK": (0, 229, 255, 255),     # 青斑点/裂纹纹
        "FISH_BODY":(0, 229, 255, 255),     # 青 鱼
        "FISH_DARK":(255, 50, 160, 255),    # 品红 鳍/眼
        "BRANCH":   (24, 28, 44, 255),      # 暗青枝
        "BRANCH_L": (40, 46, 70, 255),
        "BRANCH_D": (14, 16, 28, 255),
        "LEAF":     (0, 200, 220, 255),     # 青 叶
        "LEAF_D":   (0, 150, 170, 255),
        "MOUTH":    (255, 50, 160, 255),    # 品红口腔(随主色)
        "TONGUE":   (255, 120, 190, 255),
        "SWEAT":    (0, 229, 255, 255),     # 青 汗滴
        "BLUSH":    (255, 90, 180, 255),    # 品红腮红
        "WORM":     (64, 224, 96, 255),    # 霓虹绿虫
        "WORM_D":   (36, 160, 70, 255),
    },
    "ink": {
        "TEAL":     (170, 162, 154, 255),   # 中亮→post_ink 渐变成淡墨,不再纯黑
        "TEAL_D":   (115, 108, 100, 255),   # 略暗→中墨(翼/背深部)
        # 纯墨系:去掉朱砂橙红,改墨褐/淡墨(水墨讲究墨分五色,黑白灰为主)
        "ORANGE":   (92, 82, 75, 255),
        "ORANGE_D": (60, 53, 48, 255),
        "WHITE":    (240, 240, 235, 255),
        "BEAK":     (0, 0, 0, 255),
        "BEAK_D":   (0, 0, 0, 255),
        "BEAK_HI":  (80, 80, 80, 255),
        "EYE":      (0, 0, 0, 255),
        "LEG":      (0, 0, 0, 255),
        "HEART":    (130, 55, 48, 255),   # 心眼:淡墨红(不刺眼)
        "ZCOLOR":   (60, 60, 60, 255),
        "FISH_BODY":(60, 60, 60, 255),
        "FISH_DARK":(20, 20, 20, 255),
        "EGG_SHELL":(235, 230, 220, 255),
        "EGG_SPCK": (40, 40, 40, 255),
        "BELLY":    (185, 180, 175, 255), # 淡墨腹
        # 树枝/叶子墨化(覆盖 BASE 的棕绿)
        "BRANCH":   (70, 62, 56, 255),
        "BRANCH_L": (95, 85, 78, 255),
        "BRANCH_D": (48, 42, 38, 255),
        "LEAF":     (78, 88, 80, 255),
        "LEAF_D":   (54, 64, 56, 255),
        # 嘴腔/腮红墨化(评审 R7:此前 flat 橙红残留,水墨帧嘴腔高饱和橙红违背设计)
        "MOUTH":    (58, 52, 48, 255),
        "TONGUE":   (92, 70, 64, 255),
        "SWEAT":    (120, 120, 120, 255),
        "BLUSH":    (150, 120, 112, 255),   # 淡墨腮
        "WORM":     (92, 78, 72, 255),      # 墨虫
        "WORM_D":   (60, 50, 46, 255),
    },
    "watercolor": {
        "TEAL":     (60, 150, 165, 235),
        "TEAL_D":   (40, 110, 125, 225),
        "ORANGE":   (235, 140, 70, 235),
        "ORANGE_D": (205, 105, 50, 225),
        "WHITE":    (252, 248, 238, 230),
        "BEAK":     (50, 45, 50, 235),
        "EYE":      (40, 40, 45, 235),
        "LEG":      (210, 100, 70, 230),
        "HEART":    (225, 100, 120, 230),
        "ZCOLOR":   (120, 170, 180, 230),
        # 道具/蛋/嘴腔补齐(评审 R6 同款问题:漏键 flat 残留;水彩系低饱和柔和)
        "EGG_SHELL":(248, 242, 228, 235),
        "EGG_SPCK": (150, 130, 105, 235),
        "FISH_BODY":(110, 160, 170, 235),
        "FISH_DARK":(70, 105, 115, 235),
        "BRANCH":   (150, 120, 95, 235),
        "BRANCH_L": (175, 145, 115, 235),
        "BRANCH_D": (115, 90, 70, 235),
        "LEAF":     (130, 165, 125, 235),
        "LEAF_D":   (95, 130, 95, 235),
        "MOUTH":    (215, 130, 100, 235),
        "TONGUE":   (230, 150, 130, 235),
        "SWEAT":    (150, 190, 200, 230),
        "BLUSH":    (235, 160, 140, 220),
        "WORM":     (215, 130, 140, 235),   # 水彩虫
        "WORM_D":   (180, 95, 110, 235),
    },
}

def palette_for(theme):
    p = dict(BASE_PALETTE)
    p.update(THEME_PALETTES.get(theme, {}))
    return p


def visitor_palette(pal):
    """访客鸟调色板:从【主题解析后的调色板】派生(继承 ink/水彩等风格覆盖),
    彩色主题把主色相旋转(青→紫、橙→玫瑰)读作"另一只鸟";低饱和主题(水墨灰)
    旋转后仍是灰 → 访客=另一只同风格灰鸟,靠"出现"本身区分,不破坏主题语言。"""
    import colorsys
    def shift(rgba, deg):
        r, g, b, a = rgba[0]/255, rgba[1]/255, rgba[2]/255, rgba[3]
        h, s, v = colorsys.rgb_to_hsv(r, g, b)
        r2, g2, b2 = colorsys.hsv_to_rgb((h + deg/360.0) % 1.0, s, v)
        return (int(r2*255), int(g2*255), int(b2*255), a)
    def sat(rgba):
        r, g, b = rgba[0]/255, rgba[1]/255, rgba[2]/255
        _, s, _ = colorsys.rgb_to_hsv(r, g, b)
        return s
    v = dict(pal)
    if sat(pal["TEAL"]) > 0.18:   # 彩色主题才旋转;水墨/近灰不动
        v["TEAL"] = shift(pal["TEAL"], 130)
        v["TEAL_D"] = shift(pal["TEAL_D"], 130)
        v["ORANGE"] = shift(pal["ORANGE"], -40)
        v["ORANGE_D"] = shift(pal["ORANGE_D"], -40)
        v["BELLY"] = shift(pal["BELLY"], -40)
    return v


# ---- 系统字体(用于 zzz 等文字),带缓存 ----
_FONT_PATHS = ["/System/Library/Fonts/Helvetica.ttc",
               "/System/Library/Fonts/Supplemental/Arial.ttf"]
_FONT_CACHE = {}

def font(size):
    if size in _FONT_CACHE:
        return _FONT_CACHE[size]
    f = None
    for p in _FONT_PATHS:
        try:
            f = ImageFont.truetype(p, size)
            break
        except Exception:
            pass
    if f is None:
        print("[gen_sprites] 警告:未找到系统字体(_FONT_PATHS 全部失败,非 macOS?)——"
              "zzz 文字将退化为位图默认字体;请在 _FONT_PATHS 补本机字体路径")
        f = ImageFont.load_default()
    _FONT_CACHE[size] = f
    return f


def heart(d, cx, cy, r, color):
    poly = []
    for deg in range(0, 360, 8):
        t = math.radians(deg)
        x = 16 * math.sin(t) ** 3
        y = -(13 * math.cos(t) - 5 * math.cos(2*t) - 2 * math.cos(3*t) - math.cos(4*t))
        poly.append((cx + x * r / 16.0, cy + y * r / 16.0))
    d.polygon(poly, fill=color)


def draw_kingfisher(W, H, pal, *, wing="folded", leg_phase=0.0, eye_closed=False,
                    body_dy=0, blush=False, heart_eye=False, zzz=False,
                    head_up=False, mouth_open=False, alert=False,
                    head_tilt=0.0, hide_legs=False, fish_in_beak=False,
                    look_down=False, x_eye=False, tongue=False,
                    fluff=False, tail_wag=0.0, butt_up=False, sweat=False,
                    fish_bite=0.0, head_raise_amt=0.0, head_jab=0.0,
                    worm_in_beak=False):
    """画一只翠鸟,返回 RGBA Image。wing: folded / midup / up / middown / spread。
    pal:调色板 dict(色名 -> RGBA)。"""
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = W / 256.0

    def C(name):
        return pal[name]

    def E(cx, cy, rx, ry, fill):
        d.ellipse([cx - rx, cy - ry, cx + rx, cy + ry], fill=fill)

    cx, cy = W * 0.54, H * 0.58 + body_dy * s

    # ---- 身体(橙腹)----
    body_rx = 62*s + (8*s if fluff else 0)
    body_ry = 52*s + (8*s if fluff else 0)
    E(cx, cy + 6*s, body_rx, body_ry, C("ORANGE"))
    E(cx - 10*s, cy + 16*s, 30*s, 26*s, C("BELLY"))

    # ---- 背/披风(青)----
    d.pieslice([cx-72*s, cy-44*s, cx+74*s, cy+34*s], 180, 360, fill=C("TEAL"))
    d.pieslice([cx-10*s, cy-44*s, cx+74*s, cy+10*s], 180, 360, fill=C("TEAL_D"))

    # ---- 尾巴(青,右后;butt_up 翘起 + tail_wag 左右摆)----
    ty = (-14*s) if butt_up else 0
    tw = tail_wag * s
    tail = [(cx+58*s+tw, cy-2*s+ty), (cx+96*s+tw, cy-22*s+ty),
            (cx+98*s+tw, cy-4*s+ty), (cx+64*s+tw, cy+14*s+ty)]
    d.polygon(tail, fill=C("TEAL"))
    d.polygon([(cx+74*s+tw, cy-6*s+ty), (cx+92*s+tw, cy-18*s+ty),
               (cx+84*s+tw, cy-4*s+ty)], fill=C("TEAL_D"))

    # ---- 翅膀 ----
    wcx, wcy = cx + 4*s, cy + 2*s
    if wing == "folded":
        d.ellipse([wcx-40*s, wcy-22*s, wcx+40*s, wcy+22*s], fill=C("TEAL_D"))
        d.ellipse([wcx-30*s, wcy-14*s, wcx+34*s, wcy+16*s], fill=C("TEAL"))
        d.line([(wcx-20*s, wcy+10*s), (wcx+30*s, wcy-6*s)], fill=C("TEAL_D"), width=max(2, int(3*s)))
    elif wing == "spread":
        # 日光浴:两翼向两侧展开
        for sign in (-1, 1):
            base = (wcx, wcy + 2*s)
            tip  = (wcx + sign*86*s, wcy - 18*s)
            mid  = (wcx + sign*60*s, wcy + 26*s)
            d.polygon([base, tip, mid], fill=C("TEAL_D"))
            d.polygon([(base[0], base[1]+6*s), (tip[0], tip[1]+10*s), (mid[0], mid[1]-4*s)], fill=C("TEAL"))
    else:
        angle = {"midup": -0.5, "up": -1.1, "middown": 0.2}[wing]
        span = 70*s
        tip = (wcx + math.cos(angle)*span*0.2, wcy + math.sin(angle)*span)
        base_l = (wcx - 26*s, wcy + 8*s)
        base_r = (wcx + 20*s, wcy + 16*s)
        mid   = (wcx + 6*s, wcy + math.sin(angle)*span*0.6)
        d.polygon([base_l, base_r, tip], fill=C("TEAL_D"))
        d.polygon([base_l, (base_l[0]+14*s, base_l[1]+6*s), mid], fill=C("TEAL"))
        d.line([base_l, tip], fill=C("TEAL_D"), width=max(2, int(3*s)))

    # ---- 头(青圆,左前)----
    head_lift = (14*s if head_up else 0) + head_raise_amt * s
    hx = cx - 46*s + head_tilt * s
    hy = cy - 30*s - head_lift
    hx -= 18*s * head_jab          # 啄:头向前(左)猛送
    hy += 12*s * head_jab          # 啄:头向下送
    E(hx, hy, 38*s, 36*s, C("TEAL"))
    d.polygon([(hx-8*s, hy-32*s), (hx-2*s, hy-46*s), (hx+6*s, hy-30*s)], fill=C("TEAL_D"))

    # ---- 白颊/耳斑 ----
    E(hx + 10*s, hy + 6*s, 16*s, 13*s, C("WHITE"))
    E(hx - 4*s, hy + 26*s, 16*s, 10*s, C("WHITE"))

    # ---- 喙(尖锥,朝左;张嘴时下喙尖端下落 → 朝前张开,嘴尖仍尖)----
    by = hy + 6*s + (4*s if look_down else 0)
    beak_drop = 9*s if mouth_open else 0
    # 张嘴:先口腔、再舌头(都在喙之下 → 上下喙后画、层级都高于舌头,舌头只在缝里露)
    if mouth_open:
        d.polygon([(hx-32*s, by+6*s), (hx-70*s, by+8*s + beak_drop*0.4),
                   (hx-32*s, by+14*s)], fill=C("MOUTH"))
        if not tongue:
            # 舌头:扁平、贴下喙;底(by+14)严格在下喙底(by+16)之上,下喙盖住超出部分
            d.ellipse([hx-66*s, by+9*s, hx-48*s, by+14*s], fill=C("TONGUE"))
    # 上喙(尖)
    d.polygon([(hx-30*s, by-5*s), (hx-72*s, by+2*s),
               (hx-72*s, by+6*s), (hx-30*s, by+10*s)], fill=C("BEAK"))
    # 下喙(三角,尖在嘴尖;张嘴时尖端下落;再加厚)
    d.polygon([(hx-30*s, by+6*s), (hx-72*s, by+7*s + beak_drop),
               (hx-30*s, by+16*s)], fill=C("BEAK_D"))
    # 喙基高光
    d.polygon([(hx-34*s, by-3*s), (hx-50*s, by), (hx-40*s, by+3*s)], fill=C("BEAK_HI"))
    # 舌头(死掉,单独,不改)
    if tongue:
        d.polygon([(hx-60*s, by+14*s), (hx-72*s, by+22*s), (hx-58*s, by+16*s)],
                  fill=C("TONGUE"))

    # ---- 眼睛 ----
    ex, ey = hx - 6*s, hy - 4*s + (6*s if look_down else 0)
    if heart_eye:
        heart(d, ex, ey, 13*s, C("HEART"))
    elif x_eye:
        # 死掉:X 眼
        r = 7*s
        for a, b in [((ex-r, ey-r),(ex+r, ey+r)), ((ex-r, ey+r),(ex+r, ey-r))]:
            d.line([a, b], fill=C("EYE"), width=max(2, int(3*s)))
    elif eye_closed:
        # 闭眼弧线:6px——4px 在 pixel(降采样 64)后细到读不出来,被看成睁眼
        d.arc([ex-10*s, ey-5*s, ex+10*s, ey+9*s], 200, 340, fill=C("EYE"), width=max(2, int(6*s)))
    else:
        E(ex, ey, 8*s, 8*s, C("WHITE"))
        pr = 5*s if alert else 6*s
        E(ex + 1*s, ey + 1*s, pr, pr, C("EYE"))
        d.ellipse([ex-1*s, ey-4*s, ex+4*s, ey+1*s], fill=C("WHITE"))
        if alert:  # 锐利眉头
            d.line([(ex-9*s, ey-9*s), (ex+2*s, ey-6*s)], fill=C("EYE"), width=max(2, int(3*s)))

    # ---- 用力汗滴 ----
    if sweat:
        sx, sy = hx + 30*s, hy - 16*s
        d.polygon([(sx-4*s, sy), (sx, sy-12*s), (sx+4*s, sy)], fill=C("SWEAT"))
        d.ellipse([sx-4*s, sy-2*s, sx+4*s, sy+6*s], fill=C("SWEAT"))

    # ---- 爪(橙)----
    def leg(x_top, x_bot, lift=False):
        y_top = cy + 40*s
        y_bot = (cy + 58*s) if not lift else (cy + 46*s)
        d.line([(x_top, y_top), (x_bot, y_bot)], fill=C("LEG"), width=max(2, int(4*s)))
        for dx in (-6*s, 0, 6*s):
            d.line([(x_bot, y_bot), (x_bot+dx, y_bot+7*s)], fill=C("LEG"), width=max(2, int(3*s)))
    if wing in ("up", "midup", "middown") or hide_legs:
        if not hide_legs:  # 飞行收爪
            for x_top in (cx-14*s, cx+12*s):
                d.line([(x_top, cy+34*s), (x_top+2*s, cy+44*s)], fill=C("LEG"), width=max(2, int(4*s)))
    else:
        left_x  = cx - 16*s + math.cos(leg_phase*math.pi) * 8*s
        right_x = cx + 16*s - math.cos(leg_phase*math.pi) * 8*s
        left_lift  = math.sin(leg_phase*math.pi*2) > 0.3
        right_lift = math.sin(leg_phase*math.pi*2 + math.pi) > 0.3
        leg(left_x, left_x, lift=left_lift)
        leg(right_x, right_x, lift=right_lift)

    # ---- 叼鱼/吞鱼:鱼从嘴尖竖直下垂(头在嘴尖、身朝下);bite 增大抬进嘴里、缩短 ----
    bite = 0.0 if fish_in_beak else fish_bite
    if fish_in_beak or (0.0 < fish_bite < 1.0):
        fl = 18*s * (1 - bite * 0.85)                  # 鱼长(竖向)
        fw = 6*s
        if fl > 3*s:
            fcx = (hx - 72*s) + bite * 10*s            # 鱼头在嘴尖,随 bite 进嘴
            fcy = by + 8*s + fl / 2 - bite * fl * 0.4   # 鱼中心,随 bite 上抬
            d.ellipse([fcx - fw, fcy - fl/2, fcx + fw, fcy + fl/2], fill=C("FISH_BODY"))
            d.polygon([(fcx, fcy + fl/2), (fcx - 6*s, fcy + fl/2 + 9*s),
                       (fcx + 6*s, fcy + fl/2 + 9*s)], fill=C("FISH_DARK"))   # 尾在下
            if bite < 0.6:
                d.ellipse([fcx - 2*s, fcy - fl/2, fcx + 3*s, fcy - fl/2 + 4*s], fill=C("EYE"))  # 眼靠头(上)

    # ---- 叼虫(觅食,v1.5.x):嘴尖垂一截两节小粉虫,微弯 ----
    if worm_in_beak:
        wx = (hx - 70*s)
        wy = by + 6*s
        # 毛毛虫:头(大,带两根触角)+4 节身体拱形渐小,贴着喙垂下(老板实测"要像毛毛虫")
        d.ellipse([wx - 6*s, wy - 8*s, wx + 6*s, wy + 6*s], fill=C("WORM"))          # 头
        d.line([(wx - 4*s, wy - 8*s), (wx - 8*s, wy - 14*s)], fill=C("WORM_D"), width=max(1, int(2*s)))   # 触角×2
        d.line([(wx + 4*s, wy - 8*s), (wx + 8*s, wy - 14*s)], fill=C("WORM_D"), width=max(1, int(2*s)))
        for i in range(4):   # 身体 4 节,拱形(中段最高),越尾越小
            r = (5.5 - i * 0.8) * s
            cx = wx - 4*s - i * 8*s
            cy = wy + 4*s - (3.5 * s if 0 < i < 3 else 0)
            d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=C("WORM") if i % 2 == 0 else C("WORM_D"))

    # ---- 红晕 ----
    if blush:
        E(hx + 14*s, hy + 14*s, 8*s, 6*s, C("BLUSH"))

    # ---- Zzz(用真字体,递增小写 z,经典睡觉符号)----
    if zzz:
        for tx, ty, sz in [(hx + 34*s, hy - 22*s, 20),
                           (hx + 52*s, hy - 42*s, 30),
                           (hx + 74*s, hy - 68*s, 42)]:
            d.text((tx, ty), "z", font=font(int(sz*s)), fill=C("ZCOLOR"))

    return img


def draw_egg(W, H, pal, stage):
    """stage: 0 整蛋 1 裂纹 2 破壳探头"""
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = W / 256.0

    def C(name):
        return pal[name]

    cx, cy = W * 0.5, H * 0.66
    rx, ry = 58*s, 74*s
    rnd = random.Random(7)

    if stage < 2:
        # 整蛋 + 斑点 + 阴影
        d.ellipse([cx-rx, cy-ry, cx+rx, cy+ry], fill=C("EGG_SHELL"))
        for _ in range(14):
            ang = rnd.random()*math.pi*2
            rr = rnd.random()*0.8
            px = cx + math.cos(ang)*rx*rr
            py = cy + math.sin(ang)*ry*rr
            d.ellipse([px-3*s, py-3*s, px+3*s, py+3*s], fill=C("EGG_SPCK"))
        if stage >= 1:
            pts = [(cx-6*s, cy-ry*0.8), (cx+8*s, cy-ry*0.4), (cx-6*s, cy),
                   (cx+10*s, cy+ry*0.3), (cx-4*s, cy+ry*0.7)]
            for i in range(len(pts)-1):
                d.line([pts[i], pts[i+1]], fill=C("EGG_SPCK"), width=max(2, int(3*s)))
    else:
        # 破壳:下半壳杯 + 两片碎壳 + 探出的鸟头
        rimY = cy - ry*0.12
        cup = [(cx-rx, rimY)]
        n = 9
        for i in range(n+1):
            t = i / n
            xx = cx - rx + 2*rx*t
            yy = rimY + (7*s if i % 2 else -7*s)
            cup.append((xx, yy))
        cup.append((cx+rx, rimY))
        steps = 26
        for i in range(1, steps):
            t = math.pi + math.pi*(i/steps)   # 下半椭圆
            cup.append((cx + rx*math.cos(t), cy + ry*math.sin(t)))
        d.polygon(cup, fill=C("EGG_SHELL"))
        for _ in range(10):
            ang = math.pi*rnd.random() + math.pi
            rr = rnd.random()*0.8
            px = cx + math.cos(ang)*rx*rr
            py = cy + math.sin(ang)*ry*rr
            d.ellipse([px-3*s, py-3*s, px+3*s, py+3*s], fill=C("EGG_SPCK"))
        # 两片碎壳
        d.polygon([(cx-rx*0.5, rimY-2*s), (cx-rx*0.95, rimY-28*s),
                   (cx-rx*0.1, rimY-22*s), (cx-rx*0.2, rimY+2*s)], fill=C("EGG_SHELL"))
        d.polygon([(cx+rx*0.5, rimY-2*s), (cx+rx*0.95, rimY-28*s),
                   (cx+rx*0.1, rimY-22*s), (cx+rx*0.2, rimY+2*s)], fill=C("EGG_SHELL"))
        # 探出的鸟头
        hcx, hcy = cx, rimY - 24*s
        d.ellipse([hcx-28*s, hcy-26*s, hcx+28*s, hcy+24*s], fill=C("TEAL"))
        d.polygon([(hcx-28*s, hcy-4*s), (hcx-58*s, hcy+2*s), (hcx-28*s, hcy+8*s)], fill=C("BEAK"))
        d.ellipse([hcx+6*s, hcy-14*s, hcx+20*s, hcy], fill=C("WHITE"))
        d.ellipse([hcx+10*s, hcy-10*s, hcx+18*s, hcy-2*s], fill=C("EYE"))
    return img


# =========================================================================
# 主题后处理器:作用在 flat 风格的成品 RGBA 帧上,返回风格化帧。
# 输入已是 SIZE x SIZE;输出同尺寸。
# =========================================================================

def _compose(rgb_or_rgba, alpha):
    """用给定 alpha 合成(保持原色或新色)。"""
    base = rgb_or_rgba.convert("RGBA")
    r, g, b, _ = base.split()
    return Image.merge("RGBA", (r, g, b, alpha))


def post_clay(img):
    """粘土软陶:柔和内高光 + 右下投影 + 边缘减淡,模拟软 3D。"""
    img = img.convert("RGBA")
    alpha = img.split()[3]
    # 不透明区裁剪框(给高光/阴影定位)
    bbox = img.getbbox()

    # 1) 内高光:在主体上半叠一个偏白径向 alpha 椭圆
    hi = Image.new("RGBA", img.size, (0, 0, 0, 0))
    hd = ImageDraw.Draw(hi)
    if bbox:
        cx = (bbox[0] + bbox[2]) / 2
        cy = bbox[1] + (bbox[3] - bbox[1]) * 0.30
        rx = (bbox[2] - bbox[0]) * 0.42
        ry = (bbox[3] - bbox[1]) * 0.30
        hd.ellipse([cx-rx, cy-ry, cx+rx, cy+ry], fill=(255, 255, 255, 70))
    hi = hi.filter(ImageFilter.GaussianBlur(14))
    img = Image.alpha_composite(img, hi)

    # 2) 边缘减淡(浅色描边内收),模拟陶器反光
    edge = Image.new("RGBA", img.size, (255, 255, 255, 0))
    ed = ImageDraw.Draw(edge)
    ed.rectangle([0, 0, img.size[0], img.size[1]], fill=(255, 255, 255, 28))
    edge_alpha = alpha.filter(ImageFilter.MaxFilter(5))      # 稍微外扩
    inner = edge_alpha.filter(ImageFilter.MinFilter(9))      # 内缩一圈
    rim_mask = ImageChops_sub(edge_alpha, inner)             # 边缘带
    rim = _compose(Image.new("RGBA", img.size, (255, 255, 255, 255)), rim_mask)
    img = Image.alpha_composite(img, rim)

    # 3) 右下投影:把主体复制、染深、模糊、偏移,叠在主体之下
    shadow = Image.new("RGBA", img.size, (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    sd.rectangle([0, 0, img.size[0], img.size[1]], fill=(0, 0, 0, 90))
    sh_alpha = alpha.filter(ImageFilter.MaxFilter(3)).filter(ImageFilter.GaussianBlur(6))
    shadow.putalpha(sh_alpha)
    off = (6, 6)
    shadow = ImageChops_offset(shadow, off[0], off[1])
    # 投影在主体之下
    base = Image.alpha_composite(Image.new("RGBA", img.size, (0, 0, 0, 0)), shadow)
    img = Image.alpha_composite(base, img)
    return img


def post_pixel(img):
    """像素风:降采样到 64px(硬边块状)再 NEAREST 放回 256px;量化到限定色板。"""
    img = img.convert("RGBA")
    PX = 64
    # 降采样用 BOX(区域平均):NEAREST 只采样块内单像素,腿/喙等 1-2px 细部
    # 跨帧随相位漂移闪烁(评审:细部闪烁)。放大仍用 NEAREST 保持硬边块状。
    small = img.resize((PX, PX), Image.BOX)
    # 量化色板:由 BASE_PALETTE 派生(评审:此前手抄清单,BASE 一改即漂移)。
    # 排除半透明的 BLUSH(量化只收不透明主体色)与树枝三色(branch 走独立渲染路径)。
    palette_colors = [v[:3] for k, v in BASE_PALETTE.items()
                      if k not in ("BLUSH", "BRANCH", "BRANCH_L", "BRANCH_D")]
    px = small.load()
    for y in range(PX):
        for x in range(PX):
            r, g, b, a = px[x, y]
            if a < 40:
                px[x, y] = (0, 0, 0, 0)
                continue
            # 找最近色
            best = None
            best_d = 1e9
            for (cr, cg, cb) in palette_colors:
                d = (r-cr)**2 + (g-cg)**2 + (b-cb)**2
                if d < best_d:
                    best_d = d
                    best = (cr, cg, cb)
            px[x, y] = (best[0], best[1], best[2], 255 if a > 120 else a)
    return small.resize((SIZE, SIZE), Image.NEAREST)


def post_neon(img):
    """霓虹/synthwave:保留原色(青身+品红腹)+ 青/品红双色外发光 + 亮描边。
    不再压成深蓝单青——synthwave 经典是青+品红双色霓虹管。透明区保持透明。"""
    img = img.convert("RGBA")
    alpha = img.split()[3]

    # 双色外发光:青(小半径亮)+ 品红(大半径柔)
    glow_cyan = _compose(Image.new("RGBA", img.size, (0, 220, 255, 170)),
                         alpha.filter(ImageFilter.GaussianBlur(7)))
    glow_mag = _compose(Image.new("RGBA", img.size, (255, 50, 160, 120)),
                        alpha.filter(ImageFilter.GaussianBlur(16)))

    # 亮描边(霓虹管壁高光)
    edge = alpha.filter(ImageFilter.FIND_EDGES).filter(ImageFilter.GaussianBlur(1.2))
    edge_glow = _compose(Image.new("RGBA", img.size, (200, 245, 255, 220)), edge)

    out = Image.new("RGBA", img.size, (0, 0, 0, 0))
    out = Image.alpha_composite(out, glow_mag)    # 品红外发光
    out = Image.alpha_composite(out, glow_cyan)   # 青外发光
    out = Image.alpha_composite(out, img)         # 原色鸟(青身 + 品红腹)
    out = Image.alpha_composite(out, edge_glow)   # 亮描边
    return out


def post_ink(img):
    """水墨国风:灰度→墨阶笔触(亮度渐变,180-220 向纸白线性过渡)+ 边缘抖动。
    numpy 向量化(评审待办:原逐像素 getpixel ~350 万次/帧,六主题全量再生分钟级)。
    种子定死(12345)保持可复现;RNG 流与旧逐像素版不同,墨点抖动属新基线。"""
    import numpy
    arr = numpy.asarray(img.convert("RGBA"), dtype=numpy.float32)
    r, g, b, a = arr[..., 0], arr[..., 1], arr[..., 2], arr[..., 3]
    lum = 0.299 * r + 0.587 * g + 0.114 * b
    # 抖动与旧 int() 截断同分布;每帧同种子 → 同参数同输出
    jit = numpy.trunc(numpy.random.RandomState(12345).uniform(-10, 10, lum.shape))
    v = numpy.clip(numpy.floor(lum * 0.55) + jit, 0, 150)
    ink = numpy.stack([v, v, v], axis=-1)
    paper = numpy.array([235.0, 232.0, 225.0], dtype=numpy.float32)
    t = numpy.clip((lum - 180) / 40.0, 0.0, 1.0)[..., None]   # 180-220 线性过渡(修硬带)
    res = ink + (paper - ink) * t
    res = numpy.where((lum >= 220)[..., None], paper, res)
    mask = a >= 30
    rgb = numpy.zeros(arr.shape[:2] + (3,), dtype=numpy.float32)   # 透明区 RGB 归零(与旧版一致)
    rgb[mask] = res[mask]
    alpha = numpy.where(mask, a, 0)
    out = numpy.dstack([rgb, alpha]).astype(numpy.uint8)
    result = Image.fromarray(out, "RGBA")
    return result.filter(ImageFilter.GaussianBlur(0.8))   # 边缘墨晕


def _premultiply(img):
    """RGB × alpha/255(透明区 RGB 归零)。含 alpha 的模糊前必做:透明像素的
    RGB=(0,0,0) 直接参与高斯模糊会把黑渗进轮廓内缘(评审:水彩 1px 黑边)。"""
    r, g, b, a = img.split()
    return Image.merge("RGBA", (ImageChops_mul(r, a), ImageChops_mul(g, a), ImageChops_mul(b, a), a))

def _unpremultiply(img):
    """预乘逆操作:RGB × 255 / alpha(模糊后的 alpha;a≈0 处 RGB 本就近 0,分母兜底)。
    用 numpy:Pillow ≥11 已移除 ImageMath.eval。"""
    import numpy
    arr = numpy.asarray(img, dtype=numpy.float32)
    a = numpy.maximum(arr[..., 3], 1.0)
    out = numpy.empty_like(arr)
    for i in range(3):
        out[..., i] = numpy.clip(arr[..., i] * 255.0 / a, 0, 255)
    out[..., 3] = arr[..., 3]
    return Image.fromarray(out.astype(numpy.uint8), "RGBA")

def _paper_texture(w, h):
    """水彩纸纹(按尺寸缓存;种子固定 99,同尺寸逐帧必然相同)。"""
    key = (w, h)
    if key not in _PAPER_CACHE:
        noise = Image.new("L", (w, h))
        npix = noise.load()
        rnd = random.Random(99)
        for y in range(h):
            for x in range(w):
                npix[x, y] = 225 + rnd.randint(-18, 18)
        paper = Image.merge("RGB", (noise, noise,
                                    ImageOps.colorize(noise, (0, 0, 0), (250, 244, 230)).split()[1]))
        _PAPER_CACHE[key] = paper.convert("RGBA")
    return _PAPER_CACHE[key]

_PAPER_CACHE = {}

def post_watercolor(img):
    """水彩手绘:轻渗色(GaussianBlur)+ 纸纹(multiply)+ 边缘水痕。"""
    img = img.convert("RGBA")
    alpha = img.split()[3]

    # 1) 渗色:轻微模糊颜色,保持 alpha 硬边。
    # 预乘 → 模糊 → 除回:物理正确的 alpha 混合,透明区不再向边缘渗黑
    blurred = _unpremultiply(_premultiply(img).filter(ImageFilter.GaussianBlur(1.2)))
    # 用原 alpha 复位边缘(避免颜色溢出太远)
    b_r, b_g, b_b, _ = blurred.split()
    softened = Image.merge("RGBA", (b_r, b_g, b_b, alpha))

    # 2) 纸纹:multiply 叠加米色纸面。噪声种子固定(99),逐帧纹理本就相同——
    #    此前每帧重算 256×256 噪声,水彩全量再生分钟级纯浪费(交接单:纸纹缓存)
    w, h = img.size
    paper = _paper_texture(w, h).copy()   # copy:putalpha 按帧 alpha 蒙版,勿改缓存本体
    # multiply 纸纹(只在主体内)
    paper_a = ImageChops_mul(alpha, Image.new("L", (w, h), 255))
    paper.putalpha(paper_a)
    # 把纸纹作为底(主体外透明),主体颜色 multiply 纸纹
    # 用 ImageChops multiply 在 RGB 上
    mult = ImageChops_multiply(softened.convert("RGB"), paper.convert("RGB"))
    m_r, m_g, m_b = mult.split()
    result = Image.merge("RGBA", (m_r, m_g, m_b, alpha))

    # 3) 水痕边缘:边缘加深一点
    edge = alpha.filter(ImageFilter.FIND_EDGES)
    edge_dark = _compose(Image.new("RGBA", img.size, (60, 50, 60, 90)), edge)
    result = Image.alpha_composite(result, edge_dark)
    return result


def post_flat(img):
    return img.convert("RGBA")


POSTPROCESSORS = {
    "flat": post_flat,
    "clay": post_clay,
    "pixel": post_pixel,
    "neon": post_neon,
    "ink": post_ink,
    "watercolor": post_watercolor,
}

# 主题中文名(用于检查图标题/将来 UI)
THEME_NAMES = {
    "flat": "扁平卡通",
    "clay": "粘土软陶",
    "pixel": "像素风",
    "neon": "霓虹",
    "ink": "水墨国风",
    "watercolor": "水彩手绘",
}


# ---- ImageChops 辅助(避免每次 import 长名)----
def ImageChops_sub(a, b):
    from PIL import ImageChops
    return ImageChops.subtract(a, b)

def ImageChops_mul(a, b):
    from PIL import ImageChops
    return ImageChops.multiply(a, b)

def ImageChops_offset(img, x, y):
    from PIL import ImageChops
    return ImageChops.offset(img, x, y)

def ImageChops_multiply(a, b):
    from PIL import ImageChops
    return ImageChops.multiply(a.convert("RGB"), b.convert("RGB"))


def render(name, theme, pal, post, rotate=0, egg_stage=None, **kw):
    """渲染单帧:几何(SS 超采样)-> 缩到 SIZE -> rotate -> 后处理 -> 存主题目录。"""
    if egg_stage is not None:
        big = draw_egg(SIZE*SS, SIZE*SS, pal, egg_stage)
    else:
        big = draw_kingfisher(SIZE*SS, SIZE*SS, pal, **kw)
    if rotate:
        big = big.rotate(rotate, resample=Image.BICUBIC, expand=False)
    small = big.resize((SIZE, SIZE), Image.LANCZOS)
    # 后处理(在 SIZE 尺寸上)
    small = post(small)
    out_dir = os.path.join(OUT_BASE, theme)
    os.makedirs(out_dir, exist_ok=True)
    small.save(os.path.join(out_dir, name + ".png"))


def render_shadow(theme):
    """柔和地面阴影:径向渐变椭圆。像素风做硬边、霓虹做发光,其余靠主题后处理或保持。"""
    W, H = 256, 96
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    px = img.load()
    cx, cy = W / 2, H / 2
    rx, ry = W * 0.48, H * 0.46
    for y in range(H):
        for x in range(W):
            dx = (x - cx) / rx
            dy = (y - cy) / ry
            r = math.sqrt(dx * dx + dy * dy)
            if r < 1.0:
                a = int(238 * (1 - r) ** 3.2)
                px[x, y] = (0, 0, 0, a)
    if theme == "pixel":
        # 硬边像素阴影:降采样
        img = img.resize((64, 24), Image.NEAREST).resize((W, H), Image.NEAREST)
    elif theme == "neon":
        # 发光阴影:青色外发光
        a = img.split()[3]
        glow = _compose(Image.new("RGBA", img.size, (0, 200, 255, 200)),
                        a.filter(ImageFilter.GaussianBlur(4)))
        img = Image.alpha_composite(glow, img)
    out_dir = os.path.join(OUT_BASE, theme)
    os.makedirs(out_dir, exist_ok=True)
    img.save(os.path.join(out_dir, "shadow.png"))


def render_branch(theme, post, pal):
    """一根带叶小树枝:鸟停在高处时脚下停靠用。按主题上色 + 后处理。"""
    W, H = 256 * SS, 96 * SS
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = SS
    cy = H * 0.52
    def C(n): return pal[n]
    # 枝干
    d.line([(W * 0.08, cy + 2 * s), (W * 0.92, cy - 2 * s)],
           fill=C("BRANCH"), width=int(11 * s))
    d.line([(W * 0.10, cy + 1 * s), (W * 0.90, cy - 1 * s)],
           fill=C("BRANCH_L"), width=int(6 * s))
    # 小分枝节
    for fx in (0.30, 0.62):
        d.ellipse([W * fx - 4 * s, cy - 5 * s, W * fx + 4 * s, cy + 5 * s],
                  fill=C("BRANCH_D"))
    # 叶子
    for lx, ang, sc in [(0.30, 0.7, 1.0), (0.50, -0.6, 0.9), (0.66, 0.5, 1.0), (0.80, -0.5, 0.8)]:
        cx = W * lx
        l = 30 * s * sc
        ex = cx + math.cos(ang) * l
        ey = cy - math.sin(ang) * l
        d.ellipse([min(cx, ex) - 9 * s, min(cy, ey) - 11 * s,
                   max(cx, ex) + 9 * s, max(cy, ey) + 11 * s], fill=C("LEAF"))
        d.ellipse([min(cx, ex) - 3 * s, min(cy, ey) - 4 * s,
                   max(cx, ex) + 3 * s, max(cy, ey) + 4 * s], fill=C("LEAF_D"))
    small = img.resize((256, 96), Image.LANCZOS)
    if theme == "pixel":
        small = small.resize((64, 24), Image.NEAREST).resize((256, 96), Image.NEAREST)
    else:
        small = post(small)
    out_dir = os.path.join(OUT_BASE, theme)
    os.makedirs(out_dir, exist_ok=True)
    small.save(os.path.join(out_dir, "branch.png"))


# ==================== 特效素材(太阳/水花/音符/zzz/屎)====================
# 几何对所有主题一致,靠 pal 取色;风格由 POSTPROCESSORS[theme] 烘焙。
# Effects.swift / PoopController 运行时加载这些 png 做 layer.contents,CA 刚体动画无损。

def _effect_palette(theme, pal):
    """从主题调色板推导特效绘制色。"""
    white = pal["WHITE"]
    ep = {
        "sun_ray":    pal["ORANGE"],
        "sun_disk":   pal.get("ORANGE_D", pal["ORANGE"]),
        "note":       pal["TEAL"],
        "zzz_fill":   pal.get("ZCOLOR", pal["TEAL"]),
        "zzz_stroke": pal.get("TEAL_D", pal["TEAL"]),
        "splash":     white,
        "poop_w":     white,
        "poop_o":     (max(0, white[0]-35), max(0, white[1]-35), max(0, white[2]-35), white[3]),
        "poop_d":     pal.get("EGG_SPCK", (140, 110, 60, 255)),
    }
    if theme == "ink":
        # 水墨:太阳改墨色(不用朱砂红——水墨讲究墨分五色,红太阳突兀)
        ep["sun_ray"] = pal["TEAL"]
        ep["sun_disk"] = pal.get("TEAL_D", pal["TEAL"])
    elif theme == "neon":
        # 霓虹:音符用品红(经典霓虹色),避免和 zzz/水花全撞青
        ep["note"] = pal.get("HEART", ep["note"])
    return ep


def draw_sun_rays(W, H, ep):
    """太阳光芒:8 根水滴形——根部圆宽(融进圆盘)、向尖端平滑收细。
    尖但不是流星锤那种硬三角,也不是圆头花瓣。"""
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = W / 256.0
    cx, cy = W / 2, H / 2
    n_rays = 8
    base_r = 50 * s       # 根部(贴圆盘)
    tip_r = 86 * s        # 尖端
    base_half = 14 * s    # 根部半宽(粗)
    for i in range(n_rays):
        a = i / n_rays * 2 * math.pi
        ca, sa = math.cos(a), math.sin(a)
        px, py = -sa, ca   # 垂直方向
        # 水滴轮廓:根部两点(宽),沿长度按 (1-t)^1.5 收窄到尖点。
        pts = []
        for t, side in [(0.0, -1), (0.3, -1), (0.6, -1), (0.85, -1),
                        (1.0, 0),
                        (0.85, 1), (0.6, 1), (0.3, 1), (0.0, 1)]:
            r = base_r + (tip_r - base_r) * t
            w = base_half * ((1.0 - t) ** 1.5) + 1.5 * s   # 收窄曲线,尖处留 1.5s 半宽(钝尖)
            x = cx + ca * r + px * w * side
            y = cy + sa * r + py * w * side
            pts.append((x, y))
        d.polygon(pts, fill=ep["sun_ray"])
    return img


def draw_sun_disk(W, H, ep):
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = W / 256.0
    cx, cy = W / 2, H / 2
    r = 120 * s   # 圆盘几乎占满贴图,缩到 layer 40×40 后还原 ~38px(原 cornerRadius 圆盘大小)
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=ep["sun_disk"])
    return img


def draw_note(W, H, ep):
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    f = font(int(W * 0.62))
    d.text((W / 2, H * 0.44), "♪", font=f, fill=ep["note"], anchor="mm")
    return img


def draw_zzz(W, H, ep):
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    f = font(int(W * 0.5))
    sw = max(2, int(W * 0.03))
    d.text((W / 2, H * 0.44), "z", font=f, fill=ep["zzz_stroke"], anchor="mm",
           stroke_width=sw, stroke_fill=ep["zzz_stroke"])
    d.text((W / 2, H * 0.44), "z", font=f, fill=ep["zzz_fill"], anchor="mm")
    return img


def draw_splash_ring(W, H, ep):
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = W / 256.0
    cx, cy = W / 2, H / 2
    r = 104 * s
    d.ellipse([cx - r, cy - r, cx + r, cy + r], outline=ep["splash"],
              width=max(3, int(22 * s)))
    return img


def draw_splash_drop(W, H, ep):
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = W / 256.0
    cx, cy = W / 2, H / 2
    r = 52 * s
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=ep["splash"])
    return img


def _shade(base_rgb, factor):
    """颜色变亮(factor>1)或变暗(factor<1),返回 (r,g,b) tuple。"""
    return (max(0, min(255, int(base_rgb[0] * factor))),
            max(0, min(255, int(base_rgb[1] * factor))),
            max(0, min(255, int(base_rgb[2] * factor))))


def draw_poop(W, H, ep):
    """鸟屎:一团软软的白色奶油堆(原版手绘感)。无描边——描边会把整体切成
    '碎蛋壳'碎片感。主体一坨 + 底部微摊开 + 小深点,读作一坨,不是碎片。"""
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = W / 256.0
    cx = W / 2
    base_y = H * 0.74       # 底边(贴地)
    white = ep["poop_w"]
    off = ep["poop_o"]
    dark = ep["poop_d"]
    shadow = (0, 0, 0, 28)

    # 地面软影(极淡,压住贴地感)
    d.ellipse([cx - 78*s, base_y - 3*s, cx + 78*s, base_y + 6*s], fill=shadow)
    # 底部摊边:左右两块扁椭圆(裙边)
    d.ellipse([cx - 74*s, base_y - 14*s, cx - 18*s, base_y + 4*s], fill=white)
    d.ellipse([cx + 16*s, base_y - 12*s, cx + 70*s, base_y + 4*s], fill=white)
    # 中间堆:三块不等高的「扁」椭圆拼成疙瘩堆(土豆泥感,不是一颗圆球)
    d.ellipse([cx - 44*s, base_y - 34*s, cx + 10*s, base_y + 2*s], fill=white)    # 左块(最矮)
    d.ellipse([cx - 14*s, base_y - 42*s, cx + 40*s, base_y + 2*s], fill=white)    # 中块(最高)
    d.ellipse([cx + 26*s, base_y - 28*s, cx + 58*s, base_y + 2*s], fill=white)    # 右块(矮)
    # 内阴影:宽扁条(贴在堆下半,做体积;不用圆——圆会读成球)
    d.ellipse([cx - 30*s, base_y - 20*s, cx + 30*s, base_y - 4*s], fill=off)
    # 深色粪便:一小点,偏右上
    d.ellipse([cx + 8*s, base_y - 30*s, cx + 24*s, base_y - 20*s], fill=dark)
    # 一滴小飞溅(只留一滴,多了碎)
    d.ellipse([cx + 62*s, base_y - 6*s, cx + 76*s, base_y + 3*s], fill=white)
    return img


def render_effects(theme, pal, post):
    """渲染特效素材(太阳/水花/音符/zzz/屎):几何 -> 缩 -> post 风格化 -> 存主题目录。"""
    ep = _effect_palette(theme, pal)
    makers = [("sun_rays", draw_sun_rays), ("sun_disk", draw_sun_disk),
              ("note", draw_note), ("zzz", draw_zzz),
              ("splash_ring", draw_splash_ring), ("splash_drop", draw_splash_drop),
              ("poop", draw_poop)]
    out_dir = os.path.join(OUT_BASE, theme)
    os.makedirs(out_dir, exist_ok=True)
    for name, fn in makers:
        big = fn(SIZE * SS, SIZE * SS, ep)
        small = big.resize((SIZE, SIZE), Image.LANCZOS)
        # 霓虹特效该亮,不走 post_neon 压暗(那会让光芒/音符变闷);其余主题正常后处理
        small = (post_flat if theme == "neon" else post)(small)
        small.save(os.path.join(out_dir, name + ".png"))


def montage_for(theme, names, out="contact.png"):
    """把若干帧拼成一张检查图(按主题)。"""
    cols = 4
    rows = math.ceil(len(names)/cols)
    cell = SIZE
    sheet = Image.new("RGBA", (cols*cell, rows*cell), (24, 28, 34, 255))
    d_dir = os.path.join(OUT_BASE, theme)
    for i, (_label, fn) in enumerate(names):   # label 未用(评审死代码项),置 _ 占位
        r, c = divmod(i, cols)
        p = os.path.join(d_dir, fn + ".png")
        if os.path.exists(p):
            im = Image.open(p).convert("RGBA")
            sheet.alpha_composite(im, (c*cell, r*cell))
    sheet.save(os.path.join(d_dir, out))


# 每个主题渲染的所有帧定义(几何参数,所有主题共用)
# 所有帧的 pose 参数表(评审待办:pose 数据表化——此前 40 行散装 render() 调用,
# 加帧改帧都是表里一行,几何参数一眼可比;表外的是 shadow/branch/effects 等特殊渲染)
FRAMES = [
    # 基础
    ("idle_0",     dict(wing="folded", body_dy=0)),
    ("idle_1",     dict(wing="folded", body_dy=-3)),
    ("idle_blink", dict(wing="folded", eye_closed=True)),
    ("walk_0",     dict(wing="folded", leg_phase=0.0)),
    ("walk_1",     dict(wing="folded", leg_phase=0.25)),
    ("walk_2",     dict(wing="folded", leg_phase=0.5)),
    ("walk_3",     dict(wing="folded", leg_phase=0.75)),
    ("fly_1",      dict(wing="midup")),
    ("fly_2",      dict(wing="up")),
    ("fly_3",      dict(wing="middown")),
    ("happy_0",    dict(wing="folded", mouth_open=True, heart_eye=True, blush=True, body_dy=-2)),
    ("happy_1",    dict(wing="midup",  mouth_open=True, heart_eye=True, blush=True, body_dy=-8)),
    ("sleep_0",    dict(wing="folded", eye_closed=True, body_dy=0)),
    ("sleep_1",    dict(wing="folded", eye_closed=True, body_dy=-2)),
    # 俯冲捕鱼
    ("dive_0",     dict(wing="folded", hide_legs=True, rotate=90)),
    ("fly_fish_1", dict(wing="midup",   fish_in_beak=True)),
    ("fly_fish_2", dict(wing="up",      fish_in_beak=True)),
    ("fly_fish_3", dict(wing="middown", fish_in_beak=True)),
    ("eat_0",      dict(wing="folded", fish_in_beak=True, head_up=True, mouth_open=True)),
    ("eat_1",      dict(wing="folded", fish_bite=0.55, head_up=True, mouth_open=True)),
    ("eat_2",      dict(wing="folded", fish_bite=1.0, head_up=True, head_raise_amt=10, eye_closed=True)),
    # 鸣唱
    ("sing_0",     dict(wing="folded", head_up=True, mouth_open=True)),
    ("sing_1",     dict(wing="midup",  head_up=True, mouth_open=True)),
    # 栖枝守候
    ("watch_0",    dict(wing="folded", alert=True)),
    ("watch_1",    dict(wing="folded", alert=True, head_tilt=-4)),
    # 日光浴
    ("sun_0",      dict(wing="spread", fluff=True, eye_closed=True)),
    ("sun_1",      dict(wing="spread", fluff=True)),
    # 啄屏幕
    ("peck_0",     dict(wing="folded", look_down=True, head_jab=1.0, body_dy=-2)),
    ("peck_1",     dict(wing="folded")),
    # 蛋壳 + 死掉
    ("egg_0",      dict(egg_stage=0)),
    ("egg_1",      dict(egg_stage=1)),
    ("egg_2",      dict(egg_stage=2)),
    ("dead",       dict(wing="up", x_eye=True, tongue=True, mouth_open=True, hide_legs=True, rotate=180)),
    # 拉屎
    ("poop_0",     dict(wing="folded", butt_up=True, tail_wag=-5, sweat=True, body_dy=4)),
    ("poop_1",     dict(wing="folded", butt_up=True, tail_wag=5, sweat=True, body_dy=4)),
    # 躲雨(v1.5.0 天气批):收拢蓬毛站姿、头埋,偶尔探头;大雨/雷暴/预警用,栖窗/地面两用
    ("hide_0",     dict(wing="folded", fluff=True, look_down=True, eye_closed=True, body_dy=3)),
    ("hide_1",     dict(wing="folded", fluff=True, look_down=True, body_dy=3)),
    ("hide_2",     dict(wing="folded", fluff=True, head_raise_amt=8, body_dy=3)),
    # 抖水(雨停转晴/预警解除):happy 变体,快速左右抖;水珠是运行时粒子(Effects),不进帧
    ("shake_0",    dict(wing="folded", head_tilt=-5, tail_wag=-8, blush=True)),
    ("shake_1",    dict(wing="folded", body_dy=-4, blush=True)),
    ("shake_2",    dict(wing="folded", head_tilt=5, tail_wag=8, blush=True)),
    # 炸毛(v1.5.x):受惊蓬毛+瞪眼+小跳,再蓬毛回落
    ("puff_0",     dict(wing="folded", fluff=True, alert=True, mouth_open=True, body_dy=-3)),
    ("puff_1",     dict(wing="folded", fluff=True, alert=True)),
    # 寒颤(v1.5.x):蓬毛缩脖左右快速交替(冷天)
    ("shiver_0",   dict(wing="folded", fluff=True, head_tilt=-3, tail_wag=-4, body_dy=2)),
    ("shiver_1",   dict(wing="folded", fluff=True, head_tilt=3, tail_wag=4, body_dy=2)),
    # 觅食(v1.5.x):低头深啄 → 叼虫抬头 → 仰头吞咽
    ("forage_0",   dict(wing="folded", look_down=True, head_jab=1.0)),
    ("forage_1",   dict(wing="folded", head_raise_amt=6, worm_in_beak=True)),
    ("forage_2",   dict(wing="folded", head_up=True, mouth_open=True)),
]

# 访客鸟帧(v1.5.x):复用既有姿态,换访客调色板渲染(见 visitor_palette)
VISITOR_FRAMES = [
    ("visitor_idle_0",    dict(wing="folded", body_dy=0)),
    ("visitor_idle_1",    dict(wing="folded", body_dy=-3)),
    ("visitor_idle_blink", dict(wing="folded", eye_closed=True)),
    ("visitor_fly_1",     dict(wing="midup")),
    ("visitor_fly_2",     dict(wing="up")),
    ("visitor_fly_3",     dict(wing="middown")),
    ("visitor_sing_0",    dict(wing="folded", head_up=True, mouth_open=True)),
    ("visitor_sing_1",    dict(wing="midup",  head_up=True, mouth_open=True)),
]


# ── 命中掩码(Windows 壳的点击穿透)──
# "光标在不在鸟身上"在 Windows 上由 Rust 壳判定,它不解码 PNG,读的是这里的 hit.bin:
# 每个贴图序列一张 n×n 的"实体格"表(该序列各帧里 alpha > 16 的像素取并集,缩到 80×80,按位打包)。
# 格式:KFHIT1(6 字节)+ n(1 字节,每边格数)+ 条数(1 字节,按 kf-core `Anim` 的声明顺序)
#       + 条数 × ceil(n×n/8) 字节(每个序列从最高位起、一行接一行)。
# 解析在 windows/src-tauri/src/shell/input.rs;两边一起改。
HIT_GRID = 80
HIT_STATES = ["idle", "walk", "fly", "hover", "dive", "fly_fish", "eat", "sing", "watch", "sun",
              "sleep", "happy", "egg", "dead", "poop", "peck", "hide", "shake", "puff", "shiver", "forage"]
HIT_ALPHA = 16          # 与 PetView.hitTest / 旧版 hittest.ts 同阈值


def write_hit_masks(theme, sequences):
    from PIL import ImageChops
    n = HIT_GRID
    row_bits = n * n
    out = bytearray(b"KFHIT1" + bytes([n, len(HIT_STATES)]))
    solid_total = 0
    for state in HIT_STATES:
        union = Image.new("L", (n, n), 0)
        for frame in sequences[state]:
            img = Image.open(os.path.join(OUT_BASE, theme, frame + ".png")).convert("RGBA")
            mask = img.getchannel("A").point(lambda v: 255 if v > HIT_ALPHA else 0)
            # 缩成格子:格内只要有一个实体像素,平均下来就 > 0
            union = ImageChops.lighter(union, mask.resize((n, n), Image.Resampling.BOX))
        bits = bytearray((row_bits + 7) // 8)
        solid = 0
        for y in range(n):
            for x in range(n):
                if union.getpixel((x, y)) > 0:
                    i = y * n + x
                    bits[i >> 3] |= 0x80 >> (i & 7)
                    solid += 1
        solid_total += solid
        out += bits
    with open(os.path.join(OUT_BASE, theme, "hit.bin"), "wb") as f:
        f.write(out)
    print(f"  wrote {theme}/hit.bin({len(HIT_STATES)} 序列 × {n}×{n},实体格共 {solid_total})")
    return solid_total


def render_all_frames(theme, pal, post):
    print(f"=== 主题 {theme}({THEME_NAMES[theme]})===")
    for name, kw in FRAMES:
        render(name, theme, pal, post, **kw)
    # 访客鸟:同主题风格、访客调色板(另一只鸟)
    vpal = visitor_palette(pal)
    for name, kw in VISITOR_FRAMES:
        render(name, theme, vpal, post, **kw)

    # 阴影 + 树枝 + 特效
    render_shadow(theme)
    render_branch(theme, post, pal)
    render_effects(theme, pal, post)

    # 拉屎
    render("poop_0", theme, pal, post, wing="folded", butt_up=True, tail_wag=-5, sweat=True, body_dy=4)
    render("poop_1", theme, pal, post, wing="folded", butt_up=True, tail_wag=5, sweat=True, body_dy=4)

    # 序列(所有主题一致)
    seq = {
        "fps": {
            "idle": 4, "walk": 8, "fly": 10, "happy": 6, "sleep": 2,
            "dive": 8, "fly_fish": 10, "eat": 4, "sing": 6, "watch": 3,
            "sun": 3, "hover": 10, "egg": 4, "dead": 1, "poop": 6, "peck": 8,
            "hide": 3, "shake": 10,
            "puff": 6, "shiver": 10, "forage": 6,
            "visitor_idle": 4, "visitor_fly": 10, "visitor_sing": 6
        },
        "sequences": {
            "idle":     ["idle_0", "idle_1", "idle_0", "idle_blink"],
            "walk":     ["walk_0", "walk_1", "walk_2", "walk_3"],
            "fly":      ["fly_1", "fly_2", "fly_3", "fly_2"],
            "hover":    ["fly_1", "fly_2", "fly_1", "fly_3"],
            "happy":    ["happy_0", "happy_1", "happy_0", "happy_1"],
            "sleep":    ["sleep_0", "sleep_1"],
            "dive":     ["dive_0"],
            "fly_fish": ["fly_fish_1", "fly_fish_2", "fly_fish_3", "fly_fish_2"],
            "eat":      ["eat_0", "eat_0", "eat_1", "eat_2"],
            "sing":     ["sing_0", "sing_1"],
            "watch":    ["watch_0", "watch_1"],
            "sun":      ["sun_0", "sun_1"],
            "egg":      ["egg_0", "egg_0", "egg_1", "egg_1", "egg_2"],
            "dead":     ["dead"],
            "poop":     ["poop_0", "poop_1", "poop_0", "poop_1", "poop_0"],
            "peck":     ["peck_0", "peck_1"],
            # 躲雨:大部分时间埋头(闭眼/睁眼交替),偶尔探头张望
            "hide":     ["hide_0", "hide_0", "hide_1", "hide_0", "hide_2"],
            # 抖水:左右快速抖 + 中间小跳
            "shake":    ["shake_0", "shake_1", "shake_2", "shake_1"],
            # 炸毛:受惊蓬起再回落
            "puff":     ["puff_0", "puff_1"],
            # 寒颤:蓬毛缩脖左右抖
            "shiver":   ["shiver_0", "shiver_1", "shiver_0", "shiver_1"],
            # 觅食:啄两下 → 叼虫 → 吞
            "forage":   ["forage_0", "forage_0", "forage_1", "forage_2"],
            # 访客鸟(独立 overlay 播放器消费,不是本鸟状态)
            "visitor_idle": ["visitor_idle_0", "visitor_idle_1", "visitor_idle_0", "visitor_idle_blink"],
            "visitor_fly":  ["visitor_fly_1", "visitor_fly_2", "visitor_fly_3", "visitor_fly_2"],
            "visitor_sing": ["visitor_sing_0", "visitor_sing_1"]
        }
    }
    with open(os.path.join(OUT_BASE, theme, "sprites.json"), "w") as f:
        json.dump(seq, f, indent=2)
    print(f"  wrote {theme}/sprites.json")
    write_hit_masks(theme, seq["sequences"])

    # 检查图
    montage_for(theme, [
        ("idle", "idle_0"), ("walk", "walk_0"), ("fly", "fly_2"), ("happy", "happy_0"),
        ("dive", "dive_0"), ("eat0", "eat_0"), ("eat2", "eat_2"),
        ("sing", "sing_0"), ("watch", "watch_0"), ("sun", "sun_0"), ("peck", "peck_0"),
        ("egg0", "egg_0"), ("egg1", "egg_1"), ("egg2", "egg_2"), ("dead", "dead"),
        ("poop", "poop_0"), ("hide", "hide_0"), ("shake", "shake_0"),
        ("puff", "puff_0"), ("shiver", "shiver_0"), ("forage", "forage_1"),
        ("visitor", "visitor_idle_0"), ("visitorfly", "visitor_fly_2"),
        ("shadow", "shadow"), ("branch", "branch"),
    ])


# 评审 R6 防回归:任何主题漏覆盖 ink 已覆盖的键(道具/嘴腔类)→ 渲染期才炸,这里启动即拦
_cover_keys = set(THEME_PALETTES["ink"]) - {"TEAL", "TEAL_D", "ORANGE", "ORANGE_D", "WHITE",
    "BEAK", "BEAK_D", "BEAK_HI", "EYE", "LEG", "HEART", "ZCOLOR", "BELLY"}
for _t, _pal in THEME_PALETTES.items():
    if _t in ("flat", "clay", "pixel"):
        continue   # 这三主题走基础调色板/后处理,不做键覆盖
    _missing = _cover_keys - set(_pal)
    assert not _missing, f"主题 {_t} 漏覆盖道具/嘴腔色键(将 flat 残留进成品): {_missing}"

def mirror_to_windows():
    """把产物镜像到 windows/public/(Windows 端 vite 直接打包 public,资源是独立的一棵树)。
    之前靠手动拷贝,新增帧只进了 Resources、Win 侧缺帧(v1.5.0 hide/shake 实际踩到,
    手动同步靠不住就上脚本):拷 *.png(排除 dev 用的 contact.png)+ sprites.json +
    colors.json + peep wav;并做集合差清理——Win 树里源侧没有的帧直接删
    (评审 B5:历史孤儿 fly_0/fly_fish_0×6 主题 12 个文件曾随每个安装包分发)。"""
    import shutil
    dst_base = os.path.join(os.path.dirname(__file__), "..", "windows", "public")
    copied = 0
    for theme in THEME_NAMES:
        src = os.path.join(OUT_BASE, theme)
        dst = os.path.join(dst_base, "Sprites", theme)
        os.makedirs(dst, exist_ok=True)
        for f in os.listdir(src):
            if f == "contact.png":
                continue
            if f.endswith((".png", ".json")):
                s, d = os.path.join(src, f), os.path.join(dst, f)
                if (not os.path.exists(d)
                        or os.path.getmtime(s) > os.path.getmtime(d)):
                    shutil.copy2(s, d)
                    copied += 1
    for f in os.listdir(RES):
        if f.startswith("peep_") and f.endswith(".wav"):
            s, d = os.path.join(RES, f), os.path.join(dst_base, f)
            if not os.path.exists(d) or os.path.getmtime(s) > os.path.getmtime(d):
                shutil.copy2(s, d)
                copied += 1
    removed = 0
    for theme in THEME_NAMES:
        src = os.path.join(OUT_BASE, theme)
        dst = os.path.join(dst_base, "Sprites", theme)
        if not os.path.isdir(dst):
            continue
        keep = {f for f in os.listdir(src) if f != "contact.png"}
        for f in os.listdir(dst):
            if f not in keep:
                os.remove(os.path.join(dst, f))
                removed += 1
    print(f"  mirrored {copied} files -> windows/public/ (清理孤儿 {removed})")


def main(hit_only=False):
    os.makedirs(OUT_BASE, exist_ok=True)
    if hit_only:
        # 只重出命中掩码(帧没变、只是补掩码 / 掩码算法改了)
        for theme in THEME_NAMES:
            with open(os.path.join(OUT_BASE, theme, "sprites.json"), encoding="utf-8") as f:
                write_hit_masks(theme, json.load(f)["sequences"])
        return
    for theme in THEME_NAMES:
        pal = palette_for(theme)
        post = POSTPROCESSORS[theme]
        render_all_frames(theme, pal, post)
    print("全部主题渲染完成。")


def gen_colors():
    """每个主题导出 colors.json:特效(屎/zzz/音符/太阳/水花/裂纹)用色。
    评审 R8 单源化:全部由 _effect_palette 推导——与烘焙进特效 PNG 的颜色同源。
    此前这里是一套手写表,与 PNG 侧已互相矛盾(neon 音符品红vs橙、ink 太阳墨vs朱红)。
    格式:[r,g,b,a] 0-255。"""
    def theme_colors(theme):
        pal = palette_for(theme)
        ep = _effect_palette(theme, pal)
        def c(rgba): return [rgba[0], rgba[1], rgba[2], rgba[3]]
        dark = pal.get("BEAK_D", (13, 13, 13))
        crack_dark = [dark[0], dark[1], dark[2], 153]
        crack_light = c(pal["WHITE"])[:3] + [178]
        if theme == "ink":
            crack_light = [185, 180, 170, 150]   # 墨系亮纹用淡墨
        return {
            "poop_white": c(ep["poop_w"]), "poop_off": c(ep["poop_o"]), "poop_dark": c(ep["poop_d"]),
            "zzz_fill": c(ep["zzz_fill"]), "zzz_stroke": c(ep["zzz_stroke"]),
            "note": c(ep["note"]), "sun_ray": c(ep["sun_ray"]), "sun_disk": c(ep["sun_disk"]),
            "splash": c(ep["splash"]),
            "crack_dark": crack_dark, "crack_light": crack_light,
        }

    for theme in THEME_NAMES:
        out = os.path.join(OUT_BASE, theme, "colors.json")
        with open(out, "w") as f:
            json.dump(theme_colors(theme), f, indent=2)
        print(f"  wrote {theme}/colors.json")


def gen_peep():
    """生成翠鸟叫声 wav(不随主题变):模仿普通翠鸟(Alcedo atthis)真实鸣声。

    声学特征(权威声谱分析 + 真实录音 FFT 验证):
    - 类型:尖锐"犬吠哨"声(downslurred 下扫)
    - 频率范围:4900–6600 Hz(权威资料 fssbirding);真实录音单声 5900→6300 起步
    - 频率轮廓:**下扫**——高频起,线性/指数降到低频(不是升-降,也不是稳定!)
      真实测量:单声 6300→5900(轻扫 -400Hz);连发声 5000→3400(大扫 -1600Hz)
    - 单声时长:80–160ms;连发时每声 70-120ms,间隔 50-100ms
    - 音色:基频为主 + 弱谐波 + 微气流噪声;有轻微颤动

    4 种变体:0 高频单声下扫 / 1 双连发下扫 / 2 长下扫 / 3 急促三连下扫
    输出到 ../Resources/peep_*.wav。"""
    import random as _rnd
    sr = 44100

    def write_wav(path, samples):
        with wave.open(path, "w") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(sr)
            w.writeframes(struct.pack("<" + "h" * len(samples), *samples))

    def synth_note(dur, f_start, f_end, amp=0.4, vibrato=120, noise=0.05,
                   harmonics=(1.0, 0.18, 0.06), seed=42):
        """合成单个翠鸟下扫叫声。
        f_start→f_end:从高频线性降到低频(downslurred)。
        vibrato:叠加的颤动幅度(Hz);noise:气流噪声比例;harmonics:基频+谐波。"""
        n = int(sr * dur)
        out = [0.0] * n
        rnd = _rnd.Random(seed)
        # 颤动序列(阻尼随机游走)
        vib_seq = []
        v = 0.0
        for i in range(n):
            v += rnd.uniform(-1, 1) * vibrato * 0.15
            v *= 0.85
            v = max(-vibrato, min(vibrato, v))
            vib_seq.append(v)
        for hi, hw in enumerate(harmonics, start=1):
            phase = 0.0
            for i in range(n):
                p = i / n
                # 下扫轮廓:线性从 f_start 降到 f_end(翠鸟特征)
                f = f_start + (f_end - f_start) * p
                f += vib_seq[i]        # 叠颤动
                f *= hi                # 谐波倍频
                phase += 2 * math.pi * f / sr
                # 包络:快速起 + 平顶 + 快速落
                if p < 0.06:
                    env = p / 0.06
                elif p > 0.88:
                    env = max(0, (1 - p) / 0.12)
                else:
                    env = 1.0
                out[i] += hw * env * math.sin(phase)
        # 气流噪声
        if noise > 0:
            prev = 0.0
            for i in range(n):
                p = i / n
                env = 1.0 if 0.06 <= p <= 0.88 else (p / 0.06 if p < 0.06 else max(0, (1 - p) / 0.12))
                white = rnd.uniform(-1, 1)
                out[i] += noise * env * (white - prev)
                prev = white
        return [int(max(-1, min(1, v * amp)) * 32767) for v in out]

    def silence(dur):
        return [0] * int(sr * dur)

    def concat(*chunks):
        r = []
        for c in chunks:
            r.extend(c)
        return r

    base = os.path.join(RES)

    # 0 高频单声下扫:6300→5900Hz(真实叫声2,经典 pee-eep)
    write_wav(os.path.join(base, "peep_0.wav"),
              synth_note(0.14, f_start=6300, f_end=5900, amp=0.42, vibrato=150, noise=0.05, seed=7))

    # 1 双连发下扫:两声,第二声起点更高(真实连发段)
    a = synth_note(0.10, f_start=5000, f_end=3400, amp=0.40, vibrato=140, noise=0.05, seed=11)
    b = synth_note(0.11, f_start=5300, f_end=3500, amp=0.40, vibrato=150, noise=0.05, seed=13)
    write_wav(os.path.join(base, "peep_1.wav"), concat(a, silence(0.08), b))

    # 2 长下扫:5000→3000Hz(大幅下滑,警告/兴奋)
    write_wav(os.path.join(base, "peep_2.wav"),
              synth_note(0.18, f_start=5000, f_end=3000, amp=0.44, vibrato=100, noise=0.06, seed=23))

    # 3 急促三连下扫(受惊/激动,每声短)
    x = synth_note(0.07, f_start=4900, f_end=3000, amp=0.38, vibrato=120, noise=0.06, seed=31)
    y = synth_note(0.07, f_start=5100, f_end=3200, amp=0.38, vibrato=120, noise=0.06, seed=37)
    z = synth_note(0.08, f_start=5300, f_end=3400, amp=0.38, vibrato=130, noise=0.06, seed=41)
    write_wav(os.path.join(base, "peep_3.wav"), concat(x, silence(0.06), y, silence(0.06), z))

    print("  wrote peep_0..3.wav (翠鸟下扫叫声, 基于真实声谱)")



if __name__ == "__main__":
    import sys
    hit_only = "--hit-only" in sys.argv[1:]
    main(hit_only=hit_only)
    if not hit_only:
        gen_colors()
        gen_peep()
    mirror_to_windows()   # 评审 B4:最后一步——colors.json/peep wav 落盘后再镜像,否则 Win 树拿上一代
