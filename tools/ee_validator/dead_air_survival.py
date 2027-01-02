"""Assisted Station 09 survival checks, using live interactions and damage receipts."""
import json
import math

from dead_air_armory import _face, power_on
from perks import _purchase
from range_tests import _events, _require, _stage
from routes import capture, shoot_at

RIPTIDE = "weapon.riptide_zm"


def _one(rows, field, value):
    matches = [r for r in rows if r[field] == value]
    _require(len(matches) == 1, f"Expected one {field}={value}, found {matches}")
    return matches[0]


def _use(client, before, aim, ticks, label):
    _require(before["player"]["grounded"], f"Cannot reach {label} from grounded stance")
    client.input(ticks, ["interact"], aim=aim, label=label)
    client.input(3, aim=aim, label="Release interact")
    after = client.state()
    _require(after["interaction"]["accepted"] == before["interaction"]["accepted"] + 1,
             f"Expected one accepted interaction for {label}: {after['interaction']}")
    return after


def _doors(client):
    gates = client.state()["bulkheads"]
    _require(len(gates) == 4 and all(d["blocked"] and not d["open"] for d in gates),
             f"Expected four initially solid shortcuts: {gates}")
    result = []
    for gate in sorted(gates, key=lambda d: d["id"]):
        x, y, z = gate["position"]
        dx, _, dz = gate["normal"]
        aim = [x, y + 1.25, z]
        before = _face(client, [x + 1.3 * dx, y + .06, z + 1.3 * dz], aim)
        _use(client, before, aim, 40, gate["id"])

        def row(s):
            return _one(s["bulkheads"], "id", gate["id"])

        after = client.wait(lambda s: row(s)["progress"] >= .999 and not row(s)["blocked"], seconds=4)
        spent = before["round"]["points"] - after["round"]["points"]
        price = 750 if gate["id"].endswith("_gates") else 500
        _require(row(after)["open"] and spent == gate["price"] == price,
                 f"Failed to open and charge for {gate['id']}: {row(after)}, spent {spent}")
        result.append(dict(gate=row(after), spent=spent))
    return result


def _perks(client):
    # Equip before purchasing. A range loadout replaces the entire inventory.
    client.send(dict(op="loadout", active=RIPTIDE), label="Equip an unmodified Riptide")
    client.wait(lambda s: s["firing"]["weapon"] == RIPTIDE and s["firing"]["ready"], seconds=10)
    purchases = {}
    for perk, price in [("perk.shortwave", 2250), ("perk.safe_harbor", 2500),
                        ("perk.brass_catcher", 2000)]:
        state = client.state()
        machine = _one(state["frequencies"]["machines"], "id", perk)
        site = _one(state["perk_machines"], "perk", perk)
        _require(machine["online"] and machine["mesh"] and not machine["owned"]
                 and site["enabled"] and machine["price"] == price, f"Unusable cabinet: {machine}")
        x, y, z = machine["position"]
        ax, _, az = machine["button"]
        distance = math.hypot(ax - x, az - z)
        feet = [x + 2.1 * (ax - x) / distance, y + .06, z + 2.1 * (az - z) / distance]
        before = _face(client, feet, machine["button"])
        frame = capture(client, perk.replace("perk.", "cabinet-"))
        bought = _purchase(client, dict(site, seconds=.25), before, perk, price)
        client.input(270, label=f"Finish drinking {perk} and bring the Riptide back up")
        after = client.wait(lambda s: perk in s["player"]["perks"] and s["firing"]["ready"],
                            seconds=9)
        _require(_one(after["frequencies"]["machines"], "id", perk)["owned"],
                 f"Cabinet disagrees with inventory after buying {perk}")
        purchases[perk] = dict(bought, capture=frame)
    effects = after["frequencies"]
    for field, scale in [("interval_scale", .8), ("hip_spread_scale", .58), ("reload_scale", .85)]:
        _require(math.isclose(effects[field], scale, abs_tol=1e-5), f"{field}: {effects[field]}")
    _require(all(effects[k] for k in ["explosive_protection", "fall_protection", "reload_pulse"]),
             f"Safe Harbor protections missing: {effects}")
    return dict(purchases=purchases, effects=effects)


