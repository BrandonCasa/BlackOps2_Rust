"""Live Station 09 range. Loadouts and frozen round-one targets are assisted."""
import json
import math
import os

from client import ValidationFailure
from muzzle import _paused, _step
from range_tests import _events, _outcome, _prepare, _require, _stage
from routes import capture
from weapons import _audio, _ticks


ANCHOR = [0., 0.04, 14.]
FRONT = [0., 0.04, 8.]
SIDE = [1.15, 0.04, 8.]
# The workshop guns are assembled at runtime, outside the exported catalog.
# Pin the intended magazine sizes and intervals independently of telemetry.
GUNS = (
    ("riptide", 36, 54, 0.065),
    ("cutlass", 7, 10, 0.19),
    ("morse", 28, 40, 0.063),
    ("harpoon", 5, 9, 0.22),
    ("corona", 6, 12, 0.44),
    ("relay", 9, 18, 0.37),
    ("siren", 2, 4, 1.0),
    ("undertow", 3, 6, 1.2),
)


def _shoot(client, row, before, target, interval):
    """Measure fire boundaries from fixed-tick receipts, not wall-clock polls."""
    initial = before["firing"]
    family = row["family"]
    _require(initial["automatic"] == (family == "riptide"), "Wrong automatic fire mode")
    _require(initial["magazine"] == row["capacity"], "Wrong starting magazine")
    cycle = initial["rechamber_seconds"]
    _require(math.isclose(initial["interval"], interval + cycle, abs_tol=1e-5),
             f"Unexpected fire interval {initial['interval']}")
    _require(initial["ads_enabled"], "Missing aiming support")
    steps = []

    def hold(ticks, spent, trigger=True):
        steps.append((dict(op="input", ticks=ticks, aim_entity=target["entity"],
                           held=["aim", "fire"] if trigger else ["aim"]), spent))

    hold(max(24, _ticks(initial["aim_seconds"]) + 4), 0, False)
    hold(1, 1)
    count = {"riptide": 3, "morse": 4}.get(family, 1)
    for i in range(1, count):
        # The engine carries fractional cooldown across consecutive rounds.
        delta = _ticks(i * interval) - (_ticks((i - 1) * interval) if i > 1 else 0)
        hold(delta - 1, i)
        hold(1, i + 1)
    if family != "riptide":
        # Holding beyond the full bolt cycle or burst delay cannot fire again.
        hold(_ticks(initial["interval"]) + 15, count)
    hold(4, count, False)
    first = client.next_id
    result = client.send([command for command, _ in steps], label=f"{row['weapon']} range")
    receipts = [*client.receipts(first, len(steps) - 1), result]
    samples = row["attempts"][-1]["cadence"] = []
    for (step, spent), receipt in zip(steps, receipts, strict=True):
        _require(receipt["phase"] == "executed", "Missing input receipt")
        tick = receipt["after"]["tick"]
        fire = receipt["after"]["firing"]
        if samples:
            _require(tick - samples[-1]["tick"] == step["ticks"], "Non-contiguous input ticks")
        sample = dict(tick=tick, shots=fire["shots"] - initial["shots"],
                      magazine=fire["magazine"], held=step["held"], expected=spent)
        samples.append(sample)
        _require(fire["weapon"] == row["weapon"] and sample["shots"] == spent
                 and fire["magazine"] == initial["magazine"] - spent
                 and fire["reserve"] == initial["reserve"], f"Cadence or ammo mismatch {sample}")
    return samples[1]["tick"], samples[-1]["tick"]


def _hits(client, row, interval):
    points = [FRONT, SIDE] if row["family"] == "corona" else [FRONT]
    for attempt in range(3):
        before, targets = _prepare(client, row, {"anchor": ANCHOR}, points)
        trial = dict(targets=targets)
        row["attempts"].append(trial)
        first, last = _shoot(client, row, before, targets[0], interval)
        after = client.state()
        events = trial["events"] = _events(before, after, targets)
        _require(all(first <= event["tick"] <= last for event in events),
                 "Damage outside the shooting window")
        impacts = [_outcome(t, events, after, row["weapon"], before["player"]["entity"])
                   for t in targets]
        if not impacts[0] and attempt < 2:
            trial["miss"] = True
            continue
        _require(any(h["category"] == "bullet" and h["delivery"] == "weapon"
                     and h["region"] != "none" for h in impacts[0]), "No direct bullet hit")
        _require(impacts[0][-1]["lethal"], "Expected a round-one kill")
        if len(targets) == 2:
            _require(len(impacts[1]) == 1, "Expected one collateral heat impact")
            splash = impacts[1][0]
            _require(splash["delivery"] == "projectile" and splash["category"] == "fire"
                     and splash["region"] == "none" and splash["tick"] == first,
                     "Collateral damage was not the Corona heat pulse")
            radius, inner = (3.2, 1400) if row["upgraded"] else (2.4, 700)
            distance = math.dist(splash["point"], targets[1]["position"])
            expected = round(inner * (1 - 0.8 * distance / radius))
            _require(0 < distance < radius and abs(expected - splash["amount"]) <= 1,
                     f"Heat damage {splash['amount']} differs from {expected} at {distance:.3f} m")
            trial["splash"] = dict(distance=distance, radius=radius, expected=expected)
        _audio(client, row, before["firing"].get("shot_aliases"))
        return


