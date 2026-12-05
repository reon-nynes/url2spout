import ctypes as C
from ctypes import wintypes as W
import time


def window_for(pid, *, tray=False):
    windows = []

    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def visit(hwnd, _):
        owner = W.DWORD()
        u.GetWindowThreadProcessId(hwnd, C.byref(owner))
        if owner.value == pid:
            title = C.create_unicode_buffer(64)
            get_name = u.GetClassNameW if tray else u.GetWindowTextW
            get_name(hwnd, title, len(title))
            if title.value == ("tray_icon_app" if tray else "url2spout"):
                windows.append(hwnd)
        return True

    u.EnumWindows(visit, 0)
    return windows[0] if windows else None


def quit_app(pid):
    # WM_COMMAND for Quit in this process's pinned muda tray menu.
    tray = window_for(pid, tray=True)
    if not tray or not u.PostMessageW(tray, 0x111, 1002, 0):
        raise RuntimeError(f"Could not send Quit to test process {pid}")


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


def wait(check, seconds=18):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = check()
        if result:
            return result
        time.sleep(0.1)
    raise RuntimeError("Timed out waiting for " + str(check))


def screen_color(hwnd, x, y):
    pt = W.POINT(x, y)
    u.ClientToScreen(hwnd, C.byref(pt))
    dc = u.GetDC(None)
    try:
        return g.GetPixel(dc, pt.x, pt.y)
    finally:
        u.ReleaseDC(None, dc)


def performance_counter():
    value = C.c_longlong()
    C.windll.kernel32.QueryPerformanceCounter(C.byref(value))
    return value.value


def counter_frequency():
    value = C.c_longlong()
    assert C.windll.kernel32.QueryPerformanceFrequency(C.byref(value))
    return value.value


def mouse(hwnd, msg, x, y, *, settle=True, before_button=None):
    pt = W.POINT(x, y)
    u.ClientToScreen(hwnd, C.byref(pt))
    u.SetCursorPos(pt.x, pt.y)
    u.WindowFromPoint.argtypes = [W.POINT]
    u.WindowFromPoint.restype = W.HWND
    timestamp = None
    if msg in (0x201, 0x202):
        assert u.GetForegroundWindow() == hwnd, "isolated test window lost focus"
        # Desktop transitions and tooltips can briefly cover an otherwise
        # foreground test window. Never send a click through an obstruction.
        until = time.monotonic() + 2
        while u.WindowFromPoint(pt) != hwnd and time.monotonic() < until:
            assert u.GetForegroundWindow() == hwnd, "isolated test window lost focus"
            time.sleep(0.05)
        assert u.GetForegroundWindow() == hwnd and u.WindowFromPoint(pt) == hwnd, (
            pt.x,
            pt.y,
            u.WindowFromPoint(pt),
            hwnd,
        )
        if before_button is not None:
            before_button()
        timestamp = performance_counter()
        u.mouse_event(2 if msg == 0x201 else 4, 0, 0, 0, 0)
    if settle:
        time.sleep(0.14)
    return timestamp


def process_tree_ids(pid):
    """Freeze the process set before timing, like the steady-state benchmark."""
    import json, subprocess

    parents = json.loads(
        subprocess.check_output(
            [
                "pwsh",
                "-NoProfile",
                "-Command",
                "Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId | "
                "Select-Object ProcessId,ParentProcessId | ConvertTo-Json -Compress",
            ]
        )
    )
    ids = {pid}
    while True:
        expanded = ids | {
            row["ProcessId"] for row in parents if row["ParentProcessId"] in ids
        }
        if ids == expanded:
            return ids
        ids = expanded


def cpu_seconds(ids):
    k = C.WinDLL("kernel32", use_last_error=True)
    k.OpenProcess.argtypes = [W.DWORD, W.BOOL, W.DWORD]
    k.OpenProcess.restype = W.HANDLE
    k.GetProcessTimes.argtypes = [W.HANDLE] + [C.POINTER(W.FILETIME)] * 4
    k.CloseHandle.argtypes = [W.HANDLE]
    ticks = 0
    for pid in ids:
        handle = k.OpenProcess(0x1000, False, pid)
        if not handle:
            raise C.WinError(C.get_last_error())
        try:
            times = [W.FILETIME() for _ in range(4)]
            if not k.GetProcessTimes(handle, *(C.byref(t) for t in times)):
                raise C.WinError(C.get_last_error())
            ticks += sum((t.dwHighDateTime << 32) + t.dwLowDateTime for t in times[2:])
        finally:
            k.CloseHandle(handle)
    return ticks * 1e-7
