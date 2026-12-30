"""Single-session assisted Buried routes using in-world triggers and weapons.

The controller can stage the player on live, tested floors and equip ordinary
items. Sloth movement, damage, dialogue gates, rewards and puzzle timing belong
to the simulation, including both legs of the Maxis escort.
"""
import math

from client import ValidationFailure
from routes import shoot_at, target_of, use_target


def _game(state):
    return state["buried"]


def _quest(state):
    return _game(state)["quest"]


def _clock(state):
    return state["control"]["simulation_seconds"]


def _tag(run, prompt):
    site = next((s for s in run.state()["map_interactions"] if s["enabled"]
                 and not s["hint"] and s["prompt"].lower().startswith(prompt.lower())), None)
    run.check(site, f"Missing active Buried interaction: {prompt}")
    return site


def _gear(run, active, secondary=None):
    run.client.send(dict(op="loadout", active=f"weapon.{active}_zm",
                         secondary=None if not secondary else f"weapon.{secondary}_zm"),
                    label=f"Equip {active} using assisted loadout")


def _offset(origin, direction, length):
    return [p + length * d for p, d in zip(origin, direction)]


def _feet(run, points, aim, *, clear=False):
    for start in range(0, len(points), 64):
        samples = [dict(feet=p, aim=p, velocity=[0, 0, 0], view=aim,
                        include_tank=True, bullet_view=clear) for p in points[start:start+64]]
        hits = run.client.rpc("origins/validator/jump_probes", samples, timeout=15)["results"]
        for p, hit in zip(points[start:start+64], hits):
            if (hit["landed"] is None or not hit["clear"] or not hit["playable"]
                    or clear and not hit["view_clear"]):
                continue
            if abs(hit["feet"][1] - p[1]) <= 3.5:
                yield hit["staging_feet"]


def _move(run, feet):
    request = run.client.send(dict(op="teleport", feet=feet), allow_rejection=True,
                              label="Stage on a supported Buried floor")
    return request["phase"] == "executed"


def _place(run, point, *, aim=None, radius=1.25, clear=False):
    """Target the actual trigger with a narrow cone or a particular elevation."""
    x, y, z = point
    points = [[x + r * math.cos(i * math.pi / 4), y + h, z + r * math.sin(i * math.pi / 4)]
              for r in (0, 0.3, 0.7, 1, 1.25, 1.5, 2.0) if r <= radius
              for i in range(8 if r else 1) for h in (0.05, -0.65, 0.65, -1.35)]
    for feet in _feet(run, points, aim or point, clear=clear):
        if abs(feet[1] - y) < 2.5 and _move(run, feet):
            if aim:
                run.face(aim, minimum=12, label="Settle at the objective")
            else:
                run.client.input(12, label="Settle at the objective")
            return run.state()
    raise ValidationFailure(f"No supporting floor within {radius} m of {point}")


def _opening(run):
    state = run.state()
    start = _game(state)
    run.check(not start["catwalk"]["collapsed"], "Opening catwalk already collapsed")
    wall = next(w for w in state["wall_buys"] if w["weapon"] == "weapon.lsat_zm")
    points = state["round"]["points"]
    run.client.send(dict(op="assist", god=False, points=points, ammo=False, doors=False),
                    label="Test the opening with normal fall damage")
    ramp = [-74.88, 36.0, 2.24]
    edge = [-74.88, 38.0, 17.5]
    run.face(ramp)
    run.client.input(64, ["forward"], aim=ramp, label="Walk from spawn to the ramp")
    run.face(edge, minimum=18)
    aim = wall["position"]
    run.client.send([dict(op="input", ticks=ticks, held=buttons, aim=target)
                     for ticks, buttons, target in (
                         (35, ["forward", "sprint"], edge), (28, ["forward", "jump"], edge),
                         (51, [], aim), (36, ["forward", "sprint"], aim), (12, ["interact"], aim))],
                    label="Jump from the ramp, catch the catwalk and buy the LSAT")
    bought = run.wait(lambda s: s["player"]["weapon"] == wall["weapon"], seconds=5)
    run.check(points - bought["round"]["points"] == wall["price"], "Wrong LSAT price")
    run.wait(lambda s: _game(s)["catwalk"]["collapsed"], seconds=6)
    run.capture("buried_mine_collapse")
    landed = run.wait(lambda s: s["player"]["grounded"] and s["player"]["feet"][1] < 8,
                      seconds=10)
    run.check(landed["player"]["health"] == state["player"]["health"], "Damaged on mine slide")
    run.check(_game(landed)["breaches"] != 0, "Slide did not break through the floor")
    run.client.send(dict(op="assist", god=run.assists["god"], points=landed["round"]["points"],
                         ammo=False, doors=False), label="Resume the assisted route")
    for point in start["boards"]:
        before = _game(run.state())
        if point in before["boards"]:
            _place(run, point)
            run.wait(lambda s: point not in _game(s)["boards"], seconds=3)
    state = _game(run.state())
    run.check(state["breaches"] == 7, "Not all three breakaway floors collapsed")
    return dict(collapsed=state["catwalk"]["collapsed"], floors=len(start["boards"]),
                purchase=wall["weapon"], price=points - bought["round"]["points"],
                landing=landed["player"]["feet"], health=landed["player"]["health"])


def _gazebo(run):
    machine = target_of(run.state(), "pack_a_punch")
    aim = machine["position"]
    run.stage(aim, entity=machine["entity"])
    run.wait(lambda s: s["firing"]["ready"], seconds=5)
    first = run.state()["round"]
    deposited = use_target(run.client, machine, "Deposit the wall LSAT")
    run.check(first["points"] - deposited["round"]["points"] == 5000,
              "Wrong price for the first Pack-a-Punch upgrade")
    run.wait(lambda s: s["interaction"]["target"] == machine["entity"]
             and "collect" in s["interaction"]["prompt"].lower(), seconds=10)
    run.capture("buried_gazebo")
    use_target(run.client, machine, "Collect the upgraded LSAT")
    after = run.wait(lambda s: s["player"]["weapon"] == "weapon.lsat_upgraded_zm", seconds=5)
    goals = {"ZM_DLC3_FSIRT_AGAINST_THE_WALL", "ZM_DLC3_AWAKEN_THE_GAZEBO"}
    run.check(goals.issubset(after["achievements"]),
              f"Missing LSAT and Gazebo rewards: {after['achievements']}")
    return dict(weapon=after["player"]["weapon"], round=first["number"], goals=sorted(goals))


def _exchange(run):
    before = run.state()["exchange"]
    full = before["balance"] == 250000
    first = "withdraw 1,000" if full else "deposit 1,000"
    last = "deposit 1,000" if full else "withdraw 1,000"
    start = run.use(_tag(run, first))
    run.check(start["exchange"]["balance"] == before["balance"] + (-1000 if full else 1000),
              "Wrong bank transaction amount")
    end = run.use(_tag(run, last))
    run.check(end["exchange"]["balance"] == before["balance"], "Unbalanced bank account")
    _gear(run, "m14", "ak74u")
    verb = "swap weapon" if before["stored"] else "store weapon"
    run.wait(lambda s: any(t["enabled"] and t["prompt"] == verb
                           for t in s["map_interactions"]) and s["firing"]["ready"], seconds=6)
    stored = run.use(_tag(run, verb))["exchange"]
    run.check(stored["stored"] == "weapon.m14_zm", "Locker failed to store M14")
    verb = "swap weapon" if before["stored"] else "retrieve weapon"
    run.wait(lambda s: any(t["enabled"] and t["prompt"] == verb
                           for t in s["map_interactions"]) and s["firing"]["ready"], seconds=6)
    after = run.use(_tag(run, verb))
    run.check(after["exchange"]["stored"] == before["stored"], "Locker did not restore contents")
    run.check(any(i["id"] == stored["stored"] for i in after["player"]["inventory"]),
              "Failed to retrieve M14")
    return dict(balance=before["balance"], stored=stored["stored"], retrieved=True)


