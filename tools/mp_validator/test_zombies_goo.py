"""Offline checks for paired survival clients, server receipts and liquid motion."""
from contextlib import redirect_stderr
from importlib.util import find_spec
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from runner import main
import zombies_goo as goo


class CoopGoo(unittest.TestCase):
    def test_requires_two_visible_clients_and_real_die_rise(self):
        for flags in ([], ["--graphical-clients", "--background"], ["--graphical-clients", "--arena"],
                      ["--graphical-clients", "--map", "origins"]):
            for suite in ("zombies_goo", "zombies_bench"):
                with self.subTest(flags=flags, suite=suite), redirect_stderr(StringIO()), \
                        patch("runner.Game") as launch, self.assertRaises(SystemExit) as err:
                    main(["--exe", __file__, "--suite", suite, *flags])
                self.assertEqual(err.exception.code, 2)
                launch.assert_not_called()

    @staticmethod
    def shot(weapon=goo.GUN, target=None, kills=False):
        actor = dict(id=1, weapon=weapon, magazine=8, kills=2)
        old = dict(players=[actor], walkers=[dict(id=15, health=150)],
                   ordnance=dict(shots=2, impacts=2, kills=2, events=[], pools=[], bolts=[]))
        event = dict(owner=1, shot=3, weapon=weapon)
        events = [dict(event, kind="shot", id=8), dict(event, kind="impact", id=9, target=target)]
        if kills:
            events.append(dict(event, kind="kill", id=10, target=target))
        pools = [dict(event, origin=goo.TARGET)] if target is None else []
        new = dict(players=[dict(actor, magazine=7, kills=2 + kills)],
                   walkers=[] if kills else [dict(id=15, health=113)],
                   ordnance=dict(shots=3, impacts=3, kills=2 + kills, events=events, pools=pools, bolts=[]))
        return old, new

    def test_one_round_one_authoritative_impact_one_wet_source(self):
        old, new = self.shot()
        ordnance = new["ordnance"]
        self.assertEqual(goo._proof(old, new, 1, goo.GUN)["origin"], goo.TARGET)
        for item, change in ((new["players"][0], dict(magazine=8)), (ordnance, dict(shots=4)),
                             (ordnance, dict(impacts=4)), (ordnance, dict(bolts=[dict(owner=1)])),
                             (ordnance, dict(pools=ordnance["pools"] * 2)),
                             (ordnance, dict(events=ordnance["events"] * 2)),
                             (ordnance["events"][0], dict(shot=1)), (ordnance["events"][1], dict(owner=0)),
                             (ordnance["pools"][0], dict(shot=2)), (ordnance["pools"][0], dict(origin=[0.]*3))):
            with self.subTest(change=change), patch.dict(item, change), self.assertRaises(AssertionError):
                goo._proof(old, new, 1, goo.GUN)

    def test_require_a_live_pistol_wound_then_an_attributed_goo_kill(self):
        old, wound = self.shot(goo.PISTOL, 15)
        self.assertEqual(goo._proof(old, wound, 1, goo.PISTOL, 15)["health_after"], 113)
        for invalid in (150, 0):
            with patch.dict(wound["walkers"][0], health=invalid), self.assertRaises(AssertionError):
                goo._proof(old, wound, 1, goo.PISTOL, 15)
        old, kill = self.shot(goo.GUN, 15, True)
        self.assertEqual(goo._proof(old, kill, 1, goo.GUN, 15)["health_after"], 0)
        with patch.dict(kill["ordnance"]["events"][-1], target=99), self.assertRaises(AssertionError):
            goo._proof(old, kill, 1, goo.GUN, 15)

    def test_host_has_a_single_bolt_in_transit_before_floor_impact(self):
        old, flight = self.shot()
        launch = dict(flight["ordnance"]["events"][0], point=[0., 1., 0.])
        bolt = dict(owner=1, shot=3, position=[0., .1, -2.])
        data = flight["ordnance"]
        data.update(bolts=[bolt], pools=[], events=[launch], impacts=2)
        self.assertEqual(goo._flight(old, flight, 1), bolt)
        for obj, change in ((data, dict(bolts=[bolt, bolt])), (bolt, dict(owner=0)),
                            (data, dict(impacts=3)), (bolt, dict(position=launch["point"]))):
            with patch.dict(obj, change), self.assertRaises(AssertionError):
                goo._flight(old, flight, 1)

    @staticmethod
    def wet():
        pool = dict(owner=2, shot=1, origin=[0., 0., 0.], radius=1.524)
        step = dict(kind="step", owner=2, shot=1, weapon=goo.GUN, point=[0., 0., 1.5], id=3, tick=68)
        old = dict(tick=60, events=[], pools=[pool], shots=1, impacts=1, kills=0)
        return old, dict(old, tick=79, events=[step])

    def test_crossing_must_report_fresh_contact_with_the_fired_pool(self):
        old, new = self.wet()
        step, = new["events"]
        self.assertEqual(goo._contact(old, dict(ordnance=new)), step)
        for obj, change in ((old, dict(events=[step])), (new, dict(events=[step, step])),
                            (step, dict(kind="slip")), (step, dict(owner=0)), (step, dict(tick=55)),
                            (step, dict(point=[0., 0., 2.]))):
            with patch.dict(obj, change), self.assertRaises(AssertionError):
                goo._contact(old, dict(ordnance=new))

    def test_graphical_playback_counts_only_once_across_repeated_frames(self):
        old, new = self.wet()
        event, = new["events"]
        new["playback"] = dict(shots=1, impacts=1, steps=1, kills=0, last_id=3, trails=0)
        previous = dict(new["playback"], steps=0, last_id=2)
        peer = Mock()
        self.assertIsNone(goo._playback(peer, dict(ordnance=old), event))
        ready = dict(frame=37, ordnance=new)
        repeated = dict(frame=40, ordnance=dict(new, playback=new["playback"].copy()))
        peer.wait.side_effect = [ready, repeated]
        self.assertEqual(goo._playback(peer, ready, event, previous), new["playback"])
        self.assertTrue(peer.wait.call_args.args[0](repeated))
        self.assertFalse(peer.wait.call_args.args[0](ready))
        for delta in (dict(shots=2), dict(kills=1), dict(impacts=0), dict(steps=0), dict(trails=1)):
            peer.wait.side_effect = [ready, repeated]
            with self.subTest(delta=delta), patch.dict(new["playback"], delta), \
                    patch.dict(repeated["ordnance"]["playback"], delta), self.assertRaises(AssertionError):
                goo._playback(peer, ready, event, previous)
        peer.wait.side_effect = [ready, repeated]
        with patch.dict(repeated["ordnance"]["playback"], steps=2), self.assertRaises(AssertionError):
            goo._playback(peer, ready, event, previous)

    def test_the_other_player_needs_one_remote_muzzle_binding_for_each_shot(self):
        shots = [dict(owner=owner, playback={0: dict(remote_sockets=a), 1: dict(remote_sockets=b)})
                 for owner, a, b in ((0, 0, 1), (1, 1, 1), (0, 1, 2))]
        goo._sockets(shots)
        for index, slot in ((0, 1), (1, 0), (2, 1)):
            with patch.dict(shots[index]["playback"][slot], remote_sockets=0), self.assertRaises(AssertionError):
                goo._sockets(shots)

    def test_remote_grip_uses_live_hand_and_muzzle_transforms(self):
        pose = dict(weapon=goo.GUN, grip_error_m=.012, trigger_error_m=.022, socket_angle_deg=.13,
                    muzzle=[0., 1.35, -.7])
        actor = dict(id=0, weapon=goo.GUN, local=False, eye=[0., 1.6, 0.], grip=pose)
        self.assertEqual(goo._grip(actor), pose)
        for row, changes in ((actor, [dict(grip=None), dict(local=True)]),
                             (pose, [dict(weapon=goo.PISTOL), dict(grip_error_m=.018), dict(trigger_error_m=.04),
                                     dict(socket_angle_deg=1.), dict(muzzle=None), dict(muzzle=[0., 1., 8.]),
                                     dict(muzzle=[float("nan"), 1., 1.])])):
            for delta in changes:
                with self.subTest(delta=delta), patch.dict(row, delta), self.assertRaises(AssertionError):
                    goo._grip(actor)
        peer = Mock()
        peer.wait.return_value = dict(frame=20, players=[actor])
        state = dict(frame=17, players=[dict(actor, grip=None)])
        self.assertEqual(goo._remote_pose(peer, state, "cross"), pose)
        self.assertFalse(peer.wait.call_args.args[0](dict(frame=19)))

    @patch("zombies_goo._place")
    @patch("zombies_goo._replicated")
    @patch("zombies_goo._advance")
    @patch("zombies_goo.TARGET", [0.] * 3)
    def test_both_peers_must_observe_the_wet_coast_after_client_release(self, advance, replica, place):
        server, owner, observer = Mock(), Mock(), Mock()
        def frame(z, speed, contact):
            return dict(tick=70 if z == .8 else 79, players=[dict(id=2, state="Standing", grounded=True, goo_contact=contact,
                                              position=[0., .9, z], velocity=[0., 0., -speed])])
        server.step.return_value = frame(-2., 0., False)
        entry, coast = frame(.8, 7., True), frame(-.2, 7., True)
        old, coast["ordnance"] = self.wet()
        server.state.return_value = dict(ordnance=old)
        owner.state.return_value = dict(tick=85)
        owner.wait.return_value = observer.wait.return_value = coast
        advance.side_effect = [entry, coast]
        replica.return_value = dict(goo_contact=True)
        result = goo._cross(server, {2: owner, 4: observer}, 2, [0.]*3, wet=True)
        self.assertEqual(result["coast"], 7.)
        self.assertEqual([c.args[-1] for c in replica.call_args_list], [True, False])
        observer.screenshot.assert_called_once_with("crossing_2")
        owner.screenshot.assert_not_called()
        self.assertTrue(owner.control.call_args_list[0].kwargs["sprint"])
        self.assertNotIn("movement", owner.control.call_args.kwargs)
        server.control.assert_not_called()
        for bad in (frame(-.2, 3., True), frame(-.2, 7., False), frame(.65, 7., True)):
            advance.side_effect = [entry, bad]
            with self.assertRaises(AssertionError):
                goo._cross(server, {2: owner, 4: observer}, 2, [0.]*3, wet=True)

    @unittest.skipUnless(find_spec("PIL"), "Pillow is required for floor measurements")
    def test_require_visible_wet_floor_beyond_the_render_counter(self):
        from PIL import Image

        with TemporaryDirectory() as folder:
            clean, wet = Path(folder) / "clean.png", Path(folder) / "wet.png"
            Image.new("RGB", (160, 90), (64, 64, 64)).save(clean)
            Image.new("RGB", (160, 90), (131, 62, 211)).save(wet)
            actor = dict(id=0, eye=[0., 1.6, 0.], yaw=.3, pitch=-.4, grounded=True, weapon=goo.GUN, ads=0)
            self.assertEqual(goo._coverage((actor, clean), (actor, wet)), 1.)
            for change in (dict(id=1), dict(eye=[0., 1., 0.]), dict(ads=1), dict(pitch=-.3), dict(yaw=.6)):
                with self.subTest(change=change), self.assertRaises(AssertionError):
                    goo._coverage((actor, clean), (dict(actor, **change), wet))
            with self.assertRaises(AssertionError):
                goo._purple(wet, wet)
