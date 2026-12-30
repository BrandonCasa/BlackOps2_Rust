"""Buried contact shadows measured on paired frozen color and reversed-Z captures."""

import array
import json
import math
from pathlib import Path
import statistics
import sys
import time

from PIL import Image

from client import ValidationFailure
from routes import capture


# These 16:9 reference paths only seed the depth search. Never find the
# receiving surface from shadow intensity, which is the quantity under test.
LEFT = [(252, 782), (293, 805), (328, 830), (352, 858), (378, 888), (394, 918), (397, 938)]
RIGHT = [(1672, 806), (1645, 830), (1624, 855), (1608, 885), (1590, 930),
         (1573, 955), (1564, 980), (1560, 1009)]
GRIP = [(1070, 720), (1075, 758), (1067, 777), (1077, 796), (1088, 842), (1101, 875),
        (1080, 894), (1046, 913), (1045, 943), (1088, 964), (1136, 973), (1156, 1016),
        (1187, 1035), (1200, 1075)]
PALM = [(1048, 873), (1060, 903), (1078, 935), (1105, 979), (1133, 1029), (1160, 1074)]
WEAPONS = {"knife": "weapon.knife_ballistic_zm", "an94": "weapon.an94_zm", "m1911": "weapon.m1911_zm"}
STEPS = (("off", False), ("on", True), ("repeat", False), ("restored", True))


def _check(valid, reason):
    if not valid:
        raise ValidationFailure(reason)


def _summary(values):
    _check(values, "No valid geometry samples in the contact mask")
    data = sorted(values)
    return dict(n=len(data), mean=round(statistics.fmean(data), 3),
                **{name: round(data[int(p * (len(data) - 1))], 3)
                   for name, p in (("p50", .5), ("p90", .9), ("p95", .95), ("p99", .99), ("p999", .999))})


def _band(values):
    """Positive attenuation is darker with shadows. Measure repeat noise on both pairs."""
    delta = [(a + c - b - d) * .5 for a, b, c, d in values]
    result = _summary(delta)
    result.update(darkened_percent=round(100 * sum(d > 3 for d in delta) / len(delta), 3),
                  off_noise=round(statistics.fmean(abs(a - c) for a, _, c, _ in values), 3),
                  on_noise=round(statistics.fmean(abs(b - d) for _, b, _, d in values), 3))
    return result


class _Frames:
    def __init__(self, directory, prefix):
        images = []
        reference = None
        for label, _ in STEPS:
            path = Path(directory) / f"{prefix}-{label}.png"
            with Image.open(path) as image:
                if images:
                    _check(image.size == images[0].size, "Viewport changed during contact comparison")
                images.append(image.convert("L"))
            raw = path.with_suffix(".depth.f32").read_bytes()
            _check(len(raw) == image.width * image.height * 4,
                   f"Missing or mismatched display-resolution R32Float depth for {path.name}")
            if reference is None:
                reference = raw
            _check(reference == raw, f"Depth changed in frozen pose at {path.name}")
        self.width, self.height = images[0].size
        self.planes = [im.load() for im in images]
        self.z = array.array("f", reference)
        if sys.byteorder != "little":
            self.z.byteswap()
        self.scale = self.height / 1080

    def px(self, reference):
        return max(1, round(reference * self.scale))

    def depth(self, x, y):
        if not (0 <= x < self.width and 0 <= y < self.height):
            return 0.
        # The native hand projection reserves the top 1/64 of reversed Z.
        # Undo its 0.1 source-inch near plane and convert to millimeters.
        v = self.z[y * self.width + x]
        return .0396875 / (v - 63 / 64) if 63 / 64 < v <= 1 else 0.

    def samples(self, x, y):
        return tuple(plane[x, y] for plane in self.planes)

    def path(self, guide):
        points = [(round(self.width / 2 + (x - 960) * self.scale), round(y * self.scale))
                  for x, y in guide]
        for (x1, y1), (x2, y2) in zip(points, points[1:]):
            for y in range(y1, y2):
                yield round(x1 + (x2 - x1) * (y - y1) / (y2 - y1)), y


def _surface(frames, x, y, direction):
    """Find a foreground hand boundary in depth, excluding background silhouettes."""
    radius = frames.px(26 if direction else 23)
    side = direction or 1
    step = frames.px(2) if direction else 1
    candidates = []
    for shift in range(-radius, radius + 1):
        point = x + side * shift
        a = frames.depth(point - side * step, y)
        b = frames.depth(point + side * step, y) if direction else frames.depth(point, y)
        if not 90 < min(a, b) <= max(a, b) < 680:
            continue
        jump = b - a
        if direction:
            if 3 <= jump <= 30:
                candidates.append((jump, shift, jump))
        elif 2.5 <= abs(jump) <= 30:
            # Prefer nearby edges. The gap to the far side of an overhanging
            # magazine can exceed 100 mm and is not a palm contact.
            candidates.append((min(abs(jump), 25) / (1 + abs(shift) / frames.px(5)), shift, jump))
    if candidates:
        _, shift, jump = max(candidates)
        return x + side * shift, jump
    return None


