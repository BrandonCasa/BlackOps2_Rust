"""Measure a real weapon flash against the depth of the same frozen shot."""
import json
import math
from pathlib import Path
import time

from PIL import Image, ImageChops, ImageFilter, ImageStat

from client import ValidationFailure
from routes import capture


def depth_mask(path, size, active):
    """Read resolved reverse Z. DLSS uses the upper-left source viewport."""
    width, height = size
    deadline = time.monotonic() + 10
    while not path.exists() and time.monotonic() < deadline:
        time.sleep(0.025)
    if not path.exists() or path.stat().st_size != width * height * 4:
        raise ValidationFailure(f"Missing or incomplete weapon depth sidecar {path}")
    depth = Image.frombytes("F", size, path.read_bytes(), "raw", "F;32F")
    if not any(active):
        # The raster renderer has no ray-trace size counter. floatZ clears
        # the entire target to zero before scissoring to the DLSS viewport.
        bounds = depth.getbbox()
        if not bounds or abs(bounds[2] / width - bounds[3] / height) > 0.005:
            raise ValidationFailure("Could not verify the active DLSS viewport from depth")
        active = bounds[2:]
    if not (0 < active[0] <= width and 0 < active[1] <= height):
        raise ValidationFailure(f"Incorrect depth viewport {active} for {size}")
    # One representable depth step above the boundary already saturates L8.
    mask = depth.crop((0, 0, *active)).point(lambda value: (value - 63 / 64) * 2 ** 32).convert("L")
    return mask.resize(size, Image.Resampling.NEAREST)


def _peak(image):
    r, g, b = image.split()
    return ImageChops.lighter(r, ImageChops.lighter(g, b))


