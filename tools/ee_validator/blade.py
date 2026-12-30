"""Inspect the actual first-person ballistic knife rig while applying normal player input."""
import json
import math
from pathlib import Path

from client import GAMEPLAY_SPEEDS, ValidationFailure
from perks import _lane
from routes import capture


PARTNER = "weapon.m1911_zm"
PREFIX = "weapon.knife_ballistic_"


def _check(condition, reason):
    if not condition:
        raise ValidationFailure(reason)


def _speed(state):
    # BRP serializes the current virtual-time scale as f32 but accepts u32.
    value = state["speed"]
    _check(type(value) in (int, float) and value in GAMEPLAY_SPEEDS, f"Invalid gameplay speed {value}")
    return int(value)


def _rigid_lods(model):
    """Distinguish a socket locator from geometry that actually follows that socket."""
    lods = []
    for lod in model["lods"]:
        by_joint = {}
        for surface in lod["surfaces"]:
            for piece in surface["rigidLists"]:
                joint = model["boneNames"][piece["boneOffset"] // 64]
                by_joint[joint] = by_joint.get(joint, 0) + piece["vertCount"]
        lods.append(dict(vertices=sum(s["vertexCount"] for s in lod["surfaces"]), rigid=by_joint))
    return lods


def _variants(root):
    catalog = json.loads((root / "weapons.json").read_bytes())
    models = json.loads((root / "native_models.json").read_bytes())
    definitions = json.loads((root / "source-weapons.json").read_bytes())
    weapons = {g["id"]: g for g in catalog["weapons"]}
    rows = []
    for variant in ("", "bowie_", "no_melee_"):
        for upgrade in ("", "upgraded_"):
            weapon = f"{PREFIX}{variant}{upgrade}zm"
            gun = weapons[weapon]
            info = definitions[weapon.removeprefix("weapon.")]["info"]
            model = models[info["gunModel"]]
            launcher = _rigid_lods(model)[0]
            vertices = launcher["rigid"].get("tag_clip", 0)
            projectile = _rigid_lods(models[info["projectileModel"]])[0]
            tip = models[info["projectileModel"]]["bounds"][1][0]
            muzzle = model["localTranslations"][model["boneNames"].index("tag_flash")]
            clip = model["localTranslations"][model["boneNames"].index("tag_clip")]
            exposed = math.dist(muzzle, [clip[0] + tip, *clip[1:]]) * .0254
            rows.append(dict(weapon=weapon, integrated=vertices > 0, blade_vertices=vertices,
                             model=info["gunModel"], world_model=info["worldModel"],
                             world_lods=_rigid_lods(models[info["worldModel"]]),
                             projectile_vertices=projectile["vertices"], tip=tip, exposed=exposed,
                             projectile=info["projectileModel"], attachments=list(gun.get("attachments", {})),
                             ads_enabled=gun["mechanics"]["ads_enabled"], samples={}, captures={},
                             comparisons={}))
    return rows


def _sample(state, weapon):
    if "loaded_blades" not in state:
        raise ValidationFailure("Missing ballistic knife evidence in the dev-tools build")
    rigs = [r for r in state["loaded_blades"] if r["weapon"] == weapon]
    if len(rigs) != 1:
        return None
    rig = rigs[0]
    if "draws" not in rig or "integrated" not in rig:
        raise ValidationFailure("Rebuild dev-tools with native blade surface and socket telemetry")
    inventory = next((g for g in state["player"]["inventory"] if g["id"] == weapon), None)
    if not inventory:
        return None
    firing = state["firing"]
    return dict(tick=state["control"]["tick"], input=state["control"].get("active") or {},
                held=firing["weapon"], action=firing["action"],
                ready=firing["ready"], ads=firing["ads"], magazine=inventory["magazine"],
                attachment=firing.get("attachment"), ads_enabled=firing.get("ads_enabled"),
                reserve=firing.get("reserve") if firing["weapon"] == weapon else None,
                shots=firing["shots"], feet=state["player"]["feet"], velocity=state["player"]["velocity"],
                visible_blades=sum(r["visible"] for r in state["loaded_blades"]), rig=rig)


def _verify(frame, row, name, visible):
    rig = frame["rig"]
    _check(rig["integrated"] == row["integrated"], f"{name}: wrong blade model for {row['weapon']}")
    _check(rig["meshes"] and rig["draws"], f"{name}: no bound native geometry")
    _check(rig["visible"] == visible and frame["visible_blades"] == int(visible),
           f"{name}: expected {int(visible)} visible blade, observed {frame['visible_blades']}")
    if visible:
        _check(rig["shown_draws"] > 0, f"{name}: native surfaces hidden")
        _check(math.isclose(rig["scale"], .0254, rel_tol=.02),
               f"{name}: incorrect socket scale {rig['scale']}")
    elif row["integrated"]:
        _check(rig["scale"] == 0, f"{name}: integrated blade vertices still visible")
    else:
        _check(rig["shown_draws"] == 0, f"{name}: separate blade draw remains visible")
    if name in ("idle", "aim", "sprint-return", "reselected", "reloaded"):
        _check(rig["view"][2] < 0 and math.hypot(*rig["view"]) < 1.1,
               f"{name}: blade outside the standing player's reach {rig['view']}")
        _check(rig["shift"] < .1, f"{name}: blade not seated, socket shift {rig['shift']}")
        if "offhand_view" in rig:
            offhand = rig["offhand_view"]
            _check(offhand and offhand[2] < 0 and math.hypot(*offhand) < 1.2,
                   f"{name}: missing or distant offhand knife {offhand}")
            _check(rig["muzzle"], f"{name}: launcher muzzle missing")
            tip = [p + axis * row["tip"] for p, axis in zip(rig["world"], rig["axis"])]
            frame["exposed"] = math.dist(rig["muzzle"], tip)
            _check(math.isclose(frame["exposed"], row["exposed"], abs_tol=.002),
                   f"{name}: blade length past muzzle {frame['exposed']} m, expected {row['exposed']} m")


def _difference(shown, hidden, restored):
    """Count repeatable changes and suppress jitter seen between the two enabled draws."""
    from PIL import ImageChops, ImageFilter

    def peak(a, b):
        r, g, b = ImageChops.difference(a, b).split()
        return ImageChops.lighter(r, ImageChops.lighter(g, b))

    _check(shown.size == hidden.size == restored.size, "Viewport changed during blade comparison")
    changed = ImageChops.darker(peak(shown, hidden), peak(restored, hidden))
    clean = ImageChops.subtract(changed, peak(shown, restored))
    mask = clean.point(lambda v: 255 if v >= 18 else 0).filter(ImageFilter.MedianFilter(3))
    # The paused menu is disabled, but the validator still writes each PNG
    # name in an upper-left overlay. Its changing label is not weapon geometry.
    mask.paste(0, (0, 0, mask.width * 3 // 5, mask.height // 6))
    return dict(pixels=mask.histogram()[255], bounds=mask.getbbox(), size=mask.size)


def _in_hand(client, row, pose):
    # At .395 s on the source reload track the blade is within eight inches
    # of its seat. Before this point the clip intentionally starts offscreen.
    for _ in range(18):
        frame = _sample(pose, row["weapon"])
        _check(frame and frame["action"].startswith("Reloading") and frame["magazine"] == 0,
               "Reload ended before the in-hand comparison")
        if (frame["rig"]["sample"] or 0) >= .395:
            _check(math.hypot(*frame["rig"]["view"]) < 1.1,
                   "Incoming blade remained outside the player's reach during insertion")
            return pose
        step = client.next_id
        client.send(dict(op="input", ticks=1), wait=False)
        client.send(dict(op="step"), label="Advance the active reload by one fixed tick")
        pose = client.wait(lambda s: s["game_state"] == "Paused", seconds=15, realtime=True)
        _check(pose["control"]["tick"] == frame["tick"] + 1
               and client.receipt(step)["phase"] == "executed",
               "Expected exactly one tick of reload animation")
    raise ValidationFailure("Reload clip did not advance into the hand")


def _compare(client, row, short, name, predicate):
    from PIL import Image

    def switch(enabled):
        client.send(dict(op="render_feature", feature="ballistic_blade", enabled=enabled))

    client.send(dict(op="pause"), label=f"Freeze the {short} knife during {name}")
    images = []
    try:
        pose = client.wait(lambda s: s["game_state"] == "Paused", seconds=15, realtime=True)
        _check("muzzle" in pose, "Paused capture requires ORIGINS_VALIDATOR_INSPECT_FRAME")
        if name == "inserting":
            pose = _in_hand(client, row, pose)
        reference = _sample(pose, row["weapon"])
        _check(reference and predicate(reference), f"Missed {name} pose before pause")
        evidence = row["comparisons"][name] = dict(tick=reference["tick"], camera=pose["camera"],
                                                  rig=reference["rig"])
        for suffix, enabled in (("", True), ("-hidden", False), ("-restored", True)):
            switch(enabled)

            def settled(state):
                frame = _sample(state, row["weapon"])
                return (frame and frame["rig"]["comparison_enabled"] == enabled
                        and frame["rig"]["visible"] == enabled)

            client.wait(settled, seconds=10, realtime=True)
            # Let camera-pass visibility and temporal history catch up on a frozen world.
            for _ in range(5 if pose["renderer"]["mode"] == "original" else 32):
                client.state()
            key = name + suffix
            image = row["captures"][key] = capture(client, f"blade-{short}-{key}")
            after = client.state()
            frame = _sample(after, row["weapon"])
            _check(frame and after["game_state"] == "Paused" and frame["tick"] == reference["tick"]
                   and after["camera"] == pose["camera"] and predicate(frame),
                   f"Camera or gameplay changed during {key} comparison")
            _check(all(frame["rig"][field] == reference["rig"][field]
                       for field in ("entity", "animation", "sample", "angle")),
                   f"Changed blade rig or animation during {key} comparison")
            for field in ("world", "local", "view"):
                _check(math.dist(frame["rig"][field], reference["rig"][field]) < .0001,
                       f"Blade {field} moved during {key} comparison")
            _verify(frame, row, key, enabled)
            image["after_tick"] = frame["tick"]
            with Image.open(image["path"]) as source:
                images.append(source.convert("RGB"))
        evidence.update(_difference(*images))
    finally:
        try:
            switch(True)
        finally:
            client.send(dict(op="resume"))
            client.wait(lambda s: s["game_state"] == "Playing", seconds=15, realtime=True)


def _case(client, row, lane):
    weapon = row["weapon"]
    short = weapon.removeprefix(PREFIX).removesuffix("zm").rstrip("_") or "base"
    feet, aim = lane
    client.send(dict(op="teleport", feet=[feet[0], feet[1] + .0254, feet[2]]))
    client.send(dict(op="loadout", active=weapon, secondary=PARTNER), label=f"Equip {weapon}")
    client.input(125, aim=aim, label="Settle along a supported sprint lane")

    def observe(name, predicate, visible=True, screenshot=False):
        def matches(state):
            frame = _sample(state, weapon)
            row["last"] = frame
            return frame is not None and predicate(frame)

        client.wait(matches, seconds=5)
        frame = row["samples"][name] = row.pop("last")
        _verify(frame, row, name, visible)
        compare = name in ("idle", "inserting") or (short in ("base", "bowie")
                  and name in ("sprint", "sprint-return", "melee", "reloaded"))
        if screenshot and compare and "comparison_enabled" in frame["rig"]:
            _compare(client, row, short, name, predicate)
        elif screenshot:
            image = capture(client, f"blade-{short}-{name}")
            image["after_tick"] = client.state()["control"]["tick"]
            row["captures"][name] = image
        return frame

    def idle(frame):
        return (frame["held"] == weapon and frame["magazine"] == 1 and frame["ready"]
                and frame["rig"]["animation"] == "Idle" and frame["rig"]["draws"] > 0)

    def stowed(frame):
        return frame["held"] == PARTNER and frame["ready"]

    def inserting(frame):
        return (frame["held"] == weapon and frame["action"].startswith("Reloading")
                and frame["magazine"] == 0 and frame["rig"]["animation"] == "Reload"
                and .18 <= (frame["rig"]["sample"] or 0) < .517)

    initial = observe("idle", idle, screenshot=True)
    # The supplied ballistic knives do not support ADS. Check the button
    # actually leaves the loaded assembly in its normal ready pose.
    _check(not row["ads_enabled"], "New aimable knife variant needs a separate ADS expectation")
    command = client.next_id
    client.send(dict(op="input", ticks=180, held=["aim"], aim=aim), wait=False)
    try:
        aimed = observe("aim", lambda f: idle(f) and f["input"].get("id") == command
                        and f["input"]["remaining"] < 160)
        _check(aimed["ads_enabled"] is False and aimed["ads"] == 0 and aimed["shots"] == initial["shots"],
               "Unsupported aim unexpectedly zoomed or fired the knife")
    finally:
        client.send(dict(op="cancel", command=command))
    client.input(2)
    command = client.next_id
    client.send(dict(op="input", ticks=23, held=["forward", "sprint"], aim=aim), wait=False)
    sprint = observe("sprint", lambda f: f["magazine"] == 1
                     and (f["rig"]["animation"] or "").startswith("Sprint")
                     and math.hypot(f["velocity"][0], f["velocity"][2]) > 3.,
                     screenshot=short in ("base", "bowie"))
    client.wait(lambda s: not s["control"]["active"], seconds=3)
    _check(client.receipt(command)["after"]["player"]["sprinting"], "Sprint did not engage")
    _check(sprint["shots"] == initial["shots"], "Sprinting discharged the knife")
    client.input(35, aim=aim)
    observe("sprint-return", idle, screenshot=short in ("base", "bowie"))
    client.input(1, ["melee"])
    melee = observe("melee", lambda f: f["action"].startswith("Melee")
                    and f["rig"]["animation"] == "Melee" and f["magazine"] == 1,
                    screenshot=short in ("base", "bowie"))
    if "arms_clip" in melee["rig"]:
        _check((melee["rig"]["arms_clip"] or "").endswith(".viewmodel_b_knife_melee_swipe")
               and not melee["rig"]["spare_knife"], "Melee fell back to a second knife on the arms rig")
    observe("after-melee", idle)
    client.input(1, ["cycle_weapon"])
    stow = observe("stowed", stowed, visible=False)
    _check(stow["magazine"] == 1, "Loaded blade was lost during the swap")
    client.input(1, ["cycle_weapon"])
    observe("reselected", idle)
    client.input(1, ["fire"], aim=aim)
    observe("shot", lambda f: f["shots"] == initial["shots"] + 1 and f["magazine"] == 0
            and not f["action"].startswith("Reloading"), visible=False, screenshot=True)
    moving = observe("incoming", inserting)
    _check(moving["rig"]["shift"] > .1, "Animated insertion never moved the blade")
    client.input(1, ["cycle_weapon"])
    cancelled = observe("interrupted", stowed, visible=False)
    _check(cancelled["magazine"] == 0, "Weapon swap missed the empty reload interval")
    client.input(1, ["cycle_weapon"])
    observe("inserting", inserting, screenshot=True)
    seated = observe("seated", lambda f: f["action"].startswith("Reloading")
                     and f["magazine"] == 0 and (f["rig"]["sample"] or 0) > .6)
    _check(seated["rig"]["shift"] < .1, "Replacement did not reach the socket before transfer")
    final = observe("reloaded", idle, screenshot=True)
    _check(final["shots"] == initial["shots"] + 1 and final["reserve"] == initial["reserve"] - 1,
           "Reload or swap consumed the wrong number of blades")
    if short in ("base", "bowie"):
        # Unlike the slot change, interrupt with the launcher still in hand.
        client.input(1, ["fire"], aim=aim)
        observe("second-incoming", inserting)
        client.input(1, ["melee"])
        interrupted = observe("empty-melee", lambda f: f["held"] == weapon and f["magazine"] == 0
                              and f["action"].startswith("Melee") and f["rig"]["animation"] == "Melee",
                              visible=False, screenshot=True)
        _check(interrupted["reserve"] == final["reserve"], "Cancelled reload consumed a spare blade")
        recovered = observe("after-interruption", idle)
        _check(recovered["shots"] == final["shots"] + 1 and recovered["reserve"] == final["reserve"] - 1,
               "Interrupted reload did not recover exactly one blade")


def validate(client, map_name, assets):
    root = Path(assets) / "levels" / map_name
    report = dict(map=map_name, assisted=["loadouts", "teleport", "god", "frozen enemies and rounds"],
                  scope="First-person blade geometry and input. World meshes checked only from metadata.",
                  cases=_variants(root))
    path = client.report / "blades.json"

    def save():
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")

    speed = _speed(client.state())
    missing = []
    save()
    try:
        if speed != 1:
            client.send(dict(op="speed", value=1))
        client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
        client.send(dict(op="range", targets=[]))
        player = client.wait(lambda s: s["player"]["grounded"], seconds=8)["player"]
        report["lane"] = _lane(client, player, minimum=2.8)
        for row in report["cases"]:
            print(f"Inspecting {row['weapon']}", flush=True)
            try:
                _case(client, row, report["lane"])
                absent = [name for name, data in row["comparisons"].items()
                          if name in ("idle", "sprint-return", "reloaded") and not data["pixels"]]
                if absent:
                    missing.append((row["weapon"], absent))
                    row.update(status="failed", error=f"No repeatable seated blade pixels during {absent}")
                else:
                    row["status"] = "passed"
            except (ValidationFailure, KeyError, TypeError) as error:
                row.update(status="failed", error=str(error))
                raise
            finally:
                save()
    finally:
        if speed != 1:
            status = client.state()
            if status["game_state"] == "Playing" and not status["control"]["aborted"]:
                client.send(dict(op="speed", value=speed))
    _check(not missing, f"No repeatable seated blade pixels on {missing}")
    return dict(cases=len(report["cases"]), captures=sum(len(r["captures"]) for r in report["cases"]),
                comparisons=sum(len(r["comparisons"]) for r in report["cases"]), evidence=str(path))
