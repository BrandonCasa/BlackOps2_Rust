"""Check the bot validator against small BRP snapshots, without launching a game."""

import unittest

from combat import test_bot_domination as validate_domination


class DominationSnapshots:
    """Both teams take a flag on a payout tick. Neither scores for it until the next one."""

    hz = 60

    def __init__(self, fault=None):
        self.tick = 3
        self.fault = fault

    def state(self):
        clock = self.tick // 3
        moved = clock >= 20
        players = [dict(id=i, position=[i + 3. * moved, .6, 2.], bot=True, health=100)
                   for i in range(8)]
        stats = {str(i): dict(team=i % 2, deaths=int(moved and self.fault == "teleport"),
                              captures=int(i < 2 and clock >= 100 * (i + 1) and self.fault != "credit"))
                 for i in range(8)}
        owners = [0 if clock >= 100 else None, None, 1 if clock >= 200 else None]
        scores = [int(clock >= 200) + int(clock >= 300), int(clock >= 300)]
        if self.fault == "payout" and clock >= 200:
            scores[0] -= 1
        rules = dict(mode="dom", settings={"score_limit": 2}, round_ticks=clock, scores=scores,
                     phase="Finished" if clock >= 300 else "Playing",
                     winner={"Team": 0} if clock >= 300 else None, players=stats,
                     objectives=[dict(label=label, owner=owner) for label, owner in zip("ABC", owners)])
        return dict(tick=self.tick, players=players, rules=rules)

    def step(self, ticks):
        self.tick += ticks
        return self.state()

    def save(self, label, state):
        pass


class BotTests(unittest.TestCase):
    def test_payout_uses_ownership_before_same_tick_capture(self):
        proof = validate_domination(DominationSnapshots())
        self.assertEqual([row["scores"] for row in proof["payouts"]], [[0, 0], [1, 0], [2, 1]])
        self.assertEqual([row["credited"] for row in proof["captures"]], [["0"], ["1"]])

    def test_rejects_missing_credit_wrong_payout_or_respawn_only_movement(self):
        for fault in ("credit", "payout", "teleport"):
            with self.subTest(fault=fault), self.assertRaises(AssertionError):
                validate_domination(DominationSnapshots(fault))
