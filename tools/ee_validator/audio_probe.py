"""Observe submitted mixer controls for one live, unmodified solo pickup loop."""

import json
import math
from pathlib import Path
import time

from client import ValidationFailure


DEFAULTS = {
    "origins": "mus_underscore_default",
    "tranzit": "mus_transit_underscore",
    "dierise": "mus_highrise_underscore",
    "buried": "mus_underscore_underground",
}
PICKUP = "zmb_spawn_powerup_loop"
ROUND = "mus_zombie_round_start"


def _check(valid, reason):
    if not valid:
        raise ValidationFailure(reason)


def _catalog(assets, level):
    root = Path(assets) if level == "origins" else Path(assets) / "levels" / level
    try:
        data = json.loads((root / "audio.json").read_bytes())
        objects = {s["id"]: s for s in data["sounds"]}
        aliases = data["audio"]["aliases"]
        layer = aliases[PICKUP]["native"][0]
        record = objects[layer["sound"]]
        _check(layer["spatial"] and record["looping"], f"{PICKUP} is not an installed spatial loop")
        powerups = json.loads((root / "game.json").read_bytes())["content"]["powerups"]
        durations = {p["id"]: p["duration"] for p in powerups}
        effect = "fire_sale" if "powerup.fire_sale" in durations else "double_points"
        duration = durations["powerup." + effect]
        _check(3 < duration <= 60, "Pickup duration falls outside this single-effect probe")
        cue = "mus_fire_sale" if effect == "fire_sale" else "zmb_double_point_loop"
        for name in (PICKUP, DEFAULTS[level], cue):
            layers = aliases[name]["native"]
            _check(any(n.get("sound") in objects and (root / objects[n["sound"]]["path"]).is_file()
                       for n in layers), f"No installed voice for {name}")
        # Some maps use a round stinger that temporarily mutes only the
        # underscore's duck group. Read its envelope from the local bindings.
        group = aliases[DEFAULTS[level]]["native"][0].get("duck_group")
        openings = aliases.get(ROUND, {}).get("native", [])
        ducks = data["audio"].get("ducks", {})
        profiles = [ducks.get(str(n.get("duck"))) for n in openings]
        silence = (group is not None and profiles and
                   all(p and p["attenuation"][group] == 0 for p in profiles))
        opening = None
        if silence:
            opening = dict(group=group, fades=profiles[0]["fades"],
                           max_seconds=max(n["seconds"] for n in openings))
        return dict(effect=effect, cue=cue, duration=duration, dry=[record["distance_min"], record["distance"]],
                    wet=layer["wet_distance"], obstruction=layer["obstruction"],
                    dry_curves=layer["curves"], wet_curves=layer["reverb_curves"], round_mute=opening)
    except (KeyError, IndexError, OSError, ValueError) as exc:
        raise ValidationFailure(f"Cannot read installed {level} audio controls: {exc}") from exc


def _falloff(distance, bounds, curves):
    low, high = bounds
    if distance < low:
        points, position = curves[1], distance / low
    else:
        points, position = curves[0], min(1., (distance - low) / (high - low))
    if position <= points[0][0]:
        return points[0][1]
    for (x, y), (x2, y2) in zip(points, points[1:]):
        if x < position <= x2:
            return y + (y2 - y) * (position - x) / (x2 - x)
    return points[-1][1]


def _attenuation(rows, catalog):
    _check(len({r["id"] for r in rows}) == 1, "Moving the source restarted the pickup voice")
    _check(len({r["owner"] for r in rows}) == 1, "Moving the source replaced its pickup")
    _check(rows[0]["mix"]["peak"] > 0, "The pickup voice never reached the mixer")
    for channel in ("dry", "wet"):
        reference = rows[0]["mix"][channel]
        _check(reference > 0, f"No near {channel} signal")
        curve = [_falloff(row["distance"], catalog[channel], catalog[channel + "_curves"])
                 for row in rows]
        _check(curve[0] > 0, f"No nonzero {channel} reference in the installed curves")
        # The listener stays put but a wall can intervene when the source moves.
        # Bound the existing post-curve obstruction term for this alias.
        obstruction = catalog["obstruction"]
        floor = (1. - max(0., .5 * obstruction - .25) if channel == "dry"
                 else min(1., .75 + .5 * obstruction))
        for row, value in zip(rows, curve):
            actual = row["mix"][channel] / reference
            expected = value / curve[0]
            row[channel + "_ratio"] = dict(observed=actual, expected=expected)
            if expected == 0.:
                _check(abs(actual) < 1e-5, f"{channel} leaks past maximum at {row['distance']:.2f} m")
            else:
                _check(expected * floor * .97 <= actual <= expected / floor * 1.03,
                       f"{channel} at {row['distance']:.2f} m was {actual:.5f} of near, expected {expected:.5f}")
    _check(any(r["mix"]["dry"] == 0 and r["mix"]["wet"] > 0 for r in rows),
           "No reverb-only region between the two ranges")
    _check(any(r["mix"]["dry"] == r["mix"]["wet"] == 0 for r in rows),
           "No silent sample outside both ranges")


