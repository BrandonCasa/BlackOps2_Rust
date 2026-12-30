"""Co-op survival on a real dedicated host with two independent game clients."""

from contextlib import ExitStack
import json
import math
from pathlib import Path
import secrets
import time


def _survivor(state, slot):
    return next(player for player in state["players"] if player["id"] == slot)


def _join(server, stack, start_game, directory, name, password):
    address = server.state()["server"]["addr"]
    args = ["--join", address, "--headless", "--name", name]
    client = stack.enter_context(start_game(args, directory, name=name, env=password))
    return client, wait_for_survivor(server, client, name)


def wait_for_survivor(server, client, name):
    identity = client.state()["client"]
    assert identity["error"] is None and identity["slot"] is not None, identity
    assert identity["lobby"]["zombies"] and identity["lobby"]["capacity"] == 4
    slot = identity["slot"]
    # Loading and TCP admission finish separately. A paused host can only
    # consume the ready message and publish the survivor on a fixed tick.
    for _ in range(30):
        roster = server.step(3)["players"]
        if any(p["id"] == slot and p["name"] == name for p in roster):
            break
        time.sleep(.04)
    else:
        raise AssertionError(f"Host never spawned {name} in slot {slot}: {roster}")
    client.wait(lambda s: any(p["id"] == slot and p["local"] and p["name"] == name
                              for p in s["players"]), timeout=30)
    return slot


def _advance(server, client, ticks=6):
    # Keep the 60 Hz client sending fresh controls while the host is paused.
    # Each step is shorter than the host's stale-input cutoff.
    tick = client.state()["tick"]
    client.wait(lambda state: state["tick"] >= tick + 2)
    return server.step(ticks)


def _until(server, client, slot, test, detail, limit=12):
    for _ in range(limit):
        state = _advance(server, client)
        player = _survivor(state, slot)
        if test(player):
            return state
    raise AssertionError(f"{detail}: {player}")


def _catalog(server, zone, starter):
    root = server.asset_root or Path(__file__).resolve().parents[2] / "target/assets"
    if zone != "origins":
        root = root / "levels" / zone
    game = json.loads((root / "game.json").read_bytes())
    guns = {g["id"]: g for g in json.loads((root / "weapons.json").read_bytes())["weapons"]}
    facts = json.loads((root / "source-weapons.json").read_bytes())
    if facts:
        info = facts[starter]["info"]
        hip, aimed = (float(info[key]) for key in ("moveSpeedScale", "adsMoveSpeedScale"))
    else:
        # The generated Origins arena intentionally has no per-install source overrides.
        assert zone == "origins" and root.name.startswith("arena-"), "Missing starter movement data"
        hip, aimed = guns["weapon." + starter]["mechanics"]["movement"]
    tuning = game["tuning"]
    wall = next(i for i in game["content"]["interactions"] if i["action"].get("weapon") == "weapon.m14_zm")
    position = next(p["position"] for p in game["content"]["placements"] if p["id"] == wall["placement"])
    return dict(hip=tuning["walk_speed"] * hip, aimed=tuning["walk_speed"] * aimed * .4,
                strafe=tuning["physics"]["strafe_scale"], source=bool(facts),
                wall=dict(position=position, price=wall["action"]["price"], reach=wall["reach"],
                          magazine=guns["weapon.m14_zm"]["magazine"], name=guns["weapon.m14_zm"]["name"]))


def _walk_window(start, end, slot, weapon, yaw, axis, aimed, expected):
    assert end["tick"] - start["tick"] == 6, (start["tick"], end["tick"])
    a, b = (_survivor(s, slot) for s in (start, end))
    # Position uses the capsule center. Grounded, standing movement must keep
    # that height and agree with the velocity on the authoritative host.
    forward = (-math.sin(yaw), -math.cos(yaw))
    dx, dz = forward if axis == "forward" else (-forward[1], forward[0])
    for p in (a, b):
        assert p["grounded"] and p["state"] == "Standing" and p["health"] > 0, p
        assert p["weapon"] == weapon and p["ads"] == int(aimed), p
        assert abs(math.remainder(p["yaw"] - yaw, math.tau)) < .005, p
        vx, _, vz = p["velocity"]
        assert math.hypot(vx - dx * expected, vz - dz * expected) < .055, (expected, p)
    assert a["magazine"] == b["magazine"] and a["health"] == b["health"], (a, b)
    x, y, z = (q - p for p, q in zip(a["position"], b["position"]))
    assert abs(y) < .04 and abs(x * dz - z * dx) < .01, (a, b)
    travel = (x * dx + z * dz) * 10.
    assert abs(travel - expected) < .06, (travel, expected, a, b)
    return dict(ticks=[start["tick"], end["tick"]], start=a["position"], end=b["position"],
                axis=axis, aimed=aimed, expected_mps=expected, travel_mps=travel, velocity=b["velocity"])


