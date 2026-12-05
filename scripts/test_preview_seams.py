"""Scan the captured four-corner fixture for lines inside its flat markers."""

import argparse
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import zlib

from desktop_controls import click_control, control, repo
from desktop_probe import capture, mouse, quit_app, u, wait, window_for
from project_fixture import write_project


def screen_rgb(hwnd):
    assert u.GetForegroundWindow() == hwnd, "Test window lost foreground"
    w, h, bgra = capture(hwnd)
    rgb = bytearray(3 * w * h)
    for dest, src in enumerate([2, 1, 0]):
        rgb[dest::3] = bgra[src::4]
    return w, h, bytes(rgb)


def png(path, frame=None):
    # Our desktop proof screenshots are non-interlaced RGB with PNG filter 0.
    if frame is None:
        data = path.read_bytes()
        header = 8
        chunks = []
        while header < len(data):
            size, kind = struct.unpack_from(">I4s", data, header)
            payload = data[header + 8 : header + 8 + size]
            header += size + 12
            if kind == b"IHDR":
                w, h, depth, color, _, _, interlace = struct.unpack(">IIBBBBB", payload)
                assert (depth, color, interlace) == (8, 2, 0)
            if kind == b"IDAT":
                chunks.append(payload)
        raw = zlib.decompress(b"".join(chunks))
        stride = 3 * w + 1
        assert len(raw) == h * stride and not any(raw[::stride]), (
            "Unsupported PNG row filter"
        )
        return (
            w,
            h,
            b"".join(raw[i + 1 : i + stride] for i in range(0, len(raw), stride)),
        )
    w, h, rgb = frame
    stride = 3 * w
    raw = b"".join(b"\0" + rgb[i : i + stride] for i in range(0, len(rgb), stride))

    def chunk(kind, value):
        return (
            struct.pack(">I", len(value))
            + kind
            + value
            + struct.pack(">I", zlib.crc32(kind + value))
        )

    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 6))
        + chunk(b"IEND", b"")
    )


