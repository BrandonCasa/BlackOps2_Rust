"""Thin invocation of unmodified upstream APIs; no decoding/conversion implementation."""
import os
import json
import shutil
import sys
import subprocess
from pathlib import Path
from PIL import Image

assets = Path(sys.argv[1])
work_root = assets.parent
sys.path.insert(0, sys.argv[2])
from scripts.cod import backends
from scripts.cod.files import read_json
from scripts.cod import shell, brushmodels, gameobjects, metadata
from scripts.cod.volumes import hull_faces, hull_points
from scripts.cod.materials import classify_materials, material_file_stem, surface_images

zone = Path(sys.argv[3])
work = work_root / "collision-work"
level = Path("maps/mp") / (zone.stem + ".d3dbsp")
manifest_path = work / "gw" / level.with_suffix(".d3dbsp.gfxworld.json")
manifest = read_json(str(manifest_path))
clip = read_json(str(assets / "clipmap.json"))
if zone.stem != "zm_tomb":
    from map_navigation import write_partitions
    write_partitions(clip, work / "clip", assets)
ents = str(work / "ents" / level.with_suffix(".d3dbsp.ents"))
facts = gameobjects.facts_from_ents(zone.stem, ents, "t6")
placements = brushmodels.preflight(manifest, clip, os.path.exists(ents), ents, facts)
matroot = work_root / "world-base-work/mat/materials"
backends.for_fastfile(str(zone)).dump(str(zone), str(matroot.parent), "material")
used = {surface["material"] for surface in manifest["surfaces"] if "material" in surface}
names = {str(path.relative_to(matroot))[:-5] for path in matroot.rglob("*.json")}
colormap, decal, drop, states = classify_materials(str(matroot), names, "t6")
normalize = lambda name: name.replace(chr(92), "/")
colormap = {normalize(key): value for key, value in colormap.items()}
states = {normalize(key): value for key, value in states.items()}
decal = {normalize(key) for key in decal}
drop = {normalize(key) for key in drop}
mapped = {name: colormap[material_file_stem(name)] for name in used if material_file_stem(name) in colormap}
boundstates = {name: states[material_file_stem(name)] for name in used if material_file_stem(name) in states}
bounddecal = {name for name in used if material_file_stem(name) in decal}
bounddrop = {name for name in used if material_file_stem(name) in drop}
textures = work_root / "images"
wanted = surface_images(mapped, bounddrop, boundstates)
textures.mkdir(parents=True, exist_ok=True)
for name in sorted(wanted):
    source = assets / "images" / (name.replace("*", "_") + ".dds")
    with Image.open(source) as image:
        image.save(textures / (name + ".png"))
print(f"Staged {len(wanted)} world textures", flush=True)
shell.export_shell(str(manifest_path), str(assets / "world.glb"), str(assets / "decals.glb"), str(textures), mapped, bounddecal, bounddrop, boundstates, placements, lightmap_uv=None)
subprocess.run(["node", str(Path(__file__).with_name("compact_world.mjs")),
                str(assets / "world.glb"), str(assets / "decals.glb")], check=True)


hulls = {}
for index in sorted({index for model in clip["cmodels"][1:] for index in model.get("brushes", [])}):
    brush = clip["brushes"][index]
    faces = hull_faces(brush)
    if not faces:
        raise SystemExit(f"External brush hull export missing faces for brush {index}")
    hulls[str(index)] = {"contents": brush["contents"], "vertices": hull_points(faces)}
(assets / "brush_hulls.json").write_text(json.dumps(hulls), encoding="utf-8")
print("External movable brush hulls", len(hulls), flush=True)

backend = backends.for_fastfile(str(zone))
backend.dump(str(zone), str(work / "raw"), "rawfile")
backend.dump(str(zone), str(work / "path"), "pathdata")
metadata_out = work_root / "metadata"
metadata_out.mkdir(parents=True, exist_ok=True)
metadata_path, _ = metadata.write_metadata(str(metadata_out), zone.stem, "t6", ents,
    str(work / "raw"), str(work / "ents/zone_source" / (zone.stem + ".zone")))
shutil.copyfile(metadata_path, assets / "entities.json")
pathdata = list((work / "path").rglob("*.pathdata.json"))
if len(pathdata) != 1:
    raise SystemExit(f"Expected one {zone.stem} PATHDATA JSON, found {len(pathdata)}")
shutil.copyfile(pathdata[0], assets / "pathdata.json")
print("External entity metadata and native PATHDATA staged", flush=True)
