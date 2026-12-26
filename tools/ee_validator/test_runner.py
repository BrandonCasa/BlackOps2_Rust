import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import run


class Runner(unittest.TestCase):
    def test_wrong_endpoint_never_receives_recovery_commands(self):
        with tempfile.TemporaryDirectory() as root, \
                patch("sys.argv", ["run.py", "--report", str(Path(root) / "report"), "--port", "0"]), \
                patch("run.subprocess.check_output", return_value=""), \
                patch("run.subprocess.Popen") as launch, \
                patch.object(run.Client, "beat_start"), \
                patch.object(run.Client, "rpc", return_value={"process_id": 42, "session": 1}) as rpc:
            launch.return_value.pid = 41
            launch.return_value.poll.return_value = None
            self.assertEqual(run.main(), 1)
            self.assertTrue(rpc.called)
            self.assertEqual({call.args[0] for call in rpc.call_args_list}, {"origins/validator/state"})
