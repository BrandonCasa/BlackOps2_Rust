import unittest

from PIL import Image

from client import ValidationFailure
from emissive import _check_pose, _measure


class EmissiveComparison(unittest.TestCase):
    def test_repeatably_lit_stone_is_separate_from_the_emitter(self):
        frames = []
        for stone in (50, 20, 49):
            image = Image.new("RGB", (192, 108), (stone, stone, stone))
            image.paste((234, 80, 51), (96, 0, 192, 108))
            frames.append(image)
        stone = _measure(frames, (0, 0, 960, 1080))
        surface = _measure(frames, (960, 0, 1920, 1080))
        self.assertTrue(stone["detected"])
        self.assertEqual(stone["gain"], 29)
        self.assertEqual(stone["rgb_gain"], [29.5] * 3)
        self.assertFalse(surface["detected"])
        self.assertEqual(surface["gain"], 0)

    def test_transient_bright_pixel_or_unstable_exposure_is_not_light_spill(self):
        frames = [Image.new("RGB", (192, 108), (v, v, v)) for v in (130, 15, 23)]
        self.assertFalse(_measure(frames, (0, 0, 1920, 1080))["detected"])
        frames = [Image.new("RGB", (192, 108)) for _ in range(3)]
        for sample in (0, 2):
            frames[sample].putpixel((15, 15), (255, 255, 255))
        self.assertFalse(_measure(frames, (0, 0, 1920, 1080))["detected"])

    def test_unchanged_input_alone_does_not_prove_a_frozen_pose(self):
        player = dict(feet=[0, 1, 0], eye=[0, 2, 0], yaw=1, pitch=0.0)
        reference = dict(game_state="Paused", control=dict(tick=1), player=player)
        _check_pose(reference, reference)
        for state in (dict(reference, game_state="Playing"), dict(reference, control=dict(tick=2)),
                      dict(reference, player=dict(player, pitch=0.01))):
            with self.assertRaises(ValidationFailure):
                _check_pose(state, reference)
