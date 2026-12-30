"""Compare shot events to animated sockets and actual rendered trail transforms."""

import json
import math
from pathlib import Path

from arsenal import equip, gun, loadout
from arsenal_visual import local_rig
from modes import Match
from viewmodel import _muzzle


INCH = .0254
FAMILIES = Path(__file__).resolve().parents[2] / "gameplay/origins/tracers.json"
LENGTHS = {"pistol": .14, "smg": .18, "assaultrifle": .24, "dsr50_tracer": .24, "shotgun": .29, "lmg": .29}


def flash(active, shot, family, age):
    """Measure the actual flash entity against the same traced ray as the card."""
    if age >= .018:
        assert not active, ("muzzle flash survived 18ms", active)
        return
    assert len(active) == 1, ("expected one flash", active)
    plume = active[0]
    start, end = shot["start"], shot["end"]
    distance = math.dist(start, end)
    assert math.dist(plume["start"], start) < .0001, ("offset flash", plume, shot)
    length = plume["length"]
    low, high = (min(distance, LENGTHS[family] * factor) for factor in (.90, 1.10))
    assert low - .0001 <= length <= high + .0001, ("flash length", family, plume)
    tip = [a + (b - a) * length / distance for a, b in zip(start, end)]
    assert math.dist(plume["tip"], tip) < .0001, ("flash off shot axis", plume, tip)
    if age == 0:
        assert .8 < plume["opacity"] <= 1., ("dim fresh flash", plume)
    else:
        assert 0 < plume["opacity"] < .12, ("flash did not fade by the second frame", plume)
    return plume


def segment(active, shot, definition, age):
    """Check both edges of the card independently of the render system."""
    start, end = shot["start"], shot["end"]
    distance = math.dist(start, end)
    smoke = definition["kind"] == "Smoke"
    speed = (.1 if smoke else definition["speed"]) * INCH
    if smoke and age >= definition["fade_time"] or not smoke and age * speed >= distance:
        assert not active, ("trail survived impact or fade", active, age)
        return
    assert len(active) == 1, ("expected exactly one card", active)
    card = active[0]
    travel = age * speed
    length = min(definition["beam_length"] * INCH, distance - travel)
    assert card["kind"] == definition["kind"] and abs(card["length"] - length) < .002, card
    assert 0 < card["width"] <= definition["beam_width"] * INCH + 1.e-5, card
    for key, along in (("start", travel), ("end", travel + length)):
        expected = [a + (b - a) * along / distance for a, b in zip(start, end)]
        if smoke:
            expected[1] += 2 * INCH * age
        assert math.dist(card[key], expected) < .002, (key, expected, card)


def anchors(player, previous, rig, shot, left):
    # The first presentation samples the barrel before recoil if the new
    # action clip needs an asynchronous load. A subsequent paused frame can
    # already show the fully kicked-back barrel. Check both actual poses.
    key = "tag_flash_left" if left else "tag_flash"
    before = previous["sockets"][key]
    after = rig["sockets"][key]
    assert shot["owner"] == player["id"] and shot["left"] == left and shot["socket"], shot
    gaps = [math.dist(shot["start"], socket) for socket in (before, after)]
    gap = min(gaps)
    eye = math.dist(shot["start"], player["camera_position"])
    assert gap < .003 and eye > .15, ("tracer came from the wrong location", gaps, eye, shot)
    return dict(socket_gap_m=gap, before_m=gaps[0], after_m=gaps[1], from_camera_m=eye)


