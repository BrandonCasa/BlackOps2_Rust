"""Resolve the selected map's FX catalog against its installed zones and renderer."""
import argparse
import csv
import json
from pathlib import Path

import export_fx_shaders
import map_shaders
from zombie_maps import zones_for

PLACEMENTS = {"zm_tomb": 585, "zm_highrise": 491, "zm_transit": 752, "zm_buried": 629}
# _zm_buildables.gsc is shared. Highrise includes all four materials but
# the base classic bank is where the script's assembly effect is defined.
SHARED_EFFECTS = {
    "zm_highrise": {"maps/zombie/fx_zmb_buildable_assemble_dust": "so_zclassic_zm_transit"},
}


def dependencies(catalog, weapons, tracers, zone="zm_tomb"):
    placements = catalog["map_effects"]
    if len(placements) != PLACEMENTS[zone]:
        raise ValueError(f"Expected {PLACEMENTS[zone]} {zone} CreateFX placements, found {len(placements)}")
    required = {p["name"] for p in placements}
    required.update(SHARED_EFFECTS.get(zone, {}))
    for row in catalog["impact_rows"]:
        for kind in ("flesh", "nonflesh"):
            required.update(name for name in row[kind] if name)
    for weapon in weapons.values():
        info = weapon["info"]
        required.update(info[key] for key in (
            "viewFlashEffect", "viewShellEjectEffect", "viewLastShotEjectEffect",
            "meleeSwipeEffect", "meleeImpactEffect", "meleeImpactNoBloodEffect",
            "projExplosionEffect", "projExplosionEffect2", "projTrailEffect",
        ) if info.get(key))
        tracer = info.get("tracerType")
        if tracer and tracer.lstrip(",") not in tracers:
            raise ValueError(f"Missing weapon tracer {tracer} in {zone}")

    materials = {t["material"] for t in tracers.values()}
    particles, models = {name.lstrip(",") for name in materials}, set()
    for effect in catalog["effects"].values():
        for element in effect["elements"]:
            required.update(element[key] for key in (
                "effect_attached", "effect_emitted", "effect_on_death", "effect_on_impact",
            ) if element[key])
            for visual in filter(None, element["visuals"]):
                if visual.get("effect"):
                    required.add(visual["effect"])
                if visual.get("model"):
                    models.add(visual["model"].lstrip(","))
                if visual.get("material"):
                    materials.add(visual["material"])
                    if element["type"] <= 6:
                        particles.add(visual["material"].lstrip(","))
                materials.update(visual.get("decal_materials") or [])
    missing = {name.lstrip(",") for name in required} - catalog["effects"].keys()
    if missing:
        raise ValueError(f"Missing FX definitions in fx_catalog.json: {sorted(missing)}")
    missing = {name.lstrip(",") for name in materials} - catalog["materials"].keys()
    if missing:
        raise ValueError(f"Missing FX materials in fx_catalog.json: {sorted(missing)}")
    return particles, models


def export(assets, oat, reports):
    zone = json.loads((assets / "world.json").read_bytes())["baseName"]
    catalog = json.loads((assets / "fx_catalog.json").read_bytes())
    weapons = json.loads((assets / "source-weapons.json").read_bytes())
    if zone == "zm_tomb":
        # Origins keeps its authored catalog and embedded shader contracts.
        tracers = json.loads((Path(__file__).resolve().parents[1] / "gameplay/origins/tracers.json").read_bytes())
        zones = list(zones_for(zone))
    else:
        tracers = catalog["tracers"]
        zones = catalog["zones"]
        if zone not in zones or zones[-1] != zone + "_patch":
            raise ValueError(f"Wrong FX source zones for {zone}: {zones}")
    particles, models = dependencies(catalog, weapons, tracers, zone)

    installed = set()
    for name in zones:
        manifest = oat / name / "zone_source" / (name + ".zone")
        with manifest.open(encoding="utf-8", newline="") as stream:
            # fx,,name references another zone and does not define the effect.
            installed.update(row[1] for row in csv.reader(stream) if len(row) == 2 and row[0] == "fx")
    missing = catalog["effects"].keys() - installed
    shared = catalog.get("shared_effects", {})
    if any(SHARED_EFFECTS.get(zone, {}).get(name) != bank for name, bank in shared.items()):
        raise ValueError(f"Unexpected shared FX source for {zone}: {shared}")
    missing.difference_update(shared)
    if missing:
        raise ValueError(f"Required FX missing from installed zones: {sorted(missing)}")
    for model in sorted(models):
        for suffix in ("_lod0.glb", ".native_model"):
            path = assets / "model_export" / (model + suffix)
            if not path.is_file():
                raise FileNotFoundError(f"Missing FX model: {path}")
    families = set()
    for name in catalog["materials"]:
        path = assets / "materials" / (name.replace("*", "_") + ".json")
        material = json.loads(path.read_bytes())
        if name in particles:
            families.add(material["techniqueSet"])
        for texture in material["textures"]:
            image = assets / "images" / (texture["image"].replace("*", "_") + ".ktx2")
            if not image.is_file():
                raise FileNotFoundError(f"FX material {name} requires {image}")

    output = reports / "fx-complete-shaders"
    programs = export_fx_shaders.export(oat, output, families, None if zone == "zm_tomb" else zones)
    if zone != "zm_tomb":
        for name in ("native_fx_source.wesl", "fx_shaders.json"):
            if (assets / name).read_bytes() != (output / name).read_bytes():
                raise ValueError(f"{zone} {name} differs from the generated source in {output}")
    summary = {"effects": len(catalog["effects"]), "placements": len(catalog["map_effects"]),
               "materials": len(catalog["materials"]), "models": len(models), "shader_programs": programs}
    if zone != "zm_tomb":
        summary["map_programs"] = map_shaders.export(assets, oat, reports, zones)
    (reports / "fx-coverage.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps(summary))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--oat", type=Path, required=True)
    parser.add_argument("--reports", type=Path, required=True)
    args = parser.parse_args()
    export(args.assets, args.oat, args.reports)
