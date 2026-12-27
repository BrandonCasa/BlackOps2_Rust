"""Continuous, assisted TranZit route.

Staging uses the ordinary floor probes. The validator never assigns an objective,
an enemy position, a lamp, an outage, a turbine or a tower owner.
"""
import math

from client import ValidationFailure
from routes import shoot_at, target_of, use_target


EMP = "weapon.emp_grenade_zm"
TOWER_RANGE = 420 * 0.0254


def _time(state):
    return state["control"]["simulation_seconds"]


def _bus(state):
    return state["tranzit"]["bus"]


def _tower(state):
    return state["tranzit"]["tower"]


def _fog(state):
    return state["tranzit"]["fog"]


def _avo(state):
    return state["tranzit"]["avogadro"]


def _site(run, label):
    return run.find(lambda s: s["enabled"] and s["prompt"] == label)


def _loadout(run, active, secondary=None):
    run.client.send(dict(op="loadout", active=active, secondary=secondary),
                    label=f"Assisted equipment selection for {active}")


def _stock(run):
    stock = run.state()["tactical"]
    if not stock or stock["weapon"] != EMP or not stock["count"]:
        _loadout(run, EMP)
    return run.wait(lambda s: s["tactical"] and s["tactical"]["weapon"] == EMP
                    and not s["tactical"]["busy"], seconds=5)["tactical"]["count"]


def _throw(run, label, *, aimed=None, target=None):
    if aimed is None:
        before = _stock(run)
        target = target or run.state()["player"]["feet"]
        run.face(target, label="Aim the EMP throw")
    else:
        before = aimed["tactical"]["count"]
        target = aimed["player"]["feet"]
    run.client.send([dict(op="input", ticks=ticks, held=keys, aim=target)
                     for ticks, keys in ((17, ["tactical"]), (25, []))], label=label)
    state = run.state()
    run.check(state["tactical"]["count"] == before - 1, "Throw did not consume a real EMP")
    return state


def _floor(run, point, radius=1.3, *, aim=None):
    """Focus on this exact floor level, including the bus interior and raised decks."""
    x, y, z = point
    distances = (0, 0.25, 0.48, 0.73, 1, 1.25, 1.5, 2)
    test = [[x + r * math.cos(i * math.pi / 4), y + h, z + r * math.sin(i * math.pi / 4)]
            for r in distances if r <= radius for i in range(8 if r else 1)
            for h in (0.05, -0.4, 0.55, -1.1)]
    candidates = []
    for start in range(0, len(test), 64):
        probes = run.client.rpc("origins/validator/jump_probes", [
            dict(feet=p, aim=p, velocity=[0, 0, 0], view=aim or point, include_tank=True)
            for p in test[start:start + 64]], timeout=15)["results"]
        candidates.extend(p["staging_feet"] for p in probes
                          if p["landed"] is not None and p["clear"] and p["playable"])
        for feet in sorted(candidates, key=lambda f: math.dist(point, f)):
            if abs(feet[1] - y) > 1.7 or math.dist(feet[::2], point[::2]) > radius + 0.02:
                continue
            request = run.client.send(dict(op="teleport", feet=feet), allow_rejection=True,
                                      label="Stage on the tested floor")
            if request["phase"] == "executed":
                run.client.input(12, label="Settle at the objective")
                if aim:
                    run.face(aim, label="Face the objective")
                return run.state()
        candidates.clear()
    raise ValidationFailure(f"No supporting floor within {radius} m of {point}")


def _at_depot(run):
    return run.wait(lambda s: _bus(s)["stopped"] == "depot", seconds=50)


def _fit_bus(run, recipe, label, key):
    part = run.find(lambda s: s["part"] and s["part"]["recipe"] == recipe)
    doors = [d for d in run.state()["tranzit"]["doors"]
             if d["kind"] == "turbine" and d["target"] != "lab_secret_hatch"]
    door = min(doors, key=lambda d: math.dist(d["point"], part["position"]))
    device = _deploy_at(run, "turbine", door["point"])
    run.wait(lambda s: _door(s, door["target"])["open"], seconds=5)
    state = run.use(part)
    _recover(run, device)
    run.check(any(p and p["source"] == part["part"]["source"]
                  for p in state["assembly"]["held"]), f"Failed to collect {recipe}")
    install = _site(run, label)
    if key == "diner_hatch":
        # The ceiling site can be seen from the counter or the lower floor.
        # Include both levels without letting the probe land on the roof.
        x, y, z = install["position"]
        for dx, dy in ((-1.25, -1.6), (0, -2.65), (1, -2.65)):
            try:
                view = _floor(run, [x + dx, y + dy, z], radius=0.73, aim=install["position"])
            except ValidationFailure as error:
                if not str(error).startswith("No supporting floor"):
                    raise
                continue
            if view["interaction"]["target"] == install["entity"]:
                break
    state = run.use(install)
    run.check(_bus(state)[key] and recipe in state["assembly"]["completed"],
              f"The moving vehicle failed to retain {recipe}")
    if key != "diner_hatch" and _bus(state)["emp"] < 30:
        _throw(run, "Keep the bus at the depot during the remaining installation work")
        run.wait(lambda s: _bus(s)["emp"] > 60, seconds=4)
    return part["part"]["model"]


def _take(run, recipe):
    state = run.state()
    if state["assembly"]["equipment"] == recipe:
        return
    state = run.use(run.find(lambda s: s["bench"] == recipe))
    run.check(state["assembly"]["equipment"] == recipe, f"Bench did not provide {recipe}")


def _recover(run, device):
    # Defend the deployed object before stepping into a crowd to claim it.
    state = run.state()
    if state["player"]["weapon"] == "weapon.ray_gun_upgraded_zm":
        threats = [e for e in _alive(state) if e["emerged"] and e["visible"] and e["aim"]
                   and math.dist(device["position"], e["position"]) < 3]
        if threats:
            shoot_at(run.client, threats[0]["entity"], shots=2, label="Defend the device")
    try:
        return run.recover(device)
    except ValidationFailure as error:
        if not str(error).startswith(("Rejected interaction", "Lost focus", "No reachable staging floor")):
            raise
        # An active zombie can cover the recovery point even after restaging.
        state = run.state()
        if not any(d["entity"] == device["entity"] for d in state["devices"]):
            raise
        if "attachment" in _fog(state):
            _remove_claws(run)
        else:
            threats = [e for e in _alive(state) if e["emerged"] and e["visible"] and e["aim"]
                       and math.dist(device["position"], e["position"]) < 3]
            if not threats or math.dist(device["position"], state["player"]["feet"]) > 4:
                raise
            shoot_at(run.client, threats[0]["entity"], shots=4, label="Clear the device")
        return run.recover(device)