def occlusion(images, masks):
    """Reject stochastic changes and edge jitter using the restored sample."""
    a, b, c = images
    repeated = _peak(ImageChops.difference(a, c))
    gain = ImageChops.darker(_peak(ImageChops.subtract(a, b)), _peak(ImageChops.subtract(c, b)))
    bright = ImageChops.subtract(gain, repeated).point(lambda v: 255 if v >= 12 else 0)
    # Exclude the top-left validator text, bottom HUD and the one-pixel
    # silhouette where jitter and post-processing mix world and weapon.
    w, h = a.size
    box = (w // 5, h // 5, w * 4 // 5, h * 4 // 5)
    bright = bright.crop(box)
    mask = ImageChops.darker(ImageChops.darker(masks[0], masks[1]), masks[2]).crop(box)
    interior = mask.filter(ImageFilter.MinFilter(7))
    edge = ImageChops.subtract(mask.filter(ImageFilter.MaxFilter(15)), mask)
    background = ImageChops.invert(mask)
    counts = {}
    for name, area in (("weapon", interior), ("beside", edge), ("outside", background)):
        counts[name] = dict(pixels=area.histogram()[255],
                            brighter=ImageChops.multiply(bright, area).histogram()[255])
    # The lens bloom may brighten the sight. It should not alter the
    # exposure across the whole view. Exclude the flash, text and HUD.
    control = Image.new("L", a.size, 0)
    for start, end in ((0, w // 4), (w * 3 // 4, w)):
        control.paste(255, (start, h // 5, end, h * 4 // 5))
    stable = ImageChops.darker(a, c)
    luma = [ImageStat.Stat(im.convert("L"), control).mean[0] for im in (stable, b)]
    clipped = [sum(_peak(im).histogram(control)[254:]) for im in (stable, b)]
    counts["periphery"] = dict(luma_gain=luma[0] - luma[1],
                               clipped_gain=(clipped[0] - clipped[1]) / control.histogram()[255])
    return counts


def _paused(client):
    return client.wait(lambda state: state["game_state"] == "Paused", seconds=15, realtime=True)


def _step(client, tick, aim, fire):
    pending = client.send(dict(op="input", ticks=1, held=["fire"] if fire else [], aim=aim),
                          label="Ordinary trigger press" if fire else "Release trigger", wait=False)
    client.send(dict(op="step"), label="Advance exactly one gameplay tick")
    state = _paused(client)
    if (state["control"]["tick"] != tick + 1 or
            client.receipt(pending["request"]["id"])["phase"] != "executed"):
        raise ValidationFailure("Expected exactly one controlled shot tick")
    return state


def _sample(client, pose, name, enabled):
    client.send(dict(op="render_feature", feature="muzzle_effects", enabled=enabled),
                label="Toggle only the attached weapon sprites")
    initial = client.state()["renderer"]
    traced = initial["mode"] != "original"
    frames = lambda gpu: gpu["completed_frames"] if traced else gpu["contact_shadows"]["completed_frames"]
    start = frames(initial)
    if traced or initial["contact_shadows"]["enabled"]:
        client.wait(lambda s: frames(s["renderer"]) >= start + (32 if traced else 5),
                    realtime=True, seconds=30)
    else:
        time.sleep(0.3)
    frame = capture(client, name)
    after = client.state()
    if (after["game_state"] != "Paused" or after["control"]["tick"] != pose["control"]["tick"]
            or after["camera"] != pose["camera"] or after["muzzle"]["enabled"] != enabled
            or after["muzzle"]["flashes"] != pose["muzzle"]["flashes"]):
        raise ValidationFailure(f"Pose or flash changed during {name}")
    frame.update(tick=after["control"]["tick"], enabled=enabled,
                 depth=str(Path(frame["path"]).with_suffix(".depth.f32")))
    return frame


def _origin(evidence):
    flashes = evidence["flashes"]
    if len(flashes) != 1 or flashes[0]["socket"] != "tag_flash":
        raise ValidationFailure(f"Expected one live M14 tag_flash, got {flashes}")
    flash = flashes[0]
    if math.dist(flash["live"], flash["socket_offset"]) > 0.001:
        raise ValidationFailure("Attached flash left its live animated muzzle")
    if math.dist(flash["tag"], flash["socket_offset"]) > 0.001:
        raise ValidationFailure("The M14 has a zero-offset muzzle on this map")
    if not evidence["tracers"]:
        raise ValidationFailure("Third M14 shot had no live tracer")
    if not any(math.dist(row["origin"], flash["origin"]) < 0.001 for row in evidence["tracers"]):
        raise ValidationFailure("Tracer and flash did not start at the same socket")
    return flash


def rendering(client, dlss, reconstruction):
    state = client.state()
    level = state["map"]
    client.send(dict(op="assist", god=True, points=state["round"]["points"], ammo=False, doors=True))
    client.input(70, label="Settle into the level")
    weapon = "weapon.m14_zm"
    client.send(dict(op="loadout", active=weapon), label="Equip the common M14 for this isolated rendering check")
    state = client.wait(lambda s: s["player"]["weapon"] == weapon and s["firing"]["ready"], seconds=15)
    if level == "dierise":
        feet, aim = [48.489, 86.697, -27.026], [48.539497, 84.442474, -13.855728]
    elif level == "tranzit":
        feet, aim = [213.715988, 1.235141, 144.730209], [221.94, 2.1, 149.68]
    else:
        x, y, z = state["player"]["eye"]
        feet, aim = None, [x + 0.2, y - 1.2, z - 11]
    if feet:
        client.send(dict(op="teleport", feet=feet), label="Use the existing rifle test sightline")
    client.input(160, aim=aim, label="Hold the hip-fire pose")
    start = client.state()["firing"]["magazine"]
    # The authored assault rifle tracer cadence is every third shot.
    for _ in range(2):
        client.input(1, ("fire",), aim=aim, label="Advance the M14 tracer counter")
        client.input(38, aim=aim, label="Release and settle")
    client.send(dict(op="pause"), label="Freeze just before the tracer shot")
    state = _paused(client)
    if state["firing"]["magazine"] != start - 2 or not state["firing"]["ready"]:
        raise ValidationFailure("M14 did not complete two ordinary shots")
    state = _step(client, state["control"]["tick"], aim, True)
    if state["firing"]["magazine"] != start - 3:
        raise ValidationFailure("No cartridge consumed on the measured shot")
    result = dict(map=level, weapon=weapon, aim=aim, dlss=dlss, reconstruction=reconstruction,
                  renderer=state["renderer"]["mode"], muzzle=state["muzzle"], frames=[], comparisons=[])
    path = client.report / "muzzle.json"

    def save():
        path.write_text(json.dumps(result, indent=2), encoding="utf8")

    save()
    _origin(state["muzzle"])
    for step in range(3):
        if step:
            state = _step(client, state["control"]["tick"], aim, False)
        if not state["muzzle"]["attached_draws"]:
            continue
        for bloom in (True, False):
            client.send(dict(op="render_feature", feature="film_bloom", enabled=bloom),
                        label="Compare normal film and the same image before lens bloom")
            prefix = f"muzzle-{step}" if bloom else f"muzzle-{step}-direct"
            frames = [_sample(client, state, f"{prefix}-{label}", enabled)
                      for label, enabled in (("on", True), ("off", False), ("restored", True))]
            result["frames"].extend(frames)
            save()
            size = frames[0]["width"], frames[0]["height"]
            active = size if dlss == "off" else state["renderer"]["size"]
            images = []
            for frame in frames:
                with Image.open(frame["path"]) as image:
                    images.append(image.convert("RGB"))
            masks = [depth_mask(Path(frame["depth"]), size, active) for frame in frames]
            stats = occlusion(images, masks)
            result["comparisons"].append(dict(step=step, bloom=bloom, evidence=state["muzzle"], **stats))
            print(level, prefix, stats, flush=True)
            save()
        client.send(dict(op="render_feature", feature="film_bloom", enabled=True),
                    label="Restore the ordinary film pipeline")
    client.send(dict(op="resume"))
    client.wait(lambda s: s["game_state"] == "Playing", realtime=True)
    for bloom in (True, False):
        if not any(c["bloom"] == bloom and c["outside"]["brighter"] >= 50 and c["beside"]["brighter"] >= 5
                   for c in result["comparisons"]):
            raise ValidationFailure(f"No repeatable flash beside the weapon with bloom={bloom}")
    for sample in result["comparisons"]:
        scene = sample["periphery"]
        if scene["luma_gain"] > 2 or scene["clipped_gain"] > 0.001:
            raise ValidationFailure(f"Muzzle overexposed distant parts of the frame: {scene}")
        if sample["bloom"]:
            continue
        gun = sample["weapon"]
        if gun["pixels"] < 1000 or gun["brighter"] > max(10, gun["pixels"] * 0.002):
            raise ValidationFailure(f"Insufficient weapon depth or flash leaked across the gun: {gun}")
    return result
