"""Build the small server-side multiplayer catalog from local zone tables."""

from collections import Counter
import csv
import json
import math
from pathlib import Path
import re

from map_loadouts import ORIGINS, emp_grenade, weapon_mechanics

CATALOG = Path(__file__).resolve().parents[1] / "gameplay/multiplayer/arsenal.json"
INCH = .0254
CATEGORIES = {
    "smg": "Submachine Guns", "assault": "Assault Rifles", "cqb": "Shotguns",
    "lmg": "Light Machine Guns", "sniper": "Sniper Rifles", "pistol": "Pistols",
    "launcher": "Launchers", "special": "Specials",
}
# Preserve the slot and unlock order in the class editor.
CATEGORIES_ORDER = tuple(CATEGORIES.values())


def table(sources, name):
    path = next(s / "mp" / name for s in reversed(sources) if (s / "mp" / name).is_file())
    with path.open(encoding="utf-8-sig", newline="") as source:
        return [row for row in csv.reader(source) if row[0].isdigit()]


def records(sources, folder):
    from cod.viewmodel import parse_infostring
    from cod.equiv import parse_infostring as parse_attachment
    result = {}
    for source in sources:
        for p in sorted((source / folder).glob("*")):
            if not p.is_file():
                continue
            result[p.name] = (parse_infostring(p.read_text(encoding="latin1")) if folder == "weapons"
                              else parse_attachment(p.read_bytes()))
    return result


def labels(sources):
    result = {}
    for source in sources:
        for p in (source / "english/localizedstrings").glob("*.str"):
            result.update(re.findall(r'REFERENCE\s+(\S+)\s+LANG_ENGLISH\s+"(.+?)"',
                                     p.read_text(encoding="utf-8", errors="replace")))
    return result


def motion_keys():
    fields = """fireTime burstFireDelay introFireLength introFireTime lastFireTime boltAction
        rechamberTime rechamberBoltTime shotsBeforeRechamber sprintDurationScale
        hipSpreadStandMin hipSpreadDuckedMin hipSpreadProneMin adsSpread hipSpreadMax
        hipSpreadDuckedMax hipSpreadProneMax hipSpreadDecayRate hipSpreadFireAdd hipSpreadTurnAdd
        hipSpreadMoveAdd hipSpreadDuckedDecay hipSpreadProneDecay gunMaxPitch gunMaxYaw
        adsViewKickCenterDuckedScale adsViewKickCenterProneScale posMoveRate posProneMoveRate
        posRotRate posProneRotRate explosionCameraShakeScale explosionCameraShakeDuration
        explosionCameraShakeRadius hipIdleAmount adsIdleAmount hipIdleSpeed adsIdleSpeed
        idleCrouchFactor idleProneFactor sprintBobH sprintBobV dtpBobH dtpBobV sprintScale
        dtpScale adsBobFactor adsViewBobMult""".split()
    for p in ("sway", "adsSway"):
        fields.extend(p + suffix for suffix in
                      "MaxAngle LerpSpeed PitchScale YawScale HorizScale VertScale".split())
    for p in ("hip", "ads"):
        fields.extend(p + suffix for suffix in """ViewKickPitchMin ViewKickPitchMax ViewKickYawMin
            ViewKickYawMax ViewKickMinMagnitude ViewKickCenterSpeed GunKickPitchMin GunKickPitchMax
            GunKickYawMin GunKickYawMax GunKickAccel GunKickSpeedMax GunKickSpeedDecay
            GunKickStaticDecay GunKickReducedKickBullets GunKickReducedKickPercent""".split())
    for p in ("stand", "ducked", "prone", "strafe", "sprint", "dtp"):
        for axis in "FRU":
            if p not in ("sprint", "dtp"):
                fields.append(p + "Move" + axis)
            if p not in ("stand", "strafe"):
                fields.append(p + "Ofs" + axis)
        fields.extend(p + "Rot" + axis for axis in "PYR")
        if p in ("stand", "ducked", "prone"):
            fields.append(p + "MoveMinSpeed")
    return fields


def penetration_depths(raw):
    from cod.equiv import parse_infostring
    values = parse_infostring(raw.rstrip(b"\x00"))
    if values["_type"] != "BULLET_PEN_TABLE":
        raise ValueError("Expected the multiplayer bullet penetration table")
    surfaces = ("bark brick carpet cloth concrete dirt flesh foliage glass grass gravel ice "
                "metal mud paper plaster rock sand snow water wood asphalt ceramic plastic rubber "
                "cushion fruit paintedmetal").split()
    return {size: [0., *(values[f"{size}_{surface}"] * INCH for surface in surfaces), 0., 0., 0.]
            for size in ("small", "medium", "large")}