def _assemble_chalk(run):
    pieces = [s for s in run.state()["map_interactions"] if s["part"]
              and s["part"]["recipe"] == "chalk"]
    run.check(len(pieces) == 6, "Expected all six gun-store and starting chalks")
    for index, item in enumerate(pieces):
        run.use(item)
        after = run.use(_tag(run, "draw "))
        run.check(len(_game(after)["chalk"]) == index + 1, "Chalk drawing was not installed")
    drawn = _game(run.state())["chalk"]
    run.check(len({c["wall"] for c in drawn}) == len({c["weapon"] for c in drawn}) == 6,
              "Repeated wall or weapon on chalk drawings")
    return drawn


def _sloth(state):
    return _game(state)["sloth"]


def _supply(run, kind):
    label = f"pick up {kind}"
    state = run.wait(lambda s: any(t["enabled"] and t["prompt"].lower().startswith(
        (label, f"buy {kind} ")) for t in s["map_interactions"]), seconds=9)
    offered = next((t for t in state["map_interactions"] if t["enabled"]
                    and t["prompt"].lower() == label), None)
    after = run.use(offered or _tag(run, f"buy {kind} "))
    run.check(after["assembly"]["held"][1]["recipe"] == kind, f"Failed to carry {kind}")


def _give(run, kind):
    sloth = _sloth(run.state())
    aim = _offset(sloth["position"], [0, 1, 0], 1.1)
    run.face(aim, label=f"Offer {kind} to the giant")
    heading = _sloth(run.state())["facing"]
    angles = (0, 90, -90, 180, 45, -45, 135, -135) if kind == "candy" else (0, 16, -16, 24, -24)
    for angle in (None, *angles):
        if angle is not None:
            actor = _sloth(run.state())
            x, _, z = heading
            co, si = math.cos(math.radians(angle)), math.sin(math.radians(angle))
            radial = [x*co-z*si, 0, x*si+z*co]
            try:
                _place(run, _offset(actor["position"], radial, 1.25), radius=0.7)
            except ValidationFailure as error:
                if not str(error).startswith("No supporting floor"):
                    raise
                continue
            run.face(aim)
        site = _tag(run, f"give {kind}")
        run.face(site["position"])
        if run.state()["interaction"]["target"] != site["entity"]:
            continue
        try:
            state = run.use(site, stage=False)
        except ValidationFailure as error:
            if not str(error).startswith(("Lost focus on", "Rejected interaction")):
                raise
            continue
        run.check(state["assembly"]["held"][1] is None, "Offering was not accepted")
        return state
    raise ValidationFailure(f"The path to give {kind} is obstructed: {_sloth(run.state())}")


def _jail(run):
    run.use(_tag(run, "pick up Key"))
    state = run.use(_tag(run, "unlock the cell"))
    run.check(_sloth(state)["open"], "Cell lock never opened")
    _supply(run, "booze")
    run.wait(lambda s: _sloth(s)["phase"] == "Waiting", seconds=12)
    _place(run, _offset(_sloth(run.state())["position"], [0, 0, -1], 1.8), radius=0.7)
    _give(run, "booze")
    run.wait(lambda s: "jail" in _sloth(s)["barriers"], seconds=10)
    run.face(_offset(_sloth(run.state())["position"], [0, 1, 0], 1.6))
    run.capture("buried_jailbreak")
    return _sloth(run.state())["barriers"]


def foundation(run):
    # A return visit finishes the campaign after TranZit has accepted the
    # last Navcard. No tower or card flags are injected by the controller.
    state = run.state()
    if state["profile"]["linked_" + run.side]:
        run.check(_quest(state)["ending"]["available"] == run.side,
                  "The endgame machine did not recognize all three towers")
        return dict(profile=state["profile"], endgame=_endgame(run, state))
    return dict(opening=_opening(run), power_seconds=run.power(), gazebo=_gazebo(run),
                bank=_exchange(run),
                jailbreak=_jail(run), town=_town(run), chalk=_assemble_chalk(run))


def _lead(run, target):
    current = _place(run, target, radius=1.5)
    end = _clock(current) + 145
    checkpoint = _sloth(current)["position"]
    check_at = _clock(current) + 5
    while True:
        actor = _sloth(current)
        if actor["phase"] == "Waiting":
            return actor["position"]
        if _clock(current) >= end:
            break
        if _clock(current) >= check_at:
            if actor["phase"] == "Follow" and math.dist(checkpoint, actor["position"]) < 1.5:
                # Sloth stops at a horde. A melee nudge triggers his 4-second run.
                aim = _offset(actor["position"], [0, 1, 0], 1.1)
                for _ in _ring(run, actor["position"], aim, (0.89, 1.14), clear=False):
                    run.client.input(18, ("melee",), aim=aim, label="Prompt a run through the horde")
                    break
                _place(run, target, radius=1.5)
            checkpoint = actor["position"]
            check_at = _clock(current) + 5
        run.client.input(40, aim=actor["position"], label="Lead the giant to the obstacle")
        current = run.state()
    raise ValidationFailure(f"The giant could not follow to {target}: {_sloth(current)}")


def _charge(run, barrier):
    point, axis, name = barrier["position"], barrier["inward"], barrier["location"]
    for attempt, spacing in enumerate((2.45, 4, 1.65, 3.4)):
        _supply(run, "booze")
        approach = _offset(point, axis, -spacing)
        if name == "juggernaut_alley" and attempt == 0:
            # Walk through the jail exit before turning behind the lintel.
            _lead(run, [-14.22, 0.22, -14.74])
        if name == "stables_alley":
            # The stable ramp rises into an overhang. Approach from its base,
            # leading him down first on retries instead of charging uphill.
            for x, z in ((-18.92, 23.15), (-19.25, 23.29), (-18.55, 23.31)):
                if attempt or x != -18.92:
                    _lead(run, [-18.20, -0.68, 16.10])
                actor = _lead(run, [x, 0.18, z])
                if actor[0] < -17.48 and 20.35 < actor[2] < 21.57:
                    break
        else:
            actor = _lead(run, approach)
        # A charge runs away from the player. Line up behind the giant.
        dx = point[0] - actor[0]
        dz = point[2] - actor[2]
        length = math.hypot(dx, dz)
        heading = [dx / length, 0, dz / length]
        _place(run, _offset(actor, heading, -1.30), radius=1)
        _give(run, "booze")
        state = run.wait(lambda s: _sloth(s)["phase"] in ("Crash", "Break", "Roam")
                         or name in _sloth(s)["barriers"], seconds=12)
        if name in _sloth(state)["barriers"]:
            return attempt + 1
    raise ValidationFailure(f"Giant did not break {name}: {_sloth(run.state())}")


def _town(run):
    order = ["juggernaut_alley", "stables_alley", "gunstore", "candystore_alley",
             "church", "fountain", "mansion"]
    charges = {}
    for name in order:
        target = next((b for b in _game(run.state())["barricades"] if b["location"] == name), None)
        if target:
            charges[name] = _charge(run, target)
    state = _game(run.state())
    run.check(not state["barricades"] and state["fountain"]["courtyard"],
              "A barricade is still intact")
    run.check(state["supplies"]["booze_bought"], "Missed a saloon bottle purchase")
    run.capture("buried_courtyard_fountain")
    _supply(run, "candy")
    actor = _lead(run, [19, 0, -14])
    _place(run, _offset(actor, [0, 0, 1], 1.25), radius=1)
    _give(run, "candy")
    sloth = _sloth(run.wait(lambda s: _sloth(s)["tasks"] or _sloth(s)["phase"] == "Protect",
                            seconds=25))
    return dict(barricades=sloth["barriers"], attempts=charges, booze=state["supplies"]["booze_bought"],
                candy=sloth["candy"], task=sloth["tasks"] or [sloth["phase"]])