def validate(game):
    definitions = json.loads(FAMILIES.read_bytes())
    m = Match(game, "tdm")
    assert game.hz == 60
    slot = m.a
    report = []

    def step(ticks, pick, **buttons):
        game.control(slot, pitch=-.035, **buttons)
        previous = game.step(ticks)

        def presented(s):
            rig = local_rig(s)
            return (s["frame"] >= previous["frame"] + 8 and rig and rig["gun"] == pick
                    and rig["players"] == rig["ready"] > 0 and "tag_flash" in rig["sockets"])

        m.state = game.wait(presented, timeout=20.)
        assert previous["tick"] == m.state["tick"], "paused simulation advanced"
        return m.state

    for weapon, family, dual in (
        ("an94_mp", "assaultrifle", False),
        ("mp7_mp", "smg", False),
        ("mk48_mp", "lmg", False),
        ("870mcs_mp", "shotgun", False),
        ("dsr50_mp", "dsr50_tracer", False),
        ("fiveseven_mp", "pistol", False),
        ("fiveseven_mp", "pistol", True),
    ):
        pistol = family == "pistol"
        definition = definitions[family]
        pick = gun(weapon, "dw") if dual else gun(weapon)
        equip(m, loadout(None, pick) if pistol else loadout(pick))
        game.place(slot, [8., -.60, 5.5], pitch=-.035)
        step(120, pick)
        step(48, pick)
        interval = definition["draw_interval"]
        for i in range(2 if dual else interval):
            left = dual and i == 1
            name = f"{weapon}{'-dual' if dual else ''}-{i + 1}"
            before = m.state["tracers"]["recent"]
            cursor = before[-1]["seq"] if before else 0
            mag = "left_magazine" if left else "magazine"
            rounds = m.player(slot)[mag]
            previous = local_rig(m.state)
            game.save(name + "-before", m.state)
            idle_image = game.screenshot(name + "-before") if family == "assaultrifle" and i == 0 else None
            state = step(1, pick, fire=not left, ads=left)
            events = [e for e in state["tracers"]["recent"] if e["seq"] > cursor and e["owner"] == slot]
            game.save(name, state)
            fired_image = game.screenshot(name)
            assert m.player(slot)[mag] == rounds - 1 and len(events) == 1, (name, rounds, events)
            shot = events[0]
            measured = anchors(m.player(slot), previous, local_rig(state), shot, left)
            draw = (i + 1) % interval == 0
            assert shot["draw"] == draw, (name, shot)
            plume = flash(state["tracers"]["flashes"], shot, family, 0.)
            later = step(1, pick)
            faded = flash(later["tracers"]["flashes"], shot, family, 1 / game.hz)
            assert faded["start"] == plume["start"] and faded["tip"] == plume["tip"], "flash drifted"
            game.save(name + "-travel", later)
            game.screenshot(name + "-travel")
            if draw:
                segment(state["tracers"]["active"], shot, definition, 0.)
                segment(later["tracers"]["active"], shot, definition, 1 / game.hz)
            else:
                assert not state["tracers"]["active"], (name, "unexpected trail")
            cold = step(1, pick)
            flash(cold["tracers"]["flashes"], shot, family, 2 / game.hz)
            game.save(name + "-cold", cold)
            if i == 0:
                cold_image = game.screenshot(name + "-cold")
                if idle_image:
                    measured["pixels"] = _muzzle(state, idle_image, fired_image, cold_image)
            after = step(148 if family == "dsr50_tracer" else 34, pick)
            assert not after["tracers"]["active"], (name, "stale paused trail")
            report.append(dict(name=name, tick=state["tick"], draw=draw, flash=plume,
                               fading_opacity=faded["opacity"], **measured))
            game.save("tracer-cases", report)

    for name, pick, scoped in (("suppressed", gun("an94_mp", "silencer"), False),
                               ("scoped", gun("dsr50_mp"), True)):
        equip(m, loadout(pick))
        game.place(slot, [8., -.60, 5.5], pitch=-.035)
        step(120, pick)
        before = step(48, pick, ads=scoped)
        assert before["arsenal"]["scope"] == scoped
        rounds = m.player(slot)["magazine"]
        previous = before["tracers"]["recent"][-1]["seq"]
        game.save(name + "-before", before)
        state = step(1, pick, ads=scoped, fire=True)
        game.save(name, state)
        game.screenshot(name)
        assert state["arsenal"]["scope"] == scoped and m.player(slot)["magazine"] == rounds - 1
        assert not state["tracers"]["flashes"], (name, "unexpected muzzle flash")
        events = [e for e in state["tracers"]["recent"] if e["seq"] > previous and e["owner"] == slot]
        if scoped:
            assert not events and not state["tracers"]["active"], "local shot leaked through scope"
        else:
            assert len(events) == 1 and events[0]["socket"], "silencer lost muzzle socket"
        report.append(dict(name=name, tick=state["tick"], flash=None))
        game.save("tracer-cases", report)
    return report
