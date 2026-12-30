import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from client import ValidationFailure
import range_tests as r


def weapon():
    return dict(id="weapon.test", category="bullet", damage=100, fire_interval=0.1,
                mechanics=dict(delivery="hitscan", pellets=1, penetration=[1]*32,
                               fire=dict(mode="semi"), ads_enabled=True, ads_seconds=[0.2, 0.2],
                               minimum_damage=50, damage_range=[10, 20],
                               hit_multipliers=[1, 2, 2.5, 1, 1.25] + [1]*16,
                               explosion_radius=0))


def actor(entity, z=2):
    return dict(entity=entity, health=150, position=[0, 1, z], aim=[0, 1.4, z],
                head=[0, 1.7, z], head_offset=[0, 0.7, 0])


def hit(target=12, amount=125, region="upper_torso", **extras):
    event = dict(target=target, attacker=9, source="weapon.test", tick=21, kind="hit",
                 delivery="weapon", before=150, category="bullet", lethal=amount >= 150,
                 amount=amount, base_amount=amount, point=[0, 1.5, 2], region=region, insta_kill=False)
    event.update(extras)
    return event


def survivor(entity, health):
    return dict(entity=entity, health=health, life="ActorAlive")


def player():
    return dict(eye=[0, 1.5, 0], feet=[0, 0, 0], yaw=0, pitch=0, entity=9)


def verify(events, survivors, test="body", *, secondary=None, gun=None):
    targets = [actor(12), actor(13, 3)] if secondary else [actor(12)]
    return r._verify(dict(test=test, secondary=secondary), gun or weapon(), targets,
                     dict(events=events, player=player()), dict(enemies=survivors), {})


class RangeEvidence(unittest.TestCase):
    def test_native_damage_truncates_before_location_multiplier(self):
        gun = weapon()
        self.assertEqual(r._damage(gun, "upper_torso", 2), 125)
        self.assertEqual(r._damage(gun, "head", 15.1), 185)
        self.assertEqual(r._damage(gun, "helmet", 30), 100)
        self.assertEqual(r._damage(gun, "head", 30), 125)
        gun["mechanics"]["damage_range"] = [10, 10]
        self.assertEqual(r._damage(gun, "head", 30), 250)

    def test_first_round_and_scripted_round_health(self):
        profile = dict(health_start=150, exponential_round=3, health_increase=100, health_multiplier=0.1)
        self.assertEqual([r._health(profile, n) for n in range(1, 5)], [150, 250, 275, 302])

    def test_only_fresh_target_scoped_events_qualify(self):
        before = dict(session=3, evidence=dict(sequence=5))
        events = [dict(sequence=n, session=s, kind="hit", tick=21, data=hit(i))
                  for n, s, i in [(5, 3, 12), (6, 2, 12), (7, 3, 9), (8, 3, 12)]]
        after = dict(session=3, evidence=dict(sequence=8, events=events))
        self.assertEqual(r._events(before, after, [actor(12)]), [hit()])
        events.pop(2)
        with self.assertRaises(r.Blocked):
            r._events(before, after, [actor(12)])
        after["session"] = 4
        with self.assertRaises(ValidationFailure):
            r._events(before, after, [actor(12)])

    def test_health_chain_and_exact_damage_must_both_match(self):
        verify([hit()], [survivor(12, 25)])
        for bad in [hit(amount=124), hit(before=200), hit(insta_kill=True),
                    hit(source="weapon.other"), hit(lethal=True), hit(attacker=3)]:
            with self.subTest(bad=bad), self.assertRaises(ValidationFailure):
                verify([bad], [survivor(12, 150 - bad["amount"])])
        with self.assertRaises(ValidationFailure):
            verify([hit()], [survivor(12, 24)])
        with self.assertRaises(r.Miss):
            verify([hit()], [survivor(12, 25)], "head")

    def test_head_kill_requires_single_corresponding_death(self):
        shot = hit(amount=250, region="head")
        death = dict(shot, kind="kill")
        verify([shot, death], [], "head")
        for events in [[shot], [shot, death, death], [shot, dict(death, target=13)]]:
            with self.assertRaises(ValidationFailure):
                verify(events, [], "head")

    def test_penetration_requires_same_tick_and_reduced_damage(self):
        second = hit(13, 110, point=[0, 1.4, 3])
        verify([hit(), second], [survivor(12, 25), survivor(13, 40)], secondary="penetration")
        with self.assertRaises(r.Miss):
            verify([hit(), dict(second, tick=22, amount=125, base_amount=125)],
                   [survivor(12, 25), survivor(13, 25)], secondary="penetration")
        with self.assertRaises(ValidationFailure):
            verify([hit(), hit(13)], [survivor(12, 25), survivor(13, 25)], secondary="penetration")
        verify([hit()], [survivor(12, 25), survivor(13, 150)], secondary="stop")

    def test_explosion_uses_epicentre_to_actor_distance_and_none_multiplier(self):
        gun = weapon()
        gun["category"] = "explosive"
        gun["mechanics"].update(delivery="projectile", explosion_damage=[120, 20], explosion_radius=2)
        shot = hit(category="explosive", delivery="projectile")
        collateral = hit(13, 70, "none", point=[0, 1, 2], category="explosive", delivery="projectile")
        verify([shot, collateral], [survivor(12, 25), survivor(13, 80)], secondary="splash", gun=gun)
        with self.assertRaises(ValidationFailure):
            verify([shot], [survivor(12, 25), survivor(13, 150)], secondary="splash", gun=gun)

    def test_staff_ice_requires_real_delayed_status_damage(self):
        gun = dict(id="weapon.staff_water_zm", category="ice")
        effect = hit(amount=2050, region="none", category="ice", delivery="status")
        r._effect(dict(upgraded=False), gun, [effect], actor(12))
        with self.assertRaises(ValidationFailure):
            r._effect(dict(upgraded=False), gun, [dict(effect, delivery="projectile")], actor(12))


