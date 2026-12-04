import ctypes as C
from ctypes import wintypes as W
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.parse import urljoin
from project_fixture import write_project
from desktop_controls import click_control, client_point, control, elements
from desktop_probe import capture, mouse, quit_app, u, wait, window_for

repo = Path(__file__).resolve().parents[1]


def key(code, down):
    u.keybd_event(code, 0, 0 if down else 2, 0)


def chord(code, shift=False):
    assert u.GetForegroundWindow() == hwnd
    key(17, True)
    if shift:
        key(16, True)
    key(code, True)
    time.sleep(0.05)
    key(code, False)
    if shift:
        key(16, False)
    key(17, False)
    time.sleep(0.25)


def type_text(t):
    assert u.GetForegroundWindow() == hwnd
    for c in t:
        k = u.VkKeyScanW(ord(c))
        assert k != -1
        if (k >> 8) & 1:
            key(16, True)
        key(k & 255, True)
        key(k & 255, False)
        if (k >> 8) & 1:
            key(16, False)
        time.sleep(0.018)


def click(x, y):
    x, y = round(x * scale), round(y * scale)
    mouse(hwnd, 0x200, x, y)
    mouse(hwnd, 0x201, x, y)
    mouse(hwnd, 0x202, x, y)
    time.sleep(0.25)


def rgb_at(image, x, y):
    w, h, data = image
    i = (round(y * scale) * w + round(x * scale)) * 4
    return data[i : i + 3][::-1]


def snapshot(tag, who, color):
    global latest_frame
    expected = bytes.fromhex(color)

    def painted():
        global latest_frame
        latest_frame = capture(hwnd)
        return rgb_at(latest_frame, 555, 423) == expected

    try:
        wait(painted, 6)
    except RuntimeError:
        raise AssertionError(
            (
                tag,
                rgb_at(latest_frame, 555, 423).hex(),
                [e["name"] for e in elements(hwnd)],
            )
        ) from None
    rgb = rgb_at(latest_frame, 555, 423)
    nodes = elements(hwnd)
    assert any(
        n["name"] == sources[who]["label"] and n["type"] == "ControlType.Text"
        for n in nodes
    ), tag
    dims = next(
        re.match(r"(\d+) × (\d+) +·", n["name"])
        for n in nodes
        if re.match(r"\d+ × \d+ +·", n["name"])
    )
    print(tag, rgb.hex(), dims.groups(), flush=True)
    return tuple(map(int, dims.groups()))


def edit_below(label):
    n = control(hwnd, label)
    x, y = client_point(hwnd, n)
    click(x / scale, y / scale + 24)


profile = Path(tempfile.mkdtemp(prefix="url2spout-history-"))
exe = (
    Path(
        os.getenv(
            "URL2SPOUT_TEST_APP",
            repo / f"target/{sys.argv[1]}-verification/url2spout.exe",
        )
    )
).resolve()
for name, color in [("a", "cc2211"), ("new", "ffffff"), ("b", "11cc22")]:
    (profile / (name + ".html")).write_text(
        "<style>main{position:fixed;inset:0;background:#"
        + color
        + "}</style><main></main>"
    )
sources = [
    dict(
        id=i + 1,
        label=label,
        name=f"HistoryQA-{os.getpid()}-{i}",
        address=str(profile / (a + ".html")),
        css="",
        canvas=dict(width=1920, height=1080, fps=24, scale=1),
    )
    for i, (label, a) in enumerate([("Alpha", "a"), ("Beta", "b")])
]
settings = write_project(profile, sources, [1, 2])
initial = settings.read_bytes()


def launch():
    proc = subprocess.Popen(
        [exe], cwd=exe.parent, env=dict(os.environ, URL2SPOUT_PROFILE=str(profile))
    )
    h = wait(lambda: window_for(proc.pid))
    u.ShowWindow(h, 9)
    u.SetForegroundWindow(h)
    time.sleep(2)
    return proc, h, u.GetDpiForWindow(h) / 96


previous_window = u.GetForegroundWindow()
cursor = W.POINT()
u.GetCursorPos(C.byref(cursor))
proc, hwnd, scale = launch()
try:
    snapshot("initial", 0, "cc2211")
    edit_below("URL or local file")
    chord(65)
    new = str(profile / "new.html")
    type_text(new)
    click_control(hwnd, "Custom CSS")
    edit_below("Custom CSS")
    css = "main{background:#1122cc!important}"
    type_text(css)
    click_control(hwnd, "Apply changes")
    snapshot("apply", 0, "1122cc")
    assert settings.read_bytes() == initial
    click_control(hwnd, "Beta", "Button")
    snapshot("beta-before", 1, "11cc22")
    # Find right and bottom edges from the solid green preview interior.
    green = bytes.fromhex("11cc22")
    x = max(x for x in range(230, 900) if rgb_at(latest_frame, x, 423) == green)
    y = max(y for y in range(194, 652) if rgb_at(latest_frame, 555, y) == green)
    for msg, xx, yy in [
        (0x200, x + 1, y + 1),
        (0x201, x + 1, y + 1),
        (0x200, x - 37, y + 22),
        (0x202, x - 37, y + 22),
    ]:
        mouse(hwnd, msg, round(xx * scale), round(yy * scale))
    newsize = snapshot("beta-resize", 1, "11cc22")
    assert newsize != (1920, 1080)
    click_control(hwnd, "Alpha", "Button")
    snapshot("alpha-selected", 0, "1122cc")
    for tag, k, shift, who, color, edited, resized in [
        ("undo-beta", 90, False, 1, "11cc22", True, False),
        ("undo-alpha", 90, False, 0, "cc2211", False, False),
        ("redo-alpha", 89, False, 0, "1122cc", True, False),
        ("redo-beta", 90, True, 1, "11cc22", True, True),
    ]:
        chord(k, shift)
        dims = snapshot(tag, who, color)
        assert dims == (newsize if who == 1 and resized else (1920, 1080))
        assert settings.read_bytes() == initial
    click_control(hwnd, "Save project")
    wait(lambda: settings.read_bytes() != initial, 6)
    saved = json.loads(settings.read_bytes())["sources"]
    assert saved[0]["css"] == css
    assert urljoin(settings.as_uri(), saved[0]["address"]) == Path(new).as_uri()
    assert tuple(saved[1]["canvas"][k] for k in ("width", "height")) == newsize
    quit_app(proc.pid)
    proc.wait(timeout=25)
    proc, hwnd, scale = launch()
    snapshot("restart", 0, "1122cc")
    chord(90)
    snapshot("restart-undo", 0, "1122cc")
    chord(89)
    snapshot("restart-redo", 0, "1122cc")
    assert json.loads(settings.read_bytes())["sources"] == saved
    print(
        "PASS history navigation, persisted values and previews;", newsize, flush=True
    )
finally:
    if proc.poll() is None:
        proc.terminate()
        proc.wait(timeout=25)
    u.SetCursorPos(cursor.x, cursor.y)

    if previous_window and u.IsWindow(previous_window):
        u.SetForegroundWindow(previous_window)
