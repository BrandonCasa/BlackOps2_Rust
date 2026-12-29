"""Check the CPU/GPU scene layout used by both world and model shaders."""
import re
import unittest
from pathlib import Path


class SceneUniforms(unittest.TestCase):
    def test_native_world_scene_matches_shader_and_model_offsets(self):
        root = Path(__file__).resolve().parents[1] / "src" / "rendering"
        rust = (root / "native.rs").read_text(encoding="utf-8")
        shader = (root / "native_world.wesl").read_text(encoding="utf-8")

        def fields(text, name):
            body = text.split(f"struct {name} {{", 1)[1].split("}", 1)[0]
            return re.findall(r"^\s*(?:pub )?(\w+): (.*),\s*$", body, re.MULTILINE)

        types = {
            "Vec4": ("vec4<f32>", 16), "Vec3": ("vec3<f32>", 12), "f32": ("f32", 4),
            "[Vec4; 4]": ("array<vec4<f32>, 4>", 64),
            "[Vec4; 3]": ("array<vec4<f32>, 3>", 48),
        }
        # NativeModelScene places its lighting lookup scale immediately after
        # the last 16-byte block of NativeWorldScene.
        for name, size in [("NativeOmniLights", 128), ("NativeWorldScene", 416)]:
            with self.subTest(name=name):
                layout = fields(rust, name)
                self.assertEqual(fields(shader, name), [(k, types[t][0]) for k, t in layout])
                offset = 0
                for _, kind in layout:
                    if kind != "f32":
                        offset = (offset + 15) & ~15
                    offset += types[kind][1]
                self.assertEqual((offset + 15) & ~15, size)
                types[name] = (name, size)


if __name__ == "__main__":
    unittest.main()
