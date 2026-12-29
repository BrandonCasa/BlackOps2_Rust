"""Shared binary format for multiplayer map and prop collision groups."""
import math
import struct
import sys
from array import array


def _little_endian(data, code):
    """Borrow the raw buffer on native little-endian hosts."""
    if sys.byteorder == "little":
        return data.cast(code)
    values = array(code)
    values.frombytes(data)
    values.byteswap()
    return values


def attribute(doc, binary, index, usage):
    """Read the collision GLB's flat accessors without boxing millions of vertices."""
    if not 0 <= index < len(doc["accessors"]):
        raise ValueError(f"Missing {usage} accessor {index}")
    field = doc["accessors"][index]
    if not 0 <= field["bufferView"] < len(doc["bufferViews"]):
        raise ValueError(f"Missing buffer view for {usage} accessor {index}")
    view = doc["bufferViews"][field["bufferView"]]
    kind = field["type"], field["componentType"]
    if usage == "POSITION":
        if kind != ("VEC3", 5126):
            raise ValueError("Expected float32 collision positions")
        size, code = 12, "B"  # MPC1 uses the same little-endian xyz records.
    elif usage == "_SURFACE" and kind == ("SCALAR", 5126):
        size, code = 4, "f"
    else:
        if kind[0] != "SCALAR" or kind[1] not in (5121, 5123, 5125):
            raise ValueError("Expected unsigned collision IDs")
        size, code = {5121: (1, "B"), 5123: (2, "H"), 5125: (4, "I")}[kind[1]]
    stride = view.get("byteStride", size)
    offset, length = view.get("byteOffset", 0), view["byteLength"]
    first, count = field.get("byteOffset", 0), field["count"]
    end = first + (count - 1) * stride + size
    if (min(first, offset) < 0 or count <= 0 or stride < size or end > length
            or offset + length > len(binary) or view.get("buffer", 0) != 0):
        raise ValueError(f"Invalid collision accessor {index}")
    data = memoryview(binary)[offset + first:offset + end]
    if stride != size:
        packed = bytearray()
        for i in range(0, len(data), stride):
            packed.extend(data[i:i + size])
        data = memoryview(packed)
    return _little_endian(data, code)


def write_group(output, contents, vertices, indices):
    # Map vertices are already packed xyz bytes. Prop vertices are native floats.
    size = memoryview(vertices).nbytes
    if size < 36 or size % 12 or not indices or len(indices) % 3:
        raise ValueError("Invalid collision group dimensions")
    output.write(struct.pack("<III", contents, size // 12, len(indices) // 3))
    for block in (vertices, indices):
        if sys.byteorder != "little" and isinstance(block, array):
            block = block[:]
            block.byteswap()
        output.write(block)


def check_collision(data, restrictions):
    if len(data) < 8:
        raise ValueError("Truncated collision header")
    data = memoryview(data)
    magic, groups = struct.unpack_from("<4sI", data)
    if magic != b"MPC1" or not groups or any(not 0 <= int(i) < groups for i in restrictions):
        raise ValueError("Wrong collision header or mode group")
    offset = 8
    count = 0
    for group in range(groups):
        if offset + 12 > len(data):
            raise ValueError(f"Invalid collision size in group {group}")
        _, vertices, triangles = struct.unpack_from("<III", data, offset)
        offset += 12
        if not triangles or vertices < 3 or offset + 12 * (vertices + triangles) > len(data):
            raise ValueError(f"Invalid collision size in group {group}")
        if not all(map(math.isfinite, _little_endian(data[offset:offset + 12 * vertices], "f"))):
            raise ValueError(f"Invalid collision position in group {group}")
        offset += 12 * vertices
        if max(_little_endian(data[offset:offset + 12 * triangles], "I")) >= vertices:
            raise ValueError(f"Invalid collision index in group {group}")
        count += triangles
        offset += 12 * triangles
    if offset != len(data):
        raise ValueError("Unexpected trailing collision data")
    return count
