from math import atan2, dist, pi

from client import ValidationFailure


def combat(client):
    client.send({"op": "assist", "god": True, "points": 500, "ammo": False, "doors": False})
    client.send({"op": "start_at", "stage": "combat"})
    shots, rifle_peak = ballista(client)
    staff_peak, lift, turn = wind_staff(client)
    if min(rifle_peak, staff_peak) <= 0.001:
        raise ValidationFailure(f"Low shot level in mixer: Ballista {rifle_peak}, Wind {staff_peak}")
    return {"ballista_shots": shots, "ballista_peak": rifle_peak, "wind_peak": staff_peak,
            "lift_m": lift, "turn_rad": turn}


def peak(state, alias):
    return max((value for name, value in state["firing"]["voices"] if name == alias), default=0)


def ballista(client):
    initial = client.wait(lambda s: s["firing"]["ready"], seconds=5)
    magazine = initial["firing"]["magazine"]
    if initial["player"]["weapon"] != "weapon.ballista_zm":
        raise ValidationFailure("Expected the Ballista in hand")

    def tap(ticks):
        return [{"op": "input", "ticks": 1, "held": ["fire"]},
                {"op": "input", "ticks": ticks - 1, "held": []}]

    client.send(tap(18) + tap(24) + tap(24) + tap(2), label="Try firing through the bolt cycle")
    during = client.state()
    if (during["firing"]["magazine"] != magazine - 1
            or during["firing"]["shots"] != initial["firing"]["shots"] + 1):
        raise ValidationFailure("Ballista did not fire exactly once during its first 68 ticks")
    rifle_peak = peak(during, "wpn_ballista_fire_plr")
    client.wait(lambda s: s["firing"]["ready"], seconds=2)
    client.send(tap(2), label="Fire after rechamber")
    if client.state()["firing"]["magazine"] != magazine - 2:
        raise ValidationFailure("Ballista failed to fire after the bolt closed")

    ready = client.wait(lambda s: s["firing"]["ready"], seconds=2)
    return magazine - ready["firing"]["magazine"], max(rifle_peak, peak(ready, "wpn_ballista_fire_plr"))


def wind_staff(client):
    client.input(1, ["cycle_weapon"])
    client.wait(lambda s: s["player"]["weapon"] == "weapon.staff_air_upgraded_zm"
                and s["firing"]["ready"], seconds=6)

    def nearby(s):
        return next((e for e in s["enemies"] if e["life"] == "ActorAlive" and e["emerged"]
                     and dist(e["position"], s["player"]["feet"]) < 4), None)

    target = nearby(client.wait(nearby, seconds=90))
    client.input(90, aim_entity=target["entity"], label="Track nearby zombie")
    before = client.state()["firing"]
    client.send([{"op": "input", "ticks": 62, "held": ["fire"], "aim_entity": target["entity"]},
                 {"op": "input", "ticks": 1, "held": [], "aim_entity": target["entity"]}],
                label="Charge and release Wind Staff")
    after = client.state()["firing"]
    if after["shots"] != before["shots"] + 1 or after["magazine"] != before["magazine"] - 6:
        raise ValidationFailure(f"Wind Staff did not fire a fully charged shot: {after}")
    starts = {}
    staff_peak = 0.0
    motion = None

    def orbiting(state):
        nonlocal motion, staff_peak
        staff_peak = max(staff_peak, peak(state, "wpn_airstaff_fire_plr_last"))
        for body in state["ragdolls"]:
            if not body["vortex"]:
                continue
            x, y, z = body["centroid"]
            cx, _, cz = body["axis"]
            angle = atan2(z - cz, x - cx)
            height, start = starts.setdefault(body["owner"], (y, angle))
            turn = abs((angle - start + pi) % (2 * pi) - pi)
            if y - height > 0.5 and turn > pi / 2:
                motion = y - height, turn
                return True
        return False

    client.wait(orbiting, seconds=11)
    return staff_peak, *motion
