"""Offline guards for the in-match graphical scenario."""
from collections import defaultdict
from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from io import StringIO
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from hud import Frame, _font
from match_ui import _check_state, _highlight, _loadout, _score_pixels, _stable_capture
from runner import main


def board():
    local = dict(team=0, score=0, kills=0, deaths=1, assists=0, captures=0, defends=0)
    enemy = dict(local, team=1, score=100, kills=1, deaths=0)
    labels = [
        "TEAM DEATHMATCH", "NUKETOWN 2025   /   TEAM DEATHMATCH   /   ROUND 1",
        "TEAM 1", "0", "TEAM 2", "1",
        "PLAYER", "SCORE", "KILLS", "DEATHS", "ASSISTS", "CAPTURES", "DEFENDS",
        "2", "Bot 1", "100", "1", "0", "0", "0", "0",
        "1", "Player", "0", "0", "1", "0", "0", "0", "ESC / START    MATCH MENU",
    ]
    return dict(paused=True, tick=24, launch=None, menu=dict(page="Playing", selected=0),
                players=[dict(id=0, name="Player", local=True, team=0),
                         dict(id=128, name="Bot 1", local=False, team=1)],
                rules=dict(mode="tdm", phase="Playing", round=1, players={"0": local, "128": enemy},
                           scores=[0, 1, 0]),
                match_ui=dict(scoreboard=True, blocked=False, layers=3, hidden=3, boards=[labels]))


class MatchUiTests(unittest.TestCase):
    def test_live_roster_rejects_stale_team_scores_statistics_order_and_duplicate_boards(self):
        state = board()
        self.assertEqual(_check_state(state, "Playing", True), 1)
        for index in (5, 14, 15, 25):
            stale = deepcopy(state)
            stale["match_ui"]["boards"][0][index] = "0"
            with self.subTest(index=index), self.assertRaises(AssertionError):
                _check_state(stale, "Playing", True)
        state["match_ui"]["boards"] *= 2
        with self.assertRaises(AssertionError):
            _check_state(state, "Playing", True)

    def test_menu_has_priority_while_held_and_hud_returns_after_release(self):
        state = board()
        state["menu"]["page"] = "Match Menu"
        ui = state["match_ui"]
        ui["blocked"] = True
        with self.assertRaises(AssertionError):
            _check_state(state, "Match Menu", True)
        ui["scoreboard"] = False
        with self.assertRaises(AssertionError):
            _check_state(state, "Match Menu", True)
        boards = ui["boards"]
        ui["boards"] = []
        _check_state(state, "Match Menu", True)
        _check_state(state, "Match Menu", False)
        ui["scoreboard"] = True
        with self.assertRaises(AssertionError):
            _check_state(state, "Match Menu", True)
        state["menu"]["page"] = "Playing"
        ui["blocked"] = False
        with self.assertRaises(AssertionError):
            _check_state(state, "Playing", True)
        ui["boards"] = boards
        _check_state(state, "Playing", True)
        ui["scoreboard"] = False
        ui["boards"] = []
        with self.assertRaises(AssertionError):
            _check_state(state, "Playing", False)
        ui["hidden"] = 0
        _check_state(state, "Playing", False)

    def test_readback_rejects_interleaved_ticks_and_menu_changes(self):
        state = board()
        _stable_capture(state, state, state, "Playing", True)
        with self.assertRaisesRegex(AssertionError, "Simulation advanced"):
            _stable_capture(state, state, dict(state, tick=25), "Playing", True)
        after = deepcopy(state)
        after["menu"]["selected"] += 1
        with self.assertRaises(AssertionError):
            _stable_capture(state, state, after, "Playing", True)

    def test_highlight_must_move_in_the_framebuffer_without_leaving_a_copy(self):
        pixels = defaultdict(lambda: (10, 10, 10))
        frame = Frame(Mock(size=(1600, 900), load=Mock(return_value=pixels)))
        args = (frame, 2, 1, 145, 1140, 271, 25)
        with self.assertRaises(AssertionError):
            _highlight(*args)
        for index in (1, 0):
            for y in range(271 + index * 25, 295 + index * 25):
                for x in range(145, 1140):
                    pixels[frame.position(x, y)] = (241, 64, 0)
            if index == 1:
                self.assertEqual(_highlight(*args), [0., 1.])
            else:
                with self.assertRaises(AssertionError):
                    _highlight(*args)

    def test_read_actual_light_and_dark_stat_pixels_and_reject_a_stale_death_count(self):
        state = board()
        black, orange, white = (0, 0, 0), (241, 64, 0), (255, 255, 255)
        pixels = defaultdict(lambda: black)
        frame = Frame(Mock(size=(1280, 720), load=Mock(return_value=pixels)))
        for row, values in enumerate((("100", "1", "0"), ("0", "0", "1"))):
            for col, value in enumerate(values):
                x, y = 530 + 100 * col, 273 + row * 25
                mask = _font(18).getmask(value, mode="L")
                width, height = mask.size
                for dx in range(100):
                    for dy in range(21):
                        u, v = dx - (100 - width) // 2, dy - (21 - height) // 2
                        ink = 0 <= u < width and 0 <= v < height and mask[v * width + u] >= 112
                        pixels[x + dx, y + dy] = (black if ink else orange) if row else (white if ink else black)
        result = _score_pixels(frame, state, 271)
        self.assertEqual(result[0]["score"]["value"], "100")
        self.assertEqual(result[1]["deaths"]["value"], "1")
        state["rules"]["players"]["0"]["deaths"] = 0
        with self.assertRaises(AssertionError):
            _score_pixels(frame, state, 271)

    def test_saved_loadout_is_not_the_equipped_loadout_until_spawn(self):
        current = dict(primary=dict(weapon="mp7_mp"))
        selected = dict(primary=dict(weapon="mk48_mp"))
        state = board()
        state["match_ui"]["selected"] = selected
        state["menu"]["class"] = 2
        actor = state["players"][0]
        actor.update(weapon="mp7_mp", loadout=current)
        _loadout(state, current, selected)
        with self.assertRaises(AssertionError):
            _loadout(state, selected, selected)
        actor.update(weapon="mk48_mp", loadout=selected)
        _loadout(state, selected, selected)
        with self.assertRaises(AssertionError):
            _loadout(state, current, selected)

    def test_runner_requires_a_visible_graphical_match_and_the_exported_level(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), patch("runner.Game") as launch, \
                patch("match_ui.validate", return_value={}):
            args = ["--exe", __file__, "--suite", "match_ui", "--log-dir", tmp]
            for option in ("--background", "--arena"):
                with self.subTest(option=option), redirect_stderr(StringIO()), self.assertRaises(SystemExit):
                    main([*args, option])
            launch.assert_not_called()
            self.assertEqual(main([*args, "--asset-root", tmp]), 0)
            self.assertTrue(launch.call_args.kwargs["paused"])
            self.assertFalse(launch.call_args.kwargs["background"])
            argv = launch.call_args.args[1]
            self.assertNotIn("--headless", argv)
            self.assertEqual(argv[argv.index("--bots") + 1], "5")


if __name__ == "__main__":
    unittest.main()
