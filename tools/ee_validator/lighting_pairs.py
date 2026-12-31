"""Measure matching pre-film input and output from consecutive lighting resolves."""
from array import array
import math
import struct

from client import ValidationFailure


def _pixels(data, width, height):
    row = width * 8
    pitch = (row + 255) & ~255
    for y in range(height):
        offset = y * pitch
        for r, g, b in struct.iter_unpack("<3e2x", data[offset:offset + row]):
            # Keep scene-linear intensity, including highlights above one.
            yield .2126 * r + .7152 * g + .0722 * b


def measure(folder, regions, count=24):
    files = sorted(folder.glob("lighting-*.rgba16f"))
    frames = [int(p.stem.split("-")[-1]) for p in files]
    if len(frames) != count or any(b != a + 1 for a, b in zip(frames, frames[1:])):
        raise ValidationFailure(f"Expected {count} consecutive lighting frames, got {frames}")
    size = {}
    for key, (x0, y0, x1, y1) in regions.items():
        w, h = x1 - x0, y1 - y0
        size[key] = w, h, ((w * 8 + 255) & ~255) * h
    total = sum(s[2] for s in size.values())
    result = {key: {} for key in regions}
    previous = {}
    for path in files:
        data = memoryview(path.read_bytes())
        if len(data) != total * 2:
            raise ValidationFailure(f"{path.name} has {len(data)} bytes instead of {total * 2}")
        offset = 0
        for side in ("input", "filtered"):
            for key, (w, h, length) in size.items():
                pixels = array("f", _pixels(data[offset:offset + length], w, h))
                offset += length
                stats = result[key].setdefault(side, dict(mean=0., difference_rms=0.))
                stats["mean"] += sum(pixels) / (w * h * count)
                if not math.isfinite(stats["mean"]):
                    raise ValidationFailure(f"Non-finite radiance in {side} {key} at {path.name}")
                old = previous.get((side, key))
                if old is not None:
                    change = sum((x - y) ** 2 for x, y in zip(pixels, old, strict=True))
                    stats["difference_rms"] += change / (w * h * (count - 1))
                previous[side, key] = pixels
    for region in result.values():
        a, b = region["input"], region["filtered"]
        for side in (a, b):
            side["difference_rms"] = math.sqrt(side["difference_rms"])
        region["mean_change"] = b["mean"] - a["mean"]
        denom = a["difference_rms"]
        region["ratio"] = b["difference_rms"] / denom if denom else None
    return dict(frames=frames, regions=result,
                units="Linear luminance. RMS of the per-pixel difference between successive GPU frames.")
