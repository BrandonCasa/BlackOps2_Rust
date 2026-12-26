"""Build a level's local CreateFX and particle data from its own source records."""
import argparse
import csv
import json
import shutil
import struct
import sys
from pathlib import Path

import export_fx_shaders
from export_fx import PLACEMENTS, SHARED_EFFECTS, dependencies
from zombie_maps import zones_for


def number(data, at):
    op = data[at]
    at += 1
    if op == 3:
        return 0, at
    if op in (4, 5):
        return data[at] * (1 if op == 4 else -1), at + 1
    if op in (6, 7):
        at = (at + 1) & ~1
        return struct.unpack_from("<H", data, at)[0] * (1 if op == 6 else -1), at + 2
    if op in (8, 9):
        at = (at + 3) & ~3
        return struct.unpack_from("<i" if op == 8 else "<f", data, at)[0], at + 4
    raise ValueError(f"Unexpected CreateFX number opcode {op:#x} at {at - 1:#x}")


def vector(data, at):
    if data[at] != 0x5e:
        z, at = number(data, at)
        if data[at] != 0x5e:
            y, at = number(data, at)
            x, at = number(data, at)
            if data[at] != 0x5b:
                raise ValueError(f"Expected CreateFX vector at {at:#x}")
            return [x, y, z], at + 1
        scale = z
        if data[at + 2] != 0x60:
            raise ValueError(f"Expected CreateFX vector scale at {at + 2:#x}")
        end = at + 3
    else:
        scale = 1
        end = at + 2
    packed = data[at + 1]
    return [scale * (0, -1, 1)[(packed >> shift) & 3] for shift in (4, 2, 0)], end


def placements(oat, zone):
    """The compiled client script retains a fixup per referenced string and call."""
    from scripts.cod.t6.gsc import Script

    folder = oat / (zone + "_patch") / "clientscripts/mp"

    def events(path, function):
        script = Script(path.read_bytes(), str(path))
        return script.data, script.of(function)

    filename = zone + "_fx.csc"
    _, definitions = events(folder / filename, "precache_createfx_fx")
    aliases = {}
    for i in range(0, len(definitions), 4):
        path, call, alias, field = definitions[i:i+4]
        if call.text != "loadfx" or field.text != "_effect" or alias.text in aliases:
            raise ValueError(f"Invalid CreateFX alias {alias.text!r} in {filename}")
        aliases[alias.text] = path.text

    data, main = events(folder / "createfx" / filename, "main")
    effects = []
    for i, item in enumerate(main):
        previous = main[i-1]
        if item.kind == "call":
            if item.text.rsplit("::", 1)[-1] not in ("createoneshoteffect", "createexploder"):
                raise ValueError(f"Unsupported CreateFX constructor {item.text!r} in {filename}")
            effects.append({"name": aliases[previous.text]})
            continue
        if item.text not in ("origin", "angles", "delay", "exploder") or main[i+1].text != "v":
            continue
        # A field value may follow the constructor or the preceding assignment.
        if previous.kind == "call":
            at = ((previous.site + 5) & ~3) + 4
            if data[at:at+3] != b"\x27\x00\x28":
                raise ValueError(f"Invalid CreateFX local at {at:#x}")
            at += 3
        else:
            if previous.text != "v" or data[previous.site+2:previous.site+4] != b"\x1c\x28":
                raise ValueError(f"Invalid CreateFX assignment at {previous.site:#x}")
            at = previous.site + 4
        read = vector if item.text in ("origin", "angles") else number
        value, end = read(data, at)
        if data[end] != 10 or (end + 2) & ~1 != item.site:
            raise ValueError(f"Invalid {item.text} expression in {filename} at {at:#x}")
        key = "start_time" if item.text == "delay" else item.text
        effects[-1][key] = value
    if len(effects) != PLACEMENTS[zone]:
        raise ValueError(f"Expected {PLACEMENTS[zone]} CreateFX placements in {filename}, found {len(effects)}")
    for fx in effects:
        fx.setdefault("exploder", None)
        if len(fx) != 5:
            raise ValueError(f"Incomplete CreateFX placement: {fx}")
    return effects


def asset_name(asset):
    return asset.name.lstrip(",") if asset else None


def value_range(record):
    return {"base": record["base"], "amplitude": record["amplitude"]}


def velocity(frame):
    def vector_range(name):
        return {which: frame[name].unpack("<3f", which) for which in ("base", "amplitude")}

    return {"velocity": vector_range("velocity"), "total_delta": vector_range("totalDelta")}


