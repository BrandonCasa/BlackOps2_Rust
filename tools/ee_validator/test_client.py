import unittest
from unittest.mock import patch

from client import Client, ValidationFailure


class ClientWait(unittest.TestCase):
    def test_frozen_clock_cannot_block_a_command_forever(self):
        client = Client()
        state = {"session": 1, "control": {"tick": 4, "simulation_seconds": 1,
                                           "failure": None, "aborted": False}}
        with patch.object(client, "state", return_value=state), patch("client.time.sleep"), \
                patch("client.time.monotonic", side_effect=[0, 1, 62, 63]):
            with self.assertRaisesRegex(ValidationFailure, "stalled"):
                client.wait(lambda _: False)

    def test_slow_but_advancing_clock_keeps_simulation_budget(self):
        client = Client()
        states = [{"session": 1, "control": {"tick": i, "simulation_seconds": i / 60,
                                             "failure": None, "aborted": False}} for i in range(4)]
        with patch.object(client, "state", side_effect=states), patch("client.time.sleep"), \
                patch("client.time.monotonic", side_effect=[0, 1, 41, 81, 121]):
            self.assertEqual(client.wait(lambda s: s["control"]["tick"] == 3), states[-1])
