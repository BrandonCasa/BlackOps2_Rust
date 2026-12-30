"""A/B the late equipment and opaque world contact passes on a frozen Nuketown camera."""

import math

from PIL import Image, ImageChops, ImageStat

from arsenal import gun
from arsenal_visual import local_rig
from viewmodel import EquipmentCapture, _camera


SKY = (.21, .045, .405, .155)
# Sample the wheel where it touches the asphalt, separately from the
# bumper and its shadow. The left tire sits lower than the right in frame.
FLOOR = (.076, .744, .151, .767)
GRILLE = (.13, .57, .33, .655)
PAVEMENT = (.59, .68, .78, .89)
FOREARM = (.475, .724, .585, .95)
RIFLE = (.59, .62, .733, .88)


def _region(image, box):
    return image.crop(tuple(round(v * size) for v, size in zip(box, image.size * 2)))


def _change(before, during, after, box, mask=None):
    """Positive loss means darker than the feature-off baselines on either side."""
    a, b, c = [_region(image, box) for image in (before, during, after)]
    mask = _region(mask, box) if mask is not None else None
    count = ImageStat.Stat(a, mask).count[0]
    assert count >= a.width * a.height * .25, "Missing stable visible equipment silhouette"
    means = [ImageStat.Stat(image, mask).mean[0] for image in (a, b, c)]

    dark = ImageChops.subtract(ImageChops.darker(a, c), b).histogram(mask)
    bright = ImageChops.subtract(b, ImageChops.lighter(a, c)).histogram(mask)
    return {"pixels": count, "means": means, "darkened": sum(dark[3:]) / count,
            "brightened": sum(bright[3:]) / count, "darkened_two": sum(dark[2:]) / count,
            "brightened_two": sum(bright[2:]) / count,
            "loss": (means[0] + means[2]) * .5 - means[1], "drift": abs(means[0] - means[2]),
            "mean_noise": ImageStat.Stat(ImageChops.difference(a, c), mask).mean[0]}


def _measure(images):
    frames = {}
    for name, path in images.items():
        with Image.open(path) as image:
            frames[name] = image.convert("L")
    assert len({frame.size for frame in frames.values()}) == 1, "Render size changed"
    visible = [frames["gear-" + key] for key in ("off", "on", "repeat")]
    world = [frames["world-" + key] for key in ("off", "on", "repeat")]
    sun = (world[2], frames["sun-off"], frames["sun-restored"])
    # Require a silhouette in both pairs, independent of the contact toggle.
    masks = [ImageChops.difference(visible[i], world[i]).point(lambda v: 255 if v >= 20 else 0)
             for i in (0, 2)]
    silhouette = ImageChops.darker(*masks)
    return {"size": visible[0].size,
            "hand": _change(*visible, FOREARM, silhouette), "rifle": _change(*visible, RIFLE, silhouette),
            "floor": _change(*world, FLOOR), "grille": _change(*world, GRILLE), "sky": _change(*world, SKY),
            "bsp_sun": _change(*sun, PAVEMENT), "bsp_sky": _change(*sun, SKY)}


def _verify(metrics, mode):
    def darkens(name, minimum):
        m = metrics[name]
        assert m["loss"] > max(minimum, m["drift"]), f"{name} contact loss indistinguishable from drift: {m}"
        assert m["darkened"] > max(.005, m["brightened"] * 1.1), f"{name} missing directional change: {m}"

    darkens("hand", .12)
    darkens("rifle", .12)
    if mode == "original":
        for name in ("floor", "grille"):
            # The distant contact is only a few display codes deep. Require
            # a population of pixels darker than BOTH control frames, with
            # a net excess over the opposite direction to reject jitter.
            m = metrics[name]
            a, b, c = m["means"]
            dark, bright = m["darkened_two"], m["brightened_two"]
            assert min(a, c) - b > .05, f"{name} did not darken vs both controls: {m}"
            assert dark - bright > .02 and dark > 2 * bright, f"{name} lacks directional contact: {m}"
        # Sun is ON in both baseline views, OFF in the middle.
        darkens("bsp_sun", 1.)
    else:
        # Ray-traced world receivers already have visibility rays. The
        # screen-space effect in this mode applies to camera-only gear.
        for name in ("floor", "grille"):
            region = metrics[name]
            net = region["darkened_two"] - region["brightened_two"]
            assert abs(region["loss"]) <= .5 + region["drift"] and net < .02, (
                f"Traced world darkened twice at {name}: {region}")
    for key in ("sky", "bsp_sky"):
        sky = metrics[key]
        assert abs(sky["loss"]) < .6 + sky["drift"] and sky["darkened"] < .03, (
            f"Unexpected change in clear sky for {key}: {sky}")


