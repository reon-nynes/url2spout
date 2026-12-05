"""Pointer interaction checks using foreground Windows input and a loopback page."""

import ctypes as C
from ctypes import wintypes as W
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from threading import Thread

from desktop_controls import click_control, control, elements, key, repo
from desktop_probe import capture, mouse, quit_app, u, wait, window_for
from project_fixture import write_project


def swatch(hwnd, rgb):
    w, h, pixels = capture(hwnd)
    pattern = re.compile(
        b"(?:" + re.escape(bytes(reversed(rgb))) + b".){8,}", re.DOTALL
    )
    rows = []
    for y in range(h):
        matches = [
            m
            for m in pattern.finditer(pixels[y * w * 4 : (y + 1) * w * 4])
            if m.start() % 4 == 0
        ]
        if matches:
            rows.append((matches[0].start() // 4, y, matches[-1].end() // 4 - 1))
    if rows:
        return min(r[0] for r in rows), rows[0][1], max(r[2] for r in rows), rows[-1][1]


def exercise_pointer(engine, profile):
    from test_output_tools import screenshot

    paste_profile = profile / "paste"
    paste_profile.mkdir()
    records = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.end_headers()
            self.wfile.write((repo / "tests/fixtures/pointer.html").read_bytes())

        def do_POST(self):
            record = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            records.append(record)
            if record["source"] == "/paste":
                if record["type"] == "ready":
                    (paste_profile / "paste-ready").touch()
                if (
                    record["type"] == "input"
                    and record["value"] == '水 · "Ω"'
                    and record["trusted"]
                ):
                    (paste_profile / "paste-received").touch()
            self.send_response(204)
            self.end_headers()

        def log_message(self, *args):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    Thread(target=server.serve_forever, daemon=True).start()
    app = repo / f"target/{engine}-verification/url2spout.exe"
    env = dict(os.environ, URL2SPOUT_PROFILE=str(profile))
    sender = f"PointerQA-{engine}-{os.getpid()}"
    source = dict(
        label="Interactive overlay",
        name=sender,
        address=f"http://127.0.0.1:{server.server_port}/one",
        css="",
        canvas=dict(width=960, height=540, fps=30, scale=1.5),
        stream_size=dict(width=640, height=480),
        sizes_linked=False,
    )
    other = dict(
        source,
        id=2,
        label="Second overlay",
        name=sender + "-other",
        address=f"http://127.0.0.1:{server.server_port}/two",
    )
    project = write_project(profile, [source, other], [2])
    original = project.read_bytes()
    saved_cursor = W.POINT()
    u.GetCursorPos(C.byref(saved_cursor))
    old_hwnd = u.GetForegroundWindow()
    proc = None
    try:
        proc = subprocess.Popen([app], cwd=app.parent, env=env)
        hwnd = wait(lambda: window_for(proc.pid), 60)
        u.ShowWindow(hwnd, 9)
        u.SetForegroundWindow(hwnd)
        wait(lambda: u.GetForegroundWindow() == hwnd)

        def click(label):
            return click_control(hwnd, label)

        def point(rgb):
            x, y, r, b = wait(lambda: swatch(hwnd, rgb))
            return ((x + r) // 2, (y + b) // 2)

        def at(p):
            for msg in (0x200, 0x201, 0x202):
                mouse(hwnd, msg, *p)

        def seen(t, **props):
            return wait(
                lambda: next(
                    (
                        r
                        for r in reversed(records)
                        if r["type"] == t
                        and all(r.get(k) == v for k, v in props.items())
                    ),
                    None,
                )
            )

        def receiver(phase):
            subprocess.run(
                [app.parent / "receiver.exe", sender, phase],
                env=env,
                check=True,
                timeout=15,
            )

        def guarded_pointer(flags, wheel=0):
            p = W.POINT()
            u.GetCursorPos(C.byref(p))
            assert u.GetForegroundWindow() == hwnd and u.WindowFromPoint(p) == hwnd
            u.mouse_event(flags, 0, 0, wheel, 0)

        def key_down(code):
            assert u.GetForegroundWindow() == hwnd
            u.keybd_event(code, 0, 0, 0)

        click("Start output")  # The application now has an undoable Start entry.
        seen("ready", viewport=[640, 360])
        receiver("dual-pointer-before")
        purple = (124, 34, 186)
        teal = (12, 86, 114)
        p = point(purple)
        at(p)
        mouse(hwnd, 0x200, *p)
        guarded_pointer(0x800, 6 * 120)
        control(hwnd, "200%")
        mouse(hwnd, 0x201, *p)
        mouse(hwnd, 0x200, p[0] + 32, p[1] + 17)
        mouse(hwnd, 0x202, p[0] + 32, p[1] + 17)
        assert all(r["type"] == "ready" for r in records), records
        click("Pointer")
        assert not any(e["name"] == "Interacting with page" for e in elements(hwnd))
        click("Stream output")
        click("Browser output")
        receiver("dual-pointer-active")
        at(point(purple))
        hit = seen("click", target="action", trusted=True)
        assert (
            abs(hit["x"] - hit["actionCenter"][0]) <= 2
            and abs(hit["y"] - hit["actionCenter"][1]) <= 2
        ), hit
        receiver("dual-clicked")
        twice = point((126, 72, 24))
        mouse(hwnd, 0x200, *twice)
        for message in (0x201, 0x202, 0x201, 0x202):
            mouse(hwnd, message, *twice, settle=False)
        seen("activated-twice", target="twice", trusted=True)
        at(point(teal))
        key(hwnd, 65)
        key(hwnd, 66)
        seen("input", value="ab")
        key(hwnd, 8)
        seen("input", value="a")
        key(hwnd, 90, ctrl=True)
        seen("keydown", key="z", ctrl=True)
        wait(lambda: records[-1]["value"] == "ab")
        control(hwnd, "Stop output")
        x, y = point(teal)
        mouse(hwnd, 0x201, x, y)
        mouse(hwnd, 0x200, x + 30, y + 12)
        mouse(hwnd, 0x202, x + 30, y + 12)
        seen("drag", buttons=1)
        seen("mouseup", target="entry")
        guarded_pointer(0x800, -120)
        seen("wheel", trusted=True)
        wait(lambda: any(r["type"] == "scroll" and r["scrollY"] > 0 for r in records))
        control(hwnd, "200%")
        # Keep a key and a secondary button down while physically selecting
        # another live source. The app's primary click must win over the page.
        at(point(teal))
        x, y = point(teal)
        mouse(hwnd, 0x200, x, y)
        key_down(39)
        try:
            guarded_pointer(8)
            seen("mousedown", source="/one", buttons=2)
            click_control(hwnd, "Second overlay", "Button")
            control(hwnd, "Second overlay", "Text")
            seen("keyup", source="/one", key="ArrowRight")
            seen("mouseup", source="/one", buttons=0, button=2)
        finally:
            u.mouse_event(16, 0, 0, 0, 0)
            u.keybd_event(39, 0, 2, 0)
        assert all(r["type"] == "ready" for r in records if r["source"] == "/two")
        # Repeated Ctrl+Z while still physically down must reach neither app
        # history (which would stop the first source) nor its newly focused form.
        at(point(teal))
        key_down(17)
        try:
            key_down(90)
            seen("keydown", source="/two", key="z", ctrl=True)
            click_control(hwnd, "Interactive overlay", "Button")
            control(hwnd, "Interactive overlay", "Text")
            key_down(90)
            receiver("dual-clicked")
            at(point(teal))
            n = len(records)
            key_down(90)
        finally:
            u.keybd_event(90, 0, 2, 0)
            u.keybd_event(17, 0, 2, 0)
        key(hwnd, 36)
        seen("keydown", source="/one", key="Home")
        assert not any(
            r["type"] == "keydown" and r.get("key") == "z" for r in records[n:]
        ), records[n:]
        # A minimize/focus loss must release while the real key/button are still held.
        at(point(teal))
        n = len(records)
        key_down(37)
        try:
            guarded_pointer(8)
            wait(
                lambda: any(
                    r["type"] == "mousedown" and r.get("buttons") == 2
                    for r in records[n:]
                )
            )
            u.ShowWindow(hwnd, 6)
            wait(
                lambda: any(
                    r["type"] == "keyup" and r.get("key") == "ArrowLeft"
                    for r in records[n:]
                )
            )
            wait(
                lambda: any(
                    r["type"] == "mouseup" and r.get("button") == 2 for r in records[n:]
                )
            )
        finally:
            u.ShowWindow(hwnd, 9)
            u.SetForegroundWindow(hwnd)
            wait(lambda: u.GetForegroundWindow() == hwnd)
            u.mouse_event(16, 0, 0, 0, 0)
            u.keybd_event(37, 0, 2, 0)
        key(hwnd, 27)
        click("Fit view")
        control(hwnd, "100%")
        click("Pointer")
        assert not any(e["name"] == "Interacting with page" for e in elements(hwnd))
        screenshot(hwnd, repo / f"target/o4-{engine}-pointer.png")
        before = len([r for r in records if r["type"] == "mousedown"])
        left, top, _, _ = wait(lambda: swatch(hwnd, (0, 255, 255)))
        mouse(hwnd, 0x200, left, top)
        mouse(hwnd, 0x201, left, top)
        try:
            mouse(hwnd, 0x200, left + 18, top + 13)
        finally:
            mouse(hwnd, 0x202, left + 18, top + 13)
        control(hwnd, project.name + " *")
        assert len([r for r in records if r["type"] == "mousedown"]) == before
        click("Undo")
        control(hwnd, project.name)
        assert project.read_bytes() == original
        quit_app(proc.pid)
        proc.wait(15)
        paste_env = dict(
            env,
            URL2SPOUT_PROFILE=str(paste_profile),
            URL2SPOUT_CASE="PointerPaste",
            URL2SPOUT_TEST_FILE=f"http://127.0.0.1:{server.server_port}/paste",
            URL2SPOUT_TEST_NAME=sender + "-paste",
        )
        paste_run = subprocess.run([app], cwd=app.parent, env=paste_env, timeout=65)
        if paste_run.returncode:
            failure = paste_profile / "failure"
            raise AssertionError(
                failure.read_text()
                if failure.exists()
                else f"Paste host exited {paste_run.returncode}"
            )
        assert (
            len(
                [r for r in records if r["source"] == "/paste" and r["type"] == "input"]
            )
            == 1
        )
        print(
            f"PASS {engine}: CSS target {hit['x']},{hit['y']}, trusted click/drag/key/wheel, form undo, Unicode insertion, held input on switch/minimize, corner takeover, identical Spout pixels across tool switch",
            flush=True,
        )
    finally:
        if proc is not None and proc.poll() is None:
            if "hwnd" in locals() and hwnd == u.GetForegroundWindow():
                screenshot(hwnd, repo / f"target/o4-{engine}-failure.png")
            proc.terminate()
            proc.wait(15)
        (repo / f"target/o4-{engine}-events.json").write_text(
            json.dumps(records, indent=2)
        )
        server.shutdown()
        server.server_close()
        u.SetCursorPos(saved_cursor.x, saved_cursor.y)
        if old_hwnd and u.IsWindow(old_hwnd):
            u.SetForegroundWindow(old_hwnd)


if __name__ == "__main__":
    for engine in sys.argv[1:] or ["webview2", "cef"]:
        with tempfile.TemporaryDirectory(
            prefix="url2spout-pointer-", ignore_cleanup_errors=True
        ) as tmp:
            exercise_pointer(engine, Path(tmp))