def _fire(run, target, label, *, ticks=2):
    run.wait(lambda s: s["firing"]["ready"], seconds=10)
    run.face(target, label=label)
    run.client.send([dict(op="input", ticks=ticks, held=["fire"], aim=target),
                     dict(op="input", ticks=4, held=[], aim=target)], label=label)
    return run.state()


def _piano(run):
    _gear(run, "knife_ballistic")
    piano = _game(run.state())["piano"]
    point = piano["board"]
    before = _place(run, piano["line"], aim=point)
    run.check(_game(before)["piano"]["behind"], "Missed the saloon chalk line")
    for correction in (0, 0.02, -0.02, 0.04, -0.04):
        eye = run.wait(lambda s: s["firing"]["ready"], seconds=6)["player"]["eye"]
        # The knife adds the native launch lift to the velocity at release.
        lift = math.dist(eye, point) * 2.286 / 55.372
        aim = _offset(point, [0, 1, 0], correction - lift + 0.00635)
        run.face(aim)
        run.client.send([dict(op="input", ticks=ticks, aim=aim, held=buttons) for ticks, buttons
                         in ((22, ["aim"]), (2, ["aim", "fire"]), (20, []))],
                        label="Shoot a ballistic knife at the dartboard")
        if _game(run.state())["piano"]["shots"]:
            break
    run.check(_game(run.state())["piano"]["seconds"] > 0, "The ghost pianist never appeared")
    run.capture("buried_dartboard")
    after = run.use(_tag(run, "tip the pianist"))
    run.check(_game(after)["piano"]["rewarded"], "Piano tip did not grant a perk")
    run.capture("buried_pianist")
    return _game(after)["piano"]["shots"]


def _bookcase(run, case):
    x, y, z = case["point"]
    points = [[x + dx, y - 1.1, z + dz] for dz in (-1.5, 1.5, -1.92, 1.92, -1, 1)
              for dx in (0, 0.8, -0.8, 1.5, -1.5)]
    for feet in _feet(run, points, case["point"]):
        if abs(feet[1] - y + 1.42) > 0.8 or not _move(run, feet):
            continue
        run.face(case["point"], minimum=10)
        if any(c["point"] == case["point"] and c["opened"]
               for c in _game(run.state())["bookcases"]):
            break
    else:
        # The upstairs back shelf sits beyond the edge of the mansion's
        # player volumes. Approach on foot from the covered hallway.
        if z > -2:
            _place(run, [76, 6.1, -1.6], aim=[x, y, -1.6], radius=0.3)
            run.client.input(108, ("forward",), aim=[x, y, -1.6],
                             label="Walk along the upper shelf corridor")
            return any(c["point"] == case["point"] and c["opened"]
                       for c in _game(run.state())["bookcases"])
        raise ValidationFailure(f"No approach opened bookcase at {case['point']}")
    return True


def _mansion(run):
    _gear(run, "lsat_upgraded")
    opened = [case["point"] for case in _game(run.state())["bookcases"] if _bookcase(run, case)]
    run.check(len(opened) >= 2, "The mansion passageways did not open")
    run.wait(lambda s: _game(s)["mansion"]["active"], seconds=5)
    _place(run, [39, 0, -13])
    state = run.state()
    end = _clock(state) + 100
    while _game(state)["mansion"]["active"] and _clock(state) < end:
        actors = [e for e in state["enemies"] if e["definition"] == "enemy.ghost"
                  and e["life"] == "ActorAlive"]
        if actors:
            eye = state["player"]["eye"]
            target = min(actors, key=lambda e: (not e["visible"], math.dist(eye, e["position"])))
            if not target["visible"]:
                run.client.input(36, aim=target["position"], label="Wait for the approaching ghost")
                state = run.state()
                continue
            shoot_at(run.client, target["entity"], shots=10, label="Clear the mansion raid")
        else:
            run.client.input(14)
        state = run.state()
    mansion = _game(state)["mansion"]
    if mansion.get("bottle"):
        _place(run, mansion["bottle"])
        run.wait(lambda s: not _game(s)["mansion"]["bottle"], seconds=5)
    run.check(not mansion["active"] and mansion["kills"] and mansion["drops"],
              f"No free perk after the raid: {mansion}")
    return dict(bookcases=opened, **{k: mansion[k] for k in
                                    ("raids", "kills", "drops", "stolen", "drains", "next")})


def _fountain(run):
    _gear(run, "usrpg_upgraded")
    source = _game(run.state())["fountain"]
    aim = source["impact"]
    run.stage(_offset(aim, [1, 0, 0], 4.5), aim=aim)
    for _ in range(8):
        _fire(run, aim, "Break the fountain with explosives")
        run.client.input(20)
        if not _game(run.state())["fountain"]["health"]:
            break
    state = _game(run.state())["fountain"]
    run.check(state["water"] == 6 and state["health"] == 0, f"The well did not open: {state}")
    run.capture("buried_maze_well")
    for dx, dz in ((1, 0), (0, -1), (-1, 0), (0, 1)):
        _place(run, _offset(aim, [dx, 0, dz], 2.65), aim=aim)
        run.client.send([dict(op="input", ticks=38, held=["forward"]),
                         dict(op="input", ticks=94, held=[])], label="Drop into the maze well")
        state = run.state()
        if _game(state)["fountain"]["transits"] or state["player"]["feet"][1] < -1:
            break
    after = run.wait(lambda s: _game(s)["fountain"]["transits"] > 0, seconds=7)
    run.check(after["player"]["feet"][1] > 28, "Well did not return to the starting mine")
    return dict(transits=_game(after)["fountain"]["transits"], exit=after["player"]["feet"])


def _teller(run):
    state = run.state()
    wall = next(w for w in state["wall_buys"] if w["weapon"] == "weapon.tazer_knuckles_zm")
    run.use(dict(wall, prompt="Buy the Galvaknuckles from the chalk wall"))
    run.wait(lambda s: s["melee"] == wall["weapon"], seconds=5)
    point = state["exchange"].get("switch", [-7.1882, 0.4572, 5.0292])
    for radius in (0.72, 1, 1.22):
        _place(run, _offset(point, [-1, 0, 0], radius), aim=point, radius=0.7)
        run.client.input(25, ("melee",), aim=point, label="Electrify the teller switch")
        run.client.input(20)
        if run.state()["exchange"]["teller"]:
            break
    run.check(run.state()["exchange"]["teller"], "The bank transfer teller did not activate")
    balance = run.state()["round"]["points"]
    deposit = run.use(_tag(run, "transfer 1,000"))
    run.check(deposit["exchange"]["pending"] == 1000, "Missing bank transfer cash")
    run.capture("buried_teller")
    _place(run, deposit["exchange"].get("cash", [-10.5918, 1.27635, 3.6576]))
    receipt = run.wait(lambda s: not s["exchange"]["pending"], seconds=5)
    run.check(not receipt["exchange"]["teller"] and receipt["round"]["points"] >= balance - 100,
              "The transfer was not collected")
    return dict(weapon=wall["weapon"], transferred=1000, fee=100)


def _table(run):
    state = run.state()
    parts = []
    if "sq_common" not in state["assembly"]["completed"]:
        parts = run.build("sq_common", take=False)
    profile = run.wait(lambda s: s["profile"]["tables"][2])["profile"]
    if profile["card"] == "dierise" and not profile["applied"]:
        run.use(_tag(run, "insert Navcard"))
        run.wait(lambda s: s["profile"]["applied"])
    if not run.state()["profile"]["card"]:
        run.use(run.find(lambda site: site["enabled"] and not site["hint"] and
                         site["prompt"].lower().endswith("buried navcard")))
    card = run.state()["profile"]["card"]
    run.check(card, "Failed to take or retain a Navcard")
    return dict(parts=parts, card=card)


