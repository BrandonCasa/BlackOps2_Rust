"""Focused, assisted perk comparisons. Only gameplay inputs buy and exercise perks."""
import json
import math
from pathlib import Path

from client import ValidationFailure
from map_run import MapRun
from preparation import stage_near
from routes import capture, distance
from weapons import _exercise


AK = "weapon.ak74u_zm"
SECONDARY = "weapon.870mcs_zm"
THIRD = "weapon.m14_zm"
PRICES = {"speed_cola": 3000, "double_tap": 2000, "juggernog": 2500,
          "stamin_up": 2000, "mule_kick": 4000}
PLAN = {
    "origins": ("speed_cola", "juggernog", "stamin_up", "mule_kick"),
    "tranzit": ("speed_cola", "double_tap", "juggernog", "stamin_up"),
    "dierise": ("speed_cola", "double_tap", "juggernog", "mule_kick"),
    "buried": ("speed_cola", "double_tap", "juggernog", "stamin_up"),
}
check = MapRun.check


def _coverage(level, assets):
    root = Path(assets) if level == "origins" else Path(assets) / "levels" / level
    catalog = json.loads((root / "game.json").read_text(encoding="utf-8"))["content"]["perks"]
    prices = {p["id"]: p["price"] for p in catalog}
    tested = {"perk." + name for name in PLAN[level]}
    for name in PLAN[level]:
        check(prices.get("perk." + name) == PRICES[name], f"Missing or mispriced perk on {level}: {name}")
    skipped = {
        "juggernog_lethal_threshold": "Protection restored after the first nonlethal damage observation",
        "speed_cola_other_reloads": "Only a partial magazine reload on the AK-74u is timed",
    }
    for perk in sorted(prices.keys() - tested):
        skipped[perk] = ("Random Wunderfizz reward, no dedicated machine on Origins"
                         if level == "origins" and perk != "perk.quick_revive"
                         else "Outside this four-slot comparison")
    if level == "origins":
        skipped["perk.double_tap"] = "No dedicated machine, no Wunderfizz roll or 30000-point challenge claim"
        skipped["juggernog_panzer_fire"] = "No controlled Panzer encounter at the checkpoint"
    if level == "tranzit":
        skipped["juggernog_lava"] = "The damage check does not stage a lava pit"
        skipped["speed_cola_bus_repairs"] = "The power and perk route does not board a damaged bus"
    if "mule_kick" in PLAN[level]:
        skipped["mule_kick_slot_loss"] = "The player stays standing after the wall purchase"
    if "double_tap" in PLAN[level]:
        skipped["double_tap_extra_projectiles"] = "Cadence and ammunition measured without a target"
    if "stamin_up" in PLAN[level]:
        skipped["stamin_up_exhaustion"] = "Short sprint measures speed and stamina consumption only"
    return skipped


def _gun(client, report, name, *, fast=False, double=False):
    # The first automatic interval is 80 ms (60 ms with Double Tap). Speed
    # Cola halves both the 1.5 s magazine transfer and the 2.1 s ready time.
    interval = 4 if double else 5
    transfer, reload_ticks = (45, 63) if fast else (90, 126)
    start = client.state()["firing"]
    check(start["weapon"] == AK and start["ready"] and start["magazine"] == 20
          and start["reserve"] >= 2, f"Unusable AK-74u before {name}: {start}")
    row = dict(weapon=AK, samples=[], errors=[])
    report["guns"][name] = row
    steps = []

    def add(stage, ticks, held, shots, ready, magazine, reserve):
        wanted = dict(weapon=AK, shots=start["shots"] + shots, ready=ready,
                      magazine=magazine, reserve=start["reserve"] - reserve)
        steps.append((stage, dict(op="input", ticks=ticks, held=held), wanted))

    add("press", 1, ["fire"], 1, False, 19, 0)
    add("before second shot", interval - 1, ["fire"], 1, False, 19, 0)
    add("second shot", 1, ["fire"], 2, False, 18, 0)
    add("release", 8, [], 2, True, 18, 0)
    add("reload", 1, ["reload"], 2, False, 18, 0)
    add("before transfer", transfer - 1, [], 2, False, 18, 0)
    add("transfer", 1, [], 2, False, 20, 2)
    add("still reloading", reload_ticks - transfer - 1, [], 2, False, 20, 2)
    add("ready", 1, [], 2, True, 20, 2)
    _exercise(client, row, steps)
    check(not row["errors"], f"{name} AK-74u: " + ", ".join(row["errors"]))
    ticks = [sample["tick"] for sample in row["samples"]]
    row.update(shot_interval_ticks=ticks[2] - ticks[0], transfer_ticks=ticks[6] - ticks[4],
               reload_ticks=ticks[-1] - ticks[4])


