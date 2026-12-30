"""Measure just the ballistic knife projectile at fixed, paused first-person poses."""

import math

from arsenal import equip, gun, loadout
from arsenal_visual import local_rig
from modes import Match
from viewmodel import PITCH, STREET, WALL_Z, _camera, _part, _player, _projectile


KNIFE = "knife_ballistic_mp"
SKY = .42
# At the fixed street pitch, even the extreme idle poses project the end of
# the blade inside this area. Exclude animated HUD text on the left and right.
GRIP = (.70, .64, .8125, .795)
SWING = (.24, .01, .90, 1.)


def _pixels(shown, hidden, region=(0., 0., 1., 1.)):
    from PIL import Image, ImageChops, ImageFilter

    with Image.open(shown) as first, Image.open(hidden) as second:
        assert first.size == second.size, "Paired viewport dimensions changed"
        width, height = first.size
        box = tuple(round(v * size) for v, size in zip(region, first.size * 2))
        diff = ImageChops.difference(first.crop(box).convert("RGB"), second.crop(box).convert("RGB"))
    red, green, blue = diff.split()
    peak = ImageChops.lighter(red, ImageChops.lighter(green, blue))
    mask = peak.point(lambda v: 255 if v >= 18 else 0).filter(ImageFilter.MedianFilter(3))
    count = mask.histogram()[255]
    bounds = mask.getbbox()
    if bounds:
        bounds = tuple(a + b for a, b in zip(bounds, box[:2] * 2))
    return {"pixels": count, "fraction": count / (width * height),
            "bounds": bounds, "region": box, "size": (width, height)}


def _pair(game, name, shown, image):
    """Do not advance simulation or change any other rig, camera or HUD state."""
    before = _part(shown, "blade")
    assert "shown" in before, "Build lacks per-blade mask telemetry"

    def show(visible):
        receipt = game.call("blade", visible=visible)
        return game.wait(lambda s: s["frame"] >= receipt["frame"] + 8, timeout=30)

    try:
        hidden = show(False)
        game.save(name + "-masked", hidden)
        masked = game.screenshot(name + "-masked")
    finally:
        restored = show(True)
    for state, expected in ((hidden, 0), (restored, before["shown"])):
        assert state["paused"] and state["tick"] == shown["tick"]
        assert _camera(state) == _camera(shown), "Camera drift during paired capture"
        blade = _part(state, "blade")
        assert blade["shown"] == expected, (blade, expected)
        assert blade["world"] == before["world"] and blade["axis"] == before["axis"]
        assert local_rig(state)["visible"] - expected == local_rig(shown)["visible"] - before["shown"]
    return _pixels(image, masked, SWING if name in ("melee", "sprint", "replacement", "in-hand", "insert")
                   else GRIP)


def _geometry(state, expected):
    player = _player(state)
    rig = local_rig(state)
    blade = _part(state, "blade")
    clip = _part(state, "tag_clip")
    assert {"shown", "axis"} <= blade.keys(), "Build lacks projectile geometry telemetry"
    assert blade["model"] == "t6_wpn_ballistic_knife_projectile"
    assert blade["visible"] == (expected != "spent") and blade["meshes"] > 0, blade
    assert blade["shown"] == (0 if expected == "spent" else blade["meshes"]), blade
    assert player["magazine"] == int(expected == "seated"), player["action"]
    assert player["ads"] == 0., "Ballistic Knife does not support ADS"
    assert math.isclose(math.hypot(*blade["axis"]), .0254, abs_tol=.0001)
    assert math.isclose(math.dist(clip["world"], blade["world"]), .1016, abs_tol=.0002)
    # The projectile mesh ends 3.07 source inches past its origin. The muzzle
    # is just ahead of the grip. Measure the exposed length from there.
    tip = [v + 3.07 * d for v, d in zip(blade["world"], blade["axis"])]
    exposed = math.dist(rig["sockets"]["tag_flash"], tip)
    camera = player["camera_position"]
    distance = math.dist(camera, blade["world"])
    offhand = math.dist(camera, rig["sockets"]["tag_knife_fx"])
    if expected == "seated":
        assert .175 < exposed < .185 and distance < 1.2, (exposed, distance)
        assert offhand < 1.25, f"Off-hand knife left the rig ({offhand:.3f} m)"
    if expected in ("entering", "replacement"):
        assert player["action"]["Reloading"]["empty"]
        assert not player["action"]["Reloading"]["transferred"]
        if expected == "replacement":
            assert distance < 1.1, f"Replacement remains offstage ({distance:.3f} m)"
    return {"tip_to_muzzle_m": exposed, "origin_distance_m": distance, "offhand_distance_m": offhand}


def _idle_time(state):
    idle = [track for track in local_rig(state)["hands"]
            if track["action"] in ("idleAnim", "emptyIdleAnim") and track["weight"] > .99]
    assert len(idle) == 1, "Expected the actual settled knife idle track"
    return idle[0]["seek"]


