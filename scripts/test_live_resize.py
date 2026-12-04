import ctypes as C
from ctypes import wintypes as W
import json, os, re, subprocess, sys, tempfile, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from desktop_probe import (
    capture,
    mouse,
    quit_app,
    screen_color,
    u,
    wait,
    window_for,
    process_tree_ids,
    cpu_seconds,
    performance_counter,
    counter_frequency,
)
from project_fixture import write_project
from desktop_controls import click_control, client_point, control, elements, find
from resize_timing import first_visible, capture_path

repo = Path(__file__).resolve().parents[1]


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


doc = b"""<!doctype html><style>html,body{margin:0}main{position:fixed;inset:0;mask:linear-gradient(to right,black 13%,transparent 13% 23%,black 23%)}@media(max-width:990px){main{background:rgb(82,185,38)!important}}</style><main></main><script>
let n=0, session=Math.random(); function draw(){document.querySelector('main').style.background='rgb(78,18,'+(180+(++n)%75)+')';requestAnimationFrame(draw)}draw();
function report(){fetch('/size/'+innerWidth+'/'+innerHeight+'/'+session)}onresize=report;report();</script>"""
if os.getenv("URL2SPOUT_STATIC_FIXTURE") == "1":
    doc = doc.replace(b";requestAnimationFrame(draw)", b"")
