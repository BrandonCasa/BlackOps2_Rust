"""A flat collision mesh and objective sites for headless BRP checks."""

import json
import shutil
import struct
from pathlib import Path
from tempfile import mkdtemp


TRIANGLES = struct.pack("<6I", 0, 1, 2, 2, 3, 0)


def _floor(y, size):
    return struct.pack("<12f", -size, y, -size, -size, y, size, size, y, size, size, y, -size)


def build_arena(log_dir, zone, *, survival=False):
    # Use an isolated asset root. Never read or overwrite an installed map.
    root = Path(mkdtemp(prefix="arena-", dir=log_dir)).resolve()
    level = root / "levels" / zone
    level.mkdir(parents=True)
    floor = -1.5
    header = struct.pack("<4s4I", b"MPC1", 1, 1, 4, 2)
    (level / "collision.bin").write_bytes(header + _floor(floor, 100) + TRIANGLES)
    (level / "pathdata.json").write_text(json.dumps({"nodes": [
        {"index": 0, "type": 1, "origin": [0, 0, -59], "spawnflags": 0, "animscript": "", "links": []}
    ]}), encoding="utf-8")

    # Match the approach lanes and contested positions exercised in modes.py.
    sites = [
        ("dom_a", -10, -6), ("dom_b", 0, -6), ("dom_c", 10, -6),
        ("hill", .5, 9.5), ("hill", -19, -12), ("hq", -1, -3), ("hq", 10, -6),
        ("ctf_0", -10, -6), ("ctf_1", 10, -6),
        ("bomb_a", 22.5, -14.5), ("bomb_b", 10, -6), ("sd_bomb", -10, -6),
        ("dem_a", 0, 1), ("dem_b", 22.5, -14.5), ("dem_overtime", 5, -6),
    ]
    height = floor + .03
    match = {
        "map": zone,
        "spawns": [{"kind": "mp_tdm_spawn", "position": [x, height, z], "yaw": 0.}
                   for x in (-12, 0, 12) for z in (-12, 0, 12)],
        "objectives": [{"kind": kind, "position": [x, height, z]} for kind, x, z in sites],
    }
    (level / "match.json").write_text(json.dumps(match), encoding="utf-8")
    if survival:
        _survival(root)
    return root


def _survival(root):
    # Keep the actual starter loadout, round rules, prices and door connections.
    # The flat arena has no imported brushes or navigation graph.
    source = Path(__file__).resolve().parents[2] / "gameplay/origins"
    game = json.loads((source / "game.json").read_bytes())
    for key in ("entity_metadata", "brush_hulls", "navigation_metadata"):
        game.pop(key, None)
    game["content"].update(navigation_nodes=[], navigation_links=[])
    x, y, z = game["spawn"]
    game["spawn_points"] = [[x + dx, y, z + dz] for dx, dz in ((0, -12), (12, 0), (0, 12), (-12, 0))]
    (root / "game.json").write_text(json.dumps(game), encoding="utf-8")
    shutil.copyfile(source / "weapons.json", root / "weapons.json")
    # No per-install overrides of the checked-in weapon definitions.
    (root / "source-weapons.json").write_text("{}", encoding="utf-8")
    (root / "collision-bevy.glb").write_bytes(_survival_floor(y - .03))


def _survival_floor(y):
    # Survival reads GLB instead of MPC1. Each vertex carries a surface ID.
    size = 256
    data = _floor(y, size) + struct.pack("<4f", 0, 0, 0, 0) + TRIANGLES
    document = {
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": len(data)}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 48},
            {"buffer": 0, "byteOffset": 48, "byteLength": 16},
            {"buffer": 0, "byteOffset": 64, "byteLength": len(TRIANGLES)},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3",
             "min": [-size, y, -size], "max": [size, y, size]},
            {"bufferView": 1, "componentType": 5126, "count": 4, "type": "SCALAR"},
            {"bufferView": 2, "componentType": 5125, "count": 6, "type": "SCALAR"},
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "_SURFACE": 1}, "indices": 2}]}],
        "nodes": [{"mesh": 0, "extras": {"group": "soup"}}],
    }
    metadata = json.dumps(document).encode("utf-8")
    metadata += b" " * (-len(metadata) % 4)
    chunks = struct.pack("<I4s", len(metadata), b"JSON") + metadata + struct.pack("<I4s", len(data), b"BIN\0") + data
    return struct.pack("<4sII", b"glTF", 2, 12 + len(chunks)) + chunks