def _stage(client, run, site):
    aim = site.get("aim", site["position"])
    if run:
        return run.stage(site["position"], aim=aim, entity=site["entity"], reach=site["reach"])
    return stage_near(client, site, site.get("perk", THIRD), view=aim, focus=True, radii=(1., 1.5, 1.9))


def _purchase(client, site, before, name, price):
    check(before["interaction"]["target"] == site["entity"], f"Lost focus on {name}")
    held = math.ceil(60 * site.get("seconds", 0)) + 6
    client.send([dict(op="input", ticks=held, held=["interact"], aim=site.get("aim", site["position"])),
                 dict(op="input", ticks=2)], label=f"Buy {name} with ordinary interaction")
    after = client.state()
    spent = before["round"]["points"] - after["round"]["points"]
    accepted = before["interaction"]["accepted"] + 1
    events = [e for e in after["evidence"]["events"] if e["kind"] == "interaction"
              and e["sequence"] > before["evidence"]["sequence"] and e["session"] == client.session]
    check(after["interaction"]["accepted"] == accepted and len(events) == 1
          and events[0]["data"]["target"] == site["entity"] and events[0]["data"]["accepted"] == accepted,
          f"Expected one accepted {name} interaction, got {events} and {after['interaction']}")
    check(spent == price, f"Expected {price} points for {name}, spent {spent}")
    return dict(entity=site["entity"], tick=events[0]["tick"], spent=spent, balance=after["round"]["points"])


def _drink(client, run, name, purchases):
    perk = "perk." + name
    if run and run.level == "dierise":
        from dierise import _machine
        site = _machine(run, perk)
        before = run.state()
    else:
        site = next((m for m in client.state()["perk_machines"] if m["perk"] == perk and m["enabled"]), None)
        check(site, f"No powered machine for {perk}")
        before = _stage(client, run, site)
    owned = set(before["player"]["perks"])
    check(perk not in owned, f"Already owned {perk} before purchase")
    purchases[perk] = _purchase(client, site, before, perk, PRICES[name])
    # Activation precedes the end of bottle lowering and weapon re-equip.
    client.input(270, label=f"Finish drinking {perk} and return to the AK-74u")
    state = client.state()
    check(set(state["player"]["perks"]) == owned | {perk}, f"Unexpected ownership after {perk}")
    check(state["firing"]["ready"] and state["player"]["weapon"] == AK, f"Weapon unavailable after {perk}")
    return state


def _lane(client, player, minimum=2., avoid=()):
    # Probe the actual grounded capsule. Adding even 1 cm can move an
    # already-grounded spawn beyond the 2.54 cm support query on Die Rise.
    x, y, z = player["feet"]
    def probe(rows):
        return client.rpc("origins/validator/jump_probes", rows, timeout=15)["results"]

    def starts():
        yield [player["feet"]]
        # The Die Rise starter spawns beside a short sloping section. Search
        # nearby supported, clear floors in the same playable area.
        for distances in ((1., 2., 3., 4.), (5., 6., 7., 8.)):
            points = [[x + r * math.cos(i * math.pi / 8), y + .4,
                       z + r * math.sin(i * math.pi / 8)] for r in distances for i in range(16)]
            floors = probe([dict(feet=p, aim=p, velocity=[0, 0, 0], include_tank=True) for p in points])
            valid = [p["feet"] for p in floors if p["landed"] is not None and p["clear"]
                     and p["playable"] and abs(p["feet"][1] - y) < 1.]
            for i in range(0, len(valid), 4):
                yield valid[i:i + 4]

    best, longest = None, 0.
    for group in starts():
        ticks = 26 if minimum <= 2.5 else 60
        candidates = [dict(feet=[sx, sy, sz], velocity=[0, 0, 0], runup_ticks=ticks, include_tank=True,
                           aim=[sx + 12 * math.cos(i * math.pi / 8), sy + player["eye"][1] - y,
                                sz + 12 * math.sin(i * math.pi / 8)])
                      for sx, sy, sz in group for i in range(16)]
        for candidate, result in zip(candidates, probe(candidates)):
            sx, sy, sz = candidate["feet"]
            ax, _, az = candidate["aim"]
            for p in result["runup"]:
                px, py, pz = p["feet"]
                if (not p["grounded"] or abs(py - sy) >= .05
                        or any(distance(p["feet"], point) < 2. for point in avoid)
                        or abs((px - sx) * (az - sz) - (pz - sz) * (ax - sx)) > .03 * 12):
                    break
                travel = math.hypot(px - sx, pz - sz)
                if travel > longest:
                    best, longest = candidate, travel
        if longest >= minimum:
            break
    if best and longest >= minimum:
        return best["feet"], best["aim"]
    raise ValidationFailure(f"No {minimum} m level lane at {player['feet']}, longest was {longest:.3f} m")


