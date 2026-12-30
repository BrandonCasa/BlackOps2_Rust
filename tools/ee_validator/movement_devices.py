"""Verify continuous player support and a real Trample Steam trajectory."""

import json
import math

from map_run import MapRun
from routes import distance


check = MapRun.check


def _trace(folder, name, state):
    rows = state["device_trace"]
    (folder / f"{name}.json").write_text(json.dumps(
        dict(session=state["session"], player=state["player"]["entity"], samples=rows),
        indent=2), encoding="utf-8")
    check(rows, f"No fixed-tick samples for {name}")
    return rows


def _continuous(rows, owner):
    for i, p in enumerate(rows):
        check(p["owner"] == owner and p["tick"] == rows[0]["tick"] + i,
              f"Lost the player or a fixed tick at {p['tick']}")


def ride(folder, initial, arrival, car):
    rows = _trace(folder, "freight-ride", arrival)
    boarded = [i for i, p in enumerate(rows) if p["tick"] > initial["control"]["tick"]
               and p["platform"] == car["entity"]]
    check(boarded, "No passenger observations on the freight car")
    ride = rows[boarded[0]:boarded[-1] + 1]
    _continuous(ride, initial["player"]["entity"])
    check(all(r["grounded"] and r["platform"] == car["entity"] and r["deck"] for r in ride),
          "Lost freight car support before arrival")
    moving = [i for i in range(1, len(ride))
              if ride[i - 1]["deck"][1] - ride[i]["deck"][1] > .0001]
    check(moving, "Freight car did not move while occupied")
    descent = ride[moving[0] - 1:moving[-1] + 1]
    check(178 <= len(descent) - 1 <= 182, f"Expected three seconds of descent, got {len(descent) - 1} ticks")
    check(math.dist(car["position"], descent[0]["deck"]) < .02, "Missed the start of the descent")
    drop = descent[0]["deck"][1] - descent[-1]["deck"][1]
    check(48.8 < drop < 49.3, f"Unexpected deck travel {drop}")
    offset = [a - b for a, b in zip(descent[0]["feet"], descent[0]["deck"])]
    drift = max(math.dist([a - b for a, b in zip(p["feet"], p["deck"])], offset) for p in descent)
    check(drift < .065, f"Player drifted {drift:.3f} m relative to the descending deck")
    steps = [a["deck"][1] - b["deck"][1] for a, b in zip(descent, descent[1:])]
    check(min(steps) >= -.001 and max(steps) < .32, "Freight car reversed or jumped during descent")
    return dict(platform=car["entity"], start_tick=descent[0]["tick"], end_tick=descent[-1]["tick"],
                drop_m=drop, maximum_drift_m=drift, peak_speed_mps=max(steps) * 60)


def flight(folder, landed, placed, launch):
    rows = _trace(folder, "spring-flight", landed)
    launches = [i for i, p in enumerate(rows) if p["launch"] and p["launch"]["device"] == placed["entity"]]
    check(len(launches) == 1, f"Expected one player launch by this device, observed {len(launches)}")
    start = launches[0]
    end = next((i for i in range(start + 1, len(rows)) if rows[i]["grounded"]), None)
    check(end is not None, "Missing the first grounded tick after launch")
    arc = rows[start:end + 1]
    _continuous(arc, landed["player"]["entity"])
    first, last = arc[0], arc[-1]
    check(all(not p["grounded"] and p["platform"] is None for p in arc[:-1]),
          "Player stayed supported during a launch")
    check(distance(first["feet"], placed["position"]) < 1.
          and abs(first["feet"][1] - placed["position"][1] - .762) < .05,
          "Launch did not begin at the device")
    check(math.dist(first["launch"]["velocity"], launch) < .01
          and math.dist(first["velocity"], launch) < .01
          and 22.4 < launch[1] < 22.6 and 25.9 < math.hypot(*launch) < 26.1,
          "Player did not receive the recorded Trample Steam impulse")
    rise = max(p["feet"][1] for p in arc) - first["feet"][1]
    travel = distance(first["feet"], last["feet"])
    check(rise > .25 and any(r["velocity"][1] < -.5 for r in arc[1:-1]) and travel > 1.,
          f"Expected an ascent, descent and landing, observed rise {rise} and travel {travel}")
    for a, b in zip(arc, arc[1:]):
        check(math.dist(a["feet"], b["feet"]) <= max(.55, math.hypot(*a["velocity"]) / 60 + .1),
              f"Position discontinuity during launch at tick {b['tick']}")
    return dict(device=placed["entity"], start_tick=first["tick"], landed_tick=last["tick"],
                peak_rise_m=rise, travel_m=travel, takeoff=first["feet"], landing=last["feet"])
