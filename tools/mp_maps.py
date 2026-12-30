"""Bind multiplayer map entities, collision, navigation and map art to one native world."""
import collections
import io
import json
import math
import shutil
import struct
from array import array
from functools import lru_cache
from pathlib import Path

from map_gameplay import INCH, at, rotation, save, xyz, yaw
from mp_collision import attribute, write_group
from mp_props import demolition_zone, play_modes
from mp_props import placements as prop_placements

CATALOG = Path(__file__).resolve().parents[1] / "gameplay/multiplayer/maps.json"
MAPS = {entry["id"]: entry["dlc"] for entry in json.loads(CATALOG.read_bytes())}
SHARED = ("code_post_gfx_mp", "common_mp", "common_patch_mp", "patch_mp")


def loading_zone(name):
    dlc = MAPS[name]
    return "code_post_gfx_mp" if dlc is None else f"dlc{dlc}_load_mp"


@lru_cache(maxsize=1)
def shared_layers(folder):
    """Retain the four read-only shared zones across maps in one worker."""
    from scripts.cod import backends

    paths = (str(folder / (name + ".ff")) for name in SHARED)
    return tuple(backends.for_fastfile(path).walk(path) for path in paths)


def layers(zone, current):
    yield from shared_layers(zone.parent)
    yield current


def water_techniques(source):
    techniques = source.record["techniqueSet"].record
    return [
        dict(slot=index, name=entry["name"], flags=entry["flags"], passCount=entry["passCount"])
        for index in range(36)
        if (entry := techniques[f"techniques[{index}]"]) is not None
    ]


def forward_water(material):
    # This pool pass reads resolvedPostSun, which exists only after opaque rendering.
    if material["techniqueSet"] == "wpc_cod7water_q516wf90" and material["cameraRegion"] == "litOpaque":
        material["cameraRegion"] = "litTrans"


def objective(row):
    name = row.get("targetname")
    label = row.get("script_label", "").lstrip("_").lower()
    if name == "flag_primary" and label:
        return "dom_" + label
    if name in ("bombzone", "bombzone_dem") and label:
        return ("bomb_" if name == "bombzone" else "dem_") + label
    if name == "koth_zone_center" and row["classname"] == "script_origin":
        return "hill"
    return {
        "ctf_flag_allies": "ctf_0", "ctf_flag_axis": "ctf_1",
        "hq_hardpoint": "hq", "sd_bomb": "sd_bomb", "sab_bomb": "sab_bomb",
    }.get(name)


def local_bounds(model):
    box = model["bounds"]
    center = xyz(box["midPoint"].values())
    half = list(map(abs, xyz(box["halfSize"].values())))
    return center, half


def match_data(name, rows, models):
    def pose(row, kind):
        return dict(kind=kind, position=at(row), yaw=yaw(row) - math.pi / 2)

    spawns, objectives, triggers = [], [], []
    # Some zones keep the marker's index in a script_struct alongside the
    # actual capture trigger. They describe a single flag, as in Cargo B.
    flag_indices = {objective(r): int(r["script_index"]) for r in rows
                    if r.get("targetname") == "flag_primary" and "script_index" in r}
    flag_triggers = {objective(r) for r in rows
                     if r.get("targetname") == "flag_primary" and r["classname"] == "trigger_radius"}
    for row in rows:
        cls = row["classname"]
        if cls.startswith("mp_") and "_spawn" in cls:
            spawns.append(pose(row, cls))
        if row.get("targetname") == "koth_zone_trigger":
            model = models[int(row["model"][1:])]
            center, half = local_bounds(model)
            triggers.append(([p + d for p, d in zip(at(row), center)], half))
        kind = objective(row)
        if kind in flag_triggers and cls == "script_struct":
            continue
        if kind:
            index = int(row.get("script_index", flag_indices.get(kind, 0)))
            point = dict(pose(row, kind), name=row["targetname"], index=index)
            if "radius" in row:
                point["radius"] = float(row["radius"]) * INCH
            objectives.append(point)
    # The entity lump orders hills independently of their numbered rotation.
    objectives.sort(key=lambda point: point["index"])
    for point in objectives:
        if point["kind"] == "hill" and triggers:
            nearest = min(triggers, key=lambda t: math.dist(t[0], point["position"]))
            point["position"], point["half_extents"] = nearest
            triggers.remove(nearest)
    required = {"dom_a", "dom_b", "dom_c", "ctf_0", "ctf_1", "bomb_a", "bomb_b", "hill", "hq"}
    missing = required - {point["kind"] for point in objectives}
    if missing or not spawns:
        raise ValueError(f"{name}: {len(spawns)} spawns, missing objectives {sorted(missing)}")
    return dict(map=name, spawns=spawns, objectives=objectives)


