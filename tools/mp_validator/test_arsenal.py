"""Catalog expectations and controlled BRP observations for the MP weapon checks."""

import json
import unittest
from contextlib import redirect_stdout
from io import StringIO
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from arsenal import CATALOG, Probe, cadence, coverage, expected, gun, loadout, reload_plan, run_case, weapon_channels
from runner import main


DATA = json.loads(CATALOG.read_bytes())


class CatalogTests(unittest.TestCase):
    def test_graphical_cases_wait_for_the_equipped_rigs_loaded_materials(self):
        match = Mock(state={"tick": 4})
        self.assertIsNone(weapon_channels(match, "an94_mp"))
        match.game.wait.assert_not_called()
        counts = dict(meshes=6, color=6, encoded_color=5, slopes=5, specular_gloss=5,
                      occlusion=4, detail=0, unlit=1, finish_layers=4, pending=0)

        def state(tick=4, **overrides):
            actor = dict(local=True, weapon="an94_mp", players=2, ready=2, visible=12,
                         meshes=14, coated=4, channels={**counts, **overrides})
            return dict(tick=tick, paused=True, renderer={}, arsenal=dict(actors=[actor]))

        match.state = state(pending=1)
        match.game.wait.return_value = state()
        self.assertEqual(weapon_channels(match, "an94_mp"), counts)
        match.game.wait.assert_called_once()
        match.game.wait.return_value = state(5)
        with self.assertRaises(AssertionError):
            weapon_channels(match, "an94_mp")
        for bad in ({"color": 0}, {"slopes": 7}, {"finish_layers": 3}):
            match.state = state(**bad)
            with self.assertRaises(AssertionError):
                weapon_channels(match, "an94_mp")

    def test_class_plan_includes_every_hand_and_alternate(self):
        choices = [s["primary"] or s["secondary"] for s in coverage(DATA)]
        profiles = [expected(DATA, p) for p in choices]
        classes = {w["id"] for w in DATA["weapons"]}
        auxiliary = {name for name in DATA["specs"]
                     if name.startswith(("sf_", "gl_")) or name.endswith(("_dw_mp", "_lh_mp"))}
        tested = {s["name"] for s in profiles} | {s["left"] for s in profiles if s["left"]}
        self.assertEqual(tested, classes | auxiliary)
        self.assertEqual({p["camo"] for p in choices}, {c["id"] for c in DATA["camos"]} - {"none"})
        self.assertEqual({a for p in choices for a in p["attachments"]}, {a["id"] for a in DATA["attachments"]})
        for spec in profiles:
            with self.subTest(name=spec["name"]):
                self.assertIn(spec["mode"], ("semi", "burst", "automatic"))
                if spec["left"]:
                    other = expected(DATA, gun(spec["left"]))
                    for field in ("capacity", "reload", "transfer", "mode", "burst", "ads"):
                        self.assertEqual(spec[field], other[field])

    def test_catalog_modifiers_and_distinct_ammo_pools(self):
        extended = expected(DATA, gun("an94_mp", "extclip", "grip"))
        self.assertEqual((extended["capacity"], extended["reserve"]), (40, 120))
        self.assertEqual(expected(DATA, gun("an94_mp", "sf"))["reserve"], 90)
        self.assertEqual(expected(DATA, gun("an94_mp", "gl"))["reserve"], 1)
        self.assertEqual(expected(DATA, gun("minigun_mp"), reward=True)["reserve"], 200)
        self.assertEqual(expected(DATA, gun("m32_mp"), reward=True)["reserve"], 12)
        self.assertAlmostEqual(expected(DATA, gun("mp7_mp", "rf"))["interval"], .064 * .66)
        self.assertAlmostEqual(expected(DATA, gun("fiveseven_mp", "dualclip"))["reload"], 1.63 * .675)

    def test_nonuniform_cadence_and_bolt_cycles(self):
        for name, shots, bolts, ready in (
            ("an94_mp", [1, 5, 11, 17, 23], [], 28),
            ("hamr_mp", [1, 5, 9, 13, 17, 21, 25, 30, 36], [], 42),
            ("sig556_mp", [1, 5, 9], [], 24),
            ("srm1216_mp", [1, 9, 17, 25, 65], [32], 73),
            ("dsr50_mp", [1], [25], 91),
            ("beretta93r_dw_mp", [1, 4, 8], [], 12),
            ("beretta93r_lh_mp", [1, 5, 9], [], 13),
            ("kard_wager_mp", [1], [], 16),
            ("m32_wager_mp", [1], [], 16),
            ("minigun_wager_mp", [1, 4, 6, 8, 10], [], 12),
        ):
            with self.subTest(name=name):
                self.assertEqual(cadence(expected(DATA, gun(name)), 60),
                                 dict(shots=shots, bolts=bolts, ready=ready))

    def test_shell_loops_and_empty_magazine_markers(self):
        for name, spent, transfers, done in (
            ("870mcs_mp", 2, {42: 1, 72: 1}, 144),
            ("judge_mp", 2, {135: 1, 171: 1}, 225),
            ("m32_mp", 2, {132: 1, 168: 1}, 243),
            ("usrpg_mp", 1, {198: 1}, 198),
            ("an94_mp", 5, {81: 5}, 149),
        ):
            with self.subTest(name=name):
                self.assertEqual(reload_plan(expected(DATA, gun(name)), spent, 60), (transfers, done))

    def test_only_sharpshooter_receives_the_validator_rotation_seed(self):
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), patch("runner.Game") as launch, \
                patch("modes.test_mode", return_value={}):
            self.assertEqual(main(["--exe", __file__, "--log-dir", tmp, "--suite", "modes",
                                   "--mode", "oic", "shrp", "gun"]), 0)
            self.assertEqual([(call.kwargs["name"], call.kwargs["env"]) for call in launch.call_args_list],
                             [("oic", None), ("shrp", {"ORIGINS_MP_SHARPSHOOTER_SEED": "1480"}), ("gun", None)])


