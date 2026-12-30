"""Regression checks for isolated BRP scenarios and process teardown."""
import json
import subprocess
import unittest
from contextlib import nullcontext, redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from runner import DEFAULT_MAP, Game, main


class ArenaTests(unittest.TestCase):
    def test_graphical_arsenal_replaces_one_scripted_bot_and_stays_visible(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), \
                patch.dict("os.environ", ORIGINS_MP_BACKGROUND="1"), \
                patch("runner.subprocess.Popen") as launch, patch.object(Game, "wait"), \
                patch.object(Game, "state", return_value={}), patch("arsenal.validate", return_value={}):
            launch.return_value.returncode = 0
            args = ["--exe", __file__, "--log-dir", tmp, "--suite", "arsenal", "--graphical-local"]
            self.assertEqual(main(args), 0)
            argv = launch.call_args.args[0]
            self.assertIn("--mp", argv)
            self.assertNotIn("--dedicated", argv)
            self.assertEqual(argv[argv.index("--bots") + 1], "4")
            self.assertNotIn("ORIGINS_MP_BACKGROUND", launch.call_args.kwargs["env"])
            for incompatible in ("--background", "--arena"):
                with self.assertRaises(SystemExit), redirect_stderr(StringIO()):
                    main(args + [incompatible])

    def test_speed_is_explicit_only_for_free_running_local_checks(self):
        def speed(game):
            return game.env.get("ORIGINS_VALIDATOR_SPEED")

        def network(start_game, directory):
            return speed(start_game(["--join", "localhost"], directory))

        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), \
                patch.dict("os.environ", ORIGINS_VALIDATOR_SPEED="37"), \
                patch("runner.subprocess.Popen") as launch, patch.object(Game, "rpc") as rpc, \
                patch("network.test_network", network), patch("menu.test_menu", speed), patch("dive.validate", speed):
            launch.return_value.pid = 12
            launch.return_value.returncode = 0
            args = ["--exe", __file__, "--log-dir", tmp, "--suite", "menu", "dive", "network"]
            for factor in (1, 20, 50):
                rpc.return_value = {"process_id": 12, "ready": True, "speed": float(factor)}
                self.assertEqual(main(args + (["--speed", str(factor)] if factor != 1 else [])), 0)
                results = json.loads((Path(tmp) / "results.json").read_bytes())
                self.assertEqual(results["menu"]["evidence"], str(factor))
                self.assertEqual(results["menu"]["requested_speed"], factor)
                self.assertIsNone(results["dive"]["evidence"])
                self.assertIsNone(results["network"]["evidence"])

    def test_acceleration_must_be_reported_by_the_child(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), redirect_stderr(StringIO()), \
                patch("runner.subprocess.Popen") as launch, patch.object(Game, "rpc") as rpc, \
                patch("menu.test_menu") as play:
            launch.return_value.pid = 12
            launch.return_value.returncode = 0
            for actual in (None, 1., 20.):
                rpc.return_value = {"process_id": 12, "ready": True, "speed": actual}
                self.assertEqual(main(["--exe", __file__, "--log-dir", tmp, "--suite", "menu",
                                       "--speed", "50"]), 1)
                result = json.loads((Path(tmp) / "results.json").read_bytes())["menu"]
                self.assertIn("Requested 50x", result["reason"])
                play.assert_not_called()

    def test_menu_is_visible_unless_background_is_requested(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), \
                patch.dict("os.environ", ORIGINS_MP_BACKGROUND="1"), \
                patch("runner.subprocess.Popen") as launch, patch.object(Game, "wait"), \
                patch.object(Game, "state", return_value={}), patch("menu.test_menu", return_value={}):
            launch.return_value.returncode = 0
            args = ["--exe", __file__, "--log-dir", tmp, "--suite", "menu"]
            for extra in ([], ["--background"]):
                self.assertEqual(main(args + extra), 0)
                env = launch.call_args.kwargs["env"]
                self.assertEqual("ORIGINS_MP_BACKGROUND" in env, bool(extra))

    def test_graphical_clients_render_all_peers_and_leave_servers_alone(self):
        def network(start_game, directory):
            for args in (["--dedicated", "mp"], ["--join", "localhost"],
                         ["--join", "localhost", "--headless"]):
                session = start_game(args, directory)
                self.assertEqual(session.args[1:], args[:2])
                self.assertNotIn("ORIGINS_MP_BACKGROUND", session.env)

        with TemporaryDirectory() as tmp, patch("network.test_network", network), redirect_stdout(StringIO()):
            self.assertEqual(main(["--exe", __file__, "--log-dir", tmp, "--suite", "network",
                                   "--graphical-clients"]), 0)

    def test_arena_is_opt_in_and_scoped_to_the_report(self):
        def network(start_game, directory):
            session = start_game(["--dedicated", "mp"], directory)
            return session.args

        with TemporaryDirectory() as tmp, patch("network.test_network", network), redirect_stdout(StringIO()):
            root = Path(tmp).resolve()
            args = ["--exe", __file__, "--log-dir", tmp, "--suite", "network"]
            for arena in (True, False):
                self.assertEqual(main(args + (["--arena"] if arena else [])), 0)
                result = json.loads((root / "results.json").read_text(encoding="utf-8"))["network"]
                self.assertEqual(result["evidence"][:3], [str(Path(__file__).resolve()), "--dedicated", "mp"])
                if arena:
                    assets = root / result["arena"]
                    self.assertEqual(result["evidence"][3:], ["--asset-root", str(assets)])
                    self.assertTrue((assets / "levels" / DEFAULT_MAP / "collision.bin").is_file())
                else:
                    self.assertNotIn("arena", result)
                    self.assertNotIn("--asset-root", result["evidence"])

    def test_survival_arena_does_not_report_four_exported_maps(self):
        args = ["--exe", __file__, "--suite", "zombies"]
        with TemporaryDirectory() as tmp, patch("zombies.test_survival", return_value={}) as play, redirect_stdout(StringIO()):
            root = Path(tmp)
            self.assertEqual(main([*args, "--log-dir", tmp, "--arena"]), 0)
            results = json.loads((root / "results.json").read_text(encoding="utf-8"))
            self.assertEqual(list(results), ["survival-arena"])
            self.assertEqual(play.call_count, 1)
            self.assertEqual(play.call_args.args[-1], "origins")
            assets = root / results["survival-arena"]["arena"]
            self.assertEqual((assets / "collision-bevy.glb").read_bytes()[:4], b"glTF")
            play.reset_mock()
            self.assertEqual(main([*args, "--log-dir", tmp]), 0)
            self.assertEqual([call.args[-1] for call in play.call_args_list],
                             ["origins", "tranzit", "dierise", "buried"])

    def test_unknown_map_and_mode_fail_before_writing_reports(self):
        for suite, flag, name in [("maps", "--map", "../invalid"),
                                  ("modes", "--mode", "no_such_mode"),
                                  ("menu", "--speed", "0"),
                                  ("network", "--speed", "51"),
                                  ("render", "--speed", "1.5"),
                                  ("zombies", "--map", "mp_raid"),
                                  ("render", "--map", "origins")]:
            with self.subTest(suite=suite), TemporaryDirectory() as tmp, redirect_stderr(StringIO()):
                report = Path(tmp) / "report"
                with self.assertRaises(SystemExit) as error:
                    main(["--exe", __file__, "--log-dir", str(report), "--suite", suite, flag, name])
                self.assertEqual(error.exception.code, 2)
                self.assertFalse(report.exists())

    def test_mixed_filters_only_launch_the_matching_game(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), \
                patch("runner.Game") as launch, patch("runner.test_level", return_value={}) as level, \
                patch("zombies.test_survival", return_value={}) as play:
            args = ["--exe", __file__, "--log-dir", tmp, "--suite", "maps", "zombies",
                    "--map", "dierise", "mp_raid"]
            self.assertEqual(main(args), 0)
            launch.assert_called_once()
            self.assertEqual(level.call_args.args[-1], "mp_raid")
            self.assertEqual(play.call_args.args[-1], "dierise")

    def test_arena_cannot_stand_in_for_real_map_coverage(self):
        for args in (["--suite", "maps"], ["--suite", "render"], ["--map", DEFAULT_MAP],
                     ["--graphical-clients"], ["--suite", "dive"], ["--asset-root", "."]):
            with self.subTest(args=args), redirect_stderr(StringIO()), self.assertRaises(SystemExit) as error:
                main(["--exe", __file__, "--arena", *args])
            self.assertEqual(error.exception.code, 2)