def visual_state(record):
    return {
        "color_rgba8": record.unpack("<4B", "color"),
        "rotation_total": record["rotationTotal"],
        "size": record.unpack("<2f", "size"),
        "scale": record["scale"],
    }


def visuals(element):
    count = element["visualCount"] & 255
    group = element["visuals"]
    kind = element["elemType"]
    if kind == 11:
        return [{"decal_materials": [asset_name(m) for m in entry["materials"]]}
                for entry in group["markArray"] or ()]

    def binding(value):
        if kind == 7:
            return {"model": asset_name(value["model"])}
        if kind == 8:
            return None
        if kind == 10:
            return {"sound": value["soundName"]}
        if kind == 12:
            return {"effect": value["effectDef.name"]}
        if 0 <= kind <= 6:
            return {"material": asset_name(value["material"])}
        raise ValueError(f"Unknown particle element type {kind}")

    items = [group["instance"]] if count == 1 else group["array"] or ()
    if len(items) != count:
        raise ValueError(f"Expected {count} visuals for particle element type {kind}")
    return [binding(value) for value in items]


def particle(e, looping):
    atlas = e["atlas"]
    item = {
        "type": e["elemType"], "flags": e["flags"],
        "spawn": ({"interval_ms": e["spawn.looping.intervalMsec"], "count": e["spawn.looping.count"]}
                  if looping else {"count": value_range(e["spawn.oneShot.count"])}),
        "delay_ms": value_range(e["spawnDelayMsec"]),
        "spawn_range": value_range(e["spawnRange"]),
        "fade_in_range": value_range(e["fadeInRange"]),
        "fade_out_range": value_range(e["fadeOutRange"]),
        "life_ms": value_range(e["lifeSpanMsec"]),
        "origin": [value_range(r) for r in e["spawnOrigin"]],
        "angles": [value_range(r) for r in e["spawnAngles"]],
        "angular_velocity": [value_range(r) for r in e["angularVelocity"]],
        "rotation_axis": e["rotationAxis"], "initial_rotation": value_range(e["initialRotation"]),
        "gravity": value_range(e["gravity"]), "reflection": value_range(e["reflectionFactor"]),
        "offset_radius": value_range(e["spawnOffsetRadius"]),
        "offset_height": value_range(e["spawnOffsetHeight"]),
        "atlas": {"behavior": atlas["behavior"] & 255, "column_bits": atlas["colIndexBits"] & 255,
                  "row_bits": atlas["rowIndexBits"] & 255, "fps": atlas["fps"] & 255,
                  "index": atlas["index"] & 255, "loop_count": atlas["loopCount"] & 255,
                  "entry_count_and_range": atlas["entryCountAndIndexRange"]},
        "velocity_samples": [{"local": velocity(v["local"]), "world": velocity(v["world"])}
                             for v in e["velSamples"] or ()],
        "visual_samples": [{"base": visual_state(v["base"]), "amplitude": visual_state(v["amplitude"])}
                           for v in e["visSamples"] or ()],
        "visuals": visuals(e),
        "effect_attached": e["effectAttached.name"], "effect_emitted": e["effectEmitted.name"],
        "effect_on_death": e["effectOnDeath.name"], "effect_on_impact": e["effectOnImpact.name"],
        "spawn_sound": e["spawnSound.spawnSound"],
        "emit_distance": value_range(e["emitDist"]),
        "emit_distance_variance": value_range(e["emitDistVariance"]),
        "billboard_pivot": e.unpack("<2f", "billboardPivot"),
        "lighting_fraction": e["lightingFrac"], "alpha_fade_ms": e["alphaFadeTimeMsec"],
    }
    if e["elemType"] == 6:
        item["cloud_density"] = value_range(e["u.cloudDensityRange"])
    else:
        item["billboard_trim"] = {"top_width": e["u.billboard.topWidth"],
                                  "bottom_width": e["u.billboard.bottomWidth"]}
    if e["elemType"] == 5:
        trail = e["extended.trailDef"]
        item["trail"] = {
            "scroll_ms": trail["scrollTimeMsec"], "repeat_distance": trail["repeatDist"],
            "split_distance": trail["splitDist"],
            "vertices": [{"position": v.unpack("<2f", "pos"), "normal": v.unpack("<2f", "normal"),
                          "texcoord": v["texCoord"]} for v in trail["verts"]],
            "indices": [i for (i,) in trail["inds"].unpack("<H")],
        }
    return item


