"""Read bind frames and sound-bank references from the player's multiplayer installation."""

from collections import Counter
from pathlib import Path
from native_model_inputs import local_translations


def effects(walk, banks):
    from scripts.cod.t6.dumpers.sound import alias_list
    checks, aliases = Counter(), {}
    for asset in walk.by_type("soundbank"):
        if asset.name.startswith(","):
            continue
        for row in asset.record["alias"] or ():
            name = (row["name"] or "").lower()
            if name.startswith(("wpn_", "fly_", "weap_", "knife_", "grenade_", "prj_")):
                entries = alias_list(asset.name, row, banks, checks)["entries"]
                aliases[name] = [{key: entry[key] for key in (
                    "assetId", "volMin", "volMax", "pitchMin", "pitchMax", "secondaryName",
                    "distMin", "distMax", "startDelay", "probability")}
                    for entry in entries]
    return aliases


def read(game, zones, names):
    from scripts.cod import backends
    from scripts.cod.iw5.dumpers import xmodel
    from scripts.cod.t6.sab import Banks

    frames, aliases = {}, {}
    banks = Banks(game / "sound")
    for zone in zones:
        print(f"Reading multiplayer character and weapon data from {zone}", flush=True)
        path = str(game / "zone" / "all" / (zone + ".ff"))
        walk = backends.for_fastfile(path).walk(path)
        walk.check()
        for asset in walk.by_type("xmodel"):
            if asset.name in names:
                frames[asset.name] = dict(boneNames=xmodel.bone_names(walk, asset.record),
                                          localTranslations=local_translations(asset.record))
        aliases.update(effects(walk, banks))
        del walk
    return dict(frames=frames, aliases=aliases)


def objective_models(game, folder, images):
    # The suitcase and HQ crate are repeated in each level, outside common_mp.
    from scripts.cod import backends, xmodel_glb
    from scripts.cod.iw5.dumpers import xmodel
    from cod.gltf import read_glb
    from native_images import _sources
    from scripts.cod.t6.sab import Banks

    folder.mkdir(exist_ok=True)
    path = str(game / "zone/all/mp_carrier.ff")
    walk = backends.for_fastfile(path).walk(path)
    walk.check()
    models, textures = {}, set()
    for asset in walk.by_type("xmodel"):
        if asset.name not in ("t6_wpn_supply_drop_hq", "prop_suitcase_bomb"):
            continue
        data = asset.record
        target = folder / (asset.name + "_lod0.glb")
        lod = xmodel.lod_data(walk, data, asset.name, 0, xmodel.surfaces(data, 0),
                              xmodel.skeleton(walk, data), Counter())
        xmodel_glb.write(str(target), lod)
        models[asset.name] = target
        scene, _ = read_glb(str(target))
        textures.update(Path(i["uri"]).stem for i in scene.get("images", []))
    if missing := textures - images.files.keys():
        rows, _, _ = _sources([walk], names=missing)
        for row in rows:
            target = folder / (row["name"] + ".dds")
            target.write_bytes(row["dds"])
            images.files[row["name"]] = target
    return models, effects(walk, Banks(game / "sound"))


def recordings(game, output, aliases, requested):
    """Resolve only weapon effects reachable from fire events and animation notes."""
    from scripts.cod.t6.sab import Banks
    banks = Banks(game / "sound")
    sounds, staged = {}, {}
    folder = output / "audio"
    folder.mkdir(exist_ok=True)

    def resolve(name):
        rows = []
        if not name or name in sounds or name not in aliases:
            return
        sounds[name] = rows
        for entry in aliases[name]:
            secondary = (entry["secondaryName"] or "").lower()
            resolve(secondary)
            asset = entry["assetId"]
            if asset and asset not in staged:
                found = banks.find(asset)
                if found:
                    bank, row = found
                    suffix, data = bank.clip(row)
                    dest = folder / f"{asset:08x}{suffix}"
                    dest.write_bytes(data)
                    staged[asset] = (dest.name, bool(row.looping))
            if asset not in staged and secondary not in sounds:
                continue
            gain = (entry["volMin"] + entry["volMax"]) / (2 * 65535)
            rate = (entry["pitchMin"] + entry["pitchMax"]) / (2 * 32767)
            distance = [round(entry[k] * .0508, 3) for k in ("distMin", "distMax")]
            file, looping = staged.get(asset, (None, False))
            rows.append(dict(file=file, looping=looping, gain=round(gain, 4), rate=round(rate, 4),
                             weight=entry["probability"], delay=entry["startDelay"] * .001,
                             distance=distance, secondary=secondary or None))

    for key in sorted(requested):
        resolve(key)
    return {key: rows for key, rows in sounds.items() if rows}
