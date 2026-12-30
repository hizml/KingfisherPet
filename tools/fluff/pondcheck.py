#!/usr/bin/env python3
"""普通捕鱼几何采样。只读 Swift、Canvas 路径和帧，可选验收应用内 PNG。"""
import argparse
from pathlib import Path
import re

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
mac = (ROOT / 'Sources/KingfisherPetCore/FishingPond.swift').read_text()
web = (ROOT / 'windows/poop.html').read_text().split('function showPond', 1)[1]
web = web.split('function draw(ms)', 1)[1].split('g.closePath()', 1)[0]


def points(code, name):
    rows = re.findall(name + r'\((.+)\)', code)
    return np.array([[float(n) for n in re.findall(r'(?<![A-Za-z])-?\d+(?:\.\d+)?', row)] for row in rows])


def curve(anchor, segments):
    """Convert the two cubic halves into sampled rear and near edges."""
    assert segments.shape == (4, 6)
    u = np.linspace(0, 1, 1001)[:, None]
    samples = []
    for x1, y1, x2, y2, x3, y3 in segments:
        row = ((1-u)**3 * anchor + 3*(1-u)**2*u * [x1, y1]
               + 3*(1-u)*u**2 * [x2, y2] + u**3 * [x3, y3])
        samples.append(row)
        anchor = row[-1]
    return np.vstack(samples[:2]), np.vstack(samples[2:])[::-1]


def sample():
    center = points(mac, r'center = CGPoint')[0]
    left, bottom, width, height = points(mac, r'pool\.frame = CGRect')[0]
    hit = center - [left, bottom]
    # AppKit 为左下角原点，WebView 为左上角。换算到以喙尖为原点的同一坐标。
    start = points(mac, r'edge\.move')[0]
    segments = points(mac, r'edge\.addCurve')[:, [2, 3, 4, 5, 0, 1]]
    start = (start-hit) * [1, -1]
    segments = (segments-np.tile(hit, 3)) * np.tile([1, -1], 3)
    assert np.array_equal(start, points(web, r'g\.moveTo')[0])
    assert np.array_equal(segments, points(web, r'g\.bezierCurveTo'))
    rear, near = curve(start, segments)
    top = 19 - rear[:, 1].min()
    base = 19 - near[:, 1].max()
    assert width == 156 and height == 26 and 29 <= top <= 31 and 3 <= base <= 5
    print(f'Pond edges above work area bottom: rear {top:.2f}, near {base:.2f} logical points')

    # 在每个毫秒对比 Mac 29 个关键帧间的插值和 Windows 连续游动。
    u = np.linspace(0, 1, 1121)
    keys = np.linspace(0, 1, 29)
    def swim(t):
        return np.array([-40*(1-t*t*(3-2*t)), (2+np.sin(t*9)*1.4)*(1-t)])
    web_xy = swim(u)
    mac_xy = np.array([np.interp(u, keys, values) for values in swim(keys)])
    diff = np.max(np.abs(web_xy - mac_xy))
    assert diff < 0.1
    def clearance(x, y):
        above = y - np.interp(x, *rear.T)
        below = np.interp(x, *near.T) - y
        return min(above.min(), below.min())
    margin = np.inf
    for platform, xy in [('Mac', mac_xy), ('Windows', web_xy)]:
        x, y = xy
        assert x[-1] == 0 and y[-1] == 0
        turn = 0 if platform == 'Mac' else -.15 + .12*np.sin(u*1.12*8)
        for direction in [-1, 1]:
            # 鱼背、腹部及头尾的轮廓都应在前后岸之间。尾鳍另有池面裁剪。
            for theta in np.linspace(0, 2*np.pi, 65):
                dx, dy = 11*np.cos(theta), 5*np.sin(theta)
                xx = direction*(x+dx*np.cos(turn)-dy*np.sin(turn))
                yy = y+dx*np.sin(turn)+dy*np.cos(turn)
                margin = min(margin, clearance(xx, yy))
    assert margin > 1, margin
    print(f'1121 samples per direction per platform. Body margin {margin:.2f}, max drift {diff:.3f}')
    # 直接从末帧的深色、不透明喙尖估计碰撞点。
    art = ROOT / 'Resources/Sprites/fluff/dive_8.png'
    rgba = np.asarray(Image.open(art).convert('RGBA'))
    yy, xx = np.where((rgba[:, :, 3] > 90) & (rgba[:, :, :3].max(axis=2) < 130))
    tip = (xx[yy.argmax()] / 2, yy.max() / 2)
    assert abs(tip[0]-40) <= 5 and abs(tip[1]-122) <= 1, tip
    print(f'Final dive frame tip {tip[0]:.1f}, {tip[1]:.1f} on 160-point canvas')


def verify_windows(path):
    rgba = np.asarray(Image.open(path).convert('RGBA'))
    scale = rgba.shape[1] / 184
    assert abs(rgba.shape[0]/scale-124) < 1
    y, x = np.where(rgba[:, :, 3] > 40)
    bounds = (x.max()+1-x.min())/scale, (y.max()+1-y.min())/scale
    near = 126 - (y.max()+1)/scale
    assert 154 <= bounds[0] <= 160 and 25 <= bounds[1] <= 30 and 2 <= near <= 5
    print(f'Windows raw pond {bounds[0]:.2f} x {bounds[1]:.2f}, near {near:.2f} @ {scale:.2f}x')


def verify_mac(folder):
    log = (folder/'kf_debug.log').read_text()
    assert 'TEST scene_fish PASS' in log and 'SCENE WATER' in log
    assert 'SCENE PHOTO contact frame=dive_8' in log
    for label in ('hover', 'dive'):
        rgba = np.asarray(Image.open(folder/f'scene_fish-{label}.png').convert('RGBA'), float)
        # 合成图从舞台底再加 8 点留白，舞台底高于工作区底边 2 点。
        r, g, b = rgba[-65:, :, :3].transpose(2, 0, 1)
        y, x = np.where((g-r > 35) & (b-r > 25) & (g > 135))
        w, h = x.max()+1-x.min(), y.max()+1-y.min()
        near = 65 - (y.max()+1) - 8 + 2
        assert 153 <= w <= 159 and 24 <= h <= 29 and 2 <= near <= 6, (label, w, h, near)
        print(f'Mac {label}: {w} x {h}, near {near}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mac', type=Path, help='scene_fish directory')
    parser.add_argument('--windows', type=Path, help='Transparent RGBA pond capture before impact')
    args = parser.parse_args()
    sample()
    if args.mac:
        verify_mac(args.mac)
    if args.windows:
        verify_windows(args.windows)
