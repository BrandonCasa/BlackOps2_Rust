"""Synthetic depth and luma controls for the Buried contact comparison."""

import array
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from PIL import Image

import contacts
from client import ValidationFailure


def _z(mm):
    return 63 / 64 + .0396875 / mm


def _quartet(root, width, *, key="knife", prefix="hand", sharp=False, edge=None, shift=0, enabled=True):
    # Build flat surfaces with a hard albedo stripe shared by both controls.
    # Only the toggled attenuation should enter the measured gradient.
    height = width * 9 // 16
    depth = array.array("f", [_z(235.)]) * (width * height)
    off = Image.new("L", (width, height), 130)
    on = off.copy()
    scale = height / 1080
    lines = ((contacts.LEFT, -1), (contacts.RIGHT, 1)) if key == "knife" else (
        (contacts.GRIP if key == "an94" else contacts.PALM, -1),)
    for path, direction in lines:
        guide = [(round(x * scale), round(y * scale)) for x, y in path]
        for (x1, y1), (x2, y2) in zip(guide, guide[1:]):
            for y in range(y1, y2):
                center = round(x1 + (x2 - x1) * (y - y1) / (y2 - y1)) + shift
                for i in range(round(123 * scale)):
                    x = center + i * direction
                    distance = i / scale
                    mm = 250 + 0.05 * distance
                    if edge is not None and distance >= edge:
                        mm = 345
                    depth[y * width + x] = _z(mm)
                    reference = 185 if distance > 36 else 130
                    shade = 30 if sharp else max(0, 30 - round(distance / 3))
                    if (sharp and distance >= 68) or (edge is not None and distance >= edge):
                        shade = 0
                    off.putpixel((x, y), reference)
                    on.putpixel((x, y), reference - shade if enabled else reference)
    if sys.byteorder != "little":
        depth.byteswap()
    for name, setting in contacts.STEPS:
        (on if setting else off).save(root / f"{prefix}-{name}.png")
        (root / f"{prefix}-{name}.depth.f32").write_bytes(depth.tobytes())


class GeometryTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name)

    def test_scaled_cuffs_snap_to_shifted_depth_and_subtract_static_skin_texture(self):
        for size, shift in ((960, -6), (1280, 9)):
            with self.subTest(size=size):
                _quartet(self.path, size, shift=shift)
                result = contacts.analyze(self.path, "knife")
                for side in ("left", "right"):
                    row = result[side]
                    self.assertLessEqual(row["line_maxima"]["p95"], 1.)
                    self.assertGreater(row["geometry"]["shift_pixels"]["mean"], abs(shift) - 2)
                    self.assertGreater(row["skin_bands"]["near"]["mean"], 20.)
                    self.assertLess(row["skin_bands"]["far"]["mean"], 3.)
                    self.assertEqual(row["skin_bands"]["near"]["off_noise"], 0.)

    def test_outer_shadow_cutoff_is_detected_per_scanline(self):
        _quartet(self.path, 960, sharp=True)
        for side in ("left", "right"):
            row = contacts.analyze(self.path, contacts.WEAPONS["knife"])[side]
            self.assertEqual(row["line_maxima"]["p95"], 30)
            self.assertEqual(row["outer_adjacent"]["p99"], 30)
            self.assertEqual(row["worst"]["jump"], 30)

    def test_second_depth_edge_is_excluded_from_skin_jump(self):
        self.assertFalse(contacts._continuous([240, 240.3, 317, 317.1], 0, 3, .55))
        self.assertTrue(contacts._continuous([240, 240.3, 317, 317.1], 0, 1, .55))
        _quartet(self.path, 960, edge=72)
        # A second surface before the far band cannot supply that evidence.
        with self.assertRaisesRegex(ValidationFailure, "No valid geometry"):
            contacts.analyze(self.path, "knife")

    def test_grip_and_palm_are_registered_by_small_depth_steps(self):
        for gun, key in (("an94", "grip"), ("m1911", "palm")):
            _quartet(self.path, 960, key=gun, shift=4)
            result = contacts.analyze(self.path, gun)[key]
            self.assertAlmostEqual(result["geometry"]["gap_mm"]["p50"], 15., delta=.25)
            self.assertGreater(result["bands"]["receiver"]["mean"], 20.)
            self.assertLess(result["bands"]["opposite"]["mean"], 1.)

    def test_connected_grip_stops_at_next_depth_step(self):
        _quartet(self.path, 960, key="an94", edge=6)
        grip = contacts.analyze(self.path, "an94")["grip"]
        broad = grip["bands"]["receiver"]
        connected = grip["bands"]["connected_receiver"]
        self.assertEqual(connected["n"], 3 * grip["geometry"]["lines"])
        self.assertGreater(connected["mean"], 28.)
        self.assertLess(broad["mean"], 20.)

    def test_missing_depth_changed_geometry_and_unchanged_shadow_are_failures(self):
        _quartet(self.path, 960, enabled=False)
        with self.assertRaisesRegex(ValidationFailure, "No repeatable contact"):
            contacts.analyze(self.path, "knife")
        depth = self.path / "hand-on.depth.f32"
        data = depth.read_bytes()
        depth.write_bytes(b"\x00\x00\x00\x00" + data[4:])
        with self.assertRaisesRegex(ValidationFailure, "Depth changed"):
            contacts.analyze(self.path, "knife")
        depth.write_bytes(data[:-4])
        with self.assertRaisesRegex(ValidationFailure, "mismatched"):
            contacts.analyze(self.path, "knife")
        depth.unlink()
        with self.assertRaisesRegex(ValidationFailure, "Cannot read"):
            contacts.analyze(self.path, "knife")


