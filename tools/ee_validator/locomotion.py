"""Matched starter-pistol movement on exported, collision-tested Zombies floors."""
import json
import math

import ads_walk
import look
from client import ValidationFailure
from perks import level_ground
from routes import capture


# Measured floor centers (metres, y up) and horizontal direction. The live
# world decides whether an approach is clear, supported and currently admitted.
COURSES = {
    "origins": [(65., -9.544, -130.1, 1., 0.), (74.4, -9.544, -130., -1., 0.),
                (64.2, -9.544, -129.8, 1., 0.)],
    "tranzit": [(-176.9, -1.416, -132.4, -1., 0.), (-172., -1.416, -129.46, -3., -1.),
                (-177., -1.416, -132.75, -1., 0.), (-184., -1.416, -137., 0., 1.)],
    "dierise": [(40.18, 86.166, -28.6, 0., -1.), (41.86, 86.166, -29.1, 0., -1.),
                (33.4, 86.166, -36.37, 1., 0.), (40.45, 86.166, -29.9, 1., -4.)],
    "buried": [(-57.6, 34.554, -.8, 0., 1.), (-62.36, 34.554, 1.6, 0., 1.),
               (-57.85, 34.554, 1.4, 0., 1.), (-57.3, 34.554, .2, 0., 1.)],
}


def _require(condition, message):
    if not condition:
        raise ValidationFailure(message)


def _point(start, direction, distance, lift=0.):
    return [start[0] + distance * direction[0], start[1] + lift, start[2] + distance * direction[1]]


def _travel(origin, direction, point):
    x, z = point[0] - origin[0], point[2] - origin[2]
    dx, dz = direction
    return x * dx + z * dz, x * dz - z * dx


def _probe(client, rows):
    hits = client.rpc("origins/validator/jump_probes", rows, timeout=30)["results"]
    _require(len(hits) == len(rows), "Incomplete collision probe response")
    return hits


def _candidate(feet, direction=(0., 0.), **kw):
    return dict(feet=feet, aim=_point(feet, direction, 16.), velocity=[0., 0., 0.], include_tank=True, **kw)


def _straight(runup, origin, direction):
    if not runup or math.dist(runup[0]["feet"], origin) > .04:
        return
    for row in runup:
        along, across = _travel(origin, direction, row["feet"])
        if not row["grounded"] or abs(row["feet"][1] - origin[1]) > .045 or abs(across) > .04:
            break
        yield along


def _course(client, level, report):
    for x, y, z, dx, dz in COURSES[level]:
        length = math.hypot(dx, dz)
        direction = (dx / length, dz / length)
        start = [x, y, z]
        points = [_point(start, direction, d, .12) for d in (0., 4.5, 9.)]
        floors = _probe(client, [_candidate(p) for p in points])
        trial = {"start": start, "direction": direction}
        report["approaches"].append(trial)
        if not all(h["clear"] and h["playable"] and h["landed"] is not None
                   and math.dist(h["feet"], p) < .18 for p, h in zip(points, floors)):
            trial["rejected"] = "unsupported or outside the playable area"
            continue
        # One run-up probe is limited to 60 ticks. Two overlapping sweeps
        # cover the full approach and slide, with no synthetic movement.
        sweeps = _probe(client, [_candidate(h["feet"], direction, runup_ticks=50) for h in floors[:2]])
        distances = [max(_straight(h["runup"], floor["feet"], direction), default=0.)
                     for floor, h in zip(floors, sweeps)]
        trial["clear_m"] = distances
        if min(distances) < 4.6:
            trial["rejected"] = "obstruction, slope or gap"
            continue
        feet = floors[0]["feet"]
        return feet, direction
    raise ValidationFailure(f"No clear nine-metre dive lane on {level}: {report['approaches']}")