def effect(record):
    loops = record["elemDefCountLooping"]
    return {
        "flags": record["flags"], "looping_count": loops,
        "looping_life_ms": record["msecLoopingLife"],
        "non_looping_life_ms": record["msecNonLoopingLife"],
        "elements": [particle(e, i < loops) for i, e in enumerate(record["elemDefs"] or ())],
    }


def tracer(record):
    return {
        "kind": {0: "Laser", 1: "Smoke"}[record["type"]],
        "material": asset_name(record["material"]), "draw_interval": record["drawInterval"],
        "speed": record["speed"], "beam_length": record["beamLength"], "beam_width": record["beamWidth"],
        "screw_radius": record["screwRadius"], "screw_distance": record["screwDist"],
        "fade_time": record["fadeTime"], "fade_scale": record["fadeScale"],
        "tex_repeat_rate": record["texRepeatRate"],
        "colors": [c.unpack("<4f") for c in record["colors"]],
    }


def catalog(zone, oat):
    from scripts.cod import backends

    # The random and direction tables are engine constants shared by all maps.
    shared = json.loads((Path(__file__).resolve().parents[1] / "gameplay/origins/fx_catalog.json").read_bytes())
    result = {key: shared[key] for key in ("random_table", "impact_directions")}
    del shared
    result["map_effects"] = placements(oat, zone.stem)
    particles = result["effects"] = {}
    tracers = result["tracers"] = {}
    result["zones"] = list(zones_for(zone))
    for name in result["zones"]:
        manifest = oat / name / "zone_source" / (name + ".zone")
        with manifest.open(encoding="utf-8", newline="") as rows:
            if not any(len(row) == 2 and row[0] in {"fx", "tracer", "fximpacttable"} for row in csv.reader(rows)):
                continue
        path = str(zone.with_name(name + ".ff"))
        walk = backends.for_fastfile(path).walk(path)
        walk.check()
        for asset in walk.by_type("fx"):
            if not asset.name.startswith(","):
                particles[asset.name] = effect(asset.record)
        for asset in walk.by_type("tracer"):
            if not asset.name.startswith(","):
                tracers[asset.name] = tracer(asset.record)
        for asset in walk.by_type("fximpacttable"):
            if asset.name == "ImpactFx":
                result["impact_rows"] = [
                    {kind: [asset_name(fx) for fx in row[kind]] for kind in ("flesh", "nonflesh")}
                    for row in asset.record["table"]
                ]
    for name, bank in SHARED_EFFECTS.get(zone.stem, {}).items():
        if name in particles:
            continue
        path = str(zone.with_name(bank + ".ff"))
        walk = backends.for_fastfile(path).walk(path)
        walk.check()
        source = next((asset for asset in walk.by_type("fx") if asset.name == name), None)
        if source is None:
            raise ValueError(f"Required shared effect {name} is missing from {bank}")
        particles[name] = effect(source.record)
        result.setdefault("shared_effects", {})[name] = bank
    materials = {t["material"] for t in tracers.values()}
    for fx in particles.values():
        for element in fx["elements"]:
            for visual in filter(None, element["visuals"]):
                if visual.get("material"):
                    materials.add(visual["material"])
                materials.update(visual.get("decal_materials", ()))
    result["materials"] = {name: {} for name in sorted(materials)}
    return result


def shader_families(oat, zones, particles):
    families = set()
    for name in sorted(particles):
        filename = name.replace("*", "_") + ".json"
        for zone in reversed(zones):
            path = oat / zone / "materials" / filename
            if path.is_file():
                families.add(json.loads(path.read_bytes())["techniqueSet"])
                break
        else:
            raise FileNotFoundError(f"Missing FX material {filename} under {oat}")
    return families


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("zone", "tool", "oat", "assets", "reports"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    sys.path.insert(0, str(args.tool.resolve()))
    data = catalog(args.zone, args.oat)
    particles, _ = dependencies(data, {}, data["tracers"], args.zone.stem)
    families = shader_families(args.oat, data["zones"], particles)
    output = args.reports / "fx-complete-shaders"
    programs = export_fx_shaders.export(args.oat, output, families, data["zones"])
    args.assets.mkdir(parents=True, exist_ok=True)
    for name in ("native_fx_source.wesl", "fx_shaders.json"):
        shutil.copyfile(output / name, args.assets / name)
    (args.assets / "fx_catalog.json").write_text(json.dumps(data, separators=(",", ":"), allow_nan=False),
                                                  encoding="utf-8")
    counts = {k: len(data[k]) for k in ("map_effects", "effects", "materials", "tracers", "impact_rows")}
    counts.update(families=len(families), programs=programs)
    print(json.dumps(counts))


if __name__ == "__main__":
    main()
