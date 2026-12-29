"""Small, in-memory SM4 programs exercise the same readers as both exporters."""
import struct
import tempfile
from types import SimpleNamespace
import unittest
from pathlib import Path
from unittest.mock import patch

import dxbc_to_wesl as dxbc
import export_fx_shaders as fx


def shader(*instructions, tag=b"SHDR"):
    program = struct.pack(f"<{len(instructions) + 2}I", 0x40, len(instructions) + 2, *instructions)
    directory = struct.pack("<4s16xIIII", b"DXBC", 1, 44 + len(program), 1, 36)
    return directory + struct.pack("<4sI", tag, len(program)) + program


class BinaryLiterals(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.path = Path(root.name) / "sample.dxbc"

    def test_inline_and_indexed_constants_keep_their_bits_and_order(self):
        for tag in (b"SHDR", b"SHEX"):
            with self.subTest(tag=tag):
                self.path.write_bytes(shader(
                    3 << 24, 0x4001, 0x3f800001,
                    (3 << 11) | 53, 6, 0, 0x80000000, 0x3f800000, 0x40000000,
                    53, 4, 0x4001, 0,  # Custom data, not an operand.
                    6 << 24, 0x4002, 0x7fc00001, 0x4001, 0x4002, 0,
                    tag=tag,
                ))
                inline, buffer = dxbc.constants(self.path)
                self.assertEqual(buffer, ["vec4<f32>(0.0, -0.0, 1.0, 2.0)"])
                self.assertEqual(dxbc.literal(next(inline)), "vec4<f32>(1.0000001192092896)")
                self.assertEqual(dxbc.literal(next(inline)),
                                 "bitcast<vec4<f32>>(vec4<u32>(0x7fc00001u, 0x4001u, 0x4002u, 0x0u))")
                self.assertIsNone(next(inline, None))

    def test_invalid_records_fail_before_reading_past_the_chunk_or_looping(self):
        for message, data in [
            ("header", b"DXBC"),
            ("directory", shader()[:32]),
            ("chunk offset", shader()[:36]),
            ("no shader", shader(tag=b"RDEF")),
            ("chunk size", shader()[:-1]),
            ("shader length", shader()[:-4] + bytes(4)),
            ("instruction length", shader(0)),
            ("instruction length", shader(53, 0)),
            ("instruction length", shader(53, 3)),
            ("custom data length", shader(53)),
            ("constant vector", shader((3 << 11) | 53, 3, 1)),
            ("truncated immediate", shader(2 << 24, 0x4002, 1 << 24)),
        ]:
            with self.subTest(message=message, data=data):
                self.path.write_bytes(data)
                with self.assertRaisesRegex(ValueError, f"sample.dxbc.*{message}"):
                    dxbc.constants(self.path)

    def test_disassembler_failure_reports_the_source_and_hresult(self):
        self.path.write_bytes(shader())
        with patch.object(fx.C, "WinDLL", create=True) as dll:
            disassemble = dll.return_value.D3DDisassemble
            disassemble.return_value = -1
            with self.assertRaisesRegex(ValueError, "sample.dxbc.*HRESULT"):
                fx.disassemble(self.path)
            disassemble.assert_called_once()

    def test_particle_operands_use_the_bound_input_and_preserve_modifiers(self):
        self.path.write_bytes(shader(3 << 24, 0x4001, 0x3f800001))
        asm = self.path.with_suffix(".asm")
        asm.write_text(
            "// Input signature:\n// TEXCOORD 0 xy 1 NONE float\n"
            "// Output signature:\n// SV_Position 0 xyzw 0 POS float\n"
            "vs_4_0\nmov r0.x, l(1.000000)\nmad o0, v1.xyxx, -|cb2[4].wwww|, icb[r0.x + 2].xyzw\nret\n"
        )
        vertex = fx.ParticlePort({"path": self.path, "asm": asm}, "vs")
        vertex.vertex_fields("vertex.texcoord[0] = code.texcoord;")
        program = vertex.translate()
        self.assertIn("1.0000001192092896", program)
        self.assertIn("input.uv", program)
        self.assertIn("-(abs((frame.scene.game_time).wwww))", program)
        self.assertIn("original_icb[i32(bitcast<u32>(r0.x)) + 2]", program)
        self.assertIn("o0 = fma(", program)

class ConstantBindings(unittest.TestCase):
    @staticmethod
    def stage(cb, offset, width):
        return SimpleNamespace(text=(
            f"// Material cbuffer NA NA cb{cb}\n// cbuffer Material\n// {{\n"
            f"//   float{width} tint; // Offset: {offset} Size: {width * 4}\n"
            "//   float4 skipped; // Offset: 0 Size: 16 [unused]\n// }\n"
        ))

    def test_particle_regions_use_component_offsets_and_ignore_unused_declarations(self):
        vertex = self.stage(1, 46 * 16 + 8, 2)
        pixel = self.stage(2, 7 * 16, 4)
        self.assertEqual(fx.material_constants(
            "tint = material.color; skipped = material.unused;",
            (vertex, vertex, pixel), "fire",
        ), [
            {"offset": 2, "width": 2, "name": "color"},
            {"offset": 60, "width": 4, "name": "color"},
        ])

    def test_partial_or_out_of_bounds_constants_fail_in_the_exporter(self):
        for cb, offset in [(1, 46 * 16 - 4), (2, 3), (2, 7 * 16 + 4), (3, 0)]:
            with self.subTest(cb=cb, offset=offset), self.assertRaisesRegex(ValueError, "tint"):
                fx.material_constants("tint = material.color;", [self.stage(cb, offset, 4)], "fire")


if __name__ == "__main__":
    unittest.main()