def _wall(client, start, direction):
    # A stationary probe inside the obstruction distinguishes a true
    # player-solid stop from a lane that simply runs out of supporting floor.
    for distance in (0., 4.5, 8.5):
        origin = _point(start, direction, distance)
        headings = [(math.cos(i * math.pi / 8), math.sin(i * math.pi / 8)) for i in range(16)]
        sweeps = _probe(client, [_candidate(origin, d, runup_ticks=50) for d in headings])
        candidates = []
        for heading, sweep in zip(headings, sweeps):
            path = list(_straight(sweep["runup"], origin, heading))
            if len(path) == 51 and .85 < path[-1] < 3.8 and max(path[-8:]) - min(path[-8:]) < .015:
                candidates.append((heading, path[-1]))
        if candidates:
            checks = _probe(client, [_candidate(_point(origin, d, stop + .15), pose_only=True)
                                     for d, stop in candidates])
            for (heading, stop), check in zip(candidates, checks):
                if not check["clear"]:
                    return origin, heading, stop
    raise ValidationFailure("No solid stop with a level approach beside the measured dive lane")


def _stage(client, start, direction, weapon):
    client.send(dict(op="teleport", feet=_point(start, direction, 0., .0254)), label="Stage on the supported floor")
    client.input(125, aim=_point(start, direction, 16., 1.62), label="Settle and face along the measured course")
    state = client.state()
    player = state["player"]
    _require(player["weapon"] == weapon and not player["perks"] and not state["control"]["god"],
             "Expected the original starter pistol without perks or damage protection")
    _require(player["grounded"] and not player["crouched"] and math.dist(player["feet"], start) < .07,
             f"Could not settle at {start}: {player['feet']}")
    return state


def _input(ticks, *held):
    return dict(op="input", ticks=ticks, held=list(held))


def _dive_plan():
    # Keep the same prone press through the end of recovery. Releasing
    # movement at launch leaves the real flight and ground friction in control.
    return [_input(t, "forward", "sprint") for t in (1, 14, 1)] + [
        _input(1, "forward", "sprint", "prone"),
        *[_input(t, "prone") for t in (5, 6, 8, 10)],
        *[_input(1, "prone") for _ in range(46)],
        _input(1), _input(1, "jump"), _input(48, "jump"), _input(1),
    ]


def _rows(receipts, commands, weapon):
    _require(len(receipts) == len(commands), "Missing movement receipts")
    rows = []
    for step, receipt in zip(commands, receipts):
        data = receipt.get("after") or {}
        player, firing = data.get("player", {}), data.get("firing", {})
        tick = data.get("tick")
        _require(receipt.get("phase") == "executed" and type(tick) is int
                 and (not rows or tick == rows[-1]["tick"] + step["ticks"]),
                 f"Missing or non-contiguous fixed input tick {tick}")
        _require(data.get("weapon") == firing.get("weapon") == weapon and player.get("health", 0) > 0,
                 f"Changed weapon or player life at tick {tick}")
        _require(all(type(player.get(k)) is bool for k in ("diving", "sliding", "prone", "sprinting"))
                 and all(k in player for k in ("recovery", "since_dive", "eye_height", "height", "yaw")),
                 "Rebuild dev-tools with fixed-tick dive telemetry")
        rows.append(dict(player, tick=tick, ads=firing["ads"], shots=firing["shots"]))
    return rows


def _speed(player):
    return math.hypot(*player["velocity"][::2])


def _collision(client, report, start, direction, weapon):
    origin, heading, limit = _wall(client, start, direction)
    initial = _stage(client, origin, heading, weapon)
    first = client.next_id
    commands = [_input(t, "forward", "sprint") for t in (8, 36, 8, 8)] + [_input(16, "backward"), _input(44)]
    client.send(commands, label="Sprint against the solid, keep pressing, then back away")
    rows = _rows(client.receipts(first, len(commands)), commands, weapon)
    progress = [_travel(initial["player"]["feet"], heading, r["feet"]) for r in rows]
    report["collision"] = dict(start=origin, direction=heading, blocked_at_m=limit,
                               samples=rows, commands=commands, progress=progress)
    _require(all(level_ground(r) for r in rows) and rows[0]["sprinting"] and progress[0][0] > .25,
             "Wall approach lost the normal floor or failed to sprint")
    _require(all(abs(progress[i][0] - limit) < .06 and abs(progress[i][1]) < .08 and _speed(rows[i]) < .12
                 for i in (1, 2, 3)), f"Player failed to stop at the measured solid {limit:.3f}: {progress}")
    _require(progress[-2][0] < limit - .35 and _speed(rows[-1]) < .05,
             "The player could not retreat from the wall")

