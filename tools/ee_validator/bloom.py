"""Matched film comparisons on an actual thin depot light and one frozen M14 shot."""
import json
import math
import time

from PIL import Image, ImageChops, ImageDraw, ImageStat

from client import ValidationFailure
from muzzle import _origin, _paused, _step
from routes import capture


DEPOT = [-175.641, -1.41605, -130.937]
STRIP = [-170.770, -.208, -134.973]
EDGE = [-174.23, -.280, -135.340]
RIFLE = "weapon.m14_zm"
STEPS = (("on", True), ("off", False), ("restored", True))


def check(valid, message):
    if not valid:
        raise ValidationFailure(message)


def _frozen(state, reference):
    check(state["game_state"] == "Paused" and state["session"] == reference["session"]
          and state["control"]["tick"] == reference["control"]["tick"]
          and state["camera"] == reference["camera"]
          and all(state["player"][k] == reference["player"][k] for k in ("eye", "feet", "yaw", "pitch", "weapon")),
          "Bloom images must use a single frozen tick, camera and weapon")


def _feature(client, name, enabled):
    client.send(dict(op="render_feature", feature=name, enabled=enabled),
                label=f"Set {name} for the frozen film comparison")


def _sample(client, reference, name, enabled):
    _frozen(client.state(), reference)
    _feature(client, "film_bloom", enabled)
    gpu = client.state()["renderer"]
    film = gpu.get("film_bloom")
    traced = gpu["mode"] != "original"
    # The previous renderer lacks a film counter. With bloom off the FFT
    # deliberately stops, so wait for independently finished frames.
    def frames(renderer):
        if traced:
            return renderer["completed_frames"]
        if enabled and film is not None:
            return renderer["film_bloom"]["frames"]
        return renderer.get("contact_shadows", {}).get("completed_frames", 0)

    start = frames(gpu)
    counted = traced or enabled and film is not None or gpu.get("contact_shadows", {}).get("enabled")

    def settled(state):
        _frozen(state, reference)
        current = state["renderer"]
        if film is not None:
            value = current["film_bloom"]
            if value["enabled"] is not enabled or (enabled and value["frames"] <= film["frames"]):
                return False
        return not counted or frames(current) >= start + (32 if traced else 6)

    if not counted:
        time.sleep(.35)
    ready = client.wait(settled, seconds=45, realtime=True)
    frame = capture(client, name)
    final = client.state()
    check(settled(final), f"Renderer changed during {name}")
    if film is not None and not enabled:
        check(ready["renderer"]["film_bloom"]["frames"] == final["renderer"]["film_bloom"]["frames"],
              "The bloom pass still advanced while disabled")
    frame.update(tick=final["control"]["tick"], enabled=enabled,
                 film=final["renderer"].get("film_bloom"), completed=frames(final["renderer"]))
    return frame


def _take(client, state, case, report, save):
    item = report["cases"][case] = dict(tick=state["control"]["tick"], camera=state["camera"],
                                        eye=state["player"]["eye"], frames=[])
    for suffix, enabled in STEPS:
        frame = _sample(client, state, f"bloom-{case}-{suffix}", enabled)
        item["frames"].append(frame)
        save()


def _resume(client):
    client.send(dict(op="resume"))
    client.wait(lambda s: s["game_state"] == "Playing", seconds=15, realtime=True)


def _lit_phase(client, state, name, aim, report, save):
    # The stationary fluorescent tube flickers. Choose the first visibly
    # lit phase using only the direct source, before measuring any lens gain.
    probes = report.setdefault("lamp_probes", {}).setdefault(name, [])
    for attempt in range(10):
        if attempt:
            for _ in range(7):
                state = _step(client, state["control"]["tick"], aim, False)
                report["lamp_steps"] += 1
        frame = _sample(client, state, f"bloom-{name}-source-{attempt:02}", False)
        with Image.open(frame["path"]) as image:
            w, h = image.size
            left, right = (.69, 1.) if name == "edge" else (.37, .63)
            region = image.crop((round(w * left), round(h * .43), round(w * right), round(h * .54))).convert("L")
            bright = sum(region.histogram()[205:])
        active = bright >= 650 * w * h / (1920 * 1080)
        probes.append(dict(**frame, bright_pixels=bright, active=active))
        save()
        if active:
            return state
    raise ValidationFailure(f"No bright phase of the depot strip in {len(probes)} direct probes at {name}")


