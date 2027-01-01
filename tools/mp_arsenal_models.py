"""Select first-person and world rigs for every multiplayer loadout and faction."""

import csv
from pathlib import Path


STREAKS = {
    "spyplane": "veh_t6_drone_uav",
    "rcbomb": "veh_t6_drone_rcxd",
    "missile_drone": "veh_t6_drone_hunterkiller",
    "supply_drop": "t6_wpn_supply_drop_ally",
    "counteruav": "veh_t6_drone_cuav",
    "microwave_turret": "t6_wpn_turret_ads_world",
    "remote_missile": "projectile_hellfire_missile",
    "planemortar": "veh_t6_air_a10f",
    "auto_turret": "t6_wpn_turret_sentry_gun",
    "qrdrone": "veh_t6_drone_quad_rotor_mp",
    "ai_tank_drop": "veh_t6_drone_tank",
    "helicopter_comlink": "veh_t6_air_attack_heli_mp_dark",
    "spyplane_direction": "veh_t6_drone_pegasus_mp",
    "helicopter_guard": "veh_t6_drone_overwatch_dark",
    "straferun": "veh_t6_air_fa38_killstreak",
    "remote_mortar": "veh_t6_drone_pegasus_mp",
    "helicopter_player_gunner": "veh_t6_air_v78_vtol_killstreak",
    "dogs": "german_shepherd_vest",
    "missile_swarm": "veh_t6_drone_hunterkiller",
}
OBJECTIVES = (
    "fxuse_oneflag_flagbase_cylinder", "p6_dogtags", "p6_dogtags_friend", "p_glo_scavenger_pack",
    "p_glo_scavenger_pack_obj", "t6_wpn_briefcase_bomb_world", "t6_wpn_drop_box",
    "t6_wpn_drop_box_panel", "t6_wpn_uav_radio_world",
    "prop_suitcase_bomb", "t6_wpn_supply_drop_hq",
)
FACTIONS = {"seals": "seal6", "cd": "cordis", "pla": "pla", "isa": "isa", "fbi": "fbi", "pmc": "pmc"}
ROLES = ("assault", "smg", "lmg", "sniper", "shotgun")


def actors(sources, names):
    path = next(s / "mp/mapstable.csv" for s in reversed(sources) if (s / "mp/mapstable.csv").is_file())
    uniforms = {"mp_downhill": "_snw", "mp_frostbite": "_snw", "mp_dig": "_ca", "mp_uplink": "_w"}
    teams = {}
    with path.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.reader(f):
            if row[0].startswith("mp_") or row[0] == "default":
                teams[row[0]] = [FACTIONS[side] + uniforms.get(row[0], "") for side in row[1:3]]
    groups = {}
    for faction in sorted(set().union(*teams.values())):
        prefix, _, suffix = faction.partition("_")
        options = sorted(n for n in names if f"_mp_{prefix}_" in n and n.startswith("c_"))
        group = {}
        for role in ROLES:
            variants = (role + "_" + suffix, role) if suffix else (role,)
            full = next(n for r in variants for n in options if n.endswith(f"_{prefix}_{r}_fb"))
            sleeves = (["shortsleeve", "armorsleeve", "longsleeve"] if role in ("smg", "shotgun")
                       else ["longsleeve", "armorsleeve", "shortsleeve"])
            variants = [v + "_" + suffix for v in (role, *sleeves)] if suffix else []
            hands = next(n for r in (*variants, role, *sleeves)
                         for n in options if n.endswith(f"_{prefix}_{r}_viewhands"))
            group[role] = dict(body=full, hands=hands)
        groups[faction] = group
    return dict(teams=teams, groups=groups)


def model_names(sources):
    return {p.name.removesuffix("_lod0.glb"): p
            for src in sources for p in (src / "model_export").glob("*_lod0.glb")}


def object_models(names, guns, items):
    active = {key: guns[key] for key in items["specs"]}
    world = {key: g["worldModel"] for key, g in active.items() if g["worldModel"]}
    projectile = {key: g["projectileModel"] for key, g in active.items() if g["projectileModel"] in names}
    streak = dict(STREAKS, minigun=world["minigun_mp"], m32=world["m32_mp"])
    objective = {name: name for name in names if name.startswith("mp_flag_") or name in OBJECTIVES}
    return dict(world=world, projectile=projectile, streak=streak, objective=objective)


def piece(record, view, slot=""):
    key = ("attachViewModel" if view else "attachWorldModel") if slot else ("viewModel" if view else "worldModel")
    model = record.get(key + slot)
    if not model:
        return None

    def axes(labels):
        return [float(record.get(f"{key}Offset{axis}{slot}", 0)) for axis in labels]

    return dict(model=model, tag=record.get(key + "Tag" + slot) or "j_gun",
                offset=axes("XYZ"), angles=axes(("Pitch", "Yaw", "Roll")))


def actions(info):
    return {key: value.lower() for key, value in info.items()
            if value and (key.endswith(("Anim", "AnimLeft", "AnimRight")) or key.startswith("dtp_")
                          or key in ("fireSoundPlayer", "fireSound", "emptyFireSound", "emptyFireSoundPlayer",
                                     "loopFireSoundPlayer", "loopFireSound", "loopFireEndSoundPlayer",
                                     "loopFireEndSound", "startFireSoundPlayer", "startFireSound"))}


