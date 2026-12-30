"""Compare rendered first-person equipment with the scene at the same paused tick."""

import math

from arsenal import equip, gun, loadout, variant
from arsenal_visual import local_rig
from first_person import changed_fraction
from modes import Match


PITCH = -.035
STREET = [8., -.60, 5.5]
WALL_Z = 10.218  # Nuketown collision group 9, facing -Z at x=25.81.
RECEIVER = (.56, .59, .74, .78)


def _crop(path, box):
    from PIL import Image

    with Image.open(path) as im:
        bounds = tuple(round(v * size) for v, size in zip(box, im.size * 2))
        return im.crop(bounds).convert("RGB")


def _color(path, blue):
    rgb = _crop(path, RECEIVER).tobytes()
    pixels = zip(rgb[0::3], rgb[1::3], rgb[2::3])
    count = sum(b - r > 20 if blue else r - b > 25 and r - g > 5 for r, g, b in pixels)
    return count / (len(rgb) // 3)


def _finish(images, name):
    plain, painted = images["none"], images[name]
    changed = changed_fraction(plain, painted, RECEIVER)
    assert changed > .06, f"{name} changed only {changed:.2%} of the receiver"
    result = {"receiver_changed": changed}
    if name in ("tiger_blue", "gold"):
        blue = name == "tiger_blue"
        gain = _color(painted, blue) - _color(plain, blue)
        assert gain > .05, f"{name} receiver color coverage gain {gain:.2%}"
        result["color_gain"] = gain
    if name == "diamond":
        trim = changed_fraction(images["gold"], painted, (.57, .67, .62, .84))
        assert trim > .05, f"Diamond trim indistinguishable from Gold ({trim:.2%})"
        result["changed_from_gold"] = trim
    return result


def _mask(foreground, scene, box):
    from PIL import ImageChops

    delta = ImageChops.difference(_crop(foreground, box), _crop(scene, box)).convert("L")
    return delta.point(lambda v: int(v >= 15)).tobytes()


def _wall(street, wall):
    changed = changed_fraction(street[1], wall[1], (.40, .40, .75, .80))
    assert changed > .15, f"Wall background changed only {changed:.2%}"
    result = {"scene_changed": changed}
    for name, box in (("front_sight", (.53, .49, .575, .60)), ("receiver", (.59, .64, .73, .84))):
        reference, near = _mask(*street, box), _mask(*wall, box)
        coverage = sum(reference) / len(reference)
        retained = sum(r & n for r, n in zip(reference, near)) / max(1, sum(reference))
        assert coverage > .10 and retained > .50, (
            f"{name} visible on {coverage:.2%} of open patch, {retained:.2%} retained at wall")
        result[name] = {"open_coverage": coverage, "retained": retained}
    return result


def _pistols(plain, gold):
    # Only count pixels visible against the hidden-rig controls on both
    # captures AND changed by the finish. Sleeves alone cannot pass.
    result = {}
    for side, left, right in (("left", .18, .49), ("right", .51, .82)):
        box = (left, .47, right, .91)
        before, after = _mask(*plain, box), _mask(*gold, box)
        changed = _mask(plain[0], gold[0], box)
        fraction = sum(a & b & c for a, b, c in zip(before, after, changed)) / len(before)
        assert fraction > .008, f"{side} pistol painted silhouette {fraction:.2%}"
        result[side] = fraction
    return result


def _detail(lens, scene, box):
    # Look for the same signed planter/wall edges through the glass. A tinted
    # lens can attenuate them. An opaque or unrelated textured surface cannot.
    visible, hidden = _crop(lens, box), _crop(scene, box)
    assert visible.size == hidden.size
    width, height = visible.size
    gap = max(1, round(height * .04))
    red, green, blue = (band.tobytes() for band in visible.split())
    reference = hidden.getchannel("G").tobytes()
    mark = [r > 110 and r - max(g, b) > 35 for r, g, b in zip(red, green, blue)]
    assert sum(mark) < len(mark) * .35, "Aiming mark covers most of the sample"
    edges = matched = 0
    for i in range(width * (height - gap)):
        j = i + width * gap
        contrast = reference[j] - reference[i]
        if abs(contrast) < 10 or mark[i] or mark[j]:
            continue
        edges += 1
        matched += .25 <= (green[j] - green[i]) / contrast <= 2.5
    fraction = matched / max(1, edges)
    assert edges > len(mark) * .015 and fraction > .55, (
        f"{matched}/{edges} matching scene edges through lens ({fraction:.2%})")
    return {"scene_edges": edges, "matched": fraction}


def _mark(visible, hidden, box=(.482, .47, .518, .53)):
    # Bright emissive cores can reach white. Unchanged red objects in the
    # background never count, even when turning toward the truck's lights.
    rgb = _crop(visible, box).tobytes()
    reference = _crop(hidden, box).tobytes()
    return sum(r > original + 28 and (r - max(g, b) > 35 or r > 230 and r - original > 100)
               for r, g, b, original in zip(rgb[::3], rgb[1::3], rgb[2::3], reference[::3])) / (len(rgb) // 3)


def _lens(visible, hidden):
    housing = changed_fraction(visible, hidden, (.435, .69, .565, .81))
    assert housing > .2, f"Optic housing missing ({housing:.2%})"
    reticle = _mark(visible, hidden)
    assert .002 < reticle < .50, f"Central aiming mark missing or oversized ({reticle:.2%})"
    return {"housing": housing, "reticle": reticle,
            "left": _detail(visible, hidden, (.44, .435, .47, .55)),
            "right": _detail(visible, hidden, (.53, .435, .56, .55))}


def _part(state, tag):
    parts = [p for p in local_rig(state)["parts"] if p["tag"] == tag]
    assert len(parts) == 1, f"Expected one {tag}, found {len(parts)}"
    return parts[0]


def _player(state):
    return next(p for p in state["players"] if p["local"])


def _muzzle(state, before, firing, after):
    """Project the actual muzzle on the 90-degree horizontal, zero-yaw hip camera."""
    from PIL import Image

    player = _player(state)
    assert player["ads"] == 0 and abs(player["yaw"]) < .0001
    shots = [s for s in state["tracers"]["recent"] if s["owner"] == player["id"]]
    assert shots and shots[-1]["socket"], "Missing muzzle socket"
    x, y, z = [a - b for a, b in zip(shots[-1]["start"], player["camera_position"])]
    s, c = math.sin(player["pitch"]), math.cos(player["pitch"])
    with Image.open(firing) as frame:
        width, height = frame.size
    scale = width * .5 / (y * s - z * c)
    cx, cy = round(width / 2 + x * scale), round(height / 2 - (y * c + z * s) * scale)
    radius = round(width * .04)
    box = cx - radius, cy - radius, cx + radius, cy + radius
    frames = []
    for path in (before, firing, after):
        with Image.open(path) as frame:
            assert frame.size == (width, height)
            frames.append(frame.crop(box).convert("RGB").tobytes())
    idle, shot, recovered = frames
    core = 0
    sectors = [0] * 12
    for i in range(0, len(shot), 3):
        r, g, b = shot[i:i + 3]
        if (r < 145 or g < 65 or r < max(idle[i], recovered[i]) + 40
                or g < max(idle[i + 1], recovered[i + 1]) + 10):
            continue
        dx = i // 3 % (2 * radius) - radius
        dy = i // 3 // (2 * radius) - radius
        distance = math.hypot(dx, dy)
        if distance < .018 * width:
            core += r > 195 and g > 125
        elif distance < radius and r - b > 34 and r - g > 20 and g > .42 * r:
            # Separate warm orange jets from the moving tan handguard and red sight.
            sectors[int((math.atan2(dy, dx) + math.pi) * 6 / math.pi) % 12] += 1
    area = (width / 1600) ** 2
    assert core >= 15 * area, f"Missing hot muzzle core ({core} pixels)"
    assert sum(sectors) > 32 * area and max(sectors) > 14 * area and min(sectors) < max(sectors) / 3, (
        f"Missing directional muzzle jets around ({cx}, {cy}): {sectors}")
    return {"socket_px": [cx, cy], "hot_core_px": core, "jet_sectors_px": sectors}


def _shot(idle, fired, recovered):
    before, after, end = map(_player, (idle, fired, recovered))
    assert fired["tick"] == idle["tick"] + 1 and after["signal"] == "Fire"
    assert after["sequence"] > before["sequence"] and end["signal"] == "Idle"
    assert end["magazine"] == after["magazine"] == before["magazine"] - 1
    result = {}
    for tag in ("j_bolt", "j_barrel"):
        rest, shot, reset = [_part(s, tag) for s in (idle, fired, recovered)]
        assert rest["visible"] and shot["visible"] and reset["visible"], tag
        # Whole-weapon recoil cannot change a joint's local translation.
        travel = math.dist(rest["local"], shot["local"])
        error = math.dist(rest["local"], reset["local"])
        assert travel > .001 and error < travel * .25, f"{tag} travel {travel}, return error {error}"
        result[tag] = {"local_travel": travel, "return_error": error}
    return result


def _projectile(loaded_image, fired_image):
    # The first fire frame moves both the grip and the hand. Isolate the
    # launched knife above the crosshair against two stationary strips.
    def changed(left, right):
        return changed_fraction(loaded_image, fired_image, (left, .433, right, .471))

    center = changed(.49625, .50375)
    sides = max(changed(.4875, .4956), changed(.5044, .5125))
    assert center > .10 and center > sides * 3, (
        f"Blade in flight {center:.2%}, surrounding scene {sides:.2%}")
    return {"projectile_changed": center, "surrounding_changed": sides}


def _blade(states, start, loaded_image, fired_image):
    loaded, fired, empty, raised, inserted, ready = states
    before, shot, spent, mid, later, after = map(_player, states)
    assert fired["tick"] == loaded["tick"] + 1 and shot["signal"] == "Fire"
    assert before["magazine"] == after["magazine"] == 1 and after["action"] == "Ready"
    assert all(p["magazine"] == 0 for p in (shot, spent, mid, later))
    assert before["reserve"] == shot["reserve"] == spent["reserve"] == after["reserve"] + 1
    blades = [_part(state, "blade") for state in states]
    assert [b["visible"] for b in blades] == [True, False, False, True, True, True]
    count = blades[0]["meshes"]
    assert count > 0 and all(b["meshes"] == count for b in blades)
    full = local_rig(loaded)["visible"]
    assert all(local_rig(s)["visible"] == full - count for s in (fired, empty))
    assert local_rig(ready)["visible"] == full
    action = _player(start)["action"]
    assert isinstance(action, dict) and action["Reloading"]["empty"], action
    assert math.isclose(action["Reloading"]["remaining"], 1.1, abs_tol=.001), action
    reloads = [h for h in local_rig(start)["hands"] if h["action"] == "reloadAnim"]
    assert len(reloads) == 1 and reloads[0]["weight"] > .99 and abs(reloads[0]["seek"]) < .001, reloads
    assert (raised["tick"] - start["tick"], inserted["tick"] - start["tick"]) == (9, 22)
    for state, blade in zip(states, blades):
        if blade["visible"]:
            distance = math.dist(blade["world"], _player(state)["camera_position"])
            assert distance < 1.1, f"Blade offstage at tick {state['tick']} ({distance:.3f} m)"
    for state in (raised, inserted):
        reload = _player(state)["action"]
        assert isinstance(reload, dict) and reload["Reloading"]["empty"] and not reload["Reloading"]["transferred"]
        offset = math.dist(_part(state, "blade")["world"], _part(state, "tag_clip")["world"])
        assert math.isclose(offset, 4 * .0254, abs_tol=.001), f"Blade mount offset {offset:.4f} m"
    travel = math.dist(blades[3]["world"], blades[4]["world"])
    assert travel > .05, f"Reload did not move the blade ({travel:.3f} m)"
    hilt = changed_fraction(loaded_image, fired_image, (.55, .75, .69, .95))
    assert hilt > .025, f"Blade hilt change {hilt:.2%}"
    return {"blade_meshes": count, "reload_start_seek": reloads[0]["seek"],
            "reload_travel_m": travel, "hilt_changed": hilt, **_projectile(loaded_image, fired_image)}


def _camera(state):
    p = _player(state)
    return [*p["position"], *p["camera_position"], p["yaw"], p["pitch"], p["ads"]]


def _hidden(game, name, shown):
    """The only difference in each pair should be local equipment visibility."""
    def show(visible):
        receipt = game.call("viewmodel", visible=visible)
        return game.wait(lambda s: s["frame"] >= receipt["frame"] + 8 and local_rig(s)
                         and (local_rig(s)["visible"] > 0) == visible, timeout=30)

    try:
        hidden = show(False)
        game.save(name, hidden)
        assert hidden["paused"] and hidden["tick"] == shown["tick"]
        assert _camera(hidden) == _camera(shown), f"Paired camera drift: {_camera(shown)} to {_camera(hidden)}"
        assert local_rig(hidden)["gun"] == local_rig(shown)["gun"]
        return str(game.screenshot(name))
    finally:
        show(True)


class EquipmentCapture:
    """Repeat class changes at a fixed street pose, waiting for visible loaded rigs."""

    def __init__(self, game):
        self.match = Match(game, "tdm")
        assert self.match.state["map"] == "mp_nuketown_2020" and self.match.player(self.match.a)["local"]
        self.images = {}

    def ready(self, state):
        rig = local_rig(state)
        return (rig and rig["gun"] == self.selection and rig["ready"] == rig["players"] > 0
                and not (rig.get("channels") or {}).get("pending"))

    def use(self, selection, position=STREET):
        self.selection = selection
        match, slot, game = self.match, self.match.a, self.match.game
        equip(match, loadout(None, selection) if selection["weapon"] in ("knife_ballistic_mp", "fiveseven_mp")
              else loadout(selection))
        game.place(slot, position, pitch=PITCH)
        game.control(slot, pitch=PITCH)
        match.state = game.step(90)
        game.wait(self.ready, timeout=45)
        match.state = game.step(48)

    def capture(self, name, ticks=60, pair=False, yaw=0., pitch=PITCH, raising=False, **control):
        match, slot, game = self.match, self.match.a, self.match.game
        game.control(slot, pitch=pitch, yaw=yaw, **control)
        step = game.step(ticks)
        state = game.wait(lambda s: s["frame"] >= step["frame"] + 8 and self.ready(s), timeout=30)
        match.state = state
        rig, player = local_rig(state), match.player(slot)
        assert state["paused"] and state["tick"] == step["tick"]
        assert player["health"] and player["weapon"] == variant(self.selection)
        if raising:
            assert .05 < player["ads"] < .95, f"{name} did not sample the ADS transition"
        else:
            assert abs(player["ads"] - int(control.get("ads", False))) < .01
        assert not state["arsenal"]["scope"] and rig["visible"] > 0
        game.save(name, state)
        assert abs(player["yaw"] - yaw) < .0001 and abs(player["pitch"] - pitch) < .0001, (
            f"{name} camera differs from scripted yaw/pitch: {player['yaw']}, {player['pitch']}")
        self.images[name] = str(game.screenshot(name))
        if pair:
            self.images[name + "-hidden"] = _hidden(game, name + "-hidden", state)
        return state


def validate(game):
    """Use a paused 16:9 Nuketown TDM with four bots and a score limit above 20."""
    camera = EquipmentCapture(game)
    slot, images = camera.match.a, camera.images
    capture = camera.capture
    checks, failures = {}, {}
    report = {"images": images, "checks": checks, "failures": failures,
              "assists": ["BRP class selection, respawn duels and placement",
                          "Paused fixed ticks and paired captures with local equipment hidden"]}

    def check(name, fn, *args):
        try:
            checks[name] = fn(*args)
        except AssertionError as error:
            failures[name] = str(error) or f"{fn.__name__} assertion failed"
        game.save("viewmodel", report)
        print(name, failures.get(name, checks.get(name)), flush=True)

    def pair(name):
        return images[name], images[name + "-hidden"]

    # Take all static comparisons before local firing can introduce a tracer.
    camera.use(gun("an94_mp"))
    street = capture("none", pair=True)
    assert local_rig(street)["coated"] == 0
    for finish in ("tiger_blue", "gold", "diamond", "pap", "dragon", "ghost_camo", "toxic"):
        camera.use(gun("an94_mp", camo=finish))
        state = capture(finish)
        assert math.dist(_camera(state), _camera(street)) < .001, f"{finish} camera moved"
        assert local_rig(state)["models"] == local_rig(street)["models"]
        assert local_rig(state)["coated"] > 0, finish
        check(finish, _finish, images, finish)

    for optic in ("reflex", "holo", "dualoptic", "acog"):
        camera.use(gun("an94_mp", optic))
        if optic == "reflex":
            hip = capture("reflex-hip", pair=True)
            transition = capture("reflex-raise", ticks=6, raising=True, ads=True)
        capture(optic, ads=True, pair=True)
        check(optic, _lens, *pair(optic))
        if optic == "reflex":
            turned = capture("reflex-turn", ads=True, yaw=.17, pair=True)

            def projection():
                # The hip sight is right of the crosshair. Its painted red
                # disc used to remain there when the player stopped aiming.
                hip_mark = _mark(*pair("reflex-hip"), (.585, .466, .615, .52))
                turned_mark = _mark(*pair("reflex-turn"))
                assert hip_mark < .05, f"Hip red dot still illuminated ({hip_mark:.2%})"
                assert .002 < turned_mark < .5, f"Off-center or oversized after turn ({turned_mark:.2%})"
                assert _player(turned)["yaw"] - _player(hip)["yaw"] > .15
                return {"hip_mark": hip_mark, "turned_mark": turned_mark, "raising_ads": _player(transition)["ads"]}

            check("reflex-projection", projection)

    camera.use(gun("an94_mp"))
    game.place(slot, [25.81, -.67, 11.45], pitch=PITCH)
    game.control(slot, pitch=PITCH, movement=[0., 1.])
    game.step(40)
    near = capture("wall", pair=True)

    def wall():
        p = _player(near)
        distance = p["camera_position"][2] - WALL_Z
        penetration = WALL_Z - local_rig(near)["sockets"]["tag_flash"][2]
        assert p["grounded"] and abs(p["position"][0] - 25.81) < .1
        assert .24 < distance < .55 and penetration > .2, (
            f"Camera {distance:.3f} m from wall, muzzle {penetration:.3f} m beyond it")
        assert _camera(near)[-3:] == _camera(street)[-3:]
        return {"camera_distance_m": distance, "muzzle_beyond_m": penetration,
                **_wall(pair("none"), pair("wall"))}

    check("wall", wall)
    game.place(slot, STREET, pitch=PITCH)
    idle = capture("rifle-idle")
    fired = capture("rifle-shot", 1, fire=True)
    recovered = capture("rifle-return", 67)
    check("rifle", _shot, idle, fired, recovered)
    check("muzzle", _muzzle, fired, images["rifle-idle"], images["rifle-shot"], images["rifle-return"])

    for finish in ("none", "gold"):
        camera.use(gun("fiveseven_mp", "dw", camo=finish))
        state = capture("pistols-" + finish, pair=True)
        rig = local_rig(state)
        sockets = rig["sockets"]
        assert math.dist(sockets["tag_flash_left"], sockets["tag_flash"]) > .10
        assert (rig["coated"] > 0) == (finish == "gold")
        if finish == "none":
            rest = state
        else:
            assert math.dist(_camera(rest), _camera(state)) < .001
            for tag in ("tag_flash_left", "tag_flash"):
                assert math.dist(sockets[tag], local_rig(rest)["sockets"][tag]) < .001, tag
    check("dual-pistols", _pistols, pair("pistols-none"), pair("pistols-gold"))

    camera.use(gun("knife_ballistic_mp"))
    # Use the sky for the in-flight silhouette. The dark teal windows
    # behind the street's crosshair have very little contrast with steel.
    def blade(name, ticks=60, **control):
        return capture("blade-" + name, ticks, pitch=.42, **control)

    states = [blade("ready"), blade("shot", 1, fire=True), blade("empty", 17)]
    # At reset the spare blade starts behind the camera. Sample the lift
    # nine ticks into the animation and insertion at the original tick 22.
    start = blade("start", 13)
    states.extend((blade("raised", 9), blade("insert", 13)))
    for _ in range(3):
        game.step(30)
    states.append(blade("return", 30))
    check("ballistic", _blade, states, start, images["blade-ready"], images["blade-shot"])
    assert not failures, failures
    return report