def _passes(before, after, mode, enabled):
    assert before["mode"] == after["mode"] == mode, f"Requested {mode}, got {after['mode']}"
    a, b = before["contact_shadows"], after["contact_shadows"]
    assert a["enabled"] == b["enabled"] == enabled
    deltas = {k: b[k] - a[k] for k in ("completed_frames", "late_frames", "weapon_resolves")}
    for key in ("completed_frames", "late_frames"):
        assert deltas[key] > 0 if enabled else deltas[key] == 0, f"Contact pass {key}: {deltas}"
    if mode != "original":
        assert after["completed_frames"] > before["completed_frames"] and after["tlas_instances"] > 0, (
            "Requested traced rendering without new traced frames and populated acceleration structures")
    return deltas


def validate(game, mode):
    camera = EquipmentCapture(game)
    camera.use(gun("an94_mp"))
    anchor = game.step(60)
    initial = game.wait(lambda s: s["frame"] >= anchor["frame"] + 30 and camera.ready(s)
                       and s.get("renderer", {}).get("gear"), timeout=60)
    renderer = initial["renderer"]
    assert renderer["mode"] == mode, f"Requested {mode}, got {renderer['mode']}"
    gear = renderer["gear"]
    assert math.isfinite(gear["exposure"]) and gear["exposure"] > 0 and gear["actors"] > 0, gear
    images, passes = {}, {}
    report = {"mode": mode, "tick": initial["tick"], "gear": gear, "images": images, "passes": passes,
              "assists": ["BRP class, placement, paused equipment visibility and render toggles"]}

    def capture(name, contacts, visible, sun=True):
        game.call("render_feature", feature="bsp_sun", enabled=sun)
        game.call("render_feature", feature="contact_shadows", enabled=contacts)
        receipt = game.call("viewmodel", visible=visible)
        settle = 48
        first = game.wait(lambda s: s["frame"] >= receipt["frame"] + settle
                          and camera.ready(s) and (local_rig(s)["visible"] > 0) == visible
                          and s["renderer"]["contact_shadows"]["enabled"] == contacts, timeout=60)
        state = game.wait(lambda s: s["frame"] >= first["frame"] + 8, timeout=30)
        game.save(name, state)
        assert state["paused"] and state["tick"] == initial["tick"] and _camera(state) == _camera(initial)
        assert state["renderer"]["gear"]["reflection_probe"] == gear["reflection_probe"]
        assert (local_rig(state)["visible"] > 0) == visible
        passes[name] = _passes(first["renderer"], state["renderer"], mode, contacts)
        images[name] = str(game.screenshot(name))
        print(name, passes[name], flush=True)

    try:
        for prefix, visible in (("gear", True), ("world", False)):
            capture(prefix + "-off", False, visible)
            capture(prefix + "-on", True, visible)
            capture(prefix + "-repeat", False, visible)
        capture("sun-off", False, False, sun=False)
        capture("sun-restored", False, False)
    finally:
        game.call("viewmodel", visible=True)
        game.call("render_feature", feature="contact_shadows", enabled=renderer["contact_shadows"]["enabled"])
        game.call("render_feature", feature="bsp_sun", enabled=game.env.get("ORIGINS_BSP_SUN") != "0")
        game.save("contacts", report)
    metrics = report["metrics"] = _measure(images)
    game.save("contacts", report)
    print(mode, metrics, flush=True)
    _verify(metrics, mode)
    return report