page_scale = float(os.getenv("URL2SPOUT_TEST_PAGE_SCALE", "1"))
initial_css = [str(round(d / page_scale)) for d in (1000, 600)]
doc = doc.replace(b"990px", f"{int(990 / page_scale)}px".encode())
observed = []
layout_events = []


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/size/"):
            size = self.path.split("/")[2:]
            layout_events.append((time.perf_counter(), size))
            observed.append(size)
        self.send_response(200)
        self.end_headers()
        self.wfile.write(doc if self.path == "/" else b"")

    def log_message(self, *args):
        pass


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


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
Thread(target=server.serve_forever, daemon=True).start()
for engine in sys.argv[1:] or ["cef", "webview2"]:
    observed.clear()
    layout_events.clear()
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
    settings = write_project(profile, [source, dict(source, id=2, label="Stopped", name=name + "-stopped")], [1])
    saved_project = settings.read_bytes()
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
        wait(lambda: u.GetForegroundWindow() == hwnd)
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
            assert u.GetForegroundWindow() == hwnd, "test window lost keyboard focus"
            u.keybd_event(code, 0, 0, 0)
            time.sleep(0.05)
            u.keybd_event(code, 0, 2, 0)

        def canvas():
            # Read exact applied dimensions from the visible status. CSS viewport
            # dimensions are rounded independently at fractional page scales.
            for n in elements(hwnd):
                match = re.match(r"(\d+) × (\d+) +·",n["name"])
                if match:
                    return dict(width=int(match[1]), height=int(match[2]))
            raise AssertionError("Selected source has no visible size")

        def reads():
            rows = (profile / "metrics.tsv").read_text().splitlines()
            return int(rows[-1].split()[4])

        def wait_purple():
            return wait(lambda: bounds(hwnd))

        # Establish visible pixels before changing the window, independently
        # of the page reporting its viewport and the receiver getting a frame.
        wait_purple()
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
        actual_path = capture_path(
            (profile / "metrics.tsv").read_text().splitlines()[-1], mode
        )
        if os.getenv("URL2SPOUT_HIDDEN_DRAG_ONLY") == "1":
            click_control(hwnd, "Hide preview" if bounds(hwnd) else "Show preview")
            wait(lambda: not bounds(hwnd) and json.loads((profile / "workspace-session.json").read_text())["preferences"].get("energy_saving", False))
            for cancel in (True, False):
                mouse(hwnd, 0x200, x + 1, y + 1)
                mouse(hwnd, 0x201, x + 1, y + 1)
                mouse(hwnd, 0x200, x - 38, y + 20)
                start = performance_counter()
                time.sleep(0.8)
                held = [r for r in sample_log() if r[-1] >= start]
                assert len(held) > 5 and all(r[:2] == (1000, 600) for r in held), held
                assert len({r[3:6] for r in held}) > 3, held
                assert all(s[:2] == initial_css for s in observed), observed
                assert settings.read_bytes() == saved_project
                if cancel:
                    key(27)
                mouse(hwnd, 0x202, x - 38, y + 20)
                if cancel:
                    time.sleep(0.25)
                    assert canvas()["width"] == 1000 and samples()[-1][:2] == (1000, 600)
                else:
                    wait(lambda: canvas()["width"] < 1000)
                    size = tuple(canvas().values())
                    wait(lambda: samples()[-1][:2] == size)
                    assert len({v[2] for v in observed}) == 1
                print(engine, "hidden drag", "cancel" if cancel else "commit",
                      "distinct receiver pixels", len({r[3:6] for r in held}), "final", samples()[-1][:2], flush=True)
            (profile / "panel-finished").touch()
            assert probe.wait(5) == 0
            assert settings.read_bytes() == saved_project
            continue
        if os.getenv("URL2SPOUT_BREAKPOINT_ONLY") == "1":
            frequency = counter_frequency()

            def now():
                return performance_counter() / frequency

            cpu_samples = []

            def sample_cpu():
                start = now()
                total = cpu_seconds(ids)
                cpu_samples.append(((start + now()) / 2, total))

            ids = process_tree_ids(proc.pid)
            mouse(hwnd, 0x200, x + 1, y + 1)
            mouse(hwnd, 0x201, x + 1, y + 1)
            pt = W.POINT(x - 38, y + 20)
            u.ClientToScreen(hwnd, C.byref(pt))
            sample_cpu()
            qpc = performance_counter()
            moved = qpc / frequency
            u.SetCursorPos(pt.x, pt.y)

            hold = float(os.getenv("URL2SPOUT_HOLD_SECONDS", "1"))
            poll_ms = []
            pixel_values = {}

            def green(delay=True):
                start = time.perf_counter()
                if delay:
                    time.sleep(0.004)
                pixel = screen_color(hwnd, (x + x0) // 2, (y + y0) // 2)
                pixel_values[hex(pixel)] = pixel_values.get(hex(pixel), 0) + 1
                poll_ms.append(
                    (
                        (time.perf_counter() - start) * 1000,
                        u.GetForegroundWindow() == hwnd,
                    )
                )
                return pixel == 0x26B952

            elapsed = first_visible(green, now, moved, hold)
            while now() - moved < hold:
                green()
            # Independently read the composed client area once while still held.
            frame_w, frame_h, frame = capture(hwnd)
            xc, yc = (x + x0) // 2, (y + y0) // 2
            off = (yc * frame_w + xc) * 4
            center_rgb = frame[off : off + 3][::-1].hex()
            exact_green = frame.count(bytes.fromhex("26b952ff"))
            pixels_before_release = dict(pixel_values)
            polls = len(poll_ms)
            max_poll = max(x[0] for x in poll_ms)
            focus = all(x[1] for x in poll_ms)
            up = mouse(
                hwnd, 0x202, x - 38, y + 20, settle=False, before_button=sample_cpu
            )
            released = up / frequency
            # Start observing immediately. No sleep or receiver-file access
            # separates the button-up event and the first desktop read.
            after_release = first_visible(lambda: green(False), now, released, 3)
            (t0, c0), (t1, c1) = cpu_samples
            cpu_cores = (c1 - c0) / (t1 - t0)
            held = [r for r in sample_log() if qpc <= r[-1] < up]
            assert len(held) > 3 and all(r[:2] == (1000, 600) for r in held), held
            layout = next(
                (
                    round((t - moved) * 1000, 2)
                    for t, sz in layout_events
                    if t >= moved and sz[0] != initial_css[0]
                ),
                None,
            )
            print(
                json.dumps(
                    dict(
                        engine=engine,
                        mode=mode,
                        actual_path=actual_path,
                        scale=page_scale,
                        hold_cpu_cores=round(cpu_cores, 3),
                        held_samples=len(held),
                        held_frame_ids=len({r[2] for r in held}),
                        move_to_visible_ms=None
                        if elapsed is None
                        else round(elapsed * 1000, 2),
                        move_to_release_ms=round((released - moved) * 1000, 2),
                        cpu_sample_ms=round((t1 - t0) * 1000, 2),
                        release_to_green_ms=None
                        if after_release is None
                        else round(after_release * 1000, 2),
                        resize_callback_ms=layout,
                        screen_polls=polls,
                        max_poll_ms=round(max_poll, 2),
                        foreground_held=focus,
                        pixels_before_release=pixels_before_release,
                        dib_center_rgb=center_rgb,
                        dib_green_count=exact_green,
                        post_release_green=after_release is not None,
                    )
                ),
                flush=True,
            )
            if os.getenv("URL2SPOUT_TEST_TRACE_REPAINT") == "1":
                time.sleep(0.4)
                trace = (profile / "viewport-paint.tsv").read_text().splitlines()
                pending = None
                events = []
                for line in trace:
                    event, w, h = line.split()
                    if event == "viewport":
                        pending = (w, h)
                    elif event == "eligible":
                        pending = None
                    elif event == "retry":
                        assert pending == (w, h), (
                            "retry after eligible paint",
                            line,
                            trace,
                        )
                    events.append(event)
                assert pending is None and "eligible" in events, trace
                if os.getenv("URL2SPOUT_TEST_DROP_CEF_RESIZED_PAINT") == "1":
                    assert "retry" in events, trace
                print("Resolved viewport paints:", trace, flush=True)
            legacy = os.getenv("URL2SPOUT_EXPECT_RELEASE_ONLY") == "1"
            assert (
                focus and after_release is not None and (elapsed is None) == legacy
            ), (elapsed, legacy, observed)
            continue
        width, _, bgra = capture(hwnd)

        def color_at(x, y):
            i = 4 * (y * width + x)
            return int.from_bytes(bgra[i : i + 3], "big")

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
        def choose_row(first):
            click_control(hwnd, "Resize QA" if first else "Stopped","Button")

        choose_row(False)
        wait(lambda: not bounds(hwnd))
        choose_row(True)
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
        click_control(hwnd, "Hide preview" if bounds(hwnd) else "Show preview")
        wait(lambda: not bounds(hwnd))
        hidden_reads = reads()
        time.sleep(1.2)
        assert hidden_reads == reads()
        assert (profile / "metrics.tsv").read_text().splitlines()[-1].split()[5] == "0"
        click_control(hwnd, "Hide preview" if bounds(hwnd) else "Show preview")
        wait_purple()
        # Move a delete confirmation across the page and click its Cancel button there.
        click_control(hwnd,"Delete source · Stopped","Button")
        heading = control(hwnd,"Delete this source?","Text")
        # Drag the unoccupied title strip between the selectable heading and Close.
        close = control(hwnd,"Close","Button")
        drag = dict(heading,x=(heading["x"]+heading["w"]+close["x"])/2,w=0)
        cx,cy = client_point(hwnd,drag)
        before = client_point(hwnd,control(hwnd,"Cancel","Button"))
        dest = (cx+(x+x0)//2-before[0],cy+(y+y0)//2-before[1])
        mouse(hwnd,0x200,cx,cy)
        mouse(hwnd,0x201,cx,cy)
        mouse(hwnd,0x200,*dest)
        mouse(hwnd,0x202,*dest)
        cancel = control(hwnd,"Cancel","Button")
        xx, yy = client_point(hwnd,cancel)
        assert x0 < xx < x and y0 < yy < y, ("delete confirmation did not move over the preview",before,(xx,yy),dest,(x0,y0,x,y))
        c = screen_color(hwnd,xx,yy)
        assert ((c >> 8) & 255) != 18, ("dialog hidden under page",hex(c))
        click_control(hwnd,"Cancel","Button")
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
        # Return the handle to its starting point, without an edit or save.
        saved_at = settings.stat().st_mtime_ns
        mouse(hwnd, 0x200, x + 1, y + 1)
        mouse(hwnd, 0x201, x + 1, y + 1)
        mouse(hwnd, 0x200, x - 38, y + 20)
        wait(lambda: screen_color(hwnd, (x + x0) // 2, (y + y0) // 2) == 0x26B952)
        mouse(hwnd, 0x200, x + 1, y + 1)
        wait_purple()
        mouse(hwnd, 0x202, x + 1, y + 1)
        assert settings.read_bytes() == saved_project and saved_at == settings.stat().st_mtime_ns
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
        completed = wait(
            lambda: next(
                (
                    row.split()
                    for row in reversed(
                        (profile / "metrics.tsv").read_text().splitlines()
                    )
                    if len(row.split()) >= 8
                    and int(row.split()[6]) > 0
                    and int(row.split()[7]) > 0
                ),
                None,
            )
        )
        print(
            "UI gesture duration (us), offered viewport updates",
            completed[6:8],
            flush=True,
        )
        dims = tuple(canvas().values())
        wait(lambda: samples()[-1][:2] == dims and samples()[-1][4] == 185)
        assert all(r[:2] in [(1000, 600), dims] for r in samples())
        # Undo, pause, then repeat the edit. Preview reflows while output is paused.
        assert u.GetForegroundWindow() == hwnd
        u.keybd_event(17, 0, 0, 0)
        try:
            key(90)
        finally:
            u.keybd_event(17, 0, 2, 0)
        wait_purple()
        wait(lambda: samples()[-1][:2] == (1000, 600))
        click_control(hwnd,"Pause output · Resize QA","Button")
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
        click_control(hwnd,"Resume output · Resize QA","Button")
        resumed_size = tuple(canvas().values())
        wait(lambda: samples()[-1][:2] == resumed_size)
        # Playback transitions are history entries too. Undo Resume and the
        # committed resize, then resume the previously paused source at its old size.
        click_control(hwnd, "Undo", "Button")
        control(hwnd, "Resume output · Resize QA", "Button")
        click_control(hwnd, "Undo", "Button")
        assert tuple(canvas().values()) == (1000, 600)
        click_control(hwnd, "Resume output · Resize QA", "Button")
        wait_purple()
        if os.getenv("URL2SPOUT_TEST_PREVIEW_DELAY") == "1":

            def chord(code):
                assert u.GetForegroundWindow() == hwnd
                u.keybd_event(17, 0, 0, 0)
                try:
                    key(code)
                finally:
                    u.keybd_event(17, 0, 2, 0)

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
        assert settings.read_bytes() == saved_project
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
        try:
            if hwnd and proc.poll() is None:
                dirty = any(n["name"].endswith(" *") for n in elements(hwnd))
                quit_app(proc.pid)
                deadline = time.monotonic() + 4
                while dirty and proc.poll() is None and u.IsWindow(hwnd) and time.monotonic() < deadline:
                    if find(hwnd, "Don't Save"):
                        click_control(hwnd, "Don't Save")
                        break
            proc.wait(timeout=10)
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(10)
        if previous_window and u.IsWindow(previous_window):
            u.SetForegroundWindow(previous_window)
server.shutdown()