def fixture(name, observe, *, rounds=None):
    spec = expected(DATA, gun(name))
    m = Mock(a=0, enemies=[1, 2], hz=60, state=dict(tick=0, paused=True))
    initial = dict(weapon=name, capacity=spec["capacity"], health=100, ads=0., hit_marker=0.,
                   magazine=spec["capacity"] if rounds is None else rounds, reserve=spec["reserve"],
                   left_magazine=spec["capacity"] if spec["left"] else None, signal="Idle", sequence=0, action="Ready")
    m.player.return_value = initial

    def step(seconds):
        m.state["tick"] += round(seconds * m.hz)
        m.player.return_value = initial | observe(m.state["tick"])

    m.step.side_effect = step
    return Probe(m, spec, {})


class ObservationTests(unittest.TestCase):
    def test_dual_burst_tap_checks_both_hands_at_every_tick(self):
        def simulate(left):
            def frame(tick):
                right_count = sum(tick >= t for t in (1, 4, 8))
                left_count = sum(tick >= t for t in left)
                hands = ["Fire" if tick < ready else "Idle" for ready in (12, 13)]
                return dict(magazine=15 - right_count, left_magazine=15 - left_count, hand_signals=hands,
                            signal="Fire" if tick < 13 else "Idle", sequence=right_count + left_count)
            probe = fixture("beretta93r_dw_mp", frame)
            plans = {"magazine": cadence(probe.spec, 60),
                     "left_magazine": cadence(expected(DATA, gun("beretta93r_lh_mp")), 60)}
            probe.fire({}, plans, tap=True)
            return probe.trace

        trace = simulate((1, 5, 9))
        self.assertEqual(len(trace), 13)
        self.assertTrue(trace[0]["controls"]["ads"] and trace[0]["controls"]["fire"])
        self.assertFalse(trace[1]["controls"])
        for wrong in ((1,), (1, 4, 9), (1, 5, 10), (1, 5, 9, 13)):
            with self.subTest(wrong=wrong), self.assertRaises(AssertionError):
                simulate(wrong)

    def test_transfer_cannot_happen_early_late_or_without_debiting_reserve(self):
        def simulate(at, debit):
            def frame(tick):
                loaded = tick - 1 >= at
                action = "Ready" if tick == 150 else dict(Reloading=dict(empty=False, transferred=loaded))
                return dict(action=action, magazine=30 if loaded else 25, reserve=90 - debit if loaded else 90)
            fixture("an94_mp", frame, rounds=25).reload()

        simulate(81, 5)
        for args in ((80, 5), (82, 5), (81, 0), (81, 6)):
            with self.subTest(args=args), self.assertRaises(AssertionError):
                simulate(*args)

    def test_bad_equipment_keeps_the_mismatched_observation_and_source_values(self):
        m = fixture("an94_mp", lambda _: {}).match
        m.player.return_value.update(capacity=29, magazine=29)
        pick = gun("an94_mp")
        with redirect_stdout(StringIO()), patch("arsenal.equip", return_value=m.player.return_value):
            result = run_case(m, DATA, "an94_mp", pick, loadout(pick))
        self.assertFalse(result["passed"])
        label, report = m.game.save.call_args.args
        self.assertEqual(label, "weapon-an94_mp")
        saved = json.loads(json.dumps(report))
        self.assertEqual(saved["expected"]["capacity"], 30)
        self.assertEqual(saved["samples"][-1]["capacity"], 29)
        self.assertEqual(saved["failure"]["magazine"], 29)
        self.assertTrue(saved["error"])


if __name__ == "__main__":
    unittest.main()