def _depot(client, report, save):
    # These are the actual starting feet. Correct only a different spawn.
    if math.dist(client.state()["player"]["feet"], DEPOT) > .05:
        client.send(dict(op="teleport", feet=DEPOT), label="Stand at the measured bus depot opening")
    for name, aim in (("strip", STRIP), ("edge", EDGE)):
        client.input(150 if name == "strip" else 70, aim=aim, label="Frame the light under the route map")
        client.send(dict(op="pause"))
        state = _paused(client)
        try:
            check(state["player"]["grounded"] and math.dist(state["player"]["feet"], DEPOT) < .08,
                  "The bus depot floor position changed")
            state = _lit_phase(client, state, name, aim, report, save)
            _take(client, state, name, report, save)
        finally:
            _feature(client, "film_bloom", True)
            _resume(client)


def _rifle(client, report, save):
    client.send(dict(op="loadout", active=RIFLE), label="Equip the common M14 for a short tracer")
    state = client.wait(lambda s: s["player"]["weapon"] == RIFLE and s["firing"]["ready"], seconds=15)
    level = report["map"]
    # Match the existing muzzle probe. TranZit's near wall isolates a tiny,
    # almost white tracer tip against a dark, stationary background.
    if level == "tranzit":
        feet, aim = [213.715988, 1.235141, 144.730209], [221.94, 2.1, 149.68]
    elif level == "dierise":
        feet, aim = [48.489, 86.697, -27.026], [48.539497, 84.442474, -13.855728]
    else:
        x, y, z = state["player"]["eye"]
        feet, aim = None, [x + .2, y - 1.2, z - 11]
    if feet:
        client.send(dict(op="teleport", feet=feet), label="Stand at the measured rifle sightline")
    client.input(160, aim=aim, label="Settle before the measured shot")
    magazine = client.state()["firing"]["magazine"]
    for _ in range(2):
        client.input(1, ("fire",), aim=aim)
        client.input(38, aim=aim)
    client.send(dict(op="pause"))
    state = _paused(client)
    try:
        check(state["firing"]["magazine"] == magazine - 2 and state["firing"]["ready"],
              "Expected two ordinary M14 shots before the tracer")
        shot = _step(client, state["control"]["tick"], aim, True)
        check(shot["firing"]["magazine"] == magazine - 3, "The measured shot did not consume one round")
        report["shot"] = dict(muzzle=_origin(shot["muzzle"]), aim=aim, tick=shot["control"]["tick"])
        for name, show in (("tracer", False), ("flash", True)):
            _feature(client, "muzzle_effects", show)
            current = client.wait(lambda s: s["muzzle"]["enabled"] is show, realtime=True)
            _frozen(current, shot)
            check(current["muzzle"]["flashes"] == shot["muzzle"]["flashes"], "The source moved while paused")
            _take(client, shot, name, report, save)
    finally:
        _feature(client, "muzzle_effects", True)
        _feature(client, "film_bloom", True)
        _resume(client)


def _band(images, box, mask=None):
    crops = [im.crop(box) for im in images]
    a, b, c = [ImageStat.Stat(im, mask).mean[0] for im in crops]
    noise = ImageStat.Stat(ImageChops.difference(crops[0], crops[2]), mask).mean[0]
    return dict(gain=round(min(a, c) - b, 4), noise=round(noise, 4))


def _strip(images, edge):
    # Locate the actual white core from the film-disabled reference. Do not
    # select the strongest difference, which would bias this measurement.
    w, h = images[1].size
    sx, sy = w / 1920, h / 1080
    x0, x1 = (round(w * .69), w) if edge else (round(.37 * w), round(.63 * w))
    top = round(h * .38)
    core = images[1].crop((x0, top, x1, round(.60 * h))).point(lambda v: 255 if v >= 205 else 0)
    rows = [core.crop((0, y, core.width, y + 1)).histogram()[255] for y in range(core.height)]
    peak = rows.index(max(rows))
    check(rows[peak] >= 75 * sx, f"Depot strip missing from the direct image, peak row {rows[peak]} px")
    # Perspective tilts the strip at the edge. Find its full width and the
    # local height on the sampled section rather than assuming a level line.
    lo = max(peak - round(26 * sy), 0)
    hi = min(peak + round(26 * sy) + 1, core.height)
    bounds = core.crop((0, lo, core.width, hi)).getbbox()
    left, right = x0 + bounds[0], x0 + bounds[2]
    # Sample the clear left section of the light, away from the mannequin.
    a, b = left + round(30 * sx), left + round(119 * sx)
    section = core.crop((a - x0, lo, b - x0, hi)).getbbox()
    check(section and section[2] - section[0] > .5 * (b - a), "No continuous lamp under the route map")
    y = top + lo + (section[1] + section[3] - 1) // 2
    data = dict(source=[left, y, right], width=w, bright_columns=rows[peak])
    for tag, sign in (("above", -1), ("below", 1)):
        profile = []
        for lo, hi in ((9, 22), (29, 49), (83, 115)):
            y0, y1 = sorted(round(y + sign * v * sy) for v in (lo, hi))
            profile.append(_band(images, (a, y0, b, y1)))
        data[tag] = profile
    if edge:
        data["opposite"] = _band(images, (0, y - round(36 * sy), round(56 * sx), y + round(36 * sy)))
        data["opposite_peak"] = max(_band(images, (0, y + round(start * sy), round(26 * sx),
                                                   y + round((start + 6) * sy)))["gain"]
                                    for start in range(-24, 24, 6))
    return data


