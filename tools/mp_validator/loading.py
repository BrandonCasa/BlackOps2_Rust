"""Capture MP loading during the normal ready wait and compare it to the level preview."""
import math
from pathlib import Path


def _display(code, offset):
    # display.wesl squares the UNORM code plus brightness offset before the
    # output surface encodes sRGB, including on the explicit UNORM branch.
    encoded = max(0, min(1, (round(code) + offset) / 255))
    linear = encoded * encoded
    return round(255 * (12.92 * linear if linear <= 0.0031308
                        else 1.055 * linear ** (1 / 2.4) - 0.055))


def _sample(pixels, x, y):
    i, j = math.floor(x), math.floor(y)
    fx, fy = x - i, y - j
    a, b, c, d = pixels[i, j], pixels[i+1, j], pixels[i, j+1], pixels[i+1, j+1]
    return [((1 - fx) * a[k] + fx * b[k]) * (1 - fy)
            + ((1 - fx) * c[k] + fx * d[k]) * fy for k in range(3)]


def _compare_pixels(preview, frame, brightness):
    width, height = frame.size
    scale = min(width / 1280, height / 720)
    left, top = (width - 1280 * scale) / 2, (height - 720 * scale) / 2
    offset = (max(0.5, min(1.5, brightness)) - 1) * 32
    result = dict(status="blocked", frame_size=frame.size, source_size=preview.size,
                  viewport=[left, top, 1280 * scale, 720 * scale], offset_codes=round(offset, 3))
    if preview.size != (1280, 720) or scale < 0.25:
        return dict(result, reason="Unsupported preview geometry or undersized framebuffer")
    source, pixels = preview.load(), frame.load()

    def position(x, y):
        return int(left + scale * x), int(top + scale * y)

    # A request made during loading can complete after LevelReady. Identify the
    # fixed orange rule beside the title independently of the art's brightness.
    def orange(rgb):
        red, green, blue = rgb[:3]
        return red >= 185 and 22 <= green < red - 45 and blue < 80

    stripe = max(sum(orange(pixels[position(x, y)]) for y in range(442, 522, 4))
                 for x in (85, 86.5, 88))
    result["caption_samples"] = stripe
    if stripe < 16:
        return dict(result, reason="No loading caption in frame, capture may precede or follow the overlay")

    # Compare only the untouched upper half. Map actual framebuffer pixel
    # centres back through UiScale, including pillarbox or letterbox offsets.
    expected, actual, raw = [], [], []
    for y in range(6, 354, 9):
        for x in range(6, 1274, 13):
            i, j = position(x, y)
            sample = _sample(source, (i + 0.5 - left) / scale - 0.5,
                             (j + 0.5 - top) / scale - 0.5)
            raw.extend(sample)
            expected.extend(_display(code, offset) for code in sample)
            actual.extend(pixels[i, j][:3])
    errors = sorted(abs(a - b) for a, b in zip(actual, expected, strict=True))
    count = len(errors)
    result.update(sample_pixels=count // 3, source_mean=round(sum(raw) / count, 2),
                  expected_mean=round(sum(expected) / count, 2), actual_mean=round(sum(actual) / count, 2),
                  mean_absolute_error=round(sum(errors) / count, 2), p95_error=errors[95 * count // 100])
    if max(actual) - min(actual) < 3:
        return dict(result, reason="Caption visible before the preview texture was presented")
    # A few codes of filtering/rounding variation are expected along edges.
    # A second sRGB decode shifts midtones by tens of codes across the image.
    if result["mean_absolute_error"] > 7 or result["p95_error"] > 18:
        return dict(result, status="failed", reason="Loading preview differs from the native display ramp")
    return dict(result, status="passed", reason="Loading preview matches the native display ramp")


def compare(preview_path, frame_path, *, brightness=0.9):
    """Read both images in place. A mistimed or unavailable frame cannot pass."""
    try:
        from PIL import Image
        with Image.open(preview_path) as preview, Image.open(frame_path) as frame:
            if any(im.mode not in ("RGB", "RGBA") for im in (preview, frame)):
                return dict(status="blocked", reason="Expected RGB or RGBA preview and screenshot")
            return _compare_pixels(preview, frame, brightness)
    except (ImportError, OSError) as error:
        return dict(status="blocked", reason=f"Unable to compare loading art: {error}")


def capture_loading(game, assets=None, timeout=360):
    """Opt-in replacement for Game's initial ready wait on a graphical MP match."""
    frames = []

    def observe(state):
        if state["ready"]:
            return True
        if (len(frames) >= 6 or state["tick"] > 0
                or frames and (frames[-1]["request_frame"] == state["frame"] or "error" in frames[-1])):
            return False
        name = f"loading-{len(frames):02}"
        item = dict(request_frame=state["frame"], request_tick=state["tick"], state=f"{name}.json")
        frames.append(item)
        game.save(name, state)
        try:
            item["file"] = game.screenshot(name).name
        except (OSError, ValueError) as error:
            # Don't issue another request while a late PNG can still arrive
            # at the shared capture path. Gameplay readiness remains separate.
            item["error"] = f"{type(error).__name__}: {error}"
        return False

    ready = game.wait(observe, timeout=timeout)
    zone = ready["map"]
    if assets is None:
        # Match installed_assets when the match was started without --asset-root.
        assets = next((p / "assets" for p in Path(game.args[0]).resolve().parents
                       if (p / "assets").is_dir()), None)
    preview = Path(assets) / "levels" / zone / "preview.png" if assets is not None else None
    for item in frames:
        item["frames_before_ready"] = ready["frame"] - item["request_frame"]
        if "file" in item:
            item["comparison"] = (compare(preview, game.directory / item["file"]) if preview else
                                  dict(status="blocked", reason="No installed asset root located"))
    # Blank warmup frames and late gameplay captures carry no visual verdict.
    # Never discard a confirmed mismatch in favour of another frame that passed.
    confirmed = [item for item in frames if item.get("comparison", {}).get("status") in ("failed", "passed")]
    selected = next((item for item in confirmed if item["comparison"]["status"] == "failed"),
                    confirmed[0] if confirmed else None)
    if selected:
        verdict = selected["comparison"]
    else:
        reason = "Ready before any identifiable loading frame was captured"
        if frames:
            reason = frames[-1].get("error") or frames[-1]["comparison"]["reason"]
        verdict = dict(status="blocked", reason=reason)
    report = dict(status=verdict["status"], reason=verdict["reason"], map=zone,
                  ready_frame=ready["frame"], preview=str(preview) if preview else None, frames=frames,
                  comparison=verdict, selected=selected["file"] if selected else None)
    game.save("loading", report)
    return report
