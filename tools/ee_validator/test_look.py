"""Check raw-count scoring, including the distinction between current and target FOV."""
import math
import unittest
from unittest.mock import Mock

import look
from client import ValidationFailure


class LookTests(unittest.TestCase):
    def test_old_build_does_not_change_loadout_or_pause(self):
        client = Mock()
        client.state.return_value = dict(camera={})
        report = {}
        look.validate(client, None, "starter", report)
        self.assertEqual(report["look"]["status"], "unavailable")
        client.send.assert_not_called()

    def test_single_batch_contains_raw_counts_on_both_transition_edges(self):
        for seconds in ([.1, .1], [.25, .25], [.4, .5]):
            scope = seconds == [.4, .5]
            plan = list(look._plan(dict(seconds=seconds, attachment="vzoom" if scope else None)))
            self.assertLessEqual(len(plan), 64)
            for phase, command in plan:
                self.assertEqual(set(command), {"op", "ticks", "held", "look"})
                self.assertEqual(command["ticks"], 1)
                self.assertTrue(all(command["look"]))
            phases = [phase for phase, _ in plan]
            self.assertEqual(phases.index("interrupt") - 1, round(30 * seconds[0]))
            self.assertEqual(phases.count("release"), round(60 * seconds[1]))
            self.assertEqual(phases.count("wide"), int(scope))

    def test_zoom_uses_current_lens_and_rejects_old_fixed_slowdown(self):
        target = 11.27814
        case = dict(weapon="scope", seconds=[.4, .5], targets=[target], fractions=[.016, .05],
                    samples=[dict(pitch_rad_per_count=.002)])
        command = dict(held=["aim"], look=[17, -11])

        def state(tick, rate):
            return dict(control=dict(tick=tick), camera={look.FOV: target},
                        player=dict(yaw=-17 * rate, pitch=11 * rate),
                        firing=dict(weapon="scope", ads=1., ads_fov=target, shots=0))

        rate = .002 * math.tan(math.radians(target / 2)) / math.tan(math.radians(27.5))
        look._sample(case, "aimed", command, state(0, 0.), state(1, rate))
        self.assertAlmostEqual(case["samples"][-1]["screen_ratio"], 1.)
        with self.assertRaisesRegex(ValidationFailure, "Mouse response"):
            look._sample(case, "aimed", command, state(0, 0.), state(1, .0012))
        middle = look._lens(.5, case["fractions"], target)
        self.assertTrue(target < middle < 55.)