class _Client:
    def __init__(self, root):
        self.report = root
        self.session = 7
        self.enabled = True
        self.paused = False
        self.closed = False
        self.weapon = ""
        self.tick = 35
        self.completed = 5
        self.captures = []

    def send(self, action, **_):
        op = action["op"]
        if op == "loadout":
            self.weapon = action["active"]
        if op in ("pause", "resume"):
            self.paused = op == "pause"
        if op == "render_feature":
            self.enabled = action["enabled"]
            self.completed += int(self.enabled)
        if op == "capture":
            self.captures.append((action["name"], self.enabled, self.paused))
            return {"after": {"width": 960, "height": 540}}
        if op == "range":
            self.closed = action.get("close", False)
            return {"after": {"closed": self.closed}}

    def input(self, ticks, **_):
        self.tick += ticks

    def state(self):
        return dict(map="buried", session=self.session, control=dict(tick=self.tick),
                    game_state="Paused" if self.paused else "Playing",
                    player=dict(weapon=self.weapon, eye=[0., 1., 0.], entity=1, yaw=0., pitch=0.),
                    renderer=dict(mode="original", contact_shadows=dict(enabled=self.enabled,
                                                                       completed_frames=self.completed)))

    def wait(self, predicate, **_):
        state = self.state()
        assert predicate(state)
        return state


class FrozenPoseTests(unittest.TestCase):
    def test_full_route_captures_all_three_paused_quartets_and_restores_initially_disabled(self):
        with TemporaryDirectory() as tmp, patch.object(contacts.time, "sleep"):
            client = _Client(Path(tmp))
            client.enabled = False
            for key in contacts.WEAPONS:
                _quartet(client.report, 960, key=key, prefix=key)
            result = contacts.validate_contacts(client, "off", False)
            self.assertTrue(result["closed"] and client.closed)
            self.assertFalse(client.paused or client.enabled)
            self.assertEqual(client.captures, [(f"{key}-{label}", enabled, True)
                                              for key in contacts.WEAPONS for label, enabled in contacts.STEPS])
            report = json.loads((client.report / result["report"]).read_bytes())
            for key, row in report["poses"].items():
                self.assertEqual(len(row["samples"]), 4)
                self.assertEqual(row["measurement"], result["measurements"][key])

    def test_camera_and_tick_must_both_remain_fixed(self):
        client = _Client(Path())
        client.paused = True
        before = client.state()
        after = client.state()
        after["player"]["yaw"] += .1
        with self.assertRaisesRegex(ValidationFailure, "Camera"):
            contacts._frozen(before, after)
        client.tick += 1
        with self.assertRaisesRegex(ValidationFailure, "tick"):
            contacts._frozen(before, client.state())

    def test_failed_capture_restores_renderer_resumes_and_closes_range(self):
        with TemporaryDirectory() as tmp, patch.object(contacts.time, "sleep"), \
                patch.object(contacts, "capture", side_effect=ValidationFailure("Missing PNG")):
            client = _Client(Path(tmp))
            with self.assertRaisesRegex(ValidationFailure, "Missing PNG"):
                contacts.validate_contacts(client, "off", False)
            self.assertTrue(client.enabled and client.closed)
            self.assertFalse(client.paused)
            self.assertTrue(json.loads((client.report / "contacts.json").read_bytes())["closed"])
