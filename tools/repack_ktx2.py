"""Recontainer staged DDS textures with libktx; never decode or recompress texels."""
import argparse
import ctypes as c
import json
import os
import re
import struct
from pathlib import Path
from tempfile import NamedTemporaryFile


class CreateInfo(c.Structure):
    _fields_ = [("glInternalformat", c.c_uint32), ("vkFormat", c.c_uint32),
                ("pDfd", c.c_void_p)] + [(name, c.c_uint32) for name in
                ("baseWidth", "baseHeight", "baseDepth", "numDimensions",
                 "numLevels", "numLayers", "numFaces")] + [
                ("isArray", c.c_bool), ("generateMipmaps", c.c_bool)]


# Vulkan format, block width, bytes per block
FORMATS = {
    28: (37, 1, 4), 29: (43, 1, 4), 49: (16, 1, 2), 61: (9, 1, 1),
    # Bevy loads legacy DDS A8 as R8Unorm.
    65: (9, 1, 1),
    10: (97, 1, 8), 2: (109, 1, 16), 41: (100, 1, 4),
    71: (133, 4, 8), 72: (134, 4, 8),
    74: (135, 4, 16), 75: (136, 4, 16),
    77: (137, 4, 16), 78: (138, 4, 16),
    80: (139, 4, 8), 81: (140, 4, 8),
    83: (141, 4, 16), 84: (142, 4, 16),
    87: (44, 1, 4), 91: (50, 1, 4),
    95: (143, 4, 16), 96: (144, 4, 16),
    98: (145, 4, 16), 99: (146, 4, 16),
}
FOURCC = {b"DXT1": 71, b"DXT3": 74, b"DXT5": 77,
          b"ATI1": 80, b"BC4U": 80, b"BC4S": 81,
          b"ATI2": 83, b"BC5U": 83, b"BC5S": 84}


