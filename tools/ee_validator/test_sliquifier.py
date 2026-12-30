"""Offline checks of the Sliquifier route's BRP evidence requirements."""

import unittest
from importlib.util import find_spec
from unittest.mock import Mock, patch

import run
from client import ValidationFailure
from map_run import MapRun
from sliquifier import (_motion, _stride, check_chain, check_slide, compare_player_slides,
                        fire_at_pair, floor_pixels, lobby_lane, nearby_pair)


class SliquifierTests(unittest.TestCase):
    @staticmethod
    def stride(wet):
        rows = []
        tick = 10
        for i, action in enumerate(_stride()):
            tick += action["ticks"]
            sprint = i <= 12
            goo = wet and 8 <= i <= 33
            if sprint or goo:
                travel, speed = .48 + .12 * i, 7.2
            else:
                brake = 33 if wet else 12
                speed = max(0., 7.2 - .5 * (i - brake))
                travel = rows[-1]["after"]["player"]["feet"][0] + speed / 60.
            side = (.35 if wet else 3.7) if 20 < i <= 28 else 0.
            p = dict(goo_contact=goo, health=100, grounded=True, feet=[travel, 1., 0.],
                     velocity=[speed, 0., side], sprinting=sprint)
            rows.append(dict(phase="executed", request=dict(action=action),
                             after=dict(tick=tick, player=p, weapon="weapon.slipgun_zm")))
        return rows

    def test_player_slide_requires_exact_grounded_input_ticks(self):
        rows = self.stride(True)
        self.assertLessEqual(len(rows), 64)
        self.assertEqual(len(_motion(rows, [0., 1., 0.], (1., 0.))), len(rows))
        row = rows[24]
        for obj, change in ((row, dict(phase="accepted")), (row["after"], dict(tick=101)),
                            (row["request"]["action"], dict(held=[])),
                            (row["after"], dict(weapon="weapon.m1911_zm")),
                            (row["after"]["player"], dict(goo_contact=None)),
                            (row["after"]["player"], dict(grounded=False))):
            with self.subTest(change=change), patch.dict(obj, change), self.assertRaises(ValidationFailure):
                _motion(rows, [0., 1., 0.], (1., 0.))

    def test_player_must_coast_resist_turn_and_stop_beyond_the_pool(self):
        dry, wet = [_motion(self.stride(on), [0., 1., 0.], (1., 0.)) for on in (False, True)]
        pool = [2.8, 1., 0.]
        result = compare_player_slides(dry, wet, pool)
        self.assertGreater(result["extra_glide_m"], 1.5)
        for row, change in ((dry[10], dict(goo=True)), (wet[20], dict(goo=False)),
                            (wet[7], dict(sprint=False)), (wet[12], dict(forward=4.)),
                            (wet[20], dict(forward=5.)), (dry[20], dict(forward=7.2)),
                            (wet[28], dict(right=3.7)), (wet[28], dict(right=0.)),
                            (dry[28], dict(right=.3)), (wet[-1], dict(velocity=[1., 0., 0.])),
                            (wet[-1], dict(travel=dry[-1]["travel"]))):
            with self.subTest(change=change), patch.dict(row, change), self.assertRaises(ValidationFailure):
                compare_player_slides(dry, wet, pool)
        with self.assertRaisesRegex(ValidationFailure, "floor shot"):
            compare_player_slides(dry, wet, [2.8, 1., 2.])

    def test_stage_and_aim_on_the_probed_lobby_floor(self):
        route = Mock()
        route.state.return_value = dict(player=dict(feet=[38.684, 86.287, -32.385]))
        home = dict(landed=0, clear=True, playable=True, feet=[33.05, 86.29, -36.09],
                    staging_feet=[33.05, 86.33, -36.09])
        target = dict(home, feet=[32.87, 86.29, -38.56])
        route.client.rpc.return_value = dict(results=[home, target])
        self.assertEqual(lobby_lane(route), (home["staging_feet"], target["feet"]))
        method, points = route.client.rpc.call_args.args
        self.assertEqual(method, "origins/validator/jump_probes")
        for point, probe in zip(points, (home, target), strict=True):
            self.assertEqual(point["feet"][::2], probe["feet"][::2])
            self.assertEqual(point["aim"], point["feet"])
            self.assertEqual(point["velocity"], [0, 0, 0])
        for probe in (home, target):
            for change in (dict(landed=None), dict(clear=False), dict(playable=False),
                           dict(feet=[33., 82., -36.])):
                with patch.dict(probe, change), self.assertRaises(ValidationFailure):
                    lobby_lane(route)

    def test_only_accept_visible_die_rise_matches(self):
        for args in (["--map", "buried"], ["--map", "origins"], ["--map", "dierise", "--background"]):
            with patch("sys.argv", ["run.py", "--until", "sliquifier", *args]), patch("sys.stderr"), \
                    patch("run.Path.mkdir") as create, self.assertRaises(SystemExit) as error:
                run.main()
            self.assertEqual(error.exception.code, 2)
            create.assert_not_called()

    @unittest.skipUnless(find_spec("PIL"), "Pillow is required for image measurements")
    def test_floor_requires_new_purple_pixels(self):
        from PIL import Image

        clean = Image.new("RGB", (100, 100), (70, 70, 70))
        wet = Image.new("RGB", (100, 100), (136, 68, 210))
        with patch("rendering.region", side_effect=lambda frame, _: frame):
            self.assertEqual(floor_pixels(clean, wet)["changed"], 10000)
            for before, after in ((wet, wet), (clean, Image.new("RGB", clean.size, (180, 70, 70)))):
                with self.assertRaises(ValidationFailure):
                    floor_pixels(before, after)

    @staticmethod
    def actor(slot, z, phase=None):
        return dict(entity=slot, position=[0., .85, z], velocity=[0., 0., .8], route=dict(slip=phase),
                    visible=True, life="ActorAlive", health=150, emerged=True)

    def test_only_select_a_close_pair_of_live_emerged_enemies(self):
        first = self.actor(1, -1.)
        second = self.actor(2, -2.)
        self.assertIs(nearby_pair([0.] * 3, [second, first]), first)
        for change in (dict(visible=False), dict(life="Dead"), dict(emerged=False), dict(position=[0., .85, -4.])):
            with patch.dict(second, change):
                self.assertIsNone(nearby_pair([0.] * 3, [first, second]))

    @patch("sliquifier.chain_position")
    def test_reacquire_a_pair_after_capture_and_send_one_ordinary_trigger_tick(self, stage):
        route = Mock()
        player = dict(feet=[0., 0., 0.], eye=[0., 1.5, 0.], grounded=True, yaw=0.)
        state = dict(player=player, firing=dict(ready=True, aim_seconds=.245))
        close = dict(state, enemies=[self.actor(11, -.8), self.actor(12, -1.)])
        current = dict(state, enemies=[self.actor(8, -3.), self.actor(9, -3.4)])
        route.wait.return_value = close
        route.state.side_effect = [close, current]
        self.assertEqual(fire_at_pair(route, lambda s: s["enemies"]), current)
        self.assertEqual(stage.call_count, 2)
        commands, = route.client.send.call_args.args
        self.assertEqual([c["ticks"] for c in commands if "fire" in c["held"]], [1])
        self.assertEqual({c["aim_entity"] for c in commands}, {8})

    def test_same_walker_must_move_into_goo_skid_and_recover_alive(self):
        walker = self.actor(1, -2.4)
        contact = self.actor(1, -1.5, "slide")
        recovery = self.actor(1, -1.1, "recover")
        end = self.actor(1, -1.1)

        def check():
            frames = iter(dict(enemies=[e], control=dict(tick=t))
                          for e, t in ((walker, 10), (contact, 85), (recovery, 282), (end, 329)))

            def wait(predicate, seconds):
                for frame in frames:
                    if predicate(frame):
                        return frame
                raise ValidationFailure("No matching frame")

            route = Mock(check=MapRun.check, wait=wait)
            return check_slide(route, lambda s: s["enemies"], [0.] * 3, next(frames))

        self.assertAlmostEqual(check()["skid_m"], .4)
        for actor, change in ((walker, dict(velocity=[0.] * 3)), (contact, dict(entity=2)),
                              (recovery, dict(position=contact["position"])), (end, dict(health=140))):
            with self.subTest(change=change), patch.dict(actor, change), self.assertRaises(ValidationFailure):
                check()

    def test_firing_player_owns_each_distinct_delayed_kill_from_one_bolt(self):
        before = dict(player=dict(entity=17), firing=dict(shots=1, magazine=9), evidence=dict(sequence=8))
        direct = dict(kind="kill", sequence=10, tick=300,
                      data=dict(attacker=17, source="weapon.slipgun_zm", target=2))
        delayed = dict(kind="kill", sequence=12, tick=362,
                       data=dict(attacker=17, source="weapon.slip_goo_zm", target=3))
        after = dict(firing=dict(shots=2, magazine=8),
                     evidence=dict(events=[dict(direct, sequence=8), direct, delayed]),
                     sliquifier=dict(kills=2, chained=1, best_shot=2))
        self.assertEqual(check_chain(before, after), [direct, delayed])
        for part, change in ((delayed["data"], dict(attacker=9)), (delayed["data"], dict(target=2)),
                             (delayed["data"], dict(source="weapon.slipgun_zm")), (delayed, dict(tick=301)),
                             (after["firing"], dict(shots=3)), (after["sliquifier"], dict(best_shot=1))):
            with self.subTest(change=change), patch.dict(part, change), self.assertRaises(ValidationFailure):
                check_chain(before, after)
