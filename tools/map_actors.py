"""Resolve character and prop animation owners from the active solo zone set."""
import re
import json

HANDS = ("engineer", "farmgirl", "oldman", "reporter")
SPECIALS = {
    "zm_highrise_leaper": ["c_zom_leaper_body", "c_zom_leaper_head"],
    "zm_transit_screecher": ["c_zom_screecher_fb"],
    "zm_transit_avogadro": ["c_zom_avagadro_fb"],
    "zm_buried_ghost": ["c_zom_zombie_buried_ghost_woman_fb"],
    "zm_buried_sloth": ["c_zom_buried_sloth_fb"],
}


def actor_bindings(level, sources):
    models = {path.stem.removesuffix("_lod0") for src in sources
              for path in (src / "model_export").glob("*_lod0.glb")}
    actors = sorted(name for name in models if re.fullmatch(
        r"c_zom_zombie(?:\d_body\d+|_(?:civ_shorts|scientist|soldier)_body\d*|"
        r"_buried_(?:civilian|miner|sgirl)_body\d+(?:_nohat)?|_(?:chinese_|buried_(?:male|sgirl)_)?head\w*)",
        name))
    if not actors:
        raise ValueError(f"No basic zombie rigs for {level}")
    machines = {level + "_basic": actors}
    for key, members in SPECIALS.items():
        if key.startswith(level + "_"):
            machines[key] = members
    return {"machines": machines, "clips": {}}


def export_camos(sources, destination):
    bindings = {}
    for source in sources:
        for path in sorted((source / "camo").glob("*.json")):
            for group in json.loads(path.read_bytes())["camoMaterials"]:
                for entry in group["materials"]:
                    for item in entry.get("materialOverrides", []):
                        material = item["camoMaterial"].lstrip(",")
                        if not material.startswith("mc/mtl_weapon_camo_zombies"):
                            continue
                        bindings[item["baseMaterial"].lstrip(",")] = dict(
                            material=material, constants=entry["shaderConsts"][:4],
                            normal=entry["useNormalMap"], specular=entry["useSpecularMap"])
    if not bindings:
        raise ValueError("Missing Pack-a-Punch weapon materials")
    (destination / "pack_camos.json").write_text(json.dumps(bindings, sort_keys=True), encoding="utf-8")


def prop_bindings(models, clips):
    prefixes = {
        "p6_anim_zm_magic_box": "o_zombie_magic_box_",
        "p6_anim_zm_magic_box_fake": "o_zombie_magic_box_fake_",
        "p6_anim_zm_hr_elevator_common": "v_zombie_elevator_",
        "p6_anim_zm_hr_elevator_freight": "v_zombie_elevator_",
        "veh_t6_civ_bus_zombie": "v_zombie_bus_",
        "p6_anim_zm_bus_driver": "ai_zombie_bus_driver_",
        "fxanim_zom_bus_interior_mod": "fxanim_zom_bus_interior_",
        "p6_anim_zm_buildable_turbine": "o_zombie_buildable_turbine_",
        "p6_anim_zm_buildable_tramplesteam": "o_zombie_buildable_tramplesteam_",
        "p6_anim_zm_bu_cell_door": "o_zombie_sloth_",
        "p6_zm_bu_end_game_machine": "o_zombie_end_game_",
        "c_zom_zombie_buried_ghost_woman_fb": "ai_zombie_ghost_",
        "t6_wpn_zmb_monkey_bomb_world": "o_monkey_bomb_",
        "t6_wpn_zmb_chopper": "o_zmb_chopper_slice_",
    }
    for model in models:
        if model.startswith("p6_zm_bu_maze_switch_"):
            prefixes[model] = "o_zombie_maze_switch_"
        if model.startswith("fxanim_") and model.endswith("_mod"):
            prefixes[model] = model.removesuffix("_mod") + "_"
        if model.startswith("p6_anim_zm_barricade_board_"):
            prefixes[model] = "o_zombie_bus_board_" if "_bus_" in model else "o_zombie_board_"
    result = {model: sorted(c for c in clips if c.startswith(prefix))
              for model, prefix in prefixes.items() if model in models}
    poses = sorted(c for c in clips if c.startswith("pb_gen_m_") and c.endswith("_deathpose"))
    if poses:
        for model in models:
            if model.startswith("c_zom_player_") and model.endswith("_fb"):
                result[model] = poses.copy()
    for model in models:
        if model.startswith("c_zom_player_") and model.endswith("_dlc1_fb"):
            result.setdefault(model, []).append("pb_laststand_idle")
    return result