def _tower(run):
    recipe = f"buried_sq_bt_{run.side[0]}_tower"
    parts = [s for s in run.state()["map_interactions"] if s["part"]
             and (s["part"]["recipe"] == recipe or s["part"]["model"] in
                  ("p6_zm_bu_sq_wire_spool", "p6_zm_bu_sq_antenna"))]
    run.check(len(parts) == 4, f"Expected two unique and two common parts for {recipe}")
    for piece in parts:
        source = piece["part"]["source"]
        run.use(piece)
        after = run.use(run.find(lambda t: t["bench"] == recipe))
        run.check(any(p["source"] == source and p["recipe"] == recipe
                      for p in after["assembly"]["attached"]), f"Did not install {source}")
    quest = _quest(after)
    run.check(quest["stage"] == "amplifiers" and quest["side"] == run.side,
              f"Did not finish the {run.side} tower")
    run.capture(f"buried_{run.side}_tower")
    return [p["part"]["model"] for p in parts]


def _take(run, recipe):
    if run.state()["assembly"]["equipment"] == recipe:
        return
    state = run.use(run.find(lambda s: s["bench"] == recipe))
    run.check(state["assembly"]["equipment"] == recipe, f"Didn't take {recipe}")


def _recover(run, device):
    # A passing zombie may block the interaction while the deployable is
    # settling. Reacquire it only if the original unit is still present.
    for attempt in range(4):
        try:
            return run.recover(device)
        except ValidationFailure as error:
            if attempt == 3 or not str(error).startswith(("Rejected interaction with recover",
                                                         "Lost focus on recover")):
                raise
            run.client.input(20, aim=device["position"], label="Reacquire the placed equipment")
            run.wait(lambda s: any(d["entity"] == device["entity"] and d["recoverable"]
                                   for d in s["devices"]), seconds=5)


def _gear_benches(run):
    built = {r: run.build(r, take=False) for r in
             ("springpad_zm", "headchopper_zm", "subwoofer_zm", "turbine")}
    for recipe in built:
        _take(run, recipe)
        if recipe == "headchopper_zm":
            _place(run, [-11.7, 0, 30.25], aim=[-11.7, 1.5, 32.01])
        else:
            _place(run, [-15.2, 0.2, -5.6])
        device = run.deploy(recipe)
        after = _recover(run, device)
        run.check(0 < after <= 1, f"Invalid recovered {recipe} durability")
    return built


def _ring(run, point, aim, radii, *, clear=True):
    candidates = [[point[0] + r*math.cos(angle*math.pi/8), point[1] + h,
                   point[2] + r*math.sin(angle*math.pi/8)]
                  for r in radii for angle in range(16) for h in (0.3, 1.1, -0.5, 1.8)]
    visited = set()
    for feet in _feet(run, candidates, aim, clear=clear):
        cell = tuple(round(v, 1) for v in feet)
        if cell in visited:
            continue
        visited.add(cell)
        if _move(run, feet):
            run.face(aim, minimum=12)
            yield feet


def _set_device(run, recipe, point, aim, radii):
    state = run.state()
    if recipe == "turbine" and not state["assembly"]["equipment"]:
        turbines = [d for d in state["devices"] if d["recipe"] == recipe and d["remaining"] > 0]
        if turbines:
            _recover(run, max(turbines, key=lambda d: d["remaining"]))
    _take(run, recipe)
    for _ in _ring(run, point, aim, radii):
        try:
            return run.deploy(recipe, aim=aim)
        except ValidationFailure as error:
            if not str(error).startswith("Could not place"):
                raise
    raise ValidationFailure(f"No suitable {recipe} deployment facing {aim}")


def _resonate(run, target):
    point = target["position"]
    aim = _offset(point, [0, 1, 0], 48 * 0.0254)
    speaker = None
    for radius in (4.25, 3, 5.75, 7, 4.25):
        try:
            speaker = _set_device(run, "subwoofer_zm", point, aim, [radius, radius+0.7])
        except ValidationFailure as error:
            if not str(error).startswith("No suitable subwoofer_zm deployment"):
                raise
            continue
        if not any(math.dist(speaker["position"], p) < 8.0 for p in run.state()["power"]["turbines"]):
            p = speaker["position"]
            _set_device(run, "turbine", p, _offset(p, [0, 1, 0], 0.7), [3.5, 4.5, 5.5])
        state = run.wait(lambda s: any(d["entity"] == speaker["entity"] and d["activations"]
                                       for d in s["devices"]), seconds=6)
        # The first pulse may hit a crossing zombie before the amplifier.
        # Wait for the actual quest change while power and durability last.
        end = _clock(state) + 8
        while True:
            broken = next(a for a in _quest(state)["amplifiers"] if a["id"] == target["id"])["broken"]
            device = next((d for d in state["devices"] if d["entity"] == speaker["entity"]), None)
            if broken or not device or not device["active"] or _clock(state) >= end:
                break
            run.client.input(45, label="Keep the speaker powered until the amplifier breaks")
            state = run.state()
        if device and device["recoverable"]:
            _recover(run, speaker)
        if broken:
            return speaker["position"]
    raise ValidationFailure(f"Powered resonator failed at {point}, last placement {speaker}")


def _paralyze(run, target):
    point = target["position"]
    aim = _offset(point, [0, 1, 0], 30 * 0.0254)
    for feet in _ring(run, point, aim, (3.5, 5, 6.5, 2.5)):
        run.wait(lambda s: _game(s)["paralyzer"]["heat"] < 70, seconds=15)
        state = _fire(run, aim, "Charge ether amplifier with Paralyzer pulses", ticks=158)
        hits = next(a for a in _quest(state)["amplifiers"] if a["id"] == target["id"])["hits"]
        if hits == 25:
            return feet
    raise ValidationFailure(f"Paralyzer could not reach amplifier at {point}")


def _amplifiers(run):
    maxis = run.side == "maxis"
    if not maxis:
        _gear(run, "slowgun")
    approaches = []
    for target in _quest(run.state())["amplifiers"]:
        if target["broken"] or target["hits"] == 25:
            continue
        approaches.append((_resonate if maxis else _paralyze)(run, target))
    state = run.wait(lambda s: _quest(s)["stage"] == "lantern", seconds=4)
    key = "broken" if maxis else "lit"
    run.check(_quest(state)[key] == 4, f"Not all four amplifiers were {key}")
    run.capture(f"buried_{key}_amplifiers")
    return {key: 4, "approaches": approaches}


def preparation(run):
    return dict(fountain=_fountain(run), piano=_piano(run), mansion=_mansion(run),
                teller=_teller(run), navcard=_table(run),
                equipment=_gear_benches(run), tower=_tower(run), amplifiers=_amplifiers(run))


