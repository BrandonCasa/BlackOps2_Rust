"""Trace two first-person dives over the same Nuketown street, in opposite directions."""

import math

from movement_audio import MovementAudio


def _actor(state, slot):
    return next(a for a in state["arsenal"]["actors"] if a["id"] == slot)


def _sample(state, slot):
    player = next(p for p in state["players"] if p["id"] == slot)
    keys = ("position", "velocity", "grounded", "sprinting", "sprint_remaining", "height", "eye_height",
            "prone", "health", "diving", "sliding", "recovery")
    sample = {key: player[key] for key in keys if key in player}
    sample["tick"] = state["tick"]
    # Collider height changes during a dive. The center alone hides part of the rise.
    sample["feet_y"] = player["position"][1] - player["height"] * .5
    return sample


def _view(game, slot, label):
    # A step receipt is generated in FixedMain. Wait for the camera and first-person
    # transforms to update on the render schedule without advancing another game tick.
    at = game.state()

    def ready(state):
        return state["frame"] >= at["frame"] + 8 and any(
            actor["id"] == slot and actor["local"] and actor["visible"]
            and actor["ready"] == actor["players"] > 0 and "tag_flash" in actor["sockets"]
            for actor in state["arsenal"]["actors"])

    state = game.wait(ready, timeout=60)
    assert state["paused"] and state["tick"] == at["tick"], label
    player = next(p for p in state["players"] if p["id"] == slot)
    actor = _actor(state, slot)
    x, y, z = player["position"]
    eye = [x, y - player["height"] / 2 + player["eye_height"], z]
    camera = player.get("camera_position")
    muzzle = actor["sockets"]["tag_flash"]
    image = str(game.screenshot(label))
    game.save(label, state)
    if "camera_position" in player:
        # The real camera interpolates from the preceding tick and includes bob.
        assert camera is not None and math.dist(camera, eye) < .45, (label, camera, eye)
    assert math.dist(muzzle, camera or eye) < 2., (label, muzzle, eye)
    return {"tick": state["tick"], "image": image, "camera": camera, "eye": eye, "muzzle": muzzle,
            "weapon": actor.get("weapon"), "hands": actor.get("hands")}


def _loaded(game, slot, action):
    # Holding the tick gives asynchronous assets time to load. The actual
    # crossfade needs more simulation ticks before it can be judged.
    def present(state):
        return any(clip["action"] == action for clip in _actor(state, slot)["hands"])
    try:
        state = game.wait(present, timeout=10)
    except TimeoutError as err:
        raise AssertionError(f"No {action} on the local hands: {_actor(game.last, slot)}") from err
    clip = next(c for c in _actor(state, slot)["hands"] if c["action"] == action)
    return dict(clip, tick=state["tick"])


def _check_clips(views, name, onset):
    for stage, action in (("enter", "dtp_in"), ("air", "dtp_loop"), ("slide", "dtp_out")):
        view = views[f"{name}-{stage}"]
        first = onset[action]
        assert view["weapon"] == "mp7_mp", view
        assert first["tick"] < view["tick"] and first["clip"], first
        assert any(c["action"] == action and c["clip"] == first["clip"] and c["weight"] > .8
                   and c["seek"] > first["seek"] + .02 for c in view["hands"]), (name, stage, first, view["hands"])
    resting = views[f"{name}-stand"]["hands"]
    assert any(c["action"] == "idleAnim" and c["weight"] > .8 for c in resting), resting
    assert not any(c["action"].startswith("dtp_") for c in resting), resting


def _weapon_pixels(game, slot, label, view):
    from first_person import changed_fraction

    def toggle(visible):
        receipt = game.call("viewmodel", visible=visible)
        state = game.wait(lambda s: s["frame"] >= receipt["frame"] + 8
                          and bool(_actor(s, slot)["visible"]) == visible)
        player = next(p for p in state["players"] if p["id"] == slot)
        assert state["paused"] and state["tick"] == view["tick"], label
        assert player["camera_position"] == view["camera"], label
        return state

    try:
        state = toggle(False)
        game.save(label, state)
        empty = str(game.screenshot(label))
    finally:
        toggle(True)
    # This region excludes the crosshair, HUD, radar and ammunition counters.
    pixels = changed_fraction(view["image"], empty, (.56, .59, .74, .78))
    assert pixels > .06, f"{label}: hiding the recovered weapon changed only {pixels:.3%} of the region"
    return {"without_viewmodel": empty, "weapon_pixels": pixels}


