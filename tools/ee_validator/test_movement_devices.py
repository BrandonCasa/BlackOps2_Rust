"""Only actual rider and launch samples can satisfy the device check."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from client import ValidationFailure
from movement_devices import flight, ride


class MovementDevices(unittest.TestCase):
    def test_freight_rejects_missing_support_drift_and_shortcut_descent(self):
        initial = dict(control=dict(tick=40), player=dict(entity=7))
        rows = []
        for i in range(181):
            y = 80 - 49 * i / 180
            rows.append(dict(tick=50 + i, owner=7, feet=[1., y + .02, 0.], grounded=True,
                             platform=4, deck=[1., y, 0.]))
        with TemporaryDirectory() as root:
            state = dict(initial, session=3, device_trace=rows)
            args = Path(root), initial, state, dict(entity=4, position=rows[0]["deck"])
            result = ride(*args)
            self.assertAlmostEqual(result["drop_m"], 49.)
            self.assertEqual(result["end_tick"] - result["start_tick"], 180)
            self.assertTrue((Path(root) / "freight-ride.json").is_file())
            for change in (dict(tick=35), dict(platform=None), dict(owner=22), dict(grounded=False),
                           dict(feet=[1., 70., 0.]), dict(feet=[1., 70., 0.], deck=[1., 69.98, 0.])):
                with self.subTest(change=change), patch.dict(rows[67], change), self.assertRaises(ValidationFailure):
                    ride(*args)

    def test_launch_requires_player_event_and_real_arc_before_ground_contact(self):
        velocity = [13., 22.5, 0.]
        placed = dict(entity=3, position=[0., 1., 0.])
        rows = [dict(tick=12 + i, owner=5, feet=[.18 * i, 1.762 + dy, 0.],
                     grounded=i == 7, velocity=[13., (-5. if i > 3 else 22.5), 0.],
                     platform=None, launch=None if i else dict(device=3, velocity=velocity))
                for i, dy in enumerate((0., .32, .50, .52, .51, .36, .14, -.1))]
        state = dict(session=4, player=dict(entity=5), device_trace=rows)
        with TemporaryDirectory() as root:
            args = Path(root), state, placed, velocity
            result = flight(*args)
            self.assertAlmostEqual(result["peak_rise_m"], .52)
            self.assertEqual(result["landed_tick"], 19)
            self.assertTrue((Path(root) / "spring-flight.json").is_file())
            for i, change in ((0, dict(launch=None)), (0, dict(launch=dict(device=4, velocity=velocity))),
                              (0, dict(velocity=[0., 0., 0.])), (2, dict(owner=17)), (2, dict(tick=14_000)),
                              (3, dict(platform=2)), (4, dict(feet=[1., 22., 0.])), (7, dict(grounded=False))):
                with self.subTest(change=change), patch.dict(rows[i], change), self.assertRaises(ValidationFailure):
                    flight(*args)
