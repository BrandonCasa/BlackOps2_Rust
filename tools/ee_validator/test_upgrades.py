"""Exercise ice stone inputs and attribution using recorded-style BRP observations."""
import math
import unittest
from unittest.mock import Mock, patch

from upgrades import ValidationFailure, shatter_stone


class ShatterTests(unittest.TestCase):
    point = [0., 1.62, -8.]
    weapon = "weapon.m14_upgraded_zm"

    def frame(self, shot, *, broken=False, frozen=True, hit=None, yaw=0., magazine=None):
        events = [] if hit is None else [dict(sequence=955 + shot - 1, kind="hit", data=hit)]
        return dict(player=dict(entity=11, weapon=self.weapon, eye=[0., 1.62, 0.], yaw=yaw, pitch=0.),
                    firing=dict(ready=True, shots=681 + shot, magazine=16 - shot if magazine is None else magazine,
                                aim_seconds=.25, interval=.096),
                    staffs=dict(frozen=[frozen], broken=[broken]),
                    evidence=dict(sequence=954 + shot, events=events),
                    enemies=[dict(entity=23, life="ActorAlive", head=[0., 1.54, -.7])])

    def session(self, *frames):
        client = Mock()
        states = iter(frames)

        def wait(condition, **_):
            state = next(states)
            self.assertTrue(condition(state))
            return state

        client.wait.side_effect = wait
        client.state.side_effect = lambda: next(states)
        return client

    def test_real_interception_reacquires_with_normal_fire_and_native_timing(self):
        hit = dict(attacker=11, source=self.weapon, target=23, before=950, lethal=False)
        client = self.session(self.frame(0), self.frame(1, hit=hit),
                              self.frame(5, yaw=math.pi), self.frame(6, broken=True))
        with patch("upgrades.shoot_at") as clear:
            shatter_stone(client, 0, self.point)
        clear.assert_called_once_with(client, 23, shots=4, head=True,
                                      label="Clear zombie 23 intercepting stone 0")
        client.input.assert_called_once_with(1, ("cycle_weapon",), aim=self.point)
        self.assertEqual(client.send.call_count, 2)
        for call, aim_ticks in zip(client.send.call_args_list, (17, 122)):
            self.assertEqual(call.args[0], [
                dict(op="input", aim=self.point, held=buttons, ticks=ticks)
                for buttons, ticks in ((["aim"], aim_ticks), (["aim", "fire"], 1), ([], 6))])

    def test_clear_miss_stale_hit_or_wrong_attacker_or_weapon_must_fail(self):
        hit = dict(attacker=11, source=self.weapon, target=23)
        stale = self.frame(1, hit=hit)
        stale["evidence"]["events"][0]["sequence"] = 954
        for after in (self.frame(1), stale, self.frame(1, hit=dict(hit, attacker=33)),
                      self.frame(1, hit=dict(hit, source="weapon.staff_water_zm"))):
            with self.subTest(after=after), patch("upgrades.shoot_at") as clear:
                client = self.session(self.frame(0), after)
                with self.assertRaisesRegex(ValidationFailure, "no enemy intercepted"):
                    shatter_stone(client, 0, self.point)
                clear.assert_not_called()
                self.assertEqual(client.send.call_count, 1)

    def test_missing_shot_or_ammo_debit_cannot_pass_on_a_broken_flag(self):
        for after in (self.frame(0, broken=True), self.frame(1, broken=True, magazine=16)):
            with self.subTest(after=after), self.assertRaisesRegex(ValidationFailure, "Expected one"):
                shatter_stone(self.session(self.frame(0), after), 0, self.point)

    def test_empty_rifle_reloads_and_does_not_fire_at_an_unfrozen_stone(self):
        client = self.session(self.frame(0, magazine=0), self.frame(0), self.frame(1, broken=True))
        shatter_stone(client, 0, self.point)
        self.assertEqual(client.input.call_args.args, (1, ("reload",)))
        client = self.session(self.frame(0, frozen=False))
        with self.assertRaisesRegex(ValidationFailure, "not frozen"):
            shatter_stone(client, 0, self.point)
        client.send.assert_not_called()

    def test_intervening_clear_fire_can_break_the_stone_without_a_duplicate_shot(self):
        hit = dict(attacker=11, source=self.weapon, target=23)
        client = self.session(self.frame(0), self.frame(1, hit=hit), self.frame(5, broken=True))
        with patch("upgrades.shoot_at") as clear:
            shatter_stone(client, 0, self.point)
        clear.assert_called_once()
        self.assertEqual(client.send.call_count, 1)

    def test_interceptions_are_bounded_and_do_not_require_an_ammo_grant(self):
        hit = dict(attacker=11, source=self.weapon, target=55, lethal=True)
        frames = [frame for n in range(4) for frame in (self.frame(n), self.frame(n + 1, hit=hit))]
        client = self.session(*frames)
        with patch("upgrades.shoot_at") as clear, self.assertRaisesRegex(ValidationFailure, "Four shots"):
            shatter_stone(client, 0, self.point)
        clear.assert_not_called()
        self.assertEqual(client.send.call_count, 4)
        self.assertTrue(all(isinstance(c.args[0], list) for c in client.send.call_args_list))