def _lantern(run):
    # Track the real model while cooking a frag. The Buried frag primes for
    # 0.55 s, then has 3.5 s on the fuse and a 0.12 s release delay.
    _gear(run, "lsat_upgraded")
    throws = []
    for attempt in range(36):
        state = run.wait(lambda s: "flight" in _quest(s)["lantern"], seconds=5)
        lamp = _quest(state)["lantern"]["flight"]
        if lamp["remaining"] is None:
            if len(throws) >= 10:
                break
            # Rounds can advance during the approach. Use the live inventory.
            if not state["lethal"]["count"]:
                _gather_wave(run, None)
                state = run.wait(lambda s: s["lethal"]["count"] > 0, seconds=5)
                lamp = _quest(state)["lantern"]["flight"]
            future = _offset(lamp["position"], lamp["velocity"], 4.65)
            x, y, z = future
            points = [[x + r*math.cos(a*math.pi/4), h, z + r*math.sin(a*math.pi/4)]
                      for r in (0, 2, 4, 6) for a in range(8 if r else 1)
                      for h in (max(0, y-5), 0.6, 3.2, 5.3)]
            aligned = next((f for f in _feet(run, points, future, clear=True)
                            if _move(run, f)), None)
            if not aligned:
                run.client.input(65, label="Track the lantern until it clears the roof")
                continue
            lamp_id = run.find(lambda s: s["prompt"] == "pick up the lantern")["entity"]
            before = run.wait(lambda s: not s["lethal"]["busy"], seconds=3)
            run.check(before["lethal"]["weapon"] == "weapon.frag_grenade_zm",
                      f"Expected frags for the lantern, got {before['lethal']}")
            run.client.send([dict(op="input", ticks=ticks, held=buttons, aim_entity=lamp_id)
                             for ticks, buttons in ((220, ["lethal"]), (45, []))],
                            label="Cook a frag and lead the floating lantern")
            after = run.state()
            blast = after["last_detonation"]
            run.check(blast and blast != before["last_detonation"]
                      and blast["weapon"] == before["lethal"]["weapon"],
                      f"No new frag detonation. Stock {before['lethal']} -> {after['lethal']}")
            throws.append(dict(blast=blast, eye=before["player"]["eye"],
                               start=_quest(before)["lantern"]["flight"]["position"],
                               end=_quest(after)["lantern"]["flight"]["position"]))
        lamp = _quest(run.state())["lantern"]["flight"]
        if lamp["remaining"] is None:
            continue
        run.wait(lambda s: _quest(s)["lantern"]["flight"]["landed"], seconds=4)
        run.capture(f"buried_fallen_lantern_{attempt + 1}")
        site = run.find(lambda s: s["prompt"] == "pick up the lantern")
        drop = site["position"]
        for i, _ in enumerate(_ring(run, drop, drop, (0.32, 0.2, 0.43, 0.55, 0.8, 1.05), clear=False)):
            current = run.state()
            if i >= 72 or not _quest(current)["lantern"]["flight"]["landed"]:
                break
            if current["interaction"]["target"] == site["entity"]:
                try:
                    after = run.use(_tag(run, "pick up the lantern"), stage=False)
                except ValidationFailure as error:
                    if not str(error).startswith(("Lost focus", "Rejected interaction")):
                        raise
                    continue
                run.check(_quest(after)["stage"] == "fuel", "Failed to take the lantern")
                return dict(_quest(after)["lantern"], throws=throws)
    raise ValidationFailure(f"Failed to ground the lantern: {_quest(run.state())['lantern']}, throws={throws}")


def _fuel_maxis(run):
    # Stand in the street with the horde so kills occur inside the 256-inch
    # energy radius. Sloth and powered devices credit the same native trigger.
    arena = [-15.42, 0.12, -3.4]
    _set_device(run, "subwoofer_zm", arena, _offset(arena, [0, 1, 0], 1), [3.2, 4.5])
    _set_device(run, "turbine", arena, _offset(arena, [0, 1, 0], 1), [4.25, 5.5])
    for _ in range(8):
        _place(run, arena)
        state = run.state()
        if _quest(state)["lantern"]["fuel"] == 10:
            break
        if _sloth(state)["phase"] != "Protect":
            _supply(run, "candy")
            # Offer it up the street. Candy near a speaker or turbine
            # asks Sloth to fetch equipment instead of protecting us.
            actor = _lead(run, [-15.4, 0.21, -13.5])
            _place(run, _offset(actor, [0, 0, 1], 1.32), radius=1)
            _give(run, "candy")
        _place(run, arena)
        for _ in range(10):
            run.client.input(250, label="Keep the lantern near Sloth and the resonator")
            if _quest(run.state())["lantern"]["fuel"] == 10:
                return


def _fuel_richtofen(run):
    _gear(run, "lsat_upgraded")
    rooms = sorted(_game(run.state())["bookcases"], key=lambda c: c["point"][2])
    # Start in the long upstairs hall. It keeps the resident in view during
    # her approach. Try another room if an adjoining wall blocks a spawn.
    for case in rooms * 2:
        if not _bookcase(run, case):
            continue
        state = run.state()
        energy = _quest(state)["lantern"]["fuel"]
        last = _clock(state)
        while _clock(state) - last < 28:
            state = run.state()
            if _quest(state)["lantern"]["fuel"] == 10:
                return
            if energy != _quest(state)["lantern"]["fuel"]:
                energy = _quest(state)["lantern"]["fuel"]
                last = _clock(state)
            target = next((e for e in state["enemies"] if e["definition"] == "enemy.ghost"
                           and e["life"] == "ActorAlive" and e["visible"]
                           and math.dist(e["position"], state["player"]["position"]) < 6), None)
            if target is not None:
                shoot_at(run.client, target["entity"], shots=12, label="Feed a spirit to the lantern")
            else:
                run.client.input(55, label="Wait for a spirit in the mansion")


def _fuel(run):
    (_fuel_maxis if run.side == "maxis" else _fuel_richtofen)(run)
    state = run.state()
    run.check(_quest(state)["lantern"]["fuel"] == 10, "Lantern was not fully charged")
    lit = run.use(_tag(run, "place the charged lantern"))
    run.check(_quest(lit)["stage"] == "signs", "Placing the lantern did not reveal the code")
    run.capture("buried_lantern_code")
    return _quest(lit)["lantern"]


def _bomb(run):
    return _game(run.state())["time_bomb"]


def _plant(run, future=False):
    _gear(run, "time_bomb")
    start = run.state()
    if future:
        start = _place(run, _quest(start)["search"]["volume"], radius=1)
    feet = start["player"]["feet"]
    run.face(feet)
    run.client.send([dict(op="input", ticks=ticks, held=keys, aim=feet)
                     for ticks, keys in ((16, ["tactical"]), (38, []))],
                    label="Plant the Time Bomb")
    state = run.wait(lambda s: _game(s)["time_bomb"]["armed"], seconds=4)
    saved = _game(state)["time_bomb"]
    run.check(saved["round"] == start["round"]["number"], "Stored the wrong round")
    if future:
        run.check(saved["marked"], f"Time Bomb outside the guillotine: {saved}")
    run.capture(f"buried_time_bomb_{run.state()['control']['tick']}")
    return saved


def _press(run):
    uses = _bomb(run)["uses"]
    run.client.send([dict(op="input", ticks=ticks, held=keys)
                     for ticks, keys in ((6, ["tactical"]), (24, []))],
                    label="Use the Time Bomb remote")
    run.wait(lambda s: _game(s)["time_bomb"]["uses"] > uses, seconds=4)


def _rewind(run, saved):
    state = run.wait(lambda s: _game(s)["time_bomb"]["restores"] > saved["restores"]
                     and _game(s)["time_bomb"]["warp"] is None, seconds=75)
    run.check(saved["round"] == state["round"]["number"], "Did not return to the saved round")
    return _game(state)["time_bomb"]["restores"]


def _vulture(run):
    state = run.state()
    if "perk.vulture_aid" not in state["player"]["perks"]:
        vendor = next(v for v in state["perk_machines"] if v["perk"] == "perk.vulture_aid")
        run.stage(vendor["position"], entity=vendor["entity"], reach=vendor["reach"])
        run.client.input(10, ("interact",), aim=vendor["position"], label="Buy Vulture Aid")
        run.wait(lambda s: "perk.vulture_aid" in s["player"]["perks"], seconds=10)
    run.wait(lambda s: _game(s)["vulture"]["active"] and _game(s)["vulture"]["glows"] >= 8,
             seconds=5)
    run.capture("buried_vulture_aid")
    # Follow actual perk carriers. Never set a carrier flag or insert a drop.
    _gear(run, "lsat_upgraded")
    street = [-16.66, 0.23, -17.35]
    _place(run, street)
    state = run.state()
    deadline = _clock(state) + 100
    observed = None
    while _clock(state) < deadline:
        aid = _game(state)["vulture"]
        if aid["disease"]:
            observed = aid
            break
        if aid["stink"]:
            cloud = max(aid["stink"], key=lambda c: c["left"])
            if cloud["left"] > 1.5:
                try:
                    _place(run, cloud["position"], radius=1.25)
                except ValidationFailure as error:
                    if not str(error).startswith("No supporting floor"):
                        raise
                run.client.input(34, label="Step inside the green Vulture Aid cloud")
                state = run.state()
                continue
        targets = [e for e in state["enemies"] if e["life"] == "ActorAlive"
                   and e["definition"] != "enemy.ghost"]
        if targets:
            target = min(targets, key=lambda e: (e["entity"] not in aid["marked"],
                         not e["visible"], math.dist(e["position"], state["player"]["eye"])))
            distance = math.dist(target["position"], state["player"]["eye"])
            if target["visible"] and distance < 9:
                shoot_at(run.client, target["entity"], shots=9, label="Hunt a Vulture Aid carrier")
            elif distance > 9:
                # Match the floor and sightline of a remote straggler. In
                # particular a final first-round zombie can be in the mansion.
                next(_ring(run, target["position"], target["position"], (3., 1.7, 4.2)), None)
                run.client.input(15, aim=target["position"], label="Watch the carrier emerge")
            else:
                run.client.input(48, aim=target["position"], label="Watch the approaching carrier")
        else:
            run.client.input(90, label="Wait for the horde to emerge")
        state = run.state()
    run.check(observed, f"No Vulture Aid cloud entered: {_game(state)['vulture']}")
    run.capture("buried_vulture_stink")
    _place(run, [39., 0., -13.])
    cleared = run.wait(lambda s: _game(s)["vulture"]["disease"] == 0, seconds=9)
    return dict(glows=observed["glows"], exposures=observed["escapes"],
                meter=observed["disease"], cleared=_game(cleared)["vulture"]["disease"],
                spawned=observed["spawned"], money=observed["money"], ammo=observed["ammo"])