def environment(rows, placements, models, meshes):
    brushes = []
    dem_zone = demolition_zone(rows)
    for n, mesh in enumerate(meshes):
        count = mesh["surfaceCount"]
        if not n or not count:
            continue
        placement = placements[n]
        center, half = local_bounds(models[n])
        bounds = [[c + sign * h for c, h in zip(center, half)] for sign in (-1, 1)]
        if "entity" in placement:
            row = rows[placement["entity"]]
            orient = rotation(row)
        else:
            row = {"model": f"*{n}", "classname": placement["classname"]}
            orient = [0, 0, 0, 1]
        if row["model"] != f"*{n}":
            raise ValueError(f"Wrong brush owner for *{n}")
        if "script_gameobjectname" in row:
            modes = play_modes(row, dem_zone)
            row = row.copy()
            if modes:
                row["script_gameobjectname"] = " ".join(modes)
            else:
                del row["script_gameobjectname"]
        # MPC1 owns the collision on both clients and headless servers.
        brushes.append(dict(id=f"brush.{n}", source=row, position=xyz(placement["origin"]),
                            rotation=orient, bounds=bounds, volumes=[], visual_meshes=count))
    return dict(brush_entities=brushes)


def write_collision(glb, destination, rows):
    """Keep the native surface type for footsteps, movement and bullet response."""
    from scripts.cod.collision import (
        ENGINE_SURFACES,
        SURFACE_TYPE_SHIFT,
        SURFACE_TYPES_BY_GAME,
    )
    from scripts.cod.gltf import read_glb

    doc, binary = read_glb(str(glb))
    dem_zone = demolition_zone(rows)
    groups = collections.defaultdict(lambda: array("I"))
    positions, surfaces = {}, {}
    native = {ENGINE_SURFACES.index(name): i << SURFACE_TYPE_SHIFT
              for i, name in enumerate(SURFACE_TYPES_BY_GAME["t6"])}
    for node in doc["nodes"]:
        extras = node["extras"]
        contents = 1 if extras["group"] == "soup" else int(extras["contents"], 16)
        modes = tuple(play_modes(rows[extras["entity"]], dem_zone)) if "entity" in extras else ()
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            accessor = primitive["attributes"]["POSITION"]
            ids = primitive["attributes"]["_SURFACE"]
            if accessor not in positions:
                positions[accessor] = attribute(doc, binary, accessor, "POSITION")
            if ids not in surfaces:
                surfaces[ids] = attribute(doc, binary, ids, "_SURFACE")
            values = surfaces[ids]
            indices = attribute(doc, binary, primitive["indices"], "indices")
            if not indices or len(indices) % 3:
                raise ValueError("Collision mesh contains an incomplete triangle")
            if len(values) * 12 != len(positions[accessor]) or max(indices) >= len(values):
                raise ValueError("Invalid collision vertex or surface count")
            faces = iter(indices)
            for a, b, c in zip(faces, faces, faces, strict=True):
                surface = values[a]
                if surface != values[b] or surface != values[c]:
                    raise ValueError("Mixed surface IDs on a single collision triangle")
                flags = native.get(surface)
                if flags is None:
                    raise ValueError(f"Unknown collision surface {surface}")
                groups[contents, modes, accessor, flags].extend((a, b, c))
    if not groups:
        raise ValueError("No collision groups exported")
    restrictions, flags = {}, {}
    with destination.open("wb") as output:
        output.write(struct.pack("<4sI", b"MPC1", len(groups)))
        for i, ((contents, modes, accessor, surface), indices) in enumerate(groups.items()):
            if modes:
                restrictions[i] = modes
            flags[i] = surface
            remap = {}
            compact = array("I", (remap.setdefault(j, len(remap)) for j in indices))
            points = positions[accessor]
            packed = bytearray()
            for j in remap:
                packed.extend(points[j * 12:j * 12 + 12])
            write_group(output, contents, packed, compact)
    return restrictions, flags


def preview(zone, output):
    from PIL import Image
    from native_images import native_lzo
    from scripts.cod import backends
    from scripts.cod.iw6.images import dds
    from scripts.cod.t6 import ipak
    from scripts.cod.t6.dumpers import loadscreen

    # The stock loading zone contains screens for all base maps. Decode only
    # this map's image, using the same material binding as loadscreen.write.
    name = loading_zone(zone.stem)
    if name == SHARED[0]:
        walk = shared_layers(zone.parent)[0]
    else:
        source = str(zone.with_name(name + ".ff"))
        walk = backends.for_fastfile(source).walk(source)
    target = dict(loadscreen.pictures(walk)).get(f"loadscreen_{zone.stem}")
    images = {a.name: a for a in walk.by_type("image") if not a.name.startswith(",")}
    if target not in images:
        raise ValueError(f"{zone.stem}: missing loading screen image in {name}")
    with native_lzo(ipak):
        pixels = loadscreen.pixels(images[target].record, ipak.Packs(zone.parent))
    if isinstance(pixels, str):
        raise ValueError(f"{zone.stem}: cannot load {target}: {pixels}")
    with Image.open(io.BytesIO(dds(*pixels))) as image:
        image.resize((1280, 720), Image.Resampling.LANCZOS).save(output / "preview.png")


