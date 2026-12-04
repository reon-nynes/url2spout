"""Verify real project controls, native dialogs, tray lifecycle, and Spout continuity.

Run in a Windows graphics session after scripts/stage.ps1 -Release -Verification.
Only test processes and files in an isolated temporary profile are targeted.
"""

from contextlib import ExitStack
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

from desktop_controls import (
    click_control,
    client_point,
    control,
    elements,
    file_choice,
    find,
    key,
    repo,
)
from desktop_probe import mouse, quit_app, u, wait, window_for
from project_fixture import write_project


def cleanup(profile, copy, probe, proc, cursor, previous, timeout=6):
    """Always unwind the test receiver, host, read-only file and desktop state."""

    def terminate(child):
        if child is not None and child.poll() is None:
            child.kill()
            child.wait(20)

    # Registered in reverse execution order. Each later cleanup still runs when
    # an earlier one raises (including a stuck receiver ignoring its sentinel).
    original_error = sys.exc_info()[1]
    try:
        with ExitStack() as stack:
            if previous and u.IsWindow(previous):
                stack.callback(u.SetForegroundWindow, previous)
            stack.callback(u.SetCursorPos, cursor.x, cursor.y)
            if copy.exists():
                stack.callback(copy.chmod, stat.S_IWRITE)
            stack.callback(terminate, proc)
            stack.callback(terminate, probe)
            (profile / "panel-finished").touch()
            if probe is not None and probe.poll() is None:
                probe.wait(timeout)
    except Exception as error:
        if original_error is None:
            raise
        print(f"Test cleanup also failed: {error}", file=sys.stderr)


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

        def launch(test_env=env):
            nonlocal proc, hwnd
            proc = subprocess.Popen([app], cwd=app.parent, env=test_env)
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
                tuple(map(int, r.split(",")[:6]))
                for r in log.read_text().rpartition("\n")[0].splitlines()
                if r.count(",") == 6
            ]

        def diagnostic(*pieces):
            def visible():
                return next(
                    (
                        e["name"]
                        for e in elements(hwnd)
                        if e["type"] == "ControlType.Text"
                        and all(piece in e["name"] for piece in pieces)
                    ),
                    None,
                )

            print(engine, wait(visible, 8), flush=True)
            # Clear the notice so a later failure must produce a fresh diagnostic.
            click("Dismiss", role="Button")

        def moving():
            assert probe.poll() is None, (
                f"continuous receiver exited {probe.returncode}"
            )
            first = wait(lambda: frames() and frames()[-1])
            wait(lambda: frames()[-1][3:] != first[3:], 5)
            assert all(row[:2] == (1920, 1080) for row in frames())

        def prompt_row(labels=("Save", "Don't Save", "Cancel")):
            nodes = elements(hwnd)

            def button(name):
                return next(
                    e
                    for e in nodes
                    if e["name"].casefold() == name.casefold()
                    and e["type"] == "ControlType.Button"
                )

            save, discard, cancel = map(button, labels)
            assert (
                abs(save["y"] - discard["y"]) <= 1 and abs(save["y"] - cancel["y"]) <= 1
            ), (save, discard, cancel)
            assert (
                save["h"] == discard["h"] == cancel["h"]
                and save["x"] + save["w"] <= discard["x"]
                and discard["x"] + discard["w"] <= cancel["x"]
            )
            close = button("Close" if labels[0] == "Save" else "关闭")
            assert abs(cancel["x"] + cancel["w"] - close["x"] - close["w"]) <= 2
            assert save["focused"], nodes

        def close_square(label="Close"):
            e = click(label, corner=True)
            assert abs(e["w"] - e["h"]) <= 1 and e["w"] >= 24, e

        hwnd = None
        try:
            # A genuinely empty profile reaches Home without an active project.
            home = profile / "home"
            home.mkdir()
            launch(dict(env, URL2SPOUT_PROFILE=str(home)))
            control(hwnd, "Projects", seconds=60)
            click("Settings")
            control(hwnd, "Create or open a project to change its output settings.")
            visible = {node["name"] for node in elements(hwnd)}
            assert visible.isdisjoint(
                {
                    "Force transparent page background",
                    "New-source defaults",
                    "720p",
                    "1080p",
                }
            ), visible
            click("Dark theme")
            close_square()
            control(hwnd, "Projects")
            quit_app(proc.pid)
            assert proc.wait(60) == 0
            home_state = json.loads((home / "workspace-session.json").read_bytes())
            assert home_state["preferences"]["dark"] is False
            assert not home_state.get("last_project") and not list(
                home.glob("*.url2spout")
            )
            print(
                f"PASS {engine} Home saved the global theme and quit without creating a project",
                flush=True,
            )
            launch()
            control(hwnd, original.name, seconds=60)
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

            # Keep an independent receiver attached throughout each live scenario.
            def start_receiver():
                return subprocess.Popen(
                    [receiver, sender, "panel"],
                    env=env,
                    creationflags=subprocess.CREATE_NO_WINDOW,
                )

            probe = start_receiver()
            moving()
            # There is no dirty-work prompt to protect this clean live project.
            # Selecting valid JSON with no legacy sources must leave it alone.
            unrelated = profile / "Other-settings.json"
            unrelated_bytes = b'{"theme":"studio","devices":[]}'
            unrelated.write_bytes(unrelated_bytes)
            click("Settings")
            # Scroll the owned Settings panel to the actual import button.
            pos = client_point(hwnd, control(hwnd, "Dark theme"))
            mouse(hwnd, 0x200, *pos)
            pointer = W.POINT()
            u.GetCursorPos(C.byref(pointer))
            assert (
                u.GetForegroundWindow() == hwnd and u.WindowFromPoint(pointer) == hwnd
            )
            u.mouse_event(0x800, 0, 0, -8 * 120, 0)
            label = "Import legacy sources…"

            def settled():
                first = control(hwnd, label, "Button")
                second = control(hwnd, label, "Button")
                return (first["x"], first["y"]) == (second["x"], second["y"])

            wait(settled)
            click(label, role="Button")
            file_choice(proc.pid, unrelated)
            if find(hwnd, "Force transparent page background"):
                # The settings heading scrolls offscreen. Invoke its own Close
                # through UIA, without sending input to its offscreen rectangle.
                subprocess.run(
                    [
                        "pwsh",
                        "-NoProfile",
                        "-Command",
                        "Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes; "
                        f"$root=[Windows.Automation.AutomationElement]::FromHandle([IntPtr]{hwnd}); "
                        "$c=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,'Close'); "
                        "$b=$root.FindFirst([Windows.Automation.TreeScope]::Descendants,$c); "
                        "$b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); "
                        "if(!$?){exit 1}",
                    ],
                    check=True,
                    timeout=10,
                )
                wait(lambda: not find(hwnd, "Force transparent page background"))
            diagnostic(unrelated.name, "expected a legacy sources array")
            control(hwnd, copy.name)
            assert (
                copy.read_bytes() == saved_copy
                and unrelated.read_bytes() == unrelated_bytes
            )
            assert Path(json.loads(session.read_bytes())["last_project"]) == copy
            moving()
            # Undo/Redo must still target the duplicate made before Save As.
            duplicate_label = a["sources"][1]["label"]
            saved_rows = sum(s["label"] == duplicate_label for s in a["sources"])

            def visible_rows():
                return sum(
                    e["name"] == duplicate_label and e["type"] == "ControlType.Button"
                    for e in elements(hwnd)
                )

            assert visible_rows() == saved_rows
            click("Undo")
            control(hwnd, copy.name + " *")
            assert visible_rows() == saved_rows - 1
            click("Redo")
            control(hwnd, copy.name)
            assert visible_rows() == saved_rows
            assert copy.read_bytes() == saved_copy
            moving()
            print(
                f"PASS {engine} rejected unrelated JSON, kept project path, history and live 1920x1080 receiver",
                flush=True,
            )
            # The legacy picker scrolls the Settings window. Start the unrelated
            # tray/close-target checks in a new process with its default layout.
            (profile / "panel-finished").touch()
            assert probe.wait(6) == 0
            quit_app(proc.pid)
            assert proc.wait(60) == 0
            (profile / "panel-finished").unlink()
            (profile / "panel-receiver.csv").unlink()
            launch()
            control(hwnd, copy.name)
            probe = start_receiver()
            moving()
            duplicate()
            click("Save project as")
            file_choice(proc.pid, None)
            control(hwnd, copy.name + " *")
            assert copy.read_bytes() == saved_copy
            assert Path(json.loads(session.read_bytes())["last_project"]) == copy
            moving()
            click("New project")
            control(hwnd, "Save applied changes before leaving this project?")
            prompt_row()
            moving()
            key(hwnd, 27)
            control(hwnd, copy.name + " *")
            click("New project")
            close_square()
            control(hwnd, copy.name + " *")
            bad = profile / "Broken.url2spout"
            bad.write_text("{")
            click("Open project")
            file_choice(proc.pid, bad)
            diagnostic(bad.name, "EOF", "line 1")
            control(hwnd, copy.name + " *")
            moving()
            copy.chmod(stat.S_IREAD)
            click("Save project")
            diagnostic("failed to persist temporary file", "os error 5")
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
            prompt_row()
            key(hwnd, 13)
            diagnostic("failed to persist temporary file", "os error 5")
            control(hwnd, copy.name + " *")
            assert proc.poll() is None and copy.read_bytes() == saved_copy
            quit_app(proc.pid)
            control(hwnd, "Cancel", "Button")
            prompt_row()
            key(hwnd, 9)
            key(hwnd, 9)
            assert control(hwnd, "Cancel", "Button")["focused"]
            key(hwnd, 13)
            control(hwnd, copy.name + " *")
            assert not find(hwnd, "Save applied changes before leaving this project?")
            assert u.IsWindowVisible(hwnd) and proc.poll() is None
            moving()
            (profile / "panel-finished").touch()
            assert probe.wait(6) == 0
            copy.chmod(stat.S_IWRITE)
            click("New project")
            click("Don't Save")
            control(hwnd, "Untitled")
            key(hwnd, 90, ctrl=True)
            control(hwnd, "Untitled")
            assert not find(hwnd, "Live fixture", "Button")
            click("Settings")
            click("Force transparent page background")
            close_square()
            click("New project")
            control(hwnd, "Save applied changes before leaving this project?")
            prompt_row()
            key(hwnd, 13)
            file_choice(proc.pid, None)
            control(hwnd, "Untitled *")
            assert not find(hwnd, "Save applied changes before leaving this project?")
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
            click("属性", role="Button")
            click("操作")
            click("复制来源")
            close_square("关闭")
            click("新建工程")
            control(hwnd, "离开工程前保存已应用的更改吗？")
            prompt_row(("保存", "不保存", "取消"))
            key(hwnd, 27)
            control(hwnd, copy.name + " *")
            click("撤销")
            control(hwnd, copy.name)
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
            cleanup(profile, copy, probe, proc, cursor, previous)


if __name__ == "__main__":
    for engine in sys.argv[1:] or ["webview2", "cef"]:
        exercise(engine)