def level_ground(player):
    return (player["grounded"] and player.get("platform") is None and not player.get("goo_contact")
            and not player.get("muddy") and not player.get("slick")
            and abs(player.get("terrain_scale", 1.) - 1.) < .001)


def _sprint(client, lane, boosted):
    feet, aim = lane
    client.send(dict(op="teleport", feet=[feet[0], feet[1] + .0254, feet[2]]),
                label="Stage at the same supported sprint start")
    client.input(125, aim=aim, label="Face along the sprint lane")
    first = client.next_id
    move = dict(op="input", ticks=18, held=["forward", "sprint"], aim=aim)
    client.send([dict(op="input", ticks=1), move, dict(op="input", ticks=12)],
                label="Sprint on level ground and release")
    samples = client.receipts(first, 2)
    check(all(s["phase"] == "executed" and (s.get("after") or {}).get("player")
              and s["after"]["weapon"] == AK for s in samples), "Missing fixed-tick AK sprint observations")
    start, end = (s["after"] for s in samples)
    a, b = start["player"], end["player"]
    check(end["tick"] - start["tick"] == 18 and level_ground(a) and level_ground(b)
          and not a["sprinting"] and b["sprinting"], f"Invalid sprint window: {start} -> {end}")
    check(distance(a["feet"], feet) < .1 and distance(a["feet"], b["feet"]) > 1.25,
          f"Obstructed sprint at {a['feet']} -> {b['feet']}")
    speed = math.hypot(b["velocity"][0], b["velocity"][2])
    expected = 7.239 * (1.07 if boosted else 1.)
    check(abs(speed - expected) < .05, f"Expected sprint speed {expected:.3f}, got {speed:.3f}")
    capacity = 8. if boosted else 4.
    check(abs(a["sprint_remaining"] - capacity) < .01 and abs(b["sprint_remaining"] - capacity + .3) < .01,
          f"Expected {capacity}s of stamina and 0.3s consumed: {a} -> {b}")
    return dict(tick=end["tick"], speed=speed, from_feet=a["feet"], to_feet=b["feet"],
                start_seconds=a["sprint_remaining"], remaining_seconds=b["sprint_remaining"])


def _recover(client, run):
    def attackers(state):
        return [e for e in state["enemies"] if e["life"] == "ActorAlive" and e["emerged"]
                and e["generator"] is None]

    state = client.wait(attackers, seconds=60)
    enemy = min(attackers(state), key=lambda e: math.dist(e["position"], state["player"]["feet"]))
    if math.dist(enemy["position"], state["player"]["feet"]) > 1.5:
        if run:
            run.stage(enemy["position"])
        else:
            stage_near(client, enemy, "live zombie", radii=(1., 1.4, 1.8))
    speed = int(state["speed"])

    def protect(god):
        points = client.state()["round"]["points"]
        client.send(dict(op="assist", god=god, ammo=False, points=points, doors=False),
                    label="Block further damage" if god else "Allow ordinary player damage")

    if speed != 1:
        client.send(dict(op="speed", value=1), label="Observe damage before regeneration")
    try:
        protect(False)
        try:
            hurt = client.wait(lambda s: s["player"]["health"] < 250, seconds=25)
            player = hurt["player"]
            check(not hurt["control"]["god"] and player["max_health"] == 250
                  and player["life"] == "Standing" and 0 < player["health"] < 250,
                  f"Expected nonlethal damage under Juggernog, got {player}")
        finally:
            # Protection only filters new incoming impacts. It does not heal.
            protect(True)
    finally:
        if speed != 1:
            client.send(dict(op="speed", value=speed), label="Restore launch speed after damage")
    full = client.wait(lambda s: s["player"]["health"] == 250, seconds=10)
    check(full["player"]["life"] == "Standing" and full["player"]["health"] == full["player"]["max_health"] == 250
          and full["player"]["entity"] == player["entity"]
          and full["control"]["tick"] > hurt["control"]["tick"], "No recovery on the original player")
    return dict(damaged=player["health"], damage_tick=hurt["control"]["tick"],
                recovered=full["player"]["health"], recovered_by_tick=full["control"]["tick"])