def _craft(client, kind):
    def bench(s):
        return _one(s["fabrication"]["benches"], "kind", kind)

    state = client.state()
    parts = [p for p in state["fabrication"]["parts"] if p["kind"] == kind]
    _require(sorted(p["index"] for p in parts) == [0, 1, 2] and not bench(state)["built"],
             f"Invalid {kind} recipe: {parts}")
    for part in sorted(parts, key=lambda p: p["index"]):
        x, y, z = part["position"]
        # Side rails face across the deck. Bow and stern rails face down it.
        if abs(x) > 53:
            x -= math.copysign(1.1, x)
        else:
            z -= math.copysign(1.1, z)
        before = _face(client, [x, y - 1.27 + .06, z], part["position"])
        _require(before["interaction"]["target"] == part["entity"], f"Lost focus on {part}")
        state = _use(client, before, part["position"], 20, part["prompt"])
        _require(bench(state)["collected"] == part["index"] + 1 and
                 all(p["entity"] != part["entity"] for p in state["fabrication"]["parts"]),
                 f"Part did not advance the recipe: {part}")
    site = bench(state)
    x, _, z = site["position"]
    # Preserve the close-up at the use point below for before/after checks.
    # This wider shot also includes the lamp, drawer pulls and full jig.
    _face(client, [x - .06, .06, z + 1.39], [x - .06, 1.3, z - .08])
    full = capture(client, f"workshop-{kind}")
    before = _face(client, [x, .06, z + 1.1], site["position"])
    _require(before["interaction"]["target"] == site["entity"], f"Lost focus on {site}")
    frame = capture(client, f"bench-{kind}")
    after = _use(client, before, site["position"], 50, site["prompt"])
    _require(bench(after)["built"] and bench(after)["deployed_round"] is None,
             f"Failed to assemble {kind}: {bench(after)}")
    return dict(parts=parts, bench=bench(after), capture=frame, workshop=full)


def _target(client, point):
    entity, = _stage(client, [point])
    state = client.wait(lambda s: any(e["entity"] == entity and e["skeletal_ready"]
                                      and e["visible"] and e["life"] == "ActorAlive"
                                      for e in s["enemies"]), seconds=15)
    return _one(state["enemies"], "entity", entity)


def _shoot(client):
    _face(client, [0., .06, 14.], [0., 1.5, 8.])
    victim = _target(client, [0., .04, 8.])
    before = client.state()
    for _ in range(3):
        shoot_at(client, victim["entity"], shots=1, head=True, label="Aim down sights at the head")
        events = _events(before, client.state(), [victim])
        if any(e["kind"] == "kill" for e in events):
            break
    _require(any(e["kind"] == "hit" and e["source"] == RIPTIDE and e["lethal"]
                 and e["category"] == "bullet" and e["attacker"] == before["player"]["entity"]
                 and e["region"] in ("head", "helmet") for e in events),
             f"No credited Riptide head kill: {events}")
    return events


def _drop(client, name, duration):
    key = "powerup." + name
    before = client.state()["salvage"]
    client.send(dict(op="powerup_choice", id=key), label=f"Choose {key} for next eligible kill")
    events = _shoot(client)
    state = client.wait(lambda s: any(p["id"] == key and p["rendered"]
                                      for p in s["salvage"]["pickups"]), seconds=4)
    drop = _one(state["salvage"]["pickups"], "id", key)
    _require(drop["remaining"] > 0 and state["salvage"]["spawned"] == before["spawned"] + 1
             and state["salvage"]["round_count"] == before["round_count"] + 1,
             f"Wrong drop or budget after {key}: {state['salvage']}")
    _stage(client, [])
    x, y, z = drop["position"]
    _face(client, [x, y - 1.016 + .06, z + 2.7], drop["position"])
    frame = capture(client, "drop-" + name)
    client.send(dict(op="teleport", feet=[x, y - 1.016 + .06, z + .55]), label=f"Collect {key}")
    state = client.wait(lambda s: s["salvage"]["collected"][key] > before["collected"][key],
                        seconds=3)
    after = state["salvage"]
    _require(after["collected"][key] == before["collected"][key] + 1
             and all(p["id"] != key for p in after["pickups"])
             and duration - 2 < after["active"][key] <= duration,
             f"Pickup did not activate exactly once for {duration}s: {after}")
    return dict(kill=events, pickup=drop, capture=frame, active=after["active"][key])


