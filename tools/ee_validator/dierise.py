"""Single-session Die Rise gameplay route."""
import math

from client import ValidationFailure
from routes import shoot_at, target_of, use_target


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
    motion = {}
    if "device_trace" in arrival:
        from movement_devices import ride
        motion["ride"] = ride(run.client.report, initial, arrival, car)
    viewpoint = [53.94325, 80.3, -18.712688]
    dragon = [24.6634, 96.52, -1.0922]
    run.stage(viewpoint, aim=dragon)
    run.client.input(12, aim=dragon, label="Face the dragon before round two")
    facing = run.state()
    run.check("ZM_DLC1_FACING_THE_DRAGON" in facing["achievements"],
              "Dragon sightline did not register")
    run.capture("facing_the_dragon")
    keys = [s for s in run.state()["map_interactions"] if s["prompt"] == "pick up Key" and s["enabled"]]
    for key in sorted(keys, key=lambda k: math.dist(k["position"], arrival["player"]["feet"])):
        try:
            run.use(key)
        except ValidationFailure as exc:
            if not str(exc).startswith("No reachable staging floor"):
                raise
        else:
            break
    else:
        raise ValidationFailure("No reachable freight keys")
    reset = run.find(lambda s: s["prompt"] == "reset freight elevator" and s["enabled"])
    invoked = run.use(reset)
    run.check(freight(invoked)["state"] == "Reset", "Key failed to initiate the freight reset")
    returned = run.wait(lambda s: freight(s)["state"] == "Idle" and freight(s)["floor"] == 0, seconds=12)
    ride = freight(returned)
    run.check(math.dist(ride["position"], car["position"]) < 0.02, "Freight did not return to its origin")
    run.capture("freight_reset")
    power = run.power()
    lifts = run.wait(lambda s: any(c["state"] == "Moving" and c["machine"] not in ("revive","freight")
                                   for c in s["elevators"]), seconds=4)
    return dict(freight_drop=drop, key=key["position"], freight_return=ride["position"],
                power_seconds=power, facing_dragon=facing["player"]["feet"],
                shafts={c["shaft"]: c["machine"] for c in lifts["elevators"]}, **motion)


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
    run.wait(lambda s: device(s)["phase"] == "Ready" or device(s)["passenger_launch"] is not None, seconds=10)
    run.capture("spring_armed")
    for _ in range(4):
        state = run.state()
        if device(state)["passenger_launch"] is not None:
            break
        blocker = next((e for e in state["enemies"] if e["life"] == "ActorAlive" and e["head"]
                        and math.dist(e["position"], state["player"]["position"]) < 1.7), None)
        if blocker:
            run.client.send([dict(op="input", ticks=n, held=h, aim_entity=blocker["entity"])
                             for n, h in ((100, []), (2, ["melee"]), (35, []))],
                            label="Clear the approach to the launcher")
            run.face(placed["position"])
        run.client.input(14, ("forward",), aim=placed["position"],
                         label="Step on the compressed Trample Steam")
    air = run.wait(lambda s: device(s)["passenger_launch"] is not None, seconds=2)
    launch = device(air)["passenger_launch"]
    run.check(22.4 < launch[1] < 22.6 and 25.9 < math.hypot(*launch) < 26.1,
              f"Unexpected Trample Steam impulse {launch}")
    run.capture("spring_flight")
    landed = run.wait(lambda s: s["player"]["grounded"], seconds=10)
    run.check(math.dist(placed["position"], landed["player"]["feet"]) > 1.0,
              "Player never left the Trample Steam")
    motion = {}
    if "device_trace" in landed:
        from movement_devices import flight
        motion["flight"] = flight(run.client.report, landed, placed, launch)
    run.recover(placed)
    return dict(sliquifier=parts, trample_steam=steam, launch_velocity=launch, **motion)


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


def _ammo(run):
    state = run.state()
    if not state["firing"]["magazine"]:
        run.client.send(dict(op="assist", god=True, ammo=True, doors=False,
                             points=state["round"]["points"]), label="Refill ammunition")
    return run.wait(lambda s: s["firing"]["ready"] and s["firing"]["magazine"], seconds=8)