def _signs(run):
    if run.state()["melee"] != "weapon.tazer_knuckles_zm":
        _gear(run, "tazer_knuckles")
    quest = _quest(run.state())
    signs = [s for s in quest["signs"] if s["needed"]]
    run.check(len(signs) == 3, "The lantern did not reveal three tunnel signs")
    if run.side == "maxis":
        # The final sign chooses the route. Favor one that goes through the
        # populated town before the long stretch over the stables.
        order = ("dry", "lunger", "consumption", "bone", "ground")
        signs.sort(key=lambda s: order.index(s["model"].rsplit("_", 1)[-1]))
    for sign in signs:
        if sign["active"]:
            continue
        point = sign["position"]
        for radius in (0.92, 0.64, 1.14):
            _place(run, _offset(point, sign["facing"], radius), aim=point, radius=0.7)
            run.client.input(34, ("melee",), aim=point, label="Strike " + sign["model"])
            run.client.input(14, aim=point)
            state = _quest(run.state())
            if state["stage"] == "wisp" or state["wisp"]["selected"] & sign["bit"]:
                break
        else:
            raise ValidationFailure(f"No melee contact with {sign['model']}")
    run.check(_quest(run.state())["stage"] == "wisp", "Tunnel code did not release the wisp")
    return [s["model"] for s in signs]


def _follow(run, point):
    # Keep the escort within the normal distance checks as the vehicle turns.
    # Re-probe each time, since a gate, bookcase or nearby zombie may have moved.
    x, y, z = point
    points = [[x + r*math.cos(a*math.pi/4), y+h, z + r*math.sin(a*math.pi/4)]
              for r in (0, 1.5, 3.5, 6) for a in range(8 if r else 1)
              for h in (-0.65, 0.25, -2.25)]
    for feet in _feet(run, points, point):
        if _move(run, feet):
            return True
    return False


def _ensure_reserve(run, state):
    if not state["firing"]["magazine"] and not state["firing"]["reserve"]:
        run.client.send(dict(op="assist", god=True, points=state["round"]["points"],
                             ammo=True, doors=False), label="Refill the exhausted ammunition reserve")


def _gather_wave(run, minimum):
    # With a minimum, gather fresh zombies for the wisp. Otherwise finish
    # exactly one round to earn another pair of frag grenades.
    purpose = "replacement frags" if minimum is None else "the wisp"
    state = run.state()
    deadline = _clock(state) + 180
    starting_round = state["round"]["number"]
    last_shot = None
    while _clock(state) < deadline:
        living = [e for e in state["enemies"] if e["life"] == "ActorAlive"
                  and e["definition"] != "enemy.ghost"]
        enough = (state["round"]["number"] > starting_round if minimum is None
                  else len(living) + state["round"]["pending"] >= minimum)
        if enough:
            return state["round"]["number"]
        if not living:
            run.client.input(90, label=f"Wait for the next wave for {purpose}")
        else:
            eye = state["player"]["eye"]
            target = min(living, key=lambda e: (not e["visible"], math.dist(eye, e["position"])))
            # Visible actors can be in another room. After an unproductive
            # burst, probe a new floor with a clear line to the hit volume.
            current = target["entity"], target["health"]
            if target["visible"] and current != last_shot and math.dist(eye, target["position"]) < 18:
                _ensure_reserve(run, state)
                shoot_at(run.client, target["entity"], shots=8, label=f"Finish the wave for {purpose}")
                last_shot = current
            else:
                point = target["position"]
                if not next(_ring(run, point, target["aim"], (3., 1.7, 4.2, 6.)), None):
                    run.client.input(45, aim=point, label="Wait for a clear shot at the straggler")
                last_shot = None
        state = run.state()
    raise ValidationFailure(f"Could not finish round {starting_round} for {purpose}")


def _escort(run):
    for _ in range(6):
        _gather_wave(run, 15)
        signs = _signs(run)
        state = run.state()
        # A network round trip can cost several frames. Keep the authored
        # 512-inch leash and each one-second charge test in reach under load.
        speed = int(state["speed"])
        if speed > 2:
            run.client.send(dict(op="speed", value=2), label="Match the moving wisp at double speed")
        end = _clock(state) + 160
        selected = None
        while _quest(state)["stage"] == "wisp" and _clock(state) < end:
            guide = _quest(state)["wisp"]
            target = guide["position"]
            player = state["player"]["feet"]
            moved = False
            if math.dist(player, target) > 2.5:
                goal = guide["destination"] or target
                distance = math.dist(target, goal)
                if distance > 4.:
                    goal = _offset(target, [a-b for a, b in zip(goal, target)], 4./distance)
                moved = _follow(run, goal)
            if (state["round"]["pending"] and state["spawn_candidates"]
                    and state["spawning"]["attempts"] != selected):
                selected = state["spawning"]["attempts"]
                # Select an already eligible entrance just ahead of the
                # vehicle, allowing for the time to climb out and emerge.
                direction = [a - b for a, b in zip(guide["destination"] or target, target)]
                scale = 6.0 / max(math.dist(target, guide["destination"] or target), 1.)
                landing = _offset(target, direction, scale)
                site = min(state["spawn_candidates"], key=lambda c: math.dist(c["position"], landing))
                run.client.send(dict(op="spawn_choice", candidate=site["candidate"]),
                                allow_rejection=True, label="Choose a valid spawn near the escort")
            elif not moved:
                run.client.input(12, aim=target, label="Stay with the wisp while it charges the horde")
            state = run.state()
        if speed > 2:
            run.client.send(dict(op="speed", value=speed), label="Restore the launch speed after escort")
        if _quest(state)["stage"] in ("time_bomb", "puzzle"):
            return dict(signs=signs, escort=_quest(state)["wisp"])
        run.check(_quest(state)["stage"] == "signs", "Escort took too long")
        # Thin out the sprinting group so fresh, uncharged zombies can emerge.
        for enemy in state["enemies"]:
            if enemy["life"] == "ActorAlive" and enemy["visible"]:
                _ensure_reserve(run, run.state())
                shoot_at(run.client, enemy["entity"], shots=8, label="Clear the empowered group")
    raise ValidationFailure(f"Escort lost its energy: {_quest(run.state())['wisp']}")