def _lines(frames, guide, direction=0):
    rows = list(frames.path(guide))
    hits, shifts = [], []
    for x, y in rows:
        edge = _surface(frames, x, y, direction)
        if edge:
            hit, jump = edge
            shifts.append(abs(hit - x))
            hits.append((hit, y, jump))
    _check(len(hits) >= max(3, .5 * len(rows)),
           f"Could not register the Buried hand geometry ({len(hits)}/{len(rows)} depth edges)")
    return hits, dict(lines=len(hits), searched=len(rows), shift_pixels=_summary(shifts),
                      gap_mm=_summary([abs(jump) for _, _, jump in hits]),
                      anchors=[[x, y] for x, y, _ in hits[::max(1, len(hits) // 12)]])


def _continuous(depth, start, stop, step_mm):
    return all(90 < depth[i] < 680 and abs(depth[i] - depth[i - 1]) <= step_mm
               for i in range(start + 1, stop + 1))


def _wrist(frames, guide, direction):
    hits, registration = _lines(frames, guide, direction)
    px = frames.px
    bands = {"near": (6, 22), "middle": (32, 55), "far": (81, 109)}
    samples = {name: [] for name in bands}
    adjacent, five, relative, maxima, cutoff = [], [], [], [], []
    peak = (0, 0, 0)
    for x, y, _ in hits:
        depth = [frames.depth(x + direction * i, y) for i in range(px(120))]
        # Retain only the smooth skin connected to the cuff. A second depth
        # edge or a world-space pixel ends the scanline.
        end = px(5)
        while end + 1 < len(depth) and _continuous(depth, end, end + 1, .55 / frames.scale):
            end += 1
        if end < px(55):
            continue
        values = [frames.samples(x + direction * i, y) for i in range(end + 1)]
        delta = [(a + c - b - d) * .5 for a, b, c, d in values]
        fraction = [100 * v / max(30, (a + c) * .5) for (a, _, c, _), v in zip(values, delta)]
        for name, (lo, hi) in bands.items():
            samples[name].extend(values[px(lo):px(hi)])
        jumps = []
        for i in range(px(8), min(px(109), end - px(5) + 1)):
            jump = abs(delta[i + 1] - delta[i])
            jumps.append(jump)
            relative.append(abs(fraction[i + 1] - fraction[i]))
            five.append(abs(delta[i + px(5)] - delta[i]))
            if i >= px(40):
                cutoff.append(jump)
            peak = max(peak, (jump, x + direction * i, y))
        if jumps:
            adjacent.extend(jumps)
            maxima.append(max(jumps))
    _check(len(maxima) >= len(hits) * .6, "Too few uninterrupted skin scanlines")
    return dict(geometry=registration, skin_bands={key: _band(v) for key, v in samples.items()},
                adjacent=_summary(adjacent), adjacent_percentage_points=_summary(relative),
                five_reference_pixels=_summary(five), line_maxima=_summary(maxima),
                outer_adjacent=_summary(cutoff), worst=dict(jump=peak[0], xy=list(peak[1:])))


def _contact(frames, guide):
    hits, registration = _lines(frames, guide)
    bands = {"outer": (-50, -27), "glove": (-20, -6), "seam": (-6, 7),
             "opposite": (8, 24), "receiver": (1, 11)}
    samples = {key: [] for key in bands}
    connected = []
    for x, y, jump in hits:
        for name, (lo, hi) in bands.items():
            sign = -1 if name == "receiver" and jump < 0 else 1
            for offset in range(round(lo * frames.scale), round(hi * frames.scale)):
                point = x + sign * offset
                if 90 < frames.depth(point, y) < 680:
                    samples[name].append(frames.samples(point, y))
        # The AN-94 has other depth steps within ten pixels of the grip.
        # Start at the deeper of the two edge pixels and stop at the next
        # boundary, independently of how dark that receiver happens to be.
        start, direction = (x, 1) if jump > 0 else (x - 1, -1)
        previous = frames.depth(start, y)
        for offset in range(frames.px(10)):
            point = start + direction * offset
            depth = frames.depth(point, y)
            if not 90 < depth < 680 or abs(depth - previous) >= 2.5:
                break
            connected.append(frames.samples(point, y))
            previous = depth
    samples["connected_receiver"] = connected
    return dict(geometry=registration, bands={key: _band(v) for key, v in samples.items()})


def analyze(directory, weapon, prefix="hand"):
    """Analyze a complete frozen quartet, accepting the names from the standalone captures."""
    weapon = WEAPONS.get(weapon, weapon)
    try:
        frames = _Frames(directory, prefix)
    except OSError as exc:
        raise ValidationFailure(f"Cannot read the contact quartet for {weapon}: {exc}") from exc
    result = dict(weapon=weapon, size=[frames.width, frames.height], identical_depth=True)
    if weapon == WEAPONS["knife"]:
        result.update(left=_wrist(frames, LEFT, -1), right=_wrist(frames, RIGHT, 1))
        evidence = [result[side]["skin_bands"]["near"] for side in ("left", "right")]
    else:
        _check(weapon in WEAPONS.values(), f"Unsupported contact pose {weapon}")
        key = "grip" if weapon == WEAPONS["an94"] else "palm"
        result[key] = _contact(frames, GRIP if key == "grip" else PALM)
        evidence = [result[key]["bands"]["connected_receiver"]]
    for band in evidence:
        _check(band["mean"] > max(1., 3 * max(band["off_noise"], band["on_noise"])),
               f"No repeatable contact attenuation for {weapon}: {band}")
    return result


def _frozen(before, now):
    _check(now["game_state"] == "Paused" and now["session"] == before["session"]
           and now["control"]["tick"] == before["control"]["tick"],
           "Session or simulation tick changed during the contact comparison")
    _check(all(now["player"][key] == before["player"][key]
               for key in ("entity", "eye", "weapon", "yaw", "pitch")),
           "Camera or held weapon changed during the contact comparison")


def _toggle(client, enabled):
    client.send(dict(op="render_feature", feature="contact_shadows", enabled=enabled))


def _record(client, key, row, dlss):
    weapon = WEAPONS[key]
    client.send(dict(op="loadout", active=weapon))
    client.input(335)
    yaw, pitch = 3.8187804033635935, -.035
    x, y, z = client.state()["player"]["eye"]
    aim = [x - 10 * math.sin(yaw), y + 10 * math.tan(pitch), z - 10 * math.cos(yaw)]
    client.input(160, aim=aim, label=f"Hold the {key} contact pose facing the mine stairs")
    state = client.state()
    _check(state["player"]["weapon"] == weapon and state["session"] == client.session,
           f"Unexpected weapon or session while preparing {key}")
    initial = state["renderer"]["contact_shadows"]["enabled"]
    last = initial
    client.send(dict(op="pause"))
    try:
        before = client.wait(lambda s: s["game_state"] == "Paused", realtime=True)
        row.update(tick=before["control"]["tick"], camera=before["player"],
                   renderer=before["renderer"]["mode"], samples=[])
        prior = before["renderer"]["contact_shadows"]["completed_frames"]
        for label, enabled in STEPS:
            last = enabled
            _toggle(client, enabled)
            # Render frames keep advancing while the simulation is frozen.
            # Leave time for previous temporal history to settle, then check
            # the renderer actually executed the requested pass.
            time.sleep(.7 if dlss == "off" else 1.75)
            now = client.state()
            _frozen(before, now)
            counts = now["renderer"]["contact_shadows"]
            _check(counts["enabled"] == enabled, f"Contact shadow setting did not apply at {label}")
            if enabled:
                _check(counts["completed_frames"] > prior, "Contact shadow pass stopped advancing")
            prior = counts["completed_frames"]
            frame = capture(client, f"{key}-{label}")
            path = Path(frame["path"]).with_suffix(".depth.f32")
            # Color and depth use independent GPU readbacks.
            end = client.wait(lambda _: path.is_file(), seconds=12, realtime=True)
            _frozen(before, end)
            row["samples"].append(dict(name=label, counts=counts, depth=path.name, **frame))
    finally:
        try:
            if last != initial:
                _toggle(client, initial)
        finally:
            client.send(dict(op="resume"))
            client.wait(lambda s: s["game_state"] == "Playing", realtime=True)


def validate_contacts(client, dlss, reconstruction):
    """Measure three Buried viewmodel contacts, restoring the renderer and closing the range."""
    _check(client.state()["map"] == "buried", "The contact pose is calibrated for Buried")
    path = client.report / "contacts.json"
    report = dict(session=client.session, dlss=dlss, reconstruction=reconstruction,
                  assists=["isolated range", "scripted loadout and aim", "paused render toggles"],
                  units="8-bit luma loss averaged across two off/on pairs, depth in mm",
                  poses={}, closed=False)
    client.send(dict(op="range", targets=[]))
    try:
        client.send(dict(op="assist", god=True, points=500, ammo=False, doors=True))
        for key, weapon in WEAPONS.items():
            row = report["poses"][key] = dict(weapon=weapon)
            _record(client, key, row, dlss)
            try:
                row["measurement"] = analyze(client.report, weapon, key)
            except ValidationFailure as exc:
                row["error"] = str(exc)
            path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    finally:
        try:
            result = client.send(dict(op="range", targets=[], close=True), label="Close contact range")
            report["closed"] = result["after"].get("closed") is True
        finally:
            path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    failures = {k: row["error"] for k, row in report["poses"].items() if "error" in row}
    _check(report["closed"] and not failures, f"Contact comparison incomplete. See {path}. {failures}")
    return dict(report=path.name, closed=report["closed"],
                measurements={k: row["measurement"] for k, row in report["poses"].items()})
