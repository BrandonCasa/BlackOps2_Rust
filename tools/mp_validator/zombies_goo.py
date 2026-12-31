"""Check a Die Rise floor shot, two player slides and damage through real clients."""
from contextlib import ExitStack, contextmanager
import math
import secrets

from zombies import _advance, _join, _replicated, _survivor


PISTOL = "m1911_zm"
GUN = "slipgun_zm"
# Supported opening lane also used by the solo fixed-tick movement check.
# The host accepts the centre of the player hull for staging.
START = [39.6842, 87.18, -32.385]
TARGET = [40.7366, 86.157, -34.9257]
SIDE = [42.60, 87.18, -34.15]


def _distance(a, b):
    return math.dist(a[::2], b[::2])


def _look(eye, point):
    x, y, z = (b - a for a, b in zip(eye, point))
    return dict(yaw=math.atan2(-x, -z), pitch=math.atan2(y, math.hypot(x, z)))


def _place(server, peer, slot, position, point):
    look = _look([position[0], position[1] + .72, position[2]], point)
    peer.control(slot, **look)
    server.place(slot, position, **look)
    actor = _survivor(_advance(server, peer, 12), slot)
    assert actor["grounded"] and actor["state"] == "Standing" and _distance(actor["position"], position) < .25, actor
    return actor


def _side_view(server, peer, slot):
    for position in (SIDE, [38.89, 87.18, -35.69], [42.27, 87.18, -35.3]):
        try:
            actor = _place(server, peer, slot, position, TARGET)
        except AssertionError:
            continue
        if not actor["goo_contact"] and _distance(actor["position"], TARGET) > 1.56:
            return actor
    raise AssertionError("No supported observer viewpoint clear of the wet floor")


def _watch(peer, slot, actor):
    # The paired floor shots look down. Raise the spectator's view to the
    # approaching teammate's torso for a separate crossing capture.
    x, y, z = TARGET
    peer.control(slot, **_look(actor["eye"], [x, y + .85, z]))


def _event(ordnance, kind, owner, shot, weapon):
    rows = [e for e in ordnance["events"] if e["kind"] == kind and e["owner"] == owner and e["shot"] == shot]
    assert len(rows) == 1 and rows[0]["weapon"] == weapon, (kind, owner, shot, rows)
    return rows[0]


def _proof(before, after, slot, weapon, target=None):
    old, new = before["ordnance"], after["ordnance"]
    a, b = _survivor(before, slot), _survivor(after, slot)
    assert a["weapon"] == b["weapon"] == weapon and a["magazine"] == b["magazine"] + 1, (a, b)
    assert new["shots"] == old["shots"] + 1 and new["impacts"] == old["impacts"] + 1, (old, new)
    previous = {e["id"] for e in old["events"]}
    shots = [e for e in new["events"] if e["kind"] == "shot" and e["id"] not in previous]
    assert len(shots) == 1, shots
    shot = shots[0]["shot"]
    assert shot == new["shots"], (shot, new["shots"])
    launch = _event(new, "shot", slot, shot, weapon)
    impact = _event(new, "impact", slot, shot, weapon)
    assert impact["id"] > launch["id"] and impact["target"] == target and not new["bolts"], new
    result = dict(owner=slot, shot=shot, weapon=weapon, impact=impact)
    if target is None:
        assert not old["pools"] and len(new["pools"]) == 1 and new["kills"] == old["kills"], new
        pool, = new["pools"]
        assert pool["owner"] == slot and pool["shot"] == shot and math.dist(pool["origin"], TARGET) < .35, pool
        result["origin"] = pool["origin"]
    else:
        victim = next(w for w in before["walkers"] if w["id"] == target)
        remaining = next((w["health"] for w in after["walkers"] if w["id"] == target), 0)
        if weapon == PISTOL:
            assert 0 < remaining < victim["health"] and b["kills"] == a["kills"], (victim, remaining)
        else:
            kill = _event(new, "kill", slot, shot, weapon)
            assert kill["target"] == target and not remaining and b["kills"] > a["kills"], (kill, b)
            assert new["kills"] > old["kills"], new
        result.update(victim=target, health_before=victim["health"], health_after=remaining)
    return result


