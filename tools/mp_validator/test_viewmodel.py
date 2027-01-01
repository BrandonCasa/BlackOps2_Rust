"""Regression checks for paired first-person BRP captures and local animation evidence."""

import json
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, call, patch

from PIL import Image, ImageDraw

import camo
import viewmodel as vm


class PixelTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def save(self, name, image):
        path = self.root / f"{name}.png"
        image.save(path)
        return path

    def test_pistol_comparison_returns_to_the_same_authored_idle_phase(self):
        clip = "viewmodel_fn57_dw_right_idle"
        path = self.root / "multiplayer/arsenal/manifest.json"
        path.parent.mkdir(parents=True)
        path.write_text(json.dumps({"clips": {clip: {"seconds": 10.}}}), encoding="utf-8")
        game = Mock(asset_root=self.root, hz=60)
        wait, period = vm._pistol_wait(game, {"tick": 6450}, {"tick": 6828})
        self.assertEqual(wait, 222)
        self.assertEqual(6828 + wait - 6450, period * game.hz)
        self.assertEqual(vm._pistol_wait(game, {"tick": 0}, {"tick": 540}), (60, 10.))
        path.write_text(json.dumps({"clips": {clip: {"seconds": 8.}}}), encoding="utf-8")
        self.assertEqual(vm._pistol_wait(game, {"tick": 0}, {"tick": 378}), (102, 8.))
        actor = {"local": True, "hands": [{"clip": clip, "seek": .86, "weight": 1.}]}
        state = {"arsenal": {"actors": [actor]}}
        self.assertEqual(vm._pistol_idle(state), .86)
        actor["hands"][0]["weight"] = .2
        with self.assertRaisesRegex(AssertionError, "dual pistol idle"):
            vm._pistol_idle(state)

    def test_muzzle_requires_a_transient_core_and_directional_warm_jets(self):
        state = {"players": [{"id": 0, "local": True, "camera_position": [0, 0, 0],
                              "yaw": 0., "pitch": 0., "ads": 0.}],
                 "tracers": {"recent": [{"owner": 0, "socket": True, "start": [.1, 0., -1.]}]}}
        frame = Image.new("RGB", (800, 450), "#444444")
        idle = self.save("idle", frame)
        with self.assertRaisesRegex(AssertionError, "core"):
            vm._muzzle(state, idle, idle, idle)
        draw = ImageDraw.Draw(frame)
        draw.ellipse((429, 214, 451, 236), fill="#ffeebb")
        with self.assertRaisesRegex(AssertionError, "jets"):
            vm._muzzle(state, idle, self.save("dot", frame), idle)
        draw.polygon([(439, 222), (415, 211), (436, 227)], fill="#ec9b47")
        firing = self.save("flash", frame)
        self.assertEqual(vm._muzzle(state, idle, firing, idle)["socket_px"], [440, 225])
        with self.assertRaisesRegex(AssertionError, "core"):
            vm._muzzle(state, idle, firing, firing)

    def test_replacement_color_must_match_and_diamond_must_change_trim(self):
        paths = {name: self.save(name, Image.new("RGB", (320, 180), color)) for name, color in
                 (("none", "#555555"), ("gold", "#ccaa55"), ("tiger_blue", "#5588dd"))}
        for name in ("tiger_blue", "gold"):
            self.assertGreater(vm._finish(paths, name)["color_gain"], .9)
        with self.assertRaisesRegex(AssertionError, "color"):
            vm._finish(dict(paths, gold=paths["tiger_blue"]), "gold")
        with self.assertRaisesRegex(AssertionError, "trim"):
            vm._finish(dict(paths, diamond=paths["gold"]), "diamond")

    def test_near_wall_requires_surviving_front_and_rear_silhouette(self):
        def pair(name, shade, clip=False):
            scene = Image.new("RGB", (320, 180), shade)
            hidden = self.save(name + "-hidden", scene)
            scene.paste("white", (190, 115, 230, 155))
            if not clip:
                scene.paste("white", (170, 90, 182, 108))
            return self.save(name, scene), hidden

        street = pair("street", "#113344")
        self.assertEqual(vm._wall(street, pair("wall", "#778899"))["front_sight"]["retained"], 1)
        with self.assertRaisesRegex(AssertionError, "front_sight"):
            vm._wall(street, pair("clipped", "#778899", clip=True))
        with self.assertRaisesRegex(AssertionError, "background"):
            vm._wall(street, street)

    def test_flying_blade_must_change_independently_of_nearby_background(self):
        scene = Image.new("RGB", (800, 450), "white")
        loaded = self.save("loaded", scene)
        scene.paste("black", (399, 196, 401, 209))
        fired = self.save("fired", scene)
        self.assertGreater(vm._projectile(loaded, fired)["projectile_changed"], .2)
        for shot in (loaded, self.save("moved", Image.new("RGB", scene.size, "black"))):
            with self.assertRaisesRegex(AssertionError, "flight"):
                vm._projectile(loaded, shot)

    def test_left_and_right_pistols_must_both_receive_the_finish(self):
        scene = Image.new("RGB", (320, 180), "#777777")
        hidden = self.save("no-rig", scene)

        def pair(name, left, right):
            image = scene.copy()
            image.paste(left, (85, 110, 117, 160))
            image.paste(right, (203, 110, 235, 160))
            return self.save(name, image), hidden

        bare = pair("bare", "black", "black")
        painted = pair("painted", "gold", "gold")
        self.assertGreater(vm._pistols(bare, painted)["left"], .1)
        for left in ("black", "#777777"):
            with self.assertRaisesRegex(AssertionError, "left pistol"):
                vm._pistols(bare, pair("missing", left, "gold"))

    def test_scope_overlay_requires_a_clear_aperture_and_contrasting_crosshair(self):
        frame = Image.new("L", (800, 450), 72)
        frame.paste(130, (410, 140, 505, 300))
        hip = self.save("hip", frame)
        frame.paste(0, (0, 0, 212, 450))
        frame.paste(0, (588, 0, 800, 450))
        with self.assertRaisesRegex(AssertionError, "crosshair"):
            vm._sniper(hip, self.save("no-mark", frame), hip)
        frame.paste(0, (300, 223, 500, 227))
        scope = self.save("scope", frame)
        self.assertGreater(min(vm._sniper(hip, scope, hip)["crosshair_contrast"]), 50)
        with self.assertRaisesRegex(AssertionError, "edge"):
            vm._sniper(hip, scope, scope)

    def test_holographic_sight_requires_a_distinct_dot_and_ring(self):
        image = Image.new("RGB", (800, 450), "#404040")
        scene = self.save("scene", image)
        draw = ImageDraw.Draw(image)
        draw.ellipse((386, 211, 414, 239), outline="red", width=2)
        with self.assertRaisesRegex(AssertionError, "dot or ring"):
            vm._holo_mark(self.save("no-dot", image), scene)
        draw.ellipse((398, 223, 402, 227), fill="red")
        self.assertGreater(vm._holo_mark(self.save("ring", image), scene), .002)
        draw.ellipse((386, 211, 414, 239), fill="red")
        with self.assertRaisesRegex(AssertionError, "dot or ring"):
            vm._holo_mark(self.save("solid", image), scene)

    def test_aiming_mark_and_housing_cannot_substitute_for_scene_detail(self):
        def fixture(name, lens=False, obstruction=None):
            frame = Image.new("RGB", (320, 180))
            for y in range(0, 180, 4):
                value = 180 if y % 8 else 80
                if lens and name != "empty":
                    value //= 2
                frame.paste((value, value, value), (0, y, 320, y + 4))
                if obstruction:
                    value = 255 - value if obstruction == "inverted" else 30
                    frame.paste((value, value, value), (169, y, 182, y + 4))
            if lens:
                frame.paste("black", (140, 124, 180, 146))
                frame.paste("red", (150, 80, 170, 100) if name == "oversized" else (159, 89, 162, 92))
            return self.save(name, frame)

        scene = fixture("scene")
        self.assertEqual(vm._lens(fixture("clear", True), scene)["right"]["matched"], 1)
        opening = fixture("empty", True)
        with self.assertRaisesRegex(AssertionError, "glass response"):
            vm._lens(opening, scene)
        with self.assertRaisesRegex(AssertionError, "lens materials"):
            vm._lens(opening, scene, lenses=0, expected=1)
        self.assertEqual(vm._lens(opening, scene, lenses=0)["right"]["edge_gain"], 1.)
        for obstruction in ("flat", "inverted"):
            with self.subTest(obstruction=obstruction), self.assertRaisesRegex(AssertionError, "scene edges"):
                vm._lens(fixture(obstruction, True, obstruction), scene)
        with self.assertRaisesRegex(AssertionError, "housing"):
            vm._lens(scene, scene)
        with self.assertRaisesRegex(AssertionError, "oversized"):
            vm._lens(fixture("oversized", True), scene)


