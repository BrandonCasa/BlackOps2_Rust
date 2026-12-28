import struct
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from native_images import _sources, stage_source_images


@unittest.skipUnless(find_spec("PIL"), "Pillow required by the image exporter")
class NativeImages(unittest.TestCase):
    def test_concrete_image_overrides_skip_reference_records(self):
        import sys

        tools = Path(__file__).resolve().parents[1] / "target/tools"
        external = next((p for p in tools.glob("open-fastfile-*") if p.is_dir()), None)
        if not external:
            self.skipTest("Staged SDK required")
        with patch.object(sys, "path", [str(external), *sys.path]):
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
            source["dds"] = b"bad"
            with self.assertRaisesRegex(ValueError, "Invalid DDS"):
                stage_source_images([], tmp)
