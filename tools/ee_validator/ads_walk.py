"""Compare hip and ADS travel at fixed input ticks on a supported, level lane."""
import json
import math

from client import ValidationFailure
from perks import _lane, level_ground
from weapons import _cases, _roster


class Interrupted(ValidationFailure):
    """Another actor or a height change invalidated a movement window."""


def _reference(tuning, gun, info):
    scales = [float(info[key]) for key in ("moveSpeedScale", "adsMoveSpeedScale")]
    if not all(math.isfinite(v) and v > 0 for v in scales):
        raise ValidationFailure(f"Invalid movement scales for {gun['id']}: {scales}")
    return dict(walk=tuning["walk_speed"], strafe=tuning["physics"]["strafe_scale"],
                sprint=tuning["sprint_speed"], source=scales, catalog=gun["mechanics"]["movement"],
                ads_seconds=gun["mechanics"]["ads_seconds"],
                target_ads_fov=gun["mechanics"]["ads_fov"], ads_base=.4)


def _loadouts(map_name, root, starter, all_weapons):
    def read(name):
        return json.loads((root / (name + ".json")).read_bytes())

    tuning = read("game")["tuning"]
    sources = read("source-weapons")
    guns = {gun["id"]: gun for gun in read("weapons")["weapons"]}
    cases = [dict(primary=starter, weapon=starter)]
    if all_weapons:
        cases.extend(_cases(_roster(map_name), guns))
    result = {}
    for case in cases:
        name = case["weapon"]
        if name in result:
            continue
        gun = guns[name]
        info = sources[name.removeprefix("weapon.")]["info"]
        if gun.get("dual_weapon"):
            continue
        if (info.get("aimDownSight") == "1") != gun["mechanics"]["ads_enabled"]:
            raise ValidationFailure(f"ADS availability differs from source for {name}")
        if not gun["mechanics"]["ads_enabled"]:
            continue
        if not gun.get("presentation") or not guns[case["primary"]].get("presentation"):
            raise ValidationFailure(f"Missing equipped model for {name}")
        result[name] = dict(case, reference=_reference(tuning, gun, info), trials=[], interruptions=[])
    if starter not in result:
        raise ValidationFailure(f"Expected an aimable starter pistol on {map_name}")
    return result


def _plan(lane, axis, aiming, yaw, ads_seconds=(0., 0.)):
    feet, target = lane
    dx, dz = target[0] - feet[0], target[2] - feet[2]
    if axis == "right":
        # Turn once, perpendicular to the lane. Tracking an aim point while
        # strafing would turn the measured path into an arc.
        target = [feet[0] + dz, target[1], feet[2] - dx]
    buttons = ["aim"] if aiming else []
    moving = [axis, *buttons]
    angle = math.atan2(feet[0] - target[0], feet[2] - target[2])
    turn = math.ceil(abs(math.remainder(angle - yaw, math.tau)) * 120 / math.pi)
    enter, leave = (math.ceil(60 * seconds) + 2 for seconds in ads_seconds)
    return [dict(op="input", ticks=max(15, turn + 5, enter), held=buttons, aim=target),
            dict(op="input", ticks=18, held=moving),
            *[dict(op="input", ticks=1, held=moving) for _ in range(6)],
            dict(op="input", ticks=max(32, leave), held=[])]