def _paused(client):
    return client.wait(lambda s: s["game_state"] == "Paused" and s["control"]["paused"],
                       seconds=20, realtime=True)


def _frozen(before, after):
    control = ("tick", "simulation_seconds")
    fields = ("feet", "velocity", "yaw", "pitch", "height", "prone", "sprinting", "sprint_remaining",
              "diving", "sliding", "recovery")
    _require(all(before["control"][k] == after["control"][k] for k in control)
             and all(before["player"][k] == after["player"][k] for k in fields),
             "Queued input changed the paused player or advanced the fixed clock")


def _execute_dive(client, report):
    commands = _dive_plan()
    client.send(dict(op="pause"), label="Pause before queued sprint")
    before = _paused(client)
    first = client.next_id
    try:
        client.send(commands, wait=False, label="Hold sprint, dive, stay prone through landing, stand")
        images = report["images"] = {}
        images["paused"] = capture(client, "locomotion-paused")
        after = _paused(client)
        _frozen(before, after)
        _require(after["control"]["queued"] == len(commands) and client.receipt(first)["phase"] == "accepted",
                 "Input was consumed during the paused capture")
        tick = before["control"]["tick"]
        report["pause"] = dict(tick=tick, feet=before["player"]["feet"], pending=len(commands))
        for elapsed in range(1, 29):
            client.send(dict(op="step"))
            state = _paused(client)
            _require(state["control"]["tick"] == tick + elapsed, f"Single-step advanced the wrong tick at {elapsed}")
            if elapsed in (16, 28):
                key = "sprint" if elapsed == 16 else "air"
                images[key] = capture(client, "locomotion-" + key)
                _frozen(state, _paused(client))
    finally:
        client.send(dict(op="resume"))
    last = first + len(commands) - 1
    final = client.wait(lambda s: client.receipt(last)["phase"] == "executed", seconds=10)
    report["commands"] = commands
    return before, final, client.receipts(first, len(commands))


def _score_dive(rows, initial, direction, expected, events):
    sprint, launch = rows[2:4]
    start = initial["player"]
    first_tick = initial["control"]["tick"]
    _require(sprint["tick"] == first_tick + 16 and all(r["sprinting"] and level_ground(r) for r in rows[:3]),
             "Sprint did not remain active for all 16 input ticks")
    _require(abs(_speed(sprint) - expected) < .05 and
             abs(start["sprint_remaining"] - sprint["sprint_remaining"] - 16 / 60) < .001,
             f"Sprint speed or stamina mismatch at {sprint['tick']}")
    _require(launch["diving"] and not launch["grounded"] and launch["velocity"][1] > 1.,
             "A fresh prone press failed to launch the dive")
    stop = next((i for i, r in enumerate(rows[3:], 3) if r["grounded"]), None)
    _require(stop is not None and 38 <= rows[stop]["tick"] - launch["tick"] <= 49,
             "Expected a complete dive flight on the flat course")
    flight, ground = rows[3:stop], rows[stop:-4]
    _require(all(r["diving"] and not r["sliding"] for r in flight)
             and any(r["velocity"][1] < -1. for r in flight), "Missing dive flight or descent")
    _require(len(ground) >= 25 and all(level_ground(r) and r["prone"] for r in ground),
             "The slide and recovery must stay prone on the same floor")
    landing = ground[0]
    rise = max(r["feet"][1] for r in flight) - sprint["feet"][1]
    path = [_travel(start["feet"], direction, r["feet"]) for r in rows]
    travel = path[stop][0] - path[2][0]
    slide = path[-5][0] - path[stop][0]
    _require(.95 < rise < 1.30 and 4.5 < travel < 5.95 and .75 < slide < 1.95,
             f"Unexpected dive rise {rise:.3f}, travel {travel:.3f} or slide {slide:.3f} m")
    _require(all(abs(drift) < .075 for _, drift in path)
             and all(-.01 <= b[0] - a[0] <= .13 * (rb["tick"] - ra["tick"])
                     for a, b, ra, rb in zip(path, path[1:], rows, rows[1:])),
             "Sideways, backward or discontinuous movement on the straight course")
    _require(all(r["health"] == start["health"] and not r["ads"]
                 and r["shots"] == rows[0]["shots"] for r in rows), "Unexpected damage, aim or shots")
    for i, row in enumerate(ground):
        recovery = (24 - i) / 60 if 18 <= i < 24 else 0.
        _require(row["tick"] == landing["tick"] + i and row["sliding"] == row["diving"] == (i < 18)
                 and abs(row["recovery"] - recovery) < .001 and not row["sprinting"]
                 and abs(row["feet"][1] - start["feet"][1]) < .055,
                 f"Unexpected slide or recovery at ground tick {i}: {row}")
        age = row["since_dive"]
        _require((age is None if i < 18 else age is not None and abs(age - (i - 18) / 60) < .001),
                 f"Exhaustion timer changed at the wrong tick {i}")
    speeds = [_speed(r) for r in ground]
    _require(0. < speeds[17] < speeds[0] * .7 and max(speeds[18:]) < .05
             and all(b <= a + .02 for a, b in zip(speeds, speeds[1:18])), f"Invalid slide friction: {speeds}")
    standing = rows[-1]
    _require(all(r["grounded"] and not r["diving"] for r in rows[-4:]) and not standing["crouched"]
             and abs(standing["height"] - start["height"]) < .005
             and abs(standing["eye_height"] - (start["eye"][1] - start["feet"][1])) < .01
             and standing["eye_height"] > ground[-1]["eye_height"] + .5,
             "Holding jump after prone did not return to a stable standing view")
    _require(len(events) == 1 and events[0]["kind"] == "landing"
             and events[0]["tick"] == landing["tick"] and events[0]["data"]["owner"] == start["entity"]
             and abs(events[0]["data"]["height"] - rise) < .08,
             f"Expected one actual landing and no jump retrigger: {events}")
    return dict(sprint_mps=_speed(sprint), start_tick=first_tick, launch_tick=launch["tick"],
                landing_tick=landing["tick"], rise_m=rise, flight_m=travel, slide_m=slide,
                touchdown_mps=speeds[0], final_slide_mps=speeds[17], slide_ticks=18, recovery_ticks=6)


