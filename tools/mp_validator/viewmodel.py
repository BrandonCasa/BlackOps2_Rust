"""Compare rendered first-person equipment with the scene at the same paused tick."""

import json
import math
from statistics import median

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
    gains = []
    for i in range(width * (height - gap)):
        j = i + width * gap
        contrast = reference[j] - reference[i]
        if abs(contrast) < 10 or mark[i] or mark[j]:
            continue
        gains.append((green[j] - green[i]) / contrast)
    edges = len(gains)
    matched = sum(.25 <= gain <= 2.5 for gain in gains)
    fraction = matched / max(1, edges)
    assert edges > len(mark) * .015 and fraction > .55, (
        f"{matched}/{edges} matching scene edges through lens ({fraction:.2%})")
    changed = sum(abs(a - b) >= 4 and not skip for a, b, skip in zip(green, reference, mark))
    return {"scene_edges": edges, "matched": fraction, "edge_gain": median(gains),
            "tinted": changed / (len(mark) - sum(mark))}


def _mark(visible, hidden, box=(.482, .47, .518, .53)):
    # Bright emissive cores can reach white. Unchanged red objects in the
    # background never count, even when turning toward the truck's lights.
    rgb = _crop(visible, box).tobytes()
    reference = _crop(hidden, box).tobytes()
    return sum(r > original + 28 and (r - max(g, b) > 35 or r > 230 and r - original > 100)
               for r, g, b, original in zip(rgb[::3], rgb[1::3], rgb[2::3], reference[::3])) / (len(rgb) // 3)


def _holo_mark(visible, hidden):
    # The holographic sight is a ring plus a dot. Measure the full ring
    # against its aperture, then check the gap between the core and rim.
    box = (.465, .44, .535, .56)
    coverage = _mark(visible, hidden, box)
    front, back = [_crop(path, box).getchannel("R") for path in (visible, hidden)]
    w, h = front.size
    bands = [[], [], []]
    for y in range(h):
        for x in range(w):
            r = math.hypot(x + .5 - w / 2, y + .5 - h / 2) / h
            for values, (lo, hi) in zip(bands, ((0., .04), (.08, .13), (.24, .28))):
                if lo <= r < hi:
                    values.append(front.getpixel((x, y)) - back.getpixel((x, y)))
    dot, gap, rim = map(median, bands)
    assert dot > gap + 10 and rim > gap + 40, f"Missing holographic dot or ring: {dot}, {gap}, {rim}"
    return coverage


def _lens(visible, hidden, lenses=1, expected=0, holographic=False):
    assert lenses >= expected, f"Loaded {lenses}/{expected} available lens materials"
    housing = changed_fraction(visible, hidden, (.435, .69, .565, .81))
    assert housing > .2, f"Optic housing missing ({housing:.2%})"
    reticle = (_holo_mark if holographic else _mark)(visible, hidden)
    assert .002 < reticle < .50, f"Central aiming mark missing or oversized ({reticle:.2%})"
    result = {"housing": housing, "reticle": reticle, "lens_materials": lenses}
    for side, box in (("left", (.44, .435, .47, .55)), ("right", (.53, .435, .56, .55))):
        sample = result[side] = _detail(visible, hidden, box)
        if lenses:
            assert .25 <= sample["edge_gain"] < .96 and sample["tinted"] > .20, (
                f"Missing glass response at {side} window: {sample}")
    return result


def _available_lenses(root, optic):
    """An MP-only install can lack the shared gloss and specular images."""
    if not root:
        return 0
    count = 0
    for name in (("acog", "combo") if optic == "dualoptic" else (optic,)):
        for directory in ("multiplayer/arsenal", "", "levels/tranzit", "levels/dierise", "levels/buried"):
            base = root / directory
            path = base / "materials/mc" / f"mtl_t6_attach_optic_{name}_lens.json"
            if not path.is_file():
                continue
            material = json.loads(path.read_bytes())
            extension = ".dds" if directory == "multiplayer/arsenal" else ".ktx2"
            if (material["techniqueSet"] == "mc_sw4_3d_optic_lens_4w47028j"
                    and all((base / "images" / (t["image"] + extension)).is_file()
                            for t in material["textures"] if t.get("name") != "radiantDiffuseMap")):
                count += 1
                break
    return count


def _sniper(before, aimed, after):
    """The DSR's screen overlay replaces the projected meshes only at full ADS."""
    from PIL import ImageStat

    def mean(path, box):
        return ImageStat.Stat(_crop(path, box).convert("L")).mean[0]

    for box in ((.03, .35, .21, .60), (.79, .35, .97, .60)):
        a, b, c = (mean(path, box) for path in (before, aimed, after))
        assert min(a, c) > 20 and b < 3, f"Scope edge failed to appear or clear: {a}, {b}, {c}"
    center = ImageStat.Stat(_crop(aimed, (.38, .34, .62, .66)).convert("L"))
    assert center.mean[0] > 20 and center.stddev[0] > 8, "Scope aperture lost scene detail"
    contrast = []
    for left, right in ((.4, .42), (.58, .6)):
        line = mean(aimed, (left, .498, right, .502))
        above = mean(aimed, (left, .48, right, .49))
        below = mean(aimed, (left, .51, right, .52))
        contrast.append(min(above, below) - line)
    assert min(contrast) > 18, f"Sniper crosshair indistinct against the scene: {contrast}"
    return {"scene_contrast": center.stddev[0], "crosshair_contrast": contrast}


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


def _shot(idle, fired, recoil, recovered):
    before, after, end = map(_player, (idle, fired, recovered))
    assert fired["tick"] == idle["tick"] + 1 and after["signal"] == "Fire"
    assert after["sequence"] > before["sequence"] and end["signal"] == "Idle"
    assert end["magazine"] == after["magazine"] == before["magazine"] - 1
    result = {}
    # viewmodel_an94_intro_fire moves the bolt on key 0 and the barrel
    # on key 1 (two 60 Hz ticks later). Local coordinates are in inches.
    assert recoil["tick"] == fired["tick"] + 2
    for tag, state, displacement in (("j_bolt", fired, -4.31026), ("j_barrel", recoil, -5.36545)):
        rest, shot, reset = [_part(s, tag) for s in (idle, state, recovered)]
        assert rest["visible"] and shot["visible"] and reset["visible"], tag
        # Whole-weapon recoil cannot change a joint's local translation.
        travel = math.dist(rest["local"], shot["local"])
        error = math.dist(rest["local"], reset["local"])
        delta = shot["local"][0] - rest["local"][0]
        assert abs(delta - displacement) < .01 and error < .01, f"{tag} displacement {delta}, return error {error}"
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


def _pistol_idle(state):
    tracks = [a for a in local_rig(state)["hands"] if a["clip"] == "viewmodel_fn57_dw_right_idle"]
    assert len(tracks) == 1 and tracks[0]["weight"] > .99, f"Expected dual pistol idle: {tracks}"
    return tracks[0]["seek"]


def _pistol_wait(game, reference, current, settle=60):
    # Idle is driven by elapsed game time, even across class changes.
    # Finish the loop instead of comparing two different sway poses.
    clip = "viewmodel_fn57_dw_right_idle"
    seconds = 10.  # Installed Five-seven loop when the game resolves the asset root itself.
    if game.asset_root:
        manifest = game.asset_root / "multiplayer/arsenal/manifest.json"
        seconds = json.loads(manifest.read_bytes())["clips"][clip]["seconds"]
    period = round(seconds * game.hz)
    assert period > 0 and abs(seconds * game.hz - period) < .01, seconds
    elapsed = current["tick"] - reference["tick"]
    wait = settle + (-(elapsed + settle) % period)
    return wait, seconds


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

    def __init__(self, game, *, match_type=Match, zone="mp_nuketown_2020"):
        self.match = match_type(game, "tdm")
        assert self.match.state["map"] == zone and self.match.player(self.match.a)["local"]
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

    def capture(self, name, ticks=60, pair=False, yaw=0., pitch=PITCH, raising=False, scoped=False, **control):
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
        assert state["arsenal"]["scope"] == scoped and (rig["visible"] == 0) == scoped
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
        aimed = capture(optic, ads=True, pair=True)
        lenses = local_rig(aimed)["channels"]["lenses"]
        check(optic, _lens, *pair(optic), lenses, _available_lenses(game.asset_root, optic), optic == "holo")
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
    recoil = capture("rifle-recoil", 2)
    recovered = capture("rifle-return", 65)
    check("rifle", _shot, idle, fired, recoil, recovered)
    check("muzzle", _muzzle, fired, images["rifle-idle"], images["rifle-shot"], images["rifle-return"])

    for finish in ("none", "gold"):
        camera.use(gun("fiveseven_mp", "dw", camo=finish))
        ticks = 60
        if finish == "gold":
            ticks, period = _pistol_wait(game, rest, camera.match.state)
        state = capture("pistols-" + finish, ticks, pair=True)
        rig = local_rig(state)
        sockets = rig["sockets"]
        assert math.dist(sockets["tag_flash_left"], sockets["tag_flash"]) > .10
        assert (rig["coated"] > 0) == (finish == "gold")
        if finish == "none":
            rest = state
        else:
            phase_error = abs(math.remainder(_pistol_idle(state) - _pistol_idle(rest), period))
            assert phase_error < .5 / game.hz, f"Different pistol idle phases by {phase_error:.4f}s"
            assert math.dist(_camera(rest), _camera(state)) < .001
            errors = {}
            # View sway rotates both hands as a rigid unit independently
            # of the idle clip. Compare the mounting triangle in that unit.
            old = local_rig(rest)["sockets"]
            for a, b in (("tag_flash_left", "tag_flash"), ("tag_flash", "tag_weapon"),
                         ("tag_flash_left", "tag_weapon")):
                key = a + "-" + b
                errors[key] = abs(math.dist(sockets[a], sockets[b]) - math.dist(old[a], old[b]))
                assert errors[key] < .001, f"{key} shifted {errors[key]:.5f}m at matched idle"
            assert sockets["tag_flash_left"][0] < sockets["tag_flash"][0]
            checks["pistol-alignment"] = {"phase_error_s": phase_error, "socket_errors_m": errors}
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

    camera.use(gun("dsr50_mp"))
    capture("sniper-ready")
    capture("sniper-raising", 8, ads=True, raising=True)
    capture("sniper-scope", ads=True, scoped=True)
    capture("sniper-return")
    check("sniper", _sniper, images["sniper-ready"], images["sniper-scope"], images["sniper-return"])

    # Read the rendered projection after the camera has consumed each paused
    # step. The step receipt itself still contains the previous frame's lens.
    def horizontal(state):
        half = math.radians(_player(state)["vertical_fov"]) * .5
        return 2 * math.degrees(math.atan(math.tan(half) / .75))

    def track(state, action):
        hands = local_rig(state)["hands"]
        assert any(t["action"] == action and t["weight"] > 0 for t in hands), (action, hands)

    camera.use(gun("dsr50_mp", "vzoom"))
    before = horizontal(capture("variable-ready"))
    partial = capture("variable-raising", 22, ads=True, raising=True)
    wide = capture("variable-wide", 2, ads=True, scoped=True)
    zooming = capture("variable-switch", 4, ads=True, scoped=True, alternate=True)
    narrow = capture("variable-narrow", 4, ads=True, scoped=True)
    angles = list(map(horizontal, (partial, wide, zooming, narrow)))
    for actual, expected in zip(angles, (before, 35., 35. - 20. * 4 / 7.5, 15.), strict=True):
        assert abs(actual - expected) < .001, angles
    checks["variable-zoom"] = angles

    camera.use(gun("an94_mp"))
    capture("rifle-aim", 15, ads=True)
    track(capture("rifle-opening", 1, ads=True, fire=True), "adsFireIntroAnim")
    track(capture("rifle-sustained", 5, ads=True, fire=True), "adsFireAnim")
    camera.use(gun("knife_ballistic_mp"))
    run = dict(movement=[0., 1.], sprint=True)
    track(capture("blade-enter", 6, **run), "sprintInAnim")
    track(capture("blade-stride", 13, **run), "sprintLoopAnim")
    track(capture("blade-wrap", 31, **run), "sprintLoopAnim")
    track(capture("blade-leave", 5), "sprintOutAnim")
    game.save("viewmodel", report)
    assert not failures, failures
    return report
