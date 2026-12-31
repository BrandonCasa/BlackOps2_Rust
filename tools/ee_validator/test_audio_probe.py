"""Synthetic BRP receipts and mixer controls. No audio device or recordings."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import audio_probe as probe
from client import ValidationFailure


def _catalog(level):
    sale = level in ("buried", "origins")
    curves = [[[0, 1], [1, 0]], [[0, 1], [1, 1]]]
    return dict(dry=[1, 20], wet=[1, 30], obstruction=.25, duration=30.,
                dry_curves=curves, wet_curves=curves,
                effect="fire_sale" if sale else "double_points",
                cue="mus_fire_sale" if sale else "zmb_double_point_loop")


class _Client:
    def __init__(self, root, level, fault=""):
        self.session = 14
        self.report = root
        self.level = level
        self.catalog = _catalog(level)
        self.fault = fault
        self.closed = self.paused = False
        self.distance = None
        self.remaining = 0.
        self.tick = 81
        self.opening = 2. if fault in ("opening", "replaced") else 0.

    def send(self, action, **_):
        op = action["op"]
        if op == "range":
            self.closed = action.get("close", False)
            return {"after": {"closed": self.closed}}
        if op in ("pause", "resume"):
            self.paused = op == "pause"
        if op == "audio_probe":
            self.distance = action["distance_m"]
            if self.distance == 0:
                self.remaining = 12. if self.fault == "short" else 30.
            return {"after": dict(pickup=12, id=self.catalog["effect"], position=[self.distance, 0, 0])}

    def input(self, ticks):
        self.tick += ticks
        self.remaining = max(0., self.remaining - ticks / 60.)
        self.opening = max(0., self.opening - ticks / 60.)

    def state(self):
        voices = []

        def add(identity, alias, dry=.4, wet=.1, owner=None, fade=None):
            voices.append(dict(id=identity, alias=alias, owner=owner, looping=True, accepted=True,
                               position=[self.distance or 0., 0, 0], fade=fade,
                               mix=dict(dry=dry, wet=wet, paused=self.paused, peak=.12, done=False)))

        effect = self.catalog["effect"]
        sale = effect == "fire_sale"
        if self.opening:
            add(8, probe.ROUND)
            add(1, probe.DEFAULTS[self.level], dry=0.)
        elif not self.remaining or not sale:
            resumed = self.distance == 0 and sale and self.fault != "stale"
            add(5 if resumed or self.fault == "replaced" else 1, probe.DEFAULTS[self.level])
        if self.distance or self.fault == "leak" and self.distance == 0:
            d = self.distance
            dry, wet = max(0., (20. - d) / 19.), max(0., (30. - d) / 29.)
            identity = 9 if self.fault == "restart" and d == 10 else 2
            if self.fault == "flat":
                dry = 1.
            if self.fault == "no_wet" and d > 20:
                wet = 0.
            add(identity, probe.PICKUP, dry, wet, owner=12)
        if self.remaining:
            fade = (dict(out=True, duration=1.) if sale and self.remaining <= 1 and self.fault == "early_fade"
                    else None)
            add(3, self.catalog["cue"], fade=fade)
        audio = dict(listener=[0., 0., 0.], exclusive=None, voices=voices)
        audio[effect] = self.remaining
        return dict(map=self.level, audio_probe=audio, game_state="Paused" if self.paused else "Playing",
                    control=dict(tick=self.tick))

    def wait(self, predicate, **_):
        for _ in range(40):
            state = self.state()
            if predicate(state):
                return state
            self.input(15)
        raise ValidationFailure("Expected mixer state did not occur")


class AudioProbeTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def run_probe(self, level, fault=""):
        client = _Client(self.root, level, fault)
        with patch.object(probe, "_catalog", return_value=client.catalog), patch.object(probe.time, "sleep"):
            try:
                outcome = probe.validate_audio(client, level, self.root)
            finally:
                self.assertTrue(client.closed)
                self.assertFalse(client.paused)
        return json.loads((self.root / outcome["report"]).read_bytes())

    def test_both_pickup_types_pause_then_restore_the_intended_score(self):
        for level in probe.DEFAULTS:
            with self.subTest(level=level):
                result = self.run_probe(level)
                self.assertTrue(result["passed"] and result["closed"])
                self.assertEqual(len(result["distances"]), 5)
                self.assertEqual(result["distances"][2]["dry_ratio"]["observed"], 0.)
                self.assertGreater(result["distances"][2]["wet_ratio"]["observed"], 0.)
                self.assertTrue(result["pause"]["voices"][0]["mix"]["paused"])
                self.assertFalse(result["pause"]["resumed"][0]["mix"]["paused"])
                self.assertEqual(result["last_second"]["voice"]["id"], 3)
                self.assertEqual(result["timing"]["seconds_after_admission"], 30.)

    def test_flat_gain_missing_reverb_and_restarted_voice_fail_distinctly(self):
        for fault, reason in (("flat", "dry at"), ("no_wet", "wet at"), ("restart", "restarted")):
            with self.subTest(fault=fault), self.assertRaisesRegex(ValidationFailure, reason):
                self.run_probe("tranzit", fault)

    def test_effect_leaks_early_fades_and_stale_loops_are_failures(self):
        for fault in ("leak", "early_fade", "stale", "short"):
            with self.subTest(fault=fault), self.assertRaises(ValidationFailure):
                self.run_probe("buried", fault)
            result = json.loads((self.root / "audio-probe.json").read_bytes())
            self.assertFalse(result["passed"])
            self.assertTrue(result["closed"])
            self.assertIn("error", result)

    def test_two_curve_interpolation_uses_distinct_near_and_far_domains(self):
        curves = [[[0, 1], [.5, .3], [1, 0]], [[0, .5], [1, 1]]]
        for distance, expected in ((1, .75), (2, 1.), (4, .65), (6, .3), (10, 0), (20, 0)):
            with self.subTest(distance=distance):
                self.assertAlmostEqual(probe._falloff(distance, [2, 10], curves), expected)

    def test_round_duck_releases_the_same_background_voice(self):
        profile = dict(group=23, fades=[2, 2], max_seconds=44)
        for fault in ("opening", "replaced"):
            client = _Client(self.root, "origins", fault)
            report = dict(default=probe.DEFAULTS["origins"], catalog=dict(round_mute=profile))
            if fault == "replaced":
                with self.assertRaisesRegex(ValidationFailure, "restarted"):
                    probe._initial_score(client, report)
            else:
                voice = probe._initial_score(client, report)
                self.assertEqual(voice["id"], 1)
                self.assertGreater(voice["mix"]["dry"], 0.)
                self.assertEqual(report["ducked"]["voices"][-1]["mix"]["dry"], 0.)

    def test_absent_recording_is_distinct_from_a_catalog_entry(self):
        layer = dict(sound="placeholder", spatial=True, curves=[], wet_distance=[], obstruction=0, reverb_curves=[])
        fixture = dict(audio=dict(aliases={key: dict(native=[layer]) for key in
                                         [probe.PICKUP, "mus_underscore_default", "mus_fire_sale"]}),
                       sounds=[dict(id="placeholder", path="sample.marker", looping=True, distance_min=1, distance=20)])
        (self.root / "audio.json").write_text(json.dumps(fixture))
        (self.root / "game.json").write_text(json.dumps(dict(
            content=dict(powerups=[dict(id="powerup.fire_sale", duration=30)]))))
        with self.assertRaisesRegex(ValidationFailure, "No installed voice"):
            probe._catalog(self.root, "origins")
        (self.root / "sample.marker").touch()
        self.assertEqual(probe._catalog(self.root, "origins")["effect"], "fire_sale")
