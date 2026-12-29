import struct
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock

from repack_ktx2 import CreateInfo, repack, verify


class TextureCache(unittest.TestCase):
    def test_truncated_metadata_is_a_recoverable_cache_miss(self):
        info = CreateInfo(0, 37, None, 1, 1, 1, 2, 1, 1, 1, False, False)
        header = rgba_file()[:48]
        for data in (b"", header, header + bytes(55)):
            with self.subTest(size=len(data)), self.assertRaises(ValueError):
                verify(data, info, [(0, 0, 0, bytes(4))])

    def test_declared_mip_range_cannot_include_metadata_or_run_past_eof(self):
        info = CreateInfo(0, 37, None, 1, 1, 1, 2, 1, 1, 1, False, False)
        images = [(0, 0, 0, bytes(4))]
        valid = rgba_file()
        verify(valid, info, images)
        for location, value in ((80, 28), (80, len(valid)), (48, len(valid)), (52, 0)):
            damaged = bytearray(valid)
            struct.pack_into("<I", damaged, location, value)
            with self.subTest(field=location, value=value), self.assertRaises(ValueError):
                verify(damaged, info, images)
        damaged = bytearray(valid)
        struct.pack_into("<QQ", damaged, 88, 999, 999)
        with self.assertRaises(ValueError):
            verify(damaged, info, images)

    def test_only_publish_verified_mips_and_reuse_complete_files(self):
        data = bytearray(148)
        struct.pack_into("<4s7I", data, 0, b"DDS ", 124, 0, 1, 1, 0, 1, 1)
        struct.pack_into("<II4s", data, 76, 32, 4, b"DX10")
        struct.pack_into("<5I", data, 128, 28, 3, 0, 1, 0)
        source = bytes(data) + bytes(4)
        with TemporaryDirectory() as folder:
            path = Path(folder) / "color.ktx2"
            path.write_bytes(b"previous")
            library = Mock()
            library.write.side_effect = lambda info, images, tmp: tmp.write_bytes(rgba_file()[:-1])
            with self.assertRaises(ValueError):
                repack(library, source, path)
            self.assertEqual(path.read_bytes(), b"previous")
            self.assertEqual(list(Path(folder).iterdir()), [path])

            library.write.side_effect = lambda info, images, tmp: tmp.write_bytes(rgba_file())
            self.assertEqual(repack(library, source, path), 4)
            self.assertEqual(path.read_bytes(), rgba_file())
            library.write.reset_mock()
            self.assertEqual(repack(library, source, path), 4)
            library.write.assert_not_called()
            with self.assertRaises(ValueError):
                repack(library, source[:-1] + b"x", path)
            self.assertEqual(path.read_bytes(), rgba_file())
            self.assertEqual(list(Path(folder).iterdir()), [path])


def rgba_file():
    # A single transparent pixel with the standard uncompressed RGBA8 descriptor.
    header = bytes.fromhex("ab4b5458203230bb0d0a1a0a") + struct.pack("<9I", 37, 1, 1, 1, 0, 0, 1, 1, 0)
    descriptor = bytes.fromhex(
        "5c000000 00000000 02005800 01010100 00000000 04000000 00000000 "
        "00000700 00000000 00000000 ff000000 08000701 00000000 00000000 ff000000 "
        "10000702 00000000 00000000 ff000000 1800070f 00000000 00000000 ff000000"
    )
    index = struct.pack("<4I5Q", 104, len(descriptor), 0, 0, 0, 0, 196, 4, 4)
    return header + index + descriptor + bytes(4)
