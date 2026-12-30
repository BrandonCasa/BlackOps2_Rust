"""Exercise dive thresholds and deceleration without launching a game."""

import unittest
from unittest.mock import Mock, patch

from dive import _entry_cases, _slide


class DiveBoundaries(unittest.TestCase):
    def test_slide_loses_speed_then_stops_for_the_entire_recovery(self):
        rows = [dict(velocity=[0., 0., 6. - i / 4 if i < 18 else 0.],
                     diving=i < 18, sliding=i < 18, recovery=(24 - i) / 60 if 18 <= i < 24 else 0.)
                for i in range(30)]
        self.assertEqual(_slide(rows)["recovery_ticks"], 6)
        for tick, change in ((4, dict(sliding=False)), (10, dict(velocity=[0., 0., 5.])),
                             (18, dict(velocity=[.3, 0., 0.])), (23, dict(recovery=0.)),
                             (24, dict(recovery=.01))):
            with self.subTest(tick=tick), patch.dict(rows[tick], change), self.assertRaises(AssertionError):
                _slide(rows)

    def test_exact_sprint_gate_and_interrupted_inputs_require_a_real_stance_change(self):
        game = Mock()
        tick = 0

        def step(ticks=1):
            nonlocal tick
            tick += ticks
            control = game.control.call_args.kwargs
            held = control.get("sprint") and not control.get("prone")
            last = game.control.call_args_list[-2].kwargs if game.control.call_count > 1 else {}
            launch = control.get("prone", False) and game.place.call_count == 5
            player = dict(id=7, position=[8., 0., 4. if held else 5.5], height=1.8,
                          velocity=[0., 4. if launch else 0., 0.], diving=launch,
                          grounded=not launch, sprinting=bool(held), prone=last.get("prone", False))
            return dict(tick=tick, players=[player])

        game.step.side_effect = step
        cases = _entry_cases(game, 7)
        self.assertEqual([c["sprint"]["tick"] - c["start"]["tick"] for c in cases.values()],
                         [15, 16, 16, 16, 16])
        commands = [c.kwargs for c in game.control.call_args_list if c.kwargs.get("prone")]
        self.assertEqual(commands[0], commands[-1])
        self.assertTrue(commands[1]["ads"])
        self.assertFalse(commands[2]["sprint"])
        self.assertEqual(commands[3]["movement"], [0., -1.])
        self.assertEqual([name for name, case in cases.items() if case["pressed"]["diving"]], ["ready"])
