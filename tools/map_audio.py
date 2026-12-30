"""Build each solo Zombies level's sound graph from its local banks and script records."""
import argparse
from collections import Counter
import filecmp
import json
from pathlib import Path
import shutil
import struct
import sys

from export_audio import export_recordings
from zombie_maps import zones_for


def name_of(record):
    return record.bytes("name").split(b"\0", 1)[0].decode()


def master_mix(master):
    def dynamics(prefix):
        return dict(enabled=bool(master[prefix + "E"]), pre_gain=master[prefix + "PG"],
                    post_gain=master[prefix + "MG"], threshold=master[prefix + "T"],
                    ratio=master[prefix + "R"], attack=master[prefix + "TA"], release=master[prefix + "TR"])

    buses = ("Reverb", "Fx", "Voice", "Pfutz", "Hdrfx", "Ui", "Music", "Movie")
    return dict(buses=[master["bus" + bus + "G"] for bus in buses] + [1.], gain=master["eqG"],
                equalizers=[dict(enabled=bool(master[k + "E"]), gain=master[k + "G"],
                                 frequency=master[k + "F"], quality=master[k + "Q"])
                            for k in ("low", "peak1", "peak2", "hi")],
                compressor=dynamics("comp"), limiter=dynamics("limit"))


def pan_matrix(pan):
    # Keep the two center/LFE folds used by the Origins stereo mixer.
    front, rear = pan["front"], pan["back"]
    center, lfe = pan["center"], pan["lfe"]
    stereo = front + rear * 2**-.5
    return [[stereo * pan[side] + (center + lfe) * 2**-.5 for side in ("left", "right")],
            [(stereo + (center * .7 + lfe * .5) * 2**-.5) * pan[side] for side in ("left", "right")]]


class Driver:
    def __init__(self, record):
        self.master = master_mix(next(item for item in record["masters"] if name_of(item) == "default"))
        self.gains = []
        self.channels = []
        self.announcers = set()
        for i, group in enumerate(record["groups"]):
            parent = group["parentIndex"]
            gain = 1. if parent < 0 else self.gains[parent]
            self.gains.append(group["attenuationMp"] / 65535 * gain)
            self.channels.append({1: "music", 2: "dialogue"}.get(group["category"], "effects"))
            if name_of(group) == "grp_announcer":
                self.announcers.add(i)
        self.curves = [list(struct.iter_unpack("<ff", c.bytes("points"))) for c in record["curves"]]
        self.pans = [pan_matrix(p) for p in record["pans"]]

    def entry(self, name, index, row, ducks, sounds):
        flags, curves = row["flags0"], row["flags1"]
        dynamic_pan = bool(flags & 2) and row["pan"] == 0
        group = (flags >> 17) & 31
        gain = self.gains[group] / 65535
        distance_min = row["distMin"] * .0508
        sound_id = seconds = None
        bank = row["soundFile"]["bank"]
        if bank:
            path = row["assetFileName"].replace("\\", "/")
            root, recording = path.split("/", 1)
            if root.lower() not in ("raw", "devraw") or Path(recording).is_absolute() or ".." in Path(recording).parts:
                raise ValueError(f"Invalid recording name {path!r}")
            recording += {"pcm16": ".wav", "flac": ".flac"}[bank["format"]]
            seconds = bank["frameCount"] / bank["frameRate"]
            sound_id = f"sound.native.{name}.{index}"
            sounds.append(dict(id=sound_id, path=recording, volume=row["volMin"] * gain,
                               pitch=[row["pitchMin"] / 32767, row["pitchMax"] / 32767],
                               distance_min=distance_min, distance=row["distMax"] * .0508,
                               looping=bool(flags & 1)))
        return dict(
            id=row["id"], sound=sound_id, seconds=seconds, volume_max=row["volMax"] * gain,
            spatial=bool(flags & 2), channel=self.channels[group], subtitle=row["subtitle"] or "",
            secondary=(row["secondaryName"] or "").lower() or None,
            context=[row["contextType"], row["contextValue"]], probability=row["probability"],
            randomize=flags >> 29, never_play_twice=bool(curves & 1), ignore_max_distance=bool(flags & 1024),
            stop_on_death=bool(flags & 128), loaded=(flags >> 15 & 3) == 1, voice_limit=bool(flags & 512),
            announcer=group in self.announcers, pauseable=bool(flags & 32), motion=flags >> 22 & 7,
            motion_seconds=row["fluxTime"] / 1000, bus=flags >> 11 & 15, distance_low_pass=bool(flags & 4),
            obstruction=row["occlusionLevel"] / 255, large=bool(flags & 16), panning=dynamic_pan,
            pan=[[1., 1.], [.5, .5]] if dynamic_pan else self.pans[row["pan"]],
            duck=row["duck"] if row["duck"] in ducks else None,
            duck_group=row["duckGroup"], priority=[row["minPriority"], row["maxPriority"]],
            priority_threshold=[row["minPriorityThreshold"] / 255, row["maxPriorityThreshold"] / 255],
            limit=dict(count=row["limitCount"], policy=flags >> 25 & 3),
            entity_limit=dict(count=row["entityLimitCount"], policy=flags >> 27 & 3),
            delay=row["startDelay"] / 1000, fades=[row["fadeIn"] / 1000, row["fadeOut"] / 1000],
            curves=[self.curves[curves >> shift & 63] for shift in (2, 14)],
            reverb_send=row["reverbSend"] * 100 / 65535, wet_distance=[distance_min, row["distReverbMax"] * .0508],
            reverb_curves=[self.curves[curves >> shift & 63] for shift in (8, 20)],
        )


