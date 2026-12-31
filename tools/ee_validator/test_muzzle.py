import struct
import tempfile
import unittest
from pathlib import Path

from PIL import Image

from client import ValidationFailure
from muzzle import _origin, depth_mask, occlusion


class MuzzleOcclusion(unittest.TestCase):
    def test_depth_uses_only_the_active_dlss_viewport_and_the_correct_plane(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "muzzle.depth.f32"
            path.write_bytes(struct.pack("<8f", 63 / 64, 0.99, 1., 1., 0., 0., 1., 1.))
            mask = depth_mask(path, (4, 2), (2, 1))
            self.assertEqual(mask.tobytes(), bytes([0, 0, 255, 255] * 2))
            path.write_bytes(struct.pack("<8f", 63 / 64, 0.99, 0., 0., 0., 0., 0., 0.))
            raster = depth_mask(path, (4, 2), (0, 0))
            self.assertEqual(raster.tobytes(), mask.tobytes())
            path.write_bytes(path.read_bytes()[:-1])
            with self.assertRaises(ValidationFailure):
                depth_mask(path, (4, 2), (4, 2))

    def test_mask_separates_a_flash_beside_the_weapon_from_one_covering_it(self):
        mask = Image.new("L", (200, 100), 0)
        mask.paste(255, (95, 42, 184, 94))
        off = Image.new("RGB", mask.size)
        lit = off.copy()
        lit.paste((210, 150, 10), (70, 45, 95, 80))
        stats = occlusion([lit, off, lit], [mask] * 3)
        self.assertGreater(stats["beside"]["brighter"], 50)
        self.assertEqual(stats["weapon"]["brighter"], 0)
        leak = lit.copy()
        leak.paste((210, 150, 10), (107, 50, 127, 72))
        stats = occlusion([leak, off, leak], [mask] * 3)
        self.assertEqual(stats["weapon"]["brighter"], 440)
        self.assertEqual(occlusion([leak, off, lit], [mask] * 3)["weapon"]["brighter"], 0)
        self.assertEqual(stats["periphery"]["luma_gain"], 0)
        white = Image.new("RGB", mask.size, "white")
        exposure = occlusion([white, off, white], [mask] * 3)["periphery"]
        self.assertEqual(exposure["clipped_gain"], 1)
        self.assertEqual(exposure["luma_gain"], 255)

    def test_tracer_uses_the_tag_at_fire_time_even_when_the_flash_follows_recoil(self):
        flash = dict(socket="tag_flash", tag=[1, 2, 3], live=[1, 2, 3], socket_offset=[1, 2, 3], origin=[1, 2, 2.94])
        sample = dict(flashes=[flash], tracers=[dict(origin=[1, 2, 2.94])])
        self.assertEqual(_origin(sample), flash)
        sample["tracers"][0]["origin"] = [1, 2, 3]
        with self.assertRaisesRegex(ValidationFailure, "same socket"):
            _origin(sample)
        flash["socket_offset"] = [2, 2, 3]
        with self.assertRaisesRegex(ValidationFailure, "left its live"):
            _origin(sample)