def _flight(before, state, slot):
    # This lane is longer than a single fixed tick of bolt travel. Inspect
    # that tick on the host, even though clients receive every third tick.
    old, now = before["ordnance"], state["ordnance"]
    assert not old["bolts"] and len(now["bolts"]) == 1 and not now["pools"], now
    assert now["shots"] == old["shots"] + 1 and now["impacts"] == old["impacts"], now
    bolt, = now["bolts"]
    event = _event(now, "shot", slot, now["shots"], GUN)
    assert bolt["owner"] == slot and bolt["shot"] == event["shot"], bolt
    assert math.dist(event["point"], bolt["position"]) > .5, (event, bolt)
    return bolt


def _playback(peer, replica, event, previous=None):
    # Older dev builds supplied replicated events but no local playback counters.
    if "playback" not in replica["ordnance"]:
        return None
    assert replica["ordnance"]["playback"] is not None, "Expected a graphical survival client"
    played = peer.wait(lambda s: s["ordnance"]["playback"]["last_id"] >= event["id"])
    # Leave the host paused while rendering the same network update again.
    # Duplicate launches, impacts, or trails must not survive that replay.
    later = peer.wait(lambda s: s["frame"] >= played["frame"] + 3)
    ordnance = later["ordnance"]
    counts = ordnance["playback"]
    assert counts == played["ordnance"]["playback"] and counts["trails"] == 0, (event, counts)
    for kind in ("shots", "impacts", "kills"):
        assert counts[kind] == ordnance[kind], (kind, counts, ordnance[kind])
    if previous is not None:
        entries = [e for e in ordnance["events"] if previous["last_id"] < e["id"] <= counts["last_id"]
                   and e["kind"] in ("step", "slip")]
        assert event in entries and counts["steps"] - previous["steps"] == len(entries), (entries, counts)
    return counts


def _sockets(shots):
    """Every remote launch needs the firing model's real world-space muzzle."""
    for index, shot in enumerate(shots, 1):
        for slot, data in shot["playback"].items():
            if data is not None:
                expected = sum(s["owner"] != int(slot) for s in shots[:index])
                assert data["remote_sockets"] == expected, (index, slot, expected, data)


def _fire(server, peers, slot, point, weapon, label, target=None):
    client = peers[slot]
    aim = _look(_survivor(server.state(), slot)["eye"], point)
    client.control(slot, **aim)
    before = _advance(server, client, 6)
    server.save(f"{label}_before", before)
    a = _survivor(before, slot)
    assert a["grounded"] and a["weapon"] == weapon and a["magazine"] > 0, a
    assert abs(math.remainder(a["yaw"] - aim["yaw"], math.tau)) < .01 and abs(a["pitch"] - aim["pitch"]) < .01, a
    client.control(slot, **aim, fire=True)
    try:
        for _ in range(5):
            state = _advance(server, client, 1 if target is None else 3)
            if state["ordnance"]["shots"] > before["ordnance"]["shots"]:
                break
    finally:
        client.control(slot, **aim)
    if target is None:
        server.save(f"{label}_flight", state)
        bolt = _flight(before, state, slot)
    after = _advance(server, client, 9)
    server.save(label, after)
    result = _proof(before, after, slot, weapon, target)
    if target is None:
        result["flight"] = bolt
    result["playback"] = {}
    for peer_slot, peer in peers.items():
        replica = peer.wait(lambda s: s["ordnance"]["impacts"] >= after["ordnance"]["impacts"])
        peer.save(label, replica)
        assert _survivor(replica, slot)["local"] == (slot == peer_slot)
        received = _proof(before, replica, slot, weapon, target)
        assert received["shot"] == result["shot"] and received["impact"]["id"] == result["impact"]["id"], received
        event = (received["impact"] if target is None or weapon == PISTOL else
                 _event(replica["ordnance"], "kill", slot, result["shot"], weapon))
        result["playback"][peer_slot] = _playback(peer, replica, event)
        if target is None:
            assert math.dist(result["origin"], received["origin"]) < .025, received
    if target is None:
        _sockets([result])
    return result