def _audio(state):
    _check("audio_probe" in state, "Missing opted-in audio probe on the isolated session")
    return state["audio_probe"]


def _voice(state, name, *, paused=False, owner=None):
    matches = [v for v in _audio(state)["voices"] if v["alias"] == name
               and (owner is None or v["owner"] == owner) and v["accepted"] and v["mix"]
               and not v["mix"]["done"] and v["mix"]["paused"] == paused]
    _check(len(matches) <= 1, f"Overlapping {name} voices")
    return matches[0] if matches else None


def _audible(state, name, owner=None):
    voice = _voice(state, name, owner=owner)
    return bool(voice and voice["looping"] and voice["mix"]["dry"] > 0 and voice["mix"]["peak"] > 0)


def _pause(client, base, owner, report):
    before = client.state()
    names = (base, PICKUP)
    voices = [_voice(before, n) for n in names]
    _check(all(voices), "Score or pickup voice disappeared before pause")
    expected = [v["id"] for v in voices]
    client.send(dict(op="pause"))
    try:
        paused = client.wait(lambda s: s["game_state"] == "Paused" and
                             all(_voice(s, n, paused=True) for n in names), seconds=6, realtime=True)
        time.sleep(.15)
        after = client.state()
        _check(after["control"]["tick"] == paused["control"]["tick"], "Pause advanced the simulation")
        held = [_voice(after, n, paused=True) for n in names]
        _check(all(held) and [v["id"] for v in held] == expected, "Pause replaced a score or pickup voice")
        report["pause"] = dict(tick=after["control"]["tick"], voices=held)
    finally:
        client.send(dict(op="resume"))
    live = client.wait(lambda s: s["game_state"] == "Playing" and _audible(s, base)
                       and _audible(s, PICKUP, owner), seconds=6, realtime=True)
    resumed = [_voice(live, n) for n in names]
    _check([v["id"] for v in resumed] == expected, "Resume restarted a score or pickup voice")
    report["pause"]["resumed"] = resumed


def _move(client, distance):
    return client.send(dict(op="audio_probe", distance_m=distance),
                       label=f"Position the same pickup {distance:g} m from the listener")["after"]


def _initial_score(client, report):
    base = report["default"]
    profile = report["catalog"].get("round_mute")
    first = client.wait(lambda s: _voice(s, base), seconds=16, realtime=True)
    report["opening"] = _audio(first)
    if profile and _voice(first, ROUND):
        def muted(state):
            voice = _voice(state, base)
            return (voice and not voice["fade"] and voice["mix"]["dry"] == 0
                    and _voice(state, ROUND) and _voice(state, ROUND)["mix"]["peak"] > 0)

        quiet = client.wait(muted, seconds=8, realtime=True)
        report["ducked"] = _audio(quiet)
        live = client.wait(lambda s: not _voice(s, ROUND) and _audible(s, base),
                           seconds=profile["max_seconds"] + 8, realtime=True)
        _check(_voice(live, base)["id"] == _voice(quiet, base)["id"],
               "The ducked background was restarted after the opening round cue")
    else:
        live = client.wait(lambda s: _audible(s, base), seconds=16, realtime=True)
    report["initial"] = _audio(live)
    _check(not report["initial"]["exclusive"], "An exclusive cue is already active")
    return _voice(live, base)