def weapon_spec(key, name, info, depths):
    def num(field):
        return float(info[field] or 0)

    kind = info["weaponType"]
    melee = kind in ("melee", "riotshield")
    magazine = int(num("clipSize"))
    scale = magazine if info["ammoCountClipRelative"] == "1" else 1
    reserve = int(num("maxAmmo")) * scale
    starting = min(reserve, max(0, int(num("startAmmo")) * scale - magazine))
    damage = int(num("meleeDamage" if melee else "damage"))
    spec = {
        "weaponType": "melee" if melee else kind,
        "fireType": "Full Auto" if info["fireType"] == "Minigun" else info["fireType"],
        "weaponClass": info["weaponClass"],
        "locationDamage": {k[3:4].lower() + k[4:]: float(v)
                           for k, v in info.items() if k.startswith("loc") and v},
        "damage": dict(min=num("minDamage"), maxRange=num("maxDamageRange"),
                       minRange=num("minDamageRange")),
        "shotCount": int(num("shotCount")), "penetrateType": info["penetrateType"],
    }
    hit = spec["locationDamage"]
    hit["torsoMiddle"] = hit["torsoMid"]
    if not hit["helmet"]:
        hit["helmet"] = hit["head"]
    mechanics = {}
    weapon_mechanics(info, spec, mechanics, starting, depths, {})
    for unused in ("projectile_trail", "projectile_loop", "projectile_effect", "impact_type",
                   "alternate"):
        mechanics.pop(unused, None)
    mechanics.update(first_equip_seconds=num("firstRaiseTime"),
                     quick_equip_seconds=num("quickRaiseTime"),
                     empty_equip_seconds=num("emptyRaiseTime"),
                     empty_unequip_seconds=num("emptyDropTime"))
    if info["adsUpAnim"] and info["adsDownAnim"]:
        mechanics["native_ads_pitch"] = num("adsAimPitch")
    definition = dict(id="weapon." + key, name=name, magazine=magazine, reserve=reserve,
                      damage=damage, fire_interval=num("fireTime"), reload_seconds=num("reloadTime"),
                      category="melee" if melee else "explosive" if num("explosionRadius") else "bullet",
                      mechanics=mechanics)
    if left := info.get("DualWieldWeapon"):
        definition["dual_weapon"] = "weapon." + left
    if info["adsOverlayShader"]:
        definition["attachments"] = {"defaultattachment": {"ads_overlay": "ui." + info["adsOverlayShader"]}}
    steps = [[num(f"damageRange{i}") * INCH, int(num(f"damage{i}"))] for i in (2, 3)
             if num(f"damageRange{i}") > 0 and num(f"damage{i}") > 0]
    return dict(base=definition, steps=steps)


def modifier(info):
    scales = {"clipSizeScale": "magazine", "reloadTimeScale": "reload",
              "reloadEmptyTimeScale": "empty_reload", "reloadAddTimeScale": "transfer",
              "fireTimeScale": "interval", "adsViewKickCenterSpeedScale": "center",
              "damageRangeScale": "range", "adsIdleAmountScale": "idle",
              "hipSpreadMinScale": "spread", "hipSpreadMaxScale": "max_spread",
              "adsMoveSpeedScale": "movement", "adsTransInTimeScale": "ads_in",
              "adsTransOutTimeScale": "ads_out"}
    data = {field: info[k] for k, field in scales.items() if info.get(k) not in (None, 0, 1)}
    switch = [info["altScopeADSTransInTime"], info["altScopeADSTransOutTime"]]
    dual = all(t > 0 for t in switch)
    if dual:
        data["alt_scope_seconds"] = switch
    zoom = dict.fromkeys(info.get("adsZoomFov" + n, 0) for n in ("1" if dual else "123"))
    angles = [math.degrees(2 * math.atan(.75 * math.tan(math.radians(fov) / 2)))
              for fov in zoom if fov > 1]
    if angles:
        data["zoom"] = angles
    # Dual Band can change the transition while keeping the weapon's FOV.
    fractions = [info["adsZoomInFrac"], info["adsZoomOutFrac"]]
    if angles or any(fractions):
        data["ads_zoom_fraction"] = fractions
    if info.get("adsSwayMaxAngle", 0) > 0:
        data["sway"] = [info["adsSway" + k] for k in
                        ("MaxAngle", "LerpSpeed", "PitchScale", "YawScale", "HorizScale", "VertScale")]
    return data


def short_id(row, name):
    if row[2] in ("specialty", "bonuscard"):
        return name.lower().replace(" ", "_").replace("perk_", "perk")
    if row[2] == "killstreak":
        return row[4].removeprefix("killstreak_")
    return row[4] + "_mp"


def option_id(name):
    # The Ghost perk and Ghost camo use different slots but share their short name.
    return "ghost_camo" if name == "camo_ghost" else name.removeprefix("camo_")


