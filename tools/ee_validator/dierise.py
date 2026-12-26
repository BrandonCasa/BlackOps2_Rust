"""Single-session Die Rise gameplay route."""
import math

from client import ValidationFailure
from routes import shoot_at


def quest(state):
    return state["high_maintenance"]


def freight(state):
    return next(car for car in state["elevators"] if car["machine"] == "freight")


def foundation(run):
    initial = run.state()
    run.spawn = initial["player"]["feet"].copy()
    run.check(len(initial["elevators"]) == 8, "Missing an elevator shaft")
    car = freight(initial)
    floor = car["position"].copy()
    floor[1] += 0.4
    run.client.send(dict(op="teleport", feet=floor), label="Board the freight elevator")
    run.wait(lambda s: s["player"]["platform"] == car["entity"], seconds=2)
    run.wait(lambda s: freight(s)["state"] == "Moving", seconds=5)
    run.capture("freight_drop")
    arrival = run.wait(lambda s: freight(s)["state"] == "Broken", seconds=5)
    run.check(arrival["player"]["platform"] == car["entity"], "Lost platform support during descent")
    drop = car["position"][1] - arrival["player"]["feet"][1]
    run.check(48.8 < drop < 49.3, f"Unexpected freight descent of {drop:.3f} m")
    power = run.power()
    lifts = run.wait(lambda s: any(c["state"] == "Moving" and c["machine"] not in ("revive","freight")
                                   for c in s["elevators"]), seconds=4)
    return dict(freight_drop=drop, power_seconds=power,
                shafts={c["shaft"]: c["machine"] for c in lifts["elevators"]})


def preparation(run):
    parts = run.build("slipgun_zm")
    run.wait(lambda s: s["firing"]["ready"], seconds=5)
    inventory = run.state()["player"]["inventory"]
    if not any(item["id"] == "weapon.slipgun_zm" for item in inventory):
        raise ValidationFailure("Sliquifier missing from weapon inventory")
    steam = run.build("springpad_zm")
    spawn = run.spawn.copy()
    spawn[1] += 0.15
    run.client.send(dict(op="teleport", feet=spawn), label="Return to the open floor by reception")
    run.client.input(20)
    placed = run.deploy("springpad_zm", aim=[spawn[0], spawn[1] + 0.45, spawn[2] - 3])
    run.check(placed["direction"][2] < -0.98, "The Trample Steam didn't face the intended lane")
    def device(s):
        return next(d for d in s["devices"] if d["entity"] == placed["entity"])
    run.wait(lambda s: device(s)["phase"] == "Ready", seconds=9)
    run.capture("spring_armed")
    run.client.input(6, ("forward",), label="Step on the compressed Trample Steam")
    air = run.wait(lambda s: device(s)["passenger_launch"] is not None, seconds=2)
    launch = device(air)["passenger_launch"]
    run.check(22.4 < launch[1] < 22.6 and 25.9 < math.hypot(*launch) < 26.1,
              f"Unexpected Trample Steam impulse {launch}")
    run.capture("spring_flight")
    landed = run.wait(lambda s: s["player"]["grounded"], seconds=10)
    run.check(math.dist(placed["position"], landed["player"]["feet"]) > 1.0,
              "Player never left the Trample Steam")
    run.recover(placed)
    return dict(sliquifier=parts, trample_steam=steam, launch_velocity=launch)


def _navcard(run):
    initial = run.state()
    delivered = initial["profile"]["card"] == "tranzit"
    parts = []
    if "sq_common" not in initial["assembly"]["completed"]:
        parts = run.build("sq_common", take=False)
    run.check(run.state()["profile"]["tables"][1], "Navcard table didn't persist")
    if delivered and not initial["profile"]["applied"]:
        result = run.use(run.find(lambda s: s["prompt"] == "insert Navcard" and s["enabled"]))
        run.check(result["profile"]["applied"] and result["profile"]["card"] is None,
                  "The reader didn't accept the TranZit Navcard")
    if run.state()["profile"]["card"] is None:
        card = run.find(lambda s: "Die Rise Navcard" in s["prompt"] and s["enabled"])
        run.check(run.use(card)["profile"]["card"] == "dierise", "Die Rise card not carried")
    return dict(parts=parts, applied=run.state()["profile"]["applied"])