def _replicated(client, slot, player, local):
    def synchronized(state):
        actor = _survivor(state, slot)
        # The server publishes every third tick. The newest client position
        # can trail the host by two ticks of movement.
        lag = math.hypot(*player["velocity"][::2]) * 2 / 60. + .015
        return (actor["local"] is local and actor["name"] == player["name"]
                and actor["state"] == player["state"] and actor["grounded"] == player["grounded"]
                and actor["ads"] == player["ads"] and actor["weapon"] == player["weapon"]
                and actor["magazine"] == player["magazine"] and actor["reserve"] == player["reserve"]
                and math.dist(actor["velocity"], player["velocity"]) < .055
                and math.dist(actor["position"], player["position"]) < lag)
    return _survivor(client.wait(synchronized), slot)


def _walk(server, client, observer, slot, origin, zone, weapon, values):
    # Flat approaches measured from the starter spawn. Validate support
    # again on the host because the survival collision mesh loads separately.
    x, y, z = origin
    ox, oz, heading = {
        "origins": (.96, .04, 4), "tranzit": (0., 0., -5),
        "dierise": (1., 0., -4), "buried": (.383, .924, -7),
    }[zone]
    lane = [x + ox, y + .12, z + oz]
    other = observer.state()["client"]["slot"]
    assert other != slot
    observer.control(other, yaw=heading * math.pi / 8, pitch=-.35)
    server.place(other, lane, yaw=heading * math.pi / 8, pitch=-.35)
    evidence = []
    for axis in ("forward", "right"):
        yaw = heading * math.pi / 8 + (math.pi / 2 if axis == "right" else 0.)
        for phase in ("before", "aim", "after"):
            aimed = phase == "aim"
            client.control(slot, yaw=yaw, ads=aimed)
            _advance(server, client)
            server.place(slot, lane, yaw=yaw)
            _until(server, client, slot, lambda p: p["grounded"] and p["ads"] == int(aimed)
                   and math.hypot(*p["velocity"][::2]) < .03
                   and abs(math.remainder(p["yaw"] - yaw, math.tau)) < .005,
                   "Client could not settle before walking")
            # Publish at least one stationary snapshot after landing.
            stationary = _survivor(server.step(3), slot)
            assert math.dist(stationary["position"], lane) < .65, stationary
            _replicated(client, slot, stationary, True)
            _replicated(observer, slot, stationary, False)
            movement = [0, 1] if axis == "forward" else [1, 0]
            client.control(slot, yaw=yaw, ads=aimed, movement=movement)
            _until(server, client, slot, lambda p: math.hypot(*p["velocity"][::2]) > .1,
                   "No walking input reached the dedicated host")
            _advance(server, client, 8)
            before = _advance(server, client, 8)
            after = _advance(server, client)
            expected = values["aimed" if aimed else "hip"] * (values["strafe"] if axis == "right" else 1.)
            label = f"{weapon}_{axis}_{phase}"
            server.save(label, after)
            row = _walk_window(before, after, slot, weapon, yaw, axis, aimed, expected)
            actor = _survivor(after, slot)
            for name, peer, local in (("owner", client, True), ("observer", observer, False)):
                replica = _replicated(peer, slot, actor, local)
                row[name] = {key: replica[key] for key in ("local", "position", "velocity", "ads")}
                if aimed and axis == "forward" and "--headless" not in peer.args:
                    frame = peer.wait(lambda s: len(s["players"]) == 2 and all(p["rig_ready"] for p in s["players"]),
                                      timeout=60)
                    peer.save(label, frame)
                    row[name]["capture"] = str(peer.screenshot(label))
            evidence.append(dict(row, phase=phase))
    client.control(slot, yaw=heading * math.pi / 8)
    _advance(server, client)
    server.place(slot, origin, yaw=heading * math.pi / 8)
    server.save("client_walk", dict(weapon=weapon, assisted="Start placement only", trials=evidence))
    return evidence


