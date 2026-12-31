"""Measure angular response to raw input counts, without aiming at a target."""
import json
import math

from client import ValidationFailure


FOV = "vertical_fov_degrees"
HIP = 55.


def _case(gun, attachment=None):
    mechanics = gun["mechanics"]
    optic = gun["attachments"][attachment] if attachment else {}
    return dict(weapon=gun["id"], attachment=attachment,
                seconds=mechanics["ads_seconds"],
                fractions=optic.get("ads_zoom_fraction") or mechanics["ads_zoom_fraction"],
                targets=optic.get("ads_fov") or [mechanics["ads_fov"]], samples=[])


def _plan(case):
    # Interrupt at the nearest tick to half aim, then reverse again and
    # complete the transition. Alternate signs to stay clear of pitch limits.
    enter, leave = (60 * seconds for seconds in case["seconds"])
    half = round(enter / 2)
    remaining = math.ceil(enter - half + enter / leave - 1e-6)
    phases = ["hip"] + ["enter"] * half + ["interrupt"] + ["resume"] * remaining + ["aimed"] * 2
    if case["attachment"] == "vzoom":
        phases += ["zoom_out", "wide", "zoom_in"]
    phases += ["release"] * math.ceil(leave) + ["returned"] * 2
    for i, phase in enumerate(phases):
        held = [] if phase in ("hip", "interrupt", "release", "returned") else ["aim"]
        if phase in ("zoom_out", "zoom_in"):
            held.append("staff_secondary")
        sign = -1 if i % 2 else 1
        yield phase, dict(op="input", ticks=1, held=held, look=[17 * sign, -11 * sign])


def _lens(ads, windows, target):
    # Check focal length independently from live mouse displacement.
    weight = min(1., max(0., sum(windows) / 2))
    t = weight * ads + (1. - weight) * ads ** 2
    zoom = t ** 2 * (3. - 2. * t)
    hip, aimed = (math.tan(math.radians(v) / 2) for v in (HIP, target))
    return math.degrees(2 * math.atan(hip ** (1 - zoom) * aimed ** zoom))


def _sample(case, phase, command, before, after):
    # FixedPreUpdate applies the raw counts to the *previous* sight state.
    # Combat then advances ADS and the renderer sets the next frame's lens.
    tick = after["control"]["tick"]
    previous, current = before["firing"], after["firing"]
    fov = before["camera"][FOV]
    yaw = math.remainder(after["player"]["yaw"] - before["player"]["yaw"], math.tau)
    pitch = after["player"]["pitch"] - before["player"]["pitch"]
    dx, dy = command["look"]
    row = dict(tick=tick, phase=phase, counts=[dx, dy], ads=previous["ads"], fov=fov,
               target=previous["ads_fov"], next_ads=current["ads"], next_fov=after["camera"][FOV],
               yaw_rad_per_count=-yaw / dx, pitch_rad_per_count=-pitch / dy)
    case["samples"].append(row)
    where = f"{case['weapon']} {phase} at tick {tick}"
    if (tick != before["control"]["tick"] + 1 or previous["weapon"] != current["weapon"]
            or current["weapon"] != case["weapon"] or current["shots"] != previous["shots"]):
        raise ValidationFailure(f"Discontinuous raw look input for {where}")
    leaving = "aim" not in command["held"]
    delta = 1 / (60 * case["seconds"][leaving])
    ads = max(0., row["ads"] - delta) if leaving else min(1., row["ads"] + delta)
    target = case["targets"][int(phase in ("zoom_out", "wide"))]
    if abs(row["next_ads"] - ads) > 1e-5 or abs(current["ads_fov"] - target) > .001:
        raise ValidationFailure(f"Wrong ADS progression or selected zoom for {where}")
    lens = _lens(ads, case["fractions"], target)
    if not math.isclose(row["next_fov"], lens, abs_tol=.002):
        raise ValidationFailure(f"Camera FOV {row['next_fov']} vs {lens} degrees for {where}")
    if not (row["yaw_rad_per_count"] > 0 and
            math.isclose(row["yaw_rad_per_count"], row["pitch_rad_per_count"], abs_tol=1e-7)):
        raise ValidationFailure(f"Unexpected mouse axis response for {where}")
    hip = case["samples"][0]["pitch_rad_per_count"]
    row["angular_ratio"] = row["pitch_rad_per_count"] / hip
    # The isolated profile uses the default 1x ADS multiplier. Screen motion
    # at the center should therefore stay constant through every zoom change.
    zoom_ratio = math.tan(math.radians(fov) / 2) / math.tan(math.radians(HIP) / 2)
    row["screen_ratio"] = row["angular_ratio"] / zoom_ratio
    if not math.isclose(row["screen_ratio"], 1., abs_tol=.0006):
        raise ValidationFailure(f"Mouse response {row['angular_ratio']} vs {zoom_ratio} for {where}")


def _measure(client, case):
    weapon = case["weapon"]
    plan = list(_plan(case))
    client.wait(lambda s: s["game_state"] == "Playing" and s["player"]["weapon"] == weapon
                and s["firing"]["ready"] and s["firing"]["ads"] == 0, seconds=10)
    client.send(dict(op="pause"), label=f"Measure raw mouse response with {weapon}")
    try:
        def paused(s):
            return s["game_state"] == "Paused" and s["control"]["paused"]

        state = client.wait(paused, seconds=20, realtime=True)
        if not math.isclose(state["camera"][FOV], HIP, abs_tol=.002):
            raise ValidationFailure(f"Unexpected starting camera FOV for {weapon}")
        first = client.next_id
        client.send([command for _, command in plan], wait=False, label=f"Raw mouse counts with {weapon}")
        for phase, command in plan:
            tick = state["control"]["tick"]
            client.send(dict(op="step"), wait=False)
            after = client.wait(lambda s: paused(s) and s["control"]["tick"] > tick,
                                seconds=20, realtime=True)
            _sample(case, phase, command, state, after)
            state = after
        for receipt, row in zip(client.receipts(first, len(plan)), case["samples"], strict=True):
            if receipt["phase"] != "executed" or receipt["after"]["tick"] != row["tick"]:
                raise ValidationFailure(f"Unmatched mouse input for {weapon} at tick {row['tick']}")
    finally:
        client.send(dict(op="resume"))


def validate(client, root, starter, report):
    if FOV not in (client.state().get("camera") or {}):
        reason = f"Build does not expose camera.{FOV}"
        report["look"] = dict(status="unavailable", reason=reason)
        print(f"Raw mouse check unavailable. {reason}", flush=True)
        return
    guns = {g["id"]: g for g in json.loads((root / "weapons.json").read_bytes())["weapons"]}
    cases = [_case(guns[starter]), _case(guns["weapon.galil_zm"]),
             _case(guns["weapon.dsr50_upgraded_zm"], "vzoom")]
    report["look"] = dict(status="incomplete", cases=cases)
    report["assisted"].append("Validator loadouts and paused single steps for the mouse sequence")
    for case in cases:
        if case["weapon"] != starter:
            client.send(dict(op="loadout", active=case["weapon"], attachment=case["attachment"]))
        _measure(client, case)
    client.send(dict(op="loadout", active=starter))
    report["look"]["status"] = "passed"
