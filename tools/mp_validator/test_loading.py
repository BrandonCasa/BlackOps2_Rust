"""Synthetic color probes and ready transitions. No renderer or installed assets required."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

import loading


class Preview:
    size = 1280, 720

    def load(self):
        return self

    def __getitem__(self, point):
        x, y = point
        return 20 + x // 6, 40 + y // 4, 238 - x // 7, 255


class Frame(Preview):
    def __init__(self, width, height, *, caption=True, dark=False, blank=False):
        self.size = width, height
        self.caption, self.dark, self.blank = caption, dark, blank

    def __getitem__(self, point):
        width, height = self.size
        scale = min(width / 1280, height / 720)
        x = (point[0] + 0.5 - width / 2) / scale + 640
        y = (point[1] + 0.5 - height / 2) / scale + 360
        if self.caption and 84 <= x < 89 and 437 <= y < 525:
            return 252, 67, 0
        if self.blank or x < 0 or y < 0 or x >= 1280 or y >= 720:
            return 0, 0, 0
        rgb = super().__getitem__((int(x), int(y)))[:3]
        if self.dark:
            rgb = [255 * (v / 255) ** 2.2 for v in rgb]
        return tuple(loading._display(v, -3.2) for v in rgb)


class LoadingPreview(unittest.TestCase):
    def test_native_transfer_and_offset(self):
        self.assertEqual(loading._display(0, -3.2), 0)
        self.assertEqual(loading._display(255, -3.2), 252)
        self.assertEqual(loading._display(128, 0), 137)

    def test_resolution_changes_and_centered_bars(self):
        for w, h in [(1280, 720), (1600, 900), (1024, 768), (2560, 1080), (641, 363)]:
            with self.subTest(width=w, height=h):
                result = loading._compare_pixels(Preview(), Frame(w, h), 0.9)
                self.assertEqual(result["status"], "passed")
                self.assertLess(result["mean_absolute_error"], 1)
                x, y, width, height = result["viewport"]
                self.assertEqual((width + 2*x, height + 2*y), (w, h))

    def test_double_decode_fails_when_loading_overlay_is_present(self):
        result = loading._compare_pixels(Preview(), Frame(1600, 900, dark=True), 0.9)
        self.assertEqual(result["status"], "failed")
        self.assertGreater(result["mean_absolute_error"], 30)

    def test_late_gameplay_and_early_black_frames_are_unverified(self):
        for frame in (Frame(1280, 720, caption=False), Frame(1280, 720, blank=True)):
            self.assertEqual(loading._compare_pixels(Preview(), frame, 0.9)["status"], "blocked")

    def test_capture_timing_is_separate_from_the_comparison(self):
        def capture(frames, outcomes, timeout=False):
            game = Mock(directory=Path("fake"))
            states = [dict(ready=False, frame=n, tick=0, map="mp_test") for n in frames]
            states.append(dict(ready=True, frame=200, tick=3, map="mp_test"))
            game.wait.side_effect = lambda predicate, timeout: next(s for s in states if predicate(s))
            game.screenshot.side_effect = (TimeoutError("PNG pending") if timeout else
                                           lambda label: Path(label + ".png"))
            with patch.object(loading, "compare", side_effect=[dict(status=s, reason=s) for s in outcomes]):
                report = loading.capture_loading(game, Path("assets"))
            game.save.assert_called_with("loading", report)
            return report

        result = capture([1, 1, 56, 190], ["blocked", "passed", "blocked"])
        self.assertEqual(result["selected"], "loading-01.png")
        self.assertEqual(result["frames"][1]["frames_before_ready"], 144)
        self.assertEqual(result["status"], "passed")
        result = capture([12, 58], ["passed", "failed"])
        self.assertEqual(result["status"], "failed")
        self.assertEqual(result["selected"], "loading-01.png")
        self.assertEqual(capture([], [])["status"], "blocked")
        timeout = capture([1, 2, 3], [], timeout=True)
        self.assertEqual(timeout["status"], "blocked")
        self.assertEqual(len(timeout["frames"]), 1)
        self.assertIn("PNG pending", timeout["reason"])

    def test_default_install_uses_nearest_assets_directory(self):
        with TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            (root / "assets").mkdir()
            (root / "profile" / "assets").mkdir(parents=True)
            game = Mock(args=[str(root / "profile" / "game.exe")])
            game.wait.return_value = dict(frame=5, map="mp_test", ready=True)
            report = loading.capture_loading(game)
            self.assertEqual(Path(report["preview"]),
                             root / "profile" / "assets" / "levels" / "mp_test" / "preview.png")


if __name__ == "__main__":
    unittest.main()