class DiveTests(unittest.TestCase):
    def test_dive_uses_the_visible_graphical_match_and_explicit_asset_root(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), patch("runner.Game") as launch, \
                patch("dive.validate", return_value={}):
            self.assertEqual(main(["--exe", __file__, "--log-dir", tmp, "--asset-root", tmp,
                                   "--suite", "dive"]), 0)
            self.assertEqual(launch.call_args.args[1], ["--mp", "--mode", "tdm", "--map", DEFAULT_MAP,
                                                        "--bots", "0"])
            self.assertEqual(launch.call_args.kwargs["asset_root"], Path(tmp).resolve())
            self.assertFalse(launch.call_args.kwargs["background"])
            self.assertTrue(launch.call_args.kwargs["paused"])

    def test_dive_flags_cannot_substitute_for_player_travel(self):
        from dive import _measure

        start = dict(tick=0, grounded=True, diving=False, prone=False, health=100, feet_y=0.,
                     position=[0., .9, 4.], sprint_remaining=4., eye_height=1.62)
        sprint = dict(start, tick=24, sprinting=True, sprint_remaining=3.6, position=[0., .9, 2.])
        air = [dict(start, tick=24 + i, sprinting=False, diving=True, sliding=False, grounded=False,
                    feet_y=min(i, 13 - i) * .15, velocity=[0., 4. if i < 6 else -2., -6.],
                    position=[0., 1.9, 2. - i / 10])
               for i in range(1, 13)]
        ground = [dict(start, tick=37 + i, prone=True, diving=i == 0, sliding=i == 0,
                       recovery=.1 if i == 1 else 0., eye_height=.3, velocity=[0., 0., 0.],
                       position=[0., .375, .7 - i / 10]) for i in range(3)]
        self.assertTrue(_measure(start, sprint, air, ground, start, -1)["dive_flags"])
        for row in air + ground:
            row["position"][2] = 2.
        with self.assertRaises(AssertionError):
            _measure(start, sprint, air, ground, start, -1)

    def test_camera_check_uses_the_rendered_transform_when_available(self):
        from dive import _view

        game = Mock()
        game.state.return_value = {"frame": 2, "tick": 14}
        player = dict(id=0, position=[0., .9, 1.], height=1.8, eye_height=1.62)
        rig = dict(id=0, sockets={"tag_flash": [0., 1.5, .5]})
        game.wait.return_value = dict(frame=10, tick=14, paused=True, players=[player], arsenal={"actors": [rig]})
        self.assertIsNone(_view(game, 0, "old-build")["camera"])
        player["camera_position"] = [0., 1.6, 5.]
        with self.assertRaises(AssertionError):
            _view(game, 0, "frozen-camera")

    def test_clip_choice_alone_cannot_pass_the_rendered_dive(self):
        from dive import _check_clips

        views, onset = {}, {}
        for stage, action in (("enter", "dtp_in"), ("air", "dtp_loop"),
                              ("slide", "dtp_out"), ("stand", "idleAnim")):
            clip = dict(clip="actual-node", action=action, weight=1., seek=.15)
            views["out-" + stage] = dict(tick=10, weapon="mp7_mp", hands=[clip])
            onset[action] = dict(clip, tick=2, seek=.10)
        _check_clips(views, "out", onset)
        for stage, change in (("enter", dict(weight=.001)), ("air", dict(seek=.10)),
                              ("slide", dict(action="idleAnim")), ("stand", dict(action="dtp_out"))):
            clip = views["out-" + stage]["hands"][0]
            with self.subTest(stage=stage), patch.dict(clip, change), self.assertRaises(AssertionError):
                _check_clips(views, "out", onset)

    def test_missing_weapon_pixels_fail_and_restore_the_model_at_the_same_tick(self):
        from dive import _weapon_pixels

        game = Mock()
        game.call.return_value = {"frame": 10}
        view = dict(tick=64, camera=[1., 2., 3.], image="visible.png")
        state = dict(tick=64, frame=18, paused=True, players=[dict(id=0, camera_position=view["camera"])])
        game.wait.side_effect = [dict(state, arsenal={"actors": [dict(id=0, visible=meshes)]})
                                 for meshes in (0, 16)]
        game.screenshot.return_value = "empty.png"
        with patch("first_person.changed_fraction", return_value=0.), self.assertRaisesRegex(
                AssertionError, "hiding the recovered weapon"):
            _weapon_pixels(game, 0, "empty", view)
        self.assertEqual([call.kwargs["visible"] for call in game.call.call_args_list], [False, True])