def duck_profile(item):
    return dict(name=name_of(item), fades=[item["fadeIn"], item["fadeOut"]], delay=item["startDelay"],
                distance=item["distance"] * .0254, length=item["length"], attenuation=list(item["attenuation"]),
                filter=list(item["filter"]), update_while_paused=bool(item["updateWhilePaused"]))


def sound_zones(game, zone):
    for name in zones_for(zone, images=True):
        if name.startswith("zm_transit_gump_"):
            continue
        yield zone.parent / (name + ".ff")
        english = game / "zone/english" / ("en_" + name + ".ff")
        if english.exists():
            yield english


def catalog(args, banks):
    from scripts.cod import backends
    from scripts.cod.t6.dumpers.sound import alias_list

    raw, ducks, reverbs, checks = {}, {}, {}, Counter()
    driver = None
    sources = []
    for path in sound_zones(args.game, args.zone):
        walk = backends.for_fastfile(str(path)).walk(str(path))
        walk.check()
        for asset in walk.by_type("snddriverglobals"):
            if not asset.name.startswith(","):
                driver = Driver(asset.record)
        for asset in walk.by_type("soundbank"):
            if asset.name.startswith(","):
                continue
            bank = asset.record
            sources.append(asset.name)
            for item in bank["ducks"] or ():
                ducks[item["id"]] = duck_profile(item)
            for item in bank["radverbs"] or ():
                reverbs[name_of(item)] = dict(parameters=[item[k] for k in (
                    "smoothing", "earlyTime", "lateTime", "earlyGain", "lateGain", "returnGain",
                    "earlyLpf", "lateLpf", "inputLpf", "dampLpf", "wallReflect", "dryGain",
                    "earlySize", "lateSize", "diffusion", "returnHighpass")])
            for item in bank["alias"] or ():
                if item["name"]:
                    raw[item["name"].lower()] = alias_list(asset.name, item, banks, checks)["entries"]
        del walk
    def include_effects(path, requested):
        missing = requested - raw.keys()
        if not missing:
            return
        walk = backends.for_fastfile(str(path)).walk(str(path))
        walk.check()
        for asset in walk.by_type("soundbank"):
            if asset.name.startswith(","):
                continue
            for item in asset.record["alias"] or ():
                name = (item["name"] or "").lower()
                if name in missing:
                    raw[name] = alias_list(asset.name, item, banks, checks)["entries"]
                    if asset.name not in sources:
                        sources.append(asset.name)

    if args.zone.stem in ("zm_highrise", "zm_buried"):
        # Both maps use TranZit's wire sparks, power bolts and ballistic-knife
        # dry fire. The Highrise patch also needs its weapon report and layers.
        shared = {"dst_spark_pop", "dst_spark_thin", "zmb_pwr_rm_bolt_impact", "zmb_pwr_rm_trail",
                  "wpn_crossbow_dryfire_plr"}
        if args.zone.stem == "zm_highrise":
            shared.update(("evt_fridge_locker_close", "evt_fridge_locker_open",
                           "zmb_vault_bank_withdraw", "zmb_vault_bank_deposit",
                           "wpn_bal_knife_pickup_npc", "dst_spark_sml",
                           "fly_bal_knife_load",
                           # The upgraded shot layers both flux sounds over the base shot.
                           "wpn_bal_knife_fire_plr_pap", "wpn_bal_knife_flux_l_plr_pap",
                           "wpn_bal_knife_flux_r_plr_pap", "wpn_bal_knife_fire_plr"))
        include_effects(args.zone.with_name("so_zclassic_zm_transit.ff"), shared)
        missing = shared - raw.keys()
        if missing:
            raise ValueError(f"Missing shared {args.zone.stem} aliases: {sorted(missing)}")
    elif args.zone.stem == "zm_transit":
        # These exact cloth/gear notes are on the base weapon tracks, but the
        # base bank omits them. Never require an add-on to export TranZit.
        reloads = {"fly_gear_reload_plr", "fly_reload_cloth_med", "fly_reload_cloth_sm"}
        for zone in ("zm_highrise", "zm_buried", "zm_tomb"):
            if reloads <= raw.keys():
                break
            path = args.zone.with_name(zone + ".ff")
            if path.is_file():
                include_effects(path, reloads)
    if checks:
        raise ValueError(f"Local bank index validation failed: {dict(checks)}")
    sounds = []
    aliases = {name: dict(native=[driver.entry(name, i, row, ducks, sounds)
                                  for i, row in enumerate(entries)])
               for name, entries in raw.items()}
    absent = set()
    for alias in aliases.values():
        for entry in alias["native"]:
            if entry["secondary"] and entry["secondary"] not in aliases:
                absent.add(entry["secondary"])
                entry["secondary"] = None
    audio = dict(aliases=aliases, ducks=ducks, master=driver.master, absent=sorted(absent))
    return dict(audio=audio, sounds=sounds, sources=sources), reverbs