def _deploy_at(run, recipe, point):
    _take(run, recipe)
    if recipe == "riotshield_zm":
        run.client.input(1, ["buildable"], label="Raise the Zombie Shield")
        run.client.input(18)
    attempted = []
    x, y, z = point
    # A deployment ray can hit a counter or a sloping obstacle even if the
    # standing capsule itself is clear. Approach from a wider ring in that case.
    for radius in (0, 3.25, 5.1):
        for i in range(8 if radius else 1):
            center = [x + radius * math.cos(i * math.pi / 4), y,
                      z + radius * math.sin(i * math.pi / 4)]
            try:
                staged = run.stage(center, aim=point)
            except ValidationFailure as error:
                if not str(error).startswith("No reachable staging floor"):
                    raise
                continue
            feet = staged["player"]["feet"]
            if math.dist(feet, point) > 7 or any(math.dist(feet, p) < 1.5 for p in attempted):
                continue
            attempted.append(feet)
            try:
                return _shield(run) if recipe == "riotshield_zm" else run.deploy(recipe)
            except ValidationFailure as error:
                if not str(error).startswith("Could not place"):
                    raise
    raise ValidationFailure(f"Could not place {recipe} for {point} from {attempted}")


def _door(state, target):
    return next(d for d in state["tranzit"]["doors"] if d["target"] == target)


def _local_doors(run):
    doors = [d for d in run.state()["tranzit"]["doors"]
             if d["kind"] == "turbine" and d["target"] != "lab_secret_hatch"]
    run.check(len(doors) == 6, "Expected all six local power doors")
    opened = []
    for door in doors:
        target = door["target"]
        if _door(run.state(), target)["opened_once"]:
            opened.append(target)
            continue
        device = _deploy_at(run, "turbine", door["point"])
        run.wait(lambda s: _door(s, target)["open"], seconds=5)
        opened.append(target)
        _recover(run, device)
    return opened


def _defend_bus(run, target, seconds):
    def boarders(s):
        return [e for e in _alive(s) if e["visible"] and e["emerged"] and e["aim"]
                and math.dist(e["position"], s["player"]["position"]) < 4.7]

    deadline = _time(run.state()) + seconds
    while True:
        state = run.wait(lambda s: target(_bus(s)) or not _bus(s)["passenger"]
                         or boarders(s) or _time(s) >= deadline, seconds=seconds)
        if target(_bus(state)) or not _bus(state)["passenger"]:
            return state
        run.check(_time(state) < deadline, f"Bus travel stalled at {_bus(state)}")
        attacker = min(boarders(state), key=lambda e: math.dist(e["position"], state["player"]["position"]))
        shoot_at(run.client, attacker["entity"], shots=1, label="Defend the passenger aisle")


def _repair_window(run, arrival):
    bus = _bus(arrival)
    windows = bus["windows"]
    if all(n == 5 for n in windows["boards"]):
        return None
    # Order the two banks of rebuild triggers in bus space. The ECS is free
    # to move entities to other archetypes as clips and components are added.
    deck = bus["deck"]
    forward = [x - y for x, y in zip(deck[::2], bus["position"][::2])]
    length = math.hypot(*forward)
    x, z = [v / length for v in forward]
    handles = [s for s in arrival["map_interactions"] if s["prompt"] == "rebuild bus barrier"]
    ordered = []
    for site in handles:
        dx, dz = [v - w for v, w in zip(site["position"][::2], deck[::2])]
        ordered.append((x * dz - z * dx > 0, x * dx + z * dz, site))
    ordered.sort(key=lambda row: row[:2])
    run.check(len(ordered) == len(windows["boards"]), "Missing repair trigger")
    accessible = [(right, abs(offset), h) for (right, offset, h), count in
                  zip(ordered, windows["boards"]) if count < 5]
    for inward in (0.4, 0.22, 0.56):
        for right, _, site in sorted(accessible, key=lambda row: row[1]):
            aim = site["position"]
            shift = inward if right else -inward
            point = [aim[0] + shift * z, deck[1], aim[2] - shift * x]
            try:
                state = _floor(run, point, radius=0.48, aim=aim)
            except ValidationFailure as error:
                if not str(error).startswith("No supporting floor"):
                    raise
                continue
            if state["interaction"]["target"] != site["entity"]:
                continue
            focused = next(s for s in state["map_interactions"] if s["entity"] == site["entity"])
            run.use(focused, stage=False)
            completed = run.wait(lambda s: _bus(s)["windows"]["repaired"] > windows["repaired"],
                                 seconds=5)
            run.capture("tranzit_window_repair")
            return _bus(completed)["windows"]["repaired"] - windows["repaired"]
    raise ValidationFailure(f"No damaged window in reach inside the bus: {windows}")


def _blade(run):
    _loadout(run, "weapon.knife_ballistic_zm", "weapon.m14_zm")
    ready = run.wait(lambda s: s["firing"]["ready"] and
                     s["player"]["weapon"] == "weapon.knife_ballistic_zm", seconds=5)
    aim = ready["player"]["feet"]
    run.face(aim, label="Look down at the bus deck")
    before = run.state()
    run.client.input(2, ["fire"], aim=aim, label="Embed one ballistic knife in the bus")
    fired = run.wait(lambda s: s["retrieval"]["embedded"] > before["retrieval"]["embedded"],
                     seconds=4)
    run.check(fired["retrieval"]["mounted"] > before["retrieval"]["mounted"],
              "The deck impact did not anchor to the bus")
    run.capture("tranzit_ballistic_knife")
    if fired["retrieval"]["retrieved"] == before["retrieval"]["retrieved"]:
        run.client.input(1, ["reload"], aim=aim, label="Reload to recover the fired blade")
    recovered = run.wait(lambda s: s["retrieval"]["retrieved"] > before["retrieval"]["retrieved"]
                         and s["firing"]["ready"], seconds=6)
    run.check(recovered["firing"]["reserve"] == before["firing"]["reserve"]
              and recovered["firing"]["magazine"] == 1 and not recovered["retrieval"]["blades"],
              "Fired blade was not returned to inventory")
    return dict(embedded=fired["retrieval"]["mounted"], recovered=recovered["retrieval"]["retrieved"],
                reserve=recovered["firing"]["reserve"])


def _passenger(run):
    bus = _bus(run.state())
    boarded = _floor(run, bus["deck"], radius=1, aim=bus["driver"])
    run.check(_bus(boarded)["passenger"], "The bus did not recognize a passenger on its deck")
    run.capture("tranzit_bus_interior")
    windows = _bus(boarded)["windows"]
    run.check(windows["rendered"] >= sum(windows["boards"]),
              f"An intact window plank has no animation binding: {windows}")
    pistol = next(w for w in boarded["wall_buys"] if w["weapon"] == "weapon.beretta93r_zm")
    run.check(pistol["enabled"] and pistol["price"] == 1000, "B23R ceiling purchase unavailable")
    run.face(pistol["position"], label="Look up at the B23R above the aisle")
    before = run.state()
    bought = run.use(dict(pistol, prompt="Buy the B23R aboard the bus"), stage=False)
    run.check(before["round"]["points"] - bought["round"]["points"] == 1000,
              "Incorrect price for the B23R")
    run.wait(lambda s: s["player"]["weapon"] == pistol["weapon"], seconds=5)
    blade = _blade(run)
    _loadout(run, "weapon.ray_gun_upgraded_zm", "weapon.m14_zm")
    departure = _defend_bus(run, lambda b: b["mph"] > 5, 140)
    run.check(_bus(departure)["passenger"], "Lost platform support while departing the depot")
    run.capture("tranzit_bus_departure")
    arrival = _defend_bus(run, lambda b: b["stopped"] == "diner", 150)
    final = _bus(arrival)
    run.check(final["stopped"] == "diner" and final["passenger"],
              f"Did not ride through the tunnel to the diner: {final}")
    return {"distance_m": final["metres"] - bus["metres"],
            "seconds_aboard": final["ride_seconds"] - bus["ride_seconds"],
            "stops": final["visits"], "scrapes": final["scrapes"],
            "pistol": pistol["weapon"], "blade": blade, "before_departure": windows,
            "windows": final["windows"], "repaired": _repair_window(run, arrival),
            "kills": arrival["evidence"]["kills"] - boarded["evidence"]["kills"]}


