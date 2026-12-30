"""Scripted live zombie range. Only loadouts, positioning and spawning are assisted."""
import json
import math
from pathlib import Path
import struct

from client import ValidationFailure
from weapons import Blocked, HEAT, _cases, _read, _roster, _ticks


class Miss(ValidationFailure):
    """A real shot missed its requested region. Preserve it and allow a bounded retry."""


REGIONS = ("none helmet head neck upper_torso mid_torso lower_torso right_upper_arm "
           "left_upper_arm right_lower_arm left_lower_arm right_hand left_hand "
           "right_upper_leg left_upper_leg right_lower_leg left_lower_leg right_foot "
           "left_foot gun shield").split()
BODY = {"upper_torso", "mid_torso", "lower_torso", "torso"}
HEAD = {"head", "helmet"}


def _f32(value):
    return struct.unpack("f", struct.pack("f", value))[0]


def _health(profile, number):
    health = profile["health_start"]
    for n in range(2, min(number, 255) + 1):
        delta = (int(health * profile["health_multiplier"]) if n >= profile["exponential_round"]
                 else profile["health_increase"])
        if health + delta > 2**31 - 1:
            break
        health += delta
    return health


def _scaled(start, end, distance, near, far):
    near, far = _f32(near), _f32(far)
    fraction = (_f32(_f32(_f32(distance) - near) / _f32(far - near)) if far > near else 0)
    return _f32(start + _f32((end - start) * min(1, max(0, fraction))))


def _damage(gun, region, distance, *, splash=False):
    """The game truncates ordinary damage before applying the location multiplier."""
    m = gun["mechanics"]
    if splash:
        raw = _scaled(*m["explosion_damage"], distance, 0, m["explosion_radius"])
    else:
        raw = int(_scaled(gun["damage"], m["minimum_damage"], distance, *m["damage_range"]))
    index = REGIONS.index("mid_torso" if region == "torso" else region)
    return max(1, int(raw * _f32(m["hit_multipliers"][index])))


def _source(case, gun):
    if case.get("left") and gun["dual_weapon"] != "weapon.m1911lh_upgraded_zm":
        return gun["dual_weapon"]
    return case.get("payload", case["weapon"])


def _plan(roster, guns, sources):
    rows = []
    for case in _cases(roster, guns):
        gun = guns.get(case["weapon"], {})
        payload = _source(case, gun)
        params = sources.get((payload or "").removeprefix("weapon."), {}).get("info", {})
        # Cone, field, delayed status and heat weapons don't use a head multiplier.
        if case["weapon"] in HEAT or gun.get("category") in ("fire", "lightning", "ice", "wind"):
            rows.append(dict(case, test="effect"))
            continue
        if params.get("forceBounce") == "1" and params.get("projImpactExplode") == "0":
            case["bounce"] = True
        for left in ([False, True] if gun.get("dual_weapon") else [False]):
            for test in ("body", "head"):
                rows.append(dict(case, test=test, left=left))
        m = gun.get("mechanics", {})
        if m.get("delivery") == "hitscan":
            near, far = m["damage_range"]
            if far > near and gun["damage"] != m["minimum_damage"]:
                rows.append(dict(case, test="falloff"))
        elif params.get("weaponClass") == "grenade" and params.get("forceBounce") != "1":
            arming = float(params.get("projectileActivateDist", 0)) * 0.0254
            if arming > 0:
                rows[-2]["dud"] = arming
                rows.append(dict(case, test="armed", arming=arming))
    # Finish the general direct-impact sweep before trying long shots or effects.
    order = dict(body=0, head=0, effect=1, armed=2, falloff=3)
    return sorted(rows, key=lambda r: order[r["test"]])


def _probes(client, candidates):
    results = []
    for start in range(0, len(candidates), 64):
        results.extend(client.rpc("origins/validator/jump_probes", candidates[start:start+64])["results"])
    if len(results) != len(candidates):
        raise Blocked("Incomplete collision probes")
    return results


