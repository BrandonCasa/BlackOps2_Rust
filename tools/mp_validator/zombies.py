"""Co-op survival on a real dedicated host with two independent game clients."""

from contextlib import ExitStack
import math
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


def _controls(server, client, slot):
    # Finish the initial weapon draw before pressing the semi-automatic trigger.
    state = server.step(120)
    player = _survivor(state, slot)
    start = player["position"]
    assert player["health"] == player["maximum"] and player["grounded"], player
    assert player["weapon"] in ("c96_zm", "m1911_zm"), player
    client.control(slot, movement=[0, 1], yaw=player["yaw"])
    try:
        for _ in range(15):
            time.sleep(0.08)
            player = _survivor(server.step(4), slot)
            if math.dist(player["position"], start) > 0.1:
                break
        else:
            raise AssertionError("No walking input reached the server")
    finally:
        client.release(slot)
    client.wait(lambda s: math.dist(_survivor(s, slot)["position"], start) > 0.05)
    server.control(slot, yaw=player["yaw"], fire=True)
    after = _survivor(server.step(3), slot)
    assert after["magazine"] < player["magazine"], after
    client.wait(lambda s: _survivor(s, slot)["magazine"] == after["magazine"])
    server.control(slot, yaw=player["yaw"], reload=True)
    server.step(6)
    server.control(slot, yaw=player["yaw"])
    reloaded = _survivor(server.step(210), slot)
    assert reloaded["magazine"] == player["magazine"] and reloaded["reserve"] < player["reserve"], reloaded
    return start


def _engage(server, client, first, second, start):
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
    server.control(first, melee=True, pitch=-0.22)
    state = server.step(6)
    server.control(first, pitch=-0.22)
    for _ in range(12):
        if _survivor(state, first)["kills"]:
            break
        state = server.step(5)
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
    server.control(first)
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
    server.control(second, interact=True)
    partial = _survivor(server.step(60), first)
    assert 0.5 < partial["revive"] < 2.0 and partial["state"] == "Downed", partial
    server.control(second)
    assert _survivor(server.step(2), first)["revive"] == 0
    server.control(second, interact=True)
    state = server.step(181)
    restored = _survivor(state, first)
    assert restored["state"] == "Standing" and restored["health"] == restored["maximum"], restored
    client.wait(lambda s: _survivor(s, first)["state"] == "Standing")
    server.save("revived", state)
    return player["kills"]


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
            start = _controls(server, first, a)
            kills = _engage(server, second, a, b, start)
            second.wait(lambda s: len(s["players"]) == 2)
        server.wait(lambda s: s["server"]["players"] == 0, timeout=30)
        cleared = server.step(6)
        assert not cleared["players"] and not cleared["walkers"] and cleared["survival"]["round"] == 0
        server.save("empty_again", cleared)
    return {"zone": zone, "clients": 2, "kills": kills, "revived": True, "released_slots": 2}
