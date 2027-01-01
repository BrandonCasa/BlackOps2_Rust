import unittest

from client import ValidationFailure
from dead_air_dialogue import _verify


class DialogueMeter(unittest.TestCase):
    def test_requires_real_output_for_each_event_from_the_right_character(self):
        cues = ["board", "power", "workshop"]
        peaks = {f"vox_kit_{cue}": .04 for cue in cues}
        _verify(dict(peaks, station_dial=.1), "kit", cues)
        for value in (0., float("nan"), float("inf"), -1.):
            with self.subTest(value=value), self.assertRaises(ValidationFailure):
                _verify(dict(peaks, vox_kit_power=value), "kit", cues)
        with self.assertRaises(ValidationFailure):
            _verify(dict(peaks, vox_mara_dry=.03), "kit", cues)
        with self.assertRaises(ValidationFailure):
            _verify(peaks, "ellis", cues)
        with self.assertRaises(ValidationFailure):
            _verify(peaks, "kit", [*cues, "live"])
