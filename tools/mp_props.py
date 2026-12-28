"""Bind authored map props and append source XModel triangles to the MP physics scene."""
from array import array
from collections import defaultdict
import json
import struct

from map_gameplay import INCH, at, rotation, save, xyz
from native_model_inputs import collision_triangles


def demolition_zone(rows):
    return "bombzone_dem" if any(r.get("targetname") == "bombzone_dem" for r in rows) else "bombzone"


def play_modes(row, dem_zone="bombzone_dem"):
    """Group native game-object labels under their owning mode."""
    names = []
    for token in row.get("script_gameobjectname", "").lower().split():
        if token == "[all_modes]":
            return []
        if token == dem_zone:
            names.append("dem")
        names.extend({
            "ctf": ("ctf", "oneflag"),
            "dom": ("dom", "oneflag"),
            "sd": ("sd", "dem"),
            "bombzone": ("sd",),
            "bombzone_dem": () if dem_zone == token else (token,),
            "blocker": ("sd", "dem"),
        }.get(token, (token,)))
    return sorted(set(names))


def placements(rows, clip):
    dem_zone = demolition_zone(rows)
    for group in clip["dynEnts"]:
        for entry in group:
            if not entry.get("model"):
                continue
            q = entry["quat"]
            yield dict(model=entry["model"].lstrip(","), position=xyz(entry["origin"].values()),
                       rotation=[q["x"], q["z"], -q["y"], q["w"]], scale=1.0, modes=[],
                       health=entry["health"], contents=entry["contents"] & 0xffffffff)
    for row in rows:
        if row["classname"] != "script_model":
            continue
        name = row.get("model", "")
        # Bomb carriers, flags and the active HQ belong to the mode, not the level.
        if name in ("", "tag_origin", "mp_flag_neutral", "prop_suitcase_bomb", "t6_wpn_supply_drop_hq"):
            continue
        if row.get("targetname") in ("ending_flag", "exploder") or name.startswith("*"):
            continue
        prop = dict(model=name.lstrip(","), position=at(row), rotation=rotation(row),
                    scale=float(row.get("modelscale", 1)), modes=play_modes(row, dem_zone),
                    health=int(row.get("health", 0)), contents=0)
        if "destructibledef" in row:
            prop["destructible"] = row["destructibledef"]
        yield prop


def static_transform(placement):
    """ClipMap stores inverse scaled axes as rows in native coordinates."""
    rows = placement["invScaledAxis"]
    scale2 = INCH / sum(a*a for a in rows[0])
    return xyz(placement["origin"].values()), [[v * factor for v in row] for row, factor in (
        (rows[0], scale2), (rows[2], scale2), (rows[1], -scale2),
    )]


def prop_transform(placement):
    x, y, z, w = placement["rotation"]
    scale = INCH * placement["scale"]
    # The quaternion is already in the Bevy basis. The source model points are not.
    rows = [
        (1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)),
        (2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)),
        (2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)),
    ]
    return placement["position"], [(a*scale, -c*scale, b*scale) for a, b, c in rows]


def surfaces(model):
    """Decode once per source model, even when it appears in hundreds of placements."""
    for surface in model["collSurfs"] or ():
        vertices, indices = {}, []
        # Long, thin triangles on suspension cables magnify float32 plane
        # rounding. Permit 10 ppm of the span, capped at one millimetre.
        low, high = surface.unpack("<3f", "mins"), surface.unpack("<3f", "maxs")
        span = max(b - a for a, b in zip(low, high))
        tolerance = max(.01, min(.001 / INCH, span * 1e-5))
        for points in collision_triangles(surface, bounds_tolerance=tolerance):
            for point in points:
                indices.append(vertices.setdefault(tuple(point), len(vertices)))
        if indices:
            yield (surface["contents"] & 0xffffffff, surface["surfFlags"] & 0xffffffff,
                   list(vertices), indices)


def visible_surfaces(assets, world, native, materials):
    # Clip and shadow volumes can share an XModel with the visible mesh.
    # They have no camera region. Preserve collision and packed vertex offsets.
    hidden = {name for name, m in materials.items()
              if m["cameraRegion"] == "none" and m["techniqueSet"].startswith(("mc_tools_", "mc_shadowcaster_"))}
    if not hidden:
        return
    for models in (world["modelGeometry"], native):
        for name, model in models.items():
            changed = False
            for lod in model["lods"]:
                visible = [s for s in lod["surfaces"] if s["material"] not in hidden]
                if len(visible) != len(lod["surfaces"]):
                    lod["surfaces"] = visible
                    changed = True
            if changed and models is native:
                save(assets / "model_export" / f"{name}.native_model", model)


def export(assets, walks, props, static):
    definitions = {d.name: d.record for w in walks for d in w.by_type("destructibledef")
                   if not d.name.startswith(",")}
    for prop in props:
        # The entity may name a Radiant preview. Use the actual intact XModel.
        if definition := definitions.get(prop.get("destructible")):
            if definition["model"]:
                prop["model"] = definition["model"].name.lstrip(",")
            if definition["pieces"]:
                prop["health"] = definition["pieces"][0]["health"]
    names = {p["model"].lstrip(",") for p in (*props, *static)}
    models = {m.name: m.record for walk in walks for m in walk.by_type("xmodel") if m.name in names}
    missing = names - models.keys()
    if missing:
        raise ValueError(f"Missing native prop geometry {sorted(missing)}")

    local = {name: list(surfaces(model)) for name, model in models.items()}
    groups = defaultdict(lambda: (array("f"), array("I")))

    def place(name, transform, owner=None):
        offset, (rx, ry, rz) = transform
        for contents, flags, points, faces in local[name]:
            vertices, indices = groups[contents, flags, owner]
            start = len(vertices) // 3
            for x, y, z in points:
                vertices.extend((offset[0] + rx[0]*x + rx[1]*y + rx[2]*z,
                                 offset[1] + ry[0]*x + ry[1]*y + ry[2]*z,
                                 offset[2] + rz[0]*x + rz[1]*y + rz[2]*z))
            indices.extend(start + i for i in faces)

    for placement in static:
        place(placement["model"].lstrip(","), static_transform(placement))
    for index, prop in enumerate(props):
        model = models[prop["model"]]
        if not prop["contents"]:
            prop["contents"] = model["contents"] & 0xffffffff
        place(prop["model"], prop_transform(prop), index)

    game = json.loads((assets / "match.json").read_bytes())
    game["collision_props"] = {}
    with (assets / "collision.bin").open("r+b") as output:
        magic, first = struct.unpack("<4sI", output.read(8))
        if magic != b"MPC1":
            raise ValueError("Missing map collision")
        output.seek(4)
        output.write(struct.pack("<I", first + len(groups)))
        output.seek(0, 2)
        for index, ((contents, flags, owner), (vertices, indices)) in enumerate(groups.items(), first):
            if owner is not None:
                game["collision_props"][index] = owner
                if modes := props[owner]["modes"]:
                    game["collision_modes"][index] = modes
            game["collision_surface_flags"][index] = flags
            output.write(struct.pack("<III", contents, len(vertices)//3, len(indices)//3))
            vertices.tofile(output)
            indices.tofile(output)
    save(assets / "props.json", props)
    save(assets / "match.json", game)
    print(f"Bound {len(static)} static colliders and {len(props)} independent props", flush=True)
