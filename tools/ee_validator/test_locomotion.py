"""Movement schedule, physical evidence and frozen input without a game process."""
import copy
import math
import unittest
from unittest.mock import Mock, patch

import locomotion as move
from client import ValidationFailure


def _case():
    commands = move._dive_plan()
    player = dict(entity=7, feet=[0., 0., 0.], eye=[0., 1.62, 0.], height=1.8, health=100,
                  velocity=[0., 0., 0.], sprint_remaining=4., yaw=0., pitch=0., prone=False,
                  sprinting=False, diving=False, sliding=False, recovery=0.)
    initial = dict(control=dict(tick=100, simulation_seconds=100 / 60), player=player)
    tick, rows = 0, []
    for command in commands:
        tick += command["ticks"]
        air = 16 < tick < 60
        slide = 60 <= tick < 78
        prone = 21 <= tick < 95
        elapsed = tick - 60
        x = min(tick / 16, 1.) * 1.47 + min(44, max(0, tick - 16)) * .12
        x += sum((5.2 - .17 * i) / 60 for i in range(1, min(elapsed + 1, 18)))
        y = max(0., 1.16 * (1. - ((tick - 36) / 21) ** 2)) if air else 0.
        motion = 5.2 - .17 * elapsed if slide else 7.239 if tick < 60 else 0.
        row = dict(player, tick=100 + tick, feet=[x, y, 0.], grounded=not air, prone=prone,
                   crouched=prone, height=.75 if prone else 1.8, eye_height=.35 if prone else 1.62,
                   velocity=[motion, 5. if air and tick < 35 else -3. if air else 0., 0.],
                   sprinting=tick <= 16, sprint_remaining=4. - min(16, tick) / 60, ads=0., shots=0,
                   diving=air or slide, sliding=slide, since_dive=None if tick < 78 else (tick - 78) / 60,
                   recovery=(84 - tick) / 60 if 78 <= tick < 84 else 0.)
        rows.append(row)
    event = dict(kind="landing", tick=160, data=dict(owner=7, height=1.16))
    return rows, initial, (1., 0.), 7.239, [event]


class LocomotionTests(unittest.TestCase):
    def test_matching_course_uses_unbroken_held_inputs_and_a_single_batch(self):
        self.assertEqual(set(move.COURSES), {"origins", "tranzit", "dierise", "buried"})
        plan = move._dive_plan()
        self.assertLessEqual(len(plan), 64)
        self.assertTrue(all(c["op"] == "input" for c in plan))
        held = [c["held"] for c in plan for _ in range(c["ticks"])]
        self.assertEqual(held[:16], [["forward", "sprint"]] * 16)
        self.assertEqual(held[16], ["forward", "sprint", "prone"])
        self.assertEqual(held[17:92], [["prone"]] * 75)
        self.assertEqual(held[92:], [[]] + [["jump"]] * 49 + [[]])

    def test_dive_scoring_needs_physics_timing_posture_and_landing_evidence(self):
        case = _case()
        rows, _, _, _, events = case
        result = move._score_dive(*case)
        self.assertEqual((result["slide_ticks"], result["recovery_ticks"]), (18, 6))
        self.assertAlmostEqual(result["flight_m"], 5.28)
        for tick, change in ((116, dict(sprint_remaining=4.)), (117, dict(diving=False)),
                             (136, dict(feet=[3., 1., .2])), (160, dict(sliding=False)),
                             (165, dict(velocity=[9., 0., 0.])), (177, dict(prone=False)),
                             (178, dict(recovery=0.)), (180, dict(since_dive=None)),
                             (181, dict(velocity=[1., 0., 0.])), (184, dict(recovery=.01)),
                             (243, dict(crouched=True))):
            sample = next(r for r in rows if r["tick"] == tick)
            with self.subTest(tick=tick), patch.dict(sample, change), self.assertRaises(ValidationFailure):
                move._score_dive(*case)
        for wrong in ([], events * 2, [dict(events[0], kind="jump")], [dict(events[0], tick=161)]):
            with self.subTest(events=wrong), self.assertRaises(ValidationFailure):
                move._score_dive(*case[:-1], wrong)

    def test_fixed_receipts_reject_gaps_and_missing_telemetry(self):
        rows = _case()[0]
        commands = move._dive_plan()
        data = [dict(phase="executed", after=dict(tick=p["tick"], weapon="pistol", player=p,
                                                  firing=dict(weapon="pistol", ads=0., shots=0))) for p in rows]
        self.assertEqual(move._rows(data, commands, "pistol"), rows)
        with patch.dict(data[8]["after"], tick=501), self.assertRaises(ValidationFailure):
            move._rows(data, commands, "pistol")
        del data[0]["after"]["player"]["diving"]
        with self.assertRaisesRegex(ValidationFailure, "telemetry"):
            move._rows(data, commands, "pistol")

    def test_pause_rejects_motion_while_preserving_the_pending_batch(self):
        before = _case()[1]
        before["control"].update(paused=True, queued=0)
        after = copy.deepcopy(before)
        after["control"]["queued"] = len(move._dive_plan())
        move._frozen(before, after)
        for field, change in (("control", dict(tick=101)), ("player", dict(feet=[.01, 0., 0.])),
                              ("player", dict(sprinting=True)), ("player", dict(sprint_remaining=3.99))):
            with self.subTest(change=change), patch.dict(after[field], change), self.assertRaises(ValidationFailure):
                move._frozen(before, after)

    def test_both_overlapping_sweeps_must_have_ground_and_travel(self):
        client = Mock()

        def probe(method, batch, **kw):
            self.assertEqual(method, "origins/validator/jump_probes")
            results = []
            for i, item in enumerate(batch):
                x, y, z = item["feet"]
                if "runup_ticks" not in item:
                    results.append(dict(clear=True, playable=True, landed=5, feet=[x, y - .12, z]))
                    continue
                d = [(item["aim"][a] - item["feet"][a]) / 16 for a in (0, 2)]
                path = [dict(grounded=True, feet=move._point(item["feet"], d, t * .1)) for t in range(51)]
                if client.rpc.call_count == 2 and i == 1:
                    path[32]["grounded"] = False
                results.append(dict(runup=path))
            return dict(results=results)

        client.rpc.side_effect = probe
        report = dict(approaches=[])
        start, direction = move._course(client, "tranzit", report)
        self.assertEqual(start, list(move.COURSES["tranzit"][1][:3]))
        self.assertAlmostEqual(math.hypot(*direction), 1.)
        self.assertIn("rejected", report["approaches"][0])

    def test_wall_needs_a_stationary_blocker_beyond_the_travel_plateau(self):
        client = Mock()
        path = [dict(grounded=True, feet=[min(t * .1, 2.), 0., 0.]) for t in range(51)]

        def probe(_, batch, **kw):
            if "pose_only" in batch[0]:
                self.assertAlmostEqual(batch[0]["feet"][0], 2.15)
                return dict(results=[dict(clear=clear) for _ in batch])
            return dict(results=[dict(runup=path) for _ in batch])

        client.rpc.side_effect = probe
        clear = False
        self.assertEqual(move._wall(client, [0., 0., 0.], (1., 0.))[2], 2.)
        clear = True
        with self.assertRaises(ValidationFailure):
            move._wall(client, [0., 0., 0.], (1., 0.))
