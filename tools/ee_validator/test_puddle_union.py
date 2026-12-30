"""Offline regressions for the connected Sliquifier floor check."""

import unittest
from importlib.util import find_spec
from unittest.mock import Mock, patch

import run
from client import ValidationFailure
from puddle_union import GUN, STRIDE, _cross, _images, _layout, _rendered, _shot


class PuddleUnionTests(unittest.TestCase):
    def test_requires_a_visible_fresh_die_rise_match(self):
        for options in (["--map", "tranzit"], ["--map", "origins"], ["--map", "dierise", "--background"],
                        ["--map", "dierise", "--profile", "previous.json"]):
            for route in ("puddle-union", "puddle-overlap", "puddle-growth"):
                with self.subTest(route=route, options=options), \
                        patch("sys.argv", ["run.py", "--until", route, *options]), patch("sys.stderr"), \
                        patch("run.Path.mkdir") as create, self.assertRaises(SystemExit) as err:
                    run.main()
                self.assertEqual(err.exception.code, 2)
                create.assert_not_called()

    @patch("puddle_union._lane", return_value=([0., 1., 0.], [12., 2.6, 0.]))
    def test_rejects_a_rail_displacing_the_stance_or_occluding_adjacent_rays(self, _lane):
        route = Mock()

        def probe(method, poses, **kwargs):
            if "view" in poses[0]:
                self.assertEqual(len(poses), 15)
                self.assertNotEqual(poses[0]["feet"][2], 1.5)
                return dict(results=[dict(view_clear=i != 1 or p["feet"][2] > 0.) for i, p in enumerate(poses)])
            positions = [[3.52, 1., p["feet"][2]] for p in poses]
            positions[0][0] += .45
            return dict(results=[dict(landed=10, clear=True, playable=True, feet=p) for p in positions])

        route.client.rpc.side_effect = probe
        self.assertEqual(_layout(route, {}, True)["side"], [3.52, 1., 1.75])

    @patch("puddle_union._lane", return_value=([0., 1., 0.], [12., 2.6, 0.]))
    def test_far_floor_is_selected_by_settled_distance_and_clear_sightline(self, _lane):
        route = Mock()

        def probe(method, poses, **kwargs):
            if "view" in poses[0]:
                return dict(results=[dict(view_clear=p["view"][0] != -4.) for p in poses])
            positions = [[3.52, 1., p["feet"][2]] for p in poses[:4]] + [[2., 1., 0.], [-4., 1., 0.], [0., 1., 4.5]]
            return dict(results=[dict(landed=10, clear=True, playable=True, feet=p) for p in positions])

        route.client.rpc.side_effect = probe
        layout = _layout(route, {}, False)
        self.assertEqual(layout["targets"][2], [0., 1., 4.5])
        self.assertEqual(len(_layout(route, {}, True)["targets"]), 2)

    def test_shot_requires_a_new_live_pool_on_the_aimed_floor_without_delay(self):
        route = Mock()
        route.wait.return_value = dict(firing=dict(weapon=GUN, shots=2, magazine=8), sliquifier=dict(pools=[]))
        route.client.input.return_value = dict(after=dict(tick=60))
        aim = [2., 1., 0.]
        pool = dict(origin=aim, radius=1.524, normal=[0., 1., 0.], age=1., remaining=23.)
        state = dict(control=dict(tick=120), firing=dict(shots=3, magazine=7),
                     sliquifier=dict(pools=[aim], wet=[pool], kills=0))
        route.state.return_value = state
        self.assertEqual(_shot(route, aim, 1)["delay_seconds"], 0.)
        for item, change in ((state["firing"], dict(magazine=8)), (state["firing"], dict(shots=4)),
                             (state["sliquifier"], dict(wet=[])), (pool, dict(radius=.3)),
                             (pool, dict(origin=[2., 2., 0.])), (pool, dict(normal=[0., .5, 0.])),
                             (pool, dict(age=.75, remaining=23.25)), (pool, dict(remaining=35.5))):
            with self.subTest(change=change), patch.dict(item, change), self.assertRaises(ValidationFailure):
                _shot(route, aim, 1)

    def test_one_surface_draw_for_every_wet_frame_including_the_far_pool(self):
        names = ("clean", "one", "pair", "later", "far_clean", "far", "floor")
        frames = {name: dict(tick=i * 30, gel=dict(pools=n, draws_per_frame=int(n > 0), completed_frames=i))
                  for i, (name, n) in enumerate(zip(names, (0, 1, 2, 2, 2, 3, 3)))}
        _rendered(frames)
        for k, change in (("pair", dict(draws_per_frame=2)), ("clean", dict(draws_per_frame=1)),
                          ("later", dict(completed_frames=2)), ("far", dict(pools=2))):
            with self.subTest(change=change), patch.dict(frames[k]["gel"], change), self.assertRaises(ValidationFailure):
                _rendered(frames)
        with patch.dict(frames["later"], tick=62), self.assertRaises(ValidationFailure):
            _rendered(frames)

    def test_requires_continuous_running_through_the_bridge_outside_both_discs(self):
        start = [0., 1., 0.]
        pools = [[1.9, 1., 0.], [5.1, 1., 0.], [0., 1., 4.]]
        receipts = []
        for i in range(60):
            player = dict(grounded=True, health=100, prone=False, crouched=False, sprinting=True,
                          feet=[.1 * i, 1., 0.], velocity=[6., 0., 0.], goo_contact=i > 4)
            receipts.append(dict(phase="executed", request=dict(action=dict(STRIDE)),
                                 after=dict(tick=100 + i, player=player, weapon=GUN)))
        _, result = _cross(receipts, start, pools)
        self.assertEqual(result["bridge_ticks"], [136])
        overlapping = [[2.45, 1., 0.], [4.55, 1., 0.]]
        _, result = _cross(receipts, start, overlapping, True)
        self.assertGreater(len(result["overlap_ticks"]), 6)
        with self.assertRaises(ValidationFailure):
            _cross(receipts, start, pools, True)
        at = receipts[36]["after"]
        for row, change in ((at["player"], dict(goo_contact=False)), (at["player"], dict(grounded=False)),
                            (at["player"], dict(velocity=[0., 0., 0.])), (at["player"], dict(prone=True)),
                            (at["player"], dict(feet=[3.75, 1., 0.])), (at, dict(tick=137)),
                            (receipts[12]["request"]["action"], dict(held=[]))):
            with self.subTest(change=change), patch.dict(row, change), self.assertRaises(ValidationFailure):
                _cross(receipts, start, pools)
        for bad in ([pools[0], [4.9, 1., 0.], pools[2]], [*pools[:2], [5., 1., 2.]]):
            with self.assertRaises(ValidationFailure):
                _cross(receipts, start, bad)

    @unittest.skipUnless(find_spec("PIL"), "Pillow is required for image measurements")
    def test_rejects_an_unjoined_floor_dark_seam_overdraw_and_static_liquid(self):
        from PIL import Image

        dry, wet = (80, 80, 80), (130, 42, 176)
        clean = Image.new("RGB", (800, 60), dry)
        one = clean.copy()
        one.paste(wet, (0, 0, 380, 60))
        pair = Image.new("RGB", clean.size, wet)
        later = Image.new("RGB", clean.size, (140, 51, 190))
        frames = dict(clean=clean, one=one, pair=pair, later=later)
        with patch("rendering.region", side_effect=lambda frame, _: frame):
            self.assertEqual(_images(frames)["moving_fraction"], 1.)
            for color in (dry, (41, 3, 49), (255, 170, 255)):
                stripe = pair.copy()
                stripe.paste(color, (390, 0, 410, 60))
                with self.subTest(color=color), patch.dict(frames, pair=stripe), self.assertRaises(ValidationFailure):
                    _images(frames)
            for bad in (dict(one=pair), dict(later=pair), dict(pair=one)):
                with patch.dict(frames, bad), self.assertRaises(ValidationFailure):
                    _images(frames)

    @unittest.skipUnless(find_spec("PIL"), "Pillow is required for image measurements")
    def test_the_combined_interior_has_no_second_edge_or_opacity_layer(self):
        from PIL import Image

        clean = Image.new("RGB", (800, 60), (70, 70, 70))
        one = clean.copy()
        wet = (160, 55, 190)
        one.paste(wet, (0, 0, 600, 60))
        pair = Image.new("RGB", clean.size, wet)
        frames = dict(clean=clean, one=one, pair=pair, later=Image.new("RGB", clean.size, (150, 49, 180)))
        with patch("rendering.region", side_effect=lambda frame, _: frame):
            result = _images(frames, True)
            self.assertEqual(result["joined"][0]["overlap_ratio"], 1.)
            for color, bounds, error in (((220, 170, 255), (190, 0, 210, 60), "internal rim"),
                                         ((105, 34, 124), (290, 0, 510, 60), "brightness")):
                bad = pair.copy()
                bad.paste(color, bounds)
                with patch.dict(frames, pair=bad), self.assertRaisesRegex(ValidationFailure, error):
                    _images(frames, True)
