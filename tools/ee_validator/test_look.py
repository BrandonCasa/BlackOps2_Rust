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

    def test_plan_contains_raw_counts_on_both_transition_edges(self):
        for seconds in ([.1, .1], [.25, .25], [.4, .5]):
            scope = seconds == [.4, .5]
            plan = list(look._plan(dict(seconds=seconds, attachment="vzoom" if scope else None)))
            for phase, command in plan:
                self.assertEqual(set(command), {"op", "ticks", "held", "look"})
                self.assertEqual(command["ticks"], 1)
                self.assertTrue(all(command["look"]))
            phases = [phase for phase, _ in plan]
            self.assertEqual(phases.index("interrupt") - 1, round(30 * seconds[0]))
            self.assertEqual(phases.count("release"), round(60 * seconds[1]))
            self.assertEqual(phases.count("wide"), 8 if scope else 0)
            self.assertEqual(phases.count("narrow"), 8 if scope else 0)
            if scope:
                self.assertLess(phases.index("zoom_in"), phases.index("zoom_out"))

    def test_attachment_inherits_each_zero_window_but_weapon_zero_is_a_cut(self):
        gun = dict(id="rifle", mechanics=dict(ads_seconds=[.25, .25], ads_zoom_fraction=[.5, .4],
                                             ads_fov=38.552603),
                   attachments=dict(reflex=dict(ads_zoom_fraction=[0., 0.]),
                                    rangefinder=dict(ads_zoom_fraction=[.3, 0.])))
        self.assertEqual(look._case(gun, "reflex")["fractions"], [.5, .4])
        self.assertEqual(look._case(gun, "rangefinder")["fractions"], [.3, .4])
        self.assertEqual(look._lens(.999, 0., [11.278142]), look.HIP)
        self.assertAlmostEqual(look._lens(1., 0., [11.278142]), 11.278142)
        self.assertAlmostEqual(look._lens(1., .4, [65.]), look.HIP)
        self.assertAlmostEqual(look._lens(1., .4, [3.]), 7.508333, places=5)

    def test_reversals_keep_the_window_from_the_last_endpoint(self):
        target = 38.552602818
        case = dict(weapon="rifle", seconds=[8/60, 8/60], targets=[target], fractions=[.5, .25],
                    samples=[])
        # Source horizontal hip and target are 69.52821 and 50 degrees.
        half, quarter = 46.627887369, 50.773660310
        before = self._state(0, "rifle", .75, target, half)
        case["samples"].append(dict(pitch_rad_per_count=.002))
        for aim, pose, fov in [(False, .625, quarter), (True, .75, half), (True, .875, 42.556320),
                               (True, 1., target), (False, .875, half), (False, .75, look.HIP),
                               (True, .875, half)]:
            before = self._step(case, before, ["aim"] if aim else [], pose, target, fov)

    @staticmethod
    def _state(tick, weapon, ads, target, fov, rate=0.):
        return dict(control=dict(tick=tick), camera={look.FOV: fov},
                    player=dict(yaw=-17 * rate, pitch=11 * rate),
                    firing=dict(weapon=weapon, ads=ads, ads_fov=target, shots=0))

    def _step(self, case, before, held, pose, target, fov):
        scale = math.tan(math.radians(before["camera"][look.FOV] / 2)) / math.tan(math.radians(27.5))
        rate = .002 * scale + before["player"]["pitch"] / 11
        after = self._state(before["control"]["tick"] + 1, case["weapon"], pose, target, fov, rate)
        look._sample(case, "transition", dict(held=held, look=[17, -11]), before, after)
        return after

    def test_scope_target_switches_before_the_camera_finishes_its_125_ms_zoom(self):
        wide, narrow = 26.609128, 11.278142
        case = dict(weapon="scope", seconds=[.4, .5], targets=[narrow, wide], fractions=[.016, .05],
                    samples=[dict(pitch_rad_per_count=.002)])
        before = self._state(0, "scope", 1., wide, wide)
        for tick, fov in enumerate([24.532913, 22.468367, 20.414504, 18.370342,
                                    16.334907, 14.307228, 12.286340, narrow]):
            held = ["aim", "staff_secondary"] if tick == 0 else ["aim"]
            before = self._step(case, before, held, 1., narrow, fov)
        self.assertEqual(case["samples"][-1]["blend"], 1.)

    def test_zoom_uses_current_lens_and_rejects_old_fixed_slowdown(self):
        target = 11.27814
        case = dict(weapon="scope", seconds=[.4, .5], targets=[target], fractions=[.016, .05],
                    samples=[dict(pitch_rad_per_count=.002)])
        command = dict(held=["aim"], look=[17, -11])

        def state(tick, rate):
            return self._state(tick, "scope", 1., target, target, rate)

        rate = .002 * math.tan(math.radians(target / 2)) / math.tan(math.radians(27.5))
        look._sample(case, "aimed", command, state(0, 0.), state(1, rate))
        self.assertAlmostEqual(case["samples"][-1]["screen_ratio"], 1.)
        with self.assertRaisesRegex(ValidationFailure, "Mouse response"):
            look._sample(case, "aimed", command, state(0, 0.), state(1, .0012))
        self.assertEqual(look._lens(.5, case["fractions"][0], [target]), look.HIP)
