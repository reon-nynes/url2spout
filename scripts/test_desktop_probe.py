import os, subprocess, sys, time, unittest
from desktop_probe import process_tree_ids, cpu_seconds


class CpuTests(unittest.TestCase):
    def test_tree_includes_live_child_and_accounts_for_its_work(self):
        p = subprocess.Popen(
            [
                sys.executable,
                "-c",
                "import time; end=time.monotonic()+8\nwhile time.monotonic()<end: pass",
            ]
        )
        try:
            ids = process_tree_ids(os.getpid())
            self.assertIn(p.pid, ids)
            before = cpu_seconds([p.pid])
            time.sleep(0.2)
            self.assertGreater(cpu_seconds([p.pid]), before)
        finally:
            p.terminate()
            p.wait()


if __name__ == "__main__":
    unittest.main()