def minimap(rows, path=None, output=None):
    from scripts.cod.metadata import minimap_frame

    corners = [list(map(float, e["origin"].split())) for e in rows if e.get("targetname") == "minimap_corner"]
    spawn = next(e for e in rows if e["classname"] == "worldspawn")
    north = float(spawn.get("northyaw", 0))
    frame = minimap_frame(*corners, north)
    # Rotate the square into world X/Z so the HUD only needs a scale and translation.
    if path is not None:
        from PIL import Image
        with Image.open(path) as image:
            image = image.convert("RGBA").rotate(north - 90, expand=True)
            image.save(output / "minimap.png")
    points = [xyz([*frame[key], 0])[::2] for key in ("top_left", "top_right", "bottom_left", "bottom_right")]
    return [[fn(axis) for axis in zip(*points)] for fn in (min, max)]


def gameplay(zone, assets, backend, *, dedicated=False, world=None):
    from map_collision import export_collision
    from scripts.cod.entities import parse_ents

    work = assets.parent / "collision-work"
    _, manifest, clip, ents, placements = export_collision(zone, work, assets, backend, world)
    rows = parse_ents(ents)
    models = clip["cmodels"]
    game = match_data(zone.stem, rows, models)
    game["collision_modes"], game["collision_surface_flags"] = write_collision(
        assets / "collision.glb", assets / "collision.bin", rows)
    backend.dump(str(zone), str(work / "path"), "pathdata")
    pathdata, = (work / "path").rglob("*.pathdata.json")
    shutil.copyfile(pathdata, assets / "pathdata.json")
    if dedicated:
        game["minimap"] = minimap(rows)
    else:
        save(assets / "environment.json", environment(rows, placements, models, manifest["models"]))
        preview(zone, assets)
        save(assets / "entities.json", {"entities": rows})
    save(assets / "match.json", game)
    (assets / "collision.glb").unlink()
    print(f"{zone.stem}: {len(game['spawns'])} spawns, {len(game['objectives'])} objectives", flush=True)
    return list(prop_placements(rows, clip)), clip["staticModels"]


def textures(zone, assets, reports, walks, world, materials, required):
    """Only mount images actually referenced by this world's BSP, props and sky."""
    from native_images import _sources
    from repack_ktx2 import Ktx, repack

    compass = materials["compass_map_" + zone.stem]
    compass_name = next(t["image"] for t in compass["textures"] if t.get("name") == "colorMap")
    # The map's grading material, rather than its zone name, identifies the
    # source LUT. For example, mp_nuketown_2020 binds mp_nuketown2020_win.
    grading, = [materials[m.name] for m in walks[-1].by_type("material")
                if not m.name.startswith(",") and m.name.endswith("_lut")
                and materials[m.name]["techniqueSet"].startswith("hdr_create_lut2dv_")]
    lut, = [t["image"] for t in grading["textures"] if t["name"] == "colorMap2D"]
    wanted = {world["outdoorImage"], compass_name, lut}
    wanted.update(p["reflectionImage"] for p in world["reflectionProbes"])
    wanted.update(p["secondary"] for p in world["lightmaps"])
    wanted.update(p["attenuationImage"] for p in world["lightDefinitions"].values())
    wanted.update(t.get("image") for name in required for t in materials[name]["textures"])
    wanted.discard(None)
    images, sources, unavailable = _sources(walks, names=wanted, stream=True)
    missing = wanted.copy()
    out = assets / "images"
    out.mkdir(exist_ok=True)
    library = Ktx(CATALOG.parents[2] / "target/tools/ktx/sdk/bin/ktx.dll")
    total = 0
    for image in images:
        if image["name"] == compass_name:
            rows = json.loads((assets / "entities.json").read_bytes())["entities"]
            game = json.loads((assets / "match.json").read_bytes())
            game["minimap"] = minimap(rows, io.BytesIO(image["dds"]), assets)
            save(assets / "match.json", game)
        stem = zone.stem + "_lut_win" if image["name"] == lut else image["name"].replace("*", "_")
        total += repack(library, image["dds"], out / (stem + ".ktx2"))
        missing.remove(image["name"])
    if missing:
        raise ValueError(f"{zone.stem}: missing map textures {sorted(missing)}: {unavailable}")
    save(reports / "native-images.json", dict(source_zones=sources, textures=len(wanted), lut=lut,
                                               verified_payload_bytes=total))
    print(f"{zone.stem}: verified {len(wanted)} textures, {total} payload bytes", flush=True)
