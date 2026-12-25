"""Resolve the tracked Origins FX catalog against the installed zones and renderer."""
import argparse
import csv
import json
from pathlib import Path

import export_fx_shaders


def dependencies(catalog, weapons, tracers):
    placements = catalog["map_effects"]
    if len(placements) != 585:
        raise ValueError(f"Expected 585 Origins CreateFX placements, found {len(placements)}")
    required = {p["name"] for p in placements}
    for row in catalog["impact_rows"]:
        for kind in ("flesh", "nonflesh"):
            required.update(name for name in row[kind] if name)
    for weapon in weapons.values():
        info = weapon["info"]
        required.update(info[key] for key in (
            "viewFlashEffect", "viewShellEjectEffect", "viewLastShotEjectEffect",
            "meleeImpactEffect", "meleeImpactNoBloodEffect",
        ) if info.get(key))

    materials = {t["material"] for t in tracers.values()}
    particles, models = set(), set()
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
    # The catalog includes authored edits and the recovered CreateFX placements.
    # Cargo stages this same file. Neither the catalog nor embedded shaders are build outputs.
    catalog = json.loads((assets / "fx_catalog.json").read_bytes())
    weapons = json.loads((assets / "source-weapons.json").read_bytes())
    tracers = Path(__file__).resolve().parents[1] / "gameplay/origins/tracers.json"
    particles, models = dependencies(catalog, weapons, json.loads(tracers.read_bytes()))

    installed = set()
    for zone in ("code_post_gfx_zm", "common_zm", "patch_zm", "zm_tomb", "zm_tomb_patch"):
        manifest = oat / zone / "zone_source" / (zone + ".zone")
        with manifest.open(encoding="utf-8", newline="") as stream:
            # fx,,name references another zone and does not define the effect.
            installed.update(row[1] for row in csv.reader(stream) if len(row) == 2 and row[0] == "fx")
    missing = catalog["effects"].keys() - installed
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

    programs = export_fx_shaders.export(oat, reports / "fx-complete-shaders", families)
    summary = {"effects": len(catalog["effects"]), "placements": len(catalog["map_effects"]),
               "materials": len(catalog["materials"]), "models": len(models), "shader_programs": programs}
    (reports / "fx-coverage.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps(summary))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--oat", type=Path, required=True)
    parser.add_argument("--reports", type=Path, required=True)
    args = parser.parse_args()
    export(args.assets, args.oat, args.reports)