def _third_slot(client, run, report):
    site = next((w for w in client.state()["wall_buys"] if w["weapon"] == THIRD and w["enabled"]), None)
    check(site and site["price"] == 500, "Expected a 500-point M14 wall weapon")
    before = _stage(client, run, site)
    slots = {w["slot"]: w["id"] for w in before["player"]["inventory"]}
    check(slots == {0: SECONDARY, 1: AK}, f"Expected both original weapon slots, got {slots}")
    report["purchases"][THIRD] = _purchase(client, site, before, THIRD, 500)
    active = client.wait(lambda s: s["player"]["weapon"] == THIRD and s["firing"]["ready"], seconds=8)
    inventory = active["player"]["inventory"]
    check({w["slot"]: w["id"] for w in inventory} == {**slots, 2: THIRD},
          f"Mule Kick failed to preserve both original weapons: {inventory}")
    for action, weapon in (("weapon_one", SECONDARY), ("weapon_three", THIRD)):
        client.input(1, [action], label=f"Select {weapon} by slot")
        active = client.wait(lambda s: s["player"]["weapon"] == weapon and s["firing"]["ready"], seconds=8)
    start = active["firing"]
    shot = client.input(1, ["fire"], label="Fire the third weapon")["after"]["firing"]
    check(shot["weapon"] == THIRD and shot["shots"] == start["shots"] + 1
          and shot["magazine"] == start["magazine"] - 1, f"No third-slot shot: {shot}")
    return dict(inventory=inventory, magazine_after_shot=shot["magazine"])


def _setup(client, level, report):
    run = None
    if level == "origins":
        report["assisted"].append("Upgrades checkpoint: round 9, powered generators, quest progress, "
                                  "refilled upgraded M14, no perks")
        client.send(dict(op="assist", god=True, points=100000, ammo=False, doors=True),
                    label="Assist with protection, points and doors")
        client.send(dict(op="start_at", stage="upgrades"), label="Assisted powered generators checkpoint")
        client.input(60, label="Settle at spawn")
    else:
        report["assisted"].append("Starting ammunition refill")
        run = MapRun(client, level, "maxis")
    player = client.state()["player"]
    check(player["perks"] == [] and player["health"] == player["max_health"] == 100,
          f"Expected a healthy player without perks: {player}")
    report["baseline"] = dict(perks=player["perks"], health=player["health"], max_health=player["max_health"])
    lane = _lane(client, player) if "stamin_up" in PLAN[level] else None
    if run:
        if level == "tranzit":
            run.build("powerswitch", take=False)
        run.power()
    client.send(dict(op="loadout", active=AK, secondary=SECONDARY),
                label="Equip two assisted weapons with finite starting ammunition")
    ready = client.wait(lambda s: s["player"]["weapon"] == AK and s["firing"]["ready"], seconds=8)
    check(ready["player"]["perks"] == [], "Baseline acquired a perk during setup")
    _gun(client, report, "baseline")
    if lane:
        report["sprint_baseline"] = _sprint(client, lane, False)
    return run, lane


def perks(client, map_name, assets):
    report = dict(map=map_name, session=client.session, status="failed", guns={}, purchases={},
                  assisted=["Protection except during the damage check", "100000 points", "Open doors",
                            "Collision-checked teleport", "AK-74u and Remington loadout",
                            "1x speed during the damage check"])
    path = client.report / "perks.json"
    try:
        report["untested"] = _coverage(map_name, assets)
        run, lane = _setup(client, map_name, report)
        for name in PLAN[map_name]:
            state = _drink(client, run, name, report["purchases"])
            if name in ("speed_cola", "double_tap"):
                _gun(client, report, name, fast=True, double=name == "double_tap")
            elif name == "juggernog":
                player = state["player"]
                check(player["max_health"] == 250, f"Juggernog health cap is {player['max_health']}")
                client.wait(lambda s: s["player"]["health"] == 250, seconds=8)
                report["juggernog"] = _recover(client, run)
            elif name == "stamin_up":
                report[name] = _sprint(client, lane, True)
            elif name == "mule_kick":
                report[name] = _third_slot(client, run, report)
        final = client.state()
        check(set(final["player"]["perks"]) == {"perk." + name for name in PLAN[map_name]},
              "The four purchased perks did not persist")
        report["capture"] = capture(client, map_name + "_perks")
        report["status"] = "passed"
    except Exception as exc:
        report["error"] = str(exc)
        raise
    finally:
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    return dict(status=report["status"], report=str(path), purchases=report["purchases"],
                assisted=report["assisted"], untested=report["untested"])
