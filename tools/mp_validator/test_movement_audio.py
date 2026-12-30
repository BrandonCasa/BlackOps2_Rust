"""Movement BRP evidence must come from the current pawn, action and device."""

import unittest
from unittest.mock import Mock

from movement_audio import MovementAudio


def snapshot(*rows, available=True):
    return dict(paused=True, arsenal={"movement_audio": dict(available=available, recent=list(rows))})


def voice(seq, kind="mantle", alias="fly_gear_mantle_plr", **changes):
    event = dict(seq=seq, id=7, local=True, kind=kind, alias=alias, gain=.002, started=True)
    return dict(event, **changes)


class MovementAudioTests(unittest.TestCase):
    def setUp(self):
        self.game = Mock(args=["--mp"], env={})
        self.game.state.return_value = snapshot()
        self.frames = []

        def wait(predicate, timeout):
            self.assertTrue(0 < timeout <= 10.)
            while self.frames:
                state = self.frames.pop(0)
                if predicate(state):
                    return state
            raise TimeoutError

        self.game.wait.side_effect = wait

    def test_dive_tracks_only_fresh_local_voices_and_waits_for_the_output_device(self):
        self.game.state.return_value = snapshot(voice(23, started=False))
        step = voice(25, "step", "fly_step_sprint_plr_concrete")
        launch = voice(26, "dive_launch", "fly_dtp_launch_plr")
        impact = voice(27, "dive_land", "fly_dtp_land_plr_default")
        before = [voice(23), voice(24, id=2, local=False)]
        self.frames = [snapshot(*before, dict(step, started=False)), snapshot(*before, step),
                       snapshot(step, launch), snapshot(launch, impact), snapshot(impact)]
        audio = MovementAudio(self.game, 7, "return")
        audio.expect("step")
        audio.expect("dive_launch")
        audio.expect("dive_land")
        audio.expect()
        self.assertEqual(audio.evidence, {"after": 23, "events": [step, launch, impact]})
        self.game.step.assert_not_called()
        self.assertFalse(self.frames)

    def test_stale_remote_weapon_and_ambient_events_never_count_as_a_new_local_mantle(self):
        self.game.state.return_value = snapshot(voice(1, started=False))
        state = snapshot(voice(1), voice(2, id=4), voice(3, local=False))
        state["arsenal"]["weapon_audio"] = {"recent": [voice(4)]}
        state["ambient"] = [voice(5)]
        self.frames = [state]
        with self.assertRaisesRegex(AssertionError, "after seq 1 expected mantle"):
            MovementAudio(self.game, 7, "high").expect("mantle")

    def test_muted_unstarted_or_mislabeled_voices_cannot_pass(self):
        for changes in (dict(gain=0.), dict(gain=-.1), dict(gain=True),
                        dict(gain=float("nan")), dict(gain=float("inf")),
                        dict(alias="wpn_mp7_fire_plr"), dict(alias="amb_street_loop"),
                        dict(alias="fly_prone_n_mantle_npc"), dict(started=False)):
            self.frames = [snapshot(voice(1, **changes))]
            with self.subTest(changes=changes), self.assertRaises(AssertionError):
                MovementAudio(self.game, 7, "high").expect("mantle")

    def test_missed_duplicate_or_out_of_order_actions_fail(self):
        for rows in ([voice(2)], [voice(1), voice(1)], [voice(1), voice(2)],
                     [voice(1, "jump", "fly_step_walk_plr_brick"), voice(2)]):
            self.frames = [snapshot(*rows)]
            with self.subTest(rows=rows), self.assertRaises(AssertionError):
                MovementAudio(self.game, 7, "high").expect("mantle")
        self.game.state.return_value = snapshot(voice(10))
        self.frames = [snapshot(voice(1))]
        with self.assertRaisesRegex(AssertionError, "trace reset"):
            MovementAudio(self.game, 7, "return").expect()

    def test_clip_checks_takeoff_and_landing_separately_and_low_shelf_rejects_extra_impacts(self):
        jump = voice(1, "jump", "fly_step_walk_plr_brick")
        land = voice(2, "land", "fly_land_plr_concrete")
        self.frames = [snapshot(jump), snapshot(jump, land)]
        audio = MovementAudio(self.game, 7, "clip")
        audio.expect("jump")
        audio.expect("land")
        self.assertEqual(audio.evidence["events"], [jump, land])
        self.frames = [snapshot(jump), snapshot(jump, land)]
        audio = MovementAudio(self.game, 7, "low")
        audio.expect("jump")
        with self.assertRaises(AssertionError):
            audio.expect()

    def test_wrong_gait_unrelated_step_and_secondary_layers_cannot_replace_primary_voices(self):
        for expected, kind, alias in (("step", "step", "fly_step_walk_plr_default"),
                                      ("jump", "step", "fly_step_walk_plr_default"),
                                      ("land", "land", "fly_land_plr_concrete_sec"),
                                      ("dive_land", "dive_land", "fly_dtp_land_plr_lfe")):
            self.frames = [snapshot(voice(1, kind, alias))]
            with self.subTest(alias=alias), self.assertRaises(AssertionError):
                MovementAudio(self.game, 7, "action").expect(expected)

    def test_hidden_games_missing_telemetry_and_missing_banks_fail_with_context(self):
        for args, env in ((["--headless"], {}), (["--dedicated"], {}), (["--mp"], {"ORIGINS_MP_BACKGROUND": "1"})):
            self.game.args, self.game.env = args, env
            with self.assertRaisesRegex(AssertionError, "visible graphical"):
                MovementAudio(self.game, 7, "high")
        self.game.args, self.game.env = ["--mp"], {}
        for state, reason in ((dict(arsenal={}), "dev-tools"), (snapshot(available=False), "audio.json")):
            self.game.state.return_value = state
            with self.assertRaisesRegex(AssertionError, reason):
                MovementAudio(self.game, 7, "high")
        self.game.wait.assert_not_called()