def _point(images, flash):
    direct = images[1]
    w, h = direct.size
    scale = h / 1080
    x0, y0 = round(w * .5 + 52 * scale), round(h * .54)
    half = round((107 if flash else 55) * scale)
    search = direct.crop((x0 - half, y0 - half, x0 + half, y0 + half))
    peak = search.getextrema()[1]
    threshold = max(145, peak - 40)
    pixels = [(x0 - half + x, y0 - half + y) for y in range(search.height) for x in range(search.width)
              if search.getpixel((x, y)) >= threshold]
    check(len(pixels) >= max(8, 25 * scale * scale), f"No compact tracer or flash in direct frame, peak={peak}")
    x, y = [round(sum(axis) / len(pixels)) for axis in zip(*pixels)]
    radii = sorted(math.hypot(px - x, py - y) for px, py in pixels)
    core = max(12 * scale, radii[round(.95 * (len(radii) - 1))])

    def ring(lo, hi, sector=None):
        outer = round(core + hi * scale)
        inner = round(core + lo * scale)
        mask = Image.new("L", (outer * 2 + 1,) * 2)
        draw = ImageDraw.Draw(mask)
        if sector is None:
            draw.ellipse((0, 0, outer * 2, outer * 2), fill=255)
        else:
            draw.pieslice((0, 0, outer * 2, outer * 2), sector - 15, sector + 15, fill=255)
        draw.ellipse((outer - inner, outer - inner, outer + inner, outer + inner), fill=0)
        return _band(images, (x - outer, y - outer, x + outer + 1, y + outer + 1), mask)

    # A thin horizontal or vertical ray can hide in a sector average. Check
    # each outer axis against narrow parallel patches on both sides of it.
    def spoke(axis, sign, offset):
        a, b = sorted(round(xy * sign) for xy in (core + 40 * scale, core + 128 * scale))
        lo, hi = [round((offset + d) * scale) for d in (-2, 2)]
        box = (x + a, y + lo, x + b, y + hi) if axis == 0 else (x + lo, y + a, x + hi, y + b)
        return _band(images, box)["gain"]

    streak = max(spoke(axis, sign, 0) - max(spoke(axis, sign, -11), spoke(axis, sign, 11))
                 for axis in (0, 1) for sign in (-1, 1))
    return dict(source=[x, y], pixels=len(pixels), radius=round(core, 2), peak=peak,
                streak_excess=round(streak, 4),
                profile=[ring(5, 22), ring(30, 51), ring(86, 119)],
                sectors=[ring(10, 40, a)["gain"] for a in range(0, 360, 30)])


def _grid(frames):
    records = [f.get("film") for f in frames]
    if all(r is None for r in records):
        return None
    check(all(records), "Lost bloom counters during capture")
    first, off, last = records
    check([r["enabled"] for r in records] == [True, False, True]
          and 0 < first["frames"] <= off["frames"] < last["frames"], f"Missing completed film passes: {records}")
    grid = {k: first[k] for k in ("kernel_size", "extent", "fft_size")}
    check(all(r[k] == v for r in records for k, v in grid.items()), "Film grid changed between images")
    kernel = grid["kernel_size"]
    check(kernel >= 3 and kernel % 2 and len(grid["extent"]) == len(grid["fft_size"]) == 2,
          f"Invalid film dimensions: {grid}")
    for n, padded in zip(grid["extent"], grid["fft_size"]):
        check(n > 0 and padded >= n + kernel - 1 and padded & (padded - 1) == 0,
              f"FFT needs full non-wrapping kernel padding: {grid}")
    return grid


