import os
import subprocess
import sys
import time
import unittest
from unittest.mock import Mock, call
from desktop_controls import press_keys, type_text
from desktop_probe import process_tree_ids, cpu_seconds


class KeyboardTests(unittest.TestCase):
    def test_focus_leaving_mid_string_stops_the_next_character(self):
        keyboard = Mock()
        keyboard.VkKeyScanW.side_effect = [65, 66]
        keyboard.GetForegroundWindow.side_effect = [123, 456]
        keyboard.GetAsyncKeyState.return_value = 0
        with self.assertRaisesRegex(RuntimeError, "lost keyboard focus"):
            type_text(123, "ab", keyboard=keyboard)
        self.assertEqual(
            keyboard.keybd_event.call_args_list,
            [
                call(65, 0, 0, 0),
                call(65, 0, 2, 0),
            ],
        )

    def test_focus_leaving_mid_chord_releases_only_test_keys(self):
        keyboard = Mock()
        keyboard.GetForegroundWindow.side_effect = [123, 123, 456]
        keyboard.GetAsyncKeyState.return_value = 0
        with self.assertRaisesRegex(RuntimeError, "lost keyboard focus"):
            press_keys(123, 17, 16, 90, keyboard=keyboard)
        self.assertEqual(
            keyboard.keybd_event.call_args_list,
            [
                call(17, 0, 0, 0),
                call(16, 0, 0, 0),
                call(16, 0, 2, 0),
                call(17, 0, 2, 0),
            ],
        )

    def test_preheld_key_is_never_released_by_the_test(self):
        keyboard = Mock()
        keyboard.GetForegroundWindow.return_value = 123
        keyboard.GetAsyncKeyState.side_effect = [0, 0x8000]
        with self.assertRaisesRegex(RuntimeError, "already held"):
            press_keys(123, 17, 90, keyboard=keyboard)
        self.assertEqual(
            keyboard.keybd_event.call_args_list,
            [
                call(17, 0, 0, 0),
                call(17, 0, 2, 0),
            ],
        )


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
