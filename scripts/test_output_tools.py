"""Physical Main, Pointer and persistence checks with an independent Spout receiver."""

import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import zlib

from desktop_controls import (
    click_control,
    client_point,
    control,
    file_choice,
    key,
    repo,
)
from desktop_probe import capture, mouse, quit_app, u, wait, window_for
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


def exercise(engine, profile):
    sender = f"ToolsQA-{engine}-{os.getpid()}"
    app = repo / f"target/{engine}-verification/url2spout.exe"
    receiver = app.parent / "receiver.exe"
    fixture = repo / "tests/fixtures/dual-static.html"
    project = write_project(
        profile,
        [
            dict(
                id=1,
                label="Corner markers",
                name=sender,
                address=str(fixture),
                css="",
                canvas=dict(width=1920, height=1080, fps=24, scale=1),
            )
        ],
        [1],
    )
    env = dict(os.environ, URL2SPOUT_PROFILE=str(profile))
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
        e = control(hwnd, name)
        x, y = client_point(hwnd, e)
        at(x, y + round(21 * u.GetDpiForWindow(hwnd) / 96))

    def receiver_check(phase="dual-square"):
        subprocess.run([receiver, sender, phase], env=env, check=True, timeout=12)

    def pair():
        path = profile / "workspace-views.json"
        if path.exists():
            pairs = json.loads(path.read_bytes())
            return next(
                (v["fixture-1"] for k, v in pairs.items() if k.endswith(project.name)),
                None,
            )

    def drag(start, end):
        mouse(hwnd, 0x200, *start)
        mouse(hwnd, 0x201, *start)
        try:
            mouse(hwnd, 0x200, *end)
        finally:
            mouse(hwnd, 0x202, *end)

    def check_clean():
        control(hwnd, project.name)
        assert (
            project.read_bytes() == original and project.stat().st_mtime_ns == saved_at
        )

    try:
        launch()
        wait(lambda: red_bounds(hwnd))
        # A real property commit makes only the stream square.
        click("Stream output")
        control(hwnd, "Stream dimensions")
        field_below("Width")
        key(hwnd, 65, ctrl=True)
        type_text("1080")
        key(hwnd, 13)
        click("Apply changes")
        control(hwnd, "Independent sizes")
        receiver_check()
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
            receiver_check()
        finally:
            mouse(hwnd, 0x202, left + 18, top + 26)
        control(hwnd, project.name + " *")
        click("Undo")
        check_clean()
        receiver_check()

        # Make a redo entry, then navigate. Six 40-point wheel lines double
        # the fitted scale. The local corner moves while the live frame holds.
        left, top, right, bottom = wait(lambda: red_bounds(hwnd))
        point = ((left + right) // 2, (top + bottom) // 2)
        mouse(hwnd, 0x200, *point)
        screen = W.POINT()
        u.GetCursorPos(C.byref(screen))
        assert u.GetForegroundWindow() == hwnd and u.WindowFromPoint(screen) == hwnd
        u.mouse_event(0x800, 0, 0, 6 * 120, 0)
        control(hwnd, "200%")
        wait(lambda: pair() and abs(pair()["stream"]["zoom_over_fit"] - 2) < 0.001)
        before_pan = pair()["stream"]
        drag(point, (point[0] + 22, point[1] + 14))
        wait(lambda: pair()["stream"] != before_pan)
        pose = pair()["stream"]
        assert (
            pose["center_uv"] != [0.5, 0.5] and pair()["browser"]["zoom_over_fit"] == 1
        )
        receiver_check()
        visible_before_restart = red_bounds(hwnd)
        click("Browser output")
        control(hwnd, "100%")
        click("Redo")
        control(hwnd, project.name + " *")
        click("Undo")
        click("Stream output")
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
        receiver_check("dual-resumed")
        click("Stream output")
        # Use a transparent central page point while CSS changes the red swatch.
        fit = control(hwnd, "Fit view")
        _, header_y = client_point(hwnd, fit)
        x = (left + right) // 2
        point = (x, max(top + 20, header_y + 40))
        drag(point, (point[0] + 19, point[1] + 11))
        wait(lambda: pair()["stream"]["center_uv"] != [0.5, 0.5])
        discarded_pose = pair()["stream"]
        assert project.read_bytes() == original
        quit_app(proc.pid)
        click("Don't Save")
        proc.wait(15)
        launch()
        receiver_check()
        click("Stream output")
        assert pair()["stream"] == discarded_pose
        check_clean()
        copy = profile / "Copies" / "Copy.url2spout"
        copy.parent.mkdir()
        click("Save project as")
        file_choice(proc.pid, copy)
        control(hwnd, copy.name)
        click("Fit view")

        def isolated():
            pairs = json.loads((profile / "workspace-views.json").read_bytes())
            old = next(v for k, v in pairs.items() if k.endswith(project.name))
            new = next((v for k, v in pairs.items() if k.endswith(copy.name)), None)
            return (
                new
                and new["fixture-1"]["stream"]["center_uv"] == [0.5, 0.5]
                and old["fixture-1"]["stream"] == discarded_pose
            )

        wait(isolated)
        # At minimum client width the compact Properties drawer stays closed.
        dpi = u.GetDpiForWindow(hwnd) / 96
        u.SetWindowPos(hwnd, None, 0, 0, round(840 * dpi), round(560 * dpi), 6)
        click("Browser output")
        click("Sync to stream")
        control(hwnd, "Sizes linked")
        control(hwnd, "1080 × 1080   ·   24 fps")
        click("Undo")
        click("Stream output")
        click("Sync to browser")
        control(hwnd, "Sizes linked")
        control(hwnd, "1920 × 1080   ·   24 fps")
        click("Undo")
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
        with tempfile.TemporaryDirectory(
            prefix="url2spout-tools-", ignore_cleanup_errors=True
        ) as tmp:
            exercise(engine, Path(tmp))
        from test_pointer_tools import exercise_pointer

        with tempfile.TemporaryDirectory(
            prefix="url2spout-pointer-", ignore_cleanup_errors=True
        ) as tmp:
            exercise_pointer(engine, Path(tmp))
