"""Regression checks with isolated profiles and a loopback overlay."""
import http.server
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[1]
ANIMATION = (ROOT / "tests/fixtures/overlay.html").read_bytes()


class LoadingTests(unittest.TestCase):
    def setUp(self):
        self.release = threading.Event()
        self.requested = threading.Event()
        self.lobby_visits = 0
        owner = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                if self.path == "/slow.png":
                    owner.requested.set()
                    owner.release.wait(45)
                    body, mime = b"", "image/png"
                elif self.path == "/overlay.css":
                    body = (ROOT / "tests/fixtures/overlay.css").read_bytes()
                    mime = "text/css"
                elif self.path == "/slow":
                    body, mime = ANIMATION + b'<img src="/slow.png">', "text/html"
                elif self.path == "/lobby":
                    owner.lobby_visits += 1
                    body, mime = b'<script>location.replace("/live")</script>', "text/html"
                elif self.path == "/live":
                    body, mime = ANIMATION, "text/html"
                else:
                    self.send_error(404)
                    return
                self.send_response(200)
                self.send_header("Content-Type", mime)
                self.send_header("Cache-Control", "no-store")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)

    def run_source(self, edition, path, mode, **extra):
        directory = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(directory.cleanup)
        profile = Path(directory.name)
        env = dict(os.environ, URL2SPOUT_PROFILE=str(profile),
                   URL2SPOUT_TEST_FILE=f"http://127.0.0.1:{self.server.server_port}{path}",
                   URL2SPOUT_TEST_NAME="Audit-" + uuid.uuid4().hex,
                   URL2SPOUT_CASE=mode, URL2SPOUT_FRAME_MODE=mode, **extra)
        host = subprocess.Popen([ROOT / f"target/{edition}-verification/url2spout.exe"],
                                env=env, creationflags=subprocess.CREATE_NO_WINDOW)
        def stop():
            self.release.set()
            (profile / "quit").touch()
            try:
                host.wait(20)
            except subprocess.TimeoutExpired:
                host.kill()
                host.wait()
        self.addCleanup(stop)
        return profile

    def wait_for_status(self, profile, timeout):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if (profile / "failure").exists():
                self.fail((profile / "failure").read_text())
            status = profile / "sender-status.txt"
            if status.exists() and (text := status.read_text()):
                return text
            time.sleep(0.05)
        self.fail("No moving frames before the deadline")

    def test_cef_fallback_keeps_page_navigation(self):
        profile = self.run_source("cef", "/lobby", "GpuOverlay", URL2SPOUT_TEST_NO_CEF_PAINT="1")
        self.assertIn("path=2", self.wait_for_status(profile, 30))
        self.assertEqual(self.lobby_visits, 1, "Fallback navigated back to the configured address")

    def test_pixel_output_while_image_is_pending(self):
        profile = self.run_source("webview2", "/slow", "PixelOverlay")
        self.assertTrue(self.requested.wait(25), "Page did not request the image")
        self.assertIn("path=2", self.wait_for_status(profile, 8))


if __name__ == "__main__":
    unittest.main()