class SurvivalJoinTests(unittest.TestCase):
    def test_paused_host_advances_until_a_loaded_survivor_appears(self):
        from zombies import _join

        server, client, stack = Mock(), Mock(), Mock()
        stack.enter_context.return_value = client
        server.state.return_value = {"server": {"addr": "127.0.0.1:1"}}
        client.state.return_value = {"client": {"slot": 1, "error": None,
                                                "lobby": {"zombies": True, "capacity": 4}}}
        loaded = {"players": [{"id": 1, "name": "Alice", "local": True}]}
        server.step.side_effect = [{"players": []}, loaded]
        client.wait.return_value = loaded
        with patch("zombies.time.sleep"):
            self.assertEqual(_join(server, stack, Mock(), Path("."), "Alice", {}), (client, 1))
        self.assertEqual(server.step.call_count, 2)
        joined = client.wait.call_args.args[0]
        self.assertTrue(joined(loaded))
        self.assertFalse(joined({"players": [{"id": 0, "name": "Alice", "local": True}]}))

    def test_render_tells_an_admitted_but_unspawned_teammate_from_a_loaded_one(self):
        from network import test_coop_render

        host, camera, teammate = Mock(), Mock(), Mock()
        host.state.return_value = {"server": {"addr": "127.0.0.1:1"}}
        host.step.return_value = {"players": [{"id": 0, "name": "Scout"}]}
        for slot, client in enumerate((camera, teammate)):
            client.state.return_value = {"client": {"slot": slot, "error": None,
                                                    "lobby": {"zombies": True, "capacity": 4}}}
        launch = Mock(side_effect=[nullcontext(game) for game in (host, camera, teammate)])
        with patch("zombies.time.sleep"):
            with self.assertRaisesRegex(AssertionError, "Host never spawned Ranger in slot 1"):
                test_coop_render(launch, Path("."))
        camera.wait.assert_called_once()
        teammate.wait.assert_not_called()


class ScreenshotTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.game = Game(__file__, ["--mp"], directory.name)
        self.game.process = Mock(spec=subprocess.Popen)
        self.game.process.poll.return_value = None
        self.game.call = Mock()

    def test_capture_waits_for_the_writer_and_discards_stale_frames(self):
        path = self.game.capture
        header = b"\x89PNG\r\n\x1a\n"
        end = b"IEND\xaeB\x60\x82"
        path.write_bytes(header + b"old" + end)
        self.game.call.side_effect = lambda _: self.assertFalse(path.exists())
        parts = iter((header[:2], header + b"new", header + b"new" + end))
        with patch("runner.time.sleep", side_effect=lambda _: path.write_bytes(next(parts))):
            capture = self.game.screenshot("survivors")
        self.assertEqual(capture.read_bytes(), header + b"new" + end)
        self.assertFalse(path.exists())

    def test_bad_png_signature_cannot_pass_with_a_trailing_iend(self):
        self.game.call.side_effect = lambda _: self.game.capture.write_bytes(b"bad dataIEND\xaeB\x60\x82")
        with self.assertRaisesRegex(ValueError, "Invalid PNG"):
            self.game.screenshot("walker")

    def test_final_png_can_still_be_locked_by_the_writer(self):
        self.game.call.side_effect = lambda _: self.game.capture.write_bytes(b"\x89PNG\r\n\x1a\nIEND\xaeB\x60\x82")
        target = self.game.directory / "walker.png"
        with patch.object(Path, "replace", side_effect=[PermissionError(), target]), patch("runner.time.sleep"):
            self.assertEqual(self.game.screenshot("walker"), target)

    def test_process_failure_during_capture_reports_the_log_immediately(self):
        (self.game.directory / "game.log").write_text("time ERROR renderer: device lost\n")
        self.game.process.poll.return_value = 1
        with self.assertRaisesRegex(RuntimeError, "device lost"):
            self.game.screenshot("walker")