def build(sources, guns, mods, depths):
    text = labels(sources)
    stats = table(sources, "statstable.csv")
    options = table(sources, "attachmenttable.csv")
    result = {key: [] for key in ("weapons", "lethal", "tactical", "perks", "wildcards",
                                   "scorestreaks", "camos", "attachments")}
    active, variants, names, ranks = set(), {}, {}, {}
    for r in stats:
        if r[12] not in ("0", "1") or r[13] not in (
                "primary", "secondary", "primarygrenade", "specialgrenade") and r[2] not in (
                "specialty", "bonuscard", "killstreak"):
            continue
        name = text[r[3]]
        key = short_id(r, name)
        item = dict(id=key, name=name)
        names[key] = name
        ranks[key] = int(r[9].strip() or 0)
        if r[2] == "specialty":
            item.update(tier=int(r[13][-1]))
            result["perks"].append(item)
        elif r[2] == "bonuscard":
            result["wildcards"].append(item)
        elif r[2] == "killstreak":
            item.update(score=int(r[16]))
            result["scorestreaks"].append(item)
        elif r[13] in ("primarygrenade", "specialgrenade"):
            result["lethal" if r[13] == "primarygrenade" else "tactical"].append(item)
            active.add(key)
        else:
            active.add(key)
            slots = r[8].split()
            types = [mods[slot]["attachmentType"] for slot in slots]
            variants[key] = dict(zip(types, slots))
            item.update(category=CATEGORIES[r[2].removeprefix("weapon_")],
                        primary=r[13] == "primary", attachments=types)
            result["weapons"].append(item)
    result["weapons"].sort(key=lambda w: (CATEGORIES_ORDER.index(w["category"]), ranks[w["id"]]))
    result["scorestreaks"].sort(key=lambda s: s["score"])
    for key in ("perks", "wildcards", "lethal", "tactical"):
        result[key].sort(key=lambda item: (item.get("tier", 0), ranks[item["id"]]))
    used = set().union(*(v.keys() for v in variants.values()))
    for r in options:
        if r[4].startswith("camo_"):
            result["camos"].append(dict(id=option_id(r[4]), name=text[r[3]]))
        if r[4] in used:
            result["attachments"].append(dict(id=r[4], name=text[r[3]],
                                               compatible=[k for k in r[11].split() if k in used]))
    active.update(k for k in guns if k.endswith(("_dw_mp", "_lh_mp", "_wager_mp"))
                  or k.startswith(("sf_", "gl_")))
    active.update(("knife_held_mp", "knife_mp", "minigun_mp", "m32_mp", "explosive_bolt_mp"))
    fields = motion_keys()
    def value(info, k):
        n = float(info[k] or 0)
        return str(int(n)) if n.is_integer() else str(n)
    common = {k: Counter(value(guns[key], k) for key in sorted(active)).most_common(1)[0][0]
              for k in fields}
    result["motion"] = common
    result["modifiers"] = {k: modifier(mods[k])
                           for k in sorted(set().union(*(v.values() for v in variants.values())))}
    specs = result["specs"] = {}
    for key in sorted(active):
        gun = guns[key]
        name = names.get(key) or text.get(gun["displayName"]) or key.replace("_mp", "").upper()
        specs[key] = spec = weapon_spec(key, name, gun, depths)
        if key in variants:
            spec["variants"] = {k: v for k, v in variants[key].items() if k != v}
        spec["motion"] = {k: value(gun, k) for k in fields if value(gun, k) != common[k]}
    # An explosive bolt replaces the initial projectile when it sticks.
    bolt = specs["explosive_bolt_mp"]["base"]["mechanics"]
    for key in ("fuse_seconds", "explosion_damage", "explosion_radius"):
        specs["crossbow_mp"]["base"]["mechanics"][key] = bolt[key]
    shared = json.loads((ORIGINS / "weapons.json").read_bytes())
    frag = next(w for w in shared["weapons"] if w["id"] == "weapon.frag_grenade_zm")
    for slot in ("lethal", "tactical"):
        for item in result[slot]:
            key = item["id"]
            info = guns[key]
            throwable = emp_grenade(info, frag)
            throwable.update(slot=slot, initial=int(info["startAmmo"]), capacity=int(info["clipSize"]),
                             relative_up_speed=float(info["projectileSpeedRelativeUp"]) * INCH,
                             rotating=info["rotate"] == "1", sticky=info["stickiness"].startswith("Stick to all"),
                             inner_radius=float(info["explosionRadiusMin"]) * INCH)
            specs[key]["base"]["throwable"] = throwable
    return result


def write_catalog(data):
    def rounded(obj):
        if isinstance(obj, dict):
            return {k: rounded(v) for k, v in obj.items()}
        if isinstance(obj, list):
            return [rounded(v) for v in obj]
        return round(obj, 6) if isinstance(obj, float) else obj

    # One line per record keeps changes to a single gun local.
    def compact(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))

    blocks = []
    for key, values in rounded(data).items():
        if isinstance(values, list):
            records = ",\n    ".join(compact(v) for v in values)
            block = f"[\n    {records}\n  ]"
        else:
            records = ",\n    ".join(f"{compact(k)}: {compact(v)}" for k, v in values.items())
            block = "{\n    " + records + "\n  }"
        blocks.append(f'  "{key}": {block}')
    CATALOG.parent.mkdir(parents=True, exist_ok=True)
    CATALOG.write_text("{\n" + ",\n".join(blocks) + "\n}\n", encoding="utf-8")