def room_data(oat, zone, reverbs):
    from map_fx import number
    from scripts.cod.t6.gsc import Script
    from scripts.cod.t6.sab import snd_hash

    path = oat / (zone + "_patch") / "clientscripts/mp" / (zone + "_amb.csc")
    script = Script(path.read_bytes(), str(path))
    events = script.of("main")
    controls, rooms, contexts = {}, {}, {}
    for i, event in enumerate(events):
        name = events[i - 1].text
        arg = events[i - 2].text
        if event.text == "declareambientroom":
            controls[name] = {}
        elif event.text == "setambientroomreverb":
            rooms[name] = reverbs[arg]
        elif event.text == "setambientroomcontext":
            contexts.setdefault(name, {})[snd_hash(arg)] = snd_hash(events[i - 3].text)
        elif event.text == "setambientroomsnapshot":
            controls[name]["snapshot"] = snd_hash(arg)
        elif event.text in ("setambientroomtone", "addambientelement"):
            # Script arguments are pushed right-to-left, between the previous call
            # fixup and the string fixup for this alias.
            at = events[i - 3].site + 8
            tone = event.text == "setambientroomtone"
            numbers = []
            for _ in range(2 if tone else 4):
                value, at = number(script.data, at)
                numbers.insert(0, value)
            if script.data[at] != 0x0a:
                raise ValueError(f"Invalid {event.text} at {at} in {path}")
            if tone:
                controls[name].update(tone=arg, fades=numbers)
            else:
                controls[name].setdefault("elements", []).append(
                    dict(alias=arg, delay=numbers[:2], distance=[v * .0254 for v in numbers[2:]]))
    if rooms.keys() != controls.keys():
        raise ValueError(f"Incomplete room definitions in {path}")
    return dict(rooms=rooms, room_contexts=contexts, ambient=controls, default_room=next(iter(controls)))