def _diner_roof(run):
    hatch = _fit_bus(run, "bushatch", "install diner roof hatch", "diner_hatch")
    run.check(not _bus(run.state())["hatch"], "A single hatch opened both roofs")
    run.use(_site(run, "climb through diner hatch"))
    run.client.input(92, label="Climb to the roof of the Diner")
    top = run.state()
    run.check(top["player"]["feet"][1] > 3.3 and top["player"]["grounded"],
              "The Diner ladder did not reach the upper deck")
    buy = next(site for site in top["wall_buys"] if site["weapon"] == "weapon.tazer_knuckles_zm")
    run.face(buy["position"], label="Inspect the rooftop Galvaknuckles")
    run.capture("tranzit_diner_roof")
    after = run.use(dict(buy, prompt="Buy Galvaknuckles"))
    run.check(after["melee"] == buy["weapon"] and buy["price"] == 6000 and
              top["round"]["points"] - after["round"]["points"] == 6000,
              "Could not buy Galvaknuckles on the roof")
    return dict(hatch=hatch, roof=top["player"]["feet"], melee=after["melee"])


def _final_swipe(run, state):
    """Return visit after completing a three-map campaign on one side."""
    before = state["profile"]
    run.check(before["towers"] == [run.side] * 3, "Towers must belong to the selected side")
    run.check("sq_common" in state["assembly"]["completed"] and all(before["tables"]),
              "Returning player has no persistent Navcard Table")
    run.check(not before[f"linked_{run.side}"], "Campaign was linked before the last swipe")
    site = _site(run, "insert Navcard")
    read = _at_table(run, site)
    after = read["profile"]
    run.check(after["applied"] and after["card"] is None and all(after["swipes"]),
              "Final reader did not consume the Buried Navcard")
    run.check(after[f"linked_{run.side}"] and after["towers"] == before["towers"],
              "Last swipe failed to link all three matching towers")
    run.capture(f"tranzit_linked_{run.side}")
    return dict(visit="return_to_reader", before=before, after=after, point=site["position"])


def foundation(run):
    start = run.state()
    profile = start["profile"]
    if (profile["card"] == "buried" and profile["swipes"] == [False, True, True]
            and all(profile["towers"])):
        return _final_swipe(run, start)
    state = _at_depot(run)
    run.check(_bus(state)["visits"][0] == 1, "Missed the opening arrival")
    run.check(_avo(state)["state"] == "chamber", "Reactor inmate already released")
    _stock(run)
    run.use(_site(run, "open bus doors"))
    run.check(_bus(run.state())["open"], "Door use did not open the bus")
    _throw(run, "Shut down the bus at the depot")
    stalled = run.wait(lambda s: _bus(s)["emp"] > 0, seconds=3)
    run.check(_bus(stalled)["emp"] > 86, "Bus did not receive its 90-second shutdown")
    run.face(_bus(stalled)["deck"], label="Inspect the stalled vehicle")
    run.capture("tranzit_bus_emp")
    turbine = run.build("turbine")
    _loadout(run, "weapon.ray_gun_upgraded_zm", "weapon.m14_zm")
    fittings = [
        _fit_bus(run, "cattlecatcher", "attach plow to bus", "plow"),
        _fit_bus(run, "busladder", "attach ladder to bus", "ladder"),
    ]
    # These are exclusive uses of the one roof part. A fresh campaign
    # upgrades the bus. Bringing the Buried card back covers the Diner path.
    diner = state["profile"]["card"] == "buried"
    if not diner:
        fittings.append(_fit_bus(run, "bushatch", "install bus roof hatch", "hatch"))
    run.use(_site(run, "climb bus ladder"))
    run.client.input(92, label="Climb to the roof")
    roof = run.state()
    run.check(_bus(roof)["passenger"] and roof["player"]["feet"][1] > _bus(roof)["deck"][1] + 2,
              "Ladder did not reach the roof")
    run.check(not any(w["enabled"] and w["weapon"] == "weapon.beretta93r_zm"
                      for w in roof["wall_buys"]), "B23R is reachable through the roof")
    run.capture("tranzit_roof")
    stop = _bus(run.state())
    run.check(stop["stopped"] == "depot", "Bus left before boarding")
    if stop["open"]:
        run.use(_site(run, "close bus doors"))
    travel = _passenger(run)
    alternate = _diner_roof(run) if diner else None
    local_doors = _local_doors(run)
    return dict(bus_parts=fittings, diner=alternate, power_doors=local_doors, turbine=turbine,
                emp_seconds=_bus(stalled)["emp"], trip=travel)


def _blast_vault(run):
    _loadout(run, "weapon.usrpg_upgraded_zm", "weapon.m14_zm")
    run.client.input(65, label="Ready the launcher")
    vaults = [d for d in run.state()["tranzit"]["doors"] if d["kind"] == "explosive"]
    vaults.sort(key=lambda d: d["flag"] != "OnTowBanVault")
    run.check(len(vaults) == 2, "Expected both bank vaults")
    for vault in vaults:
        target = vault["target"]
        point = vault["point"]
        run.stage(point)
        run.client.input(65, aim=point, label="Face the vault hinge")
        for _ in range(3):
            run.client.input(5, ["fire"], aim=point, label="Breach the bank vault")
            run.client.input(75, aim=point)
            if _door(run.state(), target)["open"]:
                break
            run.client.input(160, ["reload"], aim=point, label="Reload for the next breach")
        run.check(_door(run.state(), target)["open"], f"Explosive hit failed to breach {target}")
    run.capture("tranzit_bank_breach")
    return [v["flag"] for v in vaults]


def _exchange(run):
    account = run.state()["exchange"]
    opening = account["balance"]
    deposit = run.use(run.find(lambda s: s["prompt"].startswith("deposit 1,000")))
    run.check(deposit["exchange"]["balance"] == opening + 1000, "No bank deposit")
    withdrawal = run.use(run.find(lambda s: s["prompt"].startswith("withdraw 1,000")))
    run.check(withdrawal["exchange"]["balance"] == opening, "Bank withdrawal not recorded")
    run.check(withdrawal["round"]["points"] >= deposit["round"]["points"] + 900,
              "Incorrect withdrawal fee")
    _loadout(run, "weapon.m14_zm", "weapon.ak74u_zm")
    run.client.input(55, label="Prepare a weapon for the farmhouse locker")
    stored = run.use(_site(run, "store weapon"))
    run.check(stored["exchange"]["stored"] == "weapon.m14_zm", "Weapon was not stored")
    available = run.wait(lambda s: s["firing"]["ready"] and any(p["enabled"] and p["prompt"].startswith("retrieve")
                                        for p in s["map_interactions"]), seconds=10)
    recovered = run.use(next(p for p in available["map_interactions"]
                             if p["enabled"] and p["prompt"].startswith("retrieve")))
    run.check(not recovered["exchange"]["stored"] and
              recovered["player"]["weapon"] == "weapon.m14_zm", "Locker failed to return the rifle")
    return dict(deposit=1000, withdrawal=900, stored=stored["exchange"]["stored"])


