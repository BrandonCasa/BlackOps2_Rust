"""Build through ordinary client interactions and fire the single claimed weapon."""
import math

from zombies import _advance, _replicated, _survivor
from zombies_goo import GUN, PISTOL, START, TARGET, _fire, _look, _place, _session, _side_view


def _bench(state):
    data = state["ordnance"]["workbench"]
    assert data and len(data["parts"]) == 4 and len({p["model"] for p in data["parts"]}) == 4, data
    return data


def _check(state, installed, carried, claimed=None):
    bench = _bench(state)
    assert len({p["id"] for p in state["players"]}) == len(state["players"]) == 2
    assert bench["built"] == (len(installed) == 4) and bench["claimed"] == claimed, bench
    assert len(set(carried.values())) == len(carried) and not set(installed).intersection(carried)
    for i, part in enumerate(bench["parts"]):
        assert part["installed"] == (i in installed) and part["carried_by"] == carried.get(i), part
        assert part["taken"] == (i in installed or i in carried), part
    for player in state["players"]:
        assert player["state"] == "Standing" and player["health"] > 0, player
        assert player["weapon"] == (GUN if player["id"] == claimed else PISTOL), player
    assert not state["ordnance"]["shots"]
    return bench


def _snapshot(server, peers, label, state, installed, carried, claimed=None):
    expected = _check(state, installed, carried, claimed)
    server.save(label, state)
    tick = state["ordnance"]["tick"]
    for peer in peers.values():
        # The host publishes every third tick. During an active hold, require
        # progress at the precise replicated tick, allowing its two-tick lag.
        replica = peer.wait(lambda s: s["ordnance"]["tick"] >= tick - 2)
        peer.save(label, replica)
        actual = _check(replica, installed, carried, claimed)
        lag = tick - replica["ordnance"]["tick"]
        assert 0 <= lag <= 2 and actual["bench"] == expected["bench"] and actual["parts"] == expected["parts"]
        for a, b in zip(actual["progress"], expected["progress"], strict=True):
            assert abs(a - max(0., b - lag / 60)) < .002, (a, b, lag)


def _positions(point):
    # The first choices are grounded approaches measured on the same
    # exported level in solo. Recheck host support and the actual use prompt.
    for x, z, feet in (
        (60.884, 8.433, (59.823, 28.481, 9.493)),
        (60.884, 8.433, (61.865, 28.480, 9.903)),
        (70.050, 2.892, (68.550, 32.950, 2.843)),
        (60.098, 7.433, (60.098, 33.024, 8.933)),
        (55.596, -2.023, (54.279, 28.480, -.986)),
        (55.941, 13.431, (57.001, 28.480, 12.370)),
    ):
        if math.dist(point[::2], (x, z)) < .2:
            yield [feet[0], feet[1] + .96, feet[2]]
    x, y, z = point
    for i in range(8):
        angle = math.pi * i / 4
        yield [x + 1.1 * math.sin(angle), y + .36, z + 1.1 * math.cos(angle)]


def _stage(server, peer, slot, point, prompt, avoid=None):
    for pos in _positions(point):
        if avoid and math.dist(pos[::2], avoid[::2]) < .95:
            continue
        look = _look([pos[0], pos[1] + .72, pos[2]], point)
        peer.control(slot, **look)
        server.place(slot, pos, **look)
        actor = _survivor(_advance(server, peer, 12), slot)
        if not actor["grounded"]:
            actor = _survivor(server.step(15), slot)
        if actor["grounded"] and actor["state"] == "Standing" and actor["prompt"].startswith(prompt):
            peer.wait(lambda s: _survivor(s, slot)["prompt"].startswith(prompt))
            return actor
    raise AssertionError(f"No supported approach to {prompt} near {point}: {actor}")


def _control(peers, actors, held):
    for actor in actors:
        slot = actor["id"]
        peers[slot].control(slot, yaw=actor["yaw"], pitch=actor["pitch"], interact=held)


def _hold(server, peers, ticks):
    # Flush the host's four-entry input queue after a press or release,
    # then refresh both clients before each short burst of server ticks.
    refresh = 6
    while ticks:
        chunk = min(12, ticks)
        pending = [(peer, peer.state()["tick"] + refresh) for peer in peers.values()]
        for peer, tick in pending:
            peer.wait(lambda s, target=tick: s["tick"] >= target)
        state = server.step(chunk)
        ticks -= chunk
        refresh = 2
    return state