def _assembly(state, weapon):
    """Inspect the actual equipped scene and joints, separately from the shot receipt."""
    held = [m for m in state.get("weapon_assemblies", [])
            if m["weapon"] == weapon and m["held"] and m["visible"]]
    _require(len(held) == 1, f"Expected one visible assembly for {weapon}, found {len(held)}")
    model = held[0]
    source = (model.get("source") or "").replace("\\", "/")
    _require(source.startswith("embedded://") and source.endswith("/models/socket.gltf#Scene0")
             and model["native_surfaces"] == model["visible_native_surfaces"] == 0,
             f"Expected the original socket hierarchy without native gun surfaces: {source}")
    groups = {g["part"]: g for g in model["groups"] if g["visible"]}
    _require({"ActionRoot", "Body", "Trigger"} <= groups.keys() and len(groups) >= 4,
             f"Missing independent actions for {weapon}: {list(groups)}")
    family = weapon.removeprefix("weapon.").removesuffix("_zm").removesuffix("_upgraded")
    glb = (model.get("glb") or "").replace("\\", "/")
    _require(glb.startswith("embedded://")
             and glb.endswith(f"/weapons/dead_air/models/{family}.glb"),
             f"Missing original {family} render asset: {glb!r}")
    _require(model.get("draws", 0) >= len(groups) - 1
             and model.get("visible_draws") == model["draws"],
             f"Expected all {weapon} draw surfaces to be visible")
    for part in groups.values():
        _require(all(math.isfinite(v) for v in part["translation"] + part["rotation"]),
                 f"Invalid mechanism transform {part}")
    hands = model.get("hands") or {}
    for name in ("right_wrist", "left_wrist", "trigger_finger", "support_finger"):
        pose = hands.get(name)
        _require(pose and all(math.isfinite(x) for x in pose["position"] + pose["rotation"]),
                 f"Missing {name} pose for {weapon}")
    return model


def _turn(a, b):
    # Unit quaternions differing by a sign represent the same orientation.
    dot = abs(sum(x * y for x, y in zip(a["rotation"], b["rotation"], strict=True)))
    return math.degrees(2 * math.acos(min(1., dot)))


def _parts(assembly):
    return {g["part"]: g for g in assembly["groups"]}


def _check_sights(model):
    marks = model.get("sights_in_camera")
    _require(marks and len(marks) == 2, "No front and rear sight telemetry")
    _require(marks[1][2] < marks[0][2] < -.1, f"Invalid sight depth {marks}")
    error_mm = [1000 * math.hypot(x, y) for x, y, _ in marks]
    _require(all(d < 2 for d in error_mm), f"Off-axis sights at full aim {marks}")
    return dict(marks=marks, error_mm=error_mm)