def _controls(server, client, observer, slot, zone):
    state = server.step(120)
    player = _survivor(state, slot)
    start, weapon = player["position"], player["weapon"]
    assert player["health"] == player["maximum"] and player["grounded"], player
    assert weapon == ("c96_zm" if zone == "origins" else "m1911_zm"), player
    values = _catalog(server, zone, weapon)
    try:
        walk = _walk(server, client, observer, slot, start, zone, weapon, values)
        client.control(slot, yaw=player["yaw"], fire=True)
        fired = _until(server, client, slot, lambda p: p["magazine"] < player["magazine"],
                       "Local trigger did not fire")
        after = _survivor(fired, slot)
        assert after["magazine"] == player["magazine"] - 1, after
        client.wait(lambda s: _survivor(s, slot)["magazine"] == after["magazine"])
        client.control(slot, yaw=player["yaw"])
        _advance(server, client, 12)
        client.control(slot, yaw=player["yaw"], reload=True)
        _advance(server, client)
        client.control(slot, yaw=player["yaw"])
        reloaded = _survivor(server.step(210), slot)
        assert reloaded["magazine"] == player["magazine"] and reloaded["reserve"] == player["reserve"] - 1, reloaded
        client.wait(lambda s: _survivor(s, slot)["reserve"] == reloaded["reserve"])
        server.save("client_shot_reload", dict(before=player, shot=after, reloaded=reloaded))
    finally:
        client.release(slot)
        observer.release(observer.state()["client"]["slot"])
    return start, walk, values["wall"]


def _engage(server, attacker, client, first, second, start):
    state = server.state()
    for _ in range(24):
        if state["walkers"]:
            break
        state = server.step(30)
    assert state["walkers"], state["survival"]
    assert state["survival"]["round"] == 1 and state["survival"]["remaining"] > 1
    server.save("first_wave", state)
    target = state["walkers"][0]
    x, y, z = target["position"]
    # Place by an actual live spawn and use the inventory's melee attack.
    server.place(first, [x, y + 0.91, z + 1.0], pitch=-0.22)
    attacker.control(first, melee=True, pitch=-0.22)
    try:
        state = _until(server, attacker, first, lambda p: p["kills"] >= 1, "Melee strike did not land")
    finally:
        attacker.release(first)
    player = _survivor(state, first)
    assert player["kills"] >= 1 and player["points"] > 500, (player, state["walkers"])
    client.wait(lambda s: _survivor(s, first)["kills"] == player["kills"])
    server.save("melee_kill", state)
    server.place(first, start)
    for _ in range(36):
        state = server.step(10)
        if state["walkers"]:
            break
    assert state["walkers"], state["survival"]
    # A spawn may face a railing or a solid brush. Approach from a clear side.
    for dx, dz in [(0, 0.7), (-0.7, 0), (0, -0.7), (0.7, 0)]:
        target = min(state["walkers"], key=lambda w: math.dist(w["position"], start))
        x, y, z = target["position"]
        server.place(first, [x + dx, y + 0.91, z + dz])
        previous = _survivor(state, first)["health"]
        for step in range(20):
            state = server.step(12)
            actor = _survivor(state, first)
            if actor["state"] != "Standing" or (step == 4 and actor["health"] >= previous):
                break
        if actor["state"] != "Standing":
            break
    assert actor["state"] == "Downed" and not state["survival"]["over"], (actor, state["walkers"])
    server.save("downed", state)
    client.wait(lambda s: _survivor(s, first)["state"] == "Downed")
    server.place(first, start)
    server.place(second, start)
    prompt = "Hold to revive teammate"
    _until(server, client, second, lambda p: p["prompt"] == prompt, "Revive prompt missing")
    client.wait(lambda s: _survivor(s, second)["prompt"] == prompt)
    client.control(second, interact=True)
    try:
        partial = _until(server, client, first, lambda p: p["revive"] > .5, "Revive never started")
        assert _survivor(partial, first)["state"] == "Downed"
        server.save("revive_started", partial)
        client.control(second)
        cancelled = _until(server, client, first, lambda p: p["revive"] == 0., "Release did not cancel revive")
        assert _survivor(cancelled, first)["state"] == "Downed"
        server.save("revive_cancelled", cancelled)
        client.control(second, interact=True)
        state = _until(server, client, first, lambda p: p["state"] == "Standing", "Revive incomplete", limit=40)
        assert state["tick"] - cancelled["tick"] >= 180
    finally:
        client.release(second)
    restored = _survivor(state, first)
    assert restored["state"] == "Standing" and restored["health"] == restored["maximum"], restored
    client.wait(lambda s: _survivor(s, first)["state"] == "Standing")
    attacker.wait(lambda s: _survivor(s, first)["state"] == "Standing")
    server.save("revived", state)
    return player["kills"]