def frame(tick=1, visible=5, fired=False):
    player = dict(local=True, position=[0., 0., 0.], camera_position=[0., .7, 0.],
                  pitch=0., yaw=0., ads=0., magazine=30 if tick == 1 else 29,
                  sequence=3 if tick == 1 else 4, signal="Fire" if fired else "Idle")
    parts = [dict(tag=tag, local=[.003 if fired else 0., 0., 0.], visible=True, world=[tick, 0., 0.])
             for tag in ("j_bolt", "j_barrel")]
    rig = dict(local=True, gun="an94", visible=visible, parts=parts)
    return dict(tick=tick, frame=20, paused=True, players=[player], arsenal={"actors": [rig]})


class EvidenceTests(unittest.TestCase):
    def test_ballistic_reload_starts_at_zero_and_raises_into_view(self):
        def snapshot(tick, distance, visible, loaded=False):
            s = frame(tick, visible=12 if visible else 9, fired=tick == 2)
            player = vm._player(s)
            player.update(magazine=int(loaded), reserve=3 if tick < 100 else 2, action="Ready")
            if 32 <= tick <= 54:
                player["action"] = {"Reloading": {"empty": True, "remaining": 1.1,
                                                   "transferred": False}}
            rig = vm.local_rig(s)
            rig["hands"] = [{"action": "reloadAnim", "seek": 0., "weight": 1.}]
            rig["parts"] = [dict(tag=tag, visible=visible, meshes=3, world=[0., .7, distance])
                            for tag in ("blade", "tag_clip")]
            vm._part(s, "tag_clip")["world"][0] = .1016
            return s

        start = snapshot(32, 5., True)
        states = [snapshot(1, .5, True, True), snapshot(2, .5, False), snapshot(19, 20., False),
                  snapshot(41, .6, True), snapshot(54, .3, True), snapshot(174, .5, True, True)]
        with patch.object(vm, "_projectile", return_value={}), patch.object(vm, "changed_fraction", return_value=.4):
            self.assertEqual(vm._blade(states, start, None, None)["blade_meshes"], 3)
        vm._part(states[3], "tag_clip")["world"][0] = .0381
        with self.assertRaisesRegex(AssertionError, "Blade mount offset"):
            vm._blade(states, start, None, None)
        vm._part(states[3], "tag_clip")["world"][0] = .1016
        vm.local_rig(start)["hands"][0]["seek"] = .2
        with self.assertRaises(AssertionError):
            vm._blade(states, start, None, None)
        vm.local_rig(start)["hands"][0]["seek"] = 0.
        vm._part(states[3], "blade")["world"][2] = 1.16
        with self.assertRaisesRegex(AssertionError, "offstage"):
            vm._blade(states, start, None, None)

    def test_all_catalog_finishes_and_animation_controls_are_captured(self):
        camera = Mock(images={})
        choices = [entry["id"] for entry in json.loads(camo.CATALOG.read_bytes())["camos"]]

        def capture(name, ticks=60):
            camera.images[name] = name
            result = frame(120 if name.endswith("-later") else 60)
            sun = int(not name.endswith("-room"))
            result["renderer"] = {"gear": dict(reflection_probe=sun, visibility=sun, direct=[sun] * 3,
                                               ambient=[[sun] * 3], exposure=.03, eye=[0., 0., 0.])}
            vm.local_rig(result).update(models=["an94"], coated=int(not name.startswith("none")),
                                        sockets={"tag_flash": [1., 2., 3.]})
            return result

        def measure(path, samples):
            return dict(contrast=35., near_black=0., near_white=0., mean_rgb_distance=12.), path

        def motion(first, second):
            return dict(paint_rgb_delta=3. if second != "none-later" else 0., glove_rgb_delta=.1)

        camera.capture.side_effect = capture
        with patch.object(camo, "EquipmentCapture", return_value=camera), \
                patch.object(camo, "_measure", side_effect=measure), \
                patch.object(camo, "_motion", side_effect=motion), \
                patch.object(camo, "_finish", return_value={}), redirect_stdout(StringIO()):
            result = camo.validate(Mock())
        self.assertEqual(list(result["results"]), choices)
        self.assertEqual(result["requested_finishes"], 45)
        self.assertEqual({item.args[0]["camo"] for item in camera.use.call_args_list}, set(choices))
        self.assertEqual(set(result["images"]) - set(choices),
                         {name + "-later" for name in {"none", "dragon", "mystic", "toxic", "cybertron"}}
                         | {name + "-room" for name in camo.ROOM})
        gold = result["results"]["gold"]
        room = gold["room"]
        for change in ({"probe": 1}, {"visibility": 1}, {"direct": [1.]}, {"muzzle_offset": [2., 2., 3.]}):
            with self.assertRaises(AssertionError):
                camo._verify_room(gold, {**room, "lighting": {**room["lighting"], **change}})
        with self.assertRaisesRegex(AssertionError, "scene response"):
            camo._verify_room(gold, dict(room, paint_rgb_delta=0.))

    def test_static_and_duplicate_animated_finishes_fail(self):
        row = dict(coated=4, contrast=12., near_white=0., near_black=.1, paint_rgb_delta=.8,
                   glove_rgb_delta=.9, mean_rgb_distance=10., nearest_prior="ghost")
        control = dict(paint_rgb_delta=.5)
        with self.assertRaisesRegex(AssertionError, "animation"):
            camo._verify("dragon", row, control)
        with self.assertRaisesRegex(AssertionError, "identical"):
            camo._verify("dragon", dict(row, mean_rgb_distance=0.), control)

    def test_whole_weapon_recoil_does_not_count_as_bolt_animation(self):
        shot = frame(2, fired=True)
        recoil = frame(4)
        vm._part(shot, "j_bolt")["local"][0] = -4.31026
        vm._part(recoil, "j_barrel")["local"][0] = -5.36545
        self.assertGreater(vm._shot(frame(), shot, recoil, frame(70))["j_bolt"]["local_travel"], 4.)
        with self.assertRaisesRegex(AssertionError, "j_barrel"):
            vm._shot(frame(), shot, frame(4), frame(70))
        vm._part(shot, "j_bolt")["local"][0] = 0.
        with self.assertRaisesRegex(AssertionError, "j_bolt"):
            vm._shot(frame(), shot, recoil, frame(70))

    def test_visibility_restored_even_when_capture_fails_or_camera_moves(self):
        for drift in (False, True):
            hidden, shown = frame(visible=0), frame()
            if drift:
                vm._player(hidden)["yaw"] += .1
            game = Mock()
            game.call.return_value = {"frame": 10}
            frames = iter([hidden, shown])

            def wait(predicate, timeout):
                state = next(frames)
                self.assertTrue(predicate(state))
                return state

            game.wait.side_effect = wait
            game.screenshot.side_effect = TimeoutError
            with self.subTest(drift=drift), self.assertRaises(AssertionError if drift else TimeoutError):
                vm._hidden(game, "hidden", shown)
            self.assertEqual(game.call.call_args_list,
                             [call("viewmodel", visible=False), call("viewmodel", visible=True)])
            game.step.assert_not_called()
            self.assertEqual(game.screenshot.call_count, int(not drift))


if __name__ == "__main__":
    unittest.main()