def _drops(client):
    before = _face(client, [0., .06, 14.], [0., 1., 8.])
    gun = before["firing"]
    _require(gun["weapon"] == RIPTIDE and math.isclose(gun["interval"], .065 * .8, abs_tol=1e-5),
             f"Shortwave fire interval disagrees with the equipped rifle: {gun}")
    # Give Brass Catcher room to return a quarter magazine to reserve.
    client.input(40, ["fire"], label="Expend a third of a magazine")
    client.input(15)
    client.input(2, ["reload"], label="Reload normally")
    loaded = client.wait(lambda s: s["firing"]["ready"] and s["firing"]["magazine"] == 36,
                         seconds=8)
    reserve = loaded["firing"]["reserve"]
    _require(gun["reserve"] - reserve >= 9, "Expected a normal reload to consume reserve rounds")

    results = {}
    for key, seconds in [("headline", 25), ("hot_feed", 12), ("static_field", 14)]:
        results[key] = _drop(client, key, seconds)
    active = client.state()
    effects = active["salvage"]
    _require(effects["bounty_points"] - before["salvage"]["bounty_points"] == 300,
             f"Expected Headline to reward two kills: {effects}")
    _require(effects["rounds_supplied"] > before["salvage"]["rounds_supplied"]
             and active["firing"]["magazine"] == 36, f"Hot Feed failed to replenish: {effects}")
    returned = active["frequencies"]["ammunition_returned"] - before["frequencies"]["ammunition_returned"]
    _require(returned == 9 and active["firing"]["reserve"] == reserve + returned,
             f"Brass Catcher did not refund the third head kill: {active['firing']}")

    # The first field pulse may be lethal before a skeletal rig is visible.
    entity, = _stage(client, [[0., .04, 12.]])
    hit = client.wait(lambda s: s["salvage"]["zaps"] > effects["zaps"], seconds=5)
    bolts = _events(active, hit, [dict(entity=entity)])
    _require(any(e["kind"] == "hit" and e["source"] == "powerup.static_field"
                 and e["amount"] > 0 for e in bolts), f"No Static Field damage: {bolts}")
    _stage(client, [])
    return dict(pickups=results, effects=hit["salvage"], bolts=bolts, reserve_returned=returned)


def _heal(client):
    # Exercise Lifeline before buying Safe Harbor. One ordinary frag at full
    # health is nonlethal, even at the center of the blast.
    before = client.state()
    player = before["player"]
    _require(player["health"] == player["max_health"] > 75 and not player["perks"],
             f"Expected an unmodified, healthy player: {player}")

    def protect(god):
        client.send(dict(op="assist", god=god, points=client.state()["round"]["points"],
                         ammo=False, doors=False), label="Toggle damage for the Lifeline trial")

    protect(False)
    try:
        # The hit event stream covers actors. For the player use the health
        # sample on the input receipt, before ordinary regeneration starts.
        blast = client.input(250, ["lethal"],
                             label="Allow one stock frag to detonate beside Lifeline")["after"]
        healed = client.wait(lambda s: any(d["kind"] == "lifeline" and d["healed"] >= 18
                                           for d in s["fabrication"]["devices"]), seconds=3)
    finally:
        protect(True)
    device = _one(healed["fabrication"]["devices"], "kind", "lifeline")
    hurt = blast["player"]["health"]
    # A heal can coincide with the frag tick. The stock self-damage cap is 75.
    _require(not healed["control"]["god"] and 0 < hurt <= healed["player"]["health"] < player["health"]
             and healed["player"]["health"] == player["health"] - 75 + device["healed"],
             f"Lifeline healing disagrees with player health: {blast}, {device}, {healed['player']}")
    return dict(tick=blast["tick"], before=player["health"], hurt=hurt,
                health=healed["player"]["health"], restored=device["healed"])


