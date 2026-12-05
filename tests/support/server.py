"""Loopback-only overlay fixtures for exercising Chromium's persistent profile."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sys
import threading

directory = Path(sys.argv[1])
lock = threading.Lock()
assets = 0
class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        global assets
        if self.path == "/asset.js":
            with lock:
                assets += 1
                (directory / "asset-count").write_text(str(assets))
            data, kind, cache = b"window.loaded=true", "text/javascript", "public, max-age=3600"
        elif self.path == "/navigation":
            # Animate away from the green sample so both receiver staging buffers update.
            data = (b"<style>main{position:fixed;inset:0;background:lime}"
                    b"b{position:fixed;left:64px;top:0;width:16px;height:16px}</style><main></main><b></b>"
                    b"<script>const marker=document.querySelector('b');"
                    b"function tick(time=0){marker.style.background=Math.floor(time/100)%2?'red':'blue';"
                    b"requestAnimationFrame(tick)}tick()</script>")
            kind, cache = "text/html", "no-store"
        elif self.path == "/responsive":
            data = (Path(__file__).parents[1] / "fixtures" / "responsive.html").read_bytes()
            kind, cache = "text/html", "no-store"
        elif self.path in ("/viewport/500","/viewport/800"):
            (directory / ("viewport-" + self.path.rsplit("/",1)[1])).touch()
            data, kind, cache = b"", "text/plain", "no-store"
        elif self.path == "/counter":
            data = (Path(__file__).parents[1] / "fixtures" / "counter.html").read_bytes()
            kind, cache = "text/html", "no-store"
        elif self.path in ("/seed", "/check"):
            js = "document.cookie='overlay=1; Max-Age=3600; Path=/';localStorage.setItem('overlay','1');" if self.path == "/seed" else ""
            data = ("<!doctype html><style>html,body{margin:0}main{position:fixed;inset:0}</style>"
                    "<main></main><script src='/asset.js'></script><script>" + js +
                    "document.querySelector('main').style.background=(window.loaded&&document.cookie.includes('overlay=1')"
                    "&&localStorage.getItem('overlay')==='1')?'lime':'red';</script>").encode()
            kind, cache = "text/html", "no-store"
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type",kind)
        self.send_header("Cache-Control",cache)
        self.send_header("Content-Length",str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    def log_message(self,*args):
        pass

server = ThreadingHTTPServer(("127.0.0.1",0), Handler)
(directory/"origin").write_text(f"http://127.0.0.1:{server.server_port}")
server.serve_forever()
