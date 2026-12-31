import unittest

from PIL import Image

from client import ValidationFailure
from emissive import _check_pose, _measure, boxes, darkened_receivers, lit_receivers


class EmissiveComparison(unittest.TestCase):
    def test_a_receiving_surface_must_be_lit_in_both_phases(self):
        samples = [dict(site="water", phase=i,
                        areas={name: {"detected": True} for name in boxes("water")})
                   for i in range(2)]
        self.assertFalse(lit_receivers(samples[:1]))
        self.assertIn(("water", "stone_rim_left"), lit_receivers(samples))
        samples[1]["areas"]["stone_rim_left"]["detected"] = False
        self.assertNotIn(("water", "stone_rim_left"), lit_receivers(samples))
        self.assertNotIn(("water", "emitter"), lit_receivers(samples))
        self.assertNotIn(("water", "stone_front"), lit_receivers(samples))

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

    def test_dimmer_overhead_stone_fails_even_with_bright_rims_and_grain(self):
        samples = []
        for phase, luma in enumerate(((13.87, 20.10, 13.85), (13.87, 19.98, 13.62))):
            areas = {name: dict(luma=(23, 10, 23), repeat_error=1, detected=True) for name in boxes("fire")}
            areas["emitter"] = areas["overhead_plinth"] = dict(luma=luma, repeat_error=4.51, detected=False)
            samples.append(dict(site="fire", phase=phase, areas=areas))
        self.assertTrue(lit_receivers(samples))
        self.assertEqual(darkened_receivers(samples), [("fire", "overhead_plinth")])
        self.assertFalse(darkened_receivers(samples[:1]))
        self.assertFalse(darkened_receivers([samples[0], dict(samples[1], site="water")]))
        samples[1]["areas"]["overhead_plinth"] = dict(luma=(9.49, 6.52, 9.52), repeat_error=1)
        self.assertFalse(darkened_receivers(samples))

    def test_small_drift_and_unrepeatable_on_frames_do_not_report_energy_loss(self):
        for luma, noise in (((19, 20, 19), 0), ((193, 198, 193), 0), ((5, 20, 12), 7),
                            ((16, 20, 16), 9), ((15, 20, 22), 7)):
            with self.subTest(luma=luma):
                areas = {"stone_back": dict(luma=luma, repeat_error=noise)}
                samples = [dict(site="water", phase=phase, areas=areas) for phase in range(2)]
                self.assertFalse(darkened_receivers(samples))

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
