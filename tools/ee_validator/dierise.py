"""Single-session Die Rise gameplay route."""
from client import ValidationFailure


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
    def device(s):
        return next(d for d in s["devices"] if d["entity"] == placed["entity"])
    run.wait(lambda s: device(s)["phase"] == "Ready", seconds=9)
    run.capture("spring_armed")
    run.client.input(10, ("forward",), label="Step on the compressed Trample Steam")
    air = run.wait(lambda s: device(s)["activations"] > 0 and s["player"]["velocity"][1] > 8,
                   seconds=1)
    run.capture("spring_flight")
    run.wait(lambda s: s["player"]["grounded"], seconds=10)
    run.recover(placed)
    return dict(sliquifier=parts, trample_steam=steam, launch_velocity=air["player"]["velocity"])
