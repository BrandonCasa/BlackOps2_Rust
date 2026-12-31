"""Supported intermediate range, recorded one real game tick at a time."""
import math

from client import ValidationFailure
from range_tests import _probes, _require
from routes import capture
from weapons import Blocked


def supported_lane(client, player):
    """Require real floor contact, a clear body and an unobstructed torso corridor."""
    x, y, z = player["feet"]
    probes = []
    for radius in (6.5, 6.25, 6.75):
        for i in range(32):
            angle = player["yaw"] + (-1 if i % 2 else 1) * ((i + 1) // 2) * math.tau / 32
            feet = [x - radius * math.sin(angle), y + 0.65, z - radius * math.cos(angle)]
            probes.append(dict(feet=feet, velocity=[0]*3, aim=feet, view=player["eye"],
                               include_tank=True, bullet_view=True))
    options = [p for p in _probes(client, probes)
               if p["landed"] is not None and p["clear"] and p["playable"] and p["view_clear"]
               and abs(p["feet"][1] - y) < 0.35 and 6.15 <= math.dist(p["feet"], player["feet"]) <= 6.8]
    if not options:
        return None
    # The normal jump probe casts from standing eye height. Probe the lower
    # sight line as well, including clearance either side of the flight path.
    rays = []
    for option in options:
        px, py, pz = option["feet"]
        for height in (0.95, 1.2, 1.45):
            point = [px, py + height, pz]
            rays.extend(_rays(player, point))
    clear = _probes(client, rays)
    for i, option in enumerate(options):
        if all(p["view_clear"] for p in clear[i*9:i*9+9]):
            return dict(anchor=player["feet"], rear=option["feet"], front=None,
                        distance_m=math.dist(option["feet"], player["feet"]),
                        support=option["landed"], eye=player["eye"])
    return None


def _rays(player, point):
    eye = player["eye"]
    eye_height = eye[1] - player["feet"][1]
    dx, dz = point[0] - eye[0], point[2] - eye[2]
    span = math.hypot(dx, dz)
    for side in (0, -0.065, 0.065):
        a, b = side * dz / span, -side * dx / span
        feet = [point[0] + a, point[1] - eye_height, point[2] + b]
        yield dict(feet=feet, velocity=[0]*3, aim=point, view=[eye[0] + a, eye[1], eye[2] + b],
                   pose_only=True, bullet_view=True, include_tank=True)


def _sample(state, row):
    fx = state["staff_effects"]
    fields = [f for f in fx["fields"] if f["weapon"] == row["source"] and f["owner"] == row["owner"]]
    bolts = fx["bolts"]
    _require(len(fields) <= 1 and len(bolts) <= 1, "Ambiguous projectile in isolated staff range")
    target = next((e for e in state["enemies"] if e["entity"] == row["target"]), None)
    status = next((t for t in fx["targets"] if t["target"] == row["target"]), None)
    _require(target and status, "Staged victim or its effect state disappeared before staff contact")
    bolt = bolts[0] if bolts else None
    field = fields[0] if fields else None
    eye = state["player"]["eye"]
    return dict(tick=state["control"]["tick"], eye=eye, aim=target["aim"], target=target["position"],
                bolt=bolt, field=field, electrical=status["electrical"],
                bolt_gap_m=math.dist(bolt["position"], target["aim"]) if bolt else None,
                field_gap_m=math.dist(field["position"], target["position"]) if field else None,
                field_range_m=math.dist(field["position"], eye) if field else None)


def _verify(row, speed):
    frames = row["trajectory"]
    _require(len(frames) >= 3 and all(b["tick"] == a["tick"] + 1 for a, b in zip(frames, frames[1:])),
             "Incomplete fixed-tick staff flight")
    live = [f for f in frames if f["bolt"]]
    bolts = [f["bolt"] for f in live]
    _require(len(bolts) >= 3 and len({b["id"] for b in bolts}) == 1, "No continuous single staff bolt")
    _require(all(b["tick"] == a["tick"] + 1 for a, b in zip(live, live[1:])),
             "A staff projectile disappeared and reappeared")
    distances = [math.dist(a["position"], b["position"]) for a, b in zip(bolts, bolts[1:])]
    _require(all(math.isclose(d, speed / 60, abs_tol=0.01) for d in distances),
             "Unexpected staff bolt movement between fixed ticks")
    prior, contact = frames[-2:]
    _require("capture" in prior and contact["field"], "No capture immediately before staff contact")
    tip = live[-1]
    _require("capture" in tip and tip["bolt_gap_m"] < 1.5 and tip["tick"] < contact["tick"],
             "No capture on the last live projectile tick near the target")
    if row["element"] == "wind":
        _require(prior["bolt"] and not prior["field"] and not contact["bolt"]
                 and prior["bolt_gap_m"] < 1.5 and contact["field_gap_m"] < 0.85,
                 "Wind impact did not originate at the staged victim")
    else:
        _require(prior["electrical"] == 0 and contact["electrical"] > 0 and prior["field"]
                 and prior["field"]["id"] == contact["field"]["id"] and contact["field_gap_m"] <= 3.81,
                 "Lightning did not shock the victim from its passing field")
    row["captures"]["pre_contact"] = prior["capture"]
    row["captures"]["pre_impact"] = tip["capture"]
    row["contact"] = dict(tick=contact["tick"], pre_tick=prior["tick"], projectile=bolts[0]["id"],
                          bolt_final_tick=tip["tick"], bolt_gap_m=tip["bolt_gap_m"],
                          center=contact["field"]["position"], gap_m=contact["field_gap_m"],
                          speed_mps=sum(distances) / len(distances) * 60,
                          range_m=math.dist(frames[0]["eye"], frames[0]["aim"]))


def shoot(client, row, commands, before, payload):
    """Keep the button down for the normal charge and release on a controlled tick."""
    if "bolts" not in before["staff_effects"]:
        raise Blocked("The running build does not expose staff projectile positions")
    _require(not before["staff_effects"]["bolts"], "Range still has a projectile")
    _require(len(commands) == 3 and commands[-1]["ticks"] == 1, "Missing ordinary staff release")
    target = row["initial"]
    _require(all(p["view_clear"] for p in _probes(client, list(_rays(before["player"], target["aim"])))),
             "Medium-range line of sight blocked after staging")
    client.send(commands[0], label="Settle on the supported medium-range target")
    client.send(dict(op="pause"), label="Pause for single-step staff flight")

    def paused():
        return client.wait(lambda s: s["game_state"] == "Paused", seconds=12, realtime=True)

    try:
        entry = paused()
        pending = client.send(commands[1:], label="Hold then release the upgraded staff", wait=False)
        frames = row["trajectory"] = []
        release_step = commands[1]["ticks"] + 1
        inside = 0
        for step in range(1, release_step + 65):
            client.send(dict(op="step"), label="Advance one fixed staff tick")
            state = paused()
            _require(state["session"] == client.session and state["control"]["owned"]
                     and state["control"]["tick"] == entry["control"]["tick"] + step
                     and math.isclose(state["physics_seconds"]-entry["physics_seconds"], step/60, abs_tol=1e-6),
                     "Staff control lost a simulation step")
            if step < release_step:
                continue
            sample = _sample(state, row)
            frames.append(sample)
            if row["element"] == "wind":
                if sample["field"]:
                    break
                capture_next = sample["bolt"] and sample["bolt_gap_m"] < 1.5
            else:
                # The traveling field delays its first shock for half a
                # second after entry. Crossing the actor is a separate event.
                if sample["electrical"] > 0:
                    break
                inside = inside + 1 if sample["field"] and sample["field_gap_m"] <= 3.81 else 0
                capture_next = inside >= 28 or sample["bolt"] and sample["bolt_gap_m"] <= 0.85
            if capture_next:
                sample["capture"] = capture(client, f"{row['name']}-tick-{sample['tick']}")
                _require(paused()["control"]["tick"] == sample["tick"], "Staff moved during capture")
        else:
            raise ValidationFailure("Staff projectile or traveling field missed the medium-range target")
        receipt = client.receipt(pending["request"]["id"])
        _require(receipt["phase"] == "executed" and receipt["executed_tick"] == frames[0]["tick"],
                 "Staff release did not occur on the recorded step")
        _verify(row, payload["mechanics"]["projectile_speed"])
        return receipt
    finally:
        client.send(dict(op="resume"), label="Resume after staff contact")
        client.wait(lambda s: s["game_state"] == "Playing", seconds=8, realtime=True)