def _at_table(run, site):
    # Approach the west leg from under the pylon. Standing on the other
    # side exposes the player to a Denizen during the three-second build.
    x, y, z = site["position"]
    for dz in (0, 0.8, -0.8, 1.3, -1.3):
        state = _floor(run, [x + 1.35, y - 1.45, z + dz], radius=0.75, aim=site["position"])
        if state["interaction"]["target"] == site["entity"] and not _fog(state)["in_fog"]:
            return run.use(site, stage=False)
    raise ValidationFailure("Cannot reach the Navcard Table from inside the pylon")


def _table(run):
    parts = [s for s in run.state()["map_interactions"]
             if s["part"] and s["part"]["recipe"] == "sq_common"]
    run.check(len(parts) == 4, "Missing Navcard Table components")
    for part in parts:
        source = part["part"]["source"]
        held = run.use(part)["assembly"]["held"]
        run.check(any(p and p["source"] == source for p in held), "Failed to carry a table part")
        assembled = _at_table(run, run.find(lambda s: s["bench"] == "sq_common"))["assembly"]
        run.check(any(p["source"] == source for p in assembled["attached"]),
                  f"Missing Navcard Table component {source}")
    run.check("sq_common" in assembled["completed"], "Navcard Table still incomplete")
    run.capture("built_sq_common")
    return [s["part"]["model"] for s in parts]


def _navcard(run):
    state = run.state()
    table = "persistent"
    if "sq_common" not in state["assembly"]["completed"]:
        table = _table(run)
    profile = run.state()["profile"]
    if not profile["applied"] and profile["card"] == "buried":
        profile = _at_table(run, _site(run, "insert Navcard"))["profile"]
        run.check(profile["applied"], "The Buried Navcard was rejected")
    if profile["card"] != "tranzit":
        state = run.use(run.find(lambda s: s["enabled"] and s["prompt"].endswith("TranZit Navcard")))
        profile = state["profile"]
        run.check(profile["card"] == "tranzit", "Could not carry the TranZit Navcard")
    if not profile["applied"]:
        state = _at_table(run, _site(run, "insert Navcard"))
        run.check(not state["profile"]["applied"] and state["profile"]["card"] == "tranzit",
                  "The local Navcard must be retained and rejected by this reader")
    return dict(parts=table, card=profile["card"], accepted_buried=profile["applied"])


def _reactor(run):
    switch = run.build("powerswitch", take=False)
    elapsed = run.power()
    state = run.state()
    if _avo(state)["state"] == "wait_for_player":
        run.client.input(125, aim=_avo(state)["position"], label="Look into the raised core")
    cloud = run.wait(lambda s: _avo(s)["state"] == "cloud", seconds=8)
    run.check(any(d["kind"] == "mains" and d["open"] for d in cloud["tranzit"]["doors"]),
              "Power failed to release the warehouse")
    run.check(all(l["powered"] for l in cloud["tranzit"]["lamps"]), "Safety lamps did not turn on")
    run.capture("tranzit_reactor_release")
    return dict(parts=switch, seconds=elapsed, return_round=_avo(cloud)["return_round"])


def _teddies(run):
    for _ in range(3):
        run.use(_site(run, "activate teddy bear"))
    state = run.wait(lambda s: s["tranzit"]["world"]["activated"], seconds=12)
    run.check(state["tranzit"]["world"]["teddies"] == 3, "Missing a teddy bear")
    return 3


def _television(run):
    point = run.state()["tranzit"]["television"]["position"]
    _floor(run, point, radius=0.84, aim=point)
    run.use(_site(run, "tune the television"), stage=False)
    run.wait(lambda s: s["tranzit"]["television"]["tuned"] and
             s["tranzit"]["television"]["cooldown"] == 0, seconds=3)
    state = run.use(_site(run, "listen to the distress signal"), stage=False)
    run.check(state["tranzit"]["television"]["messages"] == 1, "No farmhouse distress signal")
    # The cross-map return visit also plays each of the four survivor
    # messages. Respect the full sixty-second retuning delay.
    if state["profile"]["applied"]:
        for expected in range(2, 6):
            state = run.wait(lambda s: s["tranzit"]["television"]["cooldown"] == 0, seconds=65)
            if not any(s["enabled"] and s["prompt"] == "listen to the distress signal"
                       for s in state["map_interactions"]):
                _floor(run, point, radius=0.84, aim=point)
            state = run.use(_site(run, "listen to the distress signal"))
            run.check(state["tranzit"]["television"]["messages"] == expected,
                      f"Distress signal {expected} did not play")
        run.capture("tranzit_distress_messages")
    return state["tranzit"]["television"]


def _pack(run):
    parts = run.build("pap", take=False)
    run.check(_door(run.state(), "lab_secret_hatch")["open"], "Pack room closed during assembly")
    machine = target_of(run.state(), "pack_a_punch")
    run.stage(machine["position"], entity=machine["entity"])
    before = run.wait(lambda s: s["firing"]["ready"], seconds=5)
    run.check(before["player"]["weapon"] == "weapon.m14_zm", "Missing the recovered M14")
    deposited = use_target(run.client, machine, "Upgrade the farmhouse locker rifle")
    run.check(before["round"]["points"] - deposited["round"]["points"] == 5000,
              "Incorrect Pack-a-Punch price")
    run.capture("tranzit_pack_insertion")
    run.wait(lambda s: s["interaction"]["target"] == machine["entity"]
             and "collect" in s["interaction"]["prompt"].lower(), seconds=10)
    run.capture("tranzit_pack_a_punch")
    use_target(run.client, machine, "Retrieve the upgraded rifle")
    result = run.wait(lambda s: s["player"]["weapon"] == "weapon.m14_upgraded_zm", seconds=5)
    return dict(parts=parts, weapon=result["player"]["weapon"])


def _happy_hour(run):
    start = run.state()
    run.check(not start["power"]["on"], "Perks require isolated turbine power at this stage")
    machines = {p["perk"]: p for p in start["perk_machines"]}
    drinks = {}
    for name, front, price in (("perk.quick_revive", (0, 1, -0.8), 500),
                               ("perk.speed_cola", (-0.8, 1, 0), 3000)):
        machine = machines[name]
        if name == "perk.speed_cola":
            run.check(not machine["enabled"], "Speed Cola already running without power")
            device = _deploy_at(run, "turbine", machine["position"])
        ready = run.wait(lambda s: any(p["enabled"] and p["perk"] == name
                                       for p in s["perk_machines"]), seconds=5)
        aim = [v + offset for v, offset in zip(machine["position"], front)]
        run.stage(machine["position"], aim=aim, entity=machine["entity"], reach=machine["reach"])
        after = run.use(dict(machine, position=aim, enabled=True, seconds=0,
                             prompt=f"Drink {name} before powering the reactor"), stage=False)
        run.check(ready["round"]["points"] - after["round"]["points"] == price,
                  f"Wrong price for {name}")
        run.wait(lambda s: name in s["player"]["perks"] and s["firing"]["ready"], seconds=9)
        drinks[name] = price
        if name == "perk.speed_cola":
            _recover(run, device)
    run.check("ZM_HAPPY_HOUR" in run.state()["tranzit"]["achievements"], "No Happy Hour award")
    return drinks


