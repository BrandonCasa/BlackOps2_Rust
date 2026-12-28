"""Package source animation channels for the shared Bevy scene animation system."""

from collections import defaultdict
from native_animation_inputs import correct_translations
from mp_arsenal_models import pieces


def body_actions(available):
    names = {"stand_alert", "stand_ads", "stand_shoot_walk_forward", "crouch_alert", "crouch_ads",
             "prone_aim", "prone_crawl", "sprint", "runjump_takeoff", "runjump_land", "standjump_takeoff"}
    for direction in ("left", "right", "forward", "back"):
        names.update((f"combatrun_{direction}_loop", f"crouch_run_{direction}", f"prone_crawl_{direction}"))
    return {key for name in names for style in ("", "_pistol", "_rpg")
            if (key := f"pb_{name}{style}") in available}


def grouping(soldiers, weapons, available):
    hands, bodies = set(), set()
    for group in soldiers["groups"].values():
        for rig in group.values():
            hands.add(rig["hands"])
            bodies.add(rig["body"])
    clips, models, sfx = defaultdict(set), defaultdict(set), set()
    models["body"] = bodies
    clips["body"] = body_actions(available)
    for gun in weapons.values():
        group = gun["view"]
        models[group].update(hands)
        models[group].update(pieces(gun, "view"))
        for config in (gun, *gun["variants"]):
            for field, name in config["actions"].items():
                if "Sound" in field:
                    sfx.add(name)
                elif name in available:
                    clips[group].add(name)
                else:
                    raise ValueError(f"{group} requires missing animation {name}")
    return clips, models, sfx


def skeleton(names, paths, source, cache):
    from cod.characters import skeleton_spec
    from cod.gltf import read_glb

    specs, offsets = [], {}
    for name in sorted(names):
        if name not in cache:
            scene, _ = read_glb(str(paths[name]))
            cache[name] = skeleton_spec(scene) if scene.get("skins") else None
        if not cache[name]:
            continue
        specs.append(cache[name])
        data = source[name]
        for bone, xyz in zip(data["boneNames"], data["localTranslations"], strict=True):
            offsets.setdefault(bone, xyz)
    return specs, dict(boneNames=list(offsets), localTranslations=list(offsets.values()))


def write_group(destination, raw, models, paths, source, cache):
    from cod.actors import write_clip_glb
    from cod.gltf import read_glb, write_glb

    specs, defaults = skeleton(models, paths, source, cache)
    write_clip_glb(str(destination), specs, raw)
    scene, data = read_glb(str(destination))
    exported = scene.get("animations", [])
    found = {animation["name"] for animation in exported}
    if missing := raw.keys() - found:
        raise ValueError(f"{destination.stem}: no matching joints for {sorted(missing)}")
    data = bytearray(data)
    for kind in {c.asset_type for c in raw.values()}:
        subset = [a for a in exported if raw[a["name"]].asset_type == kind]
        correct_translations({**scene, "animations": subset}, data, defaults, kind)
    write_glb(str(destination), scene, data)
    return [a["name"] for a in exported]


def export_clips(sources, output, paths, frames, actors, weapons):
    from cod.animations import decode

    folder = output / "clips"
    folder.mkdir(exist_ok=True)
    available = {p.name.lower(): p for src in sources for p in (src / "xanim").glob("*") if p.is_file()}
    clips, models, sfx = grouping(actors, weapons, available)
    result, cache = {}, {}
    for group in sorted(clips):
        # Load one small pack when the player equips a weapon. Variants share the same skin.
        names = sorted(clips[group] - result.keys())
        if not names:
            continue
        raw = {n: decode(available[n].read_bytes(), n) for n in names}
        target = folder / (group + ".glb")
        ordered = write_group(target, raw, models[group], paths, frames, cache)
        for index, name in enumerate(ordered):
            clip = raw[name]
            notes = []
            for event, frame in clip.notetracks:
                if event.lower().startswith("sndnt#"):
                    alias = event.split("#", 1)[1].lower()
                    notes.append([round(frame / clip.fps, 5), alias])
                    sfx.add(alias)
            path = f"library://multiplayer/arsenal/clips/{target.name}#Animation{index}"
            result[name] = dict(path=path, seconds=round(clip.frames / clip.fps, 5), notes=notes)
    return result, sfx