def _spin(run):
    _equip(run, "weapon.slipgun_zm")
    counts = []
    for index in range(2):
        point = _ball(run.state(), index)["perch"]
        run.stage(point, aim=point)
        for attempt in range(35):
            if quest(run.state())["spun"][index] == 20:
                break
            before = _ammo(run)
            run.client.input(2, ("fire",), aim=point, label=f"Sliquify dragon sphere {index + 1}")
            run.client.input(12, aim=point)
            if attempt >= 3 and not quest(run.state())["spun"][index]:
                raise ValidationFailure(f"No Sliquifier hits at {point} from {before['player']['eye']}")
        n = quest(run.state())["spun"][index]
        run.check(n == 20, f"Sphere {index} only received {n} shots")
        counts.append(n)
        run.capture(f"sliquified_sphere_{index + 1}")
    return dict(sliquifier_hits=counts)


def _spawn_near(run, state, center, *, entrance=None):
    occupied = state["access"]["occupied"]
    nearest = min(state["spawn_candidates"], key=lambda p: (
        p["source"] != entrance, p["zone"] not in occupied, math.dist(center, p["position"])
    ), default=None)
    if nearest:
        run.client.send(dict(op="spawn_choice", candidate=nearest["candidate"]), allow_rejection=True,
                        label="Favor a permitted spawn in the occupied zone")


def puddle_union(run):
    from puddle_union import validate

    _equip(run, "weapon.slipgun_zm")
    return validate(run)


def puddle_overlap(run):
    from puddle_union import validate

    _equip(run, "weapon.slipgun_zm")
    return validate(run, overlap=True)


def puddle_growth(run):
    from puddle_growth import validate

    _equip(run, "weapon.slipgun_zm")
    return validate(run)


def sliquifier(run):
    """Fire onto the lobby floor, then into the group entering through the same barricade."""
    from sliquifier import check_chain, check_slide, fire_at_pair, floor_pixels, lobby_lane, player_slide
    from sliquifier_flight import flight

    opening = run.state()["player"]
    home, aim = lobby_lane(run)
    run.client.send(dict(op="teleport", feet=home), label="Stand in the lobby facing the boarded window")
    attempts = None

    def lane(state):
        nonlocal attempts
        if state["round"]["pending"] and state["spawning"]["attempts"] != attempts:
            attempts = state["spawning"]["attempts"]
            _spawn_near(run, state, home, entrance="spawn.native.1018")
        return [e for e in state["enemies"] if e["life"] == "ActorAlive" and e["visible"]]

    lane(run.state())
    _equip(run, "weapon.slipgun_zm")
    run.face(aim, minimum=30, label="Sight the clear floor on the approach to the barricade")
    clean = run.capture("sliquifier_clean_floor")
    # A walker may have to remove boards first. Wait until one reaches the
    # window so the 24-second pool lasts through its approach.
    before = run.wait(lambda s: any(math.dist(e["position"], [32.87, 87.7, -42.77]) < 2.5
                                    for e in lane(s)), seconds=90)
    run.check(before["player"]["grounded"] and not before["sliquifier"]["pools"],
              "Expected a clear floor and a grounded shooter")
    run.client.input(1, ("fire",), aim=aim, label="Fire one Sliquifier bolt into the floor")
    run.capture("sliquifier_floor_shot")
    impact = run.wait(lambda s: s["sliquifier"]["pools"], seconds=2)
    pool, = impact["sliquifier"]["pools"]
    run.check(math.dist(aim, pool) < .65, f"Pool missed the lobby floor at {aim}: {pool}")
    run.client.input(72, aim=aim, label="Hold the camera through splash and pool activation")
    wet = run.capture("sliquifier_puddle")
    slide = check_slide(run, lane, pool, impact)
    group = fire_at_pair(run, lane)
    run.check(group["firing"]["shots"] == before["firing"]["shots"] + 1
              and group["firing"]["magazine"] == before["firing"]["magazine"] - 1
              and not group["sliquifier"]["kills"], "The floor shot must leave the group alive")
    run.capture("sliquifier_direct_hit")
    direct = run.state()
    run.check(direct["sliquifier"]["kills"] > 0,
              f"The aimed group shot missed from {group['player']['feet']}: {direct['sliquifier']['pools']}")
    ended = run.wait(lambda s: s["sliquifier"]["kills"] and not s["sliquifier"]["marked"]
                     and not s["sliquifier"]["pending_bursts"], seconds=20)
    events = check_chain(group, ended)
    run.capture("sliquifier_chain")
    player = player_slide(run, opening)
    bolt = flight(run)
    # Keep PNG decoding off the live approach and recovery timing windows.
    return dict(pool=pool, clean=clean, wet=wet, purple_pixels=floor_pixels(clean, wet),
                slide=slide, kills=events, sliquifier=ended["sliquifier"], player_slide=player, flight=bolt)


