"""Check the runtime files in a fresh Zombies export before publishing it."""
import argparse
import json
import struct
from pathlib import Path


def read(path):
    return json.loads(path.read_bytes())


def verify_moving_collision(path, brushes):
    with path.open("rb") as handle:
        magic, version, total, size, kind = struct.unpack("<4sIII4s", handle.read(20))
        if magic != b"glTF" or version != 2 or total != path.stat().st_size or kind != b"JSON":
            raise ValueError(f"Invalid collision GLB: {path}")
        gltf = json.loads(handle.read(size))
    entries = gltf["scenes"][0].get("extras", {}).get("parts", [])
    expected = {e["source"]["model"] for e in brushes if e["source"]["classname"] == "script_brushmodel"}
    missing = expected - {part["part"] for part in entries}
    if missing:
        raise ValueError(f"Script-controlled collision missing separate parts: {sorted(missing)}")
    counts = {}
    for node in gltf["nodes"]:
        part = node.get("extras", {}).get("part")
        if part:
            mesh = gltf["meshes"][node["mesh"]]
            counts[part] = counts.get(part, 0) + sum(
                gltf["accessors"][p["indices"]]["count"] // 3 for p in mesh["primitives"])
    for entry in entries:
        if counts.get(entry["part"], 0) != entry["triangles"]:
            raise ValueError(f"Triangle mismatch in {path} for {entry['part']}")


def verify(assets, reports, mpv):
    if not mpv.is_file() or not mpv.stat().st_size:
        raise FileNotFoundError(f"Missing cinematic player: {mpv}")

    def require(path):
        # GLB scene labels use "#". Some native image filenames contain it literally.
        source = path.split("#", 1)[0]
        file = assets / (source if source.endswith((".glb", ".gltf")) else path)
        if not file.is_file() or not file.stat().st_size:
            raise FileNotFoundError(f"Missing or empty runtime asset: {file}")

    game = read(assets / "game.json")
    for key in ("scene", "collision_scene", "world_metadata", "collision_metadata",
                "entity_metadata", "brush_hulls", "navigation_metadata"):
        require(game[key])
    for path in game["additional_scenes"]:
        require(path)
    key = read(assets / "map.json") if (assets / "map.json").is_file() else "origins"
    from zombie_maps import MAPS
    zone = MAPS[key][0]
    require("ui/mtl_t6_attach_rfo_reticle.svg")
    for path in ("world_visibility.json", "source-attachments.json", "source-viewmodel-clips.json"):
        require(path)
    if key == "origins":
        for path in ("model_export/veh_t6_dlc_mkiv_tank.collision.json", "images/zm_tomb_lut_win.ktx2",
                     "vision/zm_tomb.vision", "vision/zm_tomb_rain.vision", "vision/zm_tomb_snow.vision"):
            require(path)
    else:
        from track_map_shaders import check as check_shaders
        check_shaders(key, assets, reports)
        verify_moving_collision(assets / "collision-bevy.glb", game["environment"]["brush_entities"])
        for path in ("stations.json", "pack_camos.json", "path_endpoints.json", "fx_catalog.json",
                     "fx_shaders.json", "native_fx_source.wesl"):
            require(path)
        if not game["access"]["spawners"] or not game["access"]["spawns"] or not game["content"]["barriers"]:
            raise ValueError(f"Missing native admission or barricade data for {key}")
        for camo in read(assets / "pack_camos.json").values():
            require("materials/" + camo["material"] + ".json")
        for item in game["content"]["presentations"]:
            if item.get("scene"):
                require(item["scene"])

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
    if not recordings:
        raise ValueError(f"Missing {key} sound banks")
    for movie in movies.values():
        if movie is None:
            continue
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
    characters = ("dempsey", "nikolai", "richtofen", "takeo") if key == "origins" else ("engineer", "oldman", "reporter", "farmgirl")
    if not actors or not all(hands.get(c) for c in characters) or not clips:
        raise ValueError("Incomplete actor, hand or animation bindings")
    for bindings in hands.values():
        clips.update(bindings.values())
    sources = read(assets / "source-weapons.json")
    ui_ids = {image["id"] for image in weapons["ui_assets"]}
    presentations = {p["id"] for p in game["content"]["presentations"]}
    presentations.update(p["id"] for p in weapons.get("presentations", ()))
    weapon_ids = {w["id"] for w in weapons["weapons"]}
    for weapon in weapons["weapons"]:
        source = sources.get(weapon["id"].removeprefix("weapon."))
        if weapon.get("presentation") and not source:
            raise ValueError(f"Missing first-person weapon binding: {weapon['id']}")
        if key != "origins":
            for model in (weapon.get("presentation"), weapon.get("pickup"), weapon.get("ads_presentation"),
                          weapon.get("mine", {}).get("presentation")):
                if model and model not in presentations:
                    raise ValueError(f"Unbound weapon model on {weapon['id']}: {model}")
        if key != "origins" and source:
            mounted = weapon.get("attachments", {})
            for name, expected in source.get("attachments", {}).items():
                if name not in mounted or not expected.items() <= mounted[name].items():
                    raise ValueError(f"Missing native {name} binding for {weapon['id']}")
            for binding in mounted.values():
                for field in ("presentation", "ads_presentation"):
                    if model := binding.get(field):
                        if model not in presentations:
                            raise ValueError(f"Missing attachment model: {model}")
                        require("model_export/" + model.removeprefix("actor.") + ".native_model")
                for clip in binding.get("ads_animations", []):
                    if not all(clip in hands[character] for character in characters):
                        raise ValueError(f"Missing attachment aim animation: {clip}")
                if binding.get("alternate") and binding["alternate"] not in weapon_ids:
                    raise ValueError(f"Missing attachment alternate: {binding['alternate']}")
                if binding.get("ads_overlay") and binding["ads_overlay"] not in ui_ids:
                    raise ValueError(f"Missing attachment scope: {binding['ads_overlay']}")
    for weapon in sources.values():
        require(weapon["scene"])
        shader = weapon["info"].get("adsOverlayShader")
        if shader and "ui." + shader not in ui_ids:
            raise ValueError(f"Missing weapon scope: {shader}")
        clips.update(weapon["clip_bindings"].values())
        for part in weapon["parts"]:
            require(part["scene"])
    for clip in sorted(clips):
        require(clip)

    world = read(assets / "world.json")
    if world["baseName"] != zone:
        raise ValueError(f"Unexpected world {world['baseName']}, expected {zone}")
    if key != "origins":
        required = set(read(assets / "stations.json")["weapons"]) | {
            "weapon.m1911_zm", game["solo_revive"]["downed_weapon"],
        }
        required.update(i["action"]["weapon"] for i in game["content"]["interactions"]
                        if i["action"]["kind"] == "weapon")
        if required - weapon_ids:
            raise ValueError(f"Unavailable map weapons: {sorted(required - weapon_ids)}")
    for field in ("vertexFile", "vertexDataFile0", "vertexDataFile1", "indexFile",
                  "lightGridCoefficientsFile"):
        require(world[field])
    lighting = assets / world["modelVertexLightingFile"]
    expected = max((slot["byteOffset"] + slot["vertexCount"] * 4
                    for model in world["staticModels"] for slot in model["vertexLighting"]
                    if slot["vertexCount"]), default=0)
    if not lighting.is_file() or lighting.stat().st_size < expected:
        raise ValueError(f"Incomplete model lighting, expected at least {expected} bytes in {lighting}")
    grid = world["lightGrid"]
    axis = grid["rowAxis"]
    if grid["coeffCount"] <= 0 or grid["colorCount"] != 0:
        raise ValueError("Expected a coefficient-based light grid")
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
