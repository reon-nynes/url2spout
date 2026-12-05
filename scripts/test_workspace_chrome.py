"""Exercise the real workspace at two sizes with an isolated profile in each language.

Run after staging a verification build. Requires exclusive use of the Windows desktop.
Writes client-area screenshots to target/ui-polish-<language>-<view>.png.
"""

import argparse
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import subprocess
import tempfile
import time

from desktop_controls import click_control, client_point, control, elements, repo
from desktop_probe import capture, mouse, quit_app, u, wait, window_for
from project_fixture import write_project
from test_output_tools import screenshot


def exercise(executable, locale):
    def tr(en, zh):
        return zh if locale == "zh-CN" else en

    def right(e):
        return e["x"] + e["w"]

    def bottom(e):
        return e["y"] + e["h"]

    with tempfile.TemporaryDirectory(
        prefix="url2spout-chrome-", ignore_cleanup_errors=True
    ) as tmp:
        profile = Path(tmp)
        page = profile / "studio.html"
        page.write_text(
            """<!doctype html><meta charset=utf-8><style>
            *{box-sizing:border-box}body{margin:0;background:#11252e;color:#e7ebe4;font:36px 'Segoe UI'}
            main{position:absolute;inset:8%;border-top:4px solid #79beb0;padding:4% 0}
            header{font:600 25px 'Segoe UI';letter-spacing:.14em;color:#9bdacd}
            h1{font-size:112px;font-weight:550;line-height:1.06;margin:.55em 0 .14em}
            footer{position:absolute;bottom:2%;font-size:27px;color:#a3b8ba}</style>
            <main><header>STUDIO FEED &nbsp;/&nbsp; 01</header><h1>Local preview</h1>
            <footer>1280 × 720 &nbsp;·&nbsp; Spout output</footer></main>""",
            encoding="utf-8",
        )
        first = tr("Studio feed", "演播室画面")
        other = tr("Standby page", "备用网页")
        project = write_project(
            profile,
            [
                dict(
                    id=i,
                    label=label,
                    name=f"Studio {i} - {os.getpid()}",
                    address="./studio.html",
                    css="",
                    canvas=dict(width=1280, height=720, fps=24, scale=1),
                )
                for i, label in enumerate([first, other], 1)
            ],
            [1],
            language=locale,
            dark=False,
        )
        previous = u.GetForegroundWindow()
        cursor = W.POINT()
        u.GetCursorPos(C.byref(cursor))
        proc = subprocess.Popen(
            [str(executable)],
            cwd=executable.parent,
            env=dict(os.environ, URL2SPOUT_PROFILE=tmp),
        )
        try:
            hwnd = wait(lambda: window_for(proc.pid), 60)
            u.ShowWindow(hwnd, 9)
            u.SetForegroundWindow(hwnd)
            wait(lambda: u.GetForegroundWindow() == hwnd)
            control(hwnd, project.name, seconds=60)
            dpi = u.GetDpiForWindow(hwnd) / 96
            work = W.RECT()
            assert u.SystemParametersInfoW(0x30, 0, C.byref(work), 0)

            def resize(width, height):
                w = min(round(width * dpi), work.right - work.left)
                h = min(round(height * dpi), work.bottom - work.top)
                assert u.SetWindowPos(
                    hwnd,
                    None,
                    work.left + (work.right - work.left - w) // 2,
                    work.top + (work.bottom - work.top - h) // 2,
                    w,
                    h,
                    4,
                )
                time.sleep(0.35)
                u.SetForegroundWindow(hwnd)
                wait(lambda: u.GetForegroundWindow() == hwnd)

            def image(name):
                path = repo / "target" / f"ui-polish-{locale}-{name}.png"
                screenshot(hwnd, path)
                print(f"Captured {path}", flush=True)

            def geometry():
                client = W.RECT()
                origin = W.POINT()
                assert u.GetClientRect(hwnd, C.byref(client))
                assert u.ClientToScreen(hwnd, C.byref(origin))
                return origin.x + client.right, origin.y + client.bottom

            def node(nodes, name, role=None):
                return next(
                    e
                    for e in nodes
                    if e["name"] == name
                    and (role is None or e["type"] == f"ControlType.{role}")
                )

            def hover(e):
                mouse(hwnd, 0x200, *client_point(hwnd, e))

            def footer_hint(e, prefix):
                hover(e)
                _, base = geometry()

                def hinted():
                    return next(
                        (
                            n
                            for n in elements(hwnd)
                            if n["name"].startswith(tr("Click", "单击") + "  " + prefix)
                            and bottom(n) > base - 35 * dpi
                        ),
                        None,
                    )

                try:
                    wait(hinted, 8)
                except RuntimeError:
                    image("failed-hover")
                    raise AssertionError(
                        (
                            e,
                            prefix,
                            [n for n in elements(hwnd) if bottom(n) > base - 35 * dpi],
                            geometry(),
                            u.GetForegroundWindow(),
                            hwnd,
                        )
                    ) from None

            quit_label = tr("Quit application", "彻底退出")
            settings = tr("Settings", "设置")
            save_as = tr("Save project as", "工程另存为")
            preview = tr("Hide preview", "隐藏预览")
            close = tr("Close", "关闭")

            def verify_sync():
                browser = tr("Browser output", "浏览器输出")
                stream = tr("Stream output", "流输出")
                sync_browser = tr("Sync to stream", "与流输出同步")
                sync_stream = tr("Sync to browser", "与浏览器输出同步")
                linked = tr("Sizes linked.", "尺寸已同步。")
                separate = tr("Independent sizes.", "尺寸独立。")
                undo = tr("Undo", "撤销")

                def label_size(w, h):
                    control(hwnd, f"{w} × {h}   ·   24 fps", "Text")

                def background(state):
                    sync = control(hwnd, sync_browser, "Button")
                    footer_hint(sync, linked if state == "linked" else separate)
                    # Both screenshots use the same source, view and parked pointer.
                    # Wait for egui to finish the hover animation before sampling.
                    hover(control(hwnd, first, "Text"))
                    time.sleep(0.25)
                    x, y = client_point(hwnd, sync)
                    dx = round(sync["w"] * 0.41)
                    dy = round(sync["h"] * 0.41)

                    w, _, pixels = capture(hwnd)

                    def rgb(x, y):
                        i = 4 * (y * w + x)
                        return tuple(pixels[i : i + 3][::-1])

                    surface = rgb(x, round(y + sync["h"] / 2 + 4 * dpi))
                    image("sync-" + state)
                    # The button rim and padding must blend into the toolbar.
                    for px in range(round(x - sync["w"] / 2), round(x + sync["w"] / 2)):
                        for py in range(
                            round(y - sync["h"] / 2), round(y + sync["h"] / 2)
                        ):
                            if abs(px - x) >= dx or abs(py - y) >= dy:
                                assert (
                                    max(
                                        abs(a - b) for a, b in zip(rgb(px, py), surface)
                                    )
                                    <= 2
                                ), (
                                    state,
                                    px,
                                    py,
                                    rgb(px, py),
                                    surface,
                                )
                    expected = (47, 123, 70) if state == "linked" else (163, 55, 58)
                    assert any(
                        rgb(px, py) == expected
                        for px in range(x - dx, x + dx)
                        for py in range(y - dy, y + dy)
                    ), (state, expected)
                    print(
                        f"{locale} {state} sync glyph {expected}, toolbar {surface}",
                        flush=True,
                    )
                    return tuple(sync[k] for k in ("x", "y", "w", "h"))

                linked_bounds = background("linked")
                click_control(hwnd, stream)
                click_control(hwnd, "1080p", "Button")
                click_control(hwnd, tr("Apply changes", "应用更改"), "Button")
                label_size(1920, 1080)
                click_control(hwnd, browser)
                label_size(1280, 720)
                assert linked_bounds == background("detached")
                # The active tab adopts the other side's dimensions in both directions.
                click_control(hwnd, sync_browser, "Button")
                label_size(1920, 1080)
                footer_hint(control(hwnd, sync_browser), linked)
                click_control(hwnd, undo)
                label_size(1280, 720)
                click_control(hwnd, stream)
                label_size(1920, 1080)
                footer_hint(control(hwnd, sync_stream), separate)
                click_control(hwnd, sync_stream)
                label_size(1280, 720)
                footer_hint(control(hwnd, sync_stream), linked)
                click_control(hwnd, undo)
                label_size(1920, 1080)
                click_control(hwnd, undo)
                label_size(1280, 720)
                control(hwnd, project.name, "Text")
                click_control(hwnd, browser)

            def toolbar(compact):
                nodes = elements(hwnd)
                quit_button = node(nodes, quit_label, "Button")
                setting = node(nodes, settings, "Button")
                edge, _ = geometry()
                assert 0 <= edge - right(quit_button) <= 28 * dpi, (edge, quit_button)
                assert quit_button["x"] > right(setting)
                assert all(
                    n["name"] not in {"Browser sources", "浏览器来源", "Ready", "就绪"}
                    for n in nodes
                )
                controls = [
                    node(nodes, label)
                    for label in [
                        tr("Browser output", "浏览器输出"),
                        tr("Stream output", "流输出"),
                        tr("Main", "主工具"),
                        tr("Pointer", "指针"),
                        tr("Sync to stream", "与流输出同步"),
                        tr("Fit view", "适配视图"),
                        "100%",
                        tr("Reload", "重新加载"),
                        preview,
                    ]
                ]
                for a, b in zip(controls, controls[1:]):
                    assert (
                        right(a) <= b["x"] + 1
                        and abs(a["y"] + a["h"] / 2 - b["y"] - b["h"] / 2) < 4 * dpi
                    ), (a, b)
                assert (
                    any(
                        n["name"] == tr("Properties", "属性")
                        and n["type"] == "ControlType.Button"
                        for n in nodes
                    )
                    == compact
                )
                return nodes

            resize(1230, 765)
            click_control(hwnd, first, "Button")
            control(hwnd, tr("1 live", "1 路正在输出"), seconds=25)
            nodes = toolbar(False)
            footer_hint(
                node(nodes, save_as), tr("Save the current project", "将当前工程另存为")
            )
            footer_hint(
                node(nodes, preview), tr("Hide the local preview", "隐藏本地预览")
            )
            row = node(nodes, other, "Button")
            footer_hint(row, tr("Select this source", "选择此来源"))
            duplicate_label = tr("Duplicate source", "复制来源")
            duplicate = next(
                n
                for n in elements(hwnd)
                if n["name"].startswith(duplicate_label)
                and row["y"] <= n["y"] + n["h"] / 2 <= bottom(row)
            )
            footer_hint(
                duplicate, tr("Create a copy of this source", "使用当前设置创建")
            )
            image("source-actions")
            lock = tr("Lock aspect ratio", "锁定宽高比")
            unlock = tr("Unlock aspect ratio", "解锁宽高比")
            click_control(hwnd, lock)
            control(hwnd, unlock)
            click_control(hwnd, tr("Stream output", "流输出"))
            control(hwnd, lock)
            click_control(hwnd, tr("Browser output", "浏览器输出"))
            control(hwnd, unlock)
            hover(node(nodes, save_as))
            image("wide")
            verify_sync()
            resize(880, 540)
            nodes = toolbar(True)
            footer_hint(
                node(nodes, preview), tr("Hide the local preview", "隐藏本地预览")
            )
            image("compact")
            click_control(hwnd, settings, "Button")
            heading_close = control(hwnd, close, "Button")
            heading_title = control(hwnd, settings, "Text")

            def bounds(e):
                return tuple(e[k] for k in ("x", "y", "w", "h"))

            def assert_fixed_header():
                assert bounds(control(hwnd, close, "Button")) == bounds(heading_close)
                assert bounds(control(hwnd, settings, "Text")) == bounds(heading_title)

            language = control(hwnd, tr("Language", "语言"))
            x, y = client_point(hwnd, language)
            mouse(hwnd, 0x200, x + round(12 * dpi), y + round(45 * dpi))
            pt = W.POINT()
            u.GetCursorPos(C.byref(pt))
            assert u.GetForegroundWindow() == hwnd and u.WindowFromPoint(pt) == hwnd
            for _ in range(8):
                u.mouse_event(0x800, 0, 0, -6 * 120, 0)
                time.sleep(0.06)
            time.sleep(0.25)
            after = elements(hwnd)
            fixed = node(after, close, "Button")
            assert fixed["x"] == heading_close["x"] and fixed["y"] == heading_close["y"]
            assert any(
                n["name"] == quit_label
                and n["y"] > bottom(fixed)
                and bottom(n) <= geometry()[1]
                for n in after
            ), after
            assert all(
                bottom(n) < bottom(fixed) or n["y"] < language["y"] - 3 * dpi
                for n in after
                if n["name"] == language["name"]
            ), "Settings did not scroll"
            default_lock = control(hwnd, lock, "Button")
            assert default_lock["y"] >= bottom(fixed)
            assert right(default_lock) + 6 * dpi <= right(fixed), (
                "Missing gutter beside default aspect lock"
            )
            click_control(hwnd, lock, "Button")
            assert bounds(control(hwnd, unlock, "Button")) == bounds(default_lock)
            assert_fixed_header()
            x, y = client_point(hwnd, fixed)
            mouse(hwnd, 0x200, x + round(8 * dpi), y + round(48 * dpi))
            image("settings-bottom")
            click_control(hwnd, unlock, "Button")
            control(hwnd, lock, "Button")
            assert_fixed_header()
            click_control(hwnd, close, "Button")
            click_control(hwnd, quit_label, "Button")
            assert proc.wait(30) == 0
            print(
                f"PASS {locale} workspace, hover help, independent locks, and Settings",
                flush=True,
            )
        finally:
            try:
                if proc.poll() is None:
                    try:
                        quit_app(proc.pid)
                        proc.wait(8)
                    except (RuntimeError, subprocess.TimeoutExpired):
                        proc.kill()
                        proc.wait(10)
            finally:
                u.SetCursorPos(cursor.x, cursor.y)
                if previous and u.IsWindow(previous):
                    u.SetForegroundWindow(previous)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--exe", type=Path, default=repo / "target/webview2-verification/url2spout.exe"
    )
    parser.add_argument("--language", choices=["en", "zh-CN"], action="append")
    args = parser.parse_args()
    for language in args.language or ["zh-CN", "en"]:
        exercise(args.exe.resolve(), language)