def _resurrection(run):
    _equip(run, "weapon.an94_upgraded_zm", "weapon.knife_ballistic_upgraded_zm")
    room = quest(run.state())["room"]
    run.stage(room)
    home = run.state()["player"]["feet"]
    state = run.state()
    previous = 0
    last_attempt = None
    progress = start = state["control"]["simulation_seconds"]
    while quest(state)["corpses"] < 15:
        now = state["control"]["simulation_seconds"]
        if now - progress > 210 or now - start > 900:
            raise ValidationFailure(f"Resurrection room stalled at {previous} deaths, round {state['round']}")
        q = quest(state)
        if q["corpses"] != previous:
            progress, previous = now, q["corpses"]
        alive = [e for e in state["enemies"] if e["emerged"] and e["life"] == "ActorAlive"
                 and e["visible"] and e["head"] and e["entity"] in q["in_room"]]
        target = min(alive, key=lambda e: math.dist(e["position"], home), default=None)
        if target:
            _ammo(run)
            shoot_at(run.client, target["entity"], shots=3, head=True,
                     label=f"Make corpse {previous + 1} in the resurrection room")
        else:
            if last_attempt != state["spawning"]["attempts"]:
                # barricade_orange_level3b_1 feeds the resurrection room.
                _spawn_near(run, state, home, entrance="spawn.native.3018")
                last_attempt = state["spawning"]["attempts"]
            run.client.input(45, label="Wait for the wave to enter the resurrection room")
        state = run.state()
    run.capture("fifteen_corpses")
    _equip(run, "weapon.knife_ballistic_upgraded_zm", "weapon.an94_upgraded_zm")
    x, y, z = home
    for target in ([x, y + 0.05, z - 0.7], [x + 1.5, y + 0.05, z]):
        run.face(target)
        _ammo(run)
        run.client.input(3, ("fire",), aim=target, label="Fire the Krauss Refibrillator into the room")
        run.client.input(45, aim=target)
        if quest(run.state())["stage"] == "Launchers":
            break
    run.check(quest(run.state())["stage"] == "Launchers", "Ballistic knife failed to revive the room")
    return dict(corpses=quest(state)["corpses"], room=home, round=state["round"]["number"])


def _station(run, index):
    return next(p for p in quest(run.state())["stations"]
                if p["index"] == index and p["side"] == run.side)


def _launcher(run, index):
    site = _station(run, index)
    if site["device"] is not None:
        return site["device"]
    if run.state()["assembly"]["equipment"] is None:
        run.use(run.find(lambda s: s["bench"] == "springpad_zm" and s["enabled"]))
    x, y, z = site["position"]
    dx, _, dz = site["forward"]
    for step in (1.2192, 1.0, 1.52, 1.74, 0.75):
        for lateral in (0, 0.34, -0.34, 0.56, -0.56):
            px, pz = x - step * dx - lateral * dz, z - step * dz + lateral * dx
            for height in (0.15, 0.43, -0.18, 0.65):
                receipt = run.client.send(dict(op="teleport", feet=[px, y + height, pz]),
                                          allow_rejection=True, label=f"Line up launcher {index + 1}")
                if receipt["phase"] != "executed":
                    continue
                aim = [px + 3 * dx, y + 0.85, pz + 3 * dz]
                try:
                    device = run.deploy("springpad_zm", aim=aim)
                except ValidationFailure as exc:
                    if not str(exc).startswith("Could not place"):
                        raise
                    break
                accepted = _station(run, index)["device"]
                if accepted == device["entity"]:
                    return accepted
                run.recover(device)
                break
    raise ValidationFailure(f"Could not align Trample Steam on {site}")