class GameStopTests(unittest.TestCase):
    def setUp(self):
        self.game = Game.__new__(Game)
        self.game.args = ["--menu"]
        self.game.call = Mock()
        self.game.process = Mock(spec=subprocess.Popen)
        self.game.process.poll.return_value = None
        self.game.process.pid = 11
        self.game.last = {"process_id": 11}

    def test_state_from_a_different_process_prevents_quit_on_that_port(self):
        for state in ({"process_id": 12}, {}, None):
            self.game.rpc = Mock(return_value=state)
            with self.assertRaisesRegex(RuntimeError, "different game process"):
                self.game.state()
            self.game.stop()
            self.game.call.assert_not_called()

    def test_commands_include_the_owned_child_pid(self):
        self.game.rpc = Mock()
        Game.call(self.game, "step", ticks=3)
        self.game.rpc.assert_called_once_with("command", {"action": "step", "ticks": 3, "process_id": 11})

    def test_teardown_runs_even_when_writing_the_failure_snapshot_fails(self):
        self.game.last = {"ready": True}
        self.game.save = Mock(side_effect=OSError("report is full"))
        with self.assertRaisesRegex(OSError, "report is full"):
            self.game.__exit__(ValueError, None, None)
        self.game.process.wait.assert_called_once()

    def test_nonzero_exit_after_a_successful_check_fails_the_run(self):
        with TemporaryDirectory() as tmp:
            self.game.directory = Path(tmp)
            self.game.process.returncode = 1
            with self.assertRaisesRegex(RuntimeError, "Game exited with 1"):
                self.game.__exit__(None, None, None)
            self.game.process.wait.assert_called_once()

    def test_connection_reset_during_load_reports_the_actual_failure(self):
        with TemporaryDirectory() as tmp, patch("runner.subprocess.Popen") as launch:
            game = Game(__file__, ["--mp"], tmp)
            launch.return_value.poll.return_value = 1
            launch.return_value.returncode = 1

            def load(*args, **kwargs):
                (game.directory / "game.log").write_text("time ERROR assets: Missing inputs:\nmesh.bin\n")
                raise ConnectionResetError()

            game.wait = load
            with self.assertRaisesRegex(RuntimeError, "Missing inputs: mesh.bin"):
                game.__enter__()

    def test_child_that_ignores_termination_is_still_reaped(self):
        timeout = subprocess.TimeoutExpired("game", 6)
        self.game.process.wait.side_effect = [timeout, timeout, -9]
        self.game.stop()
        self.game.process.terminate.assert_called_once()
        self.game.process.kill.assert_called_once()
        self.assertEqual(self.game.process.wait.call_count, 3)

    def test_malformed_quit_reply_still_waits_for_exit(self):
        self.game.call.side_effect = json.JSONDecodeError("partial reply", "{", 1)
        self.game.stop()
        self.game.process.wait.assert_called_once()

    def test_exited_child_is_untouched(self):
        self.game.process.poll.return_value = 0
        self.game.stop()
        self.game.call.assert_not_called()
        self.game.process.terminate.assert_not_called()

    def test_quit_receipt_is_followed_by_a_wait(self):
        self.game.stop()
        self.game.call.assert_called_once_with("quit")
        self.game.process.wait.assert_called_once()
        self.game.process.terminate.assert_not_called()

    def test_unresponsive_child_is_terminated_and_reaped(self):
        self.game.process.wait.side_effect = [subprocess.TimeoutExpired("game", 6), 1]
        self.game.stop()
        self.game.process.terminate.assert_called_once_with()
        self.assertEqual(self.game.process.wait.call_count, 2)

    def test_quit_connection_loss_rechecks_child_before_termination(self):
        self.game.call.side_effect = ConnectionResetError()
        self.game.process.poll.side_effect = [None, 0]
        self.game.stop()
        self.game.process.terminate.assert_not_called()

    def test_graphical_app_has_time_to_release_device_after_brp_disconnects(self):
        self.game.call.side_effect = ConnectionResetError()
        self.game.stop()
        self.assertGreaterEqual(self.game.process.wait.call_args.kwargs["timeout"], 30)
        self.game.process.terminate.assert_not_called()

    def test_dedicated_server_keeps_short_shutdown_timeout(self):
        self.game.args = ["--dedicated", "mp"]
        self.game.stop()
        self.game.process.wait.assert_called_once_with(timeout=6)


if __name__ == "__main__":
    unittest.main()