def compare(frames, name):
    check(len(frames) == 3 and [f["enabled"] for f in frames] == [True, False, True]
          and len({f["tick"] for f in frames}) == 1 and len({str(f["path"]) for f in frames}) == 3,
          "Expected separate matched on/off/on frames")
    grid = _grid(frames)
    images = []
    for f in frames:
        with Image.open(f["path"]) as image:
            images.append(image.convert("L"))
    w, h = images[0].size
    check(w >= 640 and h >= 360 and all(im.size == (w, h) for im in images), "Mismatched display resolution")
    metrics = _strip(images, name == "edge") if name in ("strip", "edge") else _point(images, name == "flash")
    metrics["fft"] = grid
    # The normal HUD is hidden during inspection. Only the invariant first
    # line of the validator overlay is a UI control. Line two names each PNG.
    title = (18, 17, min(w, 370), 40)
    labels = [im.crop(title) for im in images]
    ink = labels[0].point(lambda p: 255 if p >= 215 else 0)
    count = ink.histogram()[255]
    check(count > 65, "Missing invariant validator overlay")
    metrics["overlay"] = max(sum(ImageChops.difference(labels[0], l).histogram(ink)[4:]) / count
                             for l in labels[1:])
    signal = ImageChops.subtract(ImageChops.darker(images[0], images[2]), images[1])
    blocks = signal.resize((96, 54), Image.Resampling.BOX)
    # Exclude the validator and the measured source plus halo, keeping
    # all four frame borders. Preserve peaks a whole-frame average misses.
    left, row, *end = metrics["source"]
    right = end[0] if end else left
    margin = .27 * h + metrics.get("radius", 0.)
    tiles = [blocks.getpixel((x, y)) for y in range(54) for x in range(96)
             if (y * h / 54 >= 104 or x * w / 96 >= 460)
             and (not left - margin <= (x + .5) * w / 96 <= right + margin
                  or abs((y + .5) * h / 54 - row) > margin)]
    metrics.update(distant_peak=max(tiles), distant_mean=round(sum(tiles) / len(tiles), 4))
    return metrics


def _falloff(profile, label):
    near, mid, far = profile
    tolerance = max(.25, 2 * max(p["noise"] for p in profile))
    check(near["gain"] > max(1., tolerance)
          and near["gain"] - far["gain"] > max(.5, tolerance)
          and near["gain"] + tolerance > mid["gain"] > far["gain"] - tolerance,
          f"No repeatable falloff at {label}: {profile}")


def verify(report):
    cases = {k: c["metrics"] for k, c in report["cases"].items()}
    for key, data in cases.items():
        check(data["overlay"] < .01, f"Overlay text changed during {key}")
    depot = report["map"] == "tranzit"
    if depot:
        for key in ("strip", "edge"):
            data = cases[key]
            for side in ("above", "below"):
                _falloff(data[side], f"{key} {side}")
        edge = cases["edge"]
        check(edge["source"][2] >= edge["width"] * .97, f"Strip missed the right edge: {edge['source']}")
        check(edge["opposite"]["gain"] < 3 and edge["opposite_peak"] < 6,
              f"Bloom wrapped to the opposite edge: {edge['opposite']}, peak={edge['opposite_peak']}")
    # The focused tracer is the directional control. The larger muzzle sprite
    # itself is asymmetric, so use its radial falloff without a sector limit.
    tracer = cases["tracer"]
    sectors = sorted(tracer["sectors"])
    check(sectors[-1] < 2.6 * max(1., sectors[5])
          and tracer["streak_excess"] < max(3., .15 * tracer["profile"][0]["gain"]),
          f"Directional bloom streak: {sectors}, excess={tracer['streak_excess']}")
    # The depot shooting lane is dark. Other spawn lanes contain unrelated
    # lights with measured peaks up to 15 and means up to 2.2 display levels.
    peak, mean = (14, 3) if depot else (24, 4)
    for key in ("tracer", "flash"):
        data = cases[key]
        _falloff(data["profile"], key)
        check(data["distant_peak"] < peak and data["distant_mean"] < mean, f"Distant {key} ghost: {data}")


def validate(client, map_name, assets):
    state = client.state()
    check(state["map"] == map_name and state["game_state"] == "Playing", "Expected a loaded live level")
    report = dict(map=map_name, renderer=state["renderer"]["mode"], session=state["session"], cases={}, lamp_steps=0,
                  units="Display luma on a 0 to 255 scale, measured after film processing",
                  ui_control="Validator title only. The regular HUD is hidden during paused captures.",
                  assisted=["Invulnerability, M14 selection and standing positions for matched views"])
    path = client.report / "bloom.json"

    def save():
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")

    try:
        client.send(dict(op="assist", god=True, points=state["round"]["points"], ammo=False, doors=True))
        client.input(70, label="Settle into the level")
        if map_name == "tranzit":
            _depot(client, report, save)
        _rifle(client, report, save)
        for name, case in report["cases"].items():
            case["metrics"] = compare(case["frames"], name)
        grids = [case["metrics"]["fft"] for case in report["cases"].values()]
        check(all(g == grids[0] for g in grids), "Bloom pipeline changed between poses")
        report["pipeline"] = "fft" if grids[0] else "legacy_without_fft_counters"
        final = client.state()
        report["pauses"] = final["evidence"]["pauses"]
        expected_pauses = (4 if map_name == "tranzit" else 2) + report["lamp_steps"]
        check(final["game_state"] == "Playing" and report["pauses"] == expected_pauses,
              "Unexpected pause or extra simulation step during the film comparison")
        verify(report)
        report["passed"] = True
        return report
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        save()
