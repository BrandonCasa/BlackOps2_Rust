"""Gameplay catalogs for the installed solo scenario and its source animation set."""
import collections
import copy
import math
import shutil

from map_gameplay import INCH, ORIGINS, load, save, xyz


def motion(track):
    delta = track.get("delta_translation")
    if not delta:
        return []
    return [[frame / track["fps"], *xyz(v)] for frame, v in zip(delta["indices"], delta["values"])]


def lengths(track):
    notes = collections.defaultdict(list)
    fps = track["fps"]
    for event, frame in track["notetracks"]:
        notes[event].append(frame / fps)
    duration = track["frames"] / fps
    return dict(seconds=notes.get("end", [duration])[0], duration=duration,
                hits=notes["fire"], stops=notes["stop"])


def hit_regions(root, model, regions):
    data = load(root / "model_export" / (model + ".native_model"))
    for name, bone in zip(data["boneNames"], data["boneInfo"]):
        if name not in regions or bone[9] <= 0:
            continue
        lo, hi = xyz(bone[:3]), xyz(bone[3:6])
        lo[2], hi[2] = hi[2], lo[2]
        yield dict(id=f"{model}.{name}", presentation="actor." + model,
                   joint=name, region=regions[name], bounds=[lo, hi],
                   sphere=[*xyz(bone[6:9]), bone[9] * INCH ** 2])


def variants(zone, models):
    bodies = [model for model in models if "_body" in model and not model.endswith("_nohat")]
    heads = [model for model in models if "_head" in model]
    groups = collections.Counter()
    for body in bodies:
        if zone == "zm_highrise":
            group = 3 if "soldier" in body else 2 if "scientist" in body else 1
            choices = [h for h in heads if group == 3 or "helmet" not in h]
        elif zone == "zm_transit":
            group = int(body.split("_body")[0][-1])
            choices = heads
        else:
            group = 3 if "sgirl" in body else 2 if "miner" in body else 1
            choices = [h for h in heads if ("sgirl" in h) == (group == 3)]
        ident = f"actor_{zone}_basic_{group:02}"
        index = groups[group]
        if zone == "zm_buried" and group != 3:
            ident += f"_char_{index + 1:02}"
            index = 0
        groups[group] += 1
        for head in choices:
            yield body, head, ident, index


# Path animscripts dispatch these node names to differently named state aliases.
TRAVERSAL_ALIASES = {
    "dierise_chrest_jump_down": "dierise_chrest_interior_high_to_low",
    "dierise_chrest_jump_down_2": "dierise_chrest_interior_alt_down",
    "dierise_chrest_jump_up": "dierise_chrest_interior_low_to_high",
    "dierise_chrest_jump_up_2": "dierise_chrest_interior_alt_up",
    "dierise_counter_from_stools": "dierise_round_counter_from_stools",
    "dierise_counter_to_stools": "dierise_round_counter_to_stools",
    "dierise_escape_hallway": "dierise_escape_elevator_hallway",
    "dierise_jump_ac_unit": "dierise_blue_ac_unit",
    "mantle_over_40": "barrier_walk",
    "mantle_over_40_hurdle": "barrier_run",
}


