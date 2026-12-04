"""Check the single-file WebView2 build with an actual loopback HTTP source."""
import ctypes
from ctypes import wintypes
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from threading import Thread
import time

repo = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(repo / "scripts"))
from desktop_probe import quit_app

window_api = ctypes.windll.user32
kernel = ctypes.windll.kernel32
kernel.OpenProcess.restype = wintypes.HANDLE
kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
kernel.CloseHandle.argtypes = [wintypes.HANDLE]
kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]


def app_pid_for(executable):
    found = []
    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _):
        title = ctypes.create_unicode_buffer(64)
        window_api.GetWindowTextW(hwnd, title, len(title))
        if title.value != "url2spout":
            return True
        pid = wintypes.DWORD()
        window_api.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        handle = kernel.OpenProcess(0x1000, False, pid)
        if handle:
            try:
                buffer = ctypes.create_unicode_buffer(32768)
                length = wintypes.DWORD(len(buffer))
                if kernel.QueryFullProcessImageNameW(handle, 0, buffer, ctypes.byref(length)) and Path(buffer.value) == executable:
                    found.append(pid.value)
            finally:
                kernel.CloseHandle(handle)
        return True
    window_api.EnumWindows(visit, 0)
    return found[0] if found else None


def main():
    requests = []
    class Fixture(SimpleHTTPRequestHandler):
        def log_message(self, *unused):
            requests.append(self.path)
    handler = partial(Fixture, directory=str(repo / "tests/fixtures"))
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, tempfile.TemporaryDirectory(prefix="url2spout-edge-http-", ignore_cleanup_errors=True) as temporary:
        Thread(target=server.serve_forever, daemon=True).start()
        root = Path(temporary)
        delivery = root / "单文件"
        delivery.mkdir()
        launcher = delivery / "WebView2 test.exe"
        shutil.copyfile(repo / "target/url2spout-webview2-portable.exe", launcher)
        profile = root / "profile"
        profile.mkdir()
        name = f"EdgeHTTP-{os.getpid()}"
        address = f"http://127.0.0.1:{server.server_port}/overlay.html"
        source = dict(id=1, name=name, label="网页来源", address=address, css="", canvas=dict(width=1920, height=1080, fps=30, scale=1))
        (profile / "sources.json").write_text(json.dumps(dict(version=1, sources=[source], autostart=True, last_running=[1], language="zh-CN")), encoding="utf8")
        local = root / "Local AppData"
        env = {**os.environ, "LOCALAPPDATA": str(local), "URL2SPOUT_PROFILE": str(profile)}
        subprocess.run([launcher], env=env, cwd=delivery, check=True, timeout=60)
        host, = (local / "url2spout/runtime").glob("*/url2spout.exe")
        deadline = time.monotonic() + 45
        pid = None
        while not pid and time.monotonic() < deadline:
            pid = app_pid_for(host)
            time.sleep(0.1)
        if not pid:
            raise RuntimeError("Packaged WebView2 host did not open")
        try:
            subprocess.run([repo / "target/native/Release/receiver.exe", name], check=True, timeout=30)
            if not {"/overlay.html", "/overlay.css"}.issubset(requests):
                raise RuntimeError(f"Missing HTTP resource requests in {requests}")
            if list(delivery.iterdir()) != [launcher]:
                raise RuntimeError("Runtime was written beside the portable launcher")
            print("PASS single-file extraction, HTTP URL, relative CSS, transparent moving Spout output")
        finally:
            handle = kernel.OpenProcess(0x100000, False, pid)
            try:
                quit_app(pid)
                if not handle or kernel.WaitForSingleObject(handle, 15000) != 0:
                    raise RuntimeError("Packaged WebView2 host did not exit after Quit")
            finally:
                if handle:
                    kernel.CloseHandle(handle)
                server.shutdown()


if __name__ == "__main__":
    main()