def _grip(actor):
    assert actor["weapon"] == GUN and not actor["local"], actor
    grip = actor["grip"]
    assert grip and grip["weapon"] == GUN, ("Missing the remote Sliquifier hand pose", actor)
    assert 0 <= grip["grip_error_m"] < .018 and 0 <= grip["trigger_error_m"] < .040, grip
    assert 0 <= grip["socket_angle_deg"] < 1., grip
    muzzle = grip["muzzle"]
    assert muzzle and len(muzzle) == 3 and all(math.isfinite(v) for v in muzzle), grip
    assert .1 < math.dist(muzzle, actor["eye"]) < 2., (muzzle, actor["eye"])
    return grip


def _remote_pose(peer, state, name):
    remote = next((p for p in state["players"] if p.get("weapon") == GUN and not p["local"]), None)
    if remote is None or "grip" not in remote:
        peer.save(name, state)
        return None
    # Give transforms and the independently animated remote model a few
    # render frames to apply the paused host's latest movement snapshot.
    sample = peer.wait(lambda s: s["frame"] >= state["frame"] + 3)
    peer.save(name, sample)
    return _grip(_survivor(sample, remote["id"]))


def _view(peer, name, *, wet):
    def ready(state):
        gel = state.get("renderer", {}).get("gel", {})
        pools = state["ordnance"]["pools"]
        local = next((p for p in state["players"] if p["local"]), None)
        if not local or abs(local["pitch"] - _look(local["eye"], TARGET)["pitch"]) >= .002:
            return False
        return (len(state["players"]) == 2 and all(p["rig_ready"] for p in state["players"])
                and len(pools) == int(wet) and (not wet or pools[0]["radius"] > 1.50)
                and gel.get("draws_per_frame") == gel.get("pools") == int(wet)
                and (not wet or gel.get("completed_frames", 0) > 0))

    state = peer.wait(ready, timeout=60)
    grip = _remote_pose(peer, state, name)
    local, = [p for p in state["players"] if p["local"]]
    return local, peer.screenshot(name), grip


def _coverage(clean, wet):
    a, b = clean[0], wet[0]
    assert a["id"] == b["id"] and a["weapon"] == b["weapon"] and a["ads"] == b["ads"] == 0, (a, b)
    assert a["grounded"] and b["grounded"] and math.dist(a["eye"], b["eye"]) < .015, (a, b)
    assert abs(math.remainder(a["yaw"] - b["yaw"], math.tau)) < .005, (a, b)
    assert abs(a["pitch"] - b["pitch"]) < .005, (a, b)
    return _purple(clean[1], wet[1])


