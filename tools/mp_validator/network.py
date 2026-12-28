"""Loopback checks for a dedicated game and independent player processes."""
import json
import math
from pathlib import Path
import secrets
import socket
import subprocess
import time


PASSWORD = "ORIGINS_MATCH_PASSWORD"
HOST = "127.0.0.1"


def _player(state, slot):
    return next((p for p in state["players"] if p["id"] == slot), None)


def _joined(game, name):
    state = game.wait(lambda s: s["ready"] and s["client"]["slot"] is not None
                      and any(p["name"] == name and p["local"] for p in s["players"]), timeout=30)
    slot = state["client"]["slot"]
    player = _player(state, slot)
    assert player["name"] == name and player["local"]
    assert state["client"]["error"] is None
    return slot


def _advertisement(address):
    host, port = address.rsplit(":", 1)
    assert host == HOST
    query = b"ORIGLAN\x01" + secrets.token_bytes(8)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
        probe.bind((HOST, 0))
        probe.settimeout(1)
        probe.connect((host, int(port)))
        probe.send(query)
        try:
            reply = probe.recv(1024)
        except (TimeoutError, ConnectionRefusedError, ConnectionResetError):
            return None
    assert reply.startswith(query)
    return json.loads(reply[len(query):])


def _walk(server, client, slot):
    # Sample an open path in the actual spawn area for the melee check.
    for yaw in (0, math.pi / 2, math.pi, -math.pi / 2):
        start = _player(server.state(), slot)["position"]
        client.control(slot, movement=[0, 1], yaw=yaw, pitch=0)
        try:
            deadline = time.monotonic() + 2
            while time.monotonic() < deadline:
                end = _player(server.state(), slot)["position"]
                dx, dz = end[0] - start[0], end[2] - start[2]
                distance = math.hypot(dx, dz)
                if distance >= 1.5:
                    other = [a + (b - a) * 1.1 / distance for a, b in zip(start, end)]
                    return start, other, math.atan2(-dx, -dz)
                time.sleep(0.03)
        finally:
            client.release(slot)
    raise AssertionError("Client input never advanced the authoritative player 1.5 metres")


def _combat(server, attacker, victim, a, b):
    from arsenal import gun, loadout

    roster = server.wait(lambda s: s["server"]["players"] == 2
                         and all(_player(s, i) and _player(s, i)["health"] > 0 for i in (a, b)))
    team = _player(roster, a)["team"]
    assert team != _player(roster, b)["team"]
    for peer in (attacker, victim):
        peer.wait(lambda s: s["rules"]["match_id"] == roster["rules"]["match_id"]
                  and all(_player(s, i) for i in (a, b)))
    # An empty secondary slot exposes clients that put the launcher
    # in its own slot while still displaying the right model.
    server.select_class(b, loadout(gun("an94_mp", "gl")))
    origin, target, yaw = _walk(server, attacker, a)
    attacker.control(a, yaw=yaw)
    try:
        server.place(a, origin, yaw=yaw)
        server.place(b, target)
        for peer in (attacker, victim):
            peer.wait(lambda s: math.dist(_player(s, a)["position"], origin) < 0.4
                      and math.dist(_player(s, b)["position"], target) < 0.4)
        attacker.control(a, melee=True, yaw=yaw)

        def scored(state):
            rules = state["rules"]
            return (rules["players"][str(a)]["kills"] == 1
                    and rules["players"][str(b)]["deaths"] == 1
                    and rules["scores"][team] == 1)

        server.wait(scored)
        attacker.wait(scored)
        victim.wait(scored)
    finally:
        attacker.release(a)

    def ready(state, weapon):
        player = _player(state, b)
        return player["health"] > 0 and player["weapon"] == weapon and player["action"] == "Ready"

    server.wait(lambda s: ready(s, "an94_mp"))
    try:
        for weapon in ("gl_an94_mp", "an94_mp"):
            victim.control(b, alternate=True)
            host = server.wait(lambda s: _player(s, b)["weapon"] == weapon)
            victim.control(b)
            current = _player(host, b)
            assert current["slot"] == 0
            for peer in (victim, attacker):
                snapshot = peer.wait(lambda s: _player(s, b)["weapon"] == weapon)
                seen = _player(snapshot, b)
                assert (seen["slot"], seen["magazine"], seen["reserve"]) == (
                    0, current["magazine"], current["reserve"]), (current, seen)
            server.wait(lambda s: ready(s, weapon))
    finally:
        victim.release(b)


