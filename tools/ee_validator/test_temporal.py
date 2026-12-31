import math
from pathlib import Path
import struct
import tempfile
import unittest

from PIL import Image

from client import ValidationFailure
from lighting_pairs import measure
from temporal import (FOCAL, NEAR, TURN, _camera_check, _match_burst, _motion, _still,
                      exposure_mask, noise, projection, sparks, trails)


def grey(*values):
    image = Image.new("L", (len(values), 1))
    image.putdata(values)
    return image


def depth(*values):
    image = Image.new("F", (len(values), 1))
    image.putdata(values)
    return image


class TemporalEvidence(unittest.TestCase):
    def test_sparks_locate_one_blue_outlier_without_flagging_fixed_detail(self):
        image = Image.new("RGB", (3, 2), (0, 0, 9))
        image.putpixel((1, 0), (255, 255, 255))
        bright = image.copy()
        bright.putpixel((2, 1), (0, 0, 90))
        series = [image, bright, image, image]
        result = sparks(series, (700, 300))
        self.assertEqual(result["peak"], 81)
        self.assertEqual(result["over_20"], [0, 1, 0, 0])
        self.assertEqual(result["worst"], dict(frame=1, x=702, y=301))
        self.assertIsNone(sparks([image] * 3)["worst"])

    def test_linear_pairs_are_consecutive_and_ignore_padding_and_hit_distance(self):
        def row(value):
            return struct.pack("<4e", value, value, value, -8.) + bytes([255]) * 248

        regions = {"a": (0, 0, 1, 2), "b": (4, 0, 5, 1)}
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            for frame, value in enumerate([0., 2., 0.], start=5):
                raw = row(value) * 2 + row(.5)
                filtered = row(.5 + value / 2.) * 2 + row(.5)
                (folder / f"lighting-{frame}.rgba16f").write_bytes(raw + filtered)
            stats = measure(folder, regions, 3)
            self.assertEqual(stats["frames"], [5, 6, 7])
            self.assertAlmostEqual(stats["regions"]["a"]["ratio"], .5)
            self.assertIsNone(stats["regions"]["b"]["ratio"])
            middle = folder / "lighting-6.rgba16f"
            middle.write_bytes(b"")
            with self.assertRaisesRegex(ValidationFailure, "bytes"):
                measure(folder, regions, 3)
            middle.unlink()
            with self.assertRaisesRegex(ValidationFailure, "consecutive"):
                measure(folder, regions, 2)

    def test_arms_exactly_the_transition_and_retires_the_target_without_unpausing(self):
        class Trace:
            def __init__(self):
                self.next_id, self.actions = 101, []

            def send(self, action, *, wait):
                self.actions.append((self.next_id, action, wait))
                self.next_id += 1

        for name in ("pan", "melee", "reveal"):
            client = Trace()
            self.assertEqual(_motion(client, name, 4, None), 101)
            arm, action = client.actions[-2:]
            self.assertEqual(arm[1], dict(op="capture", name=f"temporal-{name}", after_command=action[0]))
            self.assertTrue(all(not wait for _, _, wait in client.actions))
            if name == "reveal":
                self.assertEqual(len(client.actions), 2)
                self.assertEqual(action[1], dict(op="range", targets=[]))
            else:
                self.assertEqual(client.actions[0][1]["op"], "input")
                self.assertEqual(action[1], dict(op="step"))

    def test_matches_consecutive_render_frames_to_distinct_gpu_completions(self):
        stamps = [dict(frame=i, tick=8) for i in (2**32-1, 0, 1, 2)]
        recent = [dict(frame=f["frame"], sequence=61+i, reused=True) for i, f in enumerate(stamps)]
        extra = dict(frame=3, sequence=65, reused=True)
        self.assertEqual(_match_burst(stamps, 8, recent + [extra], 60), recent)
        self.assertEqual(_match_burst(stamps, 8), [{}] * 4)
        for rows in (recent[:-1], recent + recent[:1], recent[::-1],
                     [*recent[:3], dict(recent[3], sequence=63)],
                     [*recent[:3], dict(recent[3], reused=None)]):
            with self.subTest(rows), self.assertRaises(ValidationFailure):
                _match_burst(stamps, 8, rows, 60)
        with self.assertRaises(ValidationFailure):
            _match_burst(stamps, 8, recent, 61)
        with self.assertRaises(ValidationFailure):
            _match_burst(stamps, 9)
        with self.assertRaises(ValidationFailure):
            _match_burst(stamps[:-1] + stamps[:1], 8)

    def test_noise_compares_fixed_pixels_and_keeps_spatial_detail(self):
        a = grey(3, 4, 5, 6)
        b = grey(6, 7, 8, 9)
        result = noise([a, b, a])
        self.assertEqual(result["rms"], 3)
        self.assertEqual(result["horizontal_detail"], 1)
        self.assertEqual(result["range_p99"], 3)
        self.assertEqual(noise([a, a])["changed_fraction"], 0)

    def test_tile_rms_isolates_a_local_flash_without_discounting_whole_region(self):
        a = Image.new("L", (64, 16), 15)
        b = a.copy()
        b.paste(25, (32, 0, 48, 16))
        result = noise([a, b, a], (400, 500))
        self.assertEqual(result["rms"], 5)
        self.assertEqual(result["tile_rms"], dict(size=16, count=4, median=0, p90=10,
                                                  maximum=10, maximum_origin=[432, 500]))

    def test_depth_requires_a_real_transition_in_the_requested_layer(self):
        a = depth(.99, .99, .6, .5, .4, .2)
        b = depth(.4, .99, .2, .2, .5, .1)
        clean = depth(.4, .4, .2, .46, .5, .1)
        self.assertEqual(exposure_mask("melee", a, b).tobytes(), bytes([255, 0, 0, 0, 0, 0]))
        self.assertEqual(exposure_mask("reveal", a, b, clean).tobytes(), bytes([0, 0, 255, 0, 0, 255]))
        self.assertEqual(exposure_mask("pan", depth(.6, .6, .6), depth(.2, .2, .2)).tobytes(),
                         bytes([0, 255, 0]))
        self.assertEqual(exposure_mask("pan", depth(.61, .60, .59), depth(.51, .50, .49)).getbbox(), None)

    def test_repeated_ghost_fails_but_a_single_transient_is_reported(self):
        old = grey(40, 200, 140)
        half = grey(120, 120, 140)
        stable = grey(200, 40, 0)
        mask = grey(255, 255, 0)
        result = trails(old, [old, half] + [stable] * 10, mask)
        self.assertEqual(result["old_pose_fraction"][:3], [1., .5, 0.])
        self.assertTrue(result["persistent"])
        self.assertFalse(trails(old, [old] + [stable] * 11, mask)["persistent"])
        with self.assertRaises(ValidationFailure):
            trails(old, [stable] * 12, grey(0, 0, 0))

    def test_control_noise_and_unrelated_changes_are_not_trails(self):
        old = grey(20, 110, 50)
        series = [grey(80, 90, 12), grey(84, 86, 228)] * 6
        self.assertFalse(trails(old, series, grey(255, 255, 0))["persistent"])

    def test_rejects_translation_pitch_and_roll(self):
        def pose(yaw):
            return dict(camera=dict(position=[0, 1, 0], up=[0., 1., 0.],
                                    forward=[-math.sin(yaw), 0., -math.cos(yaw)]))

        _camera_check(pose(0.), pose(TURN), turn=TURN)
        for field, index in (("position", 2), ("forward", 1), ("up", 0)):
            moved = pose(TURN)
            moved["camera"][field][index] += .05
            with self.subTest(field), self.assertRaises(ValidationFailure):
                _camera_check(pose(0.), moved, turn=TURN)

    def test_unpaused_capture_is_not_a_static_measurement(self):
        with self.assertRaises(ValidationFailure):
            _still(dict(game_state="Playing"), {})

    def test_projection_uses_measured_roll_translation_and_reciprocal_depth(self):
        prior = dict(position=[0., 0., 0.], forward=[0., 0., -1.], up=[0., 1., 0.])
        shifted = dict(prior, position=[.1, 0., 0.])
        project = projection(prior, shifted)
        self.assertEqual(project(540, 209, NEAR / 2), (540 + round(.1 * FOCAL / 2), 209, NEAR / 2))
        self.assertEqual(project(540, 209, NEAR / 4), (540 + round(.1 * FOCAL / 4), 209, NEAR / 4))
        self.assertIsNone(project(1919, 400, NEAR))
        turned = projection(prior, dict(prior, up=[-1., 0., 0.]))
        self.assertEqual(turned(1059, 539, NEAR), (959, 440, NEAR))
        closer = projection(prior, dict(prior, position=[0., 0., -1.]))
        self.assertAlmostEqual(closer(959, 539, NEAR)[2], NEAR / 2)
        with self.assertRaisesRegex(ValidationFailure, "camera.up"):
            projection(prior, dict(position=[0, 0, 0], forward=[0., 0., -1.]))