def preparation(run):
    drinks = _happy_hour(run)
    reactor = _reactor(run)
    equipment = {}
    for recipe in ("riotshield_zm", "turret", "electric_trap"):
        parts = run.build(recipe)
        # Move outside the crowded workbench niche. Both the floor
        # normal and the placement volume are checked by the device.
        device = _deploy_at(run, recipe, run.state()["player"]["feet"])
        equipment[recipe] = dict(parts=parts, remaining=device["remaining"],
                                 durability=_recover(run, device))
    vaults = _blast_vault(run)
    bank = _exchange(run)
    gate = _door(run.state(), "lab_secret_hatch")
    device = _deploy_at(run, "turbine", gate["point"])
    run.wait(lambda s: _door(s, "lab_secret_hatch")["open"], seconds=5)
    pack = _pack(run)
    _recover(run, device)
    return dict(drinks=drinks, power=reactor, devices=equipment, vaults=vaults, bank=bank, pack=pack,
                navcard=_navcard(run), teddy_bears=_teddies(run), television=_television(run),
                hazards=_hazards(run))


def _safe_mine(run, origin):
    for i in range(8):
        target = [origin[0] + math.sin(i * math.pi / 4), origin[1], origin[2] + math.cos(i * math.pi / 4)]
        run.face(target, label="Aim Claymore along a flat part of the floor")
        run.client.input(18, ["mine"], aim=target, label="Plant a Claymore on dry ground")
        run.client.input(79)
        candidates = [s for s in run.state()["map_interactions"]
                      if s["enabled"] and s["prompt"] == "pick up Claymore"]
        if candidates:
            return min(candidates, key=lambda s: math.dist(origin, s["position"]))
    raise ValidationFailure("No dry placement accepted a Claymore")


def equipment(run):
    """Short independent regression for inventory returns and lava safety."""
    bus = _bus(_at_depot(run))
    _floor(run, bus["deck"], radius=1, aim=bus["driver"])
    blade = _blade(run)
    _loadout(run, "weapon.m14_zm")
    wall = next(w for w in run.state()["wall_buys"] if w["weapon"] == "weapon.claymore_zm")
    run.stage(wall["position"], entity=wall["entity"], reach=wall["reach"])
    run.capture("tranzit_claymore_chalk")
    run.use(dict(wall, prompt="Buy Claymores at the Farm"))
    run.client.input(70, label="Watch the newly exposed Claymores slide into place")
    run.capture("tranzit_claymore_wall")
    feet = run.state()["player"]["feet"]
    mine = _safe_mine(run, feet)
    run.capture("tranzit_mine_return")
    run.use(mine)
    run.wait(lambda s: s["retrieval"]["mines_recovered"] == 1, seconds=3)
    mine = _safe_mine(run, run.state()["player"]["feet"])
    _throw(run, "Disable the mine with a real EMP")
    state = run.wait(lambda s: s["retrieval"]["mines_disarmed"] == 1, seconds=5)
    run.check(all(s["entity"] != mine["entity"] for s in state["map_interactions"]),
              "Disarmed Claymore retained a pickup")
    return dict(blade=blade, returned=state["retrieval"]["mines_recovered"],
                disabled=state["retrieval"]["mines_disarmed"],
                lava=_lava_equipment(run, stocked=True))


def _lava_equipment(run, *, stocked=False):
    # Hand-thrown offhands and launcher grenades become duds. An unsafe
    # Claymore takes its short fuse instead.
    if not stocked:
        wall = next(w for w in run.state()["wall_buys"] if w["weapon"] == "weapon.claymore_zm")
        run.use(dict(wall, prompt="Buy Claymores at the Farm"))
    _loadout(run, "weapon.m32_zm", "weapon.m14_zm")
    _stock(run)
    staged = _floor(run, [37.389, -1.549, 10.135], radius=0.48)
    before = staged["tranzit"]["world"]
    feet = staged["player"]["feet"]
    run.face(feet, label="Aim War Machine at the lava seam")
    run.client.input(2, ["fire"], aim=feet, label="Shoot one launcher grenade into lava")
    run.wait(lambda s: s["tranzit"]["world"]["grenade_duds"] > before["grenade_duds"],
             seconds=4)
    run.wait(lambda s: s["firing"]["ready"], seconds=4)
    # The floor over the fissure supports players but lets grenades drop
    # through. Toss along the seam so a 250 ms poll catches the live EMP.
    for x, z, dz in ((37.4, 6.25, 7.8), (36.4, 14.4, -7.8), (38., 6., 7.8)):
        try:
            staged = _floor(run, [x, -1.55, z], radius=0.73)
        except ValidationFailure as error:
            if not str(error).startswith("No supporting floor"):
                raise
            continue
        eye = staged["player"]["eye"]
        # The EMP leaves the eye, with projectileSpeed and projectileSpeedRelativeUp
        # measured along the view axes and projectileSpeedUp along world up.
        time = 0.25
        forward = time * 1200 * 0.0254
        up = time * 180 * 0.0254
        drop = 0.5 * 20.32 * time**2 - time * 2 * 0.0254
        pitch = math.asin((-1.55 - eye[1] + drop) / math.hypot(forward, up)) - math.atan2(up, forward)
        _throw(run, "Throw an EMP grenade across the burning ground",
               target=[eye[0], eye[1] + abs(dz) * math.tan(pitch), eye[2] + dz])
        run.client.input(75, label="Wait through the grenade fuse")
        if run.state()["tranzit"]["world"]["grenade_duds"] >= before["grenade_duds"] + 2:
            break
    else:
        raise ValidationFailure("No thrown EMP was disabled by the lava")
    run.capture("tranzit_lava_dud")
    feet = _floor(run, [37.389, -1.549, 10.135], radius=0.48)["player"]["feet"]
    for i in range(8):
        target = [feet[0] + math.sin(i * math.pi / 4), feet[1], feet[2] + math.cos(i * math.pi / 4)]
        run.face(target, label="Aim Claymore along the seam")
        run.client.input(18, ["mine"], aim=target, label="Plant the Claymore in lava")
        run.client.input(45)
        after = run.state()["tranzit"]["world"]
        if after["unsafe_mines"] > before["unsafe_mines"]:
            run.check(after["mines_detonated"] > before["mines_detonated"], "Unsafe mine did not blow")
            return dict(duds=after["grenade_duds"] - before["grenade_duds"],
                        unsafe_mines=after["unsafe_mines"] - before["unsafe_mines"])
    raise ValidationFailure("Could not plant a Claymore on the Town seam")