class RangeSetup(unittest.TestCase):
    def test_plan_keeps_dual_hands_and_falloff(self):
        gun = dict(weapon(), dual_weapon="weapon.partner")
        cases = r._plan({gun["id"]:None}, {gun["id"]:gun}, {})
        self.assertEqual([c["test"] for c in cases], ["body", "head", "body", "head", "falloff"])
        self.assertEqual(r._source(cases[2], gun), gun["dual_weapon"])
        gun["dual_weapon"] = "weapon.m1911lh_upgraded_zm"
        self.assertEqual(r._source(cases[2], gun), gun["id"])
        steps = r._inputs(cases[3], gun, gun, player(), actor(12), 0)
        self.assertEqual([step["held"] for step in steps], [[], ["aim"], []])
        self.assertEqual(steps[0]["aim_offset"], actor(12)["head_offset"])

    def test_charge_uses_actual_hold_and_release(self):
        gun = weapon()
        case = dict(test="effect", charge=3)
        steps = r._inputs(case, gun, gun, player(), actor(12), 0)
        self.assertEqual(steps[1]["ticks"], 60)
        self.assertIn("fire", steps[1]["held"])
        self.assertNotIn("fire", steps[2]["held"])
        self.assertEqual(steps[2]["ticks"], 1)

    def test_no_clear_long_lane_is_explicitly_blocked(self):
        lane = dict(anchor=[0, 0, 0], long=[[0, 0, 9]])
        with self.assertRaises(r.Blocked):
            r._layout(dict(test="falloff"), weapon(), lane, 0)

    def test_bounded_wait_drains_old_effects_and_rejects_duplicate_ids(self):
        client = Mock()
        busy = dict(after=dict(busy=True, targets=[]))
        client.send.side_effect = [busy, dict(after=dict(busy=False, targets=[123]))]
        self.assertEqual(r._stage(client, [[0, 0, 2]]), [123])
        self.assertEqual(client.input.call_count, 1)
        client.send.side_effect = [dict(after=dict(busy=False, targets=[8, 8]))]
        with self.assertRaises(ValidationFailure):
            r._stage(client, [[0, 0, 2], [0, 0, 3]])
        client.send.side_effect = [busy] * 10
        with self.assertRaises(r.Blocked):
            r._stage(client, [])

    def test_individual_failures_continue_and_cleanup_runs(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            client = Mock(report=root, session=1)
            state = dict(session=1, player=player(), control=dict(failure=None, aborted=False, paused=False))
            client.state.return_value = client.wait.return_value = state
            client.send.return_value = dict(after=dict(closed=True))
            failed = [r.Miss("wrong region"), r.Blocked("lane unavailable"), None]
            with (patch.object(r, "_read", side_effect=[dict(weapons=[weapon()]), {}, dict(rounds={})]),
                  patch.object(r, "_roster", return_value={"weapon.test":None}),
                  patch.object(r, "_lanes", return_value={}),
                  patch.object(r, "_stage", side_effect=[[], r.Blocked("residual effect")]),
                  patch.object(r, "_exercise", side_effect=failed),
                  self.assertRaises(ValidationFailure)):
                r.validate_range(client, "origins", root)
            report = json.loads((root / "range.json").read_text(encoding="utf-8"))
            self.assertEqual(report["counts"], dict(passed=1, failed=1, blocked=1))
            self.assertTrue(report["closed"])
            self.assertIn("drain_error", report)
            self.assertEqual(len((root / "range.jsonl").read_text().splitlines()), 3)


if __name__ == "__main__":
    unittest.main()
