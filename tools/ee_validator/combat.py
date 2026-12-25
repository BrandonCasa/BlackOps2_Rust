from math import dist

from client import ValidationFailure


def combat(client):
    client.send({"op": "assist", "god": True, "points": 500, "ammo": False, "doors": False})
    client.send({"op": "start_at", "stage": "combat"})
    initial = client.wait(lambda s: s["firing"]["ready"], seconds=5)
    magazine = initial["firing"]["magazine"]
    if initial["player"]["weapon"] != "weapon.ballista_zm":
        raise ValidationFailure("Expected the Ballista in hand")

    def tap(ticks):
        return [{"op": "input", "ticks": 1, "held": ["fire"]},
                {"op": "input", "ticks": ticks - 1, "held": []}]

    client.send(tap(18) + tap(24) + tap(24) + tap(2), label="Try firing through the bolt cycle")
    if client.state()["firing"]["magazine"] != magazine - 1:
        raise ValidationFailure("Ballista did not fire exactly once during its first 68 ticks")
    client.wait(lambda s: s["firing"]["ready"], seconds=2)
    client.send(tap(2), label="Fire after rechamber")
    if client.state()["firing"]["magazine"] != magazine - 2:
        raise ValidationFailure("Ballista failed to fire after the bolt closed")

    client.wait(lambda s: s["firing"]["ready"], seconds=2)
    client.input(1, ["cycle_weapon"])
    client.wait(lambda s: s["player"]["weapon"] == "weapon.staff_air_upgraded_zm"
                and s["firing"]["ready"], seconds=6)

    def nearby(s):
        return next((e for e in s["enemies"] if e["life"] == "ActorAlive" and e["emerged"]
                     and dist(e["position"], s["player"]["feet"]) < 4), None)

    target = nearby(client.wait(nearby, seconds=90))
    client.input(62, ["fire"], aim_entity=target["entity"], label="Charge Wind Staff")
    client.input(1, aim_entity=target["entity"], label="Release into the crowd")
    heights = {}

    def lifted(state):
        for body in state["ragdolls"]:
            if body["vortex"]:
                y = body["centroid"][1]
                if y - heights.setdefault(body["owner"], y) > 0.5:
                    return True
        return False

    state = client.wait(lifted, seconds=11)
    return {"ballista_shots": 2, "lift_m": max(
        body["centroid"][1] - heights[body["owner"]]
        for body in state["ragdolls"] if body["owner"] in heights)}