def _lanes(client, player):
    """Seek a supported shooting lane using the map's collision and hazard queries."""
    x, y, z = player["feet"]
    layouts = []
    probes = []
    for i in range(16):
        angle = player["yaw"] + (-1 if i % 2 else 1) * ((i + 1) // 2) * math.tau / 16
        dx, dz = -math.sin(angle), -math.cos(angle)
        layouts.append((dx, dz))
        for radius, side in [(2.25, 0), (3.25, 0), (2.25, 0.85), (2.25, -0.85)]:
            point = [x + radius * dx - side * dz, y + 0.65, z + radius * dz + side * dx]
            probes.append(dict(feet=point, velocity=[0]*3, aim=point, view=player["eye"],
                               include_tank=True, bullet_view=True))
    floors = _probes(client, probes)
    options = []
    for i, direction in enumerate(layouts):
        def floor(probe):
            if (probe["landed"] is not None and probe["clear"] and probe["playable"]
                    and probe["view_clear"] and abs(probe["feet"][1] - y) < 0.4):
                return probe["feet"]
        front, rear, a, b = map(floor, floors[4*i:4*i+4])
        if not front or not 2 < math.dist(front, player["feet"]) < 2.6:
            continue
        if rear and (abs(rear[1] - front[1]) > 0.15 or math.dist(front, rear) < 0.72):
            rear = None
        side = next((p for p in (a, b) if p and math.dist(front, p) > 0.72), None)
        options.append(dict(front=front, rear=rear, side=side, direction=direction))
    if not options:
        raise Blocked("No supported, unobstructed short lane near the player")
    lane = max(options, key=lambda p: (bool(p["rear"]), bool(p["side"])))
    lane["anchor"] = player["feet"]
    # Long-distance targets may be suspended. Verify clearance of the actual
    # shot path and the target hull. Never move the player outside the map.
    paths = []
    for radius in (105, 64, 45, 31, 22, 16, 12, 9):
        for i in range(16):
            angle = math.tau * i / 16
            for height in (0.1, 3., 12.):
                point = [x + radius * math.cos(angle), y + height, z + radius * math.sin(angle)]
                paths.append(dict(feet=point, velocity=[0]*3, aim=point, view=player["eye"],
                                  include_tank=True, bullet_view=True, pose_only=True))
    lane["long"] = [candidate["feet"] for candidate, p in zip(paths, _probes(client, paths))
                    if p["view_clear"] and p["clear"]]
    return lane


def _layout(row, gun, lane, retry):
    m = gun["mechanics"]
    kind = row["test"]
    row["secondary"] = None
    if kind in ("falloff", "armed"):
        start = row.get("arming", m["damage_range"][0])
        candidates = [p for p in lane["long"] if math.dist(lane["anchor"], p) > start + 0.8]
        if not candidates:
            raise Blocked(f"No clear lane beyond {start:.2f} m")
        goal = start + 2 if kind == "armed" else sum(m["damage_range"]) / 2
        candidates.sort(key=lambda p: abs(math.dist(lane["anchor"], p) - goal))
        point = candidates[retry % len(candidates)]
    else:
        point = lane["front"]
    targets = [point]
    if kind == "body" and m["delivery"] == "hitscan" and m["pellets"] == 1:
        if lane["rear"]:
            targets.append(lane["rear"])
            row["secondary"] = "penetration" if m.get("penetration") is not None else "stop"
        else:
            row["unverified"] = "No collinear second target location"
    if kind in ("body", "armed") and m["delivery"] == "projectile":
        if row.get("bounce"):
            row["unverified"] = "Bounce trajectory and fuse after the direct impact"
        elif m["explosion_radius"] > 0:
            if kind == "armed":
                dx, _, dz = (a - b for a, b in zip(point, lane["anchor"]))
                scale = 0.85 / math.hypot(dx, dz)
                side = [point[0] - dz * scale, point[1], point[2] + dx * scale]
            else:
                side = lane["side"]
            if side and m["explosion_radius"] >= 1.2:
                targets.append(side)
                row["secondary"] = "dud" if "dud" in row else "splash"
            else:
                row["unverified"] = "No separated target within splash radius"
    return targets


def _require(condition, reason):
    if not condition:
        raise ValidationFailure(reason)


def _events(before, after, targets):
    session = before["session"]
    _require(after["session"] == session, "Session changed during the shot")
    start = before["evidence"]["sequence"]
    evidence = after["evidence"]
    events = [event for event in evidence["events"] if event["sequence"] > start]
    if (len(events) != evidence["sequence"] - start
            or any(e["sequence"] != start + i for i, e in enumerate(events, 1))):
        raise Blocked("Damage event history was truncated")
    ids = {t["entity"] for t in targets}
    return [dict(event["data"], tick=event["tick"], kind=event["kind"]) for event in events
            if event["session"] == session and event["kind"] in ("hit", "kill")
            and event["data"]["target"] in ids]


def _outcome(target, events, after, source, attacker):
    entity = target["entity"]
    hits = []
    deaths = []
    remaining = target["health"]
    for event in events:
        if event["target"] != entity:
            continue
        _require(event["attacker"] == attacker and event["source"] == source,
                 f"Unexpected attacker or source on target {entity}")
        if event["kind"] == "kill":
            deaths.append(event)
            continue
        _require(event["before"] == remaining and remaining > 0, "Broken pre-hit health chain")
        _require(event["amount"] > 0 and not event["insta_kill"], "No damage or Insta-Kill interference")
        remaining = max(0, remaining - event["amount"])
        _require(event["lethal"] == (remaining == 0), "Damage and lethal flag disagree")
        hits.append(event)
    _require(len(deaths) == int(remaining == 0), "Expected one death for each lethal impact")
    actor = next((a for a in after["enemies"] if a["entity"] == entity), None)
    if remaining:
        _require(actor and actor["health"] == remaining and actor["life"] == "ActorAlive",
                 f"Expected {remaining} health on surviving target {entity}")
    else:
        _require(not actor or actor["life"] != "ActorAlive", "Lethal hit left its target alive")
    return hits


def _effect(row, gun, hits, target):
    """Check map-scripted outcomes without treating their seed projectile as the full effect."""
    source = gun["id"]
    tier = row.get("charge", 1)
    last = hits[-1]
    _require(last["lethal"], "Expected the scripted effect to kill a first-round zombie")
    if source == "weapon.jetgun_zm":
        _require(last["category"] == "crush" and last["amount"] == last["before"] + 666,
                 "Missing Jet Gun grind")
    elif source in HEAT:
        base = 60 if row["upgraded"] else 40
        _require(len(hits) >= 2 and all(h["category"] == "environmental" for h in hits),
                 "Missing sustained Paralyzer damage")
        _require(int(base * 0.667) <= hits[0]["amount"] <= base * 1.5,
                 "Initial Paralyzer pulse outside its damage range")
    else:
        category = gun["category"]
        _require(last["category"] == category, "Unexpected staff element")
        basic = 3300 if row["upgraded"] else 2050
        if category == "ice":
            expected = target["health"] if tier > 1 else basic
            _require(last["delivery"] == "status" and last["amount"] == expected,
                     "Missing ice shatter damage")
        elif category == "wind":
            _require(last["amount"] == (last["before"] if tier > 1 else basic),
                     "Wind cone or vortex kill amount differs")
        elif category == "lightning":
            expected = {1:basic, 2:2500, 3:3500}[tier]
            _require(last["amount"] == expected, "Unexpected lightning damage")
        elif category == "fire":
            # Upgraded fire can disintegrate immediately, capped at current HP.
            maximum = {1:basic, 2:11500, 3:20000}[tier]
            _require((row["upgraded"] and last["amount"] == last["before"]) or
                     (last["delivery"] == "status" and maximum / 2 <= last["amount"] <= maximum),
                     "Missing delayed staff burn or disintegration")
        else:
            raise Blocked(f"Unsupported effect {source}")


def _verify(row, gun, targets, sample, after, profile):
    source = gun["id"]
    player = sample["player"]
    impacts = [_outcome(t, sample["events"], after, source, player["entity"]) for t in targets]
    hits = impacts[0]
    if not hits:
        raise Miss("No impact on the requested zombie")
    kind = row["test"]
    if kind == "effect":
        _effect(row, gun, hits, targets[0])
        return
    secondary = row.get("secondary")
    m = gun["mechanics"]
    direct = []
    for index, contacts in enumerate(impacts):
        for hit in contacts:
            _require(hit["category"] == gun["category"], "Unexpected damage category")
            delivery = "weapon" if m["delivery"] == "hitscan" else "projectile"
            _require(hit["delivery"] == delivery, "Unexpected delivery route")
            splash = hit["region"] == "none"
            if splash:
                _require(m["explosion_radius"] > 0 and not row.get("dud"),
                         "Unexpected splash or premature grenade detonation")
                distance = math.dist(hit["point"], targets[index]["position"])
                _require(distance <= m["explosion_radius"], "Splash exceeded its radius")
            else:
                distance = math.dist(hit["point"], player["eye"])
                if index == 0:
                    direct.append(hit)
            hit["distance_m"] = distance
            expected = _damage(gun, hit["region"], distance, splash=splash)
            if source == "weapon.slipgun_zm":
                expected = _health(profile, 100)
            if index and secondary == "penetration" and any(h["tick"] == hit["tick"] for h in direct):
                hit["unattenuated"] = expected
                _require(0 < hit["amount"] < expected and hit["base_amount"] == hit["amount"],
                         "Penetrating bullet did not lose energy")
            else:
                hit["expected"] = expected
                _require(hit["base_amount"] == hit["amount"] == expected,
                         f"{hit['region']} received {hit['amount']} instead of {expected} at {distance:.3f} m")
    if not direct:
        raise Miss("No direct projectile or bullet contact")
    if kind in ("body", "head") and not any(h["region"] in (HEAD if kind == "head" else BODY)
                                               for h in direct):
        raise Miss(f"Requested {kind}, hit {[h['region'] for h in direct]}")
    if kind == "falloff":
        _require(direct[0]["distance_m"] > m["damage_range"][0], "Shot landed before falloff")
        _require(any(h["expected"] != _damage(gun, h["region"], 0) for h in direct),
                 "Distance did not produce a change in damage")
    if kind == "armed":
        _require(direct[0]["distance_m"] >= row["arming"], "Grenade hit before arming range")
    if secondary in ("dud", "stop"):
        _require(not impacts[1], "Behind or adjacent target took unexpected damage")
    elif secondary == "splash":
        _require(any(h["region"] == "none" for h in impacts[1]), "Missing collateral splash")
    elif secondary == "penetration":
        if not any(a["tick"] == b["tick"] for a in direct for b in impacts[1]):
            raise Miss("No same-shot contact through both actors")


def _stage(client, points):
    for _ in range(10):
        receipt = client.send(dict(op="range", targets=points), label="Isolate live range targets")
        result = receipt["after"]
        if result["busy"]:
            client.input(300, label="Drain previous projectiles and fields")
            continue
        ids = result["targets"]
        _require(len(set(ids)) == len(ids) == len(points), "Unexpected target ids")
        return ids
    raise Blocked("Previous projectile, field or Insta-Kill remained active after 50 seconds")


def _prepare(client, row, lane, points):
    client.send(dict(op="loadout", active=row["primary"], attachment=row.get("attachment")),
                label=f"Equip {row['primary']}")
    if row["primary"] != row["weapon"]:
        client.wait(lambda s: s["player"]["weapon"] == row["primary"] and s["firing"]["ready"],
                    seconds=10)
        client.input(1, ["staff_secondary"], label=f"Switch to {row['weapon']}")
    state = client.state()
    # The Sliquifier can leave pools and delayed chain bursts after the flying
    # projectile is gone. Wait for the map to retire them before spawning.
    for _ in range(9):
        goo = state.get("sliquifier", {})
        if not (goo.get("pending_bursts") or goo.get("marked") or goo.get("pools")):
            break
        client.input(300, label="Drain Sliquifier pools and secondary bursts")
        state = client.state()
    else:
        raise Blocked("Map still has Sliquifier effects")
    if math.dist(state["player"]["feet"], lane["anchor"]) > 0.05:
        floor = lane["anchor"].copy()
        floor[1] += 0.08
        client.send(dict(op="teleport", feet=floor), label="Return after projectile recoil")
    ids = _stage(client, points)

    def ready(state):
        actors = {a["entity"]: a for a in state["enemies"]}
        return (state["player"]["grounded"] and state["player"]["weapon"] == row["weapon"]
                and state["firing"]["ready"] and all(
                    e in actors and actors[e]["skeletal_ready"] and actors[e]["visible"]
                    and actors[e]["life"] == "ActorAlive" for e in ids))

    before = client.wait(ready, seconds=15)
    targets = [next(a for a in before["enemies"] if a["entity"] == e) for e in ids]
    _require(before["session"] == client.session and before["control"]["owned"], "Lost scripted session")
    _require(before["round"]["number"] == 1 and not before["player"].get("perks"),
             "The range requires unmodified first-round damage")
    _require(all(a["definition"] == "enemy.zombie" for a in targets), "Unexpected target definition")
    return before, targets


def _inputs(row, gun, payload, player, target, retry):
    """Track the actor with ordinary look input, then trigger one shot, burst or charge."""
    m = payload["mechanics"]
    head = row["test"] == "head"
    point = target["head" if head else "aim"]
    dx, dy, dz = (a - b for a, b in zip(point, player["eye"]))
    yaw = math.remainder(math.atan2(-dx, -dz) - player["yaw"], math.tau)
    pitch = math.atan2(dy, math.hypot(dx, dz)) - player["pitch"]
    turn = math.ceil(max(abs(yaw), abs(pitch)) / math.radians(1.5)) + 5
    ads = gun["mechanics"]["ads_enabled"] and not gun.get("dual_weapon")
    held = ["aim"] if ads else []
    settle = max(turn, _ticks(gun["mechanics"]["ads_seconds"][0]) + 2 if ads else 6)
    aim = dict(aim_entity=target["entity"])
    # Ballistic knives have an independent upward muzzle velocity.
    rise = (math.dist(player["eye"], point) * m["projectile_up_speed"] / m["projectile_speed"]
            if m["delivery"] == "projectile" and m["projectile_speed"] else 0)
    if head:
        offset = target["head_offset"].copy()
        offset[1] += (0, 0.025, -0.025, 0.015)[retry] - rise
        aim["aim_offset"] = offset
    elif rise or retry:
        aim = dict(aim=[point[0], point[1] - rise - (0, 0.12, 0.21, 0.05)[retry], point[2]])

    def action(ticks, buttons):
        return dict(op="input", ticks=ticks, held=buttons, **aim)

    trigger = ["aim"] if row.get("left") else [*held, "fire"]
    ticks = (1, 30, 60)[row.get("charge", 1) - 1]
    if gun["id"] in HEAT:
        ticks = 197 if gun["id"] == "weapon.jetgun_zm" else 240
    commands = [action(settle, held), action(ticks, trigger)]
    if row.get("charge"):
        commands.append(action(1, held))
    # Explicit release, enough ticks for a complete burst, flight and delayed effects.
    wait = 3
    if m["delivery"] == "projectile":
        wait += _ticks(math.dist(player["eye"], point) / max(1, m["projectile_speed"])) + 5
    if gun["mechanics"]["fire"]["mode"] == "burst":
        wait += _ticks(gun["fire_interval"] * gun["mechanics"]["fire"]["shots"])
    if row["test"] == "effect":
        wait = 300
    if row.get("bounce"):
        wait = 190
    commands.append(action(wait, held))
    return commands


def _exercise(client, row, guns, lane, profile):
    gun = guns[row["weapon"]]
    payload = guns[_source(row, gun)]
    row["source"] = payload["id"]
    row["attempts"] = []
    if row["upgraded"] and guns[row["base"]].get("upgraded") != row["primary"]:
        raise Blocked("Installed upgrade link missing")
    limit = 1 if gun["id"] in HEAT else 4
    for retry in range(limit):
        points = _layout(row, payload, lane, retry)
        sample = dict(points=points)
        row["attempts"].append(sample)
        before, targets = _prepare(client, row, lane, points)
        _require(all(t["health"] == _health(profile, 1) for t in targets), "Unexpected target health")
        player = before["player"]
        commands = _inputs(row, gun, payload, player, targets[0], retry)
        sample.update(player={k:player[k] for k in ("entity", "feet", "eye", "yaw", "pitch")},
                      targets=[{k:t[k] for k in ("entity", "position", "aim", "head", "health",
                                                 "skeletal_ready")} for t in targets],
                      commands=commands, before=before["control"]["tick"])
        label = f"{payload['id']} {row['test']} attempt {retry + 1}"
        receipt = client.send(commands, label=label)
        after = client.state()
        sample.update(events=_events(before, after, targets), after=receipt["after"]["tick"],
                      shots=receipt["after"]["firing"]["shots"] - before["firing"]["shots"])
        sample["trigger_tick"] = sample["after"] - sum(c["ticks"] for c in commands[1:]) + 1
        _require(all(sample["trigger_tick"] <= hit["tick"] <= sample["after"]
                     for hit in sample["events"]), "Target damage outside the input window")
        if gun["id"] in HEAT:
            area, key = HEAT[gun["id"]]
            sample["pulses"] = after[area][key]["pulses"] - before[area][key]["pulses"]
            _require(sample["pulses"] > 0, "No heat-weapon pulse observed")
        else:
            fire = gun["mechanics"]["fire"]
            expected = fire["shots"] if fire["mode"] == "burst" else 1
            _require(sample["shots"] == expected, f"Expected {expected} shot(s), got {sample['shots']}")
        try:
            _verify(row, payload, targets, sample, after, profile)
            return
        except Miss as error:
            sample["miss"] = str(error)
            if retry + 1 == limit:
                raise


def validate_range(client, map_name, assets):
    root = Path(assets) if map_name == "origins" else Path(assets) / "levels" / map_name
    guns = {g["id"]:g for g in _read(root / "weapons.json")["weapons"]}
    rows = _plan(_roster(map_name), guns, _read(root / "source-weapons.json"))
    profile = _read(root / "game.json")["rounds"]
    if not rows:
        raise Blocked("No player range cases discovered")
    report = dict(map=map_name, session=client.session, cases=rows, closed=False,
                  assisted=["god", "loadout", "frozen AI and round", "sandbox zombie targets",
                            "recoil repositioning", "suspended long targets for falloff and arming"],
                  unverified=["wall material penetration", "exact through-body attenuation",
                              "moving targets", "armor", "player revives", "visual effects",
                              "melee and throwables"])
    path = client.report / "range.json"
    for row in rows:
        row.update(status="blocked", error="Not reached")
    path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    try:
        client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
        _stage(client, [])
        state = client.wait(lambda s: s["player"]["grounded"], seconds=10)
        lane = _lanes(client, state["player"])
        report["lane"] = lane
        with (client.report / "range.jsonl").open("w", encoding="utf-8") as progress:
            for row in rows:
                row.pop("error")
                try:
                    _exercise(client, row, guns, lane, profile)
                    row["status"] = "passed"
                except (KeyError, Blocked) as error:
                    row.update(status="blocked", error=f"{type(error).__name__}: {error}")
                except ValidationFailure as error:
                    row.update(status="failed", error=str(error))
                progress.write(json.dumps(row) + "\n")
                progress.flush()
                if row["status"] != "passed":
                    state = client.state()
                    control = state["control"]
                    if (state["session"] != client.session or control["failure"]
                            or control["aborted"] or control["paused"]):
                        break
    finally:
        try:
            _stage(client, [])
        except (OSError, KeyError, ValidationFailure) as error:
            report["drain_error"] = str(error)
        try:
            closed = client.send(dict(op="range", targets=[], close=True), label="Close live range")
            report["closed"] = closed["after"].get("closed") is True
        except (OSError, KeyError, ValidationFailure) as error:
            report["cleanup_error"] = str(error)
        counts = {k:sum(row["status"] == k for row in rows) for k in ("passed", "failed", "blocked")}
        report["counts"] = counts
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    if counts["passed"] != len(rows) or not report["closed"] or "drain_error" in report:
        raise ValidationFailure(f"{map_name} live range {counts}, closed={report['closed']}. See {path}")
    return dict(counts=counts, closed=True, report=path.name, unverified=report["unverified"])
