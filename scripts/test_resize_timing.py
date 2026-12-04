import unittest
from resize_timing import first_visible


class TimingTests(unittest.TestCase):
    def test_rejects_an_unexpected_capture_path(self):
        from resize_timing import capture_path

        with self.assertRaises(AssertionError):
            capture_path("100\t1\t100\t2\t0", "GpuOverlay")
        self.assertEqual(capture_path("100\t1\t100\t2\t0", "Fallback"), "PixelOverlay")

    def test_reports_first_matching_sample_after_move(self):
        ticks = iter([0, 0.010, 0.025])
        pixels = iter([False, True])
        self.assertEqual(
            first_visible(lambda: next(pixels), lambda: next(ticks), 0, 1), 0.025
        )

    def test_no_matching_sample_in_hold(self):
        ticks = iter([0, 0.5, 1.01])
        self.assertIsNone(first_visible(lambda: False, lambda: next(ticks), 0, 1))


if __name__ == "__main__":
    unittest.main()
