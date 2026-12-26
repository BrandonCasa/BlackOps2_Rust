import struct
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

from native_images import stage_source_images


@unittest.skipUnless(find_spec("PIL"), "Pillow required by the image exporter")
class NativeImages(unittest.TestCase):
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