def _aimed_sights(state, weapon, frame):
    if weapon != "weapon.harpoon_upgraded_zm":
        return _check_sights(_assembly(state, weapon))
    # Leviathan's full-screen optic hides the viewmodel at full ADS.
    # Check the actual render and require the same rig to stay equipped.
    from PIL import Image
    held = [m for m in state["weapon_assemblies"] if m["held"] and m["weapon"] == weapon]
    _require(len(held) == 1 and not held[0]["visible"] and held[0]["visible_draws"] == 0,
             "Leviathan must hide the equipped mesh behind the scope")
    with Image.open(frame["path"]) as image:
        w, h = image.size
        gray = image.convert("L")
        for lo, hi in ((0.04, 0.16), (0.84, 0.96)):
            side = gray.crop((int(w*lo), h*2//5, int(w*hi), h*3//5))
            _require(side.getextrema()[1] < 12, "Missing opaque scope surround")
        center = gray.crop((w*2//5, h*2//5, w*3//5, h*3//5))
        _require(center.getextrema()[1] > 35, "Black scope aperture")
    return dict(scope=True, rig=held[0]["rig"])


def _check_recoil(row, idle, shot):
    _require(idle["rig"] == shot["rig"], "Replaced the rig during firing")
    before, after = _parts(idle), _parts(shot)
    motion = row["motion"] = {
        "recoil_mm": math.dist(before["ActionRoot"]["translation"], after["ActionRoot"]["translation"]),
        "trigger_deg": _turn(before["Trigger"], after["Trigger"]),
        "index_deg": _turn(idle["hands"]["trigger_finger"], shot["hands"]["trigger_finger"]),
        "right_mm": 1000 * math.dist(idle["hands"]["right_wrist"]["position"],
                                     shot["hands"]["right_wrist"]["position"]),
    }
    _require(motion["recoil_mm"] > 2 and motion["trigger_deg"] > 4,
             f"No independent trigger and recoil motion: {motion}")
    _require(motion["index_deg"] > 1 and motion["right_mm"] > 1,
             f"Trigger finger or firing hand stayed still: {motion}")


def _reload(client, row, state, aim, stem):
    """Require both visible manipulation and an actual ammo transfer."""
    weapon = row["weapon"]
    initial = state["firing"]
    resting = _assembly(state, weapon)
    before = _parts(resting)
    missing = row["capacity"] - initial["magazine"]
    _require(missing > 0, "Expected room to load after the range shot")
    feeds = {"Magazine", "Cell", "Cylinder"} & before.keys()
    _require(feeds, f"No independent ammunition feed on {weapon}")
    record = row["reload"] = dict(missing=missing, feed_mm=0., support_mm=0.)
    client.input(3, ["reload"], aim=aim, label=f"Operate the {row['family']} feed")

    def loaded(sample):
        current = _assembly(sample, weapon)
        _require(current["rig"] == resting["rig"], "Replaced the rig while reloading")
        parts = _parts(current)
        travel = max(math.dist(before[g]["translation"], parts[g]["translation"]) for g in feeds)
        reach = math.dist(resting["hands"]["left_wrist"]["position"],
                          current["hands"]["left_wrist"]["position"]) * 1000
        if travel > record["feed_mm"]:
            record.update(feed_mm=travel, pose=current, tick=sample["control"]["tick"])
        record["support_mm"] = max(record["support_mm"], reach)
        if travel > 15 and "frame" not in record:
            record["frame"] = capture(client, f"reload-{stem}")
        return sample["firing"]["ready"] and sample["firing"]["magazine"] == row["capacity"]

    restored = client.wait(loaded, seconds=12)
    record["reserve"] = restored["firing"]["reserve"]
    _require(record["reserve"] == initial["reserve"] - missing, "Reload reserve mismatch")
    _require(record["feed_mm"] > 5 and record["support_mm"] > 5,
             f"Feed or support hand did not move on reload of {weapon}")


def _visuals(client, row):
    """Use a separate hip-fire trigger to inspect the unobstructed weapon rig."""
    _stage(client, [])
    aim = [0., 1.4, 2.5]
    client.input(42, aim=aim, label="Release ADS and settle the weapon")
    settled = client.wait(lambda s: s["firing"]["ready"] and s["firing"]["ads"] == 0, seconds=5)
    stem = row["weapon"].removeprefix("weapon.").removesuffix("_zm")
    _reload(client, row, settled, aim, stem)
    # Inspect the unobscured action as well as the fully settled sight picture.
    hold = client.send(dict(op="input", ticks=_ticks(settled["firing"]["aim_seconds"]) + 30,
                            held=["aim"], aim=aim), wait=False, label="Hold the sights for inspection")
    lock = client.wait(lambda s: s["firing"]["ads"] > .999, seconds=5)
    sighted = client.wait(lambda s: s["control"]["tick"] > lock["control"]["tick"] + 2
                          and s["firing"]["ads"] > .999, seconds=5)
    row["aimed"] = capture(client, f"ads-{stem}")
    row["sights"] = _aimed_sights(sighted, row["weapon"], row["aimed"])
    client.wait(lambda _: client.receipt(hold["request"]["id"])["phase"] == "executed", seconds=5)
    client.input(42, aim=aim, label="Return the support hand to the foregrip")
    client.send(dict(op="pause"), label="Inspect equipped workshop weapon")
    try:
        before = _paused(client)
        _require("muzzle" in before, "Frame inspection was not enabled")
        idle = row["rest"] = _assembly(before, row["weapon"])
        if row["sights"].get("scope"):
            _require(row["sights"]["rig"] == idle["rig"], "Scope replaced the weapon rig")
        row["equipped"] = capture(client, f"weapon-{stem}")
        tick = before["control"]["tick"]
        # Tracer countdown is shared across weapons. Observe up to one full
        # cadence (two SMG rounds or three rifle rounds), keeping the trigger down.
        state = before
        for _ in range({"riptide": 6, "morse": 10}.get(row["family"], 1)):
            previous = state["firing"]["shots"]
            state = _step(client, tick, aim, True)
            tick += 1
            if state["firing"]["shots"] == previous:
                continue
            muzzle = state["muzzle"]
            row["muzzle"] = muzzle
            if any(math.dist(t["origin"], f["origin"]) < 0.001
                   for t in muzzle["tracers"] for f in muzzle["flashes"]):
                break
        row["fired"] = capture(client, f"fire-{stem}")
        _require(state["firing"]["weapon"] == row["weapon"]
                 and state["firing"]["shots"] > before["firing"]["shots"],
                 "Weapon did not fire during frame inspection")
        muzzle = row["muzzle"]
        _require(muzzle["enabled"] and muzzle["flashes"], "Missing animated muzzle flash")
        matched = [f for f in muzzle["flashes"] if f["socket"] == "tag_flash"
                   and math.dist(f["live"], f["socket_offset"]) < 0.001
                   and math.dist(f["tag"], f["socket_offset"]) > 0.001
                   and any(math.dist(f["origin"], t["origin"]) < 0.001 for t in muzzle["tracers"])]
        _require(matched, "Missing tracer from the animated extended muzzle")
        shot = _assembly(state, row["weapon"])
        row["assembly"] = [shot]
        _require(any(math.dist(shot["position"], f["tag"]) < 0.001 for f in matched),
                 "Custom weapon assembly missing from the live flash socket")
        _check_recoil(row, idle, shot)
    finally:
        client.send(dict(op="resume"), label="Resume range")
        client.wait(lambda s: s["game_state"] == "Playing", seconds=10, realtime=True)
        # Finish any remaining Morse burst before swapping receivers.
        client.input(20, aim=aim, label="Release trigger")


def _review_cases(only):
    if only is None:
        return GUNS
    # Run selected families in priority order without restarting the client.
    catalog = {row[0]: row for row in GUNS}
    names = [name.strip() for name in only.split(",")]
    for name in names:
        _require(name in catalog, f"Unknown range weapon {name!r}")
    _require(len(names) == len(set(names)), f"Duplicate range weapon in {only!r}")
    return tuple(catalog[name] for name in names)


def validate(client):
    state = client.state()
    _require(state["map"] == "deadair" and state["speed"] == 1, "Use Dead Air at 1x")
    path = client.report / "dead-air-range.json"
    only = os.environ.get("DEAD_AIR_REVIEW_WEAPON")
    families = _review_cases(only)
    report = dict(session=client.session, anchor=ANCHOR, cases=[], closed=False, review_only=only,
                  assisted=["loadout", "frozen round and enemies", "target spawning",
                            "god mode", "single-step muzzle inspection"])

    def save():
        path.write_text(json.dumps(report, indent=2), encoding="utf8")

    client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
    try:
        _stage(client, [])
        for family, standard, packed, interval in families:
            for upgraded, capacity in enumerate((standard, packed)):
                if report["cases"] and report["cases"][-1]["family"] in ("siren", "undertow"):
                    # The frame-step shot leaves a live beacon or vortex.
                    # Let its full 2.5 s fuse expire before spawning fresh targets.
                    _stage(client, [])
                    client.input(165, label="Clear residual beacon and vortex damage")
                weapon = f"weapon.{family}{'_upgraded' if upgraded else ''}_zm"
                row = dict(family=family, weapon=weapon, primary=weapon, upgraded=bool(upgraded),
                           capacity=capacity, attempts=[], status="running")
                report["cases"].append(row)
                save()
                try:
                    _hits(client, row, interval)
                    _visuals(client, row)
                    row["status"] = "passed"
                except ValidationFailure as error:
                    row.update(status="failed", error=str(error))
                    control = client.state()["control"]
                    if control["aborted"] or control["failure"] or control["paused"]:
                        raise
                finally:
                    save()
                    print(weapon, row["status"], row.get("error", ""), flush=True)
    finally:
        try:
            result = client.send(dict(op="range", targets=[], close=True), label="Close Dead Air range")
            report["closed"] = result["after"].get("closed") is True
        finally:
            save()
    passed = sum(row["status"] == "passed" for row in report["cases"])
    total = len(families) * 2
    _require(passed == total and report["closed"], f"Dead Air range {passed}/{total}. See {path}")
    return dict(passed=passed, total=total, review_only=only, closed=True, report=path.name,
                assisted=report["assisted"])
