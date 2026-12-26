"""Check the runtime files in a fresh Origins export before publishing it."""
import argparse
import json
from pathlib import Path


def read(path):
    return json.loads(path.read_bytes())


def verify(assets, reports, mpv):
    if not mpv.is_file() or not mpv.stat().st_size:
        raise FileNotFoundError(f"Missing cinematic player: {mpv}")

    def require(path):
        file = assets / path.split("#", 1)[0]
        if not file.is_file() or not file.stat().st_size:
            raise FileNotFoundError(f"Missing or empty runtime asset: {file}")

    game = read(assets / "game.json")
    for key in ("scene", "collision_scene", "world_metadata", "collision_metadata",
                "entity_metadata", "brush_hulls", "navigation_metadata"):
        require(game[key])
    for path in game["additional_scenes"]:
        require(path)
    for path in ("world_visibility.json", "model_export/veh_t6_dlc_mkiv_tank.collision.json",
                 "source-attachments.json", "source-viewmodel-clips.json", "images/zm_tomb_lut_win.ktx2",
                 "vision/zm_tomb.vision", "vision/zm_tomb_rain.vision", "vision/zm_tomb_snow.vision"):
        require(path)

    weapons = read(assets / "weapons.json")
    for domain in (game["content"], weapons):
        for item in domain["ui_assets"]:
            require(item["path"])
    for domain in (weapons, read(assets / "enemies.json")):
        for presentation in domain["presentations"]:
            if presentation.get("scene"):
                require(presentation["scene"])

    movies = read(assets / "cinematics.json")
    recordings = {sound["path"] for sound in read(assets / "audio.json")["sounds"]}
    for movie in movies.values():
        require(movie["video"])
        recordings.update(stem["path"] for stem in movie["stems"])
    for path in sorted(recordings):
        require(path)

    coverage = read(reports / "full-animation-coverage.json")
    if coverage["errors"] or any(machine["missing"] for machine in coverage["machines"]):
        raise ValueError(f"Unresolved animation bindings, see {reports / 'full-animation-coverage.json'}")
    actors = read(assets / "source-actor-clips.json")
    for machine in {actor["machine"] for actor in actors}:
        require(f"actors/{machine}/source-states.json")
        require(f"actors/{machine}/source-tracks.json")
    scenes = read(assets / "source-model-clips.json")
    clips = set()
    for scene in scenes:
        require(scene["scene"])
        require(f"model_export/{scene['model']}.native_model")
        clips.update(track["animation_path"] for track in scene["tracks"] if track["animation_path"])
    hands = read(assets / "source-hands.json")
    if not actors or not hands.get("dempsey") or not clips:
        raise ValueError("Incomplete actor, hand or animation bindings")
    for bindings in hands.values():
        clips.update(bindings.values())
    sources = read(assets / "source-weapons.json")
    for weapon in weapons["weapons"]:
        if weapon.get("presentation") and weapon["id"].removeprefix("weapon.") not in sources:
            raise ValueError(f"Missing first-person weapon binding: {weapon['id']}")
    for weapon in sources.values():
        require(weapon["scene"])
        clips.update(weapon["clip_bindings"].values())
        for part in weapon["parts"]:
            require(part["scene"])
    for clip in sorted(clips):
        require(clip)

    world = read(assets / "world.json")
    for field in ("vertexFile", "vertexDataFile0", "vertexDataFile1", "indexFile",
                  "modelVertexLightingFile"):
        require(world[field])
    grid = world["lightGrid"]
    axis = grid["rowAxis"]
    if grid["coeffCount"] <= 0 or grid["colorCount"] != 0:
        raise ValueError("Expected a coefficient-based Origins light grid")
    rows = grid["maxs"][axis] - grid["mins"][axis] + 1
    for field, size in (("rowDataStartFile", rows * 2),
                        ("rawRowDataFile", grid["rawRowDataSize"]),
                        ("entriesFile", grid["entryCount"] * 4),
                        ("skyGridVolumesFile", grid["skyGridVolumeCount"] * 40),
                        ("coefficientsFile", grid["coeffCount"] * 54)):
        path = assets / grid[field]
        if not path.is_file() or path.stat().st_size != size:
            raise ValueError(f"Expected {size} bytes of light-grid data at {path}")
    require(f"model_export/{world['sky']['model']}.native_model")
    materials = {surface["materialFile"] for surface in world["surfaces"]}
    for model in world["modelGeometry"].values():
        require(model["vertexFile"])
        require(model["indexFile"])
        for lod in model["lods"]:
            materials.update(surface["materialFile"] for surface in lod["surfaces"])
    for material in sorted(materials):
        require(material)
    images = {name for page in world["lightmaps"] for name in page.values()}
    images.update(probe["reflectionImage"] for probe in world["reflectionProbes"])
    images.update(light["attenuationImage"] for light in world["lightDefinitions"].values())
    images.add(world["outdoorImage"])
    for path in (assets / "materials").rglob("*.json"):
        images.update(texture["image"] for texture in read(path)["textures"])
    for name in filter(None, images):
        file = assets / "images" / (name.replace("*", "_") + ".ktx2")
        if not file.is_file() or not file.stat().st_size:
            raise FileNotFoundError(f"Missing or empty native texture: {file}")
    textures = read(reports / "ktx2-repack.json")["textures"]
    native = read(reports / "native-images.json")
    if native["unavailable"] or textures != native["counts"]["images"]:
        raise ValueError("Not every source texture was converted to KTX2")
    models = read(assets / "native_models.json")
    for name, model in models.items():
        require(f"model_export/{name}.native_model")
        surfaces = [surface for lod in model["lods"] for surface in lod["surfaces"]]
        sizes = {
            "verticesFile": sum(s["vertexCount"] for s in surfaces) * 32,
            "indicesFile": sum(s["triCount"] for s in surfaces) * 6,
            "blendsFile": sum(s["blendByteLength"] for s in surfaces),
            "tensionFile": sum(s["tensionByteLength"] for s in surfaces),
            "bindFile": len(model["boneNames"]) * 32,
        }
        for field, size in sizes.items():
            path = assets / model[field]
            if not path.is_file() or path.stat().st_size != size:
                raise ValueError(f"Expected {size} bytes for {name} at {path}")
    return {
        "recordings": len(recordings), "cinematics": len(movies), "textures": textures,
        "world_surfaces": len(world["surfaces"]), "static_models": len(world["staticModels"]),
        "native_models": len(models), "animated_scenes": len(scenes),
        "weapons_with_geometry": len(sources), "animation_files": len(clips),
        "fx": read(reports / "fx-coverage.json"),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--mpv", type=Path, required=True)
    args = parser.parse_args()
    summary = verify(args.assets, args.reports, args.mpv)
    (args.reports / "asset-coverage.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary))