def validate(client, map_name, assets):
    weapon = "weapon.c96_zm" if map_name == "origins" else "weapon.m1911_zm"
    root = assets if map_name == "origins" else assets / "levels" / map_name
    path = client.report / "locomotion.json"
    report = dict(map=map_name, weapon=weapon, session=client.session, approaches=[], walking=[],
                  assisted=["Frozen rounds and enemies", "Collision probes", "Supported placement before trials"])
    try:
        check = client.send(dict(op="range", targets=[]), label="Check isolated movement session")["after"]
        _require(check.get("busy") is False and not check["targets"], "Expected a clear isolated course")
        client.wait(lambda s: s["player"]["grounded"] and (s.get("firing") or {}).get("ready"), seconds=12)
        case = ads_walk._loadouts(map_name, root, weapon, False)[weapon]
        start, direction = _course(client, map_name, report)
        lane = [start, _point(start, direction, 16., 1.62)]
        report["lane"] = lane
        for phase in ("before", "aim", "after"):
            trial = dict(axis="forward", phase=phase, lane=lane, require_posture=True)
            report["walking"].append(trial)
            ads_walk._trial(client, trial, case)
        _stage(client, start, direction, weapon)
        initial, final, receipts = _execute_dive(client, report)
        rows = report["dive"] = _rows(receipts, report["commands"], weapon)
        events = report["events"] = [e for e in final["evidence"]["events"]
                                     if e["kind"] in ("jump", "landing") and e["session"] == client.session
                                     and initial["control"]["tick"] < e["tick"] <= rows[-1]["tick"]]
        reference = case["reference"]
        expected = reference["sprint"] * reference["source"][0]
        report["metrics"] = _score_dive(rows, initial, direction, expected, events)
        _collision(client, report, start, direction, weapon)
        look.validate(client, root, weapon, report)
        report["status"] = "passed"
    except Exception as error:
        report.update(status="failed", error=str(error))
        raise
    finally:
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    return dict(status="passed", report=str(path), weapon=weapon, **report["metrics"],
                walking_mps=[r["speed_mps"] for r in report["walking"]],
                wall_m=report["collision"]["blocked_at_m"])