def _roof(run, shaft, index):
    start = run.state()["control"]["simulation_seconds"]
    rejected = {}
    while True:
        state = run.state()
        if quest(state)["lifts"][index]:
            return state["player"]["feet"]
        if state["control"]["simulation_seconds"] - start > 95:
            raise ValidationFailure(f"Did not reach the {shaft} roof. Attempts {rejected}")
        car = next(c for c in state["elevators"] if c["shaft"] == shaft)
        x, y, z = car["position"]
        if car["state"] not in ("Idle", "Warning", "Depart"):
            run.client.input(18, label=f"Wait for a stop on {shaft}")
            continue
        for dx, dz in ((0, 0), (0.56, 0), (-0.56, 0), (0, 0.56), (0, -0.56)):
            pos = [x + dx, y + 134 * 0.0254 + 0.19, z + dz]
            receipt = run.client.send(dict(op="teleport", feet=pos), allow_rejection=True,
                                      label=f"Stand on the dragon symbol on {shaft}")
            if receipt["phase"] != "executed":
                rejected[car["floor"]] = receipt["error"]
                continue
            run.client.input(24, label=f"Hold {shaft} while the symbol lights")
            after = run.state()
            if quest(after)["lifts"][index]:
                run.check(after["player"]["platform"] == car["entity"], "Lost the elevator roof")
                return after["player"]["feet"]
            rejected[car["floor"]] = after["player"]["feet"]
            break
        run.client.input(48, label=f"Check another stop for {shaft}")


def _symbols(run):
    data = quest(run.state())
    roofs = {name: _roof(run, name, i) for i, name in enumerate(data["lift_names"])}
    run.check(quest(run.state())["stage"] == "Dragons", "Rooftop switches failed")
    run.capture("high_maintenance_elevators")
    for n, index in enumerate(data["order"], 1):
        x, y, z = next(p for p in data["plates"] if p["index"] == index)["position"]
        success = False
        for h in (-0.88, -0.65, -0.42, -0.15, 0.12):
            receipt = run.client.send(dict(op="teleport", feet=[x, y + h, z]), allow_rejection=True,
                                      label=f"Step on floor symbol {n}")
            if receipt["phase"] == "executed":
                run.client.input(12)
                success = quest(run.state())["symbols"] == n
                if success:
                    break
        run.check(success, f"Floor symbol {index} didn't advance to {n}")
    run.check(quest(run.state())["stage"] == "Lions", "Symbol order failed")
    run.capture("high_maintenance_symbols")
    return dict(roofs=roofs, order=data["order"])


def _equip(run, weapon, secondary=None):
    run.client.send(dict(op="loadout", active=weapon, secondary=secondary),
                    label=f"Assisted weapon selection for {weapon}")
    return run.wait(lambda s: s["firing"]["ready"], seconds=6)


def _ball(state, index):
    return next(b for b in quest(state)["balls"] if b["index"] == index)


def _snipe(run):
    _equip(run, "weapon.svu_zm", "weapon.slipgun_zm")
    # Firing lanes through the ruined wall and across the rooftop water tanks.
    lanes = (
        ([48.489, 86.697, -27.026], [54.28, 90.456, -27.714], [42.853, 86.287, -27.714]),
        ([40.821, 73.184, 6.402], [51.161, 81.185, -16.262], [54.28, 90.456, -27.714]),
    )
    perches = []
    for i, positions in enumerate(lanes):
        target = _ball(run.state(), i)["position"]
        for position in positions:
            receipt = run.client.send(dict(op="teleport", feet=position), allow_rejection=True,
                                      label="Set up a line of sight to the dragon's mouth")
            if receipt["phase"] != "executed":
                continue
            run.face(target, minimum=16, label="Sight the stone lion's ball")
            for _ in range(3):
                run.client.send([dict(op="input", ticks=n, held=keys, aim=target)
                                 for n, keys in ((32, ["aim"]), (1, ["aim", "fire"]), (14, ["aim"]))],
                                label="Shoot a lion ball through the SVU scope")
                if quest(run.state())["shot"][i]:
                    break
            if quest(run.state())["shot"][i]:
                perches.append(run.state()["player"]["feet"])
                break
        run.check(quest(run.state())["shot"][i], f"No registered sniper shot on ball {i}")
        run.client.input(34)
    run.wait(lambda s: quest(s)["stage"] == "Spheres", seconds=3)
    run.capture("high_maintenance_sniper")
    return perches


def upgrades(run):
    navcard = _navcard(run)
    symbols = _symbols(run)
    sniper = _snipe(run)
    return dict(navcard=navcard, symbols=symbols, sniper=sniper)
