"""Native-resolution AN-94 lighting controls on Nuketown and Downhill."""

import math

from PIL import Image, ImageChops, ImageStat

from an94 import COVER, INDOOR, _resolution
from arsenal import gun
from arsenal_visual import local_rig
from camo import _difference, _lighting
from modes import Match
from viewmodel import EquipmentCapture, STREET, _camera, _crop, _player


class Downhill(Match):
    # TDM collision group 13, ground 25.4763 m. This clear lane supports
    # the one-metre melee duel used to apply a changed class on respawn.
    duel_origin = (-3.9, 26.4263, 22.6)

    @staticmethod
    def parked_position(index):
        # Separate 4.8 m square of floor under the opposite wing.
        return [50.3 + (index % 3 - 1) * 1.2, 25.842, -10. + (index // 3 - 1) * 1.2]


# Downhill's roof is at 28.346 m over group 8's 24.892 m floor.
LOCATIONS = {"mp_nuketown_2020": (Match, STREET, INDOOR),
             "mp_downhill": (Downhill, [-3.9, 26.4263, 22.1], [54.6, 25.842, 21.])}
FINISHES = ("none", "gold", "carbon")
# Fixed patches inside the housing at hip idle. Exclude the sight, glove and sky.
PANELS = {"rear": COVER, "side": (.639, .796, .657, .874), "top": (.606, .631, .64, .672)}


def _sample(panels):
    result = {}
    for name, patch in panels.items():
        gray = patch.convert("L")
        stats = ImageStat.Stat(gray)
        histogram = gray.histogram()
        adjacent = ImageChops.difference(gray.crop((1, 0, gray.width, gray.height)),
                                         gray.crop((0, 0, gray.width - 1, gray.height)))
        result[name] = {"rgb": ImageStat.Stat(patch).mean, "luma": stats.mean[0],
                        "contrast": stats.stddev[0], "detail": ImageStat.Stat(adjacent).mean[0],
                        "near_black": sum(histogram[:5]) / stats.count[0],
                        "near_white": sum(histogram[251:]) / stats.count[0]}
    return result


def _local_offset(offset, yaw):
    x, y, z = offset
    c, s = math.cos(yaw), math.sin(yaw)
    return [x*c - z*s, y, x*s + z*c]


def _changes(left, right):
    return {name: _difference(left[name], right[name]) for name in PANELS}


def _verify(rows, samples, zone):
    changes, warmth = {}, []
    for pose in ("open", "turn", "roof"):
        control = rows[pose]["none"]
        for finish in FINISHES:
            row = rows[pose][finish]
            assert math.dist(row["camera"], control["camera"]) < .001, "Class changed pose"
            assert row["models"] == control["models"], "Different weapon geometry"
            for key in ("probe", "ambient", "visibility", "direct", "exposure"):
                assert row["lighting"][key] == control["lighting"][key], f"Changed {key} at {pose}"
            panels = row["panels"].values()
            assert max(p["contrast"] for p in panels) > 2., f"{pose}/{finish} has no panel detail"
            assert min(max(p["near_black"], p["near_white"]) for p in panels) < .7, (
                f"{pose}/{finish} clipped every panel")
        for a, b in (("none", "gold"), ("none", "carbon"), ("gold", "carbon")):
            key = f"{pose}-{a}-{b}"
            delta = _changes(samples[pose][a], samples[pose][b])
            changes[key] = delta
            assert max(delta.values()) > 2., f"{key} has indistinguishable surfaces"
        if pose != "roof":
            gold, carbon = [rows[pose][f]["panels"]["rear"]["rgb"] for f in ("gold", "carbon")]
            warmth.append((gold[0] - gold[2]) - (carbon[0] - carbon[2]))
    assert max(warmth) > 5., f"No warmer gold reflection than Carbon in daylight: {warmth}"
    for finish in FINISHES:
        start = rows["open"][finish]
        for scene in ("turn", "roof"):
            after = rows[scene][finish]
            assert start["channels"] == after["channels"], "Lighting changed material bindings"
            assert math.dist(start["local_offset"], after["local_offset"]) < .001, "Rig pose drift"
            a, b = start["lighting"], after["lighting"]
            if scene == "turn":
                assert a["probe"] == b["probe"] and a["ambient"] == b["ambient"], "Moved the camera"
                assert abs(after["camera"][6] - start["camera"][6] - math.pi / 2) < .001
            else:
                assert a["ambient"] != b["ambient"] and a["probe"] != b["probe"], "Stale lighting"
                if zone == "mp_nuketown_2020":
                    assert a["visibility"] > .9 and b["visibility"] < .1, "Sunlight through roof"
            delta = _changes(samples["open"][finish], samples[scene][finish])
            changes[f"{finish}-{scene}"] = delta
            assert max(delta.values()) > 2., f"{finish} failed to respond to {scene}"
    return {"panel_rgb_deltas": changes, "gold_warmth_gain": warmth}


def validate(game, zone):
    match, outside, inside = LOCATIONS[zone]
    camera = EquipmentCapture(game, match_type=match, zone=zone)
    rows, samples = {}, {}
    report = {"map": zone, "weapon": "an94_mp", "images": camera.images, "poses": rows,
              "assists": ["BRP class selection with respawn duels, placement and fixed-tick camera input",
                          "Isolated original renderer profile with DLSS off"]}
    for pose, point, yaw in (("open", outside, 0.), ("turn", outside, math.pi / 2), ("roof", inside, 0.)):
        rows[pose], samples[pose] = {}, {}
        for finish in FINISHES:
            name = f"{pose}-{finish}"
            choice = gun("an94_mp", camo=finish)
            camera.use(choice, point)
            state = camera.capture(name, yaw=yaw)
            rig, player = local_rig(state), _player(state)
            assert player["grounded"] and math.dist(player["position"], point) < .18, player["position"]
            assert rig["gun"] == choice and player["magazine"] == 30 and player["signal"] == "Idle"
            channels = rig["channels"]
            assert not channels["pending"] and (rig["coated"] > 0) == (finish != "none")
            assert channels["finish_normal"] == channels["finish_specular"] == rig["coated"], channels
            image = camera.images[name]
            with Image.open(image) as frame:
                resolution = _resolution(state["renderer"], frame.size)
            panels = samples[pose][finish] = {k: _crop(image, box) for k, box in PANELS.items()}
            light = _lighting(state)
            rows[pose][finish] = {"camera": _camera(state), "models": rig["models"],
                                  "channels": channels, "resolution": resolution, "lighting": light,
                                  "local_offset": _local_offset(light["muzzle_offset"], yaw),
                                  "panels": _sample(panels)}
            game.save("camo_light", report)
            print(zone, name, light["probe"], light["visibility"], rows[pose][finish]["panels"]["rear"],
                  flush=True)
    report["measurements"] = _verify(rows, samples, zone)
    game.save("camo_light", report)
    return report
