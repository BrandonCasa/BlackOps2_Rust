"""Check the spread of highlights in a paused, graded Nuketown view."""

from PIL import Image, ImageFilter

from arsenal import gun
from arsenal_visual import local_rig
from viewmodel import EquipmentCapture, _camera


def _measure(paths):
    # Average in small tiles before finding highlights so temporal jitter
    # and a single bright subpixel cannot establish a light source.
    frames = []
    size = None
    for path in paths:
        with Image.open(path) as image:
            size = size or image.size
            assert image.size == size, "Image dimensions changed"
            frames.append(image.convert("L").resize((400, 225), Image.Resampling.BOX))
    on, off, restored = frames
    near = off.filter(ImageFilter.MaxFilter(9))
    far = off.filter(ImageFilter.MaxFilter(25))
    # Restrict the sample to the scene, away from the radar and lower HUD.
    samples = [image.crop((68, 20, 345, 180)).tobytes() for image in (on, off, restored, near, far)]
    groups = {}
    for a, b, c, small, large in zip(*samples):
        if not 32 <= b < 160 or small < 195 and large >= 175:
            continue
        # Compare equally bright dark surfaces within 1% of viewport width
        # of a highlight and those with no bright source within 3%.
        close, distant = groups.setdefault(b // 16, ([], []))
        (close if small >= 195 else distant).append((min(a, c) - b, abs(a - c)))

    pairs = [(close, distant) for close, distant in groups.values() if len(close) >= 5 and len(distant) >= 5]
    count = sum(len(close) for close, _ in pairs)
    assert count >= 50, f"Too few highlight edges with matched controls ({count})"
    near_gain = sum(g for close, _ in pairs for g, _ in close) / count
    far_gain = sum(len(close) * sum(g for g, _ in distant) / len(distant) for close, distant in pairs) / count
    drift = sum(d for close, _ in pairs for _, d in close) / count
    brightened = sum(g >= 2 for close, _ in pairs for g, _ in close) / count
    return {"size": size, "matched_tiles": count, "near_gain": near_gain, "far_gain": far_gain,
            "control_drift": drift, "brightened": brightened}


def _verify(m):
    assert m["near_gain"] > max(.5, m["control_drift"] * 2) and m["brightened"] > .05, (
        f"No reproducible bloom around bright edges: {m}")
    assert m["near_gain"] > m["far_gain"] + .35, f"Global brightness changed without localized spread: {m}"


def validate(game):
    camera = EquipmentCapture(game)
    camera.use(gun("an94_mp", camo="gold"))
    anchor = game.step(60)
    initial = game.wait(lambda s: s["frame"] >= anchor["frame"] + 32 and camera.ready(s)
                        and s.get("renderer", {}).get("gear"), timeout=60)
    mode = initial["renderer"]["mode"]
    images = {}
    report = {"mode": mode, "tick": initial["tick"], "images": images,
              "assists": ["BRP loadout and placement", "paused film bloom toggle"]}
    try:
        for name, enabled in (("on", True), ("off", False), ("restored", True)):
            receipt = game.call("render_feature", feature="film_bloom", enabled=enabled)
            state = game.wait(lambda s: s["frame"] >= receipt["frame"] + 32 and camera.ready(s), timeout=60)
            assert state["paused"] and state["tick"] == initial["tick"] and _camera(state) == _camera(initial)
            assert state["renderer"]["mode"] == mode and local_rig(state)["coated"] > 0
            assert state["renderer"]["gear"]["exposure"] == initial["renderer"]["gear"]["exposure"]
            game.save(name, state)
            images[name] = str(game.screenshot(name))
    finally:
        if "restored" not in images:
            game.call("render_feature", feature="film_bloom", enabled=True)
        game.save("film", report)
    metrics = report["metrics"] = _measure(images.values())
    game.save("film", report)
    print(mode, metrics, flush=True)
    _verify(metrics)
    return report