def _hazards(run):
    _loadout(run, "weapon.ak74u_zm", "weapon.m14_zm")
    run.client.input(55, label="Prepare a rifle for the Town windows")
    world = run.state()["tranzit"]["world"]
    panes = world["intact_glass"]
    run.check(panes, "No breakable panes in Town")
    broken = None
    for pane in sorted(panes, key=lambda p: p[1]):
        x, y, z = pane
        for dx, dz in ((3, 0), (-3, 0), (0, 3), (0, -3)):
            try:
                _floor(run, [x + dx, y - 2.1, z + dz], radius=1.5, aim=pane)
            except ValidationFailure as error:
                if not str(error).startswith("No supporting floor"):
                    raise
                continue
            run.client.input(8, ["fire"], aim=pane, label="Shoot the glass pane")
            run.client.input(14, aim=pane)
            if pane not in run.state()["tranzit"]["world"]["intact_glass"]:
                broken = pane
                break
        if broken is not None:
            break
    run.check(broken is not None, "No Town window responded to gunfire")
    run.capture("tranzit_glass")
    # A shallow seam at Town, a larger pool by the depot and the Diner road.
    # Probe positions at ground level, away from off-map kill triggers.
    for point in ([37.389, -1.549, 10.135], [33.96, -1.727, -4.724],
                  [-170.13, -2.413, -121.184], [-46.355, -1.016, 155.144]):
        start = run.state()
        baseline = start["tranzit"]["world"]["burns"]
        try:
            _floor(run, point, radius=1.5, aim=[point[0] + 1.4, point[1], point[2]])
        except ValidationFailure as error:
            if not str(error).startswith("No supporting floor"):
                raise
            continue
        run.client.input(75, label="Stand in the lava for two burn ticks")
        observed = run.state()["tranzit"]["world"]
        if observed["burns"] >= baseline + 2 and observed["burn_remaining"] > 0:
            run.capture("tranzit_lava")
            extra = _lava_equipment(run) if start["profile"]["applied"] else None
            return dict(glass=broken, lava=point, burns=observed["burns"] - baseline,
                        equipment=extra, morse=observed["morse_pulses"])
    raise ValidationFailure("No repeated damage from lava contacts")


def _shield(run):
    player = run.state()["player"]
    eye = player["eye"]
    for i in range(8):
        angle = player["yaw"] + i * math.pi / 4
        aim = [eye[0] - 2 * math.sin(angle), eye[1] - 1, eye[2] - 2 * math.cos(angle)]
        run.face(aim, label="Prepare to set down the shield")
        run.client.input(1, ["buildable", "interact"], aim=aim, label="Set down the shield")
        run.client.input(7, aim=aim)
        device = next((d for d in run.state()["devices"] if d["recipe"] == "riotshield_zm"), None)
        if device:
            return device
    raise ValidationFailure("Could not place the shield on the floor")


def _remove_claws(run):
    # Queue the presses on adjacent input ticks. Returning to the BRP
    # client between each swing adds an entire render frame at high speed.
    for _ in range(5):
        if "attachment" not in _fog(run.state()):
            return
        run.client.send([dict(op="input", ticks=ticks, held=buttons)
                         for _ in range(5) for ticks, buttons in ((1, ["melee"]), (11, []))],
                        label="Strike the attached Denizen")
    run.check("attachment" not in _fog(run.state()), "A Denizen is still attached")


def _denizens(run):
    if run.state()["melee"] != "weapon.tazer_knuckles_zm":
        _loadout(run, "weapon.tazer_knuckles_zm")
    state = run.state()
    before = _fog(state)
    # A riser in the field east of the pylon, outside the lamp's protection.
    encounter = [248.844, -5.456, 27.711]
    _floor(run, encounter, aim=[240, -3.84, 25])
    run.wait(lambda s: _fog(s)["in_fog"], seconds=3)
    captured = False
    for _ in range(4):
        entered = run.wait(lambda s: "attachment" in _fog(s), seconds=24)
        if not _fog(entered)["near_miss"]:
            run.capture("tranzit_denizen_hint")
            # In solo the first scratch makes this Denizen release its grip.
            # The next one stays attached until defeated with melee.
            run.wait(lambda s: _fog(s)["near_miss"], seconds=3)
            continue
        if not captured:
            run.client.input(22, label="Let the Denizen finish grabbing the player")
            run.capture("tranzit_denizen")
            captured = True
        if _fog(entered)["escaped"] == before["escaped"]:
            _remove_claws(run)
        if _fog(run.state())["escaped"] > before["escaped"]:
            break
    run.check(_fog(run.state())["escaped"] > before["escaped"], "No Denizen killed by melee")
    lamp = next(l for l in state["tranzit"]["lamps"] if l["name"] == "cornfield")
    run.check(lamp["powered"], "Cornfield lamp is off")
    run.wait(lambda s: "attachment" in _fog(s), seconds=24)
    _floor(run, lamp["point"], radius=1.2)
    run.wait(lambda s: _fog(s)["portals_created"] > before["portals_created"], seconds=10)
    run.capture("tranzit_portal")
    run.client.input(7, ["jump"], label="Jump into the Denizen portal")
    arrived = run.wait(lambda s: _fog(s)["teleports"] > before["teleports"], seconds=6)
    distance = math.dist(lamp["point"], arrived["player"]["feet"])
    run.check(distance > 5, "Portal returned the player to the origin")
    return dict(melee_escapes=_fog(arrived)["escaped"], portals=_fog(arrived)["portals_created"],
                destination=arrived["player"]["feet"], distance_m=distance)


def _cross_bridge(run):
    bridge = run.state()["tranzit"]["bridge"]
    x, y, z = bridge["trigger"]
    if not bridge["collapsed"]:
        for height in (0.9, 2.1, 3.5, 4.8):
            try:
                _floor(run, [x, y - height, z])
            except ValidationFailure as error:
                if not str(error).startswith("No supporting floor"):
                    raise
                continue
            run.client.input(100, label="Trigger the bridge collapse")
            if run.state()["tranzit"]["bridge"]["collapsed"]:
                break
    after = run.state()["tranzit"]["bridge"]
    run.check(after["collapsed"], "Bridge trigger did not rotate the sections")
    run.capture("tranzit_bridge")
    return after


def _pylon(run, offset=0):
    x, y, z = _tower(run.state())["origin"]
    # The trigger position is approximately one standing height above the ground.
    for px, pz in ((offset, 0), (offset, 1), (offset, -1), (0, offset)):
        try:
            state = _floor(run, [x + px, y - 1.25, z + pz], radius=1.25, aim=[x, y, z])
        except ValidationFailure as error:
            if not str(error).startswith("No supporting floor"):
                raise
            continue
        if _tower(state)["inside"]:
            return state
    raise ValidationFailure("Could not stand in the central tower volume")


def _jet(run):
    parts = run.build("jetgun_zm")
    run.wait(lambda s: s["tranzit"]["jet"]["equipped"] and s["firing"]["ready"], seconds=6)
    start = _pylon(run)
    if run.side == "richtofen":
        run.check(_tower(start)["richtofen"]["cold"], "Jet Gun did not enter the tower cold")
    run.client.input(197, ["fire"], label="Bring the Jet Gun up to speed under the tower")
    halfway = run.state()["tranzit"]["jet"]
    # Sample recorded peaks. BRP may read several frames after the engine
    # starts coasting, when current heat and spin are already falling.
    run.check(halfway["peak_spin"] == 1 and halfway["pulses"] > 0,
              f"Jet Gun did not reach full speed: {halfway}")
    run.check(abs(halfway["peak_heat"] - 197 * 17 / 60) < 0.3,
              f"Jet Gun did not heat by 17 units per second: {halfway}")
    run.capture("tranzit_jetgun")
    run.client.input(197, ["fire"], label="Overheat the Jet Gun at the pylon")
    state = run.wait(lambda s: s["tranzit"]["jet"]["explosions"] == 1, seconds=3)
    jet = state["tranzit"]["jet"]
    run.check(jet["peak_heat"] == 100, "Jet Gun exploded before heat saturation")
    run.check(jet["scattered"] == 4 and "jetgun_zm" not in state["assembly"]["completed"],
              "The Jet Gun failed to return its four loose parts")
    if run.side == "richtofen":
        run.check(_tower(state)["richtofen"]["resonating"], "The tower did not accept the overheat")
    return dict(parts=parts, full_spin=halfway, explosion=jet)


