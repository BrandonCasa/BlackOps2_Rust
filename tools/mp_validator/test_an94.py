"""The rear-cover sample must measure detail on the weapon itself."""

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from PIL import Image, ImageDraw

import an94


class NativeComparisonTests(unittest.TestCase):
    def test_profile_disables_upscaling_and_requires_confirmation_from_render_camera(self):
        with TemporaryDirectory() as folder:
            profile = Path(folder)
            an94.comparison_profile(profile)
            saved = json.loads((profile / "Origins" / "settings.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["graphics_defaults_revision"], 1)
            self.assertEqual(saved["dlss"], "off")
            self.assertIs(saved["ray_reconstruction"], False)
        resolution = {"render": [1920, 1080], "output": [1920, 1080], "dlss": "off",
                      "mip_bias": 0., "ray_reconstruction": False}
        renderer = {"mode": "original", "resolution": resolution}
        self.assertEqual(an94._resolution(renderer, (1920, 1080)), resolution)
        for bad in ({"dlss": "UltraPerformance"}, {"render": [640, 360]}, {"output": [1280, 720]},
                    {"ray_reconstruction": True}, {"mip_bias": float("nan")}):
            with self.subTest(bad=bad), self.assertRaises(AssertionError):
                an94._resolution(dict(renderer, resolution={**resolution, **bad}), (1920, 1080))

    def test_profile_compares_actual_dlss_setting_and_input_size(self):
        for option, actual, render in (("quality", "Quality", [1280, 720]),
                                       ("default", "Quality", [1280, 720]),
                                       ("ultra_performance", "UltraPerformance", [640, 360])):
            with self.subTest(option=option), TemporaryDirectory() as folder:
                profile = Path(folder)
                an94.comparison_profile(profile, option)
                saved = json.loads((profile / "Origins" / "settings.json").read_text(encoding="utf-8"))
                self.assertEqual(saved["dlss"], option)
                resolution = {"render": render, "output": [1920, 1080], "dlss": actual,
                              "mip_bias": -1., "ray_reconstruction": False}
                renderer = {"mode": "original", "resolution": resolution}
                self.assertEqual(an94._resolution(renderer, (1920, 1080), option), resolution)
                resolution["render"] = [1920, 1080]
                with self.assertRaises(AssertionError):
                    an94._resolution(renderer, (1920, 1080), option)

    def test_red_mark_does_not_hide_the_metal_under_the_glow_plane(self):
        image = Image.new("RGB", (1920, 1080), (45, 35, 25))
        draw = ImageDraw.Draw(image)
        for x in (893, 1027):
            draw.ellipse((x - 10, 553, x + 10, 573), fill=(220, 35, 25))
        marks = an94._tritium(image, True)
        self.assertEqual([m["corner_green"] for m in marks], [35, 35])
        draw.rectangle((1013, 549, 1041, 577), fill=(0, 0, 0))
        with self.assertRaisesRegex(AssertionError, "Missing"):
            an94._tritium(image, True)
        draw.ellipse((1017, 553, 1037, 573), fill=(220, 35, 25))
        with self.assertRaisesRegex(AssertionError, "Opaque tritium"):
            an94._tritium(image, True)


class ReceiverTests(unittest.TestCase):
    def sample(self, columns):
        with TemporaryDirectory() as folder:
            visible, hidden = [Path(folder) / f"{name}.png" for name in ("visible", "hidden")]
            image = Image.new("RGB", (len(columns), 8), (210, 210, 210))
            image.save(hidden)
            for x, level in enumerate(columns):
                image.paste((level,) * 3, (x, 0, x + 1, image.height))
            image.save(visible)
            return an94._surface(visible, hidden, (0., 0., 1., 1.))

    def test_adjacent_detail_excludes_edges_against_background(self):
        sample = self.sample([210, 90, 100, 90, 100, 210])
        self.assertAlmostEqual(sample["foreground"], 4 / 6)
        self.assertEqual(sample["mean_rgb"], [95.] * 3)
        self.assertEqual(sample["mean_adjacent_delta"], 10)
        self.assertEqual(self.sample([210, 95, 95, 95, 210])["mean_adjacent_delta"], 0)

    def test_blank_or_disconnected_silhouette_is_rejected(self):
        with self.assertRaisesRegex(AssertionError, "absent"):
            self.sample([210, 210, 210, 210])
        with self.assertRaisesRegex(AssertionError, "adjacent"):
            self.sample([100, 210, 100, 210])
