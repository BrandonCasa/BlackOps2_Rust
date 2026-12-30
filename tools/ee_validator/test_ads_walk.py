"""Regression checks for fixed-tick starter movement comparisons."""
import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

import ads_walk as walk
import run
from client import ValidationFailure


class AimedWalk(unittest.TestCase):
    lane = ([0., 1., 0.], [12., 2.62, 0.])
    ref = dict(walk=4.826, strafe=.8, source=[1., 2.], catalog=[1., 1.],
               target_ads_fov=51.07719, ads_base=.4)

    def trial(self, weapon, axis, phase, speed):
        commands = walk._plan(self.lane, axis, phase == "aim", 0.)
        row = dict(axis=axis, phase=phase, commands=commands, lane=self.lane)
        receipts = []
        tick = 80
        for i, c in enumerate(commands):
            tick += c["ticks"]
            firing = dict(weapon=weapon, ads_enabled=True, ads=int("aim" in c["held"]),
                          ads_fov=self.ref["target_ads_fov"])
            # The final run-up tick is still accelerating in the ADS strafe.
            velocity = speed - .125 if i == 1 else speed if axis in c["held"] else 0.
            x = 0. if i == 0 else .5 + min(i - 1, 6) * speed / 60.
            player = dict(grounded=True, sprinting=False, health=100, feet=[x, 1., 0.],
                          velocity=[velocity, 0., 0.])
            after = dict(tick=tick, player=player, weapon=weapon, firing=firing)
            receipts.append(dict(phase="executed", after=after))
        return row, receipts, weapon, self.ref

    def test_six_phases_match_six_displacements_and_six_velocities_on_both_starters(self):
        for weapon in ("weapon.m1911_zm", "weapon.c96_zm"):
            for axis, factor in (("forward", 1.), ("right", .8)):
                for phase, speed in (("before", 4.826), ("aim", 3.8608), ("after", 4.826)):
                    args = self.trial(weapon, axis, phase, speed * factor)
                    walk._measure(*args)
                    self.assertAlmostEqual(args[0]["speed_mps"], speed * factor)
                    self.assertAlmostEqual(args[0]["travel_mps"], speed * factor)
                    commands = args[0]["commands"]
                    self.assertEqual(commands[0]["aim"][::2], [12., 0.] if axis == "forward" else [0., -12.])
                    self.assertFalse(any("aim" in c for c in commands[1:]))
                    self.assertEqual(commands[-1]["held"], [])

    def test_reject_double_speed_and_any_bad_sample_inside_the_measured_window(self):
        weapon = "weapon.m1911_zm"
        with self.assertRaisesRegex(ValidationFailure, "9.652"):
            walk._measure(*self.trial(weapon, "forward", "aim", 9.652))
        args = self.trial(weapon, "right", "aim", 3.08864)
        samples = args[1]
        first, last = samples[2]["after"], samples[-2]["after"]
        for obj, change in ((samples[2], dict(phase="accepted")), (first, dict(tick=95)),
                            (first["firing"], dict(ads=.9)), (last["firing"], dict(ads_fov=65.)),
                            (first, dict(weapon="weapon.c96_zm")), (first["player"], dict(sprinting=True)),
                            (first["player"], dict(muddy=True)), (first["player"], dict(slick=True)),
                            (first["player"], dict(platform=32)), (first["player"], dict(terrain_scale=.85)),
                            (last["player"], dict(grounded=False)), (last["player"], dict(feet=[.5, 1., 0.])),
                            (last["player"], dict(feet=[.808864, 1., .08])),
                            (first["player"], dict(velocity=[2.963, 0., 0.])),
                            (last["player"], dict(velocity=[3.3, 0., 0.]))):
            with self.subTest(change=change), patch.dict(obj, change), self.assertRaises(ValidationFailure):
                walk._measure(*args)

    def test_short_spawn_uses_nearby_level_floor_and_excludes_obstructed_lanes(self):
        client = Mock()
        player = dict(feet=[0., 1., 0.], eye=[0., 2.62, 0.])

        def probe(method, batch, **kwargs):
            self.assertEqual(method, "origins/validator/jump_probes")
            self.assertLessEqual(len(batch), 64)
            if "runup_ticks" not in batch[0]:
                return dict(results=[dict(landed=2, clear=i == 0, playable=True, feet=[i + 1., 1., 0.])
                                     for i in range(len(batch))])
            rows = []
            for case in batch:
                x, y, z = case["feet"]
                dx, dz = ((case["aim"][i] - case["feet"][i]) / 12. for i in (0, 2))
                runup = [dict(grounded=True, feet=[x + r * dx, y, z + r * dz])
                         for r in ([.85] if x == 0 else [1., 2., 3., 4., 5., 6.])]
                rows.append(dict(runup=runup))
            return dict(results=rows)

        client.rpc.side_effect = probe
        feet, aim = walk._lane(client, player, minimum=5.65, avoid=[[4., 1., 0.]])
        self.assertEqual(feet, [1., 1., 0.])
        self.assertAlmostEqual(math.dist(feet[::2], aim[::2]), 12.)
        self.assertGreater(abs(aim[2]), 1.)
        self.assertEqual(client.rpc.call_args.args[1][0]["runup_ticks"], 60)

    def test_full_roster_uses_uncapped_values_and_declared_alternates_only(self):
        starter = "weapon.c96_zm"
        rules = {starter: "weapon.upgraded", "weapon.pair": None, "weapon.staff": None}
        mechanics = dict(ads_enabled=True, movement=[1., 1.], ads_seconds=[.475, .6], ads_fov=51.)
        gun = dict(id=starter, mechanics=mechanics, presentation="pistol")
        guns = [gun, dict(gun, id="weapon.upgraded", attachments={"scope": {"alternate": "weapon.alt"}}),
                dict(gun, id="weapon.alt"), dict(gun, id="weapon.pair", dual_weapon="weapon.left"),
                dict(gun, id="weapon.staff", mechanics=dict(mechanics, ads_enabled=False))]
        sources = {g["id"].removeprefix("weapon."): dict(info=dict(moveSpeedScale="1", adsMoveSpeedScale="2",
                   aimDownSight="1" if g["mechanics"]["ads_enabled"] else "0")) for g in guns}
        tuning = dict(walk_speed=4.826, sprint_speed=7.239, physics=dict(strafe_scale=.8))
        with TemporaryDirectory() as tmp, patch("ads_walk._roster", return_value=rules):
            root = Path(tmp)
            for file, content in (("game", dict(tuning=tuning)), ("weapons", dict(weapons=guns)),
                                  ("source-weapons", sources)):
                (root / (file + ".json")).write_text(json.dumps(content))
            self.assertEqual(list(walk._loadouts("origins", root, starter, False)), [starter])
            all_guns = walk._loadouts("origins", root, starter, True)
            self.assertEqual(set(all_guns), {starter, "weapon.upgraded", "weapon.alt"})
            alt = all_guns["weapon.alt"]
            self.assertEqual((alt["primary"], alt["attachment"]), ("weapon.upgraded", "scope"))
            self.assertEqual(alt["reference"]["source"], [1., 2.])
            commands = walk._plan(self.lane, "forward", True, -math.pi / 2, alt["reference"]["ads_seconds"])
            self.assertGreater(commands[0]["ticks"], 60 * .475)
            self.assertGreater(commands[-1]["ticks"], 60 * .6)

    def test_full_run_requires_stance_evidence_and_a_neutral_reset(self):
        args = self.trial("weapon.c96_zm", "forward", "aim", 3.8608)
        args[0]["require_posture"] = True
        with self.assertRaisesRegex(ValidationFailure, "stance evidence"):
            walk._measure(*args)
        for row in args[1]:
            row["after"]["player"].update(crouched=False, prone=False)
        walk._measure(*args)
        for i, change in ((0, dict(velocity=[.25, 0., 0.])), (-1, dict(velocity=[.5, 0., 0.])),
                          (2, dict(prone=True)), (4, dict(crouched=True)), (3, dict(goo_contact=True))):
            with patch.dict(args[1][i]["after"]["player"], change), self.assertRaises(ValidationFailure):
                walk._measure(*args)

    def test_only_interrupted_windows_retry_and_never_count_toward_the_six_trials(self):
        client = Mock()
        client.state.return_value = dict(enemies=[])
        for error in (walk.Interrupted("blocked"), ValidationFailure("wrong speed")):
            case = dict(trials=[], interruptions=[])
            with patch("ads_walk._trial", side_effect=[error] + [None] * 6) as trial, \
                    patch("ads_walk._lane", return_value=self.lane) as probe:
                if isinstance(error, walk.Interrupted):
                    walk._exercise(client, case, {}, self.lane, True)
                    self.assertEqual((len(case["interruptions"]), trial.call_count), (1, 7))
                    probe.assert_called_once()
                else:
                    with self.assertRaisesRegex(ValidationFailure, "wrong speed"):
                        walk._exercise(client, case, {}, self.lane, True)
                    probe.assert_not_called()
                self.assertEqual(len(case["trials"]), 6)

    def test_all_weapons_never_enables_assists_for_an_unrelated_route(self):
        with patch("sys.argv", ["run.py", "--until", "foundation", "--all-weapons"]), patch("sys.stderr"), \
                patch("run.Path.mkdir") as create, self.assertRaises(SystemExit) as error:
            run.main()
        self.assertEqual(error.exception.code, 2)
        create.assert_not_called()
