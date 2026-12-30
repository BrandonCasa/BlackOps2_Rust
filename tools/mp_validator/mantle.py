"""Forward jumps at measured ledges in exported multiplayer collision."""

import math

from dive import _view
from movement_audio import MovementAudio


# Standing center, facing yaw and expected floor change in metres. The two
# blocked approaches on Raid must finish on the original floor.
LEDGES = {
    "mp_nuketown_2020": {
        "high": ([41.43406, -.66915, -34.5], math.pi / 2, 1.1303),
    },
    "mp_raid": {
        "high": ([62.78893, -.09765, -111.44342], 0., 1.4224),
        "low": ([16.06483, 3.76316, -68.19913], math.pi / 2, .9144),
        "ceiling": ([22.34005, 5.18556, -59.95148], -math.pi / 2, 0.),
        "clip": ([17.99523, 5.18556, -38.15722], math.pi / 2, 0.),
    },
    "mp_carrier": {
        "high": ([-128.00286, .66435, 32.13106], -math.pi / 2, 1.3716),
    },
}


def _measure(name, ledge, trace, views):
    position, yaw, expected = ledge
    start, end = trace[0], trace[-1]
    assert math.dist(start["position"], position) < .04, (name, start)
    assert start["grounded"] and not start["mantling"], start
    for p in (start, end):
        assert not p["prone"] and not p["crouched"] and abs(p["height"] - 1.8) < .01, p
        assert abs(p["eye_height"] - 1.62) < .01, p
    assert all(p["grounded"] and not p["mantling"] and math.dist(p["position"], end["position"]) < .02
               for p in trace[-6:]), (name, end)
    assert all(p["health"] == start["health"] > 0 for p in trace), name
    for a, b in zip(trace, trace[1:]):
        assert b["tick"] == a["tick"] + 1, (name, a, b)
        assert math.dist(a["position"], b["position"]) < .25, (name, a, b)

    x, y, z = start["position"]
    floor = y - start["height"] / 2
    heights = [p["position"][1] - p["height"] / 2 - floor for p in trace]
    dx, dz = -math.sin(yaw), -math.cos(yaw)
    forward = [(p["position"][0] - x) * dx + (p["position"][2] - z) * dz for p in trace]
    active = [p["tick"] for p in trace if p["mantling"]]
    peak, rise, travel = max(heights), heights[-1], forward[-1]
    assert abs(rise - expected) < .05, (name, rise, expected)
    if name == "high":
        assert len(active) >= 2 and active[-1] - active[0] + 1 == len(active), (name, active)
        assert travel > .70 and peak < expected + .10, (name, travel, peak)
        for path in (heights, forward):
            assert all(b >= a - .04 for a, b in zip(path, path[1:])), (name, path)
        assert "air" in views and views["air"]["tick"] in active, (name, active)
    else:
        # The unassisted jump peaks near .99 m unless it hits the low ceiling.
        assert not active and not trace[1]["grounded"], (name, active, trace[1])
        assert abs(peak - (.31 if name == "ceiling" else .99)) < .04, (name, peak)
        if name == "low":
            assert abs(travel - 2.31) < .10, (name, travel)
        else:
            assert abs(travel - .16) < .06, (name, travel)
            assert all(math.dist(p["position"][::2], [x, z]) < .30 for p in trace), (name, travel)

    camera_rise = views["end"]["camera"][1] - views["start"]["camera"][1]
    assert abs(camera_rise - rise) < .10, (name, camera_rise, rise)
    return {"rise_m": rise, "peak_m": peak, "forward_m": travel, "mantle_ticks": len(active),
            "camera_rise_m": camera_rise, "views": views}


def _jump(game, slot, name, ledge):
    position, yaw, expected = ledge
    look = dict(yaw=yaw, pitch=-.42)
    game.place(slot, position, **look)
    game.control(slot, **look)
    trace, views = [], {}

    def step(ticks=1):
        state = game.step(ticks)
        player = next(p for p in state["players"] if p["id"] == slot)
        assert isinstance(player.get("mantling"), bool), "Rebuild with BRP mantle telemetry"
        keys = ("position", "height", "eye_height", "grounded", "prone", "crouched", "mantling", "health")
        trace.append(dict(tick=state["tick"], **{key: player[key] for key in keys}))
        return player

    def capture(stage):
        view = _view(game, slot, f"{name}-{stage}")
        assert view["camera"] is not None, "Rebuild with BRP camera telemetry"
        assert view["tick"] == trace[-1]["tick"], (name, stage, view)
        views[stage] = view

    try:
        start = step(65)
        capture("start")
        audio = MovementAudio(game, slot, name)
        game.control(slot, movement=[0., 1.], jump=True, **look)
        moving = True
        for tick in range(1, 101):
            player = step()
            if tick == 1:
                game.control(slot, movement=[0., 1.], **look)
            # Match the 40-tick forward jump. Stop on completion of a climb so
            # we can inspect the landing even on Nuketown's .8 m deep ledge.
            if moving and (tick == 40 or (trace[-2]["mantling"] and not player["mantling"])):
                game.control(slot, **look)
                moving = False
            if name == "high":
                if "air" not in views and player["mantling"] and (
                        player["position"][1] - start["position"][1] >= expected / 2):
                    capture("air")
                    audio.expect("mantle")
            elif tick == (4 if name == "ceiling" else 15):
                capture("air")
                audio.expect("jump")
        capture("end")
        # The low shelf is a short drop. The ceiling is within centimetres of
        # the 12-unit impact threshold. The full jump at the player clip must land.
        audio.expect("land" if name == "clip" else None, optional_land=name == "ceiling")
    finally:
        game.save(f"{name}-trace", trace)
    result = _measure(name, ledge, trace, views)
    result["movement_audio"] = audio.evidence
    return result


def validate(game, zone):
    initial = game.pause()
    assert initial["map"] == zone and len(initial["players"]) == 1
    slot = next(p["id"] for p in initial["players"] if p["local"])
    game.step(90)
    return {name: _jump(game, slot, name, ledge) for name, ledge in LEDGES[zone].items()}
