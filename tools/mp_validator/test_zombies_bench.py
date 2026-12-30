"""Offline regression checks for the two-client Sliquifier bench route."""
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, skipUnless
from unittest.mock import Mock, patch

import zombies_bench as bench


def frame(*, tick=500, holding=0, installed=0, owner=None):
    parts = []
    for i in range(4):
        carried = i - installed if holding and installed <= i < installed + 2 else None
        parts.append(dict(model=f"part_{i}", taken=carried is not None or i < installed,
                          installed=i < installed, carried_by=carried))
    data = dict(parts=parts, bench=[1., 1., 1.], claimed=owner,
                progress=[holding / 60, holding / 60, 0., 0.], built=installed == 4)
    players = [dict(id=i, health=100, state="Standing", weapon=bench.GUN if owner == i else bench.PISTOL)
               for i in (0, 1)]
    return dict(players=players, ordnance=dict(tick=tick, shots=0, workbench=data))


class Assembly(TestCase):
    @skipUnless(find_spec("PIL"), "Pillow is required for bench measurements")
    def test_claim_needs_a_visible_change_on_the_bench_beyond_the_hud(self):
        from PIL import Image

        with TemporaryDirectory() as folder:
            before, after = Path(folder) / "before.png", Path(folder) / "after.png"
            base = Image.new("RGB", (200, 100), (50, 50, 50))
            base.save(before)
            for box in ((0, 50, 200, 100), (0, 0, 200, 100), (0, 0, 35, 40)):
                unrelated = base.copy()
                unrelated.paste("white", box)
                unrelated.save(after)
                with self.subTest(box=box), self.assertRaises(AssertionError):
                    bench._claim_change(before, after)
            base.paste("white", (88, 15, 112, 35))
            base.save(after)
            self.assertGreater(bench._claim_change(before, after)["bench"], .25)

    def test_each_piece_carried_and_installed_only_once(self):
        pending = frame(holding=177, installed=2)
        state = bench._check(pending, {0, 1}, {2: 0, 3: 1})
        bench._progress(pending, {0, 1}, 177)
        for part, delta in ((state["parts"][1], dict(installed=False)),
                            (state["parts"][2], dict(carried_by=1)),
                            (state["parts"][3], dict(taken=False)),
                            (state["parts"][3], dict(model="part_2")),
                            (state, dict(built=True)), (pending["ordnance"], dict(shots=1))):
            with self.subTest(delta=delta), patch.dict(part, delta), self.assertRaises(AssertionError):
                bench._check(pending, {0, 1}, {2: 0, 3: 1})

    def test_release_clears_both_holds_and_the_third_slot_stays_empty(self):
        for times in ([0., .15, 0., 0.], [.15, 0., 0., 0.], [0., 0., .1, 0.]):
            state = frame()
            bench._bench(state)["progress"] = times
            with self.subTest(times=times), self.assertRaises(AssertionError):
                bench._progress(state, {0, 1}, 0)

    def test_no_grant_before_claim_and_no_duplicate_after(self):
        built, claimed = frame(installed=4), frame(installed=4, owner=0)
        bench._check(built, set(range(4)), {})
        bench._check(claimed, set(range(4)), {}, 0)
        for state, slot, owner in ((built, 0, None), (claimed, 1, 0)):
            with patch.dict(state["players"][slot], weapon=bench.GUN), self.assertRaises(AssertionError):
                bench._check(state, set(range(4)), {}, owner)

    def test_both_peers_must_report_exact_hold_at_their_snapshot_tick(self):
        peers = {0: Mock(), 1: Mock()}
        observed = frame(holding=34, tick=498)
        peers[0].wait.return_value = frame(holding=36)
        peers[1].wait.return_value = observed
        def check():
            bench._snapshot(Mock(), peers, "partial", frame(holding=36), set(), {0: 0, 1: 1})
        check()
        for record, delta in ((observed["ordnance"], dict(tick=497)),
                              (observed["ordnance"], dict(tick=499)),
                              (bench._bench(observed), dict(progress=[.6, .6, 0., 0.]))):
            with patch.dict(record, delta), self.assertRaises(AssertionError):
                check()

    def test_controls_are_refreshed_on_both_clients_during_long_build(self):
        server, peers = Mock(), {0: Mock(), 1: Mock()}
        for peer in peers.values():
            peer.state.return_value = dict(tick=90)
        bench._hold(server, peers, 177)
        self.assertEqual([c.args[0] for c in server.step.call_args_list], [12] * 14 + [9])
        self.assertEqual([peer.wait.call_count for peer in peers.values()], [15, 15])
        for peer in peers.values():
            first = peer.wait.call_args_list[0].args[0]
            self.assertFalse(first(dict(tick=94)))
            self.assertTrue(first(dict(tick=96)))
        server.control.assert_not_called()
