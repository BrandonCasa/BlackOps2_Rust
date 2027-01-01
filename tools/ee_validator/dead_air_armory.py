"""Exercise the physical power route, paid purchases, reloads and all five upgrades."""
import json
import math
import os

from range_tests import _require, _stage
from routes import capture, target_of, use_target

PRICES = dict(riptide=1250, cutlass=1000, morse=1750, harpoon=1500, corona=2250)


def _face(client, feet, point):
    client.send(dict(op="teleport", feet=feet), label="Stage on deck facing fixture")
    player = client.state()["player"]
    x, y, z = (a - b for a, b in zip(point, player["eye"]))
    yaw = math.remainder(math.atan2(-x, -z) - player["yaw"], math.tau)
    tilt = math.atan2(y, math.hypot(x, z)) - player["pitch"]
    ticks = math.ceil(max(abs(yaw), abs(tilt)) / math.radians(1.5)) + 14
    client.input(ticks, aim=point, label="Align sights")
    return client.state()


def _ready(client, weapon):
    return client.wait(lambda s: s["firing"] and s["firing"]["weapon"] == weapon
                       and s["firing"]["ready"], seconds=12)


def power_on(client):
    _stage(client, [])
    state = client.state()
    route = state["carrier"]
    _require(route["locked"] == 0 and not route["on"] and not route["pack"],
             f"Unexpected power on arrival: {route}")
    report = []
    for i, point in enumerate(route["coils"]):
        x, _, z = point
        state = _face(client, [x, .05, z + 1.24], point)
        _require(state["carrier"]["locked"] == i and not state["carrier"]["pack"],
                 f"Machine supplied too early: {state['carrier']}")
        capture(client, f"coil-{i+1}")
        for turn in range(state["carrier"]["turns"]):
            before = state["carrier"]
            # West and east test real shot contacts. North exercises the empty-ammo route.
            method = "interact" if i == 1 else "fire"
            if method == "fire":
                _ready(client, "weapon.c96_zm")
                client.send([dict(op="input", ticks=24, held=["aim"], aim=point),
                             dict(op="input", ticks=1, held=["aim", "fire"], aim=point)],
                            label="Shoot coil")
            else:
                client.input(30, ["interact"], aim=point, label="Turn hand crank")
            client.input(12, aim=point, label="Release and settle")
            state = client.state()
            after = state["carrier"]
            expected = i + (before["turns"] == 1)
            _require(after["locked"] == expected and
                     (expected != i or after["turns"] == before["turns"] - 1),
                     f"No single detent {method}: {before} -> {after}, {state['interaction']}")
            report.append(dict(coil=i, turn=turn, method=method, after=after))
    _require(after["on"] and after["pack"] and after["locked"] == 3,
             f"Failed to power the tower: {after}")
    return report


def _buy(client, name, price):
    weapon = f"weapon.{name}_zm"
    racks = [w for w in client.state()["wall_buys"] if w["weapon"] == weapon]
    _require(len(racks) == 1, f"Expected one rack for {weapon}, found {len(racks)}")
    rack = racks[0]
    _require(rack["price"] == price and rack["enabled"], f"Unavailable rack: {rack}")
    point = rack["position"]
    x, _, z = point
    state = _face(client, [x, .05, z + (1.32 if z < 2 else -1.32)], point)
    _require(state["interaction"]["target"] == rack["entity"],
             f"Can't use {name} from the aisle: {state['interaction']}")
    capture(client, f"wall-{name}")
    client.input(math.ceil(60 * rack["seconds"]) + 5, ["interact"], aim=point,
                 label=f"Buy {name} for {price}")
    client.input(3)
    bought = _ready(client, weapon)
    spent = state["round"]["points"] - bought["round"]["points"]
    _require(spent == price, f"Paid {spent} for {name}")
    _require(any(r["held"] and r["visible"] and r["weapon"] == weapon
                 for r in bought["weapon_assemblies"]), f"Missing {name} assembly")
    # Face away from the rack to avoid point-blank splash.
    _face(client, [0., .05, 12.], [0., 11., 0.])
    # Read the actual input boundary. At 5x, idle ticks before a second
    # state poll can already have lowered the sights.
    shot = client.send([dict(op="input", ticks=36, held=["aim"]),
                        dict(op="input", ticks=1, held=["aim", "fire"])],
                       label=f"Aim and fire {name}")["after"]["firing"]
    _require(shot["weapon"] == weapon and shot["ads"] > .95, f"{name} sights did not settle")
    client.input(65)
    spent_ammo = _ready(client, weapon)["firing"]
    missing = bought["firing"]["magazine"] - spent_ammo["magazine"]
    _require(missing > 0, f"{name} did not expend ammunition")
    client.input(6, ["reload"], label=f"Reload {name}")
    restored = client.wait(lambda s: s["firing"]["ready"] and
                           s["firing"]["magazine"] == bought["firing"]["magazine"], seconds=12)
    _require(restored["firing"]["reserve"] == spent_ammo["reserve"] - missing,
             f"{name} lost or duplicated ammunition")
    machine = target_of(restored, "pack_a_punch")
    before = _face(client, [0., .05, -5.05], machine["position"])
    deposit = use_target(client, machine, f"Deposit {name}")
    _require(before["round"]["points"] - deposit["round"]["points"] == 5000,
             f"Wrong upgrade price for {name}")
    client.wait(lambda s: "collect" in s["interaction"]["prompt"].lower(), seconds=10)
    use_target(client, machine, f"Collect upgraded {name}")
    upgraded = _ready(client, f"weapon.{name}_upgraded_zm")
    _require(any(r["held"] and r["visible"] and r["weapon"] == upgraded["firing"]["weapon"]
                 for r in upgraded["weapon_assemblies"]), f"Missing upgraded {name} geometry")
    capture(client, f"upgraded-{name}")
    return dict(weapon=weapon, spent=spent, reloaded=missing, shot=shot, upgraded=upgraded["firing"])


def validate(client):
    only = os.environ.get("DEAD_AIR_REVIEW_WEAPON")
    _require(only is None or only in PRICES, f"Unknown armory weapon {only!r}")
    client.send(dict(op="assist", god=True, points=100000, ammo=False, doors=False))
    report = dict(assists=["god", "points", "teleports", "isolated range"], purchases=[],
                  review_only=only)
    try:
        report["power"] = power_on(client)
        for name, price in PRICES.items():
            if only is not None and name != only:
                continue
            report["purchases"].append(_buy(client, name, price))
    finally:
        (client.report / "armory.json").write_text(json.dumps(report, indent=2), encoding="utf8")
        client.send(dict(op="range", targets=[], close=True), label="Close Dead Air range")
    return report
