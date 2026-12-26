import unittest

from repack_ktx2 import CreateInfo, verify


class TextureCache(unittest.TestCase):
    def test_truncated_metadata_is_a_recoverable_cache_miss(self):
        info = CreateInfo(0, 37, None, 1, 1, 1, 2, 1, 1, 1, False, False)
        header = bytes.fromhex(
            "ab4b5458203230bb0d0a1a0a 25000000 01000000 01000000 01000000 "
            "00000000 00000000 01000000 01000000 00000000"
        )
        for data in (b"", header, header + bytes(55)):
            with self.subTest(size=len(data)), self.assertRaises(ValueError):
                verify(data, info, [(0, 0, 0, bytes(4))])
