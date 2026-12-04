"""Find controls through Windows UI Automation, then drive the real desktop."""

import ctypes as C
from ctypes import wintypes as W
import json
import subprocess
import time
from pathlib import Path
from desktop_probe import mouse, u, wait

repo = Path(__file__).resolve().parents[1]


def elements(hwnd):
    raw = subprocess.check_output(
        [
            "pwsh",
            "-NoProfile",
            "-File",
            str(repo / "tests/support/window-elements.ps1"),
            str(hwnd),
        ],
        encoding="utf8",
    )
    return json.loads(raw.strip() or "[]")


def find(hwnd, label, role=None):
    for e in reversed(elements(hwnd)):
        if e["name"] == label and (role is None or e["type"] == "ControlType." + role):
            return e


def control(hwnd, label, role=None, *, seconds=8):
    try:
        return wait(lambda: find(hwnd, label, role), seconds)
    except RuntimeError:
        raise AssertionError(
            f"Missing desktop control {label!r} in {[e['name'] for e in elements(hwnd)]}"
        ) from None


def client_point(hwnd, e, corner=False):
    point = W.POINT(
        round(e["x"] + (3 if corner else e["w"] / 2)),
        round(e["y"] + (3 if corner else e["h"] / 2)),
    )
    u.ScreenToClient(hwnd, C.byref(point))
    return point.x, point.y


def click_control(hwnd, label, role=None, corner=False):
    e = control(hwnd, label, role)
    x, y = client_point(hwnd, e, corner)
    mouse(hwnd, 0x200, max(1, x - 22), max(1, y - 22))
    for msg in (0x200, 0x201, 0x202):
        mouse(hwnd, msg, x, y)
    return e


def key(hwnd, code, ctrl=False):
    assert u.GetForegroundWindow() == hwnd, "test window lost keyboard focus"
    if ctrl:
        u.keybd_event(17, 0, 0, 0)
    u.keybd_event(code, 0, 0, 0)
    time.sleep(0.06)
    u.keybd_event(code, 0, 2, 0)
    if ctrl:
        u.keybd_event(17, 0, 2, 0)


def press_keys(hwnd, *codes, hold=0, keyboard=u):
    """Send a chord only to our foreground HWND, unwinding our own key-downs."""
    pressed = []
    try:
        for code in codes:
            if keyboard.GetForegroundWindow() != hwnd:
                raise RuntimeError("test window lost keyboard focus")
            if keyboard.GetAsyncKeyState(code) & 0x8000:
                raise RuntimeError(f"virtual key {code} is already held")
            keyboard.keybd_event(code, 0, 0, 0)
            pressed.append(code)
        if hold:
            time.sleep(hold)
    finally:
        for code in reversed(pressed):
            keyboard.keybd_event(code, 0, 2, 0)


def type_text(hwnd, text, *, keyboard=u):
    for char in text:
        vk = keyboard.VkKeyScanW(ord(char))
        if vk == -1:
            raise ValueError(f"No virtual key for {char!r}")
        modifiers = [k for bit, k in ((1, 16), (2, 17), (4, 18)) if (vk >> 8) & bit]
        press_keys(hwnd, *modifiers, vk & 255, keyboard=keyboard)
        time.sleep(0.018)


def native_dialog(pid):
    windows = []

    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def visit(hwnd, _):
        owner = W.DWORD()
        u.GetWindowThreadProcessId(hwnd, C.byref(owner))
        name = C.create_unicode_buffer(64)
        u.GetClassNameW(hwnd, name, 64)
        if owner.value == pid and name.value == "#32770" and u.IsWindowVisible(hwnd):
            windows.append(hwnd)
        return True

    u.EnumWindows(visit, 0)
    return windows[0] if windows else None


def file_choice(pid, path):
    try:
        hwnd = wait(lambda: native_dialog(pid), 8)
    except RuntimeError:
        h = u.GetForegroundWindow()
        title = C.create_unicode_buffer(256)
        u.GetWindowTextW(h, title, 256)
        raise AssertionError(
            f"File chooser not foreground. Active window {h}: {title.value!r}"
        ) from None
    u.SetForegroundWindow(hwnd)
    wait(lambda: u.GetForegroundWindow() == hwnd, 3)
    if path is None:
        key(hwnd, 27)
    else:
        # The standard file chooser starts in its filename edit. Select its
        # contents and deliver characters to that edit without touching the clipboard.
        key(hwnd, 65, ctrl=True)
        for c in str(path):
            assert u.GetForegroundWindow() == hwnd
            vk = u.VkKeyScanW(ord(c))
            assert vk != -1
            if vk >> 8 & 1:
                u.keybd_event(16, 0, 0, 0)
            u.keybd_event(vk & 255, 0, 0, 0)
            u.keybd_event(vk & 255, 0, 2, 0)
            if vk >> 8 & 1:
                u.keybd_event(16, 0, 2, 0)
        key(hwnd, 13)
    wait(lambda: not u.IsWindow(hwnd), 8)
    time.sleep(0.4)