def _maxis(run):
    _gear(run, "lsat_upgraded")
    _gather_wave(run, 15)
    saved = _plant(run)
    first = _escort(run)
    run.check(_quest(run.state())["tubes"] == 1, "First vacuum tube not lit")
    run.capture("buried_first_tube")
    _press(run)
    restores = _rewind(run, saved)
    q = _quest(run.state())
    run.check(q["wisp"]["rewinds"] == 1 and q["stage"] == "signs" and q["tubes"] == 1,
              "The original sign puzzle did not return with one charged tube")
    second = _escort(run)
    run.check(_quest(run.state())["tubes"] == 2, "Second vacuum tube not lit")
    run.capture("buried_second_tube")
    return dict(first=first, restores=restores, second=second)


def _hunt(run):
    _gear(run, "lsat_upgraded")
    _gather_wave(run, 8)
    signs = _signs(run)
    state = run.wait(lambda s: _quest(s)["wisp"]["active"] == "hunt", seconds=8)
    # The first checkpoint lies alongside the last struck sign. It can
    # register immediately on release, before the next BRP state sample.
    released = _quest(state)["wisp"]["step"]
    visited = []
    while _quest(state)["wisp"]["active"] == "hunt":
        guide = _quest(state)["wisp"]
        start = guide["step"]
        point = guide["position"]
        _place(run, point, radius=1.25)
        state = run.wait(lambda s: _quest(s)["wisp"]["step"] > start, seconds=3)
        visited.append(point)
    guide = _quest(state)["wisp"]
    run.check(guide["step"] == guide["steps"] == len(visited) + released,
              "Lost a wisp checkpoint")
    run.capture("buried_guillotine")
    return dict(signs=signs, on_release=released, path=visited, spirits=_souls(run))


def _souls(run):
    state = run.state()
    end = _clock(state) + 260
    searching = _clock(state)
    while _quest(state)["stage"] == "wisp" and _clock(state) < end:
        guide = _quest(state)["wisp"]
        target = next((e for e in state["enemies"] if e["entity"] == guide["target"]), None)
        if target and target["life"] == "ActorAlive" and guide["empowered"] > guide["orbs"]:
            if not target["visible"]:
                next(_ring(run, target["position"], target["position"], (2.5, 4.)), None)
            shoot_at(run.client, target["entity"], shots=14, label="Release the empowered spirit")
            searching = _clock(state)
        elif guide["active"] == "seek" and _clock(state) - searching > 18:
            # A survivor in another building cannot be reached by the wisp.
            # Finish that group or draw it back into the guillotine yard.
            _gather_wave(run, 8)
            _place(run, [0.305, 0.353, 43.332], radius=1.25)
            searching = _clock(run.state())
        else:
            run.client.input(30, aim=guide["position"], label="Guard the guillotine")
        state = run.state()
    run.check(_quest(state)["stage"] == "time_bomb" and _quest(state)["wisp"]["orbs"] == 5,
              f"Guillotine is missing spirit orbs: {_quest(state)['wisp']}")
    return _quest(state)["wisp"]["orbs"]


def _future(run):
    for _ in range(3):
        saved = _plant(run, future=True)
        _press(run)
        state = run.wait(lambda s: _quest(s)["search"]["active"], seconds=3)
        bodies = _quest(state)["search"]["bodies"]
        run.check(state["round"]["number"] == 115 and len(bodies) == 4,
                  "Future round did not load all four bodies")
        speed = int(state["speed"])
        if speed > 2:
            run.client.send(dict(op="speed", value=2), label="Aim at the bodies during the timed search")
        run.capture(f"buried_round_115_{_quest(state)['search']['trips']}")
        # Floor poses can be just below the reach of a standing player beside debris.
        # Crouch after planting so the rewind restores the original stance.
        if not state["player"]["crouched"]:
            run.client.input(24, ("crouch",), label="Crouch to search low bodies")
        for body in bodies:
            try:
                after = run.use(run.find(lambda t: t["entity"] == body["entity"]))
            except ValidationFailure as exc:
                # Spend the actual Time Bomb trip if debris blocks the search.
                # The next trip rerolls all four locations in the same session.
                if not str(exc).startswith("No reachable staging floor") or _quest(run.state())["search"]["found"]:
                    raise
                run.capture(f"buried_blocked_search_{body['site']}_{_quest(state)['search']['trips']}")
                break
            run.check(not next(b for b in _quest(after)["search"]["bodies"]
                               if b["entity"] == body["entity"])["available"], "Body still searchable")
        searched = _quest(run.state())["search"]
        found = searched["found"]
        if found:
            run.check(searched["searched"] == 4, "Expected four completed body searches")
        if speed > 2:
            run.client.send(dict(op="speed", value=speed), label="Restore speed after the search")
        restores = _rewind(run, saved)
        if found:
            _install(run)
            return dict(trips=_quest(after)["search"]["trips"], restores=restores,
                        sites=[b["site"] for b in bodies], searched=searched["searched"], found=found)
    raise ValidationFailure("Failed three rounds of searching the bodies")


def _install(run):
    # Rewinding puts the horde back exactly where the remote was pressed.
    # Open the guillotine work area before the three-second interaction.
    socket = _tag(run, "install the switch")
    for _ in range(18):
        state = run.state()
        nearby = [e for e in state["enemies"] if e["life"] == "ActorAlive" and e["visible"]
                  and math.dist(e["position"], socket["position"]) < 5.]
        if not nearby:
            break
        enemy = min(nearby, key=lambda e: math.dist(e["position"], state["player"]["eye"]))
        shoot_at(run.client, enemy["entity"], shots=7, label="Clear the guillotine switch")
    result = run.use(socket)
    run.check(_quest(result)["stage"] == "puzzle", "Switch did not start the maze puzzle")
    return socket["position"]


def _bells(run):
    # Each bulb has a live ten-second deadline. A bell behind a railing
    # can require several floor probes before the interaction is in focus.
    speed = int(run.state()["speed"])
    if speed != 1:
        run.client.send(dict(op="speed", value=1), label="Follow the bell board in real time")
    for _ in range(3):
        run.use(_tag(run, "start the bell puzzle"))
        sequence = []
        for expected in range(1, 10):
            now = run.wait(lambda s: _quest(s)["bells"]["light"], seconds=4)
            panel = _quest(now)["bells"]
            button = next(b for b in panel["buttons"] if b["light"] == panel["light"])
            after = run.use(run.find(lambda t: t["entity"] == button["entity"]))
            result = _quest(after)["bells"]
            if result["timeouts"] > panel["timeouts"]:
                break
            run.check(result["correct"] == expected, f"Bell {expected} did not light")
            sequence.append(button["light"])
        else:
            run.check(sorted(sequence) == list(range(1, 10)), "Bell board did not use all nine bulbs")
            if speed != 1:
                run.client.send(dict(op="speed", value=speed), label="Restore speed after the bells")
            return sequence
    raise ValidationFailure("The bell board timed out three times")


def _levers(run):
    levers = _quest(run.state())["switches"]["levers"]
    colors = []
    for lever in sorted(levers, key=lambda l: l["order"]):
        now = run.use(run.find(lambda t: t["entity"] == lever["entity"]))
        run.check(_quest(now)["switches"]["flips"] == lever["order"] + 1,
                  f"Failed to throw {lever['name']} lever")
        colors.append(lever["name"])
    run.wait(lambda s: _quest(s)["switches"]["correct"] == 4, seconds=3)
    return colors


def upgrades(run):
    outcomes = dict(lantern=_lantern(run), fuel=_fuel(run), vulture=_vulture(run))
    if run.side == "maxis":
        outcomes.update(wisp=_maxis(run), bells=_bells(run))
    else:
        outcomes.update(wisp=_hunt(run), future=_future(run), levers=_levers(run))
    run.check(_quest(run.state())["stage"] == "sharpshooter", "Sharpshooter is still locked")
    return outcomes


def _gallery(state):
    return _quest(state)["gallery"]


def _angles(eye, point):
    dx, dy, dz = (b - a for a, b in zip(eye, point))
    return math.atan2(-dx, -dz), math.atan2(dy, math.hypot(dx, dz))