def _generators(run, stations):
    for i in range(2):
        ball = _ball(run.state(), i)
        site = run.find(lambda s: s["entity"] == ball["entity"] and s["enabled"])
        carried = run.use(site)
        run.check(quest(carried)["carrying"] == i, f"Lion ball {i} not carried")
        anchor = _station(run, i)["entity"]
        target = run.find(lambda s: s["entity"] == anchor and s["enabled"])
        loaded = run.use(target)
        run.check(quest(loaded)["generators"][i] and quest(loaded)["carrying"] is None,
                  f"Orb failed to travel between {stations[i]} and {stations[i ^ 2]}")
        run.capture(f"generator_pair_{i + 1}")
    return dict(generators=quest(loaded)["generators"])


def _flings(run):
    start = progress = run.state()["control"]["simulation_seconds"]
    previous = 0
    for visit in range(54):
        state = run.state()
        if quest(state)["stage"] != "Launchers":
            break
        targets = [e["position"] for e in state["enemies"] if e["life"] == "ActorAlive"]
        stations = [s for s in quest(state)["stations"] if s["side"] == run.side]
        def distance(site):
            x, y, z = site["position"]
            return min((math.dist((x, y + 0.9, z), t) for t in targets), default=0)
        stations.sort(key=distance)
        station = stations[visit % len(stations)] if visit % 3 else stations[0]
        x, y, z = station["position"]
        dx, _, dz = station["forward"]
        x, z = x - 0.381 * dx, z - 0.381 * dz
        lanes = [(dx, dz), (-dx, -dz), (dz, -dx), (-dz, dx)]
        if targets:
            tx, _, tz = min(targets, key=lambda p: math.dist((x, y + 0.9, z), p))
            length = math.hypot(x - tx, z - tz)
            if length > 0.3:
                lanes.insert(0, ((x - tx) / length, (z - tz) / length))
        for a, b in lanes:
            feet = [x + 1.43 * a, y + 0.19, z + 1.43 * b]
            if run.client.send(dict(op="teleport", feet=feet), allow_rejection=True,
                               label="Draw zombies across a launch lane")["phase"] == "executed":
                break
        else:
            continue
        run.face(station["position"])
        progress = run.state()["control"]["simulation_seconds"]
        while True:
            state = run.state()
            now = state["control"]["simulation_seconds"]
            q = quest(state)
            if q["stage"] != "Launchers":
                break
            if q["launched"] != previous:
                progress, previous = now, q["launched"]
            if now - start > 1500:
                raise ValidationFailure(f"Launch lanes stalled at {previous} hits")
            if now - progress > 24:
                break
            if q["positioned"] < 4:
                for i in range(4):
                    _launcher(run, i)
                break
            if not any(e["life"] == "ActorAlive" for e in state["enemies"]):
                _spawn_near(run, state, feet)
            run.client.input(48, label=f"Observe the next zombie launch ({previous} so far)")
    count = quest(run.state())["launched"]
    run.check(count >= 16, f"Only {count} zombie launches registered")
    return dict(launched=count)


def _tower(run):
    state = run.wait(lambda s: quest(s)["stage"] == "Tower", seconds=55)
    q = quest(state)
    run.check(q["side"] == run.side, "The tower fired for the wrong branch")
    run.check(q["fireworks"][int(run.side == "maxis")] == 7, "Incomplete dragon firework sequence")
    run.capture("dragon_tower")
    knuckles = "weapon.tazer_knuckles_zm"
    wall = next(s for s in state["wall_buys"] if s["weapon"] == knuckles and s["enabled"])
    run.check(wall["price"] == 6000, "Wrong Galvaknuckles price")
    before = run.stage(wall["position"], entity=wall["entity"], reach=wall["reach"])
    run.client.input(5, ("interact",), aim=wall["position"], label="Buy the Galvaknuckles")
    armed = run.wait(lambda s: s["melee"] == knuckles and s["firing"]["ready"], seconds=5)
    run.check(before["round"]["points"] - armed["round"]["points"] == 6000, "Galvaknuckles cost")
    order = [tile[0] for tile in sorted(q["tiles"], key=lambda t: t[2])]
    run.check(len(set(order)) == len({tile[1] for tile in q["tiles"]}) == 4, "Invalid Mahjong clues")
    for n, wind in enumerate(order, 1):
        leg = next(p for p in q["legs"] if p["wind"] == wind)
        point = leg["position"]
        run.stage(point, aim=point, reach=1.65)
        for _ in range(2):
            run.client.input(2, ("melee",), aim=point, label=f"Strike the {wind} leg, tile {n}")
            run.client.input(55, aim=point)
            latest = quest(run.state())
            if latest["attempts"] >= n:
                break
        run.check(latest["strikes"] == n and latest["failed_round"] is None,
                  f"Tower leg {wind} did not advance strike {n}")
    finish = run.wait(lambda s: quest(s)["stage"] == "Complete", seconds=24)
    run.check(finish["profile"]["tower"] == run.side, "Missing saved tower progress")
    run.check("ZM_DLC1_HIGHRISE_SIDEQUEST" in finish["achievements"], "Missing High Maintenance")
    perks = finish["player"]["perks"]
    run.check(len(perks) == 6, f"Missing High Maintenance perk reward: {perks}")
    return dict(winds=order, strikes=4, perks=perks, profile=finish["profile"],
                achievements=finish["achievements"], fireworks=q["fireworks"])


