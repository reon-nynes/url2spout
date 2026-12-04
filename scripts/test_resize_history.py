import ctypes as C
from ctypes import wintypes as W
import json, os, subprocess, sys, tempfile, time
from pathlib import Path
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


def sample(tag):
    global latest_frame
    latest_frame = capture(hwnd)
    return tuple(
        rgb_at(latest_frame, x, y) for x, y in [(555, 423), (20, 146), (20, 204)]
    )


def snapshot(tag, who, color):
    time.sleep(0.7)
    rgb, a, b = sample(tag)
    print(tag, tuple(rgb), tuple(a), tuple(b), flush=True)
    assert rgb == bytes.fromhex(color), (tag, rgb.hex())
    assert (a[1] > b[1]) == (who == 0), (a, b)
    return json.loads(settings.read_text())["sources"]


profile = Path(tempfile.mkdtemp(prefix="url2spout-history-"))
exe = (repo / f"dist-{sys.argv[1]}/url2spout.exe").resolve()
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
settings = profile / "sources.json"
settings.write_text(
    json.dumps(dict(sources=sources, autostart=True, last_running=[1, 2]))
)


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
    click(1000, 215)
    chord(65)
    new = str(profile / "new.html")
    type_text(new)
    click(965, 520)
    click(965, 552)
    css = "main{background:#1122cc!important}"
    type_text(css)
    click(1000, 680)
    a, b = snapshot("apply", 0, "1122cc")
    assert (a["css"], a["address"]) == (css, new)
    click(65, 222)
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
    _, b = snapshot("beta-resize", 1, "11cc22")
    newsize = b["canvas"]
    assert newsize != sources[1]["canvas"]
    click(65, 155)
    snapshot("alpha-selected", 0, "1122cc")
    for tag, k, shift, who, color, edited, resized in [
        ("undo-beta", 90, False, 1, "11cc22", True, False),
        ("undo-alpha", 90, False, 0, "cc2211", False, False),
        ("redo-alpha", 89, False, 0, "1122cc", True, False),
        ("redo-beta", 90, True, 1, "11cc22", True, True),
    ]:
        chord(k, shift)
        a, b = snapshot(tag, who, color)
        assert (a["address"], a["css"]) == (
            (new, css) if edited else (sources[0]["address"], "")
        )
        assert b["canvas"] == (newsize if resized else sources[1]["canvas"])
    quit_app(proc.pid)
    proc.wait(timeout=25)
    proc, hwnd, scale = launch()
    a, b = snapshot("restart", 0, "1122cc")
    assert b["canvas"] == newsize
    chord(90)
    assert snapshot("restart-undo", 0, "1122cc") == [a, b]
    chord(89)
    assert snapshot("restart-redo", 0, "1122cc") == [a, b]
    print(
        "PASS history navigation, persisted values and previews;", newsize, flush=True
    )
finally:
    if proc.poll() is None:
        quit_app(proc.pid)
        proc.wait(timeout=25)
    u.SetCursorPos(cursor.x, cursor.y)

    if previous_window and u.IsWindow(previous_window):
        u.SetForegroundWindow(previous_window)
