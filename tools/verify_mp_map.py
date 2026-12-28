"""Refuse incomplete multiplayer levels before publishing them to the runtime."""
import argparse
import json
import math
import struct
from pathlib import Path

from mp_maps import MAPS
from track_map_shaders import check as check_shaders


def check_collision(data, restrictions):
    magic, groups = struct.unpack_from("<4sI", data)
    if magic != b"MPC1" or not groups or any(not 0 <= int(i) < groups for i in restrictions):
        raise ValueError("Wrong collision header or mode group")
    offset = 8
    count = 0
    for group in range(groups):
        _, vertices, triangles = struct.unpack_from("<III", data, offset)
        offset += 12
        if not triangles or vertices < 3 or offset + 12 * (vertices + triangles) > len(data):
            raise ValueError(f"Invalid collision size in group {group}")
        if not all(math.isfinite(x) for x in struct.unpack_from(f"<{3 * vertices}f", data, offset)):
            raise ValueError(f"Invalid collision position in group {group}")
        offset += 12 * vertices
        if max(struct.unpack_from(f"<{3 * triangles}I", data, offset)) >= vertices:
            raise ValueError(f"Invalid collision index in group {group}")
        count += triangles
        offset += 12 * triangles
    if offset != len(data):
        raise ValueError("Unexpected trailing collision data")
    return count


def verify(name, assets, reports):
    def read(filename):
        return json.loads((assets / filename).read_bytes())

    world, game = read("world.json"), read("match.json")
    if world["baseName"] != name or game["map"] != name:
        raise ValueError(f"Expected {name} world and gameplay data")
    if {row["model"] for row in world["staticModels"]} != world["modelGeometry"].keys():
        raise ValueError("Incomplete static prop geometry")
    files = {world[key] for key in ("vertexFile", "indexFile", "vertexDataFile0", "vertexDataFile1",
                                    "modelVertexLightingFile", "lightGridCoefficientsFile")}
    files.update(("preview.png", "minimap.png", f"vision/{name}.vision", f"images/{name}_lut_win.ktx2", "world_visibility.json",
                  "model_export/" + world["sky"]["model"] + ".native_model"))
    files.update(s["materialFile"] for s in world["surfaces"])
    for model in world["modelGeometry"].values():
        files.update((model["vertexFile"], model["indexFile"]))
        files.update(s["materialFile"] for lod in model["lods"] for s in lod["surfaces"])
    missing = [file for file in files if not (assets / file).is_file()]
    if missing:
        raise ValueError(f"Missing world inputs {sorted(missing)}")
    rendered = {int(part["source"]["model"][1:]) for part in read("environment.json")["brush_entities"]}
    visible = {i for i, m in enumerate(world["models"]) if i and m["surfaceCount"]}
    if visible != rendered:
        raise ValueError(f"Unbound brush geometry {sorted(visible ^ rendered)}")
    nodes = read("pathdata.json")["nodes"]
    if not nodes or any(not 0 <= edge["target"] < len(nodes) for node in nodes for edge in node["links"]):
        raise ValueError(f"{name}: incomplete navigation graph")
    triangles = check_collision((assets / "collision.bin").read_bytes(), game["collision_modes"])
    textures = json.loads((reports / "native-images.json").read_bytes())["textures"]
    if not textures or textures != sum(1 for p in (assets / "images").rglob("*.ktx2")):
        raise ValueError(f"{name}: missing verified KTX2 textures")
    families = check_shaders(name, assets, reports)
    result = dict(map=name, surfaces=len(world["surfaces"]), static_models=len(world["staticModels"]),
                  shader_families=families, textures=textures, collision_triangles=triangles,
                  nodes=len(nodes), spawns=len(game["spawns"]), objectives=len(game["objectives"]))
    (reports / "asset-coverage.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--map", choices=MAPS, required=True)
    args = parser.parse_args()
    print(verify(args.map, args.assets, args.reports))