def _whos_who(run):
    before = run.state()
    owned = set(before["player"]["perks"])
    run.check("perk.whos_who" in owned, "Missing Who's Who after the tower reward")
    for _ in range(18):
        alive = [e for e in before["enemies"] if e["emerged"] and e["life"] == "ActorAlive"]
        if alive:
            break
        run.client.input(120, label="Wait for an attacker")
        before = run.state()
    run.check(alive, "No living zombie to test Who's Who")
    # Draw a real melee attack on a supported floor where the body can be recovered.
    for enemy in sorted(alive, key=lambda e: math.dist(before["player"]["feet"], e["position"])):
        try:
            run.stage(enemy["position"])
        except ValidationFailure as exc:
            if not str(exc).startswith("No reachable staging floor"):
                raise
            continue
        break
    else:
        raise ValidationFailure("No supported floor near a zombie")
    initial = run.state()
    run.client.send(dict(op="assist", god=False, ammo=False, doors=False, points=initial["round"]["points"]),
                    label="Allow a lethal attack")
    down = run.wait(lambda s: s["player"]["life"] == "Downed", seconds=40)
    run.client.send(dict(op="assist", god=True, ammo=False, doors=False, points=down["round"]["points"]),
                    label="Protect the player during the recovery attempt")
    ghost = run.wait(lambda s: s["whos_who"]["active"] and s["player"]["life"] == "Standing", seconds=7)
    run.check(ghost["player"]["weapon"] == "weapon.m1911_zm" and not ghost["player"]["perks"],
              "Wrong temporary Who's Who loadout")
    run.check(ghost["whos_who"]["body"] is not None and ghost["whos_who"]["remaining"] > 0,
              "Missing body or revive window")
    run.capture("whos_who_waypoint")
    body = run.find(lambda s: s["prompt"] == "revive yourself")
    run.check(body["seconds"] == 3, "Wrong revive duration")
    restored = run.use(body)
    run.check(not restored["whos_who"]["active"] and restored["whos_who"]["body"] is None,
              "Revive left the temporary body active")
    run.check("ZM_DLC1_IM_MY_OWN_BEST_FRIEND" in restored["achievements"], "Self-revive did not register")
    run.check(set(restored["player"]["perks"]) == owned - {"perk.whos_who"}, "Wrong restored perks")
    run.check(restored["player"]["inventory"] == initial["player"]["inventory"], "Lost the original weapons")
    run.capture("whos_who_revived")
    return dict(body=body["position"], seconds=body["seconds"], perks=restored["player"]["perks"],
                inventory=restored["player"]["inventory"], achievements=restored["achievements"])


def finale(run):
    branch = _resurrection(run) if run.side == "maxis" else _spin(run)
    run.check(quest(run.state())["side"] == run.side, "Wrong branch after the dragon spheres")
    stations = [_launcher(run, i) for i in range(4)]
    run.check(quest(run.state())["positioned"] == len(set(stations)) == 4, "Missing Trample Steam")
    run.capture("four_trample_steams")
    launch = _generators(run, stations) if run.side == "maxis" else _flings(run)
    evidence = dict(branch=branch, stations=stations, launch=launch, tower=_tower(run))
    if run.side == "maxis":
        evidence["whos_who"] = _whos_who(run)
    return evidence

