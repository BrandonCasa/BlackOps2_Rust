"""Loopback checks for a dedicated game and independent player processes."""
import json
import math
import os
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
    roster = server.wait(lambda s: s["server"]["players"] == 2
                         and all(_player(s, i) and _player(s, i)["health"] > 0 for i in (a, b)))
    team = _player(roster, a)["team"]
    assert team != _player(roster, b)["team"]
    for peer in (attacker, victim):
        peer.wait(lambda s: s["rules"]["match_id"] == roster["rules"]["match_id"]
                  and all(_player(s, i) for i in (a, b)))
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
    server.wait(lambda s: _player(s, b)["health"] > 0)
    victim.wait(lambda s: _player(s, b)["health"] > 0)


def _join(address, name):
    return ["--join", address, "--headless", "--name", name]


def _deny_wrong_password(exe, address, log_dir):
    home = log_dir / "denied"
    home.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, LOCALAPPDATA=str(home.resolve()))
    env.pop("ORIGINS_MP_BRP_PORT", None)
    env[PASSWORD] = secrets.token_urlsafe(24)
    attempt = subprocess.run(
        [str(exe.resolve()), *_join(address, "Denied")], env=env,
        cwd=Path(__file__).resolve().parents[2], timeout=20, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    assert attempt.returncode != 0 and b"Incorrect lobby password" in attempt.stdout, (
        "The process did not report the expected password rejection"
    )


def test_network(exe: Path, log_dir: Path):
    from runner import Game

    dedicated = ["--dedicated", "mp", "--map", "mp_nuketown_2020", "--bots", "0",
                 "--mode", "tdm", "--bind", f"{HOST}:0"]
    public = {PASSWORD: ""}
    with Game(exe, [*dedicated, "--public"], log_dir, name="public", env=public) as server:
        session = server.wait(lambda s: s["ready"] and s["server"])["server"]
        address = session["addr"]
        listing = _advertisement(address)
        assert listing and listing["lobby"] == session["lobby"] and not listing["locked"]
        assert listing["players"] == 0
        with Game(exe, _join(address, "Alpha"), log_dir, name="alpha", env=public) as first:
            a = _joined(first, "Alpha")
            with Game(exe, _join(address, "Bravo"), log_dir, name="bravo", env=public) as second:
                b = _joined(second, "Bravo")
                assert (a, b) == (0, 1)
                assert _advertisement(address)["players"] == 2
                _combat(server, first, second, a, b)
            server.wait(lambda s: s["server"]["players"] == 1 and not _player(s, b))
            first.wait(lambda s: not _player(s, b))
            with Game(exe, _join(address, "Charlie"), log_dir, name="charlie", env=public) as third:
                assert _joined(third, "Charlie") == b
                updated = first.wait(lambda s: _player(s, b) and _player(s, b)["name"] == "Charlie")
                assert updated["rules"]["players"][str(b)]["deaths"] == 0
        server.wait(lambda s: s["server"]["players"] == 0 and not s["players"])

    private = {PASSWORD: secrets.token_urlsafe(24)}
    with Game(exe, dedicated, log_dir, name="private", env=private) as server:
        address = server.wait(lambda s: s["ready"] and s["server"])["server"]["addr"]
        assert _advertisement(address) is None
        _deny_wrong_password(exe, address, log_dir)
        assert server.state()["server"]["players"] == 0
        with Game(exe, _join(address, "Friend"), log_dir, name="friend", env=private) as client:
            assert _joined(client, "Friend") == 0
            server.wait(lambda s: s["server"]["players"] == 1)
    return {"clients": 2, "melee_kills": 1, "slot_reused": b, "private_join": True}