def validate(game):
    match = Match(game, "tdm")
    assert match.hz == 60 and match.state["map"] == "mp_nuketown_2020"
    slot = match.a
    assert match.player(slot)["local"]
    equip(match, loadout(gun("mp7_mp"), gun(KNIFE)))
    game.place(slot, STREET, pitch=PITCH)
    captures, issues, images = {}, {}, {}
    report = {"captures": captures, "failures": issues,
              "assists": ["BRP class change, duels and placement", "paused projectile-only mask"]}

    def check(name, fn):
        try:
            return fn()
        except (AssertionError, KeyError, TypeError, ValueError) as error:
            issues[name] = str(error) or type(error).__name__
            return {}

    def capture(name, ticks, expected="seated", *, pair=False, reserve=None, pitch=PITCH, **buttons):
        game.control(slot, pitch=pitch, **buttons)
        step = game.step(ticks)
        state = game.wait(lambda s: s["frame"] >= step["frame"] + 8 and local_rig(s)
                          and local_rig(s)["ready"] == local_rig(s)["players"] > 0, timeout=40)
        match.state = state
        game.save(name, state)
        player, rig = _player(state), local_rig(state)
        assert state["tick"] == step["tick"] and state["paused"] and player["health"] > 0
        images[name] = game.screenshot(name)
        row = captures[name] = {"expected": expected, "tick": state["tick"],
                                "weapon": player["weapon"], "magazine": player["magazine"],
                                "reserve": player["reserve"], "action": player["action"],
                                "signal": player["signal"], "clips": rig["hands"]}
        if expected == "stowed":
            if player["weapon"] != "mp7_mp" or any(p["tag"] == "blade" for p in rig["parts"]):
                issues[name] = "Knife attachment survived the swap to the primary"
        else:
            if player["weapon"] != KNIFE or rig["weapon"] != KNIFE:
                issues[name] = "Expected a locally equipped ballistic knife"
            if reserve is not None and reserve != player["reserve"]:
                issues[name] = f"Expected {reserve} spare blades, found {player['reserve']}"
            row.update(check(name + "-pose", lambda: _geometry(state, expected)))
            if pair:
                row.update(check(name + "-pair", lambda: _pair(game, name, state, images[name])))
        game.save("blade", report)
        return player

    def idle_phase(name, seconds):
        # The ten-second idle loop is on the scene clock. Seek by advancing
        # simulation from its measured phase, independent of map load duration.
        ticks = max(1, round((seconds - _idle_time(match.state)) % 10. * match.hz))
        capture(name, ticks, pair=True)
        actual = _idle_time(match.state)
        if abs(actual - seconds) > 1. / match.hz:
            issues[name + "-phase"] = f"Sampled {actual:.3f}s instead of {seconds:.3f}s"

    capture("equipped", 135, slot=1)
    capture("idle", 60, pair=True, reserve=3)
    capture("aim-input", 31, pair=True, ads=True)
    idle_phase("wrist-turn", 2.567)
    run = capture("sprint", 25, pair=True, movement=[0., 1.], sprint=True)
    if not run["sprinting"]:
        issues["sprint"] = "Sprint did not start"
    capture("sprint-return", 44, pair=True)
    melee = capture("melee", 7, melee=True, pair=True)
    if melee["signal"] != "Melee":
        issues["melee"] = "Did not observe the loaded melee swing"
    # Aim into clear sky. A dark projectile can blend into the shaded garage.
    game.place(slot, STREET, pitch=SKY)
    capture("ready", 96, pair=True, pitch=SKY)
    capture("shot", 1, "spent", reserve=3, fire=True, pair=True, pitch=SKY)
    report["flight"] = check("projectile", lambda: _projectile(images["ready"], images["shot"]))
    capture("empty", 17, "spent")
    capture("reload-start", 13, "entering")
    capture("replacement", 9, "replacement", pair=True)
    # The 1.667 s reload clip maps onto a 1.1 s action. Source time .404 s
    # (tick 16) shows the blade in hand, .533 s is the seating sound.
    capture("in-hand", 7, "replacement", pair=True)
    capture("insert", 6, "replacement", pair=True)
    interrupted = capture("interrupted", 5, "spent", reserve=3, melee=True, pair=True)
    if interrupted["signal"] != "Melee" or "Reloading" in interrupted["action"]:
        issues["interrupted"] = "Melee did not cancel the partial reload before transfer"
    capture("reloaded", 160, pair=True, reserve=2)
    capture("refire", 1, "spent", reserve=2, fire=True)
    capture("return", 136, pair=True, reserve=1)
    capture("primary", 135, "stowed", slot=0)
    capture("swap-back", 135, slot=1, reserve=1, pair=True)
    game.place(slot, [25.81, -.67, 11.45], pitch=PITCH)
    game.control(slot, pitch=PITCH, movement=[0., 1.])
    game.step(40)
    wall = capture("wall", 60, pair=True)
    idle_phase("wall-breath", 6.1)
    if not 0 < wall["camera_position"][2] - WALL_Z < .45:
        issues["wall"] = "Camera missed the near-wall sample"
    game.place(slot, STREET, pitch=PITCH)
    game.control(slot, pitch=PITCH)
    game.step(40)
    capture("third", 1, "spent", fire=True, reserve=1)
    capture("last-loaded", 136, reserve=0, pair=True)
    capture("last", 1, "spent", fire=True, reserve=0)
    capture("exhausted", 124, "spent", pair=True, reserve=0, reload=True)
    capture("empty-melee", 6, "spent", melee=True)
    game.control(slot, pitch=PITCH)
    game.step(95)
    capture("empty-primary", 135, "stowed", slot=0)
    capture("empty-swap-back", 135, "spent", slot=1, reserve=0, pair=True)
    for name, row in captures.items():
        if "fraction" not in row:
            continue
        # Sprint and the first frames of the reload can carry the blade offstage.
        if row["expected"] == "spent" and row["fraction"] > .00002:
            issues[name + "-pixels"] = "Mask changed the image after the blade was spent"
        if name not in ("sprint", "replacement") and row["expected"] != "spent" and row["fraction"] < .00005:
            issues[name + "-pixels"] = "Loaded blade made no measurable contribution to the frame"
    game.save("blade", report)
    assert not issues, issues
    return report
