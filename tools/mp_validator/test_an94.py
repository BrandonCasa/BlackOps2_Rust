"""The rear-cover sample must measure detail on the weapon itself."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from PIL import Image

import an94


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