def _measure(start, sprint, airborne, ground, standing, direction):
    def forward(a, b):
        return direction * (b["position"][2] - a["position"][2])

    launch, landing, prone = airborne[0], ground[0], ground[-1]
    assert start["grounded"] and not start["prone"], start
    assert sprint["sprinting"] and sprint["grounded"] and forward(start, sprint) > 1., sprint
    assert sprint["sprint_remaining"] < start["sprint_remaining"], sprint
    assert not launch["sprinting"] and launch["velocity"][1] > 0., launch
    assert len(airborne) >= 12 and all(not p["grounded"] for p in airborne), len(airborne)
    path = [sprint, *airborne, *ground]
    for before, after in zip(path, path[1:]):
        assert after["tick"] == before["tick"] + 1, (before, after)
        assert -.05 < forward(before, after) < .4, (before, after)
        assert abs(after["feet_y"] - before["feet_y"]) < .4, (before, after)
    # A collision can project vertical velocity to zero one tick before the ground probe.
    assert any(p["velocity"][1] < -1. for p in airborne), "No descent after launch"
    assert all(p["grounded"] for p in ground), ground
    assert all(p["health"] == start["health"] > 0 for p in [*path, standing])
    rise = max(p["feet_y"] for p in airborne) - sprint["feet_y"]
    distance = forward(sprint, landing)
    slide = forward(landing, prone)
    assert rise > .45 and distance > 1. and slide > .1, (rise, distance, slide)
    assert prone["prone"] and prone["eye_height"] < start["eye_height"] - .5, prone
    assert math.hypot(*prone["velocity"][::2]) < .1, prone
    assert standing["grounded"] and not standing["prone"], standing
    assert abs(standing["eye_height"] - start["eye_height"]) < .01, standing
    if "diving" in start:
        assert not sprint["diving"] and all(p["diving"] and not p["sliding"] for p in airborne)
        assert landing["sliding"] and not prone["sliding"] and not prone["diving"], (landing, prone)
        assert any(p["recovery"] > 0. for p in ground) and prone["recovery"] == 0., prone
    return {"launch_tick": launch["tick"], "landing_tick": landing["tick"], "rise_m": rise,
            "flight_m": distance, "slide_m": slide, "airborne_ticks": len(airborne),
            "dive_flags": "diving" in start}


def _slide(ground):
    # The measured street is not level. Compare each direction to its own
    # touchdown speed instead of assuming identical impact loss on both runs.
    speeds = [math.hypot(*p["velocity"][::2]) for p in ground]
    assert len(ground) > 24
    for tick, p in enumerate(ground):
        assert p["sliding"] == p["diving"] == (tick < 18), (tick, p)
        expected = (24 - tick) / 60 if 18 <= tick < 24 else 0.
        assert abs(p["recovery"] - expected) < .001, (tick, p)
    assert speeds[0] > 1. and 0. < speeds[17] < speeds[0] * .7, speeds
    assert all(b <= a + .02 for a, b in zip(speeds, speeds[1:18])), speeds
    assert max(speeds[18:]) < .1, speeds
    return {"slide_ticks": 18, "recovery_ticks": 6,
            "touchdown_mps": speeds[0], "last_slide_mps": speeds[17]}


