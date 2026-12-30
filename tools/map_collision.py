"""Give the runtime sole ownership of each script-controlled submodel."""
from pathlib import Path
import shutil

from scripts.cod import brushmodels, collision, gameobjects
from scripts.cod.files import read_json
from scripts.cod.volumes import require_axial_faces


def export_collision(zone, work, assets, backend, manifest=None):
    level = Path("maps/mp") / (zone.stem + ".d3dbsp")
    manifest_path = None
    if manifest is None:
        backend.dump(str(zone), str(work / "gw"), "gfxworld")
        manifest_path = work / "gw" / level.with_suffix(".d3dbsp.gfxworld.json")
        manifest = read_json(str(manifest_path))
    for folder, kind in (("ents", "mapents"), ("clip", "clipmap")):
        backend.dump(str(zone), str(work / folder), kind)

    ents = work / "ents" / level.with_suffix(".d3dbsp.ents")
    clip_path = work / "clip" / level.with_suffix(".d3dbsp.clipmap.json")
    clip = read_json(str(clip_path))
    facts = gameobjects.facts_from_ents(zone.stem, str(ents), manifest["_game"])
    placements = brushmodels.preflight(manifest, clip, ents.is_file(), str(ents), facts)
    require_axial_faces(clip)
    if zone.stem != "zm_tomb":
        # The source exporter normally merges always-present movers into the static
        # world. Each of these has a live MapBrush or door collider in our world.
        for placement in placements.values():
            if placement["classname"] == "script_brushmodel":
                placement["dynamic_path"] = True
    collision.export_collision(str(clip_path), str(assets / "collision.glb"), placements)
    if not zone.stem.startswith("mp_"):
        shutil.copyfile(clip_path, assets / "clipmap.json")
    return manifest_path, manifest, clip, str(ents), placements
