"""Check the mantle runner and its measurements without launching a game."""

import math
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from mantle import LEDGES, _jump, _measure, _reach, _view_limits
from runner import main


class MantleTests(unittest.TestCase):
    def test_visible_fixed_step_games_are_scoped_to_the_selected_ledges(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), patch("runner.Game") as launch, \
                patch("mantle.validate", return_value={}) as play:
            args = ["--exe", __file__, "--log-dir", tmp, "--suite", "mantle", "--asset-root", tmp]
            for maps in ([], ["mp_raid"], ["mp_carrier", "mp_nuketown_2020"]):
                launch.reset_mock()
                play.reset_mock()
                self.assertEqual(main(args + (["--map", *maps] if maps else [])), 0)
                self.assertEqual([call.args[-1] for call in play.call_args_list], maps or list(LEDGES))
                for call in launch.call_args_list:
                    self.assertEqual(call.args[1], ["--mp", "--mode", "tdm", "--map",
                                                    call.kwargs["name"].removeprefix("mantle-"), "--bots", "0"])
                    self.assertTrue(call.kwargs["paused"])
                    self.assertFalse(call.kwargs["background"])
                    self.assertEqual(call.kwargs["asset_root"], Path(tmp).resolve())

    def test_hidden_synthetic_and_unmeasured_maps_are_rejected_before_launch(self):
        for flags in (["--background"], ["--arena"], ["--map", "origins"],
                      ["--map", "mp_hijacked"], ["--map", "mp_raid", "mp_hijacked"]):
            with self.subTest(flags=flags), redirect_stderr(StringIO()), patch("runner.Game") as launch:
                with self.assertRaises(SystemExit) as error:
                    main(["--exe", __file__, "--suite", "mantle", *flags])
                self.assertEqual(error.exception.code, 2)
                launch.assert_not_called()

    @staticmethod
    def samples(ledge, name):
        (x, y, z), yaw, rise = ledge
        rows = []
        for tick in range(101):
            progress = min(tick / 20, 1.)
            if name == "high":
                up, forward = rise * progress, progress
            else:
                peak = .31 if name == "ceiling" else .99
                up = max(rise * progress, peak * min(progress, 2. - tick / 20))
                forward = (2.31 if name == "low" else .16) * progress
            position = [x - math.sin(yaw) * forward, y + up, z - math.cos(yaw) * forward]
            rows.append(dict(id=7, position=position, tick=tick, grounded=tick == 0 or tick >= 40,
                             mantling=name == "high" and 0 < tick < 20, health=100,
                             crouched=False, prone=False, height=1.8, eye_height=1.62))
        views = {stage: dict(camera=rows[t]["position"], tick=t) for stage, t in
                 (("start", 0), ("air", 10), ("end", 100))}
        return rows, views

    def test_one_placement_and_one_forward_jump_at_each_high_ledge(self):
        for zone, cases in LEDGES.items():
            ledge = cases["high"]
            rows, _ = self.samples(ledge, "high")
            game = Mock(env={}, args=["--mp"])
            game.step.side_effect = (dict(tick=p["tick"], players=[p]) for p in rows)
            voice = dict(seq=1, id=7, local=True, kind="mantle", alias="fly_gear_mantle_plr",
                         gain=.002, started=True)
            game.state.return_value = dict(paused=True, arsenal={"movement_audio": dict(available=True, recent=[])})

            def playback(ready, timeout):
                state = dict(paused=True, arsenal={"movement_audio": dict(available=True, recent=[voice])})
                self.assertTrue(ready(state))
                return state

            game.wait.side_effect = playback

            def camera(*_):
                row = rows[game.step.call_count - 1]
                return dict(tick=row["tick"], camera=row["position"])

            with self.subTest(zone=zone), patch("mantle._view", side_effect=camera):
                result = _jump(game, 7, "high", ledge)
                self.assertEqual(result["movement_audio"], {"after": 0, "events": [voice]})
                self.assertAlmostEqual(result["rise_m"], ledge[2])
                self.assertAlmostEqual(result["forward_m"], 1.)
                game.place.assert_called_once_with(7, ledge[0], yaw=ledge[1], pitch=-.42)
                controls = [c.kwargs for c in game.control.call_args_list]
                self.assertEqual([c.get("jump", False) for c in controls], [False, True, False, False])
                self.assertEqual([c.get("movement") for c in controls], [None, [0., 1.], [0., 1.], None])

    def test_outdated_build_cannot_pass_without_player_and_camera_telemetry(self):
        ledge = LEDGES["mp_raid"]["high"]
        start = self.samples(ledge, "high")[0][0]
        game = Mock()
        game.step.return_value = dict(tick=0, players=[start])
        with patch("mantle._view", return_value=dict(tick=0, camera=None)), \
                self.assertRaisesRegex(AssertionError, "camera telemetry"):
            _jump(game, 7, "high", ledge)
        del start["mantling"]
        with self.assertRaisesRegex(AssertionError, "mantle telemetry"):
            _jump(game, 7, "high", ledge)

    def test_turns_are_relative_to_the_climb_even_when_yaw_wraps(self):
        ledge = LEDGES["mp_nuketown_2020"]["high"]
        position, yaw, rise = ledge
        for fault in (None, "uncapped", "ratchet", "late_release", "pitch"):
            with self.subTest(fault=fault):
                rows = []
                for tick, degrees in ((0, 0), (1, 0), (2, 60), (6, 60), (7, 20), (8, -60),
                                      (33, -60), (34, -60), (35, -110)):
                    if (tick, fault) in ((2, "uncapped"), (6, "ratchet")):
                        degrees = 110
                    if tick == 35 and fault == "late_release":
                        degrees = -60
                    x, y, z = position
                    pitch = .18 if degrees > 0 else -.22
                    row = dict(id=7, position=[x, y + rise if tick >= 34 else y, z],
                               yaw=math.remainder(yaw + math.radians(degrees), math.tau),
                               pitch=0. if fault == "pitch" else pitch,
                               grounded=tick == 0 or tick >= 34, mantling=0 < tick < 34)
                    rows.append(dict(players=[row], tick=tick))
                game = Mock()
                game.step.side_effect = rows
                if fault:
                    with self.assertRaises(AssertionError):
                        _view_limits(game, 7, ledge, 33)
                else:
                    _view_limits(game, 7, ledge, 33)
                    self.assertEqual([c.args[0] for c in game.step.call_args_list],
                                     [65, 1, 1, 4, 1, 1, 25, 1, 1])
                    game.place.assert_called_once()
                game.save.assert_called_once()

    def test_reach_and_direction_need_an_actual_ordinary_jump_outside_the_limit(self):
        (x, y, z), _, rise = LEDGES["mp_raid"]["high"]
        for wrong in (None, "inside", "outside", "reverse"):
            rows = []
            for case, delta in (("inside", .05), ("outside", .12), ("reverse", 0.)):
                climb = (case == "inside") != (case == wrong)
                for tick in (0, 1, 66):
                    pos = [x, y + rise if climb and tick == 66 else y, z + delta]
                    row = dict(id=7, position=pos, yaw=0., pitch=0., grounded=tick != 1,
                               mantling=tick == 1 and climb)
                    rows.append(dict(players=[row], tick=tick))
            game = Mock()
            game.step.side_effect = rows
            with self.subTest(wrong=wrong):
                if wrong:
                    with self.assertRaises(AssertionError):
                        _reach(game, 7)
                else:
                    _reach(game, 7)
                    self.assertEqual([c.kwargs["movement"][1] for c in game.control.call_args_list
                                      if c.kwargs.get("jump")], [1., 1., -1.])

    def test_high_ledge_rejects_teleports_wrong_direction_airborne_finish_and_frozen_camera(self):
        ledge = LEDGES["mp_raid"]["high"]
        rows, views = self.samples(ledge, "high")
        for index, change in ((10, dict(position=ledge[0])), (7, dict(mantling=False)),
                              (100, dict(grounded=False)), (100, dict(crouched=True))):
            with self.subTest(change=change), patch.dict(rows[index], change), self.assertRaises(AssertionError):
                _measure("high", ledge, rows, views)
        with patch.dict(views, end=views["start"]), self.assertRaises(AssertionError):
            _measure("high", ledge, rows, views)
        with self.assertRaises(AssertionError):
            _measure("high", (ledge[0], math.pi, ledge[2]), rows, views)

    def test_raid_control_jumps_must_keep_their_trajectory_and_never_mantle(self):
        for name in ("low", "ceiling", "clip"):
            ledge = LEDGES["mp_raid"][name]
            rows, views = self.samples(ledge, name)
            with self.subTest(name=name):
                self.assertEqual(_measure(name, ledge, rows, views)["mantle_ticks"], 0)
                with patch.dict(rows[15], mantling=True), self.assertRaises(AssertionError):
                    _measure(name, ledge, rows, views)
                for row in rows:
                    row["position"][0] = ledge[0][0]
                with self.assertRaises(AssertionError):
                    _measure(name, ledge, rows, views)
                rows, views = self.samples(ledge, name)
                for row in rows:
                    row["position"][1] = ledge[0][1]
                with self.assertRaises(AssertionError):
                    _measure(name, ledge, rows, views)
