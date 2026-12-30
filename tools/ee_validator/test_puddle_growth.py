"""Fixed-tick growth must match the captured floor and the active simulation."""
from importlib.util import find_spec
import unittest
from unittest.mock import patch

from client import ValidationFailure
from puddle_growth import CAPTURES, _growth, _pixels


class GrowthTests(unittest.TestCase):
    def test_active_from_impact_then_decelerates_to_the_steady_radius(self):
        aim = [1., 2., 3.]
        samples = []
        for i in range(55):
            f = min(1., i / 48.)
            radius = .06 + 1.464 * (3 * f - 3 * f * f + f ** 3)
            samples.append(dict(tick=100+i, origin=aim, age=i/60, radius=radius,
                                remaining=24-i/60, normal=[0., 1., 0.]))
        result = _growth(samples, aim)
        self.assertAlmostEqual(result["0"], .06)
        self.assertTrue(result["2"] < result["9"] < result["21"] < result["42"] < result["54"])
        self.assertAlmostEqual(result["54"], 1.524)
        for i, change in ((0, dict(radius=0.)), (1, dict(age=-.5)), (9, dict(radius=1.524)),
                          (17, dict(tick=119)), (26, dict(origin=[1., 3., 3.])), (49, dict(remaining=10.))):
            with self.subTest(change=change), patch.dict(samples[i], change), self.assertRaises(ValidationFailure):
                _growth(samples, aim)
        with self.assertRaises(ValidationFailure):
            _growth(samples[1:], aim)

    @unittest.skipUnless(find_spec("PIL"), "Pillow is required for image measurements")
    def test_visible_front_must_advance_in_new_single_draw_frames(self):
        from PIL import Image

        clean = {"image": Image.new("RGB", (100, 80), (80, 80, 80))}
        frames = {}
        for i, size in zip(CAPTURES, (1, 4, 15, 36, 55, 56)):
            image = clean["image"].copy()
            image.paste((140, 45, 184), (0, 0, size, image.height))
            frames[i] = dict(image=image, gel=dict(pools=1, draws_per_frame=1, completed_frames=i+1))
        with patch("rendering.region", side_effect=lambda frame, _: frame["image"]):
            self.assertAlmostEqual(_pixels(clean, frames)[54], .56)
            for data, change in ((frames[9], dict(image=frames[54]["image"])),
                                 (frames[42], dict(image=clean["image"])),
                                 (frames[21]["gel"], dict(completed_frames=9)),
                                 (frames[54]["gel"], dict(draws_per_frame=2))):
                with patch.dict(data, change), self.assertRaises(ValidationFailure):
                    _pixels(clean, frames)