def _turn(before, after):
    return max(abs(math.remainder(after[0] - before[0], math.tau)), abs(after[1] - before[1]))


def _volley(run, state):
    """Track every moving model at its middle, batching simultaneous spawns.

    Rotation remains limited to the controller's native aiming rate. Batching
    also stops JSON-RPC latency from consuming most of the final volley.
    """
    player, gun = state["player"], state["firing"]
    eye = player["eye"]
    heading = player["yaw"], player["pitch"]
    targets = list(_gallery(state)["targets"])
    shots = []
    while targets:
        def priority(t):
            turn = _turn(heading, _angles(eye, t["position"]))
            return (t["time_left"] >= 1, turn + t["time_left"] * 0.1)
        current = min(targets, key=priority)
        targets.remove(current)
        # The target is a 56-inch moving silhouette. Shift the point of
        # impact on repeat shots when a railing or a zombie clips its middle.
        left = current["time_left"]
        height = 28 if left > 3.2 else 35 if left > 2.4 else 20 if left > 1.5 else 40
        aim = dict(op="input", aim_entity=current["entity"], aim_offset=[0, height*0.0254, 0])
        angle = _angles(eye, current["position"])
        ticks = math.ceil(_turn(heading, angle)*120/math.pi) + 4
        if not shots and gun["ads"] < 1:
            ticks = max(ticks, math.ceil(gun["aim_seconds"]*60) + 2)
        shots.append(dict(**aim, held=["aim"], ticks=ticks))
        shots.append(dict(**aim, held=["aim", "fire"], ticks=7))
        heading = angle
        if left < 2.4:
            break
    run.client.send(shots, label="Track and shoot the moving Sharpshooter targets")


def _shoot_lane(run, lane, index):
    # Alternate standing points were checked against every sightline in the
    # corresponding lane. The controller re-probes each live floor.
    positions = (
        ([-16, -0.37, -5], [-18, -0.37, -5], [-14, -0.58, -5]),
        ([17, -0.49, -9], [15, -0.54, -9], [14.7, -0.51, -10.6]),
        ([21, 1.22, 47], [19, 1.07, 47], [19, 1.15, 45]),
        ([48, 0.06, -22], [46, 0.03, -22], [44, 0.03, -22]),
    )
    expected = _gallery(run.state())["totals"][index]
    misses = []
    for attempt in range(8):
        _gear(run, "lsat_upgraded")
        run.wait(lambda s: s["firing"]["ready"], seconds=5)
        position = positions[index][attempt % len(positions[index])]
        for _ in range(8):
            crowd = [e for e in run.state()["enemies"] if e["life"] == "ActorAlive"
                     and e["visible"] and math.dist(e["position"], position) < 5.]
            if not crowd:
                break
            target = min(crowd, key=lambda e: math.dist(e["position"], position))
            if math.dist(run.state()["player"]["feet"], position) > 8:
                next(_ring(run, position, target["aim"], (2., 3., 4.)), None)
            shoot_at(run.client, target["entity"], shots=6, label=f"Clear the {lane} firing line")
        start = _tag(run, f"start the {lane} shooting lane")
        now = run.use(start)
        gallery = _gallery(now)
        run.check(gallery["active"] == 1 << index and gallery["expected"] == expected,
                  f"Wrong targets in the {lane} lane")
        shots = [t for t in gallery["schedule"] if t["lane"] == index]
        _place(run, position, aim=shots[0]["position"])
        while True:
            state = run.state()
            gallery = _gallery(state)
            if not gallery["active"]:
                break
            if gallery["misses"]:
                misses.append(dict(spawned=gallery["spawned"], hits=gallery["hits"],
                                   elapsed=gallery["elapsed"]))
                finished = run.wait(lambda s: not _gallery(s)["active"], seconds=47)
                gallery = _gallery(finished)
                break
            if gallery["targets"]:
                _volley(run, state)
                continue
            if gallery["spawned"] == len(shots):
                finished = run.wait(lambda s: not _gallery(s)["active"], seconds=12)
                gallery = _gallery(finished)
                break
            next_target = shots[gallery["spawned"]]
            ticks = max(1, math.floor((next_target["time"] - gallery["elapsed"])*60))
            run.client.input(ticks, ("aim",), aim=next_target["position"],
                             label=f"Watch the next {lane} target")
        if gallery["cleared"] & (1 << index):
            run.check(gallery["hits"] == expected and not gallery["misses"],
                      f"Failed attempt was accepted in {lane}")
            return dict(hits=gallery["hits"], attempts=attempt + 1, previous=misses)
    raise ValidationFailure(f"Could not clear {lane} with ordinary fire: {misses}")


def _endgame(run, state):
    ready = state["profile"]["linked_" + run.side]
    if not ready:
        run.check(not _quest(state)["ending"]["available"], "Red button opened before all towers")
        return dict(linked=False, towers=state["profile"]["towers"], swipes=state["profile"]["swipes"])
    run.check(all(_quest(state)["ending"]["lights"]), "Not all tower and reader lights are lit")
    machine = run.find(lambda s: s["prompt"] == "press the red button")
    run.stage(machine["position"])
    run.wait(lambda s: _quest(s)["ending"]["open"], seconds=4)
    run.capture("buried_red_button")
    after = run.use(_tag(run, "press the red button"))
    run.check(_quest(after)["ending"]["activated"] == run.side,
              "Button gave the wrong faction ending")
    run.check(not any(after["profile"]["towers"]) and not any(after["profile"]["swipes"]),
              "The machine did not reset Victis progress")
    # The closing dialogue plays at real speed even on accelerated BRP.
    # Its longest recording sequence lasts 74.685 seconds after a 14 s cue.
    final = run.wait(lambda s: _quest(s)["ending"]["rewarded"],
                     seconds=30 + 100 * after["speed"])
    run.check(not final["profile"]["linked_maxis"] and not final["profile"]["linked_richtofen"],
              "The linked save was not consumed")
    run.check(not any(_quest(final)["ending"]["lights"]), "Tower indicator lights did not reset")
    ending = _quest(final)["ending"]
    if run.side == "richtofen":
        run.check("perk.mule_kick" in final["player"]["perks"], "Missing the extra weapon perk")
        if "weapon_slots" in ending:
            run.check(ending["weapon_slots"] == 4 and ending["fire_sale"] > 0,
                      "Richtofen did not grant the fourth weapon slot and Fire Sale")
    elif "maxis_vision" in ending:
        run.check(ending["maxis_vision"], "Maxis vision inactive after the ending")
    run.capture("buried_" + run.side + "_ending")
    return dict(linked=True, ending=ending, profile=final["profile"])


def finale(run):
    start = run.use(_tag(run, "toss a coin for solo shooting lanes"))
    gallery = _gallery(start)
    run.check(gallery["solo"] and len(gallery["schedule"]) == 84,
              "Missing a Sharpshooter wave")
    speed = int(start["speed"])
    if speed != 1:
        run.client.send(dict(op="speed", value=1), label="Track moving targets at real time")
    lanes = {lane: _shoot_lane(run, lane, i) for i, lane in enumerate(gallery["lanes"])}
    if speed != 1:
        run.client.send(dict(op="speed", value=speed), label="Restore launch speed")
    after = run.wait(lambda s: _quest(s)["stage"] == "complete" and len(s["player"]["perks"]) >= 7,
                     seconds=7)
    run.check(_gallery(after)["verified"] == 84 and _gallery(after)["cleared"] == 15,
              "Not all 84 targets were hit")
    run.check(after["profile"]["tower"] == run.side, "Victory did not persist to the tower")
    run.check("ZM_DLC3_BURIED_SIDEQUEST" in after["achievements"], "Mined Games not awarded")
    run.capture("buried_mined_games")
    return dict(lanes=lanes, targets=_gallery(after)["verified"], branch=run.side,
                perks=after["player"]["perks"], achievements=after["achievements"],
                history=_quest(after)["history"], endgame=_endgame(run, after))
