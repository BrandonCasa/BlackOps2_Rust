"""Offline checks for the BRP flight evidence validator."""
import unittest
from copy import deepcopy

from client import ValidationFailure
from sliquifier_flight import STEP, check_flight


def samples():
    rows = []
    for tick in range(5):
        z = -STEP * (tick + 1)
        rows.append(dict(tick=90 + tick, projectile=12, trail=14, bolt=[10., 2., z],
                         tip=[10., 2., z], droplets=[[10.02, 2., z + i * .254] for i in range(1, 11)]))
    return rows


class FlightTests(unittest.TestCase):
    def test_same_bolt_and_droplet_trail_cross_the_lane(self):
        result = check_flight(samples())
        self.assertEqual(len(result["spans"]), 4)
        self.assertAlmostEqual(result["distance_m"], STEP * 4)
        self.assertTrue(all(s["droplets"] == 10 for s in result["spans"]))

    def test_rejects_hidden_static_detached_or_swapped_effects(self):
        frames = samples()
        for edit in (dict(projectile=None), dict(projectile=20), dict(trail=21), dict(tick=99),
                     dict(bolt=frames[1]["bolt"]), dict(tip=frames[0]["tip"]),
                     dict(droplets=[]), dict(droplets=[frames[2]["tip"]] * 12),
                     dict(droplets=frames[0]["droplets"]),
                     dict(droplets=[[x+2, y, z] for x, y, z in frames[2]["droplets"]])):
            with self.subTest(edit=edit), self.assertRaises(ValidationFailure):
                rows = deepcopy(frames)
                rows[2].update(edit)
                check_flight(rows)
        with self.assertRaises(ValidationFailure):
            check_flight(frames[:3])