def _progress(state, peers, ticks):
    progress = _bench(state)["progress"]
    for slot in range(len(progress)):
        expected = ticks / 60 if slot in peers else 0.
        assert abs(progress[slot] - expected) < .002, (progress, slot, expected)


def _claim_change(built, claimed):
    """Check the bench model's area above the prompt, crosshair and viewmodel."""
    from PIL import Image, ImageChops

    with Image.open(built) as a, Image.open(claimed) as b:
        assert a.size == b.size
        w, h = a.size
        delta = ImageChops.difference(a.convert("RGB"), b.convert("RGB")).convert("L")

    def changed(top, bottom):
        region = delta.crop((round(.38 * w), round(top * h), round(.62 * w), round(bottom * h)))
        return sum(region.histogram()[12:]) / (region.width * region.height)

    bench, background = changed(.1, .4), changed(.01, .07)
    assert bench > .035 and bench > 3 * background + .02, (built, claimed, bench, background)
    return dict(bench=bench, background=background)


def _install(server, peers, start, installed):
    layout = _bench(server.state())
    carried = {}
    for index, slot in enumerate(peers, start):
        peer = peers[slot]
        actor = _stage(server, peer, slot, layout["parts"][index]["origin"], "Pick up Sliquifier part")
        _control(peers, [actor], True)
        _advance(server, peer, 6)
        _control(peers, [actor], False)
        state = _advance(server, peer, 6)
        carried[index] = slot
        _snapshot(server, peers, f"pickup_{index}", state, installed, carried)
    actors = []
    for slot, peer in peers.items():
        avoid = actors[0]["position"] if actors else None
        actors.append(_stage(server, peer, slot, layout["bench"], "Hold to add Sliquifier part", avoid))
    if not installed:
        _control(peers, actors, True)
        partial = _hold(server, peers, 36)
        _progress(partial, peers, 36)
        _snapshot(server, peers, "partial", partial, installed, carried)
        _control(peers, actors, False)
        reset = _hold(server, peers, 6)
        _progress(reset, peers, 0)
        _snapshot(server, peers, "cancelled", reset, installed, carried)
    _control(peers, actors, True)
    nearly = _hold(server, peers, 177)
    _progress(nearly, peers, 177)
    _snapshot(server, peers, f"holding_{start}", nearly, installed, carried)
    built = _hold(server, peers, 3)
    assert built["tick"] == nearly["tick"] + 3
    _progress(built, peers, 0)
    installed.update(carried)
    _check(built, installed, {})
    server.save(f"completed_{start}", built)
    _control(peers, actors, False)
    _snapshot(server, peers, f"installed_{start}", _hold(server, peers, 6), installed, {})
    return actors


def validate(start_game, log_dir):
    with _session(start_game, log_dir, "zombies_bench") as (server, peers, a, b):
        installed = set()
        initial = server.state()
        _snapshot(server, peers, "empty_bench", initial, installed, {})
        _install(server, peers, 0, installed)
        alice, bob = _install(server, peers, 2, installed)
        ready = server.state()
        _snapshot(server, peers, "built", ready, installed, {})
        built, changes = {}, {}
        for slot, peer in peers.items():
            peer.wait(lambda s: _survivor(s, slot)["prompt"] == "Take Sliquifier")
            built[slot] = peer.screenshot("built")
        _control(peers, [alice], True)
        _advance(server, peers[a], 6)
        _control(peers, [alice], False)
        _advance(server, peers[a], 6)
        acquired = server.step(90)
        _snapshot(server, peers, "claimed", acquired, installed, {}, a)
        _control(peers, [bob], True)
        _advance(server, peers[b], 6)
        _control(peers, [bob], False)
        denied = _advance(server, peers[b], 6)
        _snapshot(server, peers, "second_claim", denied, installed, {}, a)
        for slot, peer in peers.items():
            _replicated(peer, a, _survivor(denied, a), slot == a)
            changes[slot] = _claim_change(built[slot], peer.screenshot("claimed"))
        _side_view(server, peers[b], b)
        _place(server, peers[a], a, START, TARGET)
        shot = _fire(server, peers, a, TARGET, GUN, "claimed_shot")
        result = dict(clients=2, build_ticks=180, cancelled_ticks=36, bench=_bench(denied), shot=shot,
                      changed_fraction=changes,
                      assisted=["Host places both players near grounded interactions and the firing lane"])
        server.save("evidence", result)
        return result
