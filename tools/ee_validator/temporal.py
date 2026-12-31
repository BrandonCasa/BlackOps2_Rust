"""Frozen-pose noise and disocclusion measurements. No image alignment or smoothing."""
from array import array
import json
import math
from pathlib import Path
from statistics import median
import time

from PIL import Image, ImageChops, ImageStat

from client import ValidationFailure
from emissive import PORTALS, POSES
from preparation import collect_part, enter_portal
from routes import capture


# Exclude the crystal, reticle, HUD and validator text. The shadowed glove
# and outer steps catch isolated coloured reflections invisible in broad means.
SIZE = (1920, 1080)
TURN = math.radians(1.25)
# The hip-fire perspective in rendering::camera_follow, in metres and pixels.
NEAR = 4. * .0254
FOCAL = .5 * SIZE[1] / math.tan(math.radians(55) / 2)
REGIONS = {
    "flat_stone": (350, 927, 744, 1010),
    "dark_wall": (232, 142, 368, 252),
    "dark_steps": (135, 444, 271, 549),
    "reflection_edge": (398, 521, 670, 708),
    "blue_stone": (640, 145, 807, 258),
    "glove": (1290, 909, 1484, 1037),
    "outer_steps": (1645, 405, 1835, 530),
}
# Final display-space crops only. Keep the original GPU readback layout
# unchanged so older builds and their pre-film captures remain comparable.
SPARK_REGIONS = {
    "weapon": (1206, 668, 1380, 855),
    "support_hand": (1140, 928, 1290, 1078),
    "glove": (1300, 895, 1590, 1024),
    "stairs": (1670, 415, 1830, 500),
    "wall": REGIONS["dark_wall"],
    "stone": REGIONS["flat_stone"],
}
SILHOUETTES = {
    "pan": (180, 118, 1750, 484),
    "melee": (651, 550, 1593, 827),
    "reveal": (375, 140, 1474, 759),
}


def check(condition, reason):
    if not condition:
        raise ValidationFailure(reason)


def _percentile(hist, q):
    limit = sum(hist) * q
    total = 0
    for index, count in enumerate(hist):
        total += count
        if total >= limit:
            return index


def noise(images, origin=(0, 0)):
    """RMS successive display-luma change, spatial detail and full-window variation."""
    check(len(images) > 1, "Need repeated frames for noise")
    first = images[0]
    w, h = first.size
    # Whole-crop RMS includes every pixel. Also compare complete, equal-area
    # tiles to distinguish a localized flash from a change across a surface.
    tiles = [(x, y, x + 16, y + 16) for y in range(0, h - 15, 16) for x in range(0, w - 15, 16)]
    energies = [0] * len(tiles)
    low = high = last = first
    hist = [0] * 256
    for frame in images[1:]:
        check(frame.size == first.size and frame.mode == first.mode == "L", "Changed noise viewport")
        low = ImageChops.darker(low, frame)
        high = ImageChops.lighter(high, frame)
        step = ImageChops.difference(last, frame)
        hist = [a + b for a, b in zip(hist, step.histogram())]
        for i, tile in enumerate(tiles):
            energies[i] += sum(n * j * j for j, n in enumerate(step.crop(tile).histogram()) if n)
        last = frame
    span = ImageChops.difference(high, low).histogram()
    gradient = ImageChops.difference(last.crop((1, 0, w, h)), last.crop((0, 0, w - 1, h)))
    local = None
    if tiles:
        values = sorted(math.sqrt(e / (256 * (len(images) - 1))) for e in energies)
        peak = tiles[energies.index(max(energies))]
        local = dict(size=16, count=len(tiles), median=median(values),
                     p90=values[math.ceil(.9 * len(values)) - 1], maximum=values[-1],
                     maximum_origin=[origin[0] + peak[0], origin[1] + peak[1]])
    return dict(pixels=w * h, samples=len(images), mean_luma=ImageStat.Stat(last).mean[0],
                tile_rms=local,
                horizontal_detail=ImageStat.Stat(gradient).mean[0],
                rms=math.sqrt(sum(i * i * n for i, n in enumerate(hist)) / sum(hist)),
                step_p95=_percentile(hist, .95), step_p99=_percentile(hist, .99),
                range_p95=_percentile(span, .95), range_p99=_percentile(span, .99),
                changed_fraction=1. - span[0] / sum(span))