def markers(frame):
    w, h, rgb = frame
    swatches = [(255, 0, 0), (0, 255, 0), (0, 0, 255)]
    boxes = []
    for color in swatches:
        # Search each row for a contiguous swatch, ignoring an RGB match if it
        # starts between pixels (e.g. repeated pure red also spells green).
        scan = re.compile(b"(?:" + bytes(color) + b"){12,}")
        spans = [
            (m.start() // 3, y, m.end() // 3 - 1)
            for y in range(h)
            for m in scan.finditer(rgb[y * 3 * w : (y + 1) * 3 * w])
            if m.start() % 3 == 0
        ]
        if not spans:
            return None
        boxes.append(
            (
                min(x for x, _, _ in spans),
                spans[0][1],
                max(r for _, _, r in spans),
                spans[-1][1],
            )
        )
    return boxes


def check(frame, boxes, dpi, aspect=None):
    w, _, rgb = frame
    (left, top, _, _), (trl, _, right, _), (_, blt, _, bottom) = boxes
    if aspect:
        assert abs((right - left) / (bottom - top) - aspect) < 0.025, (
            f"Unexpected preview shape {boxes}"
        )
    colors = [(255, 0, 0), (0, 255, 0), (0, 0, 255)]
    boxes = boxes + [(trl, blt, right, bottom)]
    errors = []
    yellow_shades = set()

    def pixel(x, y):
        i = (y * w + x) * 3
        return tuple(rgb[i : i + 3])

    for index, (x0, y0, x1, y1) in enumerate(boxes):
        for y in range(y0 + 2, y1 - 1):
            # Exclude sides and corner handles. A horizontal composition join
            # still crosses the full interior width.
            for x in range(x0 + (x1 - x0) // 4, x1 - (x1 - x0) // 4, 4):
                c = pixel(x, y)
                if index < 3:
                    ok = c == colors[index]
                else:
                    # 50% yellow over either checker shade, including AA between shades.
                    yellow_shades.add(c)
                    ok = 152 <= c[0] <= 159 and 155 <= c[1] <= 162 and 28 <= c[2] <= 35
                if not ok:
                    errors.append(
                        f"{('red', 'lime', 'blue', 'half-alpha yellow')[index]} at ({x},{y}) RGB{c}"
                    )
                    break
            else:
                continue
            break

    # Verify the center of each selection edge and the handle protruding
    # beyond each corner, which cannot be mistaken for the selection outline.
    accent = (142, 218, 201)

    def near(x, y, n):
        return any(
            pixel(x + dx, y + dy) == accent
            for dx in range(-n, n + 1)
            for dy in range(-n, n + 1)
        )

    edge = round(3 * dpi / 96)
    for x, y in [
        ((left + right) // 2, top),
        ((left + right) // 2, bottom),
        (left, (top + bottom) // 2),
        (right, (top + bottom) // 2),
    ]:
        assert near(x, y, edge), f"Selection outline missing near ({x},{y})"
    for x, sx in [(left, -1), (right, 1)]:
        for y, sy in [(top, -1), (bottom, 1)]:
            dx0 = round(3 * dpi / 96)
            dx1 = round(7 * dpi / 96)
            assert any(
                pixel(x + sx * dx, y + sy * dy) == accent
                for dx in range(dx0, dx1 + 1)
                for dy in range(dx0, dx1 + 1)
            ), f"Handle missing near ({x},{y})"
            # Fully exposed checkerboard among the colored pixels indicates
            # a rectangular hole underneath the rounded corner handle.
            checker = {(51, 57, 58), (60, 66, 67)}
            for dy in range(2, dx1 + 1):
                for dx in range(2, dx1 + 1):
                    at = (x - sx * dx, y - sy * dy)
                    assert pixel(*at) not in checker, f"Corner cutout at {at}"
    assert not errors, "Interior seam: " + "; ".join(errors)
    assert any(c[0] <= 154 for c in yellow_shades) and any(
        c[0] >= 157 for c in yellow_shades
    ), "Both checker shades must remain visible through the yellow marker"
    return f"marker bounds {boxes}"


def exercise(engine, out):
    app = repo / f"target/{engine}-verification/url2spout.exe"
    with tempfile.TemporaryDirectory(
        prefix="url2spout-seams-", ignore_cleanup_errors=True
    ) as tmp:
        profile = Path(tmp)
        sender = f"SeamsQA-{engine}-{os.getpid()}"
        project = write_project(
            profile,
            [
                dict(
                    id=1,
                    label="Corner markers",
                    name=sender,
                    address=(repo / "tests/fixtures/dual-static.html").as_uri(),
                    css="",
                    canvas=dict(width=1920, height=1080, fps=24, scale=1),
                    sizes_linked=False,
                    stream_size=dict(width=1080, height=1080),
                )
            ],
            [1],
            dark=True,
        )
        env = dict(os.environ, URL2SPOUT_PROFILE=tmp, URL2SPOUT_BENCHMARK="1")
        previous = u.GetForegroundWindow()
        cursor = W.POINT()
        u.GetCursorPos(C.byref(cursor))
        proc = subprocess.Popen([app], cwd=app.parent, env=env)
        try:
            hwnd = wait(lambda: window_for(proc.pid), 60)
            u.ShowWindow(hwnd, 9)
            u.SetForegroundWindow(hwnd)
            wait(lambda: u.GetForegroundWindow() == hwnd)
            control(hwnd, project.name)
            dpi = u.GetDpiForWindow(hwnd)
            assert (5 * dpi) % 96, (
                f"Need fractional corner inset for regression; screen DPI is {dpi}"
            )
            for view, aspect in [("Browser", 1920 / 1080), ("Stream", 1)]:
                click_control(hwnd, view + " output")
                control(
                    hwnd,
                    "1920 × 1080   ·   24 fps"
                    if view == "Browser"
                    else "1080 × 1080   ·   24 fps",
                )

                def ready():
                    metrics = profile / "metrics.tsv"
                    if not metrics.exists():
                        return None
                    rows = metrics.read_text().splitlines()
                    if not rows or rows[-1].split()[5:6] != ["1"]:
                        return None
                    frame = screen_rgb(hwnd)
                    boxes = markers(frame)
                    if boxes:
                        measured = (boxes[1][2] - boxes[0][0]) / (
                            boxes[2][3] - boxes[0][1]
                        )
                        if abs(measured - aspect) < 0.025:
                            return frame, boxes

                frame, boxes = wait(ready, 35)
                # Hover the actual top-right corner while its desktop visual is on
                # top. Input still reaches the egui hit target and the status bar.
                _, top, right, _ = boxes[1]
                mouse(hwnd, 0x200, right, top)
                description = (
                    "Resize the browser window"
                    if view == "Browser"
                    else "Resize the stream independently"
                )
                control(
                    hwnd,
                    f"Drag  {description}     Shift+Drag  Keep proportions     Esc  Cancel resize",
                    "Text",
                )
                frame = screen_rgb(hwnd)
                path = out / f"seams-{engine}-{view.lower()}.png"
                png(path, frame)
                print(
                    f"{engine} {view} DPI {dpi} direct=1 {path}: {check(frame, boxes, dpi, aspect)}",
                    flush=True,
                )
            subprocess.run(
                [app.parent / "receiver.exe", sender, "dual-seam"],
                check=True,
                timeout=12,
                env=env,
                creationflags=subprocess.CREATE_NO_WINDOW,
            )
            print(
                f"{engine} Spout receiver passed dual-seam on the 1080 × 1080 frame",
                flush=True,
            )
        finally:
            if proc.poll() is None:
                try:
                    quit_app(proc.pid)
                    proc.wait(8)
                finally:
                    if proc.poll() is None:
                        proc.terminate()
                        proc.wait(12)
            u.SetCursorPos(cursor.x, cursor.y)
            if previous and u.IsWindow(previous):
                u.SetForegroundWindow(previous)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("engines", nargs="*")
    p.add_argument(
        "--capture", type=Path, help="Check an existing unfiltered RGB test screenshot"
    )
    p.add_argument("--dpi", type=int, default=144, help="DPI for an existing capture")
    p.add_argument("--out", type=Path, default=repo / "target")
    args = p.parse_args()
    if args.capture:
        frame = png(args.capture)
        boxes = markers(frame)
        assert boxes, "Missing corner fixture"
        print(check(frame, boxes, args.dpi))
    else:
        args.out.mkdir(exist_ok=True, parents=True)
        for engine in args.engines or ["webview2", "cef"]:
            if engine not in ("webview2", "cef"):
                p.error("unknown verification backend")
            exercise(engine, args.out)