def enemies(level):
    root = level.root
    template = load(ORIGINS / "enemies.json")["enemies"][0]
    regions = {v["joint"]: v["region"] for v in template["hit_regions"]}
    sources = load(root / "source-actors.json")["machines"]
    scenes = {e["model"]: e for e in load(root / "source-actor-clips.json")}
    paths = sorted({n["animscript"] for n in level.nodes if n["type"] == 17})
    catalog = dict(presentations=[], animations=[], enemies=[])
    archetypes = set()
    for machine, models in sources.items():
        folder = root / "actors" / machine
        states = load(folder / "source-states.json")
        tracks = load(folder / "source-tracks.json")
        special = machine.removeprefix(level.zone + "_")
        aliases = collections.defaultdict(list)
        for key, state in states.items():
            if key.startswith("zm_traverse") and "crawl" not in key and "no_restart" not in key:
                for alias, name in state["clips"]:
                    aliases[alias].append(name)
        by_model = {}
        for model in models:
            scene = scenes[model]
            presentation = level.presentations.pop("actor." + model)
            catalog["presentations"].append(presentation)
            by_model[model] = {}
            for entry in scene["tracks"]:
                if not entry.get("animation_path"):
                    continue
                name = entry["name"]
                track = tracks[name]
                anim = "animation." + model + "." + name
                by_model[model][name] = anim
                presentation["animations"].append(anim)
                catalog["animations"].append(dict(
                    id=anim, path=entry["animation_path"], skeleton=presentation["id"],
                    seconds=track["frames"] / track["fps"], looping=track.get("looped", False),
                    notifications=[dict(event=event, seconds=frame / track["fps"])
                                   for event, frame in track["notetracks"]]
                    if special == "leaper" else []))
        if special == "basic":
            roster = variants(level.zone, models)
        else:
            roster = [(models[0], models[1] if len(models) > 1 else None, "actor_" + machine, None)]
        for body, head, archetype, index in roster:
            def clips(state):
                return [name for _, name in states.get("zm_" + state, {}).get("clips", [])
                        if name in by_model[body]]

            def animation(name):
                return by_model[body][name]

            def first(*keys):
                return next((animation(name) for key in keys for name in clips(key)), None)

            locomotion, combat, traversals = {}, {}, {}
            for key in template["locomotion_states"]:
                names = clips("move_" + key)
                if names:
                    locomotion[key] = [animation(n) for n in names]
            for key in (*template["combat_states"], "shield_melee", "shield_melee_crawl"):
                names = clips(key)
                if names:
                    combat[key] = [dict(animation=animation(n), **lengths(tracks[n])) for n in names]
            for path in paths:
                key = path.removeprefix("zm_")
                names = aliases.get(TRAVERSAL_ALIASES.get(key, key)) or aliases.get(path)
                if not names:
                    continue
                traversals[path] = [dict(animation=animation(n), seconds=lengths(tracks[n])["duration"],
                                         motion=motion(tracks[n])) for n in names if n in by_model[body]]
            if special == "leaper":
                entrances = {(state if alias is None else "leap_" + alias): clip
                             for state, definition in states.items()
                             if state.startswith(("zm_wall_", "zm_spawn_elevator_", "zm_building_leap"))
                             for alias, clip in definition["clips"]}
                for key, clip in entrances.items():
                    track = tracks[clip]
                    traversals[key] = [dict(animation=animation(clip),
                                            seconds=lengths(track)["duration"], motion=motion(track))]
            actions = dict(idle=first("idle", "player_idle", "chamber_idle", "move_walk", "move_super_sprint"),
                           walk=first("move_walk", "move_super_sprint"),
                           run=first("move_run", "move_super_sprint"),
                           sprint=first("move_sprint", "move_super_sprint", "move_run"),
                           attack=first("walk_melee", "melee_attack", "headpull"),
                           death=first("death", "exit", "cower_idle"))
            if special == "basic":
                archetypes.add(archetype)
                ident = "enemy.zombie" if index == 0 and len(archetypes) == 1 and not any(
                    e["id"] == "enemy.zombie" for e in catalog["enemies"]) else f"enemy.{body}.{head}"
            else:
                ident = "enemy." + special
            enemy = dict(template, id=ident, presentation="actor." + body, parts=[],
                         family=level.zone if special == "basic" else special,
                         archetype=archetype, character_group=archetype, character_index=index,
                         locomotion_states=locomotion, combat_states=combat, traversals=traversals,
                         animation_actions={k: v for k, v in actions.items() if v},
                         hit_regions=list(hit_regions(root, body, regions)))
            if special == "leaper":
                enemy.update(health=400, damage=30,
                             physics=dict(radius=15 * INCH, height=24 * INCH, crawler_height=24 * INCH))
            if head:
                enemy["parts"].append(dict(presentation="actor." + head,
                                           socket="j_spine4", root_joint="j_spine4"))
                enemy["hit_regions"].extend(hit_regions(root, head, regions))
            for action in ("attack", "death"):
                if actions[action]:
                    timing = lengths(tracks[actions[action].rsplit(".", 1)[1]])
                    enemy[action + "_seconds"] = timing["seconds"]
                    if action == "attack":
                        enemy["attack_hits"] = timing["hits"]
            catalog["enemies"].append(enemy)
    save(root / "enemies.json", catalog)
    return sorted(archetypes)


