import struct
import sys
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from native_images import _sources, native_lzo, stage_source_images

TOOLS = Path(__file__).resolve().parents[1] / "target/tools"
SDK = next((p for p in TOOLS.glob("open-fastfile-*") if p.is_dir()), None)


class ImageBlocks(unittest.TestCase):
    def test_codec_restores_sdk_on_failure_and_enforces_output_limit(self):
        original = SimpleNamespace(LzoError=ValueError)
        ipak = SimpleNamespace(lzo=original)

        def reject(piece, header, limit):
            self.assertEqual((piece, header, limit), (b"broken", False, 1 << 20))
            raise RuntimeError("overrun")

        codec = SimpleNamespace(decompress=reject, error=RuntimeError)
        with patch.dict(sys.modules, {"lzo": codec}):
            with self.assertRaisesRegex(ValueError, "overrun"), native_lzo(ipak):
                ipak.lzo.decompress(b"broken")
        self.assertIs(ipak.lzo, original)

    @unittest.skipUnless(SDK and find_spec("lzo"), "Staged SDK and python-lzo required")
    def test_stream_matches_sdk_for_all_mips_and_faces_one_image_at_a_time(self):
        from benchmark_images import make_pack, zone

        with tempfile.TemporaryDirectory() as tmp, patch.object(sys, "path", [str(SDK), *sys.path]):
            from scripts.cod.t6 import ipak

            original = ipak.lzo
            make_pack(Path(tmp))
            walks = [zone(Path(tmp), "test")]
            with patch.dict(sys.modules, {"lzo": None}):
                expected, _, _ = _sources(walks)
            self.assertTrue(any(item["faces"] == 6 and item["mips"] > 1 for item in expected))
            with patch.object(ipak.Packs, "iwi", autospec=True, side_effect=ipak.Packs.iwi) as read:
                images, _, _ = _sources(walks, stream=True)
                self.assertEqual(read.call_count, 0)
                for i, (want, actual) in enumerate(zip(expected, images, strict=True), 1):
                    self.assertEqual(read.call_count, i)
                    self.assertIs(ipak.lzo, original)
                    self.assertEqual(actual, want)


@unittest.skipUnless(find_spec("PIL"), "Pillow required by the image exporter")
class NativeImages(unittest.TestCase):
    @unittest.skipUnless(SDK, "Staged SDK required")
    def test_preview_uses_selected_loading_material_only(self):
        from PIL import Image
        from mp_maps import preview

        with tempfile.TemporaryDirectory() as tmp, patch.object(sys, "path", [str(SDK), *sys.path]):
            from scripts.cod.t6.dumpers.image import LOADDEF, NOMIPMAPS

            class ImageRecord(dict):
                def captured(self, key):
                    return LOADDEF.pack(1, NOMIPMAPS, 28, 4) + bytes([11, 22, 33, 255])

            records = {
                "material": [SimpleNamespace(name="loadscreen_" + name,
                                             record=dict(textureTable=[dict(image=image)], textureCount=1))
                             for name, image in (("mp_raid", "art"), ("mp_carrier", "unused"))],
                "image": [SimpleNamespace(name="art", record=ImageRecord(width=1, height=1)),
                          SimpleNamespace(name="unused", record=None)],
            }
            with patch("mp_maps.shared_layers", return_value=[SimpleNamespace(by_type=records.get)]):
                preview(Path(tmp) / "mp_raid.ff", Path(tmp))
            with Image.open(Path(tmp) / "preview.png") as result:
                self.assertEqual(result.size, (1280, 720))
                self.assertEqual(result.getpixel((0, 0)), (11, 22, 33, 255))

    @unittest.skipUnless(SDK, "Staged SDK required")
    def test_concrete_image_overrides_skip_reference_records(self):
        with patch.object(sys, "path", [str(SDK), *sys.path]):
            from scripts.cod.t6.dumpers.image import LOADDEF, NOMIPMAPS

            def zone(name, path, pixels):
                class Record(dict):
                    def captured(self, key):
                        return LOADDEF.pack(1, NOMIPMAPS, 28, len(pixels)) + pixels

                record = Record(streamedPartCount=0, width=1, height=1)
                asset = SimpleNamespace(name=name, record=record)
                return SimpleNamespace(path=path, by_type=lambda kind: [asset])

            walks = [zone("mark", "common", b"base"), zone("mark", "patch", b"last"),
                     zone(",mark", "map", b"skip")]
            images, zones, missing = _sources(walks)
            self.assertEqual(zones, ["common", "patch", "map"])
            self.assertEqual(missing, [])
            self.assertEqual([(s["name"], s["pixels"]) for s in images], [("mark", b"last")])
            self.assertEqual(_sources(walks, names={"unrelated"})[0], [])
            selected, _, _ = _sources(walks, names={"mark"})
            self.assertEqual(selected, images)

    def test_restage_recovers_a_partial_dds_without_weakening_source_checks(self):
        header = bytearray(148)
        header[:4] = b"DDS "
        struct.pack_into("<II", header, 12, 4, 4)
        header[84:88] = b"DX10"
        struct.pack_into("<I", header, 128, 71)
        pixels = bytes(range(8))
        source = dict(name="panel", width=4, height=4, mips=1, faces=1, format=71,
                      pixels=pixels, dds=bytes(header) + pixels)
        with tempfile.TemporaryDirectory() as tmp, patch("native_images._sources", return_value=([source], [], [])):
            path = Path(tmp) / "images/panel.dds"
            path.parent.mkdir()
            path.write_bytes(header[:132])
            audit = stage_source_images([], tmp, write=False)["images"][0]
            self.assertFalse(audit["payload_verified"])
            self.assertIn("Incomplete", audit["before_error"])
            self.assertEqual(path.read_bytes(), header[:132])
            staged = stage_source_images([], tmp)["images"][0]
            self.assertTrue(staged["payload_verified"])
            self.assertEqual(path.read_bytes(), source["dds"])
            original = path.read_bytes()
            with patch.object(Path, "read_bytes", return_value=original) as read:
                unchanged = stage_source_images([], tmp)["images"][0]
            self.assertEqual(read.call_count, 1)
            self.assertFalse(unchanged["dds_changed"])
            self.assertTrue(unchanged["payload_verified"])
            source["dds"] = b"bad"
            with self.assertRaisesRegex(ValueError, "Invalid DDS"):
                stage_source_images([], tmp)