def _purchase(server, buyer, observer, slot, wall):
    # Only move the buyer into reach. A button edge from their own client
    # must consume the listed price, grant the rifle and refresh both peers.
    x, y, z = wall["position"]
    prompt = f"Buy {wall['name']}  [{wall['price']}]"
    for i in range(8):
        angle = i * math.pi / 4
        buyer.control(slot, yaw=angle)
        server.place(slot, [x + math.sin(angle), y + .3, z + math.cos(angle)], yaw=angle)
        before = _survivor(server.step(30), slot)
        if before["grounded"] and before["prompt"] == prompt:
            break
    else:
        raise AssertionError(f"No supported {prompt} interaction near {wall['position']}: {before}")
    assert before["points"] >= wall["price"] and before["weapon"] != "m14_zm", before
    buyer.wait(lambda s: _survivor(s, slot)["prompt"] == prompt)
    buyer.control(slot, yaw=angle, interact=True)
    try:
        _until(server, buyer, slot, lambda p: p["points"] < before["points"], "Weapon purchase ignored")
        state = _until(server, buyer, slot, lambda p: p["weapon"] == "m14_zm", "Purchased rifle missing", limit=20)
        after = _survivor(state, slot)
        assert after["points"] == before["points"] - wall["price"], (before, after)
        assert after["magazine"] == wall["magazine"] and after["prompt"].startswith(f"Buy {wall['name']} ammo"), after
        for peer, local in ((buyer, True), (observer, False)):
            replica = _replicated(peer, slot, after, local)
            assert replica["points"] == after["points"] and replica["prompt"] == after["prompt"], replica
        server.save("wall_purchase", dict(before=before, after=after, wall=wall))
        return dict(weapon=after["weapon"], spent=before["points"] - after["points"])
    finally:
        buyer.release(slot)


def test_survival(start_game, log_dir, zone):
    password = {"ORIGINS_MATCH_PASSWORD": secrets.token_urlsafe(16)}
    directory = log_dir / f"survival-{zone}"
    args = ["--dedicated", "zombies", "--map", zone, "--bind", "127.0.0.1:0"]
    with start_game(args, directory, paused=True, name="server", env=password) as server:
        empty = server.step(60)
        assert not empty["players"] and not empty["walkers"] and empty["map"] == zone
        assert empty["server"]["lobby"]["zombies"] and not empty["server"]["lobby"]["public"]
        with ExitStack() as stack:
            first, a = _join(server, stack, start_game, directory, "Alice", password)
            second, b = _join(server, stack, start_game, directory, "Bob", password)
            assert a != b and server.state()["server"]["players"] == 2
            start, walk, wall = _controls(server, first, second, a, zone)
            kills = _engage(server, first, second, a, b, start)
            purchase = _purchase(server, second, first, b, wall)
            second.wait(lambda s: len(s["players"]) == 2)
        server.wait(lambda s: s["server"]["players"] == 0, timeout=30)
        cleared = server.step(6)
        assert not cleared["players"] and not cleared["walkers"] and cleared["survival"]["round"] == 0
        server.save("empty_again", cleared)
    return {"zone": zone, "clients": 2, "kills": kills, "revived": True, "released_slots": 2,
            "assisted": ["Host places players for movement, combat, recovery and wall interaction"],
            "client_walk": walk, "purchase": purchase}