def dds(data):
    if len(data) < 128 or data[:4] != b"DDS " or struct.unpack_from("<I", data, 4)[0] != 124:
        raise ValueError("Invalid DDS header")
    height, width = struct.unpack_from("<2I", data, 12)
    depth = max(1, struct.unpack_from("<I", data, 24)[0])
    levels = max(1, struct.unpack_from("<I", data, 28)[0])
    caps2 = struct.unpack_from("<I", data, 112)[0]
    faces, layers, header = (6 if caps2 & 0x200 else 1), 1, 128
    is_array = False
    fourcc = data[84:88]
    dimensions = 3 if caps2 & 0x200000 or depth > 1 else 2
    if fourcc == b"DX10":
        if len(data) < 148:
            raise ValueError("Incomplete DDS DX10 header")
        fmt, dimension, misc, layers, alpha = struct.unpack_from("<5I", data, 128)
        if dimension not in (2, 3, 4) or not layers or alpha & 7 not in (0, 1):
            raise ValueError("Unsupported DDS dimensions or alpha mode")
        dimensions = dimension - 1
        faces, header, is_array = (6 if misc & 4 else 1), 148, layers > 1
    elif fourcc in FOURCC:
        fmt = FOURCC[fourcc]
    else:
        bits, red, green, blue, alpha = struct.unpack_from("<5I", data, 88)
        masks = (bits, red, green, blue, alpha)
        fmt = {(32, 255, 65280, 16711680, 4278190080): 28,
               (32, 16711680, 65280, 255, 4278190080): 87,
               (8, 255, 0, 0, 0): 61, (8, 0, 0, 0, 255): 65}.get(masks)
    if fmt not in FORMATS or not width or not height:
        raise ValueError(f"Unsupported DDS format: {fourcc!r}, DXGI {fmt}")
    if levels > max(width, height, depth).bit_length():
        raise ValueError("Excess DDS mip levels")
    if faces == 6 and fourcc != b"DX10" and caps2 & 0xFC00 != 0xFC00:
        raise ValueError("Incomplete DDS cubemap")
    vk, block, size = FORMATS[fmt]
    if dimensions == 1 and block != 1:
        raise ValueError("KTX2 requires a height for block-compressed textures")
    if ((dimensions == 1 and height != 1) or (dimensions != 3 and depth != 1)
            or (dimensions == 3 and is_array)
            or (faces == 6 and (dimensions != 2 or width != height))):
        raise ValueError("Inconsistent DDS texture dimensions")
    info = CreateInfo(0, vk, None, width, height, depth, dimensions,
                      levels, layers, faces, is_array, False)
    # Faces and layers share one mip shape. Reject bad counts and missing bytes
    # before expanding the table or calling libktx.
    lengths = []
    for level in range(levels):
        w, h, d = (max(1, value >> level) for value in (width, height, depth))
        lengths.append(((w + block - 1) // block) * ((h + block - 1) // block) * d * size)
    expected = header + layers * faces * sum(lengths)
    if expected != len(data):
        raise ValueError(f"DDS payload size mismatch: {expected} != {len(data)}")
    images = []
    offset = header
    for layer in range(layers):
        for face in range(faces):
            for level, length in enumerate(lengths):
                images.append((level, layer, face, data[offset:offset + length]))
                offset += length
    return info, images


class Ktx:
    def __init__(self, library):
        self.dll = c.CDLL(str(library.resolve()))
        for name, args, result in (
            ("ktxTexture2_Create", [c.POINTER(CreateInfo), c.c_int, c.POINTER(c.c_void_p)], c.c_int),
            ("ktxTexture_GetData", [c.c_void_p], c.c_void_p),
            ("ktxTexture_GetDataSize", [c.c_void_p], c.c_size_t),
            ("ktxTexture2_GetImageOffset", [c.c_void_p, c.c_uint32, c.c_uint32, c.c_uint32, c.POINTER(c.c_size_t)], c.c_int),
            ("ktxTexture2_WriteToNamedFile", [c.c_void_p, c.c_char_p], c.c_int),
            ("ktxTexture2_Destroy", [c.c_void_p], None),
        ):
            function = getattr(self.dll, name)
            function.argtypes, function.restype = args, result

    def write(self, info, images, destination):
        texture = c.c_void_p()
        check(self.dll.ktxTexture2_Create(c.byref(info), 1, c.byref(texture)))
        try:
            base = self.dll.ktxTexture_GetData(texture)
            if not base:
                raise ValueError("libktx returned no image storage")
            capacity = self.dll.ktxTexture_GetDataSize(texture)
            for level, layer, face, payload in images:
                offset = c.c_size_t()
                check(self.dll.ktxTexture2_GetImageOffset(texture, level, layer, face, c.byref(offset)))
                if offset.value + len(payload) > capacity:
                    raise ValueError("KTX image exceeds allocated storage")
                c.memmove(base + offset.value, payload, len(payload))
            check(self.dll.ktxTexture2_WriteToNamedFile(texture, os.fsencode(destination)))
        finally:
            self.dll.ktxTexture2_Destroy(texture)


def check(code):
    if code:
        raise ValueError(f"libktx error {code}")


def verify(output, info, images):
    index_end = 80 + info.numLevels * 24
    if len(output) < index_end:
        raise ValueError("Truncated KTX2 header or level index")
    header = struct.unpack_from("<9I", output, 12)
    type_size = {97: 2, 109: 4, 100: 4}.get(info.vkFormat, 1)
    expected = (info.vkFormat, type_size, info.baseWidth,
                info.baseHeight if info.numDimensions >= 2 else 0,
                info.baseDepth if info.numDimensions == 3 else 0,
                info.numLayers if info.isArray else 0, info.numFaces, info.numLevels, 0)
    if output[:12] != b"\xabKTX 20\xbb\r\n\x1a\n" or header != expected:
        raise ValueError("KTX dimensions/format changed")
    dfd, size, keys, key_size, global_data, global_size = struct.unpack_from("<4I2Q", output, 48)
    if (dfd != index_end or size < 28 or dfd + size > len(output)
            or struct.unpack_from("<I", output, dfd)[0] != size
            or keys != (dfd + size if key_size else 0) or global_data or global_size):
        raise ValueError("Invalid KTX2 metadata ranges")
    # KTX stores the smallest level first. Walk the index from the largest
    # level down, checking each range before comparing its separate faces.
    minimum = dfd + size + key_size
    limit = len(output)
    mips = [[] for _ in range(info.numLevels)]
    for level, _, _, payload in images:
        mips[level].append(payload)
    for level, parts in enumerate(mips):
        offset, length, raw_length = struct.unpack_from("<3Q", output, 80 + level * 24)
        end = offset + length
        if not length or length != raw_length or offset < minimum or end > limit:
            raise ValueError(f"Invalid KTX mip {level} range")
        limit = offset
        for payload in parts:
            if not output.startswith(payload, offset, end):
                raise ValueError(f"KTX mip {level} bytes changed")
            offset += len(payload)
        if offset != end:
            raise ValueError(f"KTX mip {level} length changed")


def repack(library, data, destination):
    """Publish a complete verified texture, preserving the last good file on failure."""
    info, images = dds(data)
    total = sum(len(payload) for _, _, _, payload in images)
    if destination.is_file():
        try:
            verify(destination.read_bytes(), info, images)
            return total
        except ValueError:
            pass  # Stale or partial cache entry.
    with NamedTemporaryFile(dir=destination.parent, suffix=".ktx2.tmp", delete=False) as temp:
        temporary = Path(temp.name)
    try:
        library.write(info, images, temporary)
        verify(temporary.read_bytes(), info, images)
        os.replace(temporary, destination)
    finally:
        temporary.unlink(missing_ok=True)
    return total


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--library", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    library = Ktx(args.library)
    count = total = 0
    for source in sorted((args.assets / "images").glob("*.dds")):
        try:
            total += repack(library, source.read_bytes(), source.with_suffix(".ktx2"))
            count += 1
            if count % 500 == 0:
                print(f"Verified {count} KTX2 textures", flush=True)
        except Exception as error:
            raise RuntimeError(f"{source}: {error}") from error
    if not count:
        raise ValueError("No staged DDS textures")
    definition = args.assets / "game.json"
    original = definition.read_text(encoding="utf-8")
    text = re.sub(r'("path"\s*:\s*"images/[^"\n]*)\.dds"', r'\1.ktx2"', original)
    document = json.loads(text)
    for image in document.get("content", {}).get("ui_assets", []):
        if not (args.assets / image["path"]).is_file():
            raise ValueError(f"Missing runtime image: {image['path']}")
    if text != original:
        definition.write_text(text, encoding="utf-8")
    args.report.write_text(json.dumps({"textures": count, "verified_payload_bytes": total,
                                      "recompressed": 0}, indent=2) + "\n", encoding="utf-8")
    print(f"Verified {count} KTX2 textures; {total} payload bytes unchanged")


if __name__ == "__main__":
    main()