def _join(address, name):
    return ["--join", address, "--headless", "--name", name]


def _expect_rejection(start_game, address, log_dir, reason, *, wrong_password=False):
    name = "wrong-password" if wrong_password else "rejected"
    env = {PASSWORD: secrets.token_urlsafe(24)} if wrong_password else {}
    client = start_game(_join(address, "Denied"), log_dir, name=name, env=env)
    attempt = subprocess.run(
        client.args, env=client.env, cwd=Path(__file__).resolve().parents[2],
        timeout=20, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    assert attempt.returncode != 0 and reason.encode() in attempt.stdout, reason
    if wrong_password:
        assert env[PASSWORD].encode() not in attempt.stdout


def _face(server, observer, client, slot, yaw):
    client.control(slot, yaw=yaw)

    def turned(state):
        actor = _player(state, slot)
        return actor is not None and abs(actor["yaw"] - yaw) < .01

    server.wait(turned)
    observer.wait(turned)


def test_network(start_game, log_dir: Path):
    dedicated = ["--dedicated", "mp", "--map", "mp_nuketown_2020", "--bots", "0",
                 "--mode", "tdm", "--bind", f"{HOST}:0"]
    dedicated.extend(["--capacity", "2"])
    public = {PASSWORD: ""}
    with start_game([*dedicated, "--public"], log_dir, name="public", env=public) as server:
        session = server.wait(lambda s: s["ready"] and s["server"])["server"]
        address = session["addr"]
        listing = _advertisement(address)
        assert listing and listing["lobby"] == session["lobby"] and not listing["locked"]
        assert listing["players"] == 0
        with start_game(_join(address, "Alpha"), log_dir, name="alpha", env=public) as first:
            a = _joined(first, "Alpha")
            with start_game(_join(address, "Bravo"), log_dir, name="bravo", env=public) as second:
                b = _joined(second, "Bravo")
                assert (a, b) == (0, 1)
                assert _advertisement(address)["players"] == 2
                _face(server, second, first, a, 1.125)
                _expect_rejection(start_game, address, log_dir, "The lobby is full")
                _face(server, second, first, a, -.75)
                assert server.state()["server"]["players"] == 2
                _combat(server, first, second, a, b)
            server.wait(lambda s: s["server"]["players"] == 1 and not _player(s, b))
            first.wait(lambda s: not _player(s, b))
            with socket.create_connection((HOST, int(address.rsplit(":", 1)[1])), timeout=3):
                # A client that is still completing admission has no slot.
                _face(server, first, first, a, 1.5)
                assert _advertisement(address)["players"] == 1
            with start_game(_join(address, "Charlie"), log_dir, name="charlie", env=public) as third:
                assert _joined(third, "Charlie") == b
                updated = first.wait(lambda s: _player(s, b) and _player(s, b)["name"] == "Charlie")
                assert updated["rules"]["players"][str(b)]["deaths"] == 0
                assert updated["rules"]["players"][str(a)]["kills"] == 1
                _face(server, first, third, b, 2.125)
                third.release(b)
                first.release(a)
        server.wait(lambda s: s["server"]["players"] == 0 and not s["players"])

    private = {PASSWORD: secrets.token_urlsafe(24)}
    with start_game(dedicated, log_dir, name="private", env=private) as server:
        address = server.wait(lambda s: s["ready"] and s["server"])["server"]["addr"]
        assert _advertisement(address) is None
        _expect_rejection(start_game, address, log_dir, "Incorrect lobby password", wrong_password=True)
        assert server.state()["server"]["players"] == 0
        with start_game(_join(address, "Friend"), log_dir, name="friend", env=private) as client:
            assert _joined(client, "Friend") == 0
            server.wait(lambda s: s["server"]["players"] == 1)
            server.stop()
            closed = client.wait(lambda s: s["client"]["error"] is not None)["client"]
            assert closed["slot"] is None and closed["lobby"] is None
    test_bot_replacement(start_game, log_dir)
    finished = test_finished_admission(start_game, log_dir)
    return {"clients": 2, "melee_kills": 1, "slot_reused": b, "private_join": True,
            "full_rejected": True, "password_rejected": True, "server_stop_detected": True,
            "bot_replaced": True, "alternate_replicated": True, "finished_match": finished}


def test_bot_replacement(start_game, log_dir: Path):
    """Replacing the last opponent must not end an elimination match."""

    args = ["--dedicated", "mp", "--map", "mp_nuketown_2020", "--mode", "oic",
            "--bind", f"{HOST}:0", "--capacity", "2", "--bots", "1"]
    directory = log_dir / "replacement"
    with start_game(args, directory, paused=True, name="host") as server:
        address = server.state()["server"]["addr"]

        def check_roster(humans):
            server.wait(lambda s: s["server"]["players"] == humans)
            # Admission precedes the client's first class selection. Advance
            # one snapshot at a time until the ready player takes the seat.
            for _ in range(20):
                state = server.step(3)
                players = state["players"]
                if len(players) == 2 and sum(p["bot"] for p in players) == 2 - humans:
                    assert state["rules"]["phase"] == "Playing", state["rules"]
                    return state["rules"]["match_id"]
                time.sleep(0.04)
            raise AssertionError(f"Expected {humans} ready players, got {players}")

        with start_game(_join(address, "First"), directory, name="first") as first:
            match_id = check_roster(1)
            assert _joined(first, "First") == 0
            with start_game(_join(address, "Second"), directory, name="second") as second:
                assert check_roster(2) == match_id
                assert _joined(second, "Second") == 1
                for peer in (first, second):
                    state = peer.wait(lambda s: _player(s, 1) and _player(s, 1)["name"] == "Second")
                    assert state["rules"]["phase"] == "Playing" and state["rules"]["match_id"] == match_id
            assert check_roster(1) == match_id
            restored = first.wait(lambda s: any(p["bot"] for p in s["players"]))
            assert restored["rules"]["phase"] == "Playing" and restored["rules"]["match_id"] == match_id


def test_finished_admission(start_game, log_dir: Path):
    args = ["--dedicated", "mp", "--map", "mp_nuketown_2020", "--mode", "tdm",
            "--public", "--bind", f"{HOST}:0", "--capacity", "4", "--bots", "2",
            "--score-limit", "1"]
    directory = log_dir / "finished"
    with start_game(args, directory, paused=True, name="host", env={PASSWORD: ""}) as server:
        start = server.state()
        address = start["server"]["addr"]
        assert _advertisement(address)["lobby"] == start["server"]["lobby"]
        a, b = start["players"]
        assert a["team"] != b["team"]
        for p in (a, b):
            server.control(p["id"])
        server.step(90)
        server.place(a["id"], [8., -.6, 4.])
        server.place(b["id"], [8., -.6, 3.])
        server.control(a["id"], pitch=-.18, melee=True)
        result = server.step(50)
        assert result["rules"]["phase"] == "Finished", result["rules"]
        assert result["rules"]["scores"][a["team"]] == 1
        server.save("scoreboard", result)
        assert _advertisement(address) is None
        _expect_rejection(start_game, address, directory, "The match has ended")
        after = server.step(6)
        assert after["server"]["players"] == 0
        assert after["rules"]["phase"] == "Finished"
        assert after["rules"]["scores"] == result["rules"]["scores"]
    return {"discovery_removed": True, "admission_rejected": True}


def test_coop_doors(start_game, log_dir: Path):
    from contextlib import ExitStack
    from zombies import _join as join_survivor

    definition = Path(__file__).resolve().parents[2] / "gameplay/origins/game.json"
    game = json.loads(definition.read_text(encoding="utf-8"))
    catalog = game["content"]
    first = "connection.activate_zone_bunker_1.zone_start_a.zone_bunker_1a"
    door = next(d for d in game["access"]["doors"] if d["connection"] == first)
    site = next(i for i in catalog["interactions"] if i["action"].get("connection") == first)
    origin = next(p["position"] for p in catalog["placements"] if p["id"] == site["placement"])
    price = site["action"]["price"]
    closed = {c["id"] for c in catalog["zone_connections"] if c["initially_open"]}
    opened = closed | set(door["connections"])
    assert first not in closed and first in opened

    directory = log_dir / "coop-doors"
    args = ["--dedicated", "zombies", "--map", "origins", "--bind", f"{HOST}:0"]
    private = {PASSWORD: secrets.token_urlsafe(24)}
    with start_game(args, directory, paused=True, name="server", env=private) as server:
        for attempt in (1, 2):
            with ExitStack() as clients:
                buyer, slot = join_survivor(server, clients, start_game, directory, f"Buyer{attempt}", private)
                server.place(slot, origin)
                before = _player(server.step(5), slot)
                assert set(before["open_doors"]) == closed and before["points"] >= price, before
                assert before["prompt"] == f"Open door  [{price}]", before
                buyer.control(slot, interact=True)
                try:
                    for _ in range(30):
                        time.sleep(0.05)
                        state = server.step(3)
                        if first in _player(state, slot)["open_doors"]:
                            break
                    after = _player(state, slot)
                    assert after["points"] == before["points"] - price, after
                    assert set(after["open_doors"]) == opened, after
                    buyer.wait(lambda s: set(_player(s, slot)["open_doors"]) == opened)
                finally:
                    buyer.release(slot)
                server.save(f"purchase{attempt}", state)
                if attempt == 1:
                    late, other = join_survivor(server, clients, start_game, directory, "Late", private)
                    assert set(_player(late.state(), other)["open_doors"]) == opened
            server.wait(lambda s: s["server"]["players"] == 0, timeout=30)
            cleared = server.step(6)
            assert not cleared["players"] and cleared["survival"]["round"] == 0, cleared
    return {"purchases": 2, "connections_opened": len(opened - closed), "late_join": True}


def _view(origin, target, height):
    dx, dy, dz = [b - a for a, b in zip(origin, target)]
    yaw = math.atan2(-dx, -dz)
    pitch = math.atan2(dy + height, math.hypot(dx, dz))
    return {"yaw": yaw, "pitch": pitch}


def _capture(client, label, expected):
    state = client.wait(expected, timeout=90)
    frame = state["frame"]
    settled = client.wait(lambda s: expected(s) and s["frame"] >= frame + 16, timeout=90)
    client.save(label, settled)
    capture = client.screenshot(label)
    assert capture.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n"
    return str(capture)


def test_coop_render(start_game, log_dir: Path, zone="origins"):
    """Exercise the graphical client against authoritative co-op actors."""

    directory = log_dir / f"coop-render-{zone}"
    dedicated = ["--dedicated", "zombies", "--map", zone, "--bind", f"{HOST}:0"]
    with start_game(dedicated, directory, name="host", paused=True) as server:
        address = server.state()["server"]["addr"]
        join = ["--join", address, "--name", "Scout"]
        with start_game(join, directory, name="camera") as viewer, \
                start_game(_join(address, "Ranger"), directory, name="teammate") as ally:
            initial = server.step(24)
            a, b = _joined(viewer, "Scout"), _joined(ally, "Ranger")
            assert a != b and initial["server"]["players"] == 2
            origin = _player(initial, a)["position"]
            spawn_yaw = _player(initial, a)["yaw"]
            for angle in (0, math.pi / 2, -math.pi / 2, math.pi):
                server.place(b, origin)
                server.control(b, movement=[0, 1], yaw=spawn_yaw + angle)
                state = server.step(52)
                target = _player(state, b)["position"]
                if math.dist(target, origin) >= 2.4:
                    break
            else:
                raise AssertionError("No open co-op spawn path for a full-body view")
            view = _view(origin, target, -.48)
            viewer.control(a, **view)
            server.control(a, **view)
            server.control(b, **_view(target, origin, 0))
            state = server.step(18)
            target = _player(state, b)["position"]

            def team(s):
                return (len(s["players"]) == 2
                        and all(p["rig_ready"] for p in s["players"])
                        and math.dist(_player(s, b)["position"], target) < .2)

            teammate = _capture(viewer, "survivors", team)
            for _ in range(90):
                state = server.step(12)
                origin = _player(state, a)["position"]
                enemy = min(state["walkers"], default=None,
                            key=lambda w: math.dist(origin, w["position"]))
                if enemy and math.dist(origin, enemy["position"]) < 5:
                    break
            else:
                raise AssertionError("A live walker did not approach the survivors")
            view = _view(origin, enemy["position"], .38)
            viewer.control(a, **view)
            server.control(a, **view)
            state = server.step(4)
            assert state["survival"]["round"] == 1

            def horde(s):
                return any(w["id"] == enemy["id"] and w["rig_ready"]
                           and math.dist(w["position"], enemy["position"]) < .5
                           for w in s["walkers"])

            encounter = _capture(viewer, "walker", horde)
            server.stop()
            lost = viewer.wait(lambda s: s["launch"] == {"type": "disconnected"})
            assert lost["client"]["error"] and lost["client"]["slot"] is None
            return {"teammate": teammate, "walker": encounter, "map": zone, "disconnected": True}
