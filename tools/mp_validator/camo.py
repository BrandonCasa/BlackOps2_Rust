"""Opt-in comparison of every selectable MP camouflage on the same AN-94 geometry."""

import json
import math

from PIL import ImageChops, ImageStat

from an94 import INDOOR
from arsenal import CATALOG, gun
from arsenal_visual import local_rig
from viewmodel import EquipmentCapture, RECEIVER, _camera, _crop, _finish


ANIMATED = {"cybertron", "dragon", "toxic", "mystic"}
ROOM = ("none", "gold", "diamond", "dayofdead", "ghost_camo", *sorted(ANIMATED))


def _difference(left, right):
    delta = ImageChops.difference(left, right)
    return sum(ImageStat.Stat(delta).mean) / 3


def _measure(path, samples):
    receiver = _crop(path, RECEIVER)
    light = receiver.convert("L")
    histogram = light.histogram()
    pixels = sum(histogram)
    stat = ImageStat.Stat(receiver)
    result = {"mean_rgb": stat.mean, "contrast": ImageStat.Stat(light).stddev[0],
              "near_black": sum(histogram[:10]) / pixels, "near_white": sum(histogram[246:]) / pixels}
    # Compare the painted regions only. HUD, the moving billboard and the
    # match clock would otherwise make duplicate materials appear different.
    signature = receiver.resize((48, 32))
    if samples:
        gap, nearest = min((_difference(signature, image), name) for name, image in samples.items())
        result.update(nearest_prior=nearest, mean_rgb_distance=gap)
    return result, signature


def _motion(first, second):
    # Both patches are inside the model. The glove controls for lighting
    # changes independent of the animated material.
    def delta(box):
        return _difference(_crop(first, box), _crop(second, box))

    return {"paint_rgb_delta": delta((.61, .68, .72, .88)),
            "glove_rgb_delta": delta((.51, .765, .54, .88))}


def _verify(name, row, control):
    assert row["contrast"] > 8, "Receiver has no surface detail"
    assert max(row["near_black"], row["near_white"]) < .65, "Receiver washed out or black"
    if name == "none":
        assert row["coated"] == 0, "Control is already painted"
        return
    assert row["coated"] > 0, "No painted mesh"
    assert row["mean_rgb_distance"] > 1., f"Looks identical to {row['nearest_prior']}"
    if name in ANIMATED:
        drift = max(row["glove_rgb_delta"], control["paint_rgb_delta"])
        assert row["paint_rgb_delta"] > drift + .25, "No animation beyond static control drift"


def _lighting(state):
    gear = state["renderer"]["gear"]
    offset = [a - b for a, b in zip(local_rig(state)["sockets"]["tag_flash"], gear["eye"])]
    return {"probe": gear["reflection_probe"], "direct": gear["direct"],
            "ambient": gear["ambient"][0], "exposure": gear["exposure"],
            "visibility": gear["visibility"], "muzzle_offset": offset}


def _verify_room(street, room):
    a, b = street["lighting"], room["lighting"]
    assert math.dist(a["muzzle_offset"], b["muzzle_offset"]) < .0001, "Different first-person pose"
    assert a["probe"] != b["probe"] and a["ambient"] != b["ambient"], "Stale environment lighting"
    assert a["visibility"] > .9 and b["visibility"] < .1, "Expected roof to block sunlight"
    assert max(a["direct"]) > 0 and max(b["direct"]) < .01, "Incorrect direct light in shade"
    assert min(a["exposure"], b["exposure"]) > 0, "Invalid map exposure"
    assert street["coated"] == room["coated"] and street["channels"] == room["channels"], (
        "Material bindings changed with camera position")
    assert room["paint_rgb_delta"] > 1., "No scene response on receiver"
    assert room["contrast"] > 2 and max(room["near_black"], room["near_white"]) < .95, (
        "Receiver lost its detail in the room")


def validate(game):
    """Run with the same paused 16:9 Nuketown setup as the viewmodel checks."""
    choices = [c["id"] for c in json.loads(CATALOG.read_bytes())["camos"]]
    assert choices[0] == "none" and len(set(choices)) == len(choices) and ANIMATED <= set(choices)
    camera = EquipmentCapture(game)
    images, samples, rows, failures = camera.images, {}, {}, {}
    report = {"weapon": "an94_mp", "requested_finishes": len(choices) - 1,
              "assists": ["BRP class changes, respawn duels, placement and paused fixed ticks"],
              "images": images, "results": rows, "failures": failures}
    for name in choices:
        camera.use(gun("an94_mp", camo=name))
        state = camera.capture(name)
        rig = local_rig(state)
        if name == "none":
            pose, models = _camera(state), rig["models"]
        assert math.dist(pose, _camera(state)) < .001 and models == rig["models"], name
        row, samples[name] = _measure(images[name], samples)
        rows[name] = row
        row.update(tick=state["tick"], coated=rig["coated"], visible=rig["visible"],
                   channels=rig.get("channels"), lighting=_lighting(state))
        if name == "none" or name in ANIMATED:
            repeat = name + "-later"
            # Simply waiting a second moves the barrel several pixels due
            # to idle sway. Repeat the same spawn and raise sequence while
            # the material clock advances, then verify its actual pose.
            camera.use(gun("an94_mp", camo=name))
            later = camera.capture(repeat)
            row["elapsed_ticks"] = later["tick"] - state["tick"]
            assert row["elapsed_ticks"] >= 60 and _camera(later) == _camera(state)
            assert local_rig(later)["coated"] == rig["coated"]
            row.update(_motion(images[name], images[repeat]))
            row["muzzle_drift_m"] = math.dist(rig["sockets"]["tag_flash"],
                                              local_rig(later)["sockets"]["tag_flash"])
            assert row["muzzle_drift_m"] < .0001, f"{name} weapon pose moved"
        try:
            if name != "none":
                row.update(_finish(images, name))
            _verify(name, row, rows["none"])
        except AssertionError as error:
            failures[name] = str(error)
        game.save("camo", report)
        print(name, failures.get(name, "ok"), row, flush=True)
    for name in ROOM:
        label = name + "-room"
        camera.use(gun("an94_mp", camo=name), INDOOR)
        state = camera.capture(label)
        rig = local_rig(state)
        assert rig["models"] == models and _camera(state)[-3:] == pose[-3:], label
        row, _ = _measure(images[label], {})
        row.update(_motion(images[name], images[label]))
        row.update(tick=state["tick"], coated=rig["coated"], channels=rig.get("channels"),
                   lighting=_lighting(state))
        rows[name]["room"] = row
        try:
            _verify_room(rows[name], row)
        except AssertionError as error:
            failures[label] = str(error)
        game.save("camo", report)
        print(label, failures.get(label, "ok"), row, flush=True)
    assert not failures, failures
    return report
