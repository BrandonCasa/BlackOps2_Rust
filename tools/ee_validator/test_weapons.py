import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from client import ValidationFailure
import weapons as w


def gun(mode="semi", magazine=12):
    return dict(id="weapon.test", magazine=magazine, fire_interval=0.1, reload_seconds=1,
                reserve=50, presentation="model", mechanics=dict(
                    ads_seconds=[0.2, 0.3], ads_enabled=True, starting_reserve=50,
                    fire=dict(mode=mode), empty_reload=1.5))


def sequence(weapon, **kwargs):
    return w._sequence(weapon, kwargs.pop("info", {}), dict(shots=14, reserve=50), **kwargs)


class PlayerWeapons(unittest.TestCase):
    def test_loaded_blade_requires_matching_live_geometry_and_shot_count(self):
        weapon = "weapon.knife_ballistic_no_melee_upgraded_zm"
        row = dict(weapon=weapon, blade_frames={})
        blade = dict(weapon=weapon, meshes=1, visible=True)
        state = dict(control=dict(tick=80), firing=dict(weapon=weapon, shots=3, magazine=1),
                     loaded_blades=[blade])
        self.assertTrue(w._blade_frame(state, row, "loaded", 3))
        self.assertFalse(w._blade_frame(state, row, "reloaded", 4))
        for rigs in ([], [blade, blade], [blade | {"meshes": 0}], [blade | {"weapon": "other"}]):
            self.assertFalse(w._blade_frame(state | {"loaded_blades": rigs}, row, "loaded", 3))
        state["firing"].update(shots=4, magazine=0)
        self.assertFalse(w._blade_frame(state, row, "empty", 4))
        state["loaded_blades"] = [blade | {"visible": False}]
        self.assertTrue(w._blade_frame(state, row, "empty", 4))
        self.assertFalse(w._blade_frame(state | {"loaded_blades": []}, row, "empty", 4))

    def test_blade_input_batch_retains_tick_checks_and_restores_launch_speed(self):
        name = "weapon.knife_ballistic_zm"
        row = dict(weapon=name, samples=[], errors=[])
        client = Mock(next_id=100)

        def state(tick, magazine, shots):
            return dict(speed=50, control=dict(tick=tick),
                        firing=dict(weapon=name, shots=shots, magazine=magazine),
                        loaded_blades=[dict(weapon=name, meshes=1, visible=bool(magazine))])

        loaded, empty, final = state(49, 1, 0), state(60, 0, 1), state(130, 1, 1)
        inputs = [("press", dict(ticks=1, held=["fire"]), dict(magazine=0)),
                  ("reload finished", dict(ticks=80, held=[]), dict(magazine=1))]
        frames = iter([loaded, empty, final, final])

        def wait(predicate, **_):
            for frame in frames:
                if predicate(frame):
                    return frame
            raise ValidationFailure("No matching frame")

        client.wait.side_effect = wait
        client.receipt.side_effect = [dict(phase="accepted"),
                                      dict(phase="executed", after=dict(tick=130, firing=final["firing"]))]
        client.receipts.return_value = [dict(phase="executed", after=dict(tick=50, firing=empty["firing"]))]
        w._blade_sequence(client, row, inputs, loaded)
        self.assertFalse(row["errors"])
        self.assertEqual(list(row["blade_frames"]), ["loaded", "empty", "reloaded"])
        self.assertEqual(client.send.call_args_list[1].args[0], [s[1] for s in inputs])
        self.assertFalse(client.send.call_args_list[1].kwargs["wait"])
        self.assertEqual(client.send.call_args.args[0], dict(op="speed", value=50))
        with self.assertRaises(ValidationFailure):
            w._blade_sequence(client, row, inputs, loaded)
        self.assertEqual(client.send.call_args.args[0], dict(op="speed", value=50))

    def test_rosters_follow_grants_not_all_exported_models(self):
        origins = w._roster("origins")
        self.assertEqual(origins["weapon.staff_air_zm"], "weapon.staff_air_upgraded_zm")
        self.assertIn("weapon.fivesevendw_zm", origins)
        self.assertFalse({"weapon.fivesevenlh_zm", "weapon.quadrotorturret_zm",
                          "weapon.one_inch_punch_zm", "weapon.defaultweapon_mp"} & origins.keys())
        for name, wonder in (("tranzit", "jetgun"), ("dierise", "slipgun"), ("buried", "slowgun")):
            with self.subTest(map=name):
                roster = w._roster(name)
                self.assertIn(f"weapon.{wonder}_zm", roster)
                self.assertEqual(roster["weapon.m1911_zm"], "weapon.m1911_upgraded_zm")
                self.assertEqual(roster["weapon.m16_zm"], "weapon.m16_gl_upgraded_zm")
                self.assertNotIn("weapon.frag_grenade_zm", roster)

    def test_alternates_and_staff_payloads_enter_through_their_owner(self):
        guns = {g["id"]: g for g in w._read(w.GAMEPLAY / "origins/weapons.json")["weapons"]}
        cases = w._cases(w._roster("origins"), guns)
        launcher = next(c for c in cases if c["weapon"] == "weapon.gl_type95_zm")
        self.assertEqual((launcher["primary"], launcher["attachment"]), ("weapon.type95_upgraded_zm", "gl"))
        staff = [c for c in cases if c["primary"] == "weapon.staff_air_upgraded_zm"]
        self.assertEqual([c.get("charge") for c in staff], [1, 2, 3, None])
        self.assertEqual(staff[2]["payload"], "weapon.staff_air_upgraded3_zm")
        self.assertEqual(staff[3]["weapon"], "weapon.staff_revive_zm")
        self.assertNotIn(staff[2]["payload"], {c["primary"] for c in cases})

    def test_revive_shots_have_a_separate_reserve_on_each_staff(self):
        guns = {g["id"]: g for g in w._read(w.GAMEPLAY / "origins/weapons.json")["weapons"]}
        revive = guns["weapon.staff_revive_zm"]
        for element in ("air", "fire", "water", "lightning"):
            with self.subTest(element=element):
                base = f"weapon.staff_{element}_zm"
                primary = guns[guns[base]["upgraded"]]
                row = dict(primary=primary["id"], base=base, weapon=revive["id"], upgraded=True,
                           errors=[], samples=[])
                initial = dict(weapon=revive["id"], ads=0, ads_enabled=revive["mechanics"]["ads_enabled"],
                               magazine=1, left_magazine=None, reserve=3, shots=10)
                restored = dict(weapon=primary["id"], magazine=primary["magazine"],
                                reserve=primary["mechanics"]["starting_reserve"])
                client = Mock()
                client.wait.side_effect = [{}, dict(firing=initial), dict(firing=restored)]
                with patch.object(w, "_exercise") as exercise, patch.object(w, "_audio"):
                    w._run_case(client, row, guns, {"staff_revive_zm": {"info": {}}})
                self.assertFalse(row["errors"])
                self.assertEqual(exercise.call_args.args[2][-1][2]["reserve"], 2)
        self.assertEqual(w._ammo_key(dict(id="weapon.alt", ammo_group="shared")), "shared")

    def test_bolt_hold_cannot_fire_twice_then_fresh_press_consumes_one_round(self):
        rifle = gun()
        steps = sequence(rifle, info=dict(fireTime="0.2", boltAction="1", rechamberTime="0.96"))
        states = {name: (step, values) for name, step, values in steps}
        self.assertEqual(states["before next shot"][0]["ticks"], 69)
        self.assertEqual(states["hold through ready"][1]["shots"], 15)
        self.assertEqual(states["press again"][1]["shots"], 16)
        self.assertEqual(states["manual reload"][0]["held"], ["reload"])
        self.assertEqual(states["reload finished"][1]["reserve"], 48)

    def test_burst_carries_fractional_intervals_then_stops_while_held(self):
        pistol = gun("burst")
        pistol["mechanics"]["fire"]["shots"] = 3
        steps = sequence(pistol, info=dict(introFireLength="1", introFireTime="0.048",
                                           fireTime="0.064", burstFireDelay="0.08"))
        held = [(step["ticks"], result["shots"]) for _, step, result in steps if "fire" in step["held"]]
        self.assertEqual(held, [(1, 15), (2, 15), (1, 16), (4, 17), (11, 17)])
        self.assertEqual(steps[-1][2]["reserve"], 47)

    def test_rotary_rechamber_and_empty_launcher_reload(self):
        steps = sequence(gun("automatic"), info=dict(boltAction="1", shotsBeforeRechamber="4",
                                                     rechamberTime="0.6", fireTime="0.128"))
        held = [(s, v) for _, s, v in steps if "fire" in s["held"]]
        self.assertEqual(sum(step["ticks"] for step, _ in held), 68)
        self.assertEqual(held[-1][1]["shots"], 19)
        empty = sequence(gun("automatic", magazine=1))
        self.assertEqual(empty[-3][0], "automatic empty reload")
        self.assertEqual(empty[-2][2]["magazine"], 0)
        self.assertEqual(empty[-1][2]["magazine"], 1)
        self.assertEqual(empty[-1][2]["reserve"], 49)

    def test_dual_triggers_spend_independently_then_refill_from_the_same_pool(self):
        steps = sequence(gun(), partner=gun())
        self.assertEqual(steps[0][1]["held"], ["aim"])
        self.assertEqual(steps[0][2], dict(weapon="weapon.test", magazine=12, left_magazine=11,
                                          reserve=50, shots=15, ads=0))
        self.assertEqual(steps[-2][2]["magazine"], 10)
        self.assertEqual(steps[-2][2]["left_magazine"], 11)
        self.assertEqual(steps[-1][2]["reserve"], 47)
        self.assertEqual(steps[-1][2]["left_magazine"], 12)

    def test_transfer_marker_and_shell_insertion_leave_the_gun_busy(self):
        rifle = gun()
        rifle["mechanics"]["reload_transfer_seconds"] = [0.3, 0.5]
        steps = sequence(rifle)
        self.assertEqual(steps[-2][1]["ticks"], 59)
        self.assertEqual(steps[-2][2]["magazine"], 12)
        self.assertFalse(steps[-2][2]["ready"])
        self.assertEqual(steps[-1][1]["ticks"], 1)
        rifle["mechanics"].update(shell_reload=True, reload_start_seconds=0.6,
                                  reload_start_insert=0.2, reload_end_seconds=0.4)
        steps = sequence(rifle)
        self.assertEqual(steps[-3][1]["ticks"], 36)
        self.assertEqual(steps[-3][2]["magazine"], 11)
        self.assertEqual(steps[-3][2]["reserve"], 49)
        self.assertEqual(steps[-2][1]["ticks"], 83)
        self.assertEqual(steps[-1][2]["reserve"], 48)

    def test_each_staff_tier_spends_only_on_release(self):
        for level, ticks, cost in ((1, 1, 1), (2, 30, 3), (3, 60, 6)):
            steps = sequence(gun("charge", magazine=6), charge=level)
            held = [(s, v) for _, s, v in steps if "fire" in s["held"]]
            self.assertEqual(sum(s["ticks"] for s, _ in held), ticks)
            self.assertTrue(all(v["shots"] == 14 and v["magazine"] == 6 for _, v in held))
            self.assertEqual(held[-1][1]["charge"], level)
            release = next(v for name, _, v in steps if name == "release charge")
            self.assertEqual((release["shots"], release["magazine"], release["charge"]), (15, 6 - cost, 0))
            self.assertEqual(steps[-1][2]["reserve"], 50 - cost)

    def test_each_receipt_must_capture_its_own_fixed_tick_and_ammunition(self):
        client = Mock(next_id=90)
        row = dict(weapon="weapon.test", samples=[], errors=[])
        steps = [("press", dict(ticks=1, held=["fire"]), dict(magazine=11)),
                 ("hold", dict(ticks=6, held=["fire"]), dict(magazine=11))]
        first = dict(phase="executed", after=dict(tick=101, firing=dict(magazine=10)))
        client.receipts.return_value = [first]
        client.send.return_value = dict(phase="executed", after=dict(tick=107, firing=dict(magazine=11)))
        w._exercise(client, row, steps)
        self.assertEqual(row["errors"], ["press magazine expected 11, observed 10"])
        client.receipts.assert_called_once_with(90, 1)
        first["after"]["tick"] = 107
        with self.assertRaisesRegex(w.Blocked, "sampled after"):
            w._exercise(client, row, steps)
        first["after"] = None
        with self.assertRaisesRegex(w.Blocked, "fixed-tick"):
            w._exercise(client, row, steps)

    def test_shot_audio_rejects_other_voices_and_missing_telemetry(self):
        row = dict(weapon="weapon.test")
        client = Mock()
        with self.assertRaises(w.Blocked):
            w._audio(client, row, [])
        w._audio(client, row, ["wpn_test"])
        audible = client.wait.call_args.args[0]
        sample = dict(weapon=row["weapon"], peaks={"unrelated": 1, "wpn_test": 0})
        self.assertFalse(audible(dict(firing=sample)))
        sample["peaks"] = {"WPN_TEST": 0.01}
        self.assertTrue(audible(dict(firing=sample)))
        del sample["peaks"]
        with self.assertRaises(w.Blocked):
            audible(dict(firing=sample))

    def test_dual_audio_requires_each_distinct_alias_and_labels_shared_voices(self):
        row = dict(weapon="weapon.test", partner="weapon.left")
        client = Mock()
        with self.assertRaises(w.Blocked):
            w._audio(client, row, ["right"])
        w._audio(client, row, ["right", "left"], ["left"])
        audible = client.wait.call_args.args[0]
        self.assertFalse(audible(dict(firing=dict(weapon=row["weapon"], peaks={"right": 0.04}))))
        self.assertTrue(audible(dict(firing=dict(weapon=row["weapon"], peaks={"right": 0.04, "left": 0.1}))))
        w._audio(client, row, ["both"], ["both"])
        self.assertTrue(row["audio"]["shared_alias"])

    def test_scripted_guns_need_actual_heat_and_pulses(self):
        row = dict(weapon="weapon.slowgun_zm", errors=[], samples=[dict(tick=150, ticks=120)])
        client = Mock()

        def frame(tick, heat, pulses):
            return dict(control=dict(tick=tick),
                        buried=dict(paralyzer=dict(heat=heat, pulses=pulses, active=False, overheated=False)))

        client.state.return_value = frame(220, 16.5, 20)
        w._heat(client, row, frame(0, 0, 0), frame(160, 19.5, 20))
        self.assertEqual(row["errors"], [])
        w._heat(client, row, frame(0, 0, 20), frame(160, 19.5, 20))
        self.assertTrue(row["errors"])

    def test_missing_export_does_not_silently_reduce_coverage(self):
        with TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory / "weapons.json").write_text('{"weapons":[]}', encoding="utf-8")
            (directory / "source-weapons.json").write_text('{}', encoding="utf-8")
            client = Mock(report=directory / "report", session=2)
            client.report.mkdir()
            client.state.return_value = dict(control=dict(aborted=False, failure=None, paused=False))
            with patch("weapons._roster", return_value={"weapon.base": "weapon.upgraded"}):
                with self.assertRaisesRegex(ValidationFailure, "'blocked': 2"):
                    w.weapons(client, "origins", directory)
            report = w._read(client.report / "weapons.json")
            self.assertEqual(report["counts"], dict(passed=0, failed=0, blocked=2))
            lines = (client.report / "weapons.jsonl").read_text(encoding="utf-8").splitlines()
            self.assertEqual([json.loads(line) for line in lines], report["cases"])