def _switch_off(run):
    switch = _site(run, "turn off the power")
    start = run.use(switch)
    state = run.wait(lambda s: not s["power"]["on"], seconds=35)
    elapsed = _time(state) - _time(start)
    run.check(28 < elapsed < 34 and _tower(state)["cycled"], "Failed to reverse the 30-second reactor")
    run.check(not any(l["powered"] for l in state["tranzit"]["lamps"]), "A lamp stayed powered")
    run.check(not _tower(state)["richtofen"]["resonating"], "Richtofen progress survived power off")
    return elapsed


def _plant_turbines(run):
    devices = []
    for offset in (-2.4, 2.4):
        _take(run, "turbine")
        _remove_claws(run)
        state = _pylon(run, offset)
        device = run.deploy("turbine", aim=_tower(state)["origin"])
        devices.append(device)
    charged = run.wait(lambda s: _tower(s)["maxis"]["ready"], seconds=6)
    sources = _tower(charged)["maxis"]["sources"]
    run.check(all(sources) and math.dist(*sources) > 0.7, "Turbines must occupy separate locations")
    run.capture("tranzit_charged_tower")
    return devices


def upgrades(run):
    bridge = _cross_bridge(run)
    portal = _denizens(run)
    jet = _jet(run)
    evidence = dict(bridge=bridge, denizens=portal, jet=jet)
    if run.side == "maxis":
        evidence["power_down"] = _switch_off(run)
        evidence["tower_turbines"] = _plant_turbines(run)
    return evidence


def _alive(state):
    return [e for e in state["enemies"] if e["life"] == "ActorAlive" and e["health"] > 0]


def _near_spawn(run, state, point):
    if not state["round"]["pending"]:
        return
    near = min((p for p in state["spawn_candidates"] if p["zone"] == "zone.amb_cornfield"),
               key=lambda p: math.dist(p["position"], point), default=None)
    if near:
        run.client.send(dict(op="spawn_choice", candidate=near["candidate"]), allow_rejection=True,
                        label="Prefer a live cornfield riser for the pending spawn")


def _supply(run, state):
    if state["firing"]["magazine"] < 4:
        run.client.send(dict(op="assist", god=True, points=state["round"]["points"],
                             ammo=True, doors=False), label="Refill the assisted loadout")
        refill = run.state()["firing"]
        if refill["magazine"] == 0:
            run.client.input(155, ["reload"], label="Reload the launcher")


def _maintain_turbines(run, state):
    # A long spell of bad weather can outlast the batteries. Recovery
    # preserves their actual charge, so trade a worn unit at the Turret
    # bench and collect a fresh build from the Bus Depot.
    center = _tower(state)["origin"][0]
    for sign in (-1, 1):
        device = next((d for d in run.state()["devices"] if d["recipe"] == "turbine"
                       and (d["position"][0] - center) * sign > 0 and d["remaining"] > 0), None)
        if device:
            if device["remaining"] > 240:
                continue
            run.recover(device)
            _take(run, "turret")
        _take(run, "turbine")
        spot = _pylon(run, sign * 2.4)
        run.deploy("turbine", aim=_tower(spot)["origin"])
    _pylon(run)
    run.wait(lambda s: _tower(s)["maxis"]["ready"], seconds=5)


def _storm(run, captured):
    """Finish the round during a cornfield storm. This is the normal cloud RNG."""
    deadline = _time(run.state()) + 1800
    while True:
        ready = run.wait(lambda s: _avo(s)["state"] != "cloud" or
                         (_avo(s)["region"] == "cornfield" and _avo(s)["weather_seconds"] > 20) or
                         sum(d["recipe"] == "turbine" and d["remaining"] > 240
                             for d in s["devices"]) < 2,
                         seconds=max(1, deadline - _time(run.state())))
        if _avo(ready)["state"] != "cloud":
            return
        if sum(d["recipe"] == "turbine" and d["remaining"] > 240 for d in ready["devices"]) < 2:
            run.check(_time(ready) < deadline, "Storm never reached the cornfield")
            _maintain_turbines(run, ready)
            continue
        if not captured:
            run.capture("tranzit_cornfield_storm")
        return


def _waves(run, maxis):
    _loadout(run, "weapon.ray_gun_upgraded_zm", "weapon.m14_zm")
    _loadout(run, "weapon.tazer_knuckles_zm")
    start = _pylon(run)
    point = _tower(start)["origin"]
    last_progress = last_kill = _time(start)
    previous = (_tower(start)["richtofen"]["kills"], start["round"]["number"])
    deadline = last_progress + 2400
    captured_storm = False
    while True:
        state = run.state()
        now = _time(state)
        rich = _tower(state)["richtofen"]
        actor = _avo(state)
        if maxis and actor["state"] not in ("cloud", "exiting"):
            _pylon(run)
            return state
        if not maxis and rich["kills"] == rich["required"]:
            run.capture("tranzit_explosive_kills")
            return state
        progress = (rich["kills"], state["round"]["number"])
        if progress != previous:
            previous = progress
            last_progress = now
        run.check(now < deadline and now - last_progress < 220,
                  f"Combat stalled at {progress}, enemies {_alive(state)[:2]}")
        if "attachment" in _fog(state):
            _remove_claws(run)
            continue
        _near_spawn(run, state, point)
        alive = _alive(state)
        actors = [e for e in alive if e["emerged"] and e["visible"] and e["aim"]]
        if not actors:
            run.client.input(40, label="Wait for the next normal round admission")
            continue
        nearest = min(actors, key=lambda e: math.dist(point, e["position"]))
        span = math.dist(nearest["position"], point)
        if (maxis and actor["state"] == "cloud" and state["round"]["number"] + 1 == actor["return_round"]
                and state["round"]["pending"] == 0 and len(alive) <= 3
                and (actor["region"] != "cornfield" or actor["weather_seconds"] < 9)):
            _storm(run, captured_storm)
            captured_storm = True
            duration = _time(run.state()) - now
            deadline += duration
            last_progress += duration
            last_kill += duration
            continue
        if span >= TOWER_RANGE - 0.5 and now - last_kill < 32:
            run.client.input(45, aim=nearest["position"], label="Wait for the train to enter tower range")
            continue
        outside = span >= TOWER_RANGE
        if outside and math.dist(nearest["position"], state["player"]["position"]) > 20:
            run.stage(nearest["position"], aim=nearest["aim"])
        _supply(run, run.state())
        shoot_at(run.client, nearest["entity"], shots=2, label="Hit the zombies with a projectile")
        after = run.state()
        if after["evidence"]["kills"] > state["evidence"]["kills"]:
            last_kill = _time(after)
        if outside or not _tower(after)["inside"]:
            _pylon(run)


