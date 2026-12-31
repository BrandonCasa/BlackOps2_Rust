import json
import tempfile
import unittest
from pathlib import Path
from subprocess import TimeoutExpired
from unittest.mock import patch

import run


class Runner(unittest.TestCase):
    def test_rejects_unusable_process_arguments_before_startup(self):
        for option, value in [("--port", "0"), ("--port", "65536"), ("--seed", "-1"), ("--seed", str(2**64))]:
            with self.subTest(option=option, value=value), patch("sys.argv", ["run.py", option, value]), \
                    patch("run.Path.mkdir") as create, patch("sys.stderr"), self.assertRaises(SystemExit) as error:
                run.main()
            self.assertEqual(error.exception.code, 2)
            create.assert_not_called()

    def run_with_foreign_endpoint(self, *options):
        with tempfile.TemporaryDirectory() as root, \
                patch("sys.argv", ["run.py", "--report", str(Path(root) / "report"), *options]), \
                patch("run.socket.socket"), patch("run.subprocess.check_output", return_value=""), \
                patch("run.subprocess.Popen") as launch, patch.object(run.Client, "beat_start"), \
                patch.object(run.Client, "rpc", return_value={"process_id": 42, "session": 1}) as rpc:
            process = launch.return_value
            process.pid = 41
            process.poll.return_value = None
            process.wait.side_effect = [TimeoutExpired("origins", 10), -9]
            process.returncode = -9
            self.assertEqual(run.main(), 1)
            self.assertEqual({call.args[0] for call in rpc.call_args_list}, {"origins/validator/state"})
            summary = json.loads((Path(root) / "report/summary.json").read_text(encoding="utf-8"))
            self.assertIn("different game process", summary["error"])
            env = launch.call_args.kwargs["env"]
            self.assertEqual(Path(env["LOCALAPPDATA"]), Path(root).resolve() / "report")
            self.assertNotIn("ORIGINS_MP_BACKGROUND", env)
            if "--profile" in options:
                self.assertEqual(Path(env["ORIGINS_VALIDATOR_PROFILE"]),
                                 Path(options[options.index("--profile") + 1]).resolve())
            else:
                self.assertNotIn("ORIGINS_VALIDATOR_PROFILE", env)
            self.assertEqual("ORIGINS_VALIDATOR_BACKGROUND" in env, "--background" in options)
            self.assertEqual("ORIGINS_VALIDATOR_WINDOWED" in env, "--windowed" in options)
            check = options[options.index("--until") + 1] if "--until" in options else None
            probe = options[options.index("--render-probe") + 1] if "--render-probe" in options else None
            self.assertEqual("ORIGINS_VALIDATOR_WEAPONS" in env, probe == "bloom" or check in (
                "sliquifier", "puddle-union", "puddle-overlap", "puddle-growth", "weapons", "perks", "range", "ads-walk",
                "staff-effects", "blade", "audio", "locomotion"))
            self.assertEqual("ORIGINS_VALIDATOR_RANGE" in env, check in ("range", "staff-effects", "blade", "audio", "locomotion")
                             or probe in ("contacts", "temporal", "bloom"))
            self.assertEqual("ORIGINS_VALIDATOR_CAPTURE_DEPTH" in env, probe in ("contacts", "temporal", "muzzle"))
            self.assertEqual("ORIGINS_VALIDATOR_AUDIO" in env, check == "audio")
            self.assertEqual("ORIGINS_VALIDATOR_DEVICES" in env, check == "movement-devices")
            self.assertEqual("ORIGINS_VALIDATOR_INSPECT_FRAME" in env, check in (
                "sliquifier", "puddle-union", "puddle-overlap", "puddle-growth", "rendering", "blade", "audio"))
            return process, summary

    @patch.dict("os.environ", ORIGINS_VALIDATOR_CAPTURE_DEPTH="1", ORIGINS_VALIDATOR_AUDIO="1")
    def test_focused_checks_enable_only_the_required_instrumentation(self):
        for probe in ("scene", "muzzle", "contacts", "temporal", "emissive", "bloom"):
            with self.subTest(probe=probe):
                name = "buried" if probe == "contacts" else "origins"
                self.run_with_foreign_endpoint("--until", "rendering", "--map", name, "--render-probe",
                                               probe, "--speed", "1", "--windowed")
        self.run_with_foreign_endpoint("--until", "audio", "--speed", "1", "--windowed")
        self.run_with_foreign_endpoint("--until", "locomotion", "--speed", "50", "--windowed")

    def test_wrong_render_probe_combinations_do_not_start_a_player(self):
        for args in (["--render-probe", "temporal"], ["--until", "rendering", "--render-probe", "contacts"],
                     ["--until", "rendering", "--render-probe", "emissive", "--renderer", "original"],
                     ["--until", "rendering", "--render-probe", "temporal", "--speed", "50"],
                     ["--until", "rendering", "--temporal-lighting", "pair"]):
            with self.subTest(args=args), patch("sys.argv", ["run.py", *args]), patch("sys.stderr"), \
                    patch("run.Path.mkdir") as create, self.assertRaises(SystemExit) as error:
                run.main()
            self.assertEqual(error.exception.code, 2)
            create.assert_not_called()

    @patch.dict("os.environ", ORIGINS_VALIDATOR_WEAPONS="1", ORIGINS_VALIDATOR_RANGE="1")
    def test_sliding_receipts_do_not_enable_range_assists(self):
        self.run_with_foreign_endpoint("--map", "dierise")
        for name in ("sliquifier", "puddle-union", "puddle-overlap", "puddle-growth", "blade", "ads-walk", "movement-devices"):
            self.run_with_foreign_endpoint("--map", "dierise", "--until", name)

    def test_the_five_step_flight_probe_counts_only_its_own_pauses(self):
        flight = dict(pauses=6)
        result = dict(requested_milestone="sliquifier", increments=dict(sliquifier=dict(evidence=dict(flight=flight))))
        state = dict(game_state="Playing", evidence=dict(pauses=6))
        run.check_pauses(state, result)
        self.assertEqual(result["pauses"], 6)
        for data, change in ((flight, dict(pauses=5)), (state, dict(game_state="Paused")),
                             (state["evidence"], dict(pauses=7)), (result, dict(requested_milestone="puddle-union")),
                             (result, dict(requested_milestone="finale"))):
            with self.subTest(change=change), patch.dict(data, change), self.assertRaises(run.ValidationFailure):
                run.check_pauses(state, result)

    def test_growth_steps_must_account_for_every_pause(self):
        growth = dict(pauses=57, steps=56)
        result = dict(requested_milestone="puddle-growth", increments={"puddle-growth": dict(evidence=growth)})
        state = dict(game_state="Playing", evidence=dict(pauses=57))
        run.check_pauses(state, result)
        for data, change in ((growth, dict(steps=54)), (state["evidence"], dict(pauses=58)),
                             (state, dict(game_state="Paused"))):
            with self.subTest(change=change), patch.dict(data, change), self.assertRaises(run.ValidationFailure):
                run.check_pauses(state, result)

    @patch.dict("os.environ", ORIGINS_VALIDATOR_BACKGROUND="1", ORIGINS_VALIDATOR_WINDOWED="1")
    def test_window_mode_comes_from_the_command_line(self):
        self.run_with_foreign_endpoint()
        self.run_with_foreign_endpoint("--windowed")
        self.run_with_foreign_endpoint("--background")

    def test_wrong_endpoint_never_receives_recovery_commands(self):
        process, _ = self.run_with_foreign_endpoint()
        process.terminate.assert_not_called()

    @patch.dict("os.environ", ORIGINS_VALIDATOR_PROFILE="player/victis.json", ORIGINS_MP_BACKGROUND="1")
    def test_only_an_explicit_profile_can_share_progress(self):
        self.run_with_foreign_endpoint("--map", "buried", "--windowed")
        with tempfile.TemporaryDirectory() as root:
            self.run_with_foreign_endpoint("--map", "buried", "--profile", str(Path(root) / "shared.json"))

    def test_stalled_game_is_reaped_and_reported_even_if_the_endpoint_changed(self):
        process, summary = self.run_with_foreign_endpoint("--quit")
        process.terminate.assert_called_once_with()
        process.kill.assert_called_once_with()
        self.assertEqual(process.wait.call_count, 2)
        self.assertEqual(summary["exit_code"], -9)

    def test_explicit_quit_requires_a_clean_shutdown_even_with_a_zero_exit_code(self):
        state = dict(process_id=41, session=1, map="origins", speed=2)
        with tempfile.TemporaryDirectory() as root, \
                patch("sys.argv", ["run.py", "--report", str(Path(root) / "run"), "--windowed", "--quit"]), \
                patch("run.socket.socket"), patch("run.subprocess.check_output", return_value=""), \
                patch("run.subprocess.Popen") as launch, patch.object(run.Client, "beat_start"), \
                patch.object(run.Client, "rpc", return_value=state), patch.object(run.Client, "wait", return_value=state), \
                patch.dict(run.ROUTE, foundation=lambda _: {}), \
                patch.object(run.Client, "send", side_effect=[{}, ConnectionResetError("quit failed")]) as send:
            process = launch.return_value
            process.pid = 41
            process.poll.side_effect = [None, None, 0]
            process.returncode = 0
            self.assertEqual(run.main(), 1)
            self.assertEqual([call.args[0]["op"] for call in send.call_args_list], ["finish", "quit"])
            process.terminate.assert_not_called()
            summary = json.loads((Path(root) / "run/summary.json").read_bytes())
            self.assertEqual(summary["status"], "failed")
            self.assertEqual(summary["exit_code"], 0)
            self.assertIn("quit failed", summary["error"])