def weapon(info, mods):
    base = actions(info)
    result = dict(view=info["gunModel"], world=info["worldModel"], slots=[], variants=[],
                  hide=info.get("hideTags", "").split(), actions=base)
    for slot in range(1, 9):
        view = piece(info, True, str(slot))
        world = piece(info, False, str(slot))
        if view or world:
            result["slots"].append(dict(index=slot, view=view, world=world))
    for name in info.get("attachmentUniques", "").split():
        if name not in mods:
            continue
        mod = mods[name]
        types = name.rsplit("_", 1)[-1].split("+")
        if types == ["none"]:
            continue
        changes = {k: v for k, v in actions(mod).items() if base.get(k) != v}
        one = len(types) == 1
        variant = dict(requires=types, actions=changes,
                       view=piece(mod, True) if one else None,
                       world=piece(mod, False) if one else None,
                       hide=mod.get("hideTags", "").split() if one else [],
                       replace_optic=bool(one and mod.get("disableBaseWeaponAttachment")),
                       replace_mag=bool(one and mod.get("disableBaseWeaponClip")))
        if changes or any(variant[k] for k in ("view", "world", "hide", "replace_optic", "replace_mag")):
            result["variants"].append(variant)
    result["variants"].sort(key=lambda v: len(v["requires"]))
    return result


def pieces(w, side):
    yield w[side]
    for group in (*w["slots"], *w["variants"]):
        if group[side]:
            yield group[side]["model"]


def used_models(objects, soldiers, weapons):
    names = set().union(*(lookup.values() for lookup in objects.values()))
    for group in soldiers["groups"].values():
        for rig in group.values():
            names.update(rig.values())
    for gun in weapons.values():
        for side in ("view", "world"):
            names.update(pieces(gun, side))
    return names - {""}


def prepare_materials(scene, images):
    """Retain compressed color/normal textures and distinguish optics from opaque metal."""
    def texture(image):
        textures = scene.setdefault("textures", [])
        refs = scene.setdefault("images", [])
        textures.append(dict(source=len(refs)))
        refs.append(dict(uri=f"../images/{image}.dds"))
        return dict(index=len(textures) - 1)

    for material in scene.get("materials", []):
        name = material["name"]
        if name in images.materials and name.startswith("mc/mtl_") and any(
                marker in name for marker in ("_wpn_", "_attach_", "_weapon_")):
            images.surfaces.add(name)
        pbr = material.setdefault("pbrMetallicRoughness", {})
        if "baseColorTexture" not in pbr and name in images.materials:
            maps = images.textures(name)
            if color := maps.get("colorMap") or maps.get("Color_Map"):
                pbr.update(baseColorTexture=texture(color), metallicFactor=0)
            if normal := maps.get("normalMap"):
                material["normalTexture"] = texture(normal)
        if "clan_tag" in name or "player_icon" in name:
            # There is no personal emblem until the user selects one.
            material.update(alphaMode="MASK", alphaCutoff=.5)
            pbr["baseColorFactor"] = [1, 1, 1, 0]
        elif any(mark in name for mark in ("_reticle", "_crosshair", "_lens", "_glass", "_shade")):
            material["alphaMode"] = "BLEND"
            if "_reticle" in name or "_crosshair" in name:
                if "baseColorTexture" in pbr:
                    material.update(emissiveTexture=pbr["baseColorTexture"], emissiveFactor=[1, .08, .02])
            else:
                pbr["baseColorFactor"] = [1, 1, 1, .2]
                pbr["roughnessFactor"] = .15
        elif "_alpha" in name or "_hair" in name:
            material.update(alphaMode="MASK", alphaCutoff=.45)
        elif "tritium" in name and "baseColorTexture" in pbr:
            material.update(emissiveTexture=pbr["baseColorTexture"], emissiveFactor=[.75] * 3)
        elif "_wpn_" in name or "_attach_" in name:
            pbr.update(metallicFactor=.25, roughnessFactor=.54)


def export_models(sources, paths, used, images, output, zone, temporary):
    from cod.gltf import read_glb, write_glb

    if missing := used - paths.keys():
        raise ValueError(f"Missing multiplayer models: {sorted(missing)}")
    meshes = output / "models"
    meshes.mkdir(exist_ok=True)
    textures = set()
    roots = {}
    for name in sorted(used):
        scene, data = read_glb(str(paths[name]))
        prepare_materials(scene, images)
        for texture in scene.get("images", []):
            textures.add(Path(texture["uri"]).stem)
        if scene.get("skins"):
            node = scene["nodes"][scene["skins"][0]["joints"][0]]
            roots[name] = dict(name=node["name"], rotation=node.get("rotation", [0, 0, 0, 1]))
        write_glb(str(meshes / (name + ".glb")), scene, data)
    textures.update(images.surface_textures())
    images.recover(sources, zone, temporary, textures)
    for name in sorted(textures):
        images.require(name)
    return roots
