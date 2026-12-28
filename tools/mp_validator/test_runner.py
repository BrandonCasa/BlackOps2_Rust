"""Regression checks for the BRP runner's per-game teardown."""
import subprocess
import unittest
from unittest.mock import Mock

from runner import Game


class GameStopTests(unittest.TestCase):
    def setUp(self):
        self.game = Game.__new__(Game)
        self.game.args = ["--menu"]
        self.game.call = Mock()
        self.game.process = Mock(spec=subprocess.Popen)
        self.game.process.poll.return_value = None

    def test_exited_child_is_untouched(self):
        self.game.process.poll.return_value = 0
        self.game.stop()
        self.game.call.assert_not_called()
        self.game.process.terminate.assert_not_called()

    def test_quit_receipt_is_followed_by_a_wait(self):
        self.game.stop()
        self.game.call.assert_called_once_with("quit")
        self.game.process.wait.assert_called_once()
        self.game.process.terminate.assert_not_called()

    def test_unresponsive_child_is_terminated_and_reaped(self):
        self.game.process.wait.side_effect = [subprocess.TimeoutExpired("game", 6), 1]
        self.game.stop()
        self.game.process.terminate.assert_called_once_with()
        self.assertEqual(self.game.process.wait.call_count, 2)

    def test_quit_connection_loss_rechecks_child_before_termination(self):
        self.game.call.side_effect = ConnectionResetError()
        self.game.process.poll.side_effect = [None, 0]
        self.game.stop()
        self.game.process.terminate.assert_not_called()

    def test_graphical_app_has_time_to_release_device_after_brp_disconnects(self):
        self.game.call.side_effect = ConnectionResetError()
        self.game.stop()
        self.assertGreaterEqual(self.game.process.wait.call_args.kwargs["timeout"], 30)
        self.game.process.terminate.assert_not_called()

    def test_dedicated_server_keeps_short_shutdown_timeout(self):
        self.game.args = ["--dedicated", "mp"]
        self.game.stop()
        self.game.process.wait.assert_called_once_with(timeout=6)


if __name__ == "__main__":
    unittest.main()