def _deploy(client):
    _face(client, [0., .06, 14.], [0., .4, 11.])
    victim = _target(client, [0., .04, 9.5])
    before = client.state()
    client.input(2, ["buildable"], label="Deploy Deck Shaker")
    hit = client.wait(lambda s: any(d["kind"] == "shaker" and d["hits"] > 0
                                   for d in s["fabrication"]["devices"]), seconds=5)
    hits = _events(before, hit, [victim])
    _require(any(h["kind"] == "hit" and h["source"] == "trap.deck_shaker"
                 and h["amount"] > 0 for h in hits), f"Missing Deck Shaker impact: {hits}")
    _face(client, [2., .06, 14.], [2., .4, 11.])
    client.input(2, ["drone"], label="Deploy Lifeline")
    running = client.wait(lambda s: any(d["kind"] == "lifeline" and d["pulses"] >= 2
                                       for d in s["fabrication"]["devices"]), seconds=4)
    recovery = _heal(client)
    devices = running["fabrication"]["devices"]
    detail = {}
    for kind, x in [("shaker", 0.), ("lifeline", 2.)]:
        device = _one(devices, "kind", kind)
        bench = _one(running["fabrication"]["benches"], "kind", kind)
        _require(bench["deployed_round"] == running["round"]["number"]
                 and math.dist(device["position"], [x, 0., 12.65]) < .14
                 and 0 < device["remaining"] <= 18, f"Unexpected placement for {kind}: {device}")
        aim = [x + .05, .41, 12.65]
        _face(client, [x + .42, .06, 13.74], aim)
        client.input(26, ["crouch"], aim=aim, label=f"Inspect the running {kind} at deck level")
        _require(any(d["kind"] == kind for d in client.state()["fabrication"]["devices"]),
                 f"{kind} expired before close-up")
        detail[kind] = capture(client, f"machine-{kind}")
        client.input(24, aim=aim, label="Release crouch")
    _face(client, [1., .06, 16.], [1., .6, 12.65])
    frame = capture(client, "survival-devices")
    client.wait(lambda s: not s["fabrication"]["devices"], seconds=20)
    for key in ["buildable", "drone"]:
        client.input(2, [key], label="Attempt a second deployment this round")
        client.input(4)
        _require(not client.state()["fabrication"]["devices"], f"Reused {key} before recharge")
    return dict(devices=devices, hits=hits, healing=recovery, capture=frame,
                detail=detail, repeat_blocked=True)


def _reload_pulse(client):
    # Keep this last. A lethal discharge can itself earn an unselected powerup.
    _stage(client, [])
    _face(client, [0., .06, 14.], [0., 1., 8.])
    client.input(40, ["fire"], label="Discharge the Riptide before staging a target")
    client.input(15)
    victim = _target(client, [0., .04, 12.6])
    before = client.state()
    magazine = before["firing"]["magazine"]
    _require(0 < magazine <= 27, f"Invalid magazine for Safe Harbor check: {magazine}")
    client.input(2, ["reload"], label="Trigger Safe Harbor beside a live target")
    after = client.wait(lambda s: s["firing"]["ready"] and s["firing"]["magazine"] == 36,
                        seconds=8)
    events = _events(before, after, [victim])
    expected = 560 - 530 * magazine / 36
    _require(any(e["kind"] == "hit" and e["source"] == "perk.safe_harbor"
                 and e["category"] == "lightning" and abs(e["base_amount"] - expected) <= .51
                 for e in events), f"Unexpected Safe Harbor discharge: {events}")
    return dict(magazine=magazine, events=events)


def validate(client):
    state = client.state()
    _require(state["map"] == "deadair" and state["speed"] == 1, "Use Dead Air at 1x")
    path = client.report / "dead-air-survival.json"
    report = dict(session=client.session, closed=False,
                  assisted=["teleports", "god mode except during healing check", "points", "frozen round and enemies",
                            "target spawning", "loadout", "next eligible powerup selection"])
    client.send(dict(op="assist", god=True, points=100000, ammo=False, doors=False))
    try:
        report["power"] = power_on(client)
        report["bulkheads"] = _doors(client)
        report["craft"] = {kind: _craft(client, kind) for kind in ("shaker", "lifeline")}
        report["deployment"] = _deploy(client)
        report["perks"] = _perks(client)
        report["drops"] = _drops(client)
        # Do not let a lingering Static Field bolt steal the reload pulse's kill.
        client.wait(lambda s: not any(s["salvage"]["active"].values()), seconds=26)
        report["perks"]["discharge"] = _reload_pulse(client)
    finally:
        try:
            result = client.send(dict(op="range", targets=[], close=True), label="Close Dead Air range")
            report["closed"] = result["after"].get("closed") is True
        finally:
            path.write_text(json.dumps(report, indent=2), encoding="utf8")
    _require(report["closed"], "Survival range remained open")
    return dict(shortcuts=4, perks=3, drops=3, buildables=2, closed=True,
                assisted=report["assisted"], report=path.name)