ACTIONS = {
    "idle": "idleAnim", "idle_empty": "emptyIdleAnim", "last_shot": "lastShotAnim",
    "rechamber": "rechamberAnim", "ads_fire": "adsFireAnim", "ads_last_shot": "adsLastShotAnim",
    "ads_rechamber": "adsRechamberAnim", "prime": "holdFireAnim", "fire": "fireAnim",
    "reload": "reloadAnim", "reload_empty": "reloadEmptyAnim", "reload_start": "reloadStartAnim",
    "reload_end": "reloadEndAnim", "equip": "raiseAnim", "unequip": "dropAnim",
    "melee": "meleeAnim", "sprint_enter": "sprintInAnim", "sprint_loop": "sprintLoopAnim",
    "sprint_leave": "sprintOutAnim",
}
for suffix, empty in (("", ""), ("_empty", "Empty")):
    for key, direction in (("enter", "In"), ("loop", "Forward"), ("back", "Back"),
                           ("right", "Right"), ("left", "Left"), ("leave", "Out")):
        ACTIONS["prone_" + key + suffix] = f"crawl{empty}{direction}Anim"
    for key, direction in (("enter", "in"), ("loop", "loop"), ("leave", "out")):
        ACTIONS["dive_" + key + suffix] = "dtp" + suffix + "_" + direction


def emp_grenade(info, template):
    # Material indices match the engine's collision surface table.
    surfaces = ("Default Bark Brick Carpet Cloth Concrete Dirt Flesh Foliage Glass Grass Gravel Ice "
                "Metal Mud Paper Plaster Rock Sand Snow Water Wood Asphalt Ceramic Plastic Rubber "
                "Cushion Fruit PaintedMetal RiotShield Slush Player").split()

    def bounce(axis):
        return [float(info.get(axis + name + "Bounce") or 0.) for name in surfaces]

    return dict(
        slot="tactical", initial=int(info["clipSize"]), capacity=int(info["maxAmmo"]), round_award=0,
        prime_seconds=float(info["holdFireTime"]), throw_seconds=float(info["fireTime"]),
        release_delay=float(info["fireDelay"]), fuse_seconds=float(info["fuseTime"]),
        speed=float(info["projectileSpeed"]) * INCH, up_speed=float(info["projectileSpeedUp"]) * INCH,
        radius=float(info["explosionRadius"]) * INCH, inner_radius=0.,
        inner_damage=int(info["explosionInnerDamage"]), outer_damage=int(info["explosionOuterDamage"]),
        tangent_bounce=bounce("parallel"), normal_bounce=bounce("perpendicular"),
        collision_radius=template["throwable"]["collision_radius"],
        cook_in_hand=info.get("cookOffHold") == "1", sticky=False)


