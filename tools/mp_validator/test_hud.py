"""Isolated tests of readback, comparison and paused tick identity."""
from collections import defaultdict
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

import hud


def snapshot():
    return dict(menu=dict(page="Playing"),
                players=[dict(local=True, team=1, health=100, magazine=40,
                              left_magazine=None, reserve=120, action="Ready")],
                rules=dict(scores=[2, 3, 99], settings=dict(team_count=2), remaining=59.01))


class ReadoutTests(unittest.TestCase):
    def setUp(self):
        self.pixels = defaultdict(lambda: (0, 0, 0))
        self.frame = hud.Frame(Mock(size=(1600, 900), load=Mock(return_value=self.pixels)))

    def test_empty_regions_are_missing_not_zero(self):
        for name in hud.COUNTERS:
            self.assertIsNone(self.frame.counter(name)["value"])
        self.assertIsNone(self.frame.clock()["value"])

    def test_strip_has_ten_distinct_digits_and_a_red_empty_magazine(self):
        masks = hud._templates()
        self.assertEqual(len(set(masks)), 10)
        right, top, height, _, _ = hud.COUNTERS["magazine"]
        for i, mask in enumerate(masks):
            self.pixels.clear()
            for bit, (u, v) in enumerate(hud.GRID):
                if mask & (1 << bit):
                    xy = self.frame.position(right + (u / 40 - 0.61) * height, top + v / 40 * height)
                    self.pixels[xy] = (252, 18, 0) if not i else (252, 252, 252)
            value = self.frame.counter("magazine")
            self.assertEqual(value["value"], str(i))
            self.assertEqual(value["color"], "white" if i else "red")

    def test_timer_reads_the_font_without_the_server_time(self):
        x = 79
        for glyph in "9:56":
            mask = hud._font(26).getmask(glyph, mode="L")
            w, h = mask.size
            for j in range(h):
                for i in range(w):
                    if mask[j*w + i] > 110:
                        self.pixels[x + i, 755 - h + j] = (240, 240, 240)
            x += w
        self.assertEqual(self.frame.clock()["value"], "9:56")

    def test_expected_values_follow_local_team_and_round_up_clock(self):
        state = snapshot()
        state["players"][0].update(left_magazine=4, action={"Reloading": {}})
        self.assertEqual(hud._expected(state), dict(magazine="44", reserve="120", ours="3",
                         rival="2", clock="1:00", health="100 HP", reload="RELOADING"))
        state["players"][0].update(health=0)
        dead = hud._expected(state)
        self.assertIsNone(dead["magazine"])
        self.assertIsNone(dead["reserve"])
        self.assertEqual(dead["health"], "SPECTATING")
        state["menu"]["page"] = "Match Menu"
        self.assertTrue(all(v is None for v in hud._expected(state).values()))

    def test_valid_state_cannot_hide_a_blank_frame(self):
        with patch("PIL.Image.open") as opened:
            opened.return_value.__enter__.return_value = Mock(size=(1600, 900), load=Mock(return_value=self.pixels))
            result = hud.inspect_frame("no-file-needed.png", snapshot())
        self.assertEqual(len(result["errors"]), 6)
        self.assertIsNone(result["observed"]["magazine"]["value"])

    def test_rejects_capture_across_different_ticks(self):
        game = Mock()
        before = dict(paused=True, tick=6, frame=23)
        game.state.side_effect = [before, dict(before, tick=7)]
        game.wait.return_value = before
        game.screenshot.return_value = Path("capture.png")
        with self.assertRaisesRegex(AssertionError, "Simulation advanced"):
            hud._capture(Mock(game=game), dict(checks=[]), "capture")


if __name__ == "__main__":
    unittest.main()