def _measure(client, report):
    catalog = report["catalog"]
    base = report["default"]
    initial = _initial_score(client, report)
    dry, wet = catalog["dry"][1], catalog["wet"][1]
    _check(3 < dry < wet < 39, "Installed pickup ranges cannot be exercised by this fixture")
    owner = None
    for distance in (3., dry / 2, (dry + wet) / 2, wet + 1., 3.):
        receipt = _move(client, distance)
        if owner is None:
            owner = receipt["pickup"]
        _check(receipt["pickup"] == owner and receipt["id"] == catalog["effect"], "Unexpected pickup")

        def arrived(state):
            voice = _voice(state, PICKUP, owner=owner)
            return (voice and voice["looping"] and math.dist(voice["position"], receipt["position"]) < .15
                    and (distance != 3. or _audible(state, PICKUP, owner)))

        state = client.wait(arrived, seconds=8, realtime=True)
        audio = _audio(state)
        voice = _voice(state, PICKUP, owner=owner)
        _check(audio["listener"] is not None, "No active spatial listener")
        actual = math.dist(audio["listener"], voice["position"])
        _check(abs(actual - distance) < .3, "Listener and pickup are outside the staged distance")
        report["distances"].append(dict(voice, distance=actual, listener=audio["listener"], requested=distance))
        if len(report["distances"]) == 1:
            _pause(client, base, owner, report)
    _attenuation(report["distances"], catalog)
    before = client.state()["control"]["tick"]
    _check(_move(client, 0.)["pickup"] == owner, "Collection replaced the pickup")
    effect, cue = catalog["effect"], catalog["cue"]
    taken = client.wait(lambda s: _audio(s)[effect] > 0 and _audible(s, cue)
                        and not _voice(s, PICKUP, owner=owner), seconds=10, realtime=True)
    report["collected"] = _audio(taken)
    active = _voice(taken, cue)
    start = taken["control"]["tick"]
    duration = catalog["duration"]
    admitted = _audio(taken)[effect]
    report["timing"] = dict(placed_tick=before, admitted_tick=start, remaining=admitted, expected=duration)
    _check(duration - (start - before + 2) / 60 <= admitted <= duration + .01,
           f"{effect} timer disagrees with the installed {duration:g} second duration")
    if effect == "fire_sale":
        client.wait(lambda s: not _voice(s, base) and _audible(s, cue), seconds=6, realtime=True)
    else:
        _check((_voice(taken, base) or {}).get("id") == initial["id"],
               "Double Points interrupted the background score")
    # Leave enough time to observe expiry through the ordinary simulation.
    remaining = _audio(client.state())[effect]
    for _ in range(math.ceil(duration / 29)):
        if remaining <= 3:
            break
        client.input(min(1750, int((remaining - 2.5) * 60)))
        held = client.state()
        _check((_voice(held, cue) or {}).get("id") == active["id"], "Effect loop stopped before expiry")
        _check(_audio(held)[effect] < remaining, "Pickup timer stopped advancing")
        remaining = _audio(held)[effect]
    _check(remaining <= 3, "Pickup took longer than the installed lifetime")
    late = client.wait(lambda s: 0 < _audio(s)[effect] <= 1., seconds=8, realtime=True)
    final = _voice(late, cue)
    report["last_second"] = dict(voice=final, remaining=_audio(late)[effect])
    _check(final and final["id"] == active["id"] and _audible(late, cue),
           "Effect loop ended or restarted before the pickup expired")
    _check(not final["fade"] or not final["fade"]["out"], "Effect voice faded before its stop event")
    expired = client.wait(lambda s: _audio(s)[effect] == 0 and not _voice(s, cue), seconds=8, realtime=True)
    elapsed = (expired["control"]["tick"] - start) / 60
    report["timing"].update(expired_tick=expired["control"]["tick"], seconds_after_admission=elapsed)
    _check(admitted - .05 <= elapsed <= admitted + .75, "Pickup expiry disagrees with its timer")
    restored = client.wait(lambda s: _audio(s)[effect] == 0 and not _voice(s, cue)
                           and _audible(s, base), seconds=15, realtime=True)
    report["restored"] = _audio(restored)
    report["timing"]["score_restored_tick"] = restored["control"]["tick"]
    same = _voice(restored, base)["id"] == initial["id"]
    _check(same == (effect == "double_points"), "Wrong score ownership after the effect ended")
    _check(not _voice(restored, PICKUP), "Collected pickup loop leaked into the next state")


def validate_audio(client, map_name, assets):
    """Exercise a real pickup in a scripted solo range without modifying any audio settings."""
    _check(map_name in DEFAULTS and client.state()["map"] == map_name, "Invalid solo audio map")
    report = dict(session=client.session, map=map_name, default=DEFAULTS[map_name],
                  assists=["isolated range", "god mode", "positioned pickup source"],
                  evidence="Submitted mixer controls and per-voice peaks from the installed local library",
                  unverified=["system output", "waveforms", "complete event and room coverage"],
                  distances=[], closed=False, passed=False)
    path = client.report / "audio-probe.json"
    client.send(dict(op="range", targets=[]))
    try:
        client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
        report["catalog"] = _catalog(assets, map_name)
        _measure(client, report)
        report["passed"] = True
    except Exception as exc:
        report["error"] = str(exc)
        try:
            last = client.state()
            report["last"] = dict(state=last.get("game_state"), tick=last.get("control", {}).get("tick"),
                                  probe=last.get("audio_probe"))
        except (OSError, ValidationFailure):
            pass
        raise
    finally:
        try:
            result = client.send(dict(op="range", targets=[], close=True), label="Close audio probe")
            report["closed"] = result["after"].get("closed") is True
        finally:
            report["passed"] &= report["closed"]
            path.write_text(json.dumps(report, indent=2, allow_nan=False), encoding="utf-8")
    _check(report["closed"], "Audio probe range failed to close")
    return dict(report=path.name, default=report["default"], pickup=report["catalog"]["effect"],
                distances=len(report["distances"]), closed=True)
