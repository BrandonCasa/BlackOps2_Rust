"""A flat collision mesh and objective sites for headless BRP checks."""

import json
import struct
from pathlib import Path
from tempfile import mkdtemp


def build_arena(log_dir, zone):
    # Use an isolated asset root. Never read or overwrite an installed map.
    root = Path(mkdtemp(prefix="arena-", dir=log_dir)).resolve()
    level = root / "levels" / zone
    level.mkdir(parents=True)
    floor = -1.5
    (level / "collision.bin").write_bytes(struct.pack(
        "<4s4I12f6I", b"MPC1", 1, 1, 4, 2,
        -100, floor, -100, -100, floor, 100, 100, floor, 100, 100, floor, -100,
        0, 1, 2, 2, 3, 0))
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
    return root