def _read_depth(frame):
    path = Path(frame["path"]).with_suffix(".depth.f32")
    deadline = time.monotonic() + 10
    while not path.exists() and time.monotonic() < deadline:
        time.sleep(.02)
    check(path.exists() and path.stat().st_size == SIZE[0] * SIZE[1] * 4,
          f"Missing complete R32Float depth for {path}")
    raw = Image.frombytes("F", SIZE, path.read_bytes(), "raw", "F;32F")
    active = tuple(frame["viewport"])
    check(all(0 < s <= n for s, n in zip(active, SIZE)), f"Invalid internal viewport {active}")
    return raw.crop((0, 0, *active)).resize(SIZE, Image.Resampling.NEAREST)


def exposure_mask(kind, old, new, clean=None):
    """R32Float reversed Z. Weapons occupy exactly the reserved nearest 1/64."""
    check(old.size == new.size and (clean is None or clean.size == new.size), "Depth size changed")
    check(old.mode == new.mode == "F" and (clean is None or clean.mode == "F"),
          "Depth must be R32Float")
    a, b = array("f", old.tobytes()), array("f", new.tobytes())
    edge = 63 / 64
    if kind == "melee":
        inside = (edge < x <= 1 and 0 <= y <= edge for x, y in zip(a, b))
    elif kind == "reveal":
        check(clean is not None, "Missing target-free control depth")
        # Distinguish the removed actor from jitter between the two clear views.
        inside = (0 < y < x <= edge and 0 < z < x and x - max(z, y) > abs(z - y)
                  for x, y, z in zip(a, b, array("f", clean.tobytes())))
    else:
        # Exclude gradual changes on sloping surfaces. Only measure pixels
        # crossing a horizontal depth discontinuity in a single yaw step.
        w = old.width
        pan = FOCAL * math.tan(TURN)
        inside = (0 < y < x <= edge and 0 < i % w < w - 1
                  and min(a[i-1], a[i+1], x) > max(b[i-1], b[i+1], y)
                  and x - y > pan * max(abs(a[i-1] - a[i+1]), abs(b[i-1] - b[i+1]))
                  for i, (x, y) in enumerate(zip(a, b)))
    return Image.frombytes("L", old.size, bytes(255 if v else 0 for v in inside))


def _basis(camera):
    check("up" in camera, "Melee projection requires a dev-tools build reporting camera.up")

    def unit(v):
        length = math.hypot(*v)
        check(length > 0, "Degenerate camera basis")
        return tuple(x / length for x in v)

    def cross(a, b):
        return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])

    forward = unit(camera["forward"])
    right = unit(cross(forward, camera["up"]))
    return right, unit(cross(right, forward)), forward


def projection(previous, current):
    """Map a current world-depth sample to the previous camera, including parallax."""
    x, y, z = _basis(current)
    delta = [c - p for c, p in zip(current["position"], previous["position"])]
    def row(v):
        return tuple(sum(a * b for a, b in zip(v, u)) for u in (x, y, z, delta))

    (xa, xb, xc, xd), (ya, yb, yc, yd), (za, zb, zc, zd) = map(row, _basis(previous))
    cx, cy = SIZE[0] / 2, SIZE[1] / 2

    def project(i, j, depth):
        # Divide the full point by its current forward distance. The translation
        # then scales by reciprocal distance, unlike a rotation-only warp.
        u, v, inv = (i + .5 - cx) / FOCAL, (cy - j - .5) / FOCAL, depth / NEAR
        distance = za * u + zb * v + zc + zd * inv
        if distance <= 0:
            return None
        px = math.floor(cx + FOCAL * (xa * u + xb * v + xc + xd * inv) / distance)
        py = math.floor(cy - FOCAL * (ya * u + yb * v + yc + yd * inv) / distance)
        if 0 <= px < SIZE[0] and 0 <= py < SIZE[1]:
            return px, py, depth / distance
        return None
    return project


