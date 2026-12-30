"""Offline assertions for authoritative co-op motion and interaction evidence."""
import math
import unittest
from unittest.mock import Mock, patch

import zombies as zm


class Survival(unittest.TestCase):
    @staticmethod
    def player(**update):
        return dict(id=2, name="Alice", local=False, grounded=True, health=100, state="Standing",
                    weapon="m1911_zm", ads=1., yaw=0., position=[1., 2., 3.],
                    velocity=[0., 0., -3.8608], points=500, magazine=8, reserve=32) | update

    def test_host_displacement_and_velocity_must_match_six_ticks_of_local_input(self):
        a, b = self.player(), self.player(position=[1., 2., 2.61392])
        start, end = dict(tick=33, players=[a]), dict(tick=39, players=[b])

        def measure(axis="forward", yaw=0., speed=3.8608):
            return zm._walk_window(start, end, 2, "m1911_zm", yaw, axis, True, speed)

        self.assertAlmostEqual(measure()["travel_mps"], 3.8608)
        for target, change in ((end, dict(tick=40)), (b, dict(grounded=False)), (a, dict(ads=.8)),
                               (b, dict(position=a["position"])), (b, dict(velocity=[0., 0., -9.652])),
                               (a, dict(weapon="c96_zm")), (a, dict(magazine=7))):
            with self.subTest(change=change), patch.dict(target, change), self.assertRaises(AssertionError):
                measure()
        for p in (a, b):
            p.update(yaw=math.pi / 2, velocity=[0., 0., -3.08864])
        b["position"][2] = 2.691136
        self.assertAlmostEqual(measure("right", math.pi / 2, 3.08864)["travel_mps"], 3.08864)

    def test_replication_allows_two_ticks_of_transport_lag_but_no_stale_pose_or_wrong_owner(self):
        expected = self.player()
        owner = self.player(local=True, position=[1., 2., 3.1287])
        peer = Mock()
        peer.wait.return_value = dict(players=[owner])
        zm._replicated(peer, 2, expected, True)
        match = peer.wait.call_args.args[0]
        self.assertTrue(match(peer.wait.return_value))
        for change in (dict(local=False), dict(position=[1., 2., 3.2]), dict(ads=0.),
                       dict(weapon="m14_zm"), dict(velocity=[0., 0., 0.]), dict(reserve=31)):
            with patch.dict(owner, change):
                self.assertFalse(match(peer.wait.return_value))

    def test_purchase_needs_a_supported_prompt_real_buyer_and_matching_inventory_on_both_peers(self):
        wall = dict(position=[1., 2., 3.], name="M14", price=500, magazine=8, reach=2.)
        before = self.player(prompt="Buy M14  [500]")
        after = self.player(points=0, weapon="m14_zm", prompt="Buy M14 ammo  [250]")
        server, owner, observer = Mock(), Mock(), Mock()
        server.step.return_value = dict(players=[before])
        with patch("zombies._until", return_value=dict(players=[after])), \
                patch("zombies._replicated", return_value=after) as sync:
            self.assertEqual(zm._purchase(server, owner, observer, 2, wall), dict(weapon="m14_zm", spent=500))
            self.assertEqual([call.args[0] for call in sync.call_args_list], [owner, observer])
            self.assertTrue(owner.control.call_args.kwargs["interact"])
            server.control.assert_not_called()
            owner.release.assert_called_once_with(2)
            for change in (dict(points=100), dict(magazine=0), dict(prompt=before["prompt"])):
                with patch.dict(after, change), self.assertRaises(AssertionError):
                    zm._purchase(server, owner, observer, 2, wall)