def _lure(run):
    """Keep an approach to the middle of the pylon open as the next wave enters."""
    start = run.state()
    center = _tower(start)["origin"]
    deadline = _time(start) + 150
    last_move = last_clear = _time(start)
    flank = 2.1
    kills = start["evidence"]["kills"]
    while True:
        state = run.state()
        now = _time(state)
        actor = _avo(state)
        run.check(now < deadline, f"Avogadro could not approach the tower: {actor}")
        if "attachment" in _fog(state):
            _remove_claws(run)
            continue
        if state["player"]["pitch"] > -1.4:
            run.face(state["player"]["feet"], label="Prepare the EMP before Avogadro gets close")
            continue
        if actor["in_tower"] and actor["state"] in ("chasing", "melee", "ranged"):
            if not _tower(state)["inside"]:
                _pylon(run)
                continue
            # The actor ignores an EMP while phasing. A sustained melee attack
            # or a fresh phase cooldown leaves time for the grenade's fuse.
            distance = math.dist(actor["position"], state["player"]["feet"])
            if (actor["state"] == "melee" and distance < 66 * 0.0254) or actor["phase"] >= 1.8:
                return state, state["evidence"]["kills"] - kills
        # A tight knot of zombies under the tower can close both gaps
        # between the turbines. Clear it with ordinary Ray Gun shots.
        guard = [e for e in _alive(state) if e["emerged"] and e["visible"] and e["aim"]
                 and math.dist(e["position"], center) < 7]
        if guard and now - last_clear > 6:
            nearest = min(guard, key=lambda e: math.dist(e["position"], state["player"]["position"]))
            _supply(run, state)
            shoot_at(run.client, nearest["entity"], shots=1, label="Clear a path to the turbines")
            last_clear = now
            continue
        if now - last_move > 24:
            _pylon(run, flank)
            flank = -flank
            last_move = now
            continue
        run.client.input(9, aim=state["player"]["feet"], label="Prepare to throw below the tower")


def _maxis(run):
    _stock(run)
    _waves(run, True)
    _stock(run)
    tower = _tower(run.state())
    run.check(tower["maxis"]["ready"], "Both tower turbines must be powered before the stun")
    x, y, z = _avo(run.state())["position"]
    run.face([x, y + 1.3, z], label="Watch Avogadro approach")
    run.capture("tranzit_avogadro")
    # The shot window can be shorter than a turn, especially at 4x speed.
    # Commit straight from the observed aiming pose. A miss costs one EMP
    # and requires waiting for the actual turbine outage to expire.
    cleared = 0
    for attempt in range(3):
        _stock(run)
        close, count = _lure(run)
        cleared += count
        _throw(run, "Stun Avogadro under the powered pylon", aimed=close)
        trapped = run.wait(lambda s: _tower(s)["maxis"]["trapped"] or _time(s) - _time(close) > 4,
                           seconds=7)
        if _tower(trapped)["maxis"]["trapped"]:
            break
        run.check(_avo(trapped)["stuns"] == _avo(close)["stuns"],
                  "Avogadro was stunned away from two live tower turbines")
        if attempt < 2:
            run.wait(lambda s: _tower(s)["maxis"]["ready"], seconds=100)
            _pylon(run)
    else:
        raise ValidationFailure("Avogadro evaded all three EMP throws")
    run.check(_avo(trapped)["stuns"] > 0, "No EMP defeat registered")
    run.capture("tranzit_maxis_trapped")
    chargers = [d for d in trapped["devices"] if d["recipe"] == "turbine"]
    run.check(len(chargers) == 2, "Tower devices gone after the pulse")
    links = []
    for device, name in zip(chargers, ("huntershack", "busdepot")):
        _recover(run, device)
        lamp = next(l for l in run.state()["tranzit"]["lamps"] if l["name"] == name)
        run.stage(lamp["point"])
        placed = run.deploy("turbine", aim=lamp["point"])
        links.append(placed["entity"])
        run.wait(lambda s: any(l["name"] == name and l["powered"]
                               for l in s["tranzit"]["lamps"]), seconds=5)
    return dict(avogadro=_avo(trapped), tower_sources=tower["maxis"]["sources"],
                cleared=cleared, links=links)


def _richtofen(run):
    state = _waves(run, False)
    progression = _tower(state)["richtofen"]
    _remove_claws(run)
    for i in range(3):
        before = _stock(run)
        site = _site(run, "prime an EMP grenade")
        after = run.use(site)
        armed = _tower(after)["richtofen"]["armed"]
        run.check(sum(armed) == i + 1 and after["tactical"]["count"] == before - 1,
                  "A planted charge must consume a real tactical grenade")
    _stock(run)
    fourth = _site(run, "throw an EMP grenade to detonate the linked charges")
    run.stage(fourth["position"])
    run.capture("tranzit_linked_emp")
    _throw(run, "Short the fourth safety light and trigger the other three charges")
    state = run.wait(lambda s: _tower(s)["complete"] == "richtofen", seconds=6)
    result = _tower(state)["richtofen"]
    run.check(len(set(result["disabled"])) == 4 and result["seconds_left"] > 0,
              "The four separate lamp losses missed their five-second window")
    run.check(result["spent"] == 3 and not any(result["armed"]), "Unspent EMP socket")
    return dict(kills=progression["kills"], rejected=progression["rejected"],
                lamps=result["disabled"], seconds_remaining=result["seconds_left"])


def _depot_crack(run):
    start = run.state()
    world = start["tranzit"]["world"]
    if start["round"]["number"] < 3:
        run.check(not world["depot_crack"], "The depot cracked before round three")
        return False
    x, y, z = world["depot_center"]
    # The check uses a vector from the player's feet. Aim horizontally
    # into the volume from a supported position inside the terminal.
    aim = [x, y + 1.55, z]
    _floor(run, [x - 6.5, y, z], radius=1.5, aim=aim)
    run.wait(lambda s: s["tranzit"]["world"]["depot_crack"], seconds=5)
    run.face([x, y, z], label="Inspect the cracked depot floor")
    run.capture("tranzit_depot_crack")
    return True


def finale(run):
    branch = _maxis(run) if run.side == "maxis" else _richtofen(run)
    done = run.wait(lambda s: _tower(s)["complete"] == run.side and
                    s["profile"]["tower"] == run.side, seconds=5)
    run.check(len(set(_tower(done)["active_lamps"])) == (2 if run.side == "maxis" else 4),
              "Incorrect number of quest lamps")
    after = run.wait(lambda s: _tower(s)["lightning"] > 0 and _tower(s)["runners"] >= 4 and
                     _tower(s)["rewards"] > 0, seconds=25)
    _pylon(run)
    run.capture(f"tranzit_tower_{run.side}")
    earned = after["tranzit"]["achievements"]
    run.check("ZM_TRANSIT_SIDEQUEST" in earned, "Tower of Babble achievement missing")
    return dict(branch=branch, tower=_tower(after), profile=after["profile"], achievements=earned,
                depot_cracked=_depot_crack(run),
                final_round=after["round"]["number"], total_kills=after["evidence"]["kills"])
