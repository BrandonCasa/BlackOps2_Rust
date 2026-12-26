import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import probe_jumps


class JumpProbes(unittest.TestCase):
    def test_incomplete_batches_never_count_as_inspected(self):
        with tempfile.TemporaryDirectory() as root, patch("probe_jumps.Client") as client, \
                patch("probe_jumps.roof_triangles"), patch("probe_jumps.roof", return_value=1):
            report = Path(root) / "report.json"
            client.return_value.state.return_value = {
                "control": {"paused": True, "tick": 10}, "player": {},
                "movement": {"walk_speed": 2, "sprint_speed": 4, "jump_speed": 5, "radius": 0.3},
            }
            client.return_value.rpc.return_value = {"scope": "fixture", "results": []}
            with patch("sys.argv", ["probe_jumps.py", "--output", str(report)]):
                with self.assertRaisesRegex(ValueError, "results"):
                    probe_jumps.main()
            self.assertFalse(report.exists())