def _measure(row, receipts, weapon, reference):
    commands, lane = row["commands"], row["lane"]
    samples = row["samples"] = []
    if len(receipts) != len(commands):
        raise ValidationFailure("Missing fixed-tick movement receipts")
    for action, receipt in zip(commands, receipts):
        after = receipt.get("after") or {}
        tick, player, firing = after.get("tick"), after.get("player"), after.get("firing")
        if receipt.get("phase") != "executed" or type(tick) is not int or not player or not firing:
            raise ValidationFailure("Expected executed fixed-tick receipts with after.player and after.firing")
        if samples and tick != samples[-1]["tick"] + action["ticks"]:
            raise ValidationFailure(f"Movement receipt tick gap at {tick}")
        if after.get("weapon") != weapon or firing["weapon"] != weapon:
            raise ValidationFailure(f"Equipped weapon changed at tick {tick}")
        if row.get("require_posture") and any(type(player.get(k)) is not bool for k in ("prone", "crouched")):
            raise ValidationFailure("Missing fixed-tick stance evidence. Rebuild the dev-tools player.")
        if player["sprinting"] or player.get("crouched") or player.get("prone") or not player["health"]:
            raise ValidationFailure(f"Invalid walking state at tick {tick}: {player}")
        if not level_ground(player):
            raise Interrupted(f"Lost normal floor support at tick {tick}")
        if not firing["ads_enabled"] or firing["ads"] != int("aim" in action["held"]):
            raise ValidationFailure(f"Unexpected ADS fraction at tick {tick}: {firing}")
        if not math.isclose(firing["ads_fov"], reference["target_ads_fov"], abs_tol=.01):
            raise ValidationFailure(f"Wrong ADS FOV at tick {tick}")
        samples.append(dict(tick=tick, ads=firing["ads"], feet=player["feet"], velocity=player["velocity"],
                            crouched=player.get("crouched"), prone=player.get("prone")))
    feet, aim = lane
    dx, dz = aim[0] - feet[0], aim[2] - feet[2]
    length = math.hypot(dx, dz)
    points = samples[1:-1]
    start, end = points[0], points[-1]
    if any(math.hypot(*p["velocity"][::2]) >= .05 for p in (samples[0], samples[-1])):
        raise Interrupted("Player did not settle at both ends of the walking window")
    if math.dist(feet, samples[0]["feet"]) > .08 or any(abs(p["feet"][1] - feet[1]) > .06 for p in points):
        raise Interrupted("The player left the probed level walking lane")
    scale = reference["ads_base"] * reference["source"][1] if row["phase"] == "aim" else reference["source"][0]
    expected = reference["walk"] * scale * (reference["strafe"] if row["axis"] == "right" else 1.)
    # The run-up receipt anchors the first position. Score the six velocities
    # that advance the six measured ticks, excluding the last acceleration tick.
    speeds = [math.hypot(*p["velocity"][::2]) for p in points[1:]]
    x, z = (end["feet"][i] - start["feet"][i] for i in (0, 2))
    along = (x * dx + z * dz) / length
    across = (z * dx - x * dz) / length
    elapsed = (end["tick"] - start["tick"]) / 60.
    row.update(expected_mps=expected, speed_mps=sum(speeds) / len(speeds),
               travel_mps=along / elapsed, lateral_error_m=across)
    if abs(across) >= .01 or max(speeds) - min(speeds) > .1 or row["speed_mps"] < .05:
        raise Interrupted(f"Unsteady movement, speeds {speeds}, lateral drift {across:.3f} m")
    if not abs(row["travel_mps"] - expected) < .06 or not all(abs(v - expected) < .05 for v in speeds):
        raise ValidationFailure(f"Expected {expected:.3f} m/s, measured {row['speed_mps']:.3f} from "
                                f"velocity and {row['travel_mps']:.3f} from feet, lateral drift {across:.3f} m")


def _equip(client, case):
    def ready(name):
        client.wait(lambda s: s["player"]["weapon"] == name and (s.get("firing") or {}).get("ready"),
                    seconds=12)

    primary = case["primary"]
    client.send(dict(op="loadout", active=primary, attachment=case.get("attachment")),
                label=f"Equip {primary} for movement comparison")
    ready(primary)
    if case["weapon"] != primary:
        client.input(1, ["staff_secondary"], label="Switch to the installed alternate firing mode")
        ready(case["weapon"])


