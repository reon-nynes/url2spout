"""Verify real project controls, native dialogs, tray lifecycle, and Spout continuity.

Run in a Windows graphics session after scripts/stage.ps1 -Release -Verification.
Only test processes and files in an isolated temporary profile are targeted.
"""

import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
from urllib.parse import urljoin

from desktop_controls import click_control, control, file_choice, find, repo
from desktop_probe import quit_app, u, wait, window_for
from project_fixture import write_project


def exercise(engine):
    with tempfile.TemporaryDirectory(
        prefix="url2spout-project-", ignore_cleanup_errors=True
    ) as tmp:
        profile = Path(tmp)
        fixture = profile / "overlay.html"
        fixture.write_text(
            "<body style='margin:0'><main style='position:fixed;inset:0'></main><script>"
            "let n=0;function frame(){document.querySelector('main').style.background="
            "'rgb(40,80,'+(++n%232)+')';requestAnimationFrame(frame)}frame()</script>"
        )
        sender = f"ProjectQA-{engine}-{os.getpid()}"
        original = write_project(
            profile,
            [
                dict(
                    id=1,
                    label="Live fixture",
                    name=sender,
                    address=str(fixture),
                    css="",
                    canvas=dict(width=1920, height=1080, fps=24, scale=1),
                )
            ],
            [1],
        )
        initial = original.read_bytes()
        copy = profile / "copies" / "Air.url2spout"
        copy.parent.mkdir()
        empty = profile / "Empty.url2spout"
        session = profile / "workspace-session.json"
        env = dict(os.environ, URL2SPOUT_PROFILE=tmp)
        app = repo / f"target/{engine}-verification/url2spout.exe"
        receiver = app.parent / "receiver.exe"
        previous = u.GetForegroundWindow()
        cursor = W.POINT()
        u.GetCursorPos(C.byref(cursor))
        proc = probe = None

        def launch():
            nonlocal proc, hwnd
            proc = subprocess.Popen([app], cwd=app.parent, env=env)
            hwnd = wait(lambda: window_for(proc.pid), 60)
            u.ShowWindow(hwnd, 9)
            u.SetForegroundWindow(hwnd)
            wait(lambda: u.GetForegroundWindow() == hwnd)

        def click(label, **kwargs):
            print(engine, label, flush=True)
            return click_control(hwnd, label, **kwargs)

        def duplicate():
            click("Actions")
            click("Duplicate")

        def frames():
            log = profile / "panel-receiver.csv"
            if not log.exists():
                return []
            return [
                tuple(map(int, r.split(",")[3:6]))
                for r in log.read_text().splitlines()
                if r.count(",") == 6
            ]

        def moving():
            assert probe.poll() is None, (
                f"continuous receiver exited {probe.returncode}"
            )
            first = wait(lambda: frames() and frames()[-1])
            wait(lambda: frames()[-1] != first, 5)

        def close_square(label="Close"):
            e = click(label, corner=True)
            assert abs(e["w"] - e["h"]) <= 1 and e["w"] >= 24, e

        hwnd = None
        try:
            launch()
            control(hwnd, original.name,seconds=60)
            for label in [
                "New project",
                "Open project",
                "Save project",
                "Save project as",
            ]:
                control(hwnd, label, "Button")
            duplicate()
            control(hwnd, original.name + " *")
            assert original.read_bytes() == initial
            click("Save project")
            saved = json.loads(original.read_bytes())
            assert saved["version"] == 1 and len(saved["sources"]) == 2
            assert saved["sources"][0]["name"] == sender
            click("Save project as")
            file_choice(proc.pid, copy)
            control(hwnd, copy.name)
            click("Save project as")
            file_choice(proc.pid, None)
            control(hwnd, copy.name)
            saved_copy = copy.read_bytes()
            a = json.loads(saved_copy)
            assert [s["key"] for s in a["sources"]] == [
                s["key"] for s in saved["sources"]
            ]
            for s in a["sources"]:
                assert urljoin(copy.as_uri(), s["address"]) == fixture.as_uri(), s
            assert Path(json.loads(session.read_bytes())["last_project"]) == copy
            # A continuous receiver detects any sender loss from this point through Cancel.
            probe = subprocess.Popen([receiver, sender, "panel"], env=env)
            moving()
            duplicate()
            click("New project")
            control(hwnd, "Save applied changes before leaving this project?")
            moving()
            close_square()
            control(hwnd, copy.name + " *")
            bad = profile / "Broken.url2spout"
            bad.write_text("{")
            click("Open project")
            file_choice(proc.pid, bad)
            control(hwnd, copy.name + " *")
            moving()
            copy.chmod(stat.S_IREAD)
            click("Save project")
            control(hwnd, copy.name + " *")
            assert copy.read_bytes() == saved_copy
            assert u.PostMessageW(hwnd, 0x10, 0, 0)
            wait(lambda: not u.IsWindowVisible(hwnd))
            moving()
            subprocess.run(
                [
                    "pwsh",
                    "-NoProfile",
                    "-Command",
                    "Add-Type -Path ./tests/support/AppWindow.cs; "
                    "$null=[AppWindow]::SetThreadDpiAwarenessContext([IntPtr](-4)); "
                    f"[AppWindow]::ChooseTrayQuit({proc.pid})",
                ],
                cwd=repo,
                check=True,
            )
            wait(lambda: u.IsWindowVisible(hwnd))
            control(hwnd, "Save applied changes before leaving this project?")
            moving()
            click("Save", role="Button")
            control(hwnd, copy.name + " *")
            assert proc.poll() is None and copy.read_bytes() == saved_copy
            quit_app(proc.pid)
            control(hwnd, "Cancel", "Button")
            click("Cancel", role="Button")
            moving()
            (profile / "panel-finished").touch()
            assert probe.wait(6) == 0
            copy.chmod(stat.S_IWRITE)
            click("New project")
            click("Don't save")
            control(hwnd, "Untitled")
            click("Save project")
            file_choice(proc.pid, empty)
            assert json.loads(empty.read_bytes())["sources"] == []
            click("Open project")
            file_choice(proc.pid, copy)
            control(hwnd, copy.name)
            # Test narrow Properties and both languages with physical corner clicks.
            r = W.RECT()
            u.GetWindowRect(hwnd, C.byref(r))
            dpi = u.GetDpiForWindow(hwnd) / 96
            u.SetWindowPos(hwnd, None, 0, 0, round(970 * dpi), r.bottom - r.top, 6)
            click("Properties", role="Button")
            close_square()
            assert not find(hwnd, "Close", "Button")
            click("+  Add source")
            close_square()
            assert not find(hwnd, "Close", "Button")
            click("Settings")
            click("简体中文")
            close_square("关闭")
            for label in ["新建工程", "打开工程", "保存工程", "工程另存为"]:
                control(hwnd, label, "Button")
            quit_app(proc.pid)
            assert proc.wait(60) == 0
            launch()
            control(hwnd, copy.name)
            control(hwnd, "新建工程", "Button")
            control(hwnd, "Live fixture", "Button")
            assert copy.read_bytes() == saved_copy
            quit_app(proc.pid)
            assert proc.wait(60) == 0
            print(
                f"PASS {engine} project save/as/open/new, read-only save failure, hidden tray quit/cancel, continuous frames, EN/ZH, narrow close, restart",
                flush=True,
            )
        finally:
            (profile / "panel-finished").touch()
            if probe and probe.poll() is None:
                probe.wait(6)
            if proc and proc.poll() is None:
                proc.terminate()
                proc.wait(20)
            if copy.exists():
                copy.chmod(stat.S_IWRITE)
            u.SetCursorPos(cursor.x, cursor.y)
            if previous and u.IsWindow(previous):
                u.SetForegroundWindow(previous)


if __name__ == "__main__":
    for engine in sys.argv[1:] or ["webview2", "cef"]:
        exercise(engine)
