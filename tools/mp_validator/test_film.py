"""Local bloom spread must survive both enabled controls."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, call, patch

from PIL import Image

import film


class BloomTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def frame(self, name, glow=0, lift=0):
        frame = Image.new("L", (400, 225), 65 + lift)
        frame.paste(65 + glow + lift, (177, 0, 195, 225))
        frame.paste(227, (181, 0, 191, 225))
        path = self.root / f"{name}.png"
        frame.save(path)
        return path

    def test_local_spread_against_matched_dark_control(self):
        metrics = film._measure([self.frame("on", 7), self.frame("off"), self.frame("restored", 6)])
        film._verify(metrics)
        self.assertEqual(metrics["near_gain"], 6.)
        self.assertEqual(metrics["far_gain"], 0.)
        self.assertEqual(metrics["control_drift"], 1.)

    def test_same_frame_drift_and_global_lift_are_not_bloom(self):
        off = self.frame("off")
        for a, b in ((off, off), (self.frame("lost", 7), off), (self.frame("on", 7), self.frame("unstable", 2)),
                     (self.frame("lift", lift=7), self.frame("restored", lift=7))):
            with self.assertRaises(AssertionError):
                film._verify(film._measure([a, off, b]))

    def test_failed_capture_restores_bloom(self):
        game = Mock()
        state = {"tick": 4, "paused": True, "renderer": {"mode": "original", "gear": {"exposure": .03}}}
        game.wait.return_value = state
        game.screenshot.side_effect = ["on.png", TimeoutError]
        with patch.object(film, "EquipmentCapture"), patch.object(film, "_camera", return_value=[]), \
                patch.object(film, "local_rig", return_value={"coated": 4}), self.assertRaises(TimeoutError):
            film.validate(game)
        self.assertEqual(game.call.call_args_list, [
            call("render_feature", feature="film_bloom", enabled=v) for v in (True, False, True)])


if __name__ == "__main__":
    unittest.main()