def melee_reference(before, after, previous, current, image, box):
    """Sample old colour only for new world points previously covered by the gun."""
    project = projection(previous, current)
    old = array("f", before.tobytes())
    depths = array("f", after.crop(box).tobytes())
    pixels = image.tobytes()
    width, height = box[2] - box[0], box[3] - box[1]
    mask, colours = bytearray(len(depths)), bytearray(len(depths))
    checked = matched = 0
    for i, d in enumerate(depths):
        if not 0 < d <= 63 / 64:
            continue
        prior = project(box[0] + i % width, box[1] + i // width, d)
        if not prior:
            continue
        x, y, expected = prior
        k = y * SIZE[0] + x
        if 63 / 64 < old[k] <= 1:
            mask[i], colours[i] = 255, pixels[k]
        elif 0 < old[k] and 0 < x < SIZE[0] - 1 and 0 < y < SIZE[1] - 1 and i % 13 == 0:
            # Cross-check the transform on independent stationary world geometry.
            # Allow an adjacent depth footprint for jitter and nearest sampling.
            patch = [old[k + dy * SIZE[0] + dx] for dy in (-1, 0, 1) for dx in (-1, 0, 1)]
            checked += 1
            matched += min(patch) - 1.e-6 <= expected <= max(patch) + 1.e-6
    check(checked and matched * 2 > checked, f"World reprojection failed at {checked - matched}/{checked} probes")
    shape = (width, height)
    return (Image.frombytes("L", shape, bytes(colours)), Image.frombytes("L", shape, bytes(mask)),
            dict(probes=checked, matched=matched, translation=math.dist(previous["position"], current["position"])))


def trails(before, images, mask):
    """Fit the old silhouette's contrast to each new frame against the late held pose."""
    check(len(images) >= 6, "Need early and late samples for a trail comparison")
    check(all(im.size == mask.size for im in [before, *images]), "Changed trail viewport")
    indices = [i for i, v in enumerate(mask.tobytes()) if v]
    check(indices, "No verified depth transition in the silhouette crop")
    old = before.tobytes()
    rows = [image.tobytes() for image in images]
    half = len(rows) // 2
    late = rows[half:]
    # Integer numerators avoid rounding a reference image. A coefficient of
    # one means the old silhouette stayed in place, zero means no imprint.
    means = [sum(row[i] for row in late) for i in indices]
    contrast = [old[i] * len(late) - m for i, m in zip(indices, means)]
    energy = sum(v * v for v in contrast)
    check(energy > 0, "Depth transition had no measurable image contrast")
    coefficients = [sum((row[i] * len(late) - m) * d for i, m, d in zip(indices, means, contrast))
                    / energy for row in rows]
    quantization = len(late) * sum(map(abs, contrast)) / energy
    ceiling = max(map(abs, coefficients[half:])) + quantization
    # Reject repeated old-colour correlation beyond the late pose's own
    # fluctuations plus one display code. A one-sample transient is reported.
    persistent = any(min(a, b) > ceiling for a, b in zip(coefficients[:half-1], coefficients[1:half]))
    return dict(pixels=len(indices), contrast_rms=math.sqrt(energy / len(indices)) / len(late),
                old_pose_fraction=coefficients, late_floor=ceiling, one_code=quantization,
                persistent=persistent)


def _transition(name, holds, images):
    hold = holds[name]
    box = SILHOUETTES[name]
    reference = hold["before"]
    before = _read_depth(reference)
    after = _read_depth(hold["frames"][-1])
    clear = _read_depth(holds["pan"]["frames"][-1]).crop(box) if name == "reveal" else None
    with Image.open(reference["path"]) as image:
        if name == "melee":
            prior, mask, hold["reprojection"] = melee_reference(
                before, after, holds["pan"]["pose"]["camera"], hold["pose"]["camera"],
                image.convert("L"), box)
        else:
            prior = image.crop(box).convert("L")
            mask = exposure_mask(name, before.crop(box), after.crop(box), clear)
    if name == "reveal":
        mask.paste(0, (905 - box[0], 498 - box[1], 1015 - box[0], 582 - box[1]))
    hold["trail"] = trails(prior, images, mask)
    if "burst" in hold:
        trail = hold["trail"]
        hold["burst"]["residuals"] = [
            dict(frame=f["frame"], old_pose_fraction=coefficient,
                 above_floor=coefficient > trail["late_floor"])
            for f, coefficient in zip(hold["frames"][:4], trail["old_pose_fraction"][:4], strict=True)
        ]


def sparks(images, origin=(0, 0)):
    """Catch even a single coloured flash hidden by a low average luma RMS."""
    check(len(images) >= 3, "Need a stationary series for per-pixel comparison")
    w, h = images[0].size
    check(all(im.size == (w, h) and im.mode == "RGB" for im in images), "Changed spark viewport")
    n = len(images)
    # Each pixel gets its own RGB reference. A permanent sharp highlight
    # or a bright seam in an authored texture is not a temporal outlier.
    values = [im.tobytes() for im in images]
    middle = n // 2
    if n % 2:
        reference = bytes(sorted(v)[middle] for v in zip(*values))
    else:
        reference = bytes(round(sum(sorted(v)[middle-1:middle+1]) / 2) for v in zip(*values))
    base = Image.frombytes("RGB", (w, h), reference)
    counts, peak, worst = [], 0, None
    for index, image in enumerate(images):
        red, green, blue = ImageChops.subtract(image, base).split()
        change = ImageChops.lighter(ImageChops.lighter(red, green), blue)
        histogram = change.histogram()
        counts.append(sum(histogram[21:]))
        maximum = change.getextrema()[1]
        if maximum > peak:
            peak = maximum
            p = change.tobytes().index(peak)
            worst = dict(frame=index, x=p % w + origin[0], y=p // w + origin[1])
    return dict(peak=peak, worst=worst, over_20=counts, mean_over_20=sum(counts)/n)


def assess(report):
    holds = report["holds"]
    errors = {}
    for name, hold in holds.items():
        if len(hold["frames"]) != report["samples"]:
            errors[name] = "Incomplete capture series"
            continue
        crops = {key: [] for key in REGIONS}
        colors = {key: [] for key in SPARK_REGIONS} if name in ("off", "on", "static") else {}
        images = []
        for frame in hold["frames"]:
            with Image.open(frame["path"]) as image:
                for key, box in REGIONS.items():
                    crops[key].append(image.crop(box).convert("L"))
                for key in colors:
                    colors[key].append(image.crop(SPARK_REGIONS[key]).convert("RGB"))
                if name in SILHOUETTES:
                    images.append(image.crop(SILHOUETTES[name]).convert("L"))
        hold["regions"] = {key: noise(values, REGIONS[key][:2]) for key, values in crops.items()}
        if colors:
            hold["sparks"] = {k: sparks(v, SPARK_REGIONS[k][:2]) for k, v in colors.items()}
        if images:
            try:
                _transition(name, holds, images)
            except ValidationFailure as error:
                errors[name] = str(error)
    if all("regions" in holds.get(k, {}) for k in ("off", "on")):
        report["paired"] = {}
        for region in REGIONS:
            off, on = [holds[mode]["regions"][region] for mode in ("off", "on")]
            report["paired"][region] = dict(
                rms_change=on["rms"] - off["rms"],
                rms_ratio=on["rms"] / off["rms"] if off["rms"] else None,
                median_tile_change=on["tile_rms"]["median"] - off["tile_rms"]["median"],
                p90_tile_change=on["tile_rms"]["p90"] - off["tile_rms"]["p90"],
                detail_change=on["horizontal_detail"] - off["horizontal_detail"],
                brightness_change=on["mean_luma"] - off["mean_luma"])
    check(not errors, f"Incomplete temporal evidence: {errors}")


def _paused(client):
    return client.wait(lambda s: s["game_state"] == "Paused" and s["control"]["paused"],
                       seconds=15, realtime=True)


def _resume(client):
    client.send(dict(op="resume"))
    return client.wait(lambda s: s["game_state"] == "Playing", seconds=15, realtime=True)


def _motion(client, name, burst, aim):
    # Arm before sending the command. No receipt polling selects the images.
    reveal = name == "reveal"
    if reveal and not burst:
        _resume(client)
    first = client.next_id
    if not reveal:
        held = ["melee"] if name == "melee" else []
        client.send(dict(op="input", ticks=1, held=held, aim=aim), wait=False)
    if burst:
        client.send(dict(op="capture", name=f"temporal-{name}", after_command=client.next_id + 1),
                    wait=False)
    client.send(dict(op="range", targets=[]) if reveal else dict(op="step"), wait=False)
    if reveal and not burst:
        client.send(dict(op="pause"), wait=False)
    return first


def _match_burst(stamps, tick, recent=None, baseline=0):
    ids = [f["frame"] for f in stamps]
    check(len(ids) == 4 and all(type(frame) is int and 0 <= frame < 2**32 for frame in ids)
          and ids == [(ids[0] + i) % 2**32 for i in range(4)],
          f"Missing, repeated or nonconsecutive render frame in {ids}")
    check(all(type(f["tick"]) is int and f["tick"] == tick for f in stamps),
          f"Simulation changed during frames {ids}")
    if recent is None:
        return [{} for _ in ids]
    matched = [r for r in recent if r["frame"] in ids]
    check([r["frame"] for r in matched] == ids and
          all(type(r["frame"]) is int and type(r.get("sequence")) is int
              and type(r.get("reused")) is bool for r in matched),
          f"Temporal resolve did not complete exactly once for frames {ids}: {matched}")
    sequence = [r["sequence"] for r in matched]
    check(sequence[0] > baseline and sequence == list(range(sequence[0], sequence[0] + 4)),
          f"Stale or skipped temporal completion numbers {sequence} after {baseline}")
    return matched


def _read_burst(client, hold, name, start, first):
    length = client.next_id - first
    def ready(state):
        rows = client.receipts(first, length)
        for row in rows:
            check(row["phase"] in ("accepted", "executed"), f"Transition command failed: {row}")
        return all(r["phase"] == "executed" for r in rows) and state["game_state"] == "Paused"

    client.wait(ready, seconds=30, realtime=True)
    rows = client.receipts(first, length)
    batch, action = rows[-2:]
    state = client.state()
    tick = state["control"]["tick"]
    trigger = action["request"]["id"]
    check(batch["after"]["after_command"] == trigger and all(r["executed_tick"] == tick for r in rows),
          f"Capture and transition did not finish at tick {tick}: {rows}")
    check(tick == start["control"]["tick"] + int(name != "reveal"), f"Unexpected {name} step")
    stamps = batch["after"]["frames"]
    hold["burst"] = dict(command=trigger, capture=batch["request"]["id"], stamps=stamps)
    gpu = state["renderer"]
    active = gpu["mode"] != "original" and gpu["temporal_lighting"]["enabled"]
    recent = gpu["temporal_lighting"].get("recent", []) if active else None
    baseline = start["renderer"]["temporal_lighting"]["frames"] if active else 0
    if active:
        hold["burst"]["recent"] = recent
    matches = _match_burst(stamps, tick, recent, baseline)
    if active:
        hold["burst"]["recent"] = matches
    for i, (stamp, resolve) in enumerate(zip(stamps, matches, strict=True)):
        path = client.report / f"temporal-{name}-{i:02}.png"
        check(Path(stamp["capture"]) == path and (stamp["width"], stamp["height"]) == SIZE,
              f"Invalid burst capture receipt for {path}: {stamp}")
        with Image.open(path) as image:
            check(image.format == "PNG" and image.size == SIZE, f"Invalid burst image {path}")
            image.verify()
        hold["frames"].append(dict(path=str(path), width=SIZE[0], height=SIZE[1], tick=tick,
                                   frame=stamp["frame"], viewport=list(SIZE) if gpu["mode"] == "original"
                                   else gpu["size"], lighting=dict(enabled=active, **resolve)))
    hold["pose"] = _pose(state)
    _still(state, hold["pose"])
    print(name, "consecutive render frames", [s["frame"] for s in stamps],
          "temporal resolves", [r["sequence"] for r in matches if "sequence" in r], flush=True)
    return state


def _gpu(state):
    gpu = state["renderer"]
    if gpu["mode"] == "original":
        return gpu["contact_shadows"].get("completed_frames")
    return gpu["completed_frames"]


def _pose(state):
    p = state["player"]
    return dict(tick=state["control"]["tick"], camera=state["camera"],
                action=state["firing"]["action"], weapon=state["firing"]["weapon"],
                player={key: p[key] for key in ("feet", "eye", "velocity", "yaw", "pitch", "grounded")})


def _still(state, pose):
    check(state["game_state"] == "Paused" and state["control"]["paused"] and "muzzle" in state,
          "Inspection mode and a paused simulation are required")
    check(_pose(state) == pose, f"Camera, input or simulation drifted from {pose} to {_pose(state)}")


def _settle(client, state):
    pose = _pose(state)
    start = _gpu(state)
    if state["renderer"]["mode"] == "original" and not state["renderer"]["contact_shadows"]["enabled"]:
        time.sleep(.5)
        result = client.state()
    else:
        result = client.wait(lambda s: _gpu(s) >= start + 40, realtime=True, seconds=30)
    _still(result, pose)
    return result


def _snap(client, name, start):
    image = capture(client, name)
    state = client.state()
    check((image["width"], image["height"]) == SIZE, f"Expected 1920x1080, got {image}")
    gpu = state["renderer"]
    lighting = dict(gpu.get("temporal_lighting", {}))
    lighting.pop("recent", None)
    image.update(viewport=list(SIZE) if gpu["mode"] == "original" else gpu["size"],
                 gpu_before=_gpu(start), gpu_after=_gpu(state), tick=state["control"]["tick"],
                 lighting=lighting)
    return image, state


def _hold(client, report, name, start, count, *, before=None, aim=None):
    hold = report["holds"][name] = dict(frames=[], before=before)
    state = start
    if before is not None:
        burst = report["consecutive_frames"]
        first = _motion(client, name, burst, aim)
        if burst:
            state = _read_burst(client, hold, name, start, first)
    for i in range(len(hold["frames"]), count):
        image, state = _snap(client, f"temporal-{name}-{i:02}", state)
        hold["frames"].append(image)
        if i == 0:
            if before is not None:
                for row in client.receipts(first, 2):
                    check(row["phase"] == "executed", f"Transition command did not execute: {row}")
            hold["pose"] = _pose(state if before is not None else start)
        _still(state, hold["pose"])
    hold["gpu"] = state["renderer"]
    lighting = hold["gpu"].get("temporal_lighting")
    if lighting is not None and hold["gpu"]["mode"] != "original":
        baseline = start["renderer"]["temporal_lighting"]
        hold["history"] = {k: lighting[k] - baseline[k] for k in ("frames", "reprojected_frames", "resets")}
        check(all(f["lighting"]["enabled"] == lighting["enabled"] for f in hold["frames"]),
              f"Temporal mode changed during the {name} hold")
        if lighting["enabled"]:
            check(hold["history"]["reprojected_frames"] > 0, f"No history reuse during {name}")
        else:
            check(hold["history"]["frames"] == 0, f"Disabled history rendered during {name}")
    print(name, "held", count, "images at tick", hold["pose"]["tick"],
          "GPU bounds", _gpu(start), _gpu(state), flush=True)
    return state


def _water(client, initial):
    client.send(dict(op="range", targets=[]))
    client.send(dict(op="assist", god=True, points=initial["round"]["points"], ammo=False, doors=True))
    client.input(75)
    index, record = PORTALS["water"]
    collect_part(client, "part.gramophone_vinyl.player")
    collect_part(client, f"part.gramophone_vinyl.{record}")
    enter_portal(client, "water", index)
    feet, aim = POSES["water"]
    client.send(dict(op="teleport", feet=feet))
    client.input(60, aim=aim)
    client.wait(lambda s: s["portals"]["crystals_ready"][index], seconds=15)
    client.input(135, aim=aim)
    client.send(dict(op="pause"), label="Measure steady water plinth lighting")
    pose = _paused(client)
    p = pose["player"]
    check(math.dist(p["feet"], feet) < .25 and p["grounded"] and math.hypot(*p["velocity"]) < .01,
          "Did not settle on the water plinth viewpoint")
    check(pose["firing"]["ready"] and not pose["firing"]["ads"], "Need a settled hip-fire view")
    return pose


def _camera_check(before, after, *, turn=0.):
    a, b = before["camera"], after["camera"]
    check(a["position"] == b["position"], f"Camera translated between poses: {a}, {b}")
    if not turn:
        check(a == b, f"Camera changed during disocclusion: {a}, {b}")
        return
    yaw = lambda v: math.atan2(-v[0], -v[2])
    actual = math.remainder(yaw(b["forward"]) - yaw(a["forward"]), math.tau)
    check(abs(actual - turn) < 1.e-5 and abs(b["forward"][1] - a["forward"][1]) < 1.e-5,
          f"Yaw-only camera step missed its requested turn: {a}, {b}")
    for pose in (a, b):
        if "up" in pose:
            f, u = pose["forward"], pose["up"]
            check(abs(f[0] * u[2] - f[2] * u[0]) < 1.e-5, f"Camera rolled during yaw step: {pose}")


def _validate_mode(initial, state, dlss, reconstruction, lighting):
    gpu, first = state["renderer"], initial["renderer"]
    check(gpu["mode"] == first["mode"], "Rendering path changed")
    if gpu["mode"] == "original":
        check(dlss == "off" and not reconstruction, "Original control must render at native resolution")
        return
    scaled = dlss == "quality"
    check(gpu["mode"] in ("balanced", "quality", "ultra") and dlss in ("off", "quality"),
          f"Unexpected RT mode {gpu['mode']}, DLSS {dlss}")
    check(gpu["completed_frames"] > first["completed_frames"] and gpu["camera_only_models"] > 0,
          "No live ray scene or weapon geometry")
    check(gpu["spatial_denoise"] != reconstruction and (tuple(gpu["size"]) != SIZE) == scaled
          and (gpu["weapon_resolves"] > first["weapon_resolves"]) == scaled,
          f"Renderer counters disagree with requested resolution or reconstruction: {gpu}")
    counters = gpu.get("temporal_lighting")
    if lighting != "default":
        check(counters and counters["enabled"] == (lighting != "off"), "Missing temporal lighting mode")
    if counters and counters["enabled"]:
        stage = "ray_reconstruction" if reconstruction else "super_resolution" if scaled else "native"
        check(counters["stage"] == stage and tuple(counters["size"]) == SIZE,
              f"Unexpected temporal stage or history size {counters}")
        check(counters["frames"] > 0 and counters["reprojected_frames"] > 0,
              f"No temporal reprojection recorded: {counters}")


def rendering(client, dlss, reconstruction, *, samples=12, lighting="default"):
    initial = client.state()
    check(initial["map"] == "origins" and initial["speed"] == 1, "Temporal check requires Origins at 1x")
    check(12 <= samples <= 20, "Use 12–20 captures per hold")
    consecutive = initial["control"].get("capture_frames", 0)
    check(consecutive in (0, 4), f"Unexpected capture burst size {consecutive}")
    report = dict(renderer=initial["renderer"]["mode"], dlss=dlss, reconstruction=reconstruction,
                  lighting=lighting, samples=samples, regions=REGIONS, silhouettes=SILHOUETTES, holds={},
                  assists=["paid doors", "god", "teleport", "frozen rounds and enemy", "range target"],
                  consecutive_frames=consecutive,
                  sampling=("Motion starts with four consecutive render frames at the transition tick. "
                            if consecutive else "Legacy capture without first-frame timing. ")
                           + "Serial PNGs have GPU counter bounds and can skip intervening frames.")
    path = client.report / "temporal.json"
    def save():
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")

    try:
        state = _water(client, initial)
        report["roll_telemetry"] = "up" in state["camera"]
        paired = lighting == "pair" and report["renderer"] != "original"
        if paired:
            check("temporal_lighting" in state["renderer"], "This build has no temporal history switch")
        for label in (("off", "on") if paired else ("static",)):
            if paired:
                resets = state["renderer"]["temporal_lighting"]["resets"]
                client.send(dict(op="render_feature", feature="temporal_lighting", enabled=label == "on"))
            state = _settle(client, state)
            if paired:
                check(state["renderer"]["temporal_lighting"]["enabled"] == (label == "on"),
                      "Temporal lighting switch did not apply")
                if label == "on":
                    check(state["renderer"]["temporal_lighting"]["resets"] > resets,
                          "Re-enabling temporal lighting did not reset history")
            state = _hold(client, report, label, state, samples)
            if label == "on" and "pairs" in state["renderer"]["temporal_lighting"]:
                check(state["renderer"]["temporal_lighting"]["pairs"] == 24,
                      "Missing matching pre-film input/output captures")
                report["lighting_pairs"] = True
            save()
        _validate_mode(initial, state, dlss, reconstruction, lighting)
        before = report["holds"][label]["frames"][-1]
        turn = TURN
        x, y, z = state["player"]["eye"]
        yaw = state["player"]["yaw"] + turn
        pitch = state["player"]["pitch"]
        aim = [x - 10 * math.sin(yaw), y + 10 * math.tan(pitch), z - 10 * math.cos(yaw)]
        pan = _hold(client, report, "pan", state, samples, before=before, aim=aim)
        check(pan["control"]["tick"] == state["control"]["tick"] + 1, "Pan missed fixed tick")
        _camera_check(state, pan, turn=turn)
        save()

        prev = report["holds"]["pan"]["frames"][-1]
        melee = _hold(client, report, "melee", pan, samples, before=prev)
        check(melee["firing"]["action"].startswith("Melee") and
              melee["control"]["tick"] == pan["control"]["tick"] + 1, "Missing melee motion")
        check(_pose(melee)["player"] == _pose(pan)["player"], "Player moved during the melee step")
        save()

        # Introduce one real, stationary actor in front of the lit background.
        # The earlier, clear view controls for depth jitter. No RGB alignment.
        _resume(client)
        client.input(70)
        eye = state["player"]["eye"]
        point = [eye[0] - 1.65 * math.sin(yaw), state["player"]["feet"][1],
                 eye[2] - 1.65 * math.cos(yaw)]
        target = client.send(dict(op="range", targets=[point]))["after"]["targets"]
        check(len(target) == 1, "Could not stage one foreground actor")
        report["target"] = dict(entity=target[0], feet=point)
        client.wait(lambda s: any(e["entity"] == target[0] and e["visible"] and e["skeletal_ready"]
                                  for e in s["enemies"]), seconds=10)
        client.input(25)
        client.send(dict(op="pause"))
        occupied = _settle(client, _paused(client))
        _camera_check(pan, occupied)
        prev, occupied = _snap(client, "target-prior", occupied)
        revealed = _hold(client, report, "reveal", occupied, samples, before=prev)
        _camera_check(occupied, revealed)
        check(not any(e["entity"] == target[0] for e in revealed["enemies"]), "Actor did not retire")
        _validate_mode(initial, revealed, dlss, reconstruction, lighting)
        save()
        assess(report)
        if report.get("lighting_pairs"):
            from lighting_pairs import measure
            report["lighting_pairs"] = measure(client.report, REGIONS)
        trails_found = [k for k, h in report["holds"].items() if h.get("trail", {}).get("persistent")]
        report["persistent"] = trails_found
        check(not trails_found, f"Repeated old-silhouette residual above the settled noise floor: {trails_found}")
        return dict(evidence=str(path), samples=samples, holds=list(report["holds"]), paired=report.get("paired"))
    except Exception as exc:
        report["error"] = str(exc)
        raise
    finally:
        save()
