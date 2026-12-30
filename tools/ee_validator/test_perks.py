import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from client import ValidationFailure
import perks


class Perks(unittest.TestCase):
    def test_coverage_names_untested_effects_and_requires_authored_prices(self):
        for level, extra, skipped in (
            ("origins", "mule_kick", "deadshot"), ("tranzit", "stamin_up", "quick_revive"),
            ("dierise", "mule_kick", "whos_who"), ("buried", "double_tap", "vulture_aid"),
        ):
            with self.subTest(level=level), tempfile.TemporaryDirectory() as root:
                folder = Path(root) if level == "origins" else Path(root) / "levels" / level
                folder.mkdir(parents=True, exist_ok=True)
                self.assertEqual(len(set(perks.PLAN[level])), 4)
                self.assertTrue({"speed_cola", "juggernog", extra} <= set(perks.PLAN[level]))
                catalog = [dict(id="perk." + name, price=perks.PRICES[name]) for name in perks.PLAN[level]]
                catalog.append(dict(id="perk." + skipped, price=1500))
                path = folder / "game.json"
                path.write_text(json.dumps(dict(content=dict(perks=catalog))))
                omitted = perks._coverage(level, root)
                self.assertTrue(omitted["perk." + skipped])
                self.assertEqual("double_tap_extra_projectiles" in omitted, level != "origins")
                catalog[0]["price"] = 0
                path.write_text(json.dumps(dict(content=dict(perks=catalog))))
                with self.assertRaisesRegex(ValidationFailure, "mispriced"):
                    perks._coverage(level, root)

    def test_purchase_needs_exact_spend_and_new_acceptance_for_the_right_entity(self):
        client = Mock(session=9)
        before = dict(round=dict(points=4100), interaction=dict(target=8, accepted=1), evidence=dict(sequence=12))
        event = dict(kind="interaction", session=9, sequence=13, tick=23, data=dict(target=8, accepted=2))
        state = dict(round=dict(points=1100), interaction=dict(accepted=2), evidence=dict(events=[event]))
        client.state.return_value = state
        site = dict(entity=8, position=[1, 2, 3], aim=[1, 3, 3])
        args = client, site, before, "perk.speed_cola", 3000
        self.assertEqual(perks._purchase(*args)["spent"], 3000)
        held, release = client.send.call_args.args[0]
        self.assertEqual((held["held"], held["aim"], release["ticks"]), (["interact"], site["aim"], 2))
        for obj, key, invalid in ((state["round"], "points", 4100), (event, "sequence", 11),
                                  (event, "session", 8), (event["data"], "target", 12),
                                  (state["interaction"], "accepted", 3)):
            with self.subTest(key=key), patch.dict(obj, {key: invalid}), self.assertRaises(ValidationFailure):
                perks._purchase(*args)

    def test_exact_cadence_reload_and_ammo_are_mandatory(self):
        for name, interval, transfer, reload in (
            ("baseline", 5, 90, 126), ("speed_cola", 5, 45, 63), ("double_tap", 4, 45, 63),
        ):
            with self.subTest(name=name):
                client = Mock(next_id=81)
                client.state.return_value = dict(firing=dict(weapon=perks.AK, shots=5, ready=True,
                                                             magazine=20, reserve=80))
                second = 100 + interval
                reloading = second + 9
                samples = []
                for tick, fired, mag, reserve, ready in (
                    (100, 1, 19, 80, False), (second - 1, 1, 19, 80, False), (second, 2, 18, 80, False),
                    (second + 8, 2, 18, 80, True), (reloading, 2, 18, 80, False),
                    (reloading + transfer - 1, 2, 18, 80, False), (reloading + transfer, 2, 20, 78, False),
                    (reloading + reload - 1, 2, 20, 78, False), (reloading + reload, 2, 20, 78, True),
                ):
                    firing = dict(weapon=perks.AK, shots=5 + fired, ready=ready, magazine=mag, reserve=reserve)
                    samples.append(dict(phase="executed", after=dict(tick=tick, firing=firing)))
                client.receipts.return_value = samples[:-1]
                client.send.return_value = samples[-1]
                report = dict(guns={})
                kwargs = dict(fast=name != "baseline", double=name == "double_tap")
                perks._gun(client, report, name, **kwargs)
                client.receipts.assert_called_once_with(81, 8)
                row = report["guns"][name]
                self.assertEqual((row["shot_interval_ticks"], row["transfer_ticks"], row["reload_ticks"]),
                                 (interval, transfer, reload))
                for index, missing in ((2, dict(shots=6)), (5, dict(magazine=20)), (6, dict(magazine=18)),
                                       (-1, dict(ready=False)), (-1, dict(reserve=80))):
                    with patch.dict(samples[index]["after"]["firing"], missing), self.assertRaises(ValidationFailure):
                        perks._gun(client, report, name, **kwargs)

    def test_stamin_up_requires_faster_grounded_motion_and_additional_stamina(self):
        lane = [0, 0, 0], [12, 1.5, 0]
        for boosted, speed, stamina in ((False, 7.239, 4), (True, 7.74573, 8)):
            client = Mock(next_id=20)
            start = dict(feet=lane[0], grounded=True, sprinting=False, sprint_remaining=stamina)
            end = dict(feet=[1.75, 0, 0], grounded=True, sprinting=True, sprint_remaining=stamina - .3,
                       velocity=[speed, 0, 0])
            client.receipts.return_value = [dict(phase="executed", after=dict(
                player=player, weapon=perks.AK, tick=tick)) for player, tick in ((start, 50), (end, 68))]
            self.assertEqual(perks._sprint(client, lane, boosted)["speed"], speed)
            client.receipts.assert_called_once_with(20, 2)
            for invalid in (dict(grounded=False), dict(sprinting=False), dict(feet=lane[0]),
                            dict(goo_contact=True), dict(muddy=True), dict(slick=True),
                            dict(platform=12), dict(terrain_scale=.9),
                            dict(velocity=[7.239 if boosted else 0, 0, 0]), dict(sprint_remaining=stamina)):
                with patch.dict(end, invalid), self.assertRaises(ValidationFailure):
                    perks._sprint(client, lane, boosted)

    def test_recovery_needs_real_damage_and_restores_controls_on_timeout(self):
        state = dict(speed=50, player=dict(feet=[0, 0, 1]), enemies=[dict(
            position=[0, 0, 0], life="ActorAlive", emerged=True, generator=None)])
        player = dict(entity=7, life="Standing", health=200, max_health=250)
        hurt = dict(control=dict(tick=90, god=False), player=player)
        full = dict(control=dict(tick=236), player=dict(player, health=250))
        for outcome in (hurt, ValidationFailure("no damage")):
            client = Mock()
            client.state.return_value = dict(round=dict(points=10000))
            client.wait.side_effect = [state, outcome, full]
            if outcome is hurt:
                row = perks._recover(client, None)
                self.assertEqual((row["damaged"], row["recovered"]), (200, 250))
            else:
                with self.assertRaisesRegex(ValidationFailure, "no damage"):
                    perks._recover(client, None)
            commands = [c.args[0] for c in client.send.call_args_list]
            self.assertEqual([c["value"] for c in commands if c["op"] == "speed"], [1, 50])
            self.assertEqual([c["god"] for c in commands if c["op"] == "assist"], [False, True])
            self.assertTrue(all(not c.get("ammo") for c in commands))

    def test_mule_kick_requires_three_retained_weapons_and_a_shot(self):
        client = Mock()
        client.state.return_value = dict(wall_buys=[dict(weapon=perks.THIRD, price=500, enabled=True)])
        weapons = [dict(slot=i, id=w) for i, w in enumerate((perks.SECONDARY, perks.AK, perks.THIRD))]
        active = dict(player=dict(inventory=weapons), firing=dict(shots=9, magazine=8))
        client.wait.return_value = active
        shot = dict(weapon=perks.THIRD, shots=10, magazine=7)
        client.input.return_value = dict(after=dict(firing=shot))
        with patch("perks._stage", return_value=dict(player=dict(inventory=weapons[:2]))), patch("perks._purchase"):
            perks._third_slot(client, None, dict(purchases={}))
            self.assertEqual([c.args[1] for c in client.input.call_args_list],
                             [["weapon_one"], ["weapon_three"], ["fire"]])
            with patch.dict(shot, magazine=8), self.assertRaisesRegex(ValidationFailure, "third-slot shot"):
                perks._third_slot(client, None, dict(purchases={}))
            with patch.dict(active["player"], inventory=weapons[1:]), self.assertRaisesRegex(
                    ValidationFailure, "preserve both"):
                perks._third_slot(client, None, dict(purchases={}))

    def test_failure_is_persisted_instead_of_returning_a_partial_pass(self):
        with tempfile.TemporaryDirectory() as root:
            client = Mock(report=Path(root), session=15)
            with patch("perks._coverage", return_value={}), patch("perks._setup", return_value=(None, None)), \
                    patch("perks._drink", side_effect=ValidationFailure("offline machine")), \
                    self.assertRaisesRegex(ValidationFailure, "offline machine"):
                perks.perks(client, "origins", root)
            report = json.loads((client.report / "perks.json").read_text())
            self.assertEqual((report["status"], report["error"]), ("failed", "offline machine"))