def ejection(run):
    """Wait in the patched collision volumes and verify each supported landing."""
    _equip(run, "weapon.svu_zm", "weapon.slipgun_zm")
    run.client.send(dict(op="speed", value=1), label="Observe the exit before the player falls")
    checks = []
    for x, y, z, exit_x, exit_y, exit_z in (
        (3172, 1679, 1296.09, 3266, 1703.5, 1325),
        (3225.5, 1153, 1346.48, 3074, 1137.5, 1282.26),
        (3583, 1964, 2751.95, 3590.2, 2068, 2720.34),
    ):
        point = [x * .0254, z * .0254, -y * .0254]
        exit_point = [exit_x * .0254, exit_z * .0254, -exit_y * .0254]
        points = [[point[0] + dx, point[1] + dy, point[2] + dz]
                  for dx in (0., .3, -.3, .6, -.6)
                  for dz in (0., .25, -.25)
                  for dy in (.1, -.65, -1.2, .65)]
        results = run.client.rpc("origins/validator/jump_probes", [
            dict(feet=p, aim=p, velocity=[0, 0, 0], view=point, include_tank=True)
            for p in points], timeout=15)["results"]
        feet = []
        for p in results:
            if p["landed"] is None or not p["clear"] or not p["playable"]:
                continue
            foot = p["staging_feet"]
            if abs(foot[1] - point[1]) < 1.75 and foot not in feet:
                feet.append(foot)
        completed = False
        for start in feet[:8]:
            receipt = run.client.send(dict(op="teleport", feet=start), allow_rejection=True,
                                      label="Stage in a patched Die Rise recess")
            if receipt["phase"] != "executed":
                continue
            run.client.input(205, label="Check the initial contact grace period")
            player = run.state()["player"]
            if math.dist(player["feet"], start) > 1.:
                continue
            # The third exit is in the air. Sample the displacement before gravity
            # carries the player down to the lower walkway.
            first = receipt["executed_tick"]
            result = run.wait(lambda s: math.dist(s["player"]["feet"], exit_point) < .55
                              or s["control"]["tick"] > first + 405, seconds=6)
            elapsed = result["control"]["tick"] - first
            landed = result["player"]["feet"]
            if math.dist(landed, exit_point) < .55:
                run.check(elapsed >= 299, "Player ejected before the sixth contact sample")
                checks.append(dict(point=point, initial=start, destination=exit_point,
                                   landed=landed, ticks=elapsed))
                run.capture(f"ejected_{len(checks)}")
                completed = True
                break
        run.check(completed, f"Missing ejection from {point} to {exit_point}")
    weapons = [w["id"] for w in run.state()["player"]["inventory"]]
    run.check(len(weapons) == 2, "Ejection counts leaked across different triggers")
    for count in (2, 3):
        site = checks[-1]
        # A zombie may occupy the last approach. Only accept another tested floor.
        for start in [site["initial"], *feet]:
            entry = run.client.send(dict(op="teleport", feet=start), allow_rejection=True,
                                    label=f"Reenter the roof recess {count}")
            if entry["phase"] == "executed":
                break
        else:
            raise ValidationFailure("No free approach to the roof recess")
        result = run.wait(lambda s: math.dist(s["player"]["feet"], site["destination"]) < .55, seconds=8)
        active = [w["id"] for w in result["player"]["inventory"]]
        run.check(active == (weapons if count == 2 else ["weapon.m1911_zm"]),
                  f"Unexpected weapons after ejection {count}: {active}")
        run.client.input(75, label="Land on the walkway")
    return dict(landings=checks, before=weapons, after=active)


