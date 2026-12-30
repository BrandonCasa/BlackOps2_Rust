"""Synthetic checks for the ballistic knife comparison and attachment measurements."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, call

from PIL import Image

import blade


def snapshot(shown=3, *, spent=False):
    player = {"local": True, "position": [0., 0., 0.], "camera_position": [0., 0., 0.],
              "pitch": 0., "yaw": 0., "ads": 0., "magazine": int(not spent)}
    part = {"tag": "blade", "model": "t6_wpn_ballistic_knife_projectile", "meshes": 3,
            "world": [.15, -.15, -.5016], "axis": [0., 0., -.0254],
            "shown": shown, "visible": bool(shown)}
    rig = {"local": True, "visible": 11 + shown, "parts": [
        part, {"tag": "tag_clip", "world": [.15, -.15, -.4]}],
        "sockets": {"tag_flash": [.15, -.15, -.401], "tag_knife_fx": [-.15, -.15, -.5]}}
    return {"players": [player], "tick": 117, "paused": True, "arsenal": {"actors": [rig]}}


class AttachmentTests(unittest.TestCase):
    def test_idle_time_comes_from_the_blended_track(self):
        state = snapshot()
        rig = blade.local_rig(state)
        rig["hands"] = [
            {"action": "adsUpAnim", "seek": 0., "weight": 1.},
            {"action": "emptyIdleAnim", "seek": 2.567, "weight": 1.},
        ]
        self.assertEqual(blade._idle_time(state), 2.567)
        rig["hands"][1]["weight"] = .25
        with self.assertRaisesRegex(AssertionError, "settled"):
            blade._idle_time(state)

    def test_both_knives_and_projectile_tip(self):
        state = snapshot()
        result = blade._geometry(state, "seated")
        self.assertAlmostEqual(result["tip_to_muzzle_m"], .17858, places=4)
        rig = blade.local_rig(state)
        rig["sockets"]["tag_knife_fx"] = [0, 0, 7.]
        with self.assertRaisesRegex(AssertionError, "Off-hand"):
            blade._geometry(state, "seated")

    def test_wrong_projectile_orientation_scale_or_partial_mesh_loss(self):
        for key, value in (("axis", [0., 0., .0254]), ("axis", [0., 0., -.001]), ("shown", 2)):
            state = snapshot()
            blade._part(state, "blade")[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(AssertionError):
                blade._geometry(state, "seated")

    def test_spent_and_incoming_blade_distinct_from_seated(self):
        state = snapshot(0, spent=True)
        blade._geometry(state, "spent")
        with self.assertRaises(AssertionError):
            blade._geometry(state, "seated")
        state = snapshot(spent=True)
        blade._player(state)["action"] = {"Reloading": {"empty": True, "transferred": False}}
        for tag in ("blade", "tag_clip"):
            blade._part(state, tag)["world"][2] -= 6.
        blade._geometry(state, "entering")
        with self.assertRaisesRegex(AssertionError, "offstage"):
            blade._geometry(state, "replacement")


class MaskTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.a = Path(directory.name) / "a.png"
        self.b = Path(directory.name) / "b.png"
        scene = Image.new("RGB", (240, 140), "gray")
        scene.save(self.b)
        scene.putpixel((1, 1), (255, 0, 0))
        scene.paste((255, 255, 255), (20, 45, 140, 53))
        scene.paste((255, 255, 255), (169, 96, 181, 101))
        scene.save(self.a)

    def test_diff_is_localized_and_ignores_single_pixel_noise(self):
        self.assertEqual(blade._pixels(self.b, self.b)["pixels"], 0)
        diff = blade._pixels(self.a, self.b, (0., 0., .65, 1.))
        self.assertEqual(diff["bounds"], (20, 45, 140, 53))
        self.assertAlmostEqual(diff["fraction"], 960 / (240 * 140), places=3)
        grip = blade._pixels(self.a, self.b, blade.GRIP)
        self.assertEqual(grip["bounds"], (169, 96, 181, 101))

    def test_mask_is_restored_and_other_meshes_are_checked(self):
        game = Mock()
        game.wait.side_effect = [snapshot(0), snapshot()]
        game.screenshot.return_value = self.b
        self.assertGreater(blade._pair(game, "idle", snapshot(), self.a)["pixels"], 0)
        self.assertEqual(game.call.call_args_list, [call("blade", visible=False), call("blade", visible=True)])
        hidden = snapshot(0)
        blade.local_rig(hidden)["visible"] -= 1
        game.wait.side_effect = [hidden, snapshot()]
        with self.assertRaises(AssertionError):
            blade._pair(game, "bad", snapshot(), self.a)

    def test_capture_failure_still_restores_projectile(self):
        game = Mock()
        game.wait.side_effect = [snapshot(0), snapshot()]
        game.screenshot.side_effect = TimeoutError()
        with self.assertRaises(TimeoutError):
            blade._pair(game, "timeout", snapshot(), self.a)
        game.call.assert_called_with("blade", visible=True)
