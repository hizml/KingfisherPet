#!/usr/bin/env python3
"""渲染冒烟的两个小零件(tools/render_smoke.sh 调用;也可以手动跑)。

  serve <端口> <dist 目录>   带桩的静态服务器:根目录是 dist,在被测页面的 <head> 里
                             注入 tools/render_smoke_stub.js——headless Chrome 里没有 Tauri,桩让页面以为自己在
  check <页面>               读 <pre id="kf-report"> 里的那一行 JSON(标准输入),逐项判定;有一项不过就退出码 1

页面自己交的报告长什么样见 render_smoke_stub.js。
"""

import html
import json
import sys
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
STUB = HERE / "render_smoke_stub.js"
STUB_URL = "/__kf_stub.js"
# Settings and update run in local preview. The other pages get mocked IPC.
STUBBED = {"/index.html", "/poop.html", "/crack.html", "/panel.html", "/settings.html", "/update.html"}


def serve(port: int, dist: Path, port_file=None) -> None:
    class Handler(SimpleHTTPRequestHandler):
        def __init__(self, *a, **kw):
            super().__init__(*a, directory=str(dist), **kw)

        def end_headers(self):
            self.send_header("Content-Security-Policy", "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; base-uri 'none'")
            super().end_headers()

        def log_message(self, *_a):
            pass

        def _send(self, body: bytes, ctype: str):
            self.send_response(200)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = self.path.split("?", 1)[0]
            if path == STUB_URL:
                return self._send(STUB.read_bytes(), "application/javascript; charset=utf-8")
            if path in STUBBED or path == "/":
                page = dist / ("index.html" if path == "/" else path.lstrip("/"))
                doc = page.read_text(encoding="utf-8")
                tag = f'<script src="{STUB_URL}"></script>'
                if doc.count("<head>") != 1:
                    raise SystemExit(f"渲染冒烟:{page.name} 里找不到唯一的 <head>,桩注不进去")
                return self._send(doc.replace("<head>", "<head>" + tag, 1).encode("utf-8"), "text/html; charset=utf-8")
            return super().do_GET()

    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    if port_file:
        Path(port_file).write_text(str(server.server_address[1]), encoding="ascii")
    server.serve_forever()


def check(page: str) -> int:
    raw = sys.stdin.read().strip()
    try:
        r = json.loads(html.unescape(raw))
    except ValueError:
        print(f"::error::渲染冒烟:{page} 的报告不是 JSON(截断了?):{raw[:200]}")
        return 1
    bad = 0
    if not r.get("checks"):
        print("::error::渲染冒烟:缺少测试结果")
        return 1
    if r.get("page") != page:
        print(f"::error::渲染冒烟:报告是 {r.get('page')!r} 的,不是 {page!r}")
        bad += 1
    for c in r.get("checks", []):
        if not c["ok"]:
            print(f"::error::渲染冒烟:{page} {c['name']}" + (f" —— {c['detail']}" if c.get("detail") else ""))
            bad += 1
    for e in r.get("errors", []):
        print(f"::error::渲染冒烟:{page} 抛错:{e}")
        bad += 1
    for u in r.get("unknown", []):
        print(f"::error::渲染冒烟:{page} 调了没准备返回值的命令:{u}(桩要跟着 Rust 的新命令补)")
        bad += 1
    if not bad:
        print(f"OK {page}({len(r.get('checks', []))} 项:初始化 / 监听 / 事件处理 / 零抛错)")
    return 1 if bad else 0


def main(argv: list[str]) -> int:
    if len(argv) in (4, 5) and argv[1] == "serve":
        serve(int(argv[2]), Path(argv[3]).resolve(), argv[4] if len(argv) == 5 else None)
        return 0
    if len(argv) == 3 and argv[1] == "check":
        return check(argv[2])
    print(__doc__)
    return 2


if __name__ == "__main__":
    # Windows 上 Python 的标准输入输出默认不是 UTF-8( runner 上是 cp1252):读报告、打印带中文的结论都会炸——
    # 2026-12-25 第一次上 CI 就死在打印"通过"那一行(页面其实都过了)。三个流一律按 UTF-8 走,坏字节替换不抛
    for stream in (sys.stdin, sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")
    threading.excepthook = lambda a: None   # 客户端提前断开是常事(Chrome 丢弃预加载),不刷屏
    sys.exit(main(sys.argv))
