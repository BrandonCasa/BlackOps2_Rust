import struct
import unittest

from repack_ktx2 import dds


def texture(dimension, height=1, depth=1, layers=1, cube=False):
    data = bytearray(148)
    struct.pack_into("<4s7I", data, 0, b"DDS ", 124, 0, height, 2, 0, depth, 1)
    struct.pack_into("<II4s", data, 76, 32, 4, b"DX10")
    struct.pack_into("<5I", data, 128, 28, dimension, 4 if cube else 0, layers, 0)
    return bytes(data) + bytes(8 * height * depth * layers * (6 if cube else 1))


class DdsDimensions(unittest.TestCase):
    def test_dx10_dimension_is_preserved_even_for_single_rows_and_slices(self):
        for dimension in (2, 3, 4):
            info, _ = dds(texture(dimension))
            self.assertEqual(info.numDimensions, dimension - 1)

    def test_incompatible_shapes_are_rejected_before_native_allocation(self):
        for data in (texture(2, height=2), texture(3, depth=2), texture(4, layers=2),
                     texture(3, cube=True), texture(4, height=2, cube=True)):
            with self.subTest(header=data[:148]), self.assertRaises(ValueError):
                dds(data)

    def test_truncated_dx10_and_excess_mips_fail_before_native_allocation(self):
        data = texture(3)
        for size in (128, 129, 147):
            with self.subTest(size=size), self.assertRaisesRegex(ValueError, "DX10"):
                dds(data[:size])
        too_many = bytearray(data + bytes(8))
        struct.pack_into("<I", too_many, 28, 3)  # A 2x1 image has at most two levels.
        with self.assertRaisesRegex(ValueError, "mip"):
            dds(too_many)

    def test_array_cubemap_preserves_face_major_mip_order(self):
        header = bytearray(texture(3, height=2, layers=2, cube=True)[:148])
        struct.pack_into("<I", header, 28, 2)
        images = [(level, layer, face, bytes([layer, face, level, 255]) * (4 if level == 0 else 1))
                  for layer in range(2) for face in range(6) for level in range(2)]
        source = bytes(header) + b"".join(payload for _, _, _, payload in images)
        info, actual = dds(source)
        self.assertEqual(actual, images)
        self.assertEqual((info.numLayers, info.numFaces, info.numLevels), (2, 6, 2))
        for damaged in (source[:-1], source + b"x"):
            with self.subTest(size=len(damaged)), self.assertRaisesRegex(ValueError, "payload size"):
                dds(damaged)

    def test_compressed_textures_need_a_2d_or_3d_ktx_image(self):
        bc1 = bytearray(texture(2))
        struct.pack_into("<I", bc1, 128, 71)
        with self.assertRaisesRegex(ValueError, "compressed"):
            dds(bytes(bc1))
        struct.pack_into("<I", bc1, 132, 3)  # A single-row 2D image is valid.
        info, images = dds(bytes(bc1))
        self.assertEqual((info.numDimensions, info.baseHeight, info.vkFormat), (2, 1, 133))
        self.assertEqual(images, [(0, 0, 0, bytes(8))])