def _purple(clean, wet):
    from PIL import Image, ImageChops

    def mask(path):
        with Image.open(path) as image:
            w, h = image.size
            r, g, b = image.convert("RGB").crop((w//4, h//4, 3*w//4, 2*h//3)).split()
            return ImageChops.subtract(ImageChops.darker(r, b), g)
    change = ImageChops.subtract(mask(wet), mask(clean))
    fraction = sum(change.histogram()[12:]) / (change.width * change.height)
    assert fraction > .03, f"Insufficient new liquid in {wet}: {fraction:.3f}"
    return fraction


def _contact(start, coast):
    end = coast["ordnance"]
    assert len(start["pools"]) == len(end["pools"]) == 1
    assert all(start[k] == end[k] for k in ("shots", "impacts", "kills"))
    pool, = end["pools"]
    previous = {e["id"] for e in start["events"]}
    steps = [e for e in end["events"] if e["kind"] == "step" and e["id"] not in previous]
    assert len(steps) == 1, steps
    step, = steps
    assert start["tick"] <= step["tick"] < end["tick"] and step["weapon"] == GUN, step
    assert step["owner"] == pool["owner"] and step["shot"] == pool["shot"], step
    assert _distance(step["point"], pool["origin"]) <= pool["radius"] + .01, step
    return step


def _cross(server, peers, slot, point, *, wet):
    peer = peers[slot]
    yaw = _look(START, TARGET)["yaw"]
    _place(server, peer, slot, START, TARGET)
    start = server.state()["ordnance"] if wet else None
    prior, playback, grip = {}, {}, None
    if wet:
        for observer, other in peers.items():
            before = other.wait(lambda s: s["ordnance"]["tick"] >= start["tick"] - 2)
            prior[observer] = before["ordnance"].get("playback")
    peer.control(slot, yaw=yaw, movement=[0., 1.], sprint=True)
    running = peer.state()["tick"]
    peer.wait(lambda s: s["tick"] >= running + 5)
    for _ in range(12):
        state = _advance(server, peer, 3)
        actor = _survivor(state, slot)
        # Release at one world-space checkpoint. The bolt's collision
        # radius places the actual wet centre a little short of the aim.
        if _distance(actor["position"], TARGET) < .86:
            break
    peer.control(slot, yaw=yaw)
    assert actor["grounded"] and actor["goo_contact"] is wet and _distance(actor["position"], point) < 1., actor
    entry = math.hypot(*actor["velocity"][::2])
    assert entry > 6., actor
    # Let the four-entry network input queue fill with neutral packets
    # before measuring the same nine ticks of coast on each surface.
    released = peer.state()["tick"]
    peer.wait(lambda s: s["tick"] >= released + 5)
    coast = _advance(server, peer, 9)
    assert coast["tick"] == state["tick"] + 9
    p = _survivor(coast, slot)
    speed = math.hypot(*p["velocity"][::2])
    label = f"{'wet' if wet else 'dry'}_{slot}"
    server.save(label, dict(entry=state, coast=coast))
    assert p["grounded"] and p["goo_contact"] is wet and p["state"] == "Standing", p
    if wet:
        assert speed > .9 * entry and _distance(actor["position"], p["position"]) > .85, (actor, p)
        step = _contact(start, coast)
        for observer, other in peers.items():
            replica = _replicated(other, slot, p, observer == slot)
            assert replica["goo_contact"], replica
            observed = other.wait(lambda s: step in s["ordnance"]["events"])
            playback[observer] = _playback(other, observed, step, prior[observer])
            if observer != slot:
                ready = other.wait(lambda s: _survivor(s, slot)["rig_ready"])
                grip = _remote_pose(other, ready, label)
                other.screenshot(f"crossing_{slot}")
            else:
                other.save(label, observed)
        stopped = _survivor(server.step(54), slot)
        assert not stopped["goo_contact"] and _distance(point, stopped["position"]) > 1.524, stopped
    else:
        assert speed < .75 * entry, (actor, p)
    return dict(slot=slot, wet=wet, entry=entry, coast=speed, entry_position=actor["position"],
                step=step if wet else None, playback=playback, grip=grip,
                start_tick=state["tick"], end_tick=coast["tick"])


def _damage(server, peers, pistol, goo):
    state = server.state()
    for _ in range(30):
        if state["walkers"]:
            break
        state = server.step(12)
    assert state["walkers"], "The first survival round never spawned a walker"
    victim = min(state["walkers"], key=lambda w: _distance(START, w["position"]))
    x, y, z = victim["position"]
    for dx, dz in ((0., 2.), (2., 0.), (-2., 0.), (0., -2.)):
        pos = [x + dx, y + .96, z + dz]
        try:
            _place(server, peers[pistol], pistol, pos, [x, y + .9, z])
        except AssertionError:
            continue
        break
    else:
        raise AssertionError(f"No supported player approach to walker {victim}")

    def chest():
        walker = next(w for w in server.state()["walkers"] if w["id"] == victim["id"])
        x, y, z = walker["position"]
        return [x, y + .9, z]

    hurt = _fire(server, peers, pistol, chest(), PISTOL, "pistol_hit", victim["id"])
    _place(server, peers[goo], goo, pos, chest())
    killed = _fire(server, peers, goo, chest(), GUN, "goo_kill", victim["id"])
    return dict(hurt=hurt, killed=killed)


@contextmanager
def _session(start_game, log_dir, name):
    password = {"ORIGINS_MATCH_PASSWORD": secrets.token_urlsafe(16)}
    directory = log_dir / name
    args = ["--dedicated", "zombies", "--map", "dierise", "--bind", "127.0.0.1:0"]
    with start_game(args, directory, paused=True, name="server", env=password) as server:
        empty = server.step(60)
        assert empty["paused"] and not empty["players"] and not empty["server"]["lobby"]["public"]
        with ExitStack() as stack:
            alice, a = _join(server, stack, start_game, directory, "Alice", password)
            bob, b = _join(server, stack, start_game, directory, "Bob", password)
            peers = {a: alice, b: bob}
            assert a != b and all("--headless" not in peer.args for peer in peers.values())
            start = server.step(90)
            assert all(p["weapon"] == PISTOL for p in start["players"]) and not start["ordnance"]["shots"]
            yield server, peers, a, b
        server.wait(lambda s: s["server"]["players"] == 0, timeout=30)
        cleared = server.step(6)
        assert not cleared["players"] and not cleared["ordnance"]["pools"] and not cleared["ordnance"]["bolts"]


def validate(start_game, log_dir):
    with _session(start_game, log_dir, "zombies_goo") as (server, peers, a, b):
        alice, bob = peers[a], peers[b]
        server.call("zombies_grant", slot=a, weapon=GUN)
        armed = server.step(90)
        for slot, weapon in ((a, GUN), (b, PISTOL)):
            actor = _survivor(armed, slot)
            assert actor["weapon"] == weapon and actor["magazine"] > 0
            for observer, peer in peers.items():
                _replicated(peer, slot, actor, observer == slot)
        dry = [_cross(server, peers, slot, TARGET, wet=False) for slot in peers]
        side = _side_view(server, bob, b)
        shooter = _place(server, alice, a, START, TARGET)
        alice.control(a, **_look(shooter["eye"], TARGET))
        bob.control(b, **_look(side["eye"], TARGET))
        _advance(server, alice, 6)
        clean = {slot: _view(peer, "floor_clean", wet=False) for slot, peer in peers.items()}
        floor = _fire(server, peers, a, TARGET, GUN, "floor_shot")
        spread = server.step(54)
        assert spread["ordnance"]["shots"] == 1 and len(spread["ordnance"]["pools"]) == 1
        assert abs(spread["ordnance"]["pools"][0]["radius"] - 1.524) < .03
        wet_views = {slot: _view(peer, "floor_wet", wet=True) for slot, peer in peers.items()}
        coverage = {slot: _coverage(clean[slot], wet_views[slot]) for slot in peers}
        _watch(bob, b, side)
        wet_a = _cross(server, peers, a, floor["origin"], wet=True)
        _watch(alice, a, _side_view(server, alice, a))
        wet_b = _cross(server, peers, b, floor["origin"], wet=True)
        for baseline, wet in zip(dry, (wet_a, wet_b)):
            assert baseline["slot"] == wet["slot"] and abs(baseline["entry"] - wet["entry"]) < .5
            assert _distance(baseline["entry_position"], wet["entry_position"]) < .08, (baseline, wet)
            assert wet["coast"] - baseline["coast"] > 1.5, (baseline, wet)
        damage = _damage(server, peers, b, a)
        grips = dict(clean=clean[b][2], wet=wet_views[b][2], crossing=wet_a["grip"])
        assert not any(grips.values()) or all(grips.values()), grips
        result = dict(clients=2, shots=[floor, damage["hurt"], damage["killed"]], visible_fraction=coverage,
                      grips=grips, movement=[*dry, wet_a, wet_b],
                      assisted=["Host stages player positions and grants Alice the Sliquifier"])
        _sockets(result["shots"])
        server.save("evidence", result)
        return result