def weapon_mechanics(info, spec, mechanics, reserve, penetration, impacts):
    def n(key):
        return float(info.get(key) or 0)

    def times(*keys):
        return [n(key + "Time") for key in keys]

    kind = spec["weaponType"]
    delivery = {"melee": "melee", "bullet": "hitscan", "projectile": "projectile"}.get(kind, "equipment")
    fire = spec["fireType"]
    rate = dict(mode="automatic" if fire in ("Full Auto", "Jetgun") else "semi")
    if "Burst" in fire:
        rate = dict(mode="burst", shots=int(fire[0]))
    hit = spec["locationDamage"]
    damage = spec["damage"]
    # MP 007980c4 / ZM 00796614 map the initial zoom selection (0) to FOV3.
    fov = n("adsZoomFov3")
    mechanics.update(
        fire=rate, delivery=delivery, starting_reserve=reserve,
        weapon_class=spec["weaponClass"], minimum_damage=int(damage["min"]),
        damage_range=[damage["maxRange"] * INCH, damage["minRange"] * INCH],
        hit_multipliers=[hit.get(k, 1.) for k in (
            "none", "helmet", "head", "neck", "torsoUpper", "torsoMiddle", "torsoLower",
            "rightArmUpper", "leftArmUpper", "rightArmLower", "leftArmLower", "rightHand",
            "leftHand", "rightLegUpper", "leftLegUpper", "rightLegLower", "leftLegLower",
            "rightFoot", "leftFoot", "gun")] + [0.],
        pellets=max(1, spec["shotCount"]), penetration=penetration.get(spec["penetrateType"]),
        impact_type=impacts.get(info.get("impactType"), 0),
        ads_fov=math.degrees(2 * math.atan(.75 * math.tan(math.radians(fov) / 2))),
        ads_seconds=times("adsTransIn", "adsTransOut"),
        ads_enabled=info.get("aimDownSight") == "1",
        ads_zoom_fraction=[n("adsZoomInFrac"), n("adsZoomOutFrac")],
        sprint_seconds=times("sprintIn", "sprintLoop", "sprintOut"),
        crawl_seconds=times("crawlIn", "crawlForward", "crawlBack", "crawlRight", "crawlLeft",
                            "crawlOut", "crawlOutFire"),
        dive_seconds=times("dtpIn", "dtpLoop", "dtpOut"),
        movement=[n("moveSpeedScale"), n("adsMoveSpeedScale")],
        empty_reload=n("reloadEmptyTime"), shell_reload=info.get("segmentedReload") == "1",
        shell_seconds=n("reloadAddTime"), reload_start_seconds=n("reloadStartTime"),
        reload_start_insert=n("reloadStartAddTime"), reload_end_seconds=n("reloadEndTime"),
        reload_transfer_seconds=times("reloadAdd", "reloadEmptyAdd"),
        equip_seconds=n("raiseTime"), unequip_seconds=n("dropTime"),
        dual_wield=info.get("dualWield") == "1",
        projectile_speed=n("projectileSpeed") * INCH, projectile_up_speed=n("projectileSpeedUp") * INCH,
        projectile_lifetime=n("projectileLifetime"), explosion_radius=n("explosionRadius") * INCH,
        explosion_damage=[int(n("explosionInnerDamage")), int(n("explosionOuterDamage"))],
        projectile_trail=info.get("projTrailEffect") or None,
        projectile_loop=info.get("projectileSound") or None,
        projectile_effect=info.get("projExplosionEffect") or None,
        melee_seconds=[n("meleeDelay"), n("meleeTime")], fuse_seconds=n("fuseTime"),
        player_damage=[int(n("playerDamage")), int(n("minPlayerDamage"))],
    )
    if info.get("altWeapon"):
        mechanics["alternate"] = "weapon." + info["altWeapon"]


def attachment_bindings(sources, root, clips):
    from cod.equiv import parse_infostring

    # Like the weapon records, later zone and patch definitions take priority.
    def records(folder):
        return {p.name: parse_infostring(p.read_bytes()) for src in sources
                for p in (src / folder).glob("*") if p.is_file()}

    shared = records("attachment")
    unique = records("attachmentunique")

    def bindings(info):
        result = {}
        for name in info.get("attachmentUniques", "").split():
            # The solo station selects one attachment at a time.
            if "+" in name or name.endswith("_none"):
                continue
            entry = unique[name]
            kind = entry["attachmentType"]
            model = entry.get("viewModel")
            if model and not (root / "model_export" / (model + "_lod0.glb")).is_file():
                # Common banks also list models absent from this solo map.
                continue
            hide = entry.get("hideTags", "").split()
            if entry.get("disableBaseWeaponAttachment"):
                piece = info["attachViewModel1"]
                hide.append(load(root / "model_export" / (piece + ".native_model"))["boneNames"][0])
            data = dict(hide_tags=hide)
            if model:
                data.update(presentation="actor." + model,
                            offset=[entry["viewModelOffset" + axis] * INCH for axis in "XYZ"],
                            rotation=[math.radians(entry["viewModelOffset" + axis])
                                      for axis in ("Pitch", "Yaw", "Roll")])
                if ads := entry.get("viewModelADS"):
                    data["ads_presentation"] = "actor." + ads
            if alternate := entry.get("altWeapon"):
                data["alternate"] = "weapon." + alternate
            if shader := entry.get("adsOverlayShader"):
                data["ads_overlay"] = "ui." + shader
            pair = [entry.get(k, "").lower() for k in ("adsUpAnim", "adsDownAnim")]
            if all(name in clips for name in pair):
                data["ads_animations"] = pair
            optic = shared[kind]
            switch = [optic["altScopeADSTransInTime"], optic["altScopeADSTransOutTime"]]
            if all(t > 0 for t in switch):
                # Hybrid optics switch between the alternate sight and the
                # weapon's base FOV. Slot 2 is for variable magnification.
                data["alt_scope_seconds"] = switch
                fov = (optic["adsZoomFov1"], float(info["adsZoomFov3"]))
            else:
                fov = dict.fromkeys(optic["adsZoomFov" + k] for k in "123")
            angles = [math.degrees(2 * math.atan(.75 * math.tan(math.radians(v) / 2)))
                      for v in fov if v > 1]
            if angles:
                data["ads_fov"] = angles
            fractions = [optic["adsZoomInFrac"], optic["adsZoomOutFrac"]]
            if angles or any(fractions):
                data["ads_zoom_fraction"] = fractions
            result[kind] = data
        return result

    return bindings


