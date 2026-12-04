import ctypes as C
from ctypes import wintypes as W
import json, os, re, subprocess, sys, tempfile, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

repo = Path(__file__).resolve().parents[1]


def window_for(pid):
    windows = []

    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def visit(hwnd, _):
        owner = W.DWORD()
        u.GetWindowThreadProcessId(hwnd, C.byref(owner))
        if owner.value == pid:
            title = C.create_unicode_buffer(64)
            u.GetWindowTextW(hwnd, title, len(title))
            if title.value == "url2spout":
                windows.append(hwnd)
        return True

    u.EnumWindows(visit, 0)
    return windows[0] if windows else None


u = C.windll.user32
g = C.windll.gdi32
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
g.CreateCompatibleDC.restype = g.CreateCompatibleBitmap.restype = (
    g.SelectObject.restype
) = u.GetDC.restype = C.c_void_p
g.CreateCompatibleDC.argtypes = [C.c_void_p]
g.CreateCompatibleBitmap.argtypes = [C.c_void_p, C.c_int, C.c_int]
g.SelectObject.argtypes = [C.c_void_p, C.c_void_p]
g.GetDIBits.argtypes = [
    C.c_void_p,
    C.c_void_p,
    W.UINT,
    W.UINT,
    C.c_void_p,
    C.c_void_p,
    W.UINT,
]
u.ReleaseDC.argtypes = [W.HWND, C.c_void_p]
g.DeleteObject.argtypes = g.DeleteDC.argtypes = [C.c_void_p]
g.BitBlt.argtypes = [
    C.c_void_p,
    C.c_int,
    C.c_int,
    C.c_int,
    C.c_int,
    C.c_void_p,
    C.c_int,
    C.c_int,
    W.DWORD,
]
g.GetPixel.argtypes = [C.c_void_p, C.c_int, C.c_int]


