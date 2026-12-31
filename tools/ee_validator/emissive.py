"""Matched Crazy Place captures with the emissive contribution isolated."""
import json
import math

from PIL import Image, ImageChops, ImageStat

from client import ValidationFailure
from preparation import collect_part, enter_portal, leave_portal
from routes import capture


# Actual staff route poses. Boxes refer to 1920x1080. Keep the bright animated
# material, weapon, reticle, prompts and validator label out of receiver boxes.
POSES = {
    "water": ([269.61783, -11.55067, 193.82805], [268.62787, -10.38530, 194.81799]),
    "lightning": ([255.64912, -11.55067, 193.82805], [256.63907, -10.33450, 194.81799]),
    "fire": ([255.66182, -11.54232, 207.79674], [256.65176, -9.98550, 206.80679]),
}
PORTALS = {"water": (3, "ice"), "lightning": (2, "elec"), "fire": (0, "fire")}
PLINTH = {
    "stone_left": (100, 435, 260, 580),
    "stone_back": (606, 135, 832, 280),
    "stone_right": (1150, 165, 1340, 315),
    "stone_front": (345, 925, 750, 1020),
    "emitter": (565, 625, 783, 725),
}
FIRE = {
    "stone_left": (48, 326, 125, 465),
    "stone_back": (1320, 415, 1550, 529),
    "stone_steps": (350, 609, 543, 649),
    "overhead_plinth": (729, 154, 1210, 263),
    "emitter": (565, 845, 730, 944),
}
# The plinth rises through a stone surround. Its rim and the adjacent
# steps catch light at grazing angles. The central plate emits its own
# light and the distant columns are useful controls, not nearby receivers.
RIM = {
    "stone_rim_left": (132, 721, 177, 740),
    "stone_rim_right": (1702, 706, 1757, 729),
    "stone_step_near": (1786, 707, 1860, 735),
    "stone_step_far": (1518, 567, 1591, 592),
}


def boxes(site):
    offset = {"water": 0, "lightning": 34, "fire": 302}[site]
    receivers = {name: (x, y + offset, right, bottom + offset)
                 for name, (x, y, right, bottom) in RIM.items()}
    return (FIRE if site == "fire" else PLINTH) | receivers


def lit_receivers(samples):
    """Require the same nearby stone to respond in both animation phases."""
    return sorted((site, name) for site in POSES for name in RIM
                  if {sample["phase"] for sample in samples if sample["site"] == site
                      and sample["areas"][name]["detected"]} == {0, 1})


def darkened_receivers(samples):
    """Flag a stone or control area only if both on frames lose light in both phases."""
    losses = {}
    for sample in samples:
        for name, area in sample["areas"].items():
            if name == "emitter":
                continue
            lit, baseline, restored = area["luma"]
            # Allow a code value, 3% exposure drift, and twice the on/on mean
            # drift. Pixel noise averages out across a patch of stone, so use
            # half its mean absolute difference as an additional safety margin.
            tolerance = max(1.0, baseline * 0.03, 2 * abs(lit - restored), area["repeat_error"] * 0.5)
            if baseline - max(lit, restored) > tolerance:
                losses.setdefault((sample["site"], name), set()).add(sample["phase"])
    return sorted(key for key, phases in losses.items() if phases == {0, 1})


def _measure(images, box):
    """Compare the lower of two independent on samples to the off sample."""
    factors = (images[0].width / 1920, images[0].height / 1080) * 2
    crops = [image.crop(tuple(round(v * s) for v, s in zip(box, factors))) for image in images]
    rgb = [ImageStat.Stat(crop).mean for crop in crops]
    luma = [crop.convert("L") for crop in crops]
    lit, dark, restored = [ImageStat.Stat(image).mean[0] for image in luma]
    noise = ImageStat.Stat(ImageChops.difference(luma[0], luma[2])).mean[0]
    positive = ImageChops.subtract(ImageChops.darker(luma[0], luma[2]), luma[1])
    fraction = sum(positive.histogram()[4:]) / (positive.width * positive.height)
    gain = min(lit, restored) - dark
    return dict(box=box, luma=[lit, dark, restored], rgb=rgb, gain=gain, repeat_error=noise,
                rgb_gain=[(a + b) / 2 - baseline for a, baseline, b in zip(*rgb)],
                brighter_fraction=fraction, detected=gain > max(0.5, noise * 1.5) and fraction >= 0.05)


def compare(frames, boxes):
    images = []
    for frame in frames:
        with Image.open(frame["path"]) as image:
            images.append(image.convert("RGB"))
    if len(images) != 3 or len({image.size for image in images}) != 1:
        raise ValidationFailure("Expected three equally sized on/off/on frames")
    return {name: _measure(images, box) for name, box in boxes.items()}


def _check_pose(state, reference):
    if state["game_state"] != "Paused" or state["control"]["tick"] != reference["control"]["tick"]:
        raise ValidationFailure("Simulation was not frozen for a matched comparison")
    for key in ("feet", "eye", "yaw", "pitch"):
        if state["player"][key] != reference["player"][key]:
            raise ValidationFailure(f"Camera {key} changed while capturing a frozen comparison")