def combat(run):
    """A no-power survival match, including the actual scheduled leaper round."""
    state = run.state()
    run.check(not state["power"]["on"], "Power must be off")
    _equip(run, "weapon.slipgun_zm")
    wall = next(s for s in state["wall_buys"] if s["weapon"] == "weapon.tazer_knuckles_zm" and s["enabled"])
    run.stage(wall["position"], entity=wall["entity"], reach=wall["reach"])
    run.client.input(5, ("interact",), aim=wall["position"], label="Buy Galvaknuckles for the perfect wave")
    run.wait(lambda s: s["melee"] == wall["weapon"] and s["firing"]["ready"], seconds=6)
    room = quest(state)["room"]
    run.stage(room)
    home = run.state()["player"]["feet"]
    # The unobstructed dragon roof has its own entry set for a leaper wave.
    rooftop = [53.94325, 80.3, -18.712688]
    rounds = []
    wave = None
    completed_waves = []
    previous = None
    last_attempt = None
    last_action = -1
    previous_round = 0
    abandoned = 0
    next_hunt = 0
    away = False
    while True:
        s = run.state()
        stats = s["leapers"]
        now = s["control"]["simulation_seconds"]
        current = s["round"]["number"]
        if current != previous_round:
            rounds.append(dict(round=current, tick=s["control"]["tick"], leapers=stats["active"]))
            previous_round = current
            run.check(not s["power"]["on"], "Power changed during the survival run")
            if current == 10:
                # The counter advances at intermission. The award uses start_of_round.
                s = run.wait(lambda x: "ZM_DLC1_MAD_WITHOUT_POWER" in x["achievements"], seconds=30)
                run.check(s["round"]["number"] == 10 and not s["power"]["on"],
                          "The no-power award did not arrive at the start of round ten")
                break
            if stats["active"]:
                run.stage(rooftop)
                away = True
                continue
        alive = [e for e in s["enemies"] if e["life"] == "ActorAlive"]
        nearby = sorted([e for e in alive if e["visible"] and (stats["active"] or e["emerged"])],
                        key=lambda e: math.dist(e["position"], s["player"]["position"]))
        progress = (current, stats["kills"], s["evidence"]["kills"])
        if progress != previous:
            previous, last_action, abandoned = progress, now, 0
            next_hunt = now + 14
            if away and not stats["active"]:
                run.stage(room)
                away = False
                continue
        if now - last_action > 60:
            abandoned += 1
            run.check(abandoned < 6, f"Survival stalled at {progress}")
            # Change levels and let stragglers travel or re-enter through a fresh lane.
            run.stage(room if stats["active"] else rooftop)
            run.client.input(720, label="Wait for zombies from the lower floors")
            run.stage(rooftop if stats["active"] else room)
            last_action = run.state()["control"]["simulation_seconds"]
            next_hunt = last_action + 14
            away = False
            continue
        # A lone walker can be on a different floor. Approach it using a
        # supported collision probe, retaining the same enemy and round.
        if now > next_hunt and not stats["ending"]:
            next_hunt = now + (4 if stats["active"] else 10)
            visible = [e for e in alive if e["visible"]]
            if visible:
                enemy = min(visible, key=lambda e: math.dist(e["position"], s["player"]["feet"]))
                point = enemy["position"]
                if math.dist(s["player"]["feet"], point) > 2.1:
                    try:
                        run.stage(point, aim=enemy["aim"])
                    except ValidationFailure as exc:
                        if not str(exc).startswith("No reachable staging floor"):
                            raise
                    else:
                        away = True
                        continue
        if stats["active"]:
            if stats["wave"] != wave:
                wave = stats["wave"]
                rounds[-1]["leapers"] = True
                run.capture(f"leapers_round_{current}")
            if stats["ending"] > 0:
                run.check(stats["kills"] == 6 and stats["perfect"] == wave,
                          f"Missed the perfect leaper reward: {stats}")
                completed_waves.append(stats)
                run.capture(f"perfect_leaper_wave_{wave}")
                run.client.input(510, label="Let the leaper round finish")
            elif nearby:
                target = nearby[0]["entity"]
                if math.dist(nearby[0]["position"], s["player"]["position"]) < 2.7:
                    run.client.send([dict(op="input", aim_entity=target, ticks=n, held=held)
                                     for n, held in ((6, []), (2, ["melee"]), (19, []))],
                                    label="Strike a leaper without firing")
                else:
                    run.client.input(15, aim_entity=target, label="Track the approaching leaper")
            else:
                run.client.input(27, label="Wait for a visible leaper")
            continue
        if last_attempt != s["spawning"]["attempts"]:
            _spawn_near(run, s, home, entrance="spawn.native.3018")
            last_attempt = s["spawning"]["attempts"]
        ready = [e for e in nearby if e["head"] and math.dist(e["position"], s["player"]["position"]) < 9]
        if not ready and now - last_action > 10:
            ready = [e for e in alive if e["visible"] and math.dist(e["position"], s["player"]["position"]) < 15]
        if ready and not s["sliquifier"]["marked"]:
            _ammo(run)
            shoot_at(run.client, ready[0]["entity"], shots=1, label="Fire one Sliquifier projectile into the group")
        else:
            run.client.input(42, label="Wait for the next attack or chain reaction")
    run.check(wave and s["leapers"]["perfect"] == wave, "Did not clear a leaper wave with perfect accuracy")
    return dict(rounds=rounds, leapers=completed_waves, achievements=s["achievements"],
                kills=s["evidence"]["kills"], sliquifier=s["sliquifier"])