def bind_attachments(weapon, source):
    if "attachments" not in source:
        return
    bindings = source["attachments"]
    attachments = weapon.get("attachments", {})
    # Some shared entries alias a reflex sight to extbarrel. The map's
    # attachmentType determines which selection actually mounts the sight.
    for name, item in attachments.items():
        if item.get("presentation") and name not in bindings:
            attachments[name] = copy.deepcopy(attachments.get("defaultattachment", {}))
    for name, binding in bindings.items():
        # Keep fields absent from the map record, such as selector overrides.
        attachments.setdefault(name, {}).update(binding)
    if attachments:
        weapon["attachments"] = attachments


def scope_overlays(root, facts, images):
    # The shared catalog only knows the optics available on Origins.
    present = {image["id"] for image in images}
    shaders = {source["info"].get("adsOverlayShader") for source in facts.values()}
    shaders.update(binding["ads_overlay"].removeprefix("ui.") for source in facts.values()
                   for binding in source.get("attachments", {}).values() if binding.get("ads_overlay"))
    for shader in sorted(filter(None, shaders)):
        ident = "ui." + shader
        if ident in present:
            continue
        material = load(root / "materials" / (shader + ".json"))
        texture, = [t for t in material["textures"] if t.get("name") == "colorMap"]
        path = "images/" + texture["image"] + ".ktx2"
        if not (root / path).is_file() and not (root / path).with_suffix(".dds").is_file():
            raise ValueError(f"Missing scope overlay texture for {shader}: {path}")
        images.append(dict(id=ident, path=path, material=shader, sampler=texture["samplerState"]))