def _capture(client, name, reference, enabled):
    _check_pose(client.state(), reference)
    client.send(dict(op="render_feature", feature="emissive_lights", enabled=enabled),
                label="Isolate emissive lighting with simulation paused")
    # Frames continue rendering while gameplay and material animation stay fixed.
    start = client.state()["renderer"]["completed_frames"]

    def settled(state):
        _check_pose(state, reference)
        renderer = state["renderer"]
        gpu = renderer.get("emissive_lights", {})
        return (gpu.get("enabled") is enabled and renderer["completed_frames"] >= start + 40
                and bool(gpu.get("lights")) == enabled)

    client.wait(settled, seconds=30, realtime=True)
    frame = capture(client, name)
    state = client.state()
    _check_pose(state, reference)
    if not settled(state):
        raise ValidationFailure(f"Live renderer changed during {name}")
    gpu = state["renderer"]
    frame.update(name=name, tick=state["control"]["tick"], lights=gpu["emissive_lights"],
                 rendered=gpu["completed_frames"])
    return frame


def _record(client, site, phase, aim):
    client.send(dict(op="pause"), label="Freeze the simulation for the lighting comparison")
    state = client.wait(lambda s: s["game_state"] == "Paused", realtime=True)
    tag = f"crazy-{site}-{phase:02}"
    frames = [_capture(client, f"{tag}-{name}", state, enabled)
              for name, enabled in (("on", True), ("off", False), ("restored", True))]
    areas = compare(frames, boxes(site))
    print(tag, "on/off/on gains", {k: round(v["gain"], 2) for k, v in areas.items()}, flush=True)
    return dict(site=site, phase=phase, frames=frames, areas=areas, aim=aim,
                feet=state["player"]["feet"], eye=state["player"]["eye"],
                tick=state["control"]["tick"], seconds=state["control"]["simulation_seconds"])


def rendering(client, dlss, reconstruction):
    initial = client.state()
    if initial["map"] != "origins" or initial["renderer"]["mode"] == "original":
        raise ValidationFailure("Crazy Place lighting checks require Origins with ray tracing")
    result = dict(purpose="Assisted lighting comparison using existing Crazy Place floor positions",
                  renderer=initial["renderer"]["mode"], dlss=dlss, reconstruction=reconstruction,
                  samples=[], animated=[])
    report = client.report / "emissive.json"

    def save():
        report.write_text(json.dumps(result, indent=2), encoding="utf-8")

    client.send(dict(op="assist", god=True, points=initial["round"]["points"], ammo=False, doors=True),
                label="Open access for a controlled lighting comparison")
    client.input(75, label="Wait for the level and starting weapon to settle")
    # A paid-door assist does not activate the chamber zone or raise the
    # animated plinths. Use the normal gramophone and portal interactions.
    collect_part(client, "part.gramophone_vinyl.player")
    for site, (feet, aim) in POSES.items():
        index, record = PORTALS[site]
        collect_part(client, f"part.gramophone_vinyl.{record}")
        enter_portal(client, site, index)
        client.send(dict(op="teleport", feet=feet), label=f"Stand at the {site} crystal")
        client.input(60, aim=aim, label="Look at the rising plinth")
        client.wait(lambda s: s["portals"]["crystals_ready"][index], seconds=15)
        client.input(135, aim=aim, label="Let the crystal rise and the weapon settle")
        if math.dist(client.state()["player"]["feet"], feet) > 0.25:
            raise ValidationFailure(f"Did not reach the {site} crystal viewpoint")
        before = None
        for phase in range(2):
            if phase:
                client.input(29, aim=aim, label="Advance the material animation without walking")
            sample = _record(client, site, phase, aim)
            result["samples"].append(sample)
            save()
            client.send(dict(op="resume"), label="Continue the simulation")
            client.wait(lambda s: s["game_state"] == "Playing", realtime=True)
            if before:
                if sample["tick"] <= before["tick"] or math.dist(sample["eye"], before["eye"]) > 0.02:
                    raise ValidationFailure(f"The {site} animation comparison changed pose or time did not advance")
                variation = {name: [x - y for x, y in zip(area["rgb_gain"], before["areas"][name]["rgb_gain"])]
                             for name, area in sample["areas"].items()}
                result["animated"].append(dict(site=site, seconds=sample["seconds"] - before["seconds"],
                                               change_in_light_rgb=variation))
                save()
            before = sample
        if site != next(reversed(POSES)):
            leave_portal(client, site, index)
    result["lit_receivers"] = lit_receivers(result["samples"])
    result["darkened_receivers"] = darkened_receivers(result["samples"])
    save()
    if not all(s["frames"][0]["lights"]["animated"] > 0 for s in result["samples"]):
        raise ValidationFailure("No animated emission materials were active in a Crazy Place sample")
    missing = set(POSES) - {site for site, _ in result["lit_receivers"]}
    if missing:
        raise ValidationFailure(f"No adjacent stone lit in both phases at {sorted(missing)}")
    if result["darkened_receivers"]:
        raise ValidationFailure(f"Emissive lighting repeatedly darkened stone at {result['darkened_receivers']}")
    return result