def _trial(client, row, case):
    lane, weapon = row["lane"], case["weapon"]
    x, y, z = lane[0]
    stage = client.send(dict(op="teleport", feet=[x, y + .0254, z]), allow_rejection=True,
                        label="Stage at the supported walk start")
    if stage["phase"] != "executed":
        raise Interrupted(f"Occupied staging point: {stage.get('error')}")
    client.input(12, label="Settle on the floor with neutral input")
    player = client.state()["player"]
    if player["weapon"] != weapon or player["perks"] or player["prone"] or player["crouched"]:
        raise ValidationFailure(f"Expected a standing player holding {weapon} without perks")
    if not player["grounded"] or math.dist(player["feet"], lane[0]) > .08:
        raise Interrupted(f"Could not settle at {lane[0]}: {player['feet']}")
    commands = _plan(lane, row["axis"], row["phase"] == "aim", player["yaw"], case["reference"]["ads_seconds"])
    row.update(first=client.next_id, commands=commands)
    client.send(commands, label=f"{weapon} {row['axis']} {row['phase']} aiming")
    _measure(row, client.receipts(row["first"], len(commands)), weapon, case["reference"])


def _exercise(client, case, opening, lane, all_weapons):
    errors = []
    for axis in ("forward", "right"):
        for phase in ("before", "aim", "after"):
            for attempt in range(3):
                row = dict(axis=axis, phase=phase, lane=lane, require_posture=all_weapons)
                try:
                    _trial(client, row, case)
                except Interrupted as error:
                    row["error"] = str(error)
                    case["interruptions"].append(row)
                    if attempt == 2:
                        raise ValidationFailure(f"Three interrupted {axis} {phase} attempts: {error}") from error
                    avoid = [lane[0], *(e["position"] for e in client.state()["enemies"]
                                        if e["life"] == "ActorAlive")]
                    lane = _lane(client, opening, minimum=2.35, avoid=avoid)
                    continue
                except ValidationFailure as error:
                    row["error"] = str(error)
                    errors.append(f"{axis} {phase}: {error}")
                case["trials"].append(row)
                break
    if errors:
        raise ValidationFailure(" / ".join(errors))
    return lane


def validate(client, map_name, assets, *, all_weapons=False):
    weapon = "weapon.c96_zm" if map_name == "origins" else "weapon.m1911_zm"
    root = assets if map_name == "origins" else assets / "levels" / map_name
    report = dict(map=map_name, weapon=weapon, session=client.session, all_weapons=all_weapons,
                  assisted=["Stage on a collision-tested level lane before each trial"])
    path = client.report / "ads-walk.json"
    errors = []
    try:
        if all_weapons:
            report["assisted"].extend(["god", "loadout after starter check"])
            client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
        cases = _loadouts(map_name, root, weapon, all_weapons)
        starter = cases.pop(weapon)
        report.update(starter, additional=cases)
        initial = client.wait(lambda s: s["player"]["grounded"] and (s.get("firing") or {}).get("ready"), seconds=12)
        opening = initial["player"]
        lane = _lane(client, opening, minimum=2.35)
        with (client.report / "ads-walk.jsonl").open("w", encoding="utf-8") as progress:
            for case in (starter, *cases.values()):
                try:
                    if case is not starter:
                        _equip(client, case)
                    lane = _exercise(client, case, opening, lane, all_weapons)
                    case["status"] = "passed"
                except ValidationFailure as error:
                    case.update(status="failed", error=str(error))
                    errors.append(f"{case['weapon']}: {error}")
                progress.write(json.dumps(case) + "\n")
                progress.flush()
                if case is starter and errors:
                    break
        if errors:
            raise ValidationFailure(" / ".join(errors))
        report["status"] = "passed"
    except Exception as error:
        report.update(status="failed", error=str(error))
        raise
    finally:
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    return dict(status=report["status"], report=str(path), weapon=weapon, weapons_measured=1 + len(cases),
                interrupted=sum(len(case["interruptions"]) for case in (starter, *cases.values())),
                speeds={f"{r['axis']}_{r['phase']}": r["speed_mps"] for r in report["trials"]})