def capture(hwnd):
    import struct

    r = W.RECT()
    u.GetClientRect(hwnd, C.byref(r))
    w, h = r.right, r.bottom
    if min(w, h) < 40:
        return 0, 0, b""
    dc = u.GetDC(hwnd)
    mem = g.CreateCompatibleDC(dc)
    bm = g.CreateCompatibleBitmap(dc, w, h)
    old = g.SelectObject(mem, bm)
    pt = W.POINT()
    u.ClientToScreen(hwnd, C.byref(pt))
    screen = u.GetDC(None)
    g.BitBlt(mem, 0, 0, w, h, screen, pt.x, pt.y, 0x00CC0020)
    u.ReleaseDC(None, screen)
    g.SelectObject(mem, old)
    info = C.create_string_buffer(
        struct.pack("<IiiHHIIiiII", 40, w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    )
    raw = C.create_string_buffer(w * h * 4)
    g.GetDIBits(mem, bm, 0, h, raw, info, 0)
    g.DeleteObject(bm)
    g.DeleteDC(mem)
    u.ReleaseDC(hwnd, dc)
    return w, h, raw.raw


def bounds(hwnd):
    w, h, data = capture(hwnd)
    rows = []

    # Interior of the solid purple test page in BGRA.
    for y in range(0, h, 2):
        row = data[y * w * 4 : (y + 1) * w * 4]
        matches = list(re.finditer(b"(?:[\xb0-\xff]\x12\x4e.){25,}", row, re.DOTALL))
        if matches:
            rows.append((matches[0].start() // 4, y, matches[-1].end() // 4))
    return (
        (min(v[0] for v in rows), rows[0][1], max(v[2] for v in rows), rows[-1][1])
        if rows
        else None
    )


def wait(check, seconds=18):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = check()
        if result:
            return result
        time.sleep(0.1)
    raise RuntimeError("Timed out waiting for " + str(check))


doc = b"""<!doctype html><style>html,body{margin:0}main{position:fixed;inset:0;mask:linear-gradient(to right,black 13%,transparent 13% 23%,black 23%)}@media(max-width:990px){main{background:rgb(82,185,38)!important}}</style><main></main><script>
let n=0, session=Math.random(); function draw(){document.querySelector('main').style.background='rgb(78,18,'+(180+(++n)%75)+')';requestAnimationFrame(draw)}draw();
function report(){fetch('/size/'+innerWidth+'/'+innerHeight+'/'+session)}onresize=report;report();</script>"""
page_scale = float(os.getenv("URL2SPOUT_TEST_PAGE_SCALE", "1"))
initial_css = [str(round(d / page_scale)) for d in (1000, 600)]
doc = doc.replace(b"990px", f"{int(990 / page_scale)}px".encode())
observed = []


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/size/"):
            observed.append(self.path.split("/")[2:])
        self.send_response(200)
        self.end_headers()
        self.wfile.write(doc if self.path == "/" else b"")

    def log_message(self, *args):
        pass


def screen_color(hwnd, x, y):
    pt = W.POINT(x, y)
    u.ClientToScreen(hwnd, C.byref(pt))
    dc = u.GetDC(None)
    try:
        return g.GetPixel(dc, pt.x, pt.y)
    finally:
        u.ReleaseDC(None, dc)


def sample_log():
    log = profile / "panel-receiver.csv"
    if not log.exists():
        return []
    return [
        tuple(map(int, row.split(",")))
        for row in log.read_text().rpartition("\n")[0].splitlines()
        if row.count(",") == 6 and not row.endswith(",")
    ]


def samples():
    return [row[:-1] for row in sample_log()]


def performance_counter():
    value = C.c_longlong()
    C.windll.kernel32.QueryPerformanceCounter(C.byref(value))
    return value.value


def mouse(hwnd, msg, x, y):
    pt = W.POINT(x, y)
    u.ClientToScreen(hwnd, C.byref(pt))
    u.SetCursorPos(pt.x, pt.y)
    u.WindowFromPoint.argtypes = [W.POINT]
    u.WindowFromPoint.restype = W.HWND
    timestamp = None
    if msg in (0x201, 0x202):
        assert u.GetForegroundWindow() == hwnd, "isolated test window lost focus"
        assert u.WindowFromPoint(pt) == hwnd, (pt.x, pt.y, u.WindowFromPoint(pt), hwnd)
        timestamp = performance_counter()
        u.mouse_event(2 if msg == 0x201 else 4, 0, 0, 0, 0)
    time.sleep(0.14)
    return timestamp


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
Thread(target=server.serve_forever, daemon=True).start()
for engine in sys.argv[1:] or ["cef", "webview2"]:
    observed.clear()
    previous_window = u.GetForegroundWindow()
    saved_cursor = W.POINT()
    u.GetCursorPos(C.byref(saved_cursor))
    profile = Path(tempfile.mkdtemp(prefix="url2spout-transform-"))
    name = f"ResizeQA-{engine}-{os.getpid()}"
    source = dict(
        id=1,
        label="Resize QA",
        name=name,
        address=f"http://127.0.0.1:{server.server_port}/",
        css="",
        canvas=dict(width=1000, height=600, fps=30, scale=page_scale),
    )
    settings = profile / "sources.json"
    settings.write_text(
        json.dumps(
            dict(
                sources=[
                    source,
                    dict(source, id=2, label="Stopped", name=name + "-stopped"),
                ],
                autostart=True,
                last_running=[1],
            )
        ),
        encoding="utf-8",
    )
    app = Path(
        os.getenv("URL2SPOUT_TEST_APP", repo / f"dist-{engine}/url2spout.exe")
    ).resolve()
    env = dict(os.environ, URL2SPOUT_PROFILE=str(profile), URL2SPOUT_BENCHMARK="1")
    hwnd = None
    mode = env.get("URL2SPOUT_FRAME_MODE", "GpuOverlay")
    args = [app]
    if mode == "Fallback":
        assert engine == "cef"
        args.append("--disable-gpu")
    proc = subprocess.Popen(args, env=env, cwd=app.parent)
    probe = subprocess.Popen(
        [str(repo / "target/native/Release/receiver.exe"), name, "panel"], env=env
    )
    try:
        hwnd = wait(lambda: window_for(proc.pid), 60)
        u.ShowWindow(hwnd, 9)
        u.SetForegroundWindow(hwnd)
        u.PostMessageW(hwnd, 7, 0, 0)
        time.sleep(0.3)
        print(engine, hwnd, "foreground", u.GetForegroundWindow(), flush=True)
        wait(lambda: any(s[:2] == initial_css for s in observed))
        unit = u.GetDpiForWindow(hwnd) / 96

        def point(x, y):
            return round(x * unit), round(y * unit)

        def click(x, y):
            x, y = point(x, y)
            mouse(hwnd, 0x200, x, y)
            mouse(hwnd, 0x201, x, y)
            mouse(hwnd, 0x202, x, y)

        def key(code):
            u.keybd_event(code, 0, 0, 0)
            time.sleep(0.05)
            u.keybd_event(code, 0, 2, 0)

        def canvas():
            return json.loads(settings.read_text())["sources"][0]["canvas"]

        def reads():
            rows = (profile / "metrics.tsv").read_text().splitlines()
            return int(rows[-1].split()[4])

        def wait_purple():
            return wait(lambda: bounds(hwnd))

        # Fit changes only presentation.
        orig = W.RECT()
        u.GetWindowRect(hwnd, C.byref(orig))
        w, h = orig.right - orig.left, orig.bottom - orig.top
        u.SetWindowPos(hwnd, None, 0, 0, w - 100, h - 60, 6)
        wait_purple()
        u.SetWindowPos(hwnd, None, 0, 0, w, h, 6)
        time.sleep(0.4)
        wait(lambda: len(samples()) > 3)
        assert observed[-1][:2] == initial_css and samples()[-1][:2] == (1000, 600)
        initial = wait(lambda: bounds(hwnd))
        x0, y0, x, y = initial
        print(engine, "initial", initial, observed, flush=True)
        wait(lambda: len(samples()) > 3)
        if os.getenv("URL2SPOUT_BREAKPOINT_ONLY") == "1":
            mouse(hwnd, 0x200, x + 1, y + 1)
            mouse(hwnd, 0x201, x + 1, y + 1)
            mouse(hwnd, 0x200, x - 38, y + 20)
            time.sleep(0.8)
            color = screen_color(hwnd, (x + x0) // 2, (y + y0) // 2)
            assert color == 0x26B952, (
                "CSS breakpoint must be visible before release",
                hex(color),
                observed,
            )
            mouse(hwnd, 0x202, x - 38, y + 20)
            print("PASS pre-release screen sample", flush=True)
            continue
        width, _, bgra = capture(hwnd)

        def color_at(x, y):
            i = 4 * (y * width + x)
            return int.from_bytes(bgra[i : i + 3], "big")

        path = (profile / "metrics.tsv").read_text().splitlines()[-1].split()[3]
        assert path == ("1" if mode == "GpuOverlay" else "2"), (mode, path)
        baseline_reads = reads()
        time.sleep(0.4)
        assert reads() == baseline_reads
        assert (profile / "metrics.tsv").read_text().splitlines()[-1].split()[5] == "1"
        # Alpha hole reveals both egui checkerboard shades.
        colors = {
            color_at(x0 + int((x - x0) * 0.17) + i, (y0 + y) // 2) for i in range(35)
        }
        assert {0x3A3933, 0x43423C} <= colors, colors
        # The panel's egui outline and handle accents remain at all four corners.
        for corner_x in (x0, x):
            for corner_y in (y0, y):
                colors = {
                    color_at(corner_x + dx, corner_y + dy)
                    for dx in range(-9, 10)
                    for dy in range(-9, 10)
                }
                assert 0xC9DA8E in colors, (corner_x, corner_y)
        # A stopped selection, minimizing, and hiding must tear down direct presentation.
        click(65, 220)
        wait(lambda: not bounds(hwnd))
        click(65, 154)
        wait_purple()
        u.ShowWindow(hwnd, 6)
        time.sleep(0.45)
        assert u.IsIconic(hwnd)
        wait(
            lambda: (
                (profile / "metrics.tsv").read_text().splitlines()[-1].split()[5] == "0"
            ),
            3,
        )
        u.ShowWindow(hwnd, 9)
        u.SetForegroundWindow(hwnd)
        wait_purple()
        click(835, 158)
        wait(lambda: not bounds(hwnd))
        hidden_reads = reads()
        time.sleep(1.2)
        assert hidden_reads == reads()
        assert (profile / "metrics.tsv").read_text().splitlines()[-1].split()[5] == "0"
        click(835, 158)
        wait_purple()
        # Move a delete confirmation across the page and click its Cancel button there.
        click(185, 220)
        mouse(hwnd, 0x200, *point(380, 83))
        mouse(hwnd, 0x201, *point(380, 83))
        mouse(hwnd, 0x200, *point(540, 343))
        mouse(hwnd, 0x202, *point(540, 343))
        time.sleep(0.4)
        c = screen_color(hwnd, *point(432, 444))
        assert ((c >> 8) & 255) != 18, ("dialog hidden under page", hex(c))
        click(432, 444)
        wait_purple()
        # Expand over the inspector; the underlying page must stop at the panel edge.
        mouse(hwnd, 0x200, x + 1, y + 1)
        mouse(hwnd, 0x201, x + 1, y + 1)
        mouse(hwnd, 0x200, x + 200, y + 1)

        def purple(c):
            return c & 0xFFFF == 0x124E and c >> 16 >= 180

        wait(lambda: purple(screen_color(hwnd, *point(875, 430))))
        assert not purple(screen_color(hwnd, *point(915, 430))), (
            "preview escaped its clip"
        )
        key(27)
        mouse(hwnd, 0x202, x + 200, y + 1)
        wait_purple()
        # Cancel a real drag across the breakpoint.
        mouse(hwnd, 0x200, x + 1, y + 1)
        mouse(hwnd, 0x201, x + 1, y + 1)
        mouse(hwnd, 0x200, x - 38, y + 20)
        wait(lambda: screen_color(hwnd, (x + x0) // 2, (y + y0) // 2) == 0x26B952)
        key(27)
        mouse(hwnd, 0x202, x - 38, y + 20)
        wait_purple()
        assert observed[-1][:2] == initial_css and canvas()["width"] == 1000
        if os.getenv("URL2SPOUT_TEST_PREVIEW_DELAY") == "1":
            # Stall one browser-thread placement. The pointer must keep producing
            # UI-side offers while that STA is still inside its first command.
            (profile / "stall-next-move").touch()
            mouse(hwnd, 0x200, x + 1, y + 1)
            mouse(hwnd, 0x201, x + 1, y + 1)
            mouse(hwnd, 0x200, x - 8, y + 4)
            wait(lambda: (profile / "move-stalled").exists(), 3)
            mouse(hwnd, 0x200, x - 18, y + 8)
            mouse(hwnd, 0x200, x - 28, y + 12)
            wait(
                lambda: (
                    (profile / "moves-during-stall").exists()
                    and len((profile / "moves-during-stall").read_text().splitlines())
                    >= 2
                ),
                2,
            )
            wait(lambda: (profile / "move-resumed").exists())
            offered = (profile / "moves-during-stall").read_text().splitlines()

            def applied():
                path = profile / "applied-after-stall"
                return path.read_text().splitlines() if path.exists() else []

            wait(lambda: applied() and applied()[-1] == offered[-1])
            assert all(v not in applied() for v in offered[:-1]), (offered, applied())
            wait(lambda: screen_color(hwnd, (x + x0) // 2, (y + y0) // 2) == 0x26B952)
            key(27)
            mouse(hwnd, 0x202, x - 28, y + 12)
            wait_purple()
        # The same QPC clock timestamps input and receiver samples in both processes.
        mouse(hwnd, 0x200, x + 1, y + 1)
        down = mouse(hwnd, 0x201, x + 1, y + 1)

        def held_since_down():
            # The receiver reads its preceding staging copy. Allow two in-flight samples
            # from pointer down, and require a frozen baseline before the first move.
            return [row for row in sample_log() if row[-1] >= down][2:]

        wait(lambda: len(held_since_down()) >= 3)
        baseline = held_since_down()[0][:-1]
        assert all(row[:-1] == baseline for row in held_since_down())
        mouse(hwnd, 0x200, x - 38, y + 20)
        time.sleep(0.55)
        color = screen_color(hwnd, (x + x0) // 2, (y + y0) // 2)
        assert color == 0x26B952, (
            "CSS breakpoint must be visible before release",
            hex(color),
            observed,
        )
        up = mouse(hwnd, 0x202, x - 38, y + 20)
        held = [row[:-1] for row in held_since_down() if row[-1] < up]
        assert (
            len(held) > 5
            and all(row == baseline for row in held)
            and baseline[:2] == (1000, 600)
        ), held
        wait(lambda: observed[-1][0] != initial_css[0])
        wait(lambda: canvas()["width"] != 1000)
        dims = (canvas()["width"], canvas()["height"])
        wait(lambda: samples()[-1][:2] == dims and samples()[-1][4] == 185)
        assert all(r[:2] in [(1000, 600), dims] for r in samples())
        # Undo, pause, then repeat the edit. Preview reflows while output is paused.
        u.keybd_event(17, 0, 0, 0)
        key(90)
        u.keybd_event(17, 0, 2, 0)
        wait_purple()
        wait(lambda: samples()[-1][:2] == (1000, 600))
        click(155, 162)
        time.sleep(0.4)
        mark = len(samples())
        time.sleep(0.35)
        assert len(set(samples()[mark:])) == 1, ("pause", samples()[mark:])
        frozen = samples()[-1]
        x0, y0, x, y = wait_purple()
        mouse(hwnd, 0x200, x + 1, y + 1)
        mouse(hwnd, 0x201, x + 1, y + 1)
        mouse(hwnd, 0x200, x - 38, y + 20)
        wait(lambda: screen_color(hwnd, (x + x0) // 2, (y + y0) // 2) == 0x26B952)
        mouse(hwnd, 0x202, x - 38, y + 20)
        wait(lambda: canvas()["width"] != 1000)
        time.sleep(0.4)
        assert samples()[-1] == frozen
        click(155, 162)
        wait(lambda: samples()[-1][:2] == (canvas()["width"], canvas()["height"]))
        if os.getenv("URL2SPOUT_TEST_PREVIEW_DELAY") == "1":

            def chord(code):
                u.keybd_event(17, 0, 0, 0)
                try:
                    key(code)
                finally:
                    u.keybd_event(17, 0, 2, 0)

            chord(90)
            wait_purple()
            # Egui keyboard zoom changes its pixel scale without changing Windows DPI.
            for i in range(4):
                chord(0xBB)
                time.sleep(0.15)

            def zoomed():
                row = (profile / "applied-placement").read_text().split()
                return (
                    list(map(float, row))
                    if len(row) == 5 and float(row[-1]) > unit * 1.35
                    else None
                )

            l, t, r, b, px = wait(zoomed, 4)
            print(
                "Checking zoomed handles at",
                px,
                "physical pixels per egui point on",
                unit,
                "Windows scale",
                flush=True,
            )
            time.sleep(0.35)
            w, _, frame = capture(hwnd)
            for cx, dx in ((l, 1), (r, -1)):
                for cy, dy in ((t, 1), (b, -1)):
                    # Inside the handle, past the cutout that unzoomed DPI would leave.
                    xh = round(cx + dx * 3.9 * px)
                    yh = round(cy + dy * 1.7 * px)
                    i = (yh * w + xh) * 4
                    assert not purple(int.from_bytes(frame[i : i + 3], "big")), (
                        "zoomed handle was covered",
                        px,
                        xh,
                        yh,
                    )
            chord(48)
        # Restore the starting canvas via Undo before exercising focus loss.
        if canvas()["width"] != 1000:
            u.keybd_event(17, 0, 0, 0)
            try:
                key(90)
            finally:
                u.keybd_event(17, 0, 2, 0)
        x0, y0, x, y = wait_purple()
        wait(lambda: samples()[-1][:2] == (1000, 600))
        # Minimize during a drag, then release while the app has lost focus.
        # Restoration must show the committed layout and the committed sender dimensions.
        frozen = samples()[-1]
        mouse(hwnd, 0x200, x + 1, y + 1)
        mouse(hwnd, 0x201, x + 1, y + 1)
        mouse(hwnd, 0x200, x - 38, y + 20)
        wait(lambda: screen_color(hwnd, (x + x0) // 2, (y + y0) // 2) == 0x26B952)
        u.ShowWindow(hwnd, 6)
        wait(lambda: u.IsIconic(hwnd) and u.GetForegroundWindow() != hwnd)
        u.mouse_event(4, 0, 0, 0, 0)
        u.ShowWindow(hwnd, 9)
        u.SetForegroundWindow(hwnd)
        wait_purple()
        assert observed[-1][:2] == initial_css and canvas()["width"] == 1000
        assert samples()[-1][:2] == frozen[:2]
        assert len({v[2] for v in observed}) == 1
        (profile / "panel-finished").touch()
        assert probe.wait(5) == 0
        print(
            "PASS visible preview, frozen receiver, clipping, handles, modal, hidden, paused, and restored output",
            observed[-1],
            profile,
            flush=True,
        )
    finally:
        (profile / "panel-finished").touch()
        if probe.poll() is None:
            probe.wait(6)
        if u.GetAsyncKeyState(1) & 0x8000:
            u.mouse_event(4, 0, 0, 0, 0)
        u.SetCursorPos(saved_cursor.x, saved_cursor.y)
        if hwnd:
            u.PostMessageW(hwnd, 0x10, 0, 0)
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.terminate()
            proc.wait(10)
        if previous_window and u.IsWindow(previous_window):
            u.SetForegroundWindow(previous_window)
server.shutdown()
