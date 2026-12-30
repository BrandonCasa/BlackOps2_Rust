import struct
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from native_animation_inputs import actor_rig, clip_data, correct_translations


class AnimationExport(unittest.TestCase):
    def setUp(self):
        tools = Path(__file__).resolve().parents[1] / "target/tools"
        scripts = next(tools.glob("open-fastfile-*/scripts"), None)
        if not scripts:
            self.skipTest("Staged SDK required")
        self.enterContext(patch.object(sys, "path", [str(scripts), *sys.path]))
        self.root = Path(self.enterContext(TemporaryDirectory()))

    def test_single_and_grouped_clips_match_two_pass_export_with_shared_rig(self):
        from cod.actors import write_clip_glb
        from cod.gltf import read_glb, write_glb
        from cod.xanim import BoneTrack, Track, XAnim

        specs = [[("root", None, {}), ("hand", "root", {"translation": [1, 2, 3]})]]
        model = {"boneNames": ["root", "hand"], "localTranslations": [[0, 0, 0], [4, 5, 6]]}
        motion = Track([0, 1], [[1., 2., 3.], [-.25, .5, .75]])
        bones = [BoneTrack(name, None, motion) for name in ("hand", "missing", "absent")]
        clips = {name: XAnim(name, 2, 30, False, bones, asset_type=kind)
                 for name, kind in (("walk", 2), ("idle", 1), ("other", 99))}
        rig = actor_rig(specs)
        expected, output = self.root / "expected.glb", self.root / "output.glb"
        for group in (clips, {"walk": clips["walk"]}, {"idle": clips["idle"]}):
            with self.subTest(names=list(group)):
                warnings = write_clip_glb(expected, specs, group)
                scene, data = read_glb(expected)
                for animation in scene["animations"]:
                    kind = group[animation["name"]].asset_type
                    correct_translations({**scene, "animations": [animation]}, data, model, kind)
                write_glb(expected, scene, data)
                document, binary, problems = clip_data(rig, group, model)
                write_glb(output, document, binary)
                self.assertEqual(output.read_bytes(), expected.read_bytes())
                self.assertEqual(problems, warnings)

    def test_multiplayer_rejects_unbound_clips_before_writing(self):
        from cod.gltf import write_glb
        from cod.xanim import BoneTrack, Track, XAnim
        from mp_arsenal_clips import write_group

        hands, output = self.root / "hands.glb", self.root / "weapon.glb"
        write_glb(hands, actor_rig([[("root", None, {})]]), b"")
        frames = {"boneNames": ["root"], "localTranslations": [[0, 0, 0]]}
        motion = Track([0], [[0., 0., 0.]])
        clips = {name: XAnim(name, 1, 30, False, [BoneTrack(bone, None, motion)])
                 for name, bone in (("idle", "root"), ("reload", "absent"))}
        with self.assertRaisesRegex(ValueError, "no matching joints.*reload"):
            write_group(output, clips, ["hands"], {"hands": hands}, {"hands": frames}, {})
        self.assertFalse(output.exists())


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

    def test_strided_keys_keep_padding_and_reject_nonfinite_coordinates(self):
        self.doc["bufferViews"][0].update(byteStride=16, byteOffset=4)
        self.doc["accessors"][0]["count"] = 2
        self.data = bytearray(struct.pack("<4s3f4s3f", b"lead", 1, 2, 3, b"skip", 4, 5, float("inf")))
        with self.assertRaisesRegex(AssertionError, "Nonfinite"):
            self.correct()
        self.assertEqual(self.data[:20], struct.pack("<4s3f4s", b"lead", 3, 2, 3, b"skip"))