def gameplay(assets, audio):
    from scripts.cod.t6.sab import snd_hash

    def read(name):
        return json.loads((assets / (name + ".json")).read_bytes())

    aliases = audio["aliases"]
    references = set()
    entities = read("entities")
    emitters = []
    for placement in entities["fx"]["placements"]:
        if placement["create"] == "createLoopSound":
            alias = placement["soundalias"].lower()
            references.add(alias)
            if alias in aliases:
                emitters.append(dict(alias=alias, position=placement["at"]))
    for package in audio["ambient"].values():
        if "tone" in package:
            references.add(package["tone"])
        for element in package.get("elements", ()):
            references.add(element["alias"])
        if "snapshot" in package and package["snapshot"] not in audio["ducks"]:
            raise ValueError(f"Missing duck for {package}")
    for effect in read("fx_catalog")["effects"].values():
        for element in effect["elements"]:
            references.add(element.get("spawn_sound"))
            references.update(visual.get("sound") for visual in element.get("visuals", ()) if visual)
    references = {alias.lstrip(",").lower() for alias in references if alias}
    bindings = {}
    fields = dict(shot="fireSoundPlayer", throw="fireSoundPlayer", dry_fire="emptyFireSoundPlayer",
                  equip="raiseSoundPlayer", unequip="putawaySoundPlayer", purchase="pickupSoundPlayer",
                  ammo="ammoPickupSoundPlayer", prime="pullbackSoundPlayer", melee="meleeSwipeSoundPlayer",
                  hit="meleeHitSound", explode="projExplosionSound")
    for name, source in read("source-weapons").items():
        for action, field in fields.items():
            value = source["info"].get(field, "").lower()
            if value in aliases:
                bindings[f"weapon.{name}.{action}"] = value

    for key, value in (("barrier.repair", "zmb_board_slam"), ("barrier.break", "zmb_break_boards"),
                       ("door.bunker", "zmb_pneumatic_door"), ("door.debris", "amb_rock_fall")):
        if value in aliases:
            bindings["sound." + key] = value
    clips, timelines = read("source-viewmodel-clips"), {}
    for animation in read("weapons")["animations"]:
        clip = clips.get(animation["id"].rsplit(".", 1)[-1])
        if clip:
            notes = []
            for token, seconds in clip["notes"]:
                prefix, _, alias = token.lower().partition("#")
                if prefix == "sndnt" and alias in aliases:
                    fps = clip["fps"]
                    notes.append(dict(seconds=round(fps * seconds) / fps, alias=alias))
            if notes:
                timelines[animation["id"]] = notes
    contexts = {snd_hash("grass"): snd_hash("no_grass"), snd_hash("mature"): snd_hash("explicit")}
    stance = [snd_hash(name) for name in ("plr_stance", "stand", "crouch", "prone")]
    return dict(emitters=emitters, bindings=bindings, timelines=timelines,
                contexts=contexts, stance=stance, absent=sorted(set(audio["absent"]) | (references - aliases.keys())))


def movies(args, sounds):
    zone = args.zone.stem
    if zone == "zm_transit":
        return {}
    clip = zone + "_load.webm"
    destination = args.assets / "cinematics" / clip
    destination.parent.mkdir(exist_ok=True)
    source = args.game / "video" / clip
    if not destination.exists() or not filecmp.cmp(source, destination, shallow=False):
        shutil.copyfile(source, destination)
    # Keep the existing LR / center order. Highrise additionally ships a
    # discrete subwoofer stem and a rear stereo pair.
    order = ("lr", "c", "lfe", "sur") if zone == "zm_highrise" else ("lr", "c")
    tracks = {sound["path"].split(".")[0].rsplit("_", 1)[-1]: sound
              for sound in sounds if sound["id"].startswith(f"sound.native.bik_{zone}_load")}
    if tracks.keys() != set(order):
        raise ValueError(f"Expected {order} for {clip}, found {list(tracks)}")
    stems = [dict(path=tracks[key]["path"], volume=tracks[key]["volume"], channel="effects") for key in order]
    return dict(intro=dict(video="cinematics/" + clip, stems=stems))


def save(path, data):
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(data, separators=(",", ":"), allow_nan=False), encoding="utf-8")
    temp.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("game", "zone", "tool", "assets", "oat", "reports"):
        parser.add_argument("--" + option, type=Path, required=True)
    args = parser.parse_args()
    sys.path.insert(0, str(args.tool.resolve()))
    from scripts.cod.t6 import sab

    args.reports.mkdir(parents=True, exist_ok=True)
    banks = sab.Banks(args.game / "sound")
    data, reverbs = catalog(args, banks)
    audio = data["audio"]
    audio.update(room_data(args.oat, args.zone.stem, reverbs))
    audio.update(gameplay(args.assets, audio))
    cinematic = movies(args, data["sounds"])
    export_recordings(args.assets, banks, data, cinematic)
    save(args.assets / "audio.json", data)
    save(args.assets / "cinematics.json", cinematic)
    counts = {key: len(audio[key]) for key in ("aliases", "ducks", "emitters", "rooms", "bindings", "timelines")}
    counts.update(sounds=len(data["sounds"]), recordings=len({s["path"] for s in data["sounds"]}))
    save(args.reports / "sound-banks.json", dict(counts=counts, banks=data["sources"], absent=audio["absent"]))
    print(f"{args.zone.stem} sound graph {counts}")


if __name__ == "__main__":
    main()
