import struct
import unittest
from unittest.mock import patch

from native_animation_inputs import correct_translations


class SharedKeys(unittest.TestCase):
    def setUp(self):
        self.doc = {
            "skins": [{"joints": [0, 1, 2]}],
            "nodes": [{"name": "root", "children": [1, 2]}, {"name": "a"}, {"name": "b"}],
            "bufferViews": [{}],
            "accessors": [{"componentType": 5126, "type": "VEC3", "bufferView": 0,
                           "count": 1, "min": [1, 2, 3], "max": [1, 2, 3]}],
            "animations": [{"samplers": [{"output": 0}], "channels": [
                {"sampler": 0, "target": {"node": n, "path": "translation"}} for n in (1, 2)
            ]}],
        }
        self.model = {"boneNames": ["a", "b"], "localTranslations": [[2, 0, 0], [2, 0, 0]]}
        self.data = bytearray(struct.pack("<3f", 1, 2, 3))

    def correct(self):
        class Animations:
            OFFSET_BONES = set()
            TRANSLATION_BY_ASSET_TYPE = {}
        with patch.dict("sys.modules", {"cod.animations": Animations}):
            return correct_translations(self.doc, self.data, self.model, "relative")

    def test_shared_keys_and_bounds_move_once(self):
        self.assertEqual(self.correct(), 2)
        self.assertEqual(self.correct(), 0)
        self.assertEqual(struct.unpack("<3f", self.data), (3, 2, 3))
        for bound in ("min", "max"):
            self.assertEqual(self.doc["accessors"][0][bound], [3, 2, 3])

    def test_rejects_incompatible_translations_even_if_one_needs_no_offset(self):
        self.model["localTranslations"][1] = [0, 0, 0]
        with self.assertRaisesRegex(ValueError, "shared"):
            self.correct()
