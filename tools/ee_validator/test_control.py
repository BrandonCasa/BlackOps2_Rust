import runpy
import unittest
from pathlib import Path
from unittest.mock import patch


class Control(unittest.TestCase):
    def test_quit_does_not_poll_the_exiting_game(self):
        def rpc(method, params=None):
            if method == "origins/validator/state":
                return {"session": 2, "process_id": 123}
            if method == "origins/validator/command":
                return {"phase": "accepted", "request": params}
            raise ConnectionRefusedError("Game exited")

        with patch("sys.argv", ["control.py", "quit"]), patch("client.Client.rpc", side_effect=rpc) as calls:
            runpy.run_path(str(Path(__file__).with_name("control.py")))
        self.assertEqual(calls.call_count, 2)
        self.assertEqual(calls.call_args.args[1]["action"], {"op": "quit"})
        self.assertEqual(calls.call_args.args[1]["process_id"], 123)
