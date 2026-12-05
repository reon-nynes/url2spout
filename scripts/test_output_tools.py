"""Physical Main, Pointer and persistence checks with an independent Spout receiver."""

import ctypes as C
from ctypes import wintypes as W
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
from threading import Lock, Thread
from uuid import uuid4
import zlib

from desktop_controls import (
    click_control,
    client_point,
    control,
    elements,
    file_choice,
    key,
    repo,
)
from desktop_probe import (
    capture,
    mouse,
    performance_counter,
    quit_app,
    u,
    wait,
    window_for,
)
from project_fixture import write_project


def screenshot(hwnd, path):
    w, h, raw = capture(hwnd)
    rgb = bytearray(w * h * 3)
    for dest, src in enumerate([2, 1, 0]):
        rgb[dest::3] = raw[src::4]
    pixels = b"".join(b"\0" + rgb[y * w * 3 : (y + 1) * w * 3] for y in range(h))

    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data))
        )

    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(pixels, 6))
        + chunk(b"IEND", b"")
    )


def red_bounds(hwnd):
    # Ignore any isolated UI pixel matching the responsive fixture's red swatch.
    w, h, raw = capture(hwnd)
    rows = []
    for y in range(h):
        row = raw[y * w * 4 : (y + 1) * w * 4]
        m = re.search(rb"(?:\x00\x00\xff.){12,}", row, re.DOTALL)
        if m and m.start() % 4 == 0:
            rows.append((m.start() // 4, y, m.end() // 4 - 1))
    if rows:
        return min(v[0] for v in rows), rows[0][1], max(v[2] for v in rows), rows[-1][1]


class PageObserver:
    def __init__(self):
        self.records = []
        self.lock = Lock()
        self.session = self.token = self.reply = None
        self.generation = 0

    def new_document(self):
        with self.lock:
            self.session = uuid4().hex
            self.generation += 1
            return self.session

    def report(self, record):
        with self.lock:
            if record["session"] != self.session:
                # An old or overlapping page must never regain ownership by
                # delivering a queued HTTP request after a newer document.
                self.generation += 1
                return ""
            self.records.append(record)
            if self.token and record.get("challenge") == self.token:
                self.reply = (record["width"], record["height"])
            return self.token or ""

    def pin(self, session):
        with self.lock:
            assert self.session == session, "page changed before attaching receiver"
            return self.generation

    def _check(self, generation):
        assert self.generation == generation, "page instance changed during observation"

    def challenge(self, generation):
        with self.lock:
            self._check(generation)
            self.token, self.reply = uuid4().hex, None
            return self.token

    def viewport(self, generation, token):
        with self.lock:
            self._check(generation)
            assert token == self.token
            return self.reply


@contextmanager
def observed_page():
    """Use the real page's computed style and viewport as independent witnesses."""
    observer = PageObserver()
    page = (
        (repo / "tests/fixtures/dual-static.html").read_bytes()
        + b"""<script>
    const session = '__DOCUMENT_ID__';
    async function report(challenge = '') {
      const state = JSON.stringify({session, challenge, width:innerWidth, height:innerHeight,
        color:getComputedStyle(document.getElementById('tl')).backgroundColor});
      const response = await fetch('/state', {method:'POST',body:state,cache:'no-store'});
      const next = await response.text();
      setTimeout(() => report(next), 150);
    }
    report();
    </script>"""
    )

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path != "/":
                self.send_response(204)
                self.end_headers()
                return
            document = page.replace(
                b"__DOCUMENT_ID__", observer.new_document().encode()
            )
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(document)

        def do_POST(self):
            challenge = observer.report(
                json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            )
            self.send_response(200)
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(challenge.encode())

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/", observer
        finally:
            server.shutdown()
            thread.join()


@contextmanager
def observed_sizes(receiver, sender, profile, page, session, engine):
    """Match new page and Spout samples on one fixed receiver and page instance."""
    generation = page.pin(session)
    with tempfile.TemporaryDirectory(dir=profile) as observer:
        folder = Path(observer)
        probe = subprocess.Popen(
            [receiver, sender, "panel"],
            env=dict(os.environ, URL2SPOUT_PROFILE=observer),
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        samples = folder / "panel-receiver.csv"

        def sizes(browser_width, stream_width, stream_height=1080, *, label=""):
            mark = performance_counter()

            def received():
                assert probe.poll() is None, f"receiver exited {probe.returncode}"
                if samples.exists():
                    lines = samples.read_text().rpartition("\n")[0].splitlines()
                    if lines:
                        w, h, *_, timestamp = map(int, lines[-1].split(","))
                        return timestamp >= mark and (w, h) == (
                            stream_width,
                            stream_height,
                        )

            wait(received)
            token = page.challenge(generation)
            wait(lambda: page.viewport(generation, token) == (browser_width, 1080))
            print(
                f"{engine} browser={browser_width}x1080 receiver={stream_width}x{stream_height} challenge={token} {label}".rstrip(),
                flush=True,
            )

        try:
            yield sizes
        finally:
            (folder / "panel-finished").touch()
            try:
                assert probe.wait(6) == 0
            finally:
                if probe.poll() is None:
                    probe.kill()
                    probe.wait()


def exercise(engine, profile, address, page):
    records = page.records
    sender = f"ToolsQA-{engine}-{os.getpid()}"
    app = repo / f"target/{engine}-verification/url2spout.exe"
    receiver = app.parent / "receiver.exe"
    project = write_project(
        profile,
        [
            dict(
                id=1,
                label="Corner markers",
                name=sender,
                address=address,
                css="",
                canvas=dict(width=1920, height=1080, fps=24, scale=1),
            )
        ],
        [1],
    )
    env = dict(os.environ, URL2SPOUT_PROFILE=str(profile), URL2SPOUT_BENCHMARK="1")
    original = project.read_bytes()
    previous = u.GetForegroundWindow()
    cursor = W.POINT()
    u.GetCursorPos(C.byref(cursor))
    proc = hwnd = None

    def launch():
        nonlocal proc, hwnd
        proc = subprocess.Popen([app], cwd=app.parent, env=env)
        hwnd = wait(lambda: window_for(proc.pid), 60)
        u.ShowWindow(hwnd, 9)
        u.SetForegroundWindow(hwnd)
        wait(lambda: u.GetForegroundWindow() == hwnd)
        control(hwnd, project.name, seconds=60)

    def link_state(label):
        button = wait(
            lambda: next(
                (
                    e
                    for e in elements(hwnd)
                    if e["name"] in ("Sync to browser", "Sync to stream")
                ),
                None,
            )
        )
        assert u.GetForegroundWindow() == hwnd
        mouse(hwnd, 0x200, *client_point(hwnd, button))
        return wait(
            lambda: next(
                (
                    e
                    for e in elements(hwnd)
                    if e["type"] == "ControlType.Text"
                    and e["name"].startswith(label + ".")
                ),
                None,
            )
        )

    def click(label):
        print(engine, label, flush=True)
        return click_control(hwnd, label)

    def at(x, y):
        mouse(hwnd, 0x200, x, y)
        mouse(hwnd, 0x201, x, y)
        mouse(hwnd, 0x202, x, y)

    def type_text(text):
        for c in text:
            vk = u.VkKeyScanW(ord(c))
            assert vk != -1
            assert u.GetForegroundWindow() == hwnd
            shift = bool(vk >> 8 & 1)
            if shift:
                u.keybd_event(16, 0, 0, 0)
            try:
                key(hwnd, vk & 255)
            finally:
                if shift:
                    u.keybd_event(16, 0, 2, 0)

    def field_below(name):
        e = control(hwnd, name, "Text" if name == "Width" else None)
        x, y = client_point(hwnd, e)
        at(x, y + round(21 * u.GetDpiForWindow(hwnd) / 96))

    def apply_width(width):
        field_below("Width")
        key(hwnd, 65, ctrl=True)
        type_text(str(width))
        key(hwnd, 13)
        click("Apply changes")

    def receiver_check(phase="dual-square"):
        subprocess.run(
            [receiver, sender, phase],
            env=env,
            check=True,
            timeout=12,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )

    red, cyan = "rgb(255, 0, 0)", "rgb(0, 255, 255)"

    def page_state(color, since=0):
        record = wait(
            lambda: records[since:] and records[-1]["color"] == color and records[-1]
        )
        assert (record["width"], record["height"]) == (1920, 1080), record
        return record["session"]

    def pair(which=project):
        path = profile / "workspace-views.json"
        if path.exists():
            pairs = json.loads(path.read_bytes())
            return next(
                (
                    v["fixture-1"]
                    for k, v in pairs.items()
                    if os.path.samefile(k, which)
                ),
                None,
            )

    def drag(start, end):
        mouse(hwnd, 0x200, *start)
        mouse(hwnd, 0x201, *start)
        try:
            mouse(hwnd, 0x200, *end)
        finally:
            mouse(hwnd, 0x202, *end)

    def wheel(point, lines):
        mouse(hwnd, 0x200, *point)
        screen = W.POINT()
        u.GetCursorPos(C.byref(screen))
        assert u.GetForegroundWindow() == hwnd and u.WindowFromPoint(screen) == hwnd
        u.mouse_event(0x800, 0, 0, lines * 120, 0)

    def check_clean():
        control(hwnd, project.name)
        assert (
            project.read_bytes() == original and project.stat().st_mtime_ns == saved_at
        )

    def display():
        rows = (profile / "metrics.tsv").read_text().rpartition("\n")[0].splitlines()
        return tuple(map(int, rows[-1].split()[3:6])) if rows else (0, 0, 0)

    def modal_thumbnail(view):
        click(view)
        wait(lambda: display()[2] == 1)
        delivery, reads, _ = display()
        click("Settings")
        control(hwnd, "Force transparent page background")
        wait(lambda: display()[2] == 0 and display()[1] > reads)
        print(
            f"{engine} {view} delivery={delivery} direct=0 thumbnail reads={display()[1]}",
            flush=True,
        )
        click("Close")
        wait(lambda: display()[2] == 1)

    try:
        launch()
        wait(lambda: red_bounds(hwnd))
        initial_page = page_state(red)
        # A real property commit makes only the stream square.
        click("Stream output")
        control(hwnd, "Stream dimensions")
        apply_width(1080)
        link_state("Independent sizes")
        receiver_check()
        assert page_state(red) == initial_page
        assert project.read_bytes() == original
        click("Save project")
        original = project.read_bytes()
        saved_at = project.stat().st_mtime_ns
        saved = json.loads(original)["sources"][0]
        assert (
            not saved["sizes_linked"]
            and saved["canvas"]["width"] == 1920
            and saved["stream_size"] == dict(width=1080, height=1080)
        )

        # A stream handle must not reflow the browser. While held the subscriber
        # still sees the committed dimensions and all four responsive corners.
        left, top, right, bottom = wait(lambda: red_bounds(hwnd))
        start = (left, top)
        mouse(hwnd, 0x200, *start)
        mouse(hwnd, 0x201, *start)
        try:
            mouse(hwnd, 0x200, left + 18, top + 26)
            key(hwnd, 27)
        finally:
            mouse(hwnd, 0x202, left + 18, top + 26)
        check_clean()
        receiver_check()
        with observed_sizes(
            receiver, sender, profile, page, initial_page, engine
        ) as sizes:
            mouse(hwnd, 0x200, *start)
            mouse(hwnd, 0x201, *start)
            try:
                mouse(hwnd, 0x200, left + 18, top + 26)
                receiver_check()
            finally:
                mouse(hwnd, 0x202, left + 18, top + 26)
            control(hwnd, project.name + " *")
            match = next(
                m
                for e in elements(hwnd)
                if (m := re.fullmatch(r"(\d+) × (\d+)\s+·\s+24 fps", e["name"]))
            )
            committed = tuple(map(int, match.groups()))
            assert all(0 < n < 1080 for n in committed), committed
            sizes(1920, *committed, label="stream corner release")
            click("Undo")
            check_clean()
            sizes(1920, 1080, label="stream corner Undo")
            receiver_check()

            # Make a redo entry, then navigate. Six 40-point wheel lines double
            # the fitted scale. The local corner moves while the live frame holds.
            left, top, right, bottom = wait(lambda: red_bounds(hwnd))
            point = ((left + right) // 2, (top + bottom) // 2)
            wheel(point, 6)
            control(hwnd, "200%")
            wait(lambda: pair() and abs(pair()["stream"]["zoom_over_fit"] - 2) < 0.001)
            before_pan = pair()["stream"]
            drag(point, (point[0] + 22, point[1] + 14))
            wait(lambda: pair()["stream"] != before_pan)
            pose = pair()["stream"]
            assert (
                pose["center_uv"] != [0.5, 0.5]
                and pair()["browser"]["zoom_over_fit"] == 1
            )
            receiver_check()
            visible_before_restart = red_bounds(hwnd)
            click("Browser output")
            control(hwnd, "100%")
            click("Redo")
            control(hwnd, project.name + " *")
            sizes(1920, *committed, label="stream corner Redo")
            key(hwnd, 90, ctrl=True)
            check_clean()
            click("Stream output")
            control(hwnd, "Stream dimensions")
            control(hwnd, "200%")
            check_clean()
        # A clean project exits without a prompt, then restores the observation.
        quit_app(proc.pid)
        proc.wait(15)
        launch()
        click("Stream output")
        control(hwnd, "200%")
        assert pair()["stream"] == pose, (pose, pair())
        assert visible_before_restart is not None
        wait(lambda: red_bounds(hwnd) == visible_before_restart)
        receiver_check()
        click("Fit view")
        control(hwnd, "100%")
        click("Browser output")
        control(hwnd, "Browser dimensions")
        screenshot(hwnd, repo / f"target/o3-{engine}-tools.png")

        # Different observation points survive Save As and a dirty discard.
        click("Custom CSS")
        field_below("Custom CSS")
        type_text("#tl{background:cyan!important}")
        click("Apply changes")
        dirty_page = page_state(cyan)
        receiver_check("dual-resumed")
        modal_thumbnail("Browser output")
        modal_thumbnail("Stream output")
        # Use a transparent central page point while CSS changes the red swatch.
        fit = control(hwnd, "Fit view")
        _, header_y = client_point(hwnd, fit)
        x = (left + right) // 2
        point = (x, max(top + 20, header_y + 40))
        wheel(point, 2)
        wait(lambda: pair()["stream"]["zoom_over_fit"] > 1)
        zoomed_pose = pair()["stream"]
        drag(point, (point[0] + 19, point[1] + 11))
        wait(lambda: pair()["stream"]["center_uv"] != zoomed_pose["center_uv"])
        discarded_pose = pair()["stream"]
        assert project.read_bytes() == original
        quit_app(proc.pid)
        click("Don't Save")
        proc.wait(15)
        after_quit = len(records)
        launch()
        assert page_state(red, after_quit) != dirty_page
        receiver_check()
        click("Stream output")
        assert pair()["stream"] == discarded_pose
        zoom_label = f"{round(discarded_pose['zoom_over_fit'] * 100)}%"
        control(hwnd, zoom_label)
        original_bounds = wait(lambda: red_bounds(hwnd))
        check_clean()
        copy = profile / "Copies" / "Copy.url2spout"
        copy.parent.mkdir()
        click("Save project as")
        file_choice(proc.pid, copy)
        control(hwnd, copy.name)
        wait(lambda: pair(copy) and pair(copy)["stream"] == discarded_pose)
        saved_copy = copy.read_bytes()
        assert json.loads(saved_copy)["sources"][0]["address"] == address
        click("Fit view")
        wait(lambda: pair(copy)["stream"]["center_uv"] == [0.5, 0.5])
        control(hwnd, "100%")
        copy_bounds = wait(
            lambda: (b := red_bounds(hwnd)) and b != original_bounds and b
        )
        for which, zoom, bounds in [
            (project, zoom_label, original_bounds),
            (copy, "100%", copy_bounds),
        ]:
            before_open = len(records)
            previous_session = records[-1]["session"]
            click("Open project")
            file_choice(proc.pid, which)
            control(hwnd, which.name)
            click("Stream output")
            control(hwnd, zoom)
            wait(lambda: red_bounds(hwnd) == bounds)
            wait(lambda: records[-1]["session"] != previous_session)
            reopened = page_state(red, before_open)
            receiver_check()
            assert project.read_bytes() == original and copy.read_bytes() == saved_copy
        assert (
            pair()["stream"] == discarded_pose
            and pair(copy)["stream"]["zoom_over_fit"] == 1
        )
        # Keep one independent receiver and one page instance across binding
        # changes. The page reports layout and Spout reports actual texture size.
        with observed_sizes(receiver, sender, profile, page, reopened, engine) as sizes:
            click("Browser output")
            apply_width(1600)
            sizes(1600, 1080)
            click("Stream output")
            apply_width(1600)
            link_state("Independent sizes")
            sizes(1600, 1600)
            for side, sync in [
                ("Stream output", "Sync to browser"),
                ("Browser output", "Sync to stream"),
            ]:
                click(side)
                click(sync)
                link_state("Sizes linked")
                click("Stream output")
                # The top-left marker spans one fifth of the fitted square.
                x = copy_bounds[0] + round(2.5 * (copy_bounds[2] - copy_bounds[0]))
                y = copy_bounds[1] + round(2.5 * (copy_bounds[3] - copy_bounds[1]))
                before = pair(copy)["stream"]
                wheel((x, y), 1)
                wait(
                    lambda: (
                        pair(copy)["stream"]["zoom_over_fit"] > before["zoom_over_fit"]
                    )
                )
                before = pair(copy)["stream"]
                drag((x, y), (x + 20, y + 14))
                wait(lambda: pair(copy)["stream"]["center_uv"] != before["center_uv"])
                click("Browser output")
                apply_width(1920)
                sizes(1920, 1920)
                click("Undo")
                sizes(1600, 1600)
                click("Undo")
                link_state("Independent sizes")
                click("Redo")
                link_state("Sizes linked")
                click("Undo")
            click("Undo")
            sizes(1600, 1080)
            click("Undo")
            sizes(1920, 1080)
            control(hwnd, copy.name)
            # At minimum client width the compact Properties drawer stays closed.
            dpi = u.GetDpiForWindow(hwnd) / 96
            u.SetWindowPos(hwnd, None, 0, 0, round(840 * dpi), round(560 * dpi), 6)
            click("Browser output")
            click("Sync to stream")
            link_state("Sizes linked")
            control(hwnd, "1080 × 1080   ·   24 fps")
            sizes(1080, 1080, label="compact browser adopts stream")
            click("Undo")
            sizes(1920, 1080, label="compact sync Undo")
            click("Stream output")
            click("Sync to browser")
            link_state("Sizes linked")
            control(hwnd, "1920 × 1080   ·   24 fps")
            sizes(1920, 1920, label="compact stream adopts browser")
            click("Undo")
            sizes(1920, 1080, label="compact sync Undo")
            control(hwnd, copy.name)
        quit_app(proc.pid)
        proc.wait(15)
        print(
            f"PASS {engine}: real Spout corners/alpha, 200% pan/zoom, stream resize, redo, discard, Save As, compact toolbar",
            flush=True,
        )
    finally:
        if proc is not None and proc.poll() is None:
            try:
                if hwnd and u.GetForegroundWindow() == hwnd:
                    screenshot(hwnd, repo / f"target/o3-{engine}-failure.png")
            finally:
                proc.terminate()
                proc.wait(20)
        u.SetCursorPos(cursor.x, cursor.y)
        if previous and u.IsWindow(previous):
            u.SetForegroundWindow(previous)


if __name__ == "__main__":
    for engine in sys.argv[1:] or ["webview2", "cef"]:
        with (
            tempfile.TemporaryDirectory(
                prefix="url2spout-tools-", ignore_cleanup_errors=True
            ) as tmp,
            observed_page() as (address, page),
        ):
            exercise(engine, Path(tmp), address, page)
        from test_pointer_tools import exercise_pointer

        with tempfile.TemporaryDirectory(
            prefix="url2spout-pointer-", ignore_cleanup_errors=True
        ) as tmp:
            exercise_pointer(engine, Path(tmp))