def weapons(level):
    root = level.root
    facts = load(root / "source-weapons.json")
    clips = load(root / "source-viewmodel-clips.json")
    hands = load(root / "source-hands.json")["engineer"]
    strings = {s["key"]: s["text"] for s in level.content["localized_strings"]}
    shared = load(ORIGINS / "weapons.json")
    strings.update((s["key"], s["text"]) for s in shared["localized_strings"])
    templates = {e["id"][7:]: e for e in shared["weapons"]}
    catalog = dict(weapons=[], presentations=[], animations=[], ui_assets=[],
                   definitions=[], localized_strings=[])
    penetration, impacts = {}, {}
    for key in sorted(facts.keys() & templates.keys()):
        m = templates[key]["mechanics"]
        penetration[facts[key]["spec"]["penetrateType"]] = m.get("penetration")
        impacts[facts[key]["info"].get("impactType")] = m.get("impact_type", 0)
    for name, source in facts.items():
        info, spec = source["info"], source["spec"]
        key = "weapon." + name
        weapon = copy.deepcopy(templates.get(name, {}))
        bind_attachments(weapon, source)
        # The shared catalogs reference the Origins-specific actor IDs.
        # A deployed Claymore has a different mesh from its stowed pickup.
        if weapon.get("mine"):
            planted = "actor." + info["projectileModel"].lstrip(",")
            if planted not in level.presentations:
                raise ValueError(f"Missing deployed {name} model {planted}")
            weapon["mine"]["presentation"] = planted
        if any(part.get("ads") for part in source.get("parts", [])):
            # The native slot-8 optic switches in place on the weapon rig.
            weapon.pop("ads_presentation", None)
        label = info.get("displayName", "")
        gun = "actor.weapon_" + name
        model = info.get("worldModel", "").lstrip(",")
        pickup = "actor.pickup_" + name if "actor." + model in level.presentations else None
        if pickup:
            catalog["presentations"].append(dict(level.presentations["actor." + model], id=pickup))
        magazine = int(info.get("clipSize") or 0)
        scale = magazine if info.get("ammoCountClipRelative") == "1" else 1
        reserve = int(info.get("maxAmmo") or 0) * scale
        starting = min(reserve, int(info.get("startAmmo") or 0) * scale)
        mechanics = weapon.setdefault("mechanics", {})
        if name not in templates:
            weapon_mechanics(info, spec, mechanics, starting, penetration, impacts)
        if name == "emp_grenade_zm":
            frag = templates["frag_grenade_zm"]
            mechanics["projectile_clipmask"] = frag["mechanics"]["projectile_clipmask"]
            weapon["throwable"] = emp_grenade(info, frag)
        upgrade = level.rules["weapons"].get(name, {}).get("upgrade")
        dual = info.get("DualWieldWeapon")
        damage = int(spec["damage"]["max"])
        if spec["weaponType"] == "melee":
            damage = int(spec["damage"]["melee"])
        default_category = {"projectile": "explosive", "melee": "melee",
                            "grenade": "explosive"}.get(spec["weaponType"], "bullet")
        group = weapon.get("ammo_group") or "ammo." + name
        weapon.update(
            id=key, name=strings.get(label) or weapon.get("name") or label or name,
            localization_key=label, presentation=gun, pickup=pickup,
            damage=damage, category=weapon.get("category", default_category),
            magazine=magazine, reserve=reserve, fire_interval=float(info.get("fireTime") or 0),
            reload_seconds=float(info.get("reloadTime") or 0),
            upgraded="weapon." + upgrade if upgrade in facts else None,
            dual_weapon="weapon." + dual if dual in facts else None,
            ammo_group=group, animation_actions={},
        )
        if "hud" not in weapon:
            weapon["hud"] = dict(
                center="ui." + info["reticleCenter"] if info.get("reticleCenter") else None,
                side="ui." + info["reticleSide"] if info.get("reticleSide") else None,
                center_size=float(info.get("reticleCenterSize") or 0),
                side_size=float(info.get("reticleSideSize") or 0),
                side_position=float(info.get("reticleSidePos") or 0),
                minimum_offset=float(info.get("reticleMinOfs") or 0),
                keep_when_ads=info.get("reticleKeepWhenADS") == "1",
                low_ammo_fraction=float(info.get("lowAmmoWarningThreshold") or .33))
        presentation = dict(id=gun, scene=source["scene"], sounds=[], animations=[])
        for action, field in ACTIONS.items():
            clip = (info.get(field) or info.get(field + "Left", "")).lower()
            if action == "prime" and not clip:
                clip = info.get("pullbackAnim", "").lower()
            path = source["clip_bindings"].get(clip) or hands.get(clip)
            if not path or clip not in clips or not clips[clip]["frames"]:
                continue
            ident = "animation.weapon_" + name + "." + clip
            weapon["animation_actions"][action] = ident
            if ident not in presentation["animations"]:
                presentation["animations"].append(ident)
                track = clips[clip]
                catalog["animations"].append(dict(id=ident, path=path, skeleton=gun,
                    seconds=track["duration"], looping=track["looped"], notifications=[]))
        catalog["weapons"].append(weapon)
        catalog["presentations"].append(presentation)
        if group not in catalog["definitions"]:
            catalog["definitions"].append(group)
    (root / "ui").mkdir(exist_ok=True)
    for image in shared["ui_assets"]:
        if image["path"].endswith(".svg"):
            shutil.copyfile(ORIGINS / image["path"], root / image["path"])
        if (root / image["path"]).exists() or (root / image["path"]).with_suffix(".dds").exists():
            catalog["ui_assets"].append(image)
    scope_overlays(root, facts, catalog["ui_assets"])
    save(root / "weapons.json", catalog)
