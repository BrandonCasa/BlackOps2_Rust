import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from campaign import VISITS, main, verify


class Campaign(unittest.TestCase):
    def setUp(self):
        self.save = dict(card="dierise", tables=[True, True, False], swipes=[False, True, False],
                         towers=["maxis", "maxis", None])
        steps = {}
        for i, name in enumerate(("foundation", "preparation", "upgrades", "finale"), 1):
            steps[name] = dict(session=1, start_tick=i * 10, end_tick=i * 10 + 9,
                               interactions=i, evidence={"played": True})
        self.result = dict(status="passed", map="dierise", side="maxis", session=1, exit_code=0,
                           start_at="foundation", requested_milestone="finale", skipped=[],
                           pauses=0, increments=steps)

    def test_reject_interrupted_and_partial_runs(self):
        visit = VISITS[1]
        self.assertEqual(verify(visit, "maxis", self.result, self.save)["ticks"], 49)
        for change in (dict(pauses=1), dict(skipped=["foundation"]), dict(exit_code=None),
                       dict(shutdown_error="timeout"), dict(start_at="upgrades")):
            with self.subTest(change=change), self.assertRaises(ValueError):
                verify(visit, "maxis", self.result | change, self.save)
        for change in (dict(start_tick=28), dict(session=2), dict(interactions=0), dict(evidence={})):
            steps = self.result["increments"].copy()
            steps["upgrades"] = steps["upgrades"] | change
            with self.subTest(change=change), self.assertRaises(ValueError):
                verify(visit, "maxis", self.result | dict(increments=steps), self.save)

    def test_reject_wrong_card_and_mixed_towers(self):
        for change in (dict(card="tranzit"), dict(swipes=[True, False, False]),
                       dict(towers=["richtofen", "maxis", None])):
            with self.subTest(change=change), self.assertRaises(ValueError):
                verify(VISITS[1], "maxis", self.result, self.save | change)

    def test_failed_save_copy_records_the_visit_and_stops_before_launch(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve() / "campaign"
            first_save = json.dumps(dict(card="tranzit", tables=[True, False, False],
                                         swipes=[False] * 3, towers=["maxis", None, None])).encode()

            def first_visit(command, **kwargs):
                report = Path(command[command.index("--report") + 1])
                profile = Path(command[command.index("--profile") + 1])
                self.assertEqual(profile, root / "01-tranzit.json")
                self.assertFalse(profile.exists())
                report.mkdir()
                (report / "summary.json").write_text(json.dumps(self.result | dict(map="tranzit")), encoding="utf-8")
                profile.write_bytes(first_save)

            with patch("sys.argv", ["campaign.py", "--side", "maxis", "--windowed", "--report", str(root)]), \
                    patch("campaign.subprocess.run", side_effect=first_visit) as launch, \
                    patch("campaign.shutil.copyfile", side_effect=PermissionError("save copy denied")), \
                    patch("sys.stderr"):
                self.assertEqual(main(), 1)
            launch.assert_called_once()
            summary = json.loads((root / "campaign.json").read_bytes())
            self.assertEqual(summary["status"], "failed")
            self.assertEqual(summary["visit"], "02-dierise")
            self.assertIn("save copy denied", summary["error"])
            self.assertEqual([visit["map"] for visit in summary["visits"]], ["tranzit"])
            self.assertEqual((root / "01-tranzit.json").read_bytes(), first_save)

    def test_final_reset_requires_a_real_reward(self):
        stage = self.result["increments"]["foundation"]
        result = self.result | dict(map="buried", requested_milestone="foundation",
                                    increments={"foundation": stage})
        cleared = dict(card=None, tables=[True] * 3, swipes=[False] * 3, towers=[None] * 3)
        ending = dict(activated="maxis", rewarded=False)
        stage["evidence"] = dict(endgame=dict(linked=True, ending=ending))
        with self.assertRaisesRegex(ValueError, "reward"):
            verify(VISITS[-1], "maxis", result, cleared)
        ending["rewarded"] = True
        self.assertEqual(verify(VISITS[-1], "maxis", result, cleared)["towers"], [None] * 3)
        with self.assertRaisesRegex(ValueError, "swipes"):
            verify(VISITS[-1], "maxis", result, cleared | dict(swipes=[True] * 3))