def _machine(run, name):
    """Approach an open lift door and track the actual machine, even on shuffled shafts."""
    start = run.state()["control"]["simulation_seconds"]
    while True:
        state = run.state()
        if state["control"]["simulation_seconds"] - start > 240:
            raise ValidationFailure(f"Could not reach {name} at a stop")
        if name == "pack":
            car = next(s for s in state["elevators"] if s["machine"] == "pap")
            machine = target_of(state, "pack_a_punch") if car["state"] == "Idle" else None
        else:
            machine = next((p for p in state["perk_machines"] if p["perk"] == name and p["enabled"]), None)
        if machine is None:
            run.client.input(60, label=f"Wait for {name} to arrive")
            continue
        aim = machine.get("aim", machine["position"])
        try:
            run.stage(machine["position"], aim=aim, entity=machine["entity"], reach=machine.get("reach"))
        except ValidationFailure as exc:
            if not str(exc).startswith("No reachable staging floor"):
                raise
            run.client.input(90, label=f"Try the next landing of {name}")
            continue
        return machine


def _drink(run, name):
    machine = _machine(run, name)
    run.use(dict(machine, seconds=0, position=machine["aim"], prompt=f"Purchase {name}"), stage=False)
    state = run.wait(lambda s: name in s["player"]["perks"] and s["firing"]["ready"], seconds=10)
    run.check(name in state["dierise_awards"]["purchased"], f"Unrecorded perk purchase {name}")


def stations(run):
    # Four perk slots. Quick Revive clears them before the second set of purchases.
    for perk in ("quick_revive", "double_tap", "mule_kick", "speed_cola"):
        _drink(run, "perk." + perk)
    run.capture("first_four_perks")
    before = run.state()
    live = [e for e in before["enemies"] if e["life"] == "ActorAlive" and e["emerged"]]
    if not live:
        before = run.wait(lambda s: any(e["life"] == "ActorAlive" and e["emerged"] for e in s["enemies"]), seconds=60)
        live = [e for e in before["enemies"] if e["life"] == "ActorAlive" and e["emerged"]]
    attacker = min(live, key=lambda e: math.dist(e["position"], before["player"]["feet"]))
    run.stage(attacker["position"])
    run.client.send(dict(op="assist", god=False, ammo=False, doors=False, points=before["round"]["points"]),
                    label="Allow a real down after four purchases")
    down = run.wait(lambda s: s["player"]["life"] == "Downed", seconds=45)
    run.client.send(dict(op="assist", god=True, ammo=False, doors=False, points=down["round"]["points"]),
                    label="Protect the player during Quick Revive")
    run.wait(lambda s: s["player"]["life"] == "Standing" and not s["player"]["perks"]
             and s["firing"]["ready"], seconds=30)
    for perk in ("juggernog", "whos_who"):
        _drink(run, "perk." + perk)
    machine = _machine(run, "pack")
    before = run.state()
    paid = use_target(run.client, machine, "Pack the starter pistol on the moving platform")
    run.check(before["round"]["points"] - paid["round"]["points"] == 5000, "Wrong Pack price")
    run.wait(lambda s: s["interaction"]["target"] == machine["entity"]
             and "collect" in s["interaction"]["prompt"].lower(), seconds=12)
    run.client.input(33, aim=machine["position"], label="Wait for the upgraded weapon to slide out")
    run.capture("upgrade_in_elevator")
    use_target(run.client, machine, "Collect the upgraded M1911")
    complete = run.wait(lambda s: "ZM_DLC1_SHAFTED" in s["achievements"], seconds=6)
    progress = complete["dierise_awards"]
    run.check(len(progress["purchased"]) == 6 and progress["packed"], "Not all seven machines registered")
    run.check(any(w["id"] == "weapon.m1911_upgraded_zm" for w in complete["player"]["inventory"]),
              "Shafted registered but the moving tray did not return Mustang & Sally")
    return dict(purchases=progress, achievements=complete["achievements"], inventory=complete["player"]["inventory"])