def _entry_cases(game, slot):
    # At 60 Hz, the quarter-second gate excludes exactly 15 ticks. Each
    # negative case must still produce a real transition to normal prone.
    cases = {}
    run = dict(movement=[0., 1.], sprint=True)
    for name, ticks, change in (("startup", 15, {}), ("aim", 16, {"ads": True}),
                                ("release", 16, {"sprint": False}),
                                ("reverse", 16, {"movement": [0., -1.]}), ("ready", 16, {})):
        game.place(slot, [8., -.60, 5.5])
        game.control(slot)
        start = _sample(game.step(100), slot)
        assert start["grounded"] and not start["prone"] and not start["diving"], start
        game.control(slot, **run)
        sprint = _sample(game.step(ticks), slot)
        assert sprint["tick"] == start["tick"] + ticks and sprint["sprinting"], (name, sprint)
        assert sprint["grounded"] and start["position"][2] - sprint["position"][2] > .5, sprint
        game.control(slot, prone=True, **(run | change))
        pressed = _sample(game.step(), slot)
        game.control(slot)
        settled = _sample(game.step(100), slot)
        cases[name] = dict(start=start, sprint=sprint, pressed=pressed, settled=settled)
        game.save("entry", cases)
        assert pressed["tick"] == sprint["tick"] + 1 and not pressed["sprinting"], (name, pressed)
        launch = name == "ready"
        assert pressed["diving"] == launch and pressed["grounded"] != launch, (name, pressed)
        assert (pressed["velocity"][1] > 1.) == launch, (name, pressed)
        assert settled["prone"] and settled["grounded"] and not settled["diving"], (name, settled)
        # Placement resets velocity, not stance. Stand back up through input.
        game.control(slot, jump=True)
        game.step()
        game.control(slot)
        standing = _sample(game.step(48), slot)
        assert standing["grounded"] and not standing["prone"], (name, standing)
    return cases


def validate(game):
    initial = game.pause()
    assert initial["map"] == "mp_nuketown_2020" and len(initial["players"]) == 1
    slot = next(p["id"] for p in initial["players"] if p["local"])
    # One initial placement. The return trip starts where the first slide stopped.
    game.place(slot, [8., -.60, 5.5])
    trace, views, runs = [], {}, []

    def step(ticks=1):
        row = _sample(game.step(ticks), slot)
        trace.append(row)
        return row

    def capture(stage):
        label = f"{name}-{stage}"
        views[label] = _view(game, slot, label)

    try:
        for name, yaw, direction in (("out", 0., -1), ("return", math.pi, 1)):
            game.control(slot, yaw=yaw)
            start = step(100)
            audio = MovementAudio(game, slot, name)
            run = {"movement": [0., 1.], "sprint": True, "yaw": yaw}
            game.control(slot, **run)
            sprint = step(24)
            capture("sprint")
            audio.expect("step")
            check_hands = views[f"{name}-sprint"]["hands"] is not None
            onset = {}
            game.control(slot, prone=True, **run)
            launch = step()
            assert not launch["grounded"] and launch["velocity"][1] > 0., (sprint, launch)
            game.control(slot, yaw=yaw)
            if check_hands:
                onset["dtp_in"] = _loaded(game, slot, "dtp_in")
            airborne = [launch]
            for _ in range(90):
                row = step()
                if row["grounded"]:
                    break
                airborne.append(row)
                # The default MP7 enters for .15 seconds. Inspect the blended
                # entry, then its sustained loop well before ground contact.
                if check_hands and len(airborne) == 7:
                    capture("enter")
                if check_hands and len(airborne) == 12:
                    onset["dtp_loop"] = _loaded(game, slot, "dtp_loop")
                if len(airborne) == (24 if check_hands else 12):
                    capture("air")
                    audio.expect("dive_launch")
            else:
                raise AssertionError(f"{name} dive never landed: {row}")
            if check_hands:
                onset["dtp_out"] = _loaded(game, slot, "dtp_out")
            capture("land")
            audio.expect("dive_land")
            ground = [row] + [step() for _ in range(8)]
            if check_hands:
                capture("slide")
            ground.extend(step() for _ in range(28))
            capture("prone")
            game.control(slot, yaw=yaw, jump=True)
            step()
            game.control(slot, yaw=yaw)
            standing = step(48)
            capture("stand")
            result = _measure(start, sprint, airborne, ground, standing, direction)
            if result["dive_flags"]:
                result.update(_slide(ground))
            audio.expect()
            result["movement_audio"] = audio.evidence
            result["hand_clips"] = check_hands
            if check_hands:
                _check_clips(views, name, onset)
                views[f"{name}-onset"] = onset
                result.update(_weapon_pixels(game, slot, f"{name}-unarmed-view", views[f"{name}-stand"]))
            low, high = views[f"{name}-prone"]["camera"], views[f"{name}-stand"]["camera"]
            if low is not None and high is not None:
                result["camera_rise_m"] = high[1] - low[1]
                assert result["camera_rise_m"] > .5, result
            runs.append(result)
            print(name, result, flush=True)
    finally:
        game.save("trace", trace)
    entry = _entry_cases(game, slot) if all(run["dive_flags"] for run in runs) else None
    return {"dives": runs, "views": views, "entry": entry}
