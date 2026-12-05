"""Exercise Enter and live page scale on a real browser with an isolated project."""

import argparse
import ctypes as C
from ctypes import wintypes as W
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
from threading import Thread

from desktop_controls import click_control, client_point, control, key, repo
from desktop_probe import mouse, quit_app, u, wait, window_for
from project_fixture import write_project

HTML = b"""<!doctype html><body>page scale<script>
let last;
setInterval(() => {
  let s = JSON.stringify([innerWidth, innerHeight, devicePixelRatio]);
  if(s !== last){last=s; fetch('/report', {method:'POST', body:s})}
}, 30);
</script>"""


def check(engine):
    sizes = []

    class Server(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(HTML)

        def do_POST(self):
            sizes.append(
                json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            )
            self.send_response(204)
            self.end_headers()

        def log_message(self, *args):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
    Thread(target=server.serve_forever, daemon=True).start()
    cursor = W.POINT()
    u.GetCursorPos(C.byref(cursor))
    previous = u.GetForegroundWindow()
    try:
        with tempfile.TemporaryDirectory(
            prefix="url2spout-scale-", ignore_cleanup_errors=True
        ) as path:
            project = write_project(
                Path(path),
                [
                    dict(
                        label="Scale source",
                        name=f"Scale-{os.getpid()}",
                        address=f"http://127.0.0.1:{server.server_port}/",
                        css="",
                        canvas=dict(width=960, height=540, fps=24, scale=1),
                    )
                ],
                [1],
            )
            app = repo / f"target/{engine}-verification/url2spout.exe"
            proc = subprocess.Popen(
                [app], cwd=app.parent, env=dict(os.environ, URL2SPOUT_PROFILE=path)
            )
            try:
                hwnd = wait(lambda: window_for(proc.pid), 60)
                u.ShowWindow(hwnd, 9)
                u.SetForegroundWindow(hwnd)
                wait(lambda: u.GetForegroundWindow() == hwnd)
                wait(lambda: sizes and sizes[-1] == [960, 540, 1], 40)
                dpi = u.GetDpiForWindow(hwnd) / 96

                def field(name):
                    x, y = client_point(hwnd, control(hwnd, name, "Text"))
                    return x, y + round(21 * dpi)

                def enter(name, codes):
                    x, y = field(name)
                    for msg in [0x200, 0x201, 0x202]:
                        mouse(hwnd, msg, x, y)
                    key(hwnd, 65, ctrl=True)
                    for c in codes:
                        key(hwnd, c)
                    key(hwnd, 13)

                enter("Display name", [ord(c) for c in "EDITED"])
                control(hwnd, "edited", "Button")
                enter("Width", [ord(c) for c in "800"])
                wait(lambda: sizes[-1] == [800, 540, 1])
                control(hwnd, "800 × 540   ·   24 fps", "Text")
                x, y = field("Page scale")
                for msg in [0x200, 0x201]:
                    mouse(hwnd, msg, x, y)
                try:
                    mouse(hwnd, 0x200, x + round(12 * dpi), y)
                    first = wait(lambda: sizes[-1] if sizes[-1][2] > 1.01 else None)
                    mouse(hwnd, 0x200, x + round(22 * dpi), y)
                    second = wait(
                        lambda: sizes[-1] if sizes[-1][2] > first[2] else None
                    )
                    assert abs(second[0] * second[2] - 800) < 4
                finally:
                    mouse(hwnd, 0x202, x + round(22 * dpi), y)
                click_control(hwnd, "Undo", "Button")
                wait(lambda: sizes[-1] == [800, 540, 1])
                control(hwnd, "edited", "Button")
                click_control(hwnd, "Redo", "Button")
                wait(lambda: sizes[-1][2] == second[2])
                # An in-progress numeric text edit also reflows the live page.
                # Esc restores the prior scale and leaves the undo stack intact.
                x, y = field("Page scale")
                for msg in [0x200, 0x201, 0x202]:
                    mouse(hwnd, msg, x, y)
                key(hwnd, 65, ctrl=True)
                key(hwnd, ord("2"))
                wait(lambda: sizes[-1] == [400, 270, 2])
                key(hwnd, 27)
                wait(lambda: sizes[-1][2] == second[2])
                click_control(hwnd, "Save project", "Button")
                wait(
                    lambda: (
                        json.loads(project.read_text(encoding="utf8"))["sources"][0][
                            "canvas"
                        ]["scale"]
                        > 1
                    )
                )
                saved = json.loads(project.read_text(encoding="utf8"))["sources"][0]
                assert saved["canvas"]["width"] == 800 and saved["label"] == "edited"
                print(
                    f"PASS {engine}: Enter applied label and width; while held the page reported {first} then {second}; one undo restored scale only; redo and save passed",
                    flush=True,
                )
                quit_app(proc.pid)
                proc.wait(12)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait(12)
    finally:
        server.shutdown()
        server.server_close()
        u.SetCursorPos(cursor.x, cursor.y)
        if previous and u.IsWindow(previous):
            u.SetForegroundWindow(previous)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("engines", nargs="*")
    for engine in p.parse_args().engines or ["webview2", "cef"]:
        check(engine)
