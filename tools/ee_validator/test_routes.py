import unittest
from unittest.mock import Mock, call, patch

from client import Client, ValidationFailure
from routes import walk_lightning_bank


class LightningBank(unittest.TestCase):
    destination = [57.2, -3.4, -76.949554]

    def frame(self, *, robot=1, side=1, active=True, delay=0, height=-3.79, seconds=0):
        return {
            "session": 1,
            "control": dict(failure=None, aborted=False, tick=seconds * 60, simulation_seconds=seconds),
            "player": {"feet": [56.91, -3.4, -80.53]},
            "robots": {"passes": [None, {"delay": delay} if active else None, None]},
            "robot_feet": [dict(robot=robot, side=side, position=[54.68, height, -78.74])],
            "enemies": [],
        }

    def setUp(self):
        self.client = Client()
        self.client.rpc = Mock(side_effect=AssertionError("Unexpected game command"))
        self.client.state = Mock()
        self.walk = self.enterContext(patch("routes.walk_to"))
        self.shoot = self.enterContext(patch("routes.shoot_at"))
        self.enterContext(patch("client.time.sleep"))

    def test_waits_for_a_foot_that_descends_during_the_walk_then_retries_the_same_leg(self):
        self.client.state.side_effect = [self.frame(height=12), self.frame(), self.frame(),
                                         self.frame(height=12, seconds=4)]
        self.walk.side_effect = [ValidationFailure("Walking route is blocked near the bend"), None]
        walk_lightning_bank(self.client, self.destination)
        self.assertEqual(self.client.state.call_count, 4)
        self.assertEqual(self.walk.call_args_list,
                         [call(self.client, self.destination, tolerance=0.25, seconds=15)] * 2)
        self.shoot.assert_not_called()

    def test_wait_for_a_planted_foot_is_bounded(self):
        self.client.state.side_effect = [self.frame(), self.frame(seconds=41)]
        with self.assertRaisesRegex(ValidationFailure, "Wait timed out"):
            walk_lightning_bank(self.client, self.destination)
        self.walk.assert_not_called()

    def test_unrelated_feet_do_not_hide_a_blocked_path(self):
        self.walk.side_effect = ValidationFailure("Walking route is blocked")
        for change in (dict(side=0), dict(robot=2), dict(active=False), dict(delay=1), dict(height=12)):
            with self.subTest(**change):
                self.client.state.side_effect = [self.frame(**change), self.frame(**change)]
                with self.assertRaisesRegex(ValidationFailure, "Walking route is blocked"):
                    walk_lightning_bank(self.client, self.destination)
        self.shoot.assert_not_called()

    def test_a_visible_zombie_still_uses_the_existing_retry_budget(self):
        frame = self.frame(active=False)
        frame["enemies"] = [dict(entity=17, life="ActorAlive", visible=True, emerged=True,
                                position=[56.9, -3.4, -80.0])]
        self.client.state.side_effect = [frame] * 9
        self.walk.side_effect = ValidationFailure("Walking route is blocked")
        with self.assertRaisesRegex(ValidationFailure, "Walking route is blocked"):
            walk_lightning_bank(self.client, self.destination)
        self.assertEqual(self.walk.call_count, 5)
        self.assertEqual(self.shoot.call_args_list,
                         [call(self.client, 17, shots=4, label="Clear the narrow bank")] * 4)
