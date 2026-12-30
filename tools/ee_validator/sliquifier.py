"""Measure Die Rise's walker, chain and player Sliquifier responses."""

import json
import math

from client import ValidationFailure
from perks import _lane
from routes import distance


def lobby_lane(run):
    # Keep the barricade approach fixed in XZ. Resolve both heights on the
    # opening floor, using the same player hull as ordinary movement.
    floor = run.state()["player"]["feet"][1]
    points = [[x, floor + .35, z] for x, z in ((33.05, -36.09), (32.87, -38.56))]
    home, target = run.client.rpc("origins/validator/jump_probes", [
        dict(feet=p, aim=p, velocity=[0, 0, 0], include_tank=True)
        for p in points], timeout=15)["results"]
    for probe in (home, target):
        if (probe["landed"] is None or not probe["clear"] or not probe["playable"]
                or abs(probe["feet"][1] - floor) > .5):
            raise ValidationFailure(f"No supported lobby approach at {probe['feet']}")
    return home["staging_feet"], target["feet"]


def floor_pixels(clean, wet):
    from PIL import ImageChops
    from rendering import region

    # Look for new purple on the floor in front of the gun, clear of the HUD.
    def purple(frame):
        r, g, b = region(frame, (675, 430, 1180, 650)).split()
        return ImageChops.subtract(ImageChops.darker(r, b), g)

    added = ImageChops.subtract(purple(wet), purple(clean))
    changed = sum(added.histogram()[16:])
    if changed < added.width * added.height * .002:
        raise ValidationFailure(f"Only {changed} new purple pixels in the floor capture")
    return dict(changed=changed, sampled=added.width * added.height)


def check_slide(run, lane, pool, impact):
    # Keep a moving approach outside the pool for each actor. Spawning on
    # the spot or collapsing while idle cannot establish a moving slide.
    moving = {}
    contact = None

    def sample(state, enemy):
        return dict(tick=state["control"]["tick"], entity=enemy["entity"], position=enemy["position"],
                    velocity=enemy["velocity"], health=enemy["health"], phase=enemy["route"]["slip"])

    def crossing(state):
        nonlocal contact
        for e in lane(state):
            if not e["emerged"]:
                continue
            row = sample(state, e)
            slot = row["entity"]
            radius = distance(row["position"], pool)
            if (row["phase"] is None and radius > 1.6
                    and math.hypot(*row["velocity"][::2]) > .05):
                moving.setdefault(slot, row)
            if row["phase"] == "slide" and radius < 1.7 and slot in moving:
                contact = row
                return True
        return False

    crossing(impact)
    run.wait(crossing, seconds=24)
    slot = contact["entity"]
    approach = moving[slot]
    run.check(distance(approach["position"], contact["position"]) > .1, "No approach to the goo")
    run.check(contact["tick"] >= impact["control"]["tick"], "Slide before the floor impact")
    run.face([pool[0], pool[1] + .85, pool[2]], label="Watch the walker skid across the puddle")
    run.capture("sliquifier_sliding")

    def actor(state):
        e = next((e for e in state["enemies"] if e["entity"] == slot), None)
        run.check(e and e["life"] == "ActorAlive" and e["health"] == approach["health"],
                  f"Lost or damaged sliding zombie {slot}")
        return sample(state, e)

    recover = actor(run.wait(lambda s: actor(s)["phase"] == "recover", seconds=9))
    run.capture("sliquifier_recovery")
    end = actor(run.wait(lambda s: actor(s)["phase"] is None, seconds=3))
    skid = distance(contact["position"], recover["position"])
    run.check(skid > .05, f"Sliding zombie {slot} only moved {skid:.3f} m")
    return dict(approach=approach, contact=contact, recovering=recover, recovered=end, skid_m=skid)


def nearby_pair(feet, enemies):
    living = sorted((e for e in enemies if e["life"] == "ActorAlive" and e["emerged"] and e["visible"]
                     and math.dist(feet, e["position"]) < 6.5),
                    key=lambda e: math.dist(feet, e["position"]))
    return next((e for i, e in enumerate(living)
                 if any(math.dist(e["position"], other["position"]) < 2.5 for other in living[i + 1:])), None)


def chain_position(run, group):
    """Move the shooter clear of melee range without moving the approaching actors."""
    feet = group["player"]["feet"]
    target = nearby_pair(feet, group["enemies"])
    point = target["position"]
    probes = []
    for radius in (4.5, 3.75, 5., 3.):
        for i in range(16):
            yaw = group["player"]["yaw"] + i * math.pi / 8
            p = [point[0] + math.sin(yaw) * radius, feet[1] + .4, point[2] + math.cos(yaw) * radius]
            probes.append(dict(feet=p, aim=point, velocity=[0, 0, 0], view=target["head"] or point,
                               bullet_view=True, include_tank=True))
    rows = run.client.rpc("origins/validator/jump_probes", probes, timeout=15)["results"]
    for row in rows:
        if (row["landed"] is None or not row["clear"] or not row["playable"] or not row["view_clear"]
                or abs(row["feet"][1] - feet[1]) > .55 or distance(row["feet"], point) < 2.8
                or any(distance(row["feet"], e["position"]) < 2.4 for e in group["enemies"]
                       if e["life"] == "ActorAlive")):
            continue
        staged = run.client.send(dict(op="teleport", feet=row["staging_feet"]), allow_rejection=True,
                                 label="Stand on a clear floor outside the attacking group")
        if staged["phase"] == "executed":
            run.face(point, minimum=15, label="Look back at the approaching pair")
            return
    raise ValidationFailure(f"No supported sightline clear of the group at {point}")


def fire_at_pair(run, lane):
    for _ in range(3):
        group = run.wait(lambda s: nearby_pair(s["player"]["feet"], lane(s)), seconds=45)
        chain_position(run, group)
        run.capture("sliquifier_group")
        # Reacquire after the potentially slow screenshot, then submit the
        # entire aim, single press and release as one uninterrupted batch.
        group = run.state()
        player = group["player"]
        target = nearby_pair(player["feet"], group["enemies"])
        if (not target or not player["grounded"] or not group["firing"]["ready"]
                or distance(player["feet"], target["position"]) < 1.8):
            continue
        x, _, z = target["position"]
        yaw = math.atan2(player["eye"][0] - x, player["eye"][2] - z)
        turn = math.ceil(abs(math.remainder(yaw - player["yaw"], math.tau)) * 120 / math.pi)
        aim = max(turn + 3, math.ceil(group["firing"]["aim_seconds"] * 60) + 3)
        if aim > 40:
            continue
        run.client.send([dict(op="input", held=held, ticks=ticks, aim_entity=target["entity"])
                         for ticks, held in ((aim, ["aim"]), (1, ["aim", "fire"]), (5, []))],
                        label="Track two nearby walkers and fire exactly one Sliquifier round")
        return group
    raise ValidationFailure("No stable midrange shot at the pair after three supported approaches")


def check_chain(before, after):
    if (after["firing"]["shots"] != before["firing"]["shots"] + 1
            or after["firing"]["magazine"] != before["firing"]["magazine"] - 1):
        raise ValidationFailure("Expected exactly one shot into the group")
    events = [e for e in after["evidence"]["events"]
              if e["kind"] == "kill" and e["sequence"] > before["evidence"]["sequence"]]
    if len(events) < 2 or events[0]["data"]["source"] not in ("weapon.slipgun_zm", "weapon.slip_bolt_zm"):
        raise ValidationFailure(f"No direct kill followed by a chain: {events}")
    if any(e["data"]["attacker"] != before["player"]["entity"] for e in events):
        raise ValidationFailure(f"Chain lost the firing player: {events}")
    if len({e["data"]["target"] for e in events}) != len(events):
        raise ValidationFailure(f"Duplicate victim in chain: {events}")
    if any(e["data"]["source"] != "weapon.slip_goo_zm" or e["tick"] < events[0]["tick"] + 45
           for e in events[1:]):
        raise ValidationFailure(f"Expected delayed goo kills: {events}")
    goo = after["sliquifier"]
    if (goo["kills"], goo["chained"], goo["best_shot"]) != (len(events), len(events) - 1, len(events)):
        raise ValidationFailure(f"Single-shot counters disagree with kill events: {goo}, {events}")
    return events


def _stride():
    # Queue the entire pass. A BRP round-trip between inputs would let a
    # variable number of unobserved neutral ticks change the outcome.
    sprint = ["forward", "sprint"]
    return [dict(op="input", held=sprint, ticks=8),
            *[dict(op="input", held=held, ticks=1)
              for held, count in ((sprint, 12), ([], 8), (["right"], 8), ([], 30))
              for _ in range(count)],
            dict(op="input", held=[], ticks=20)]


def _motion(receipts, start, direction):
    commands = _stride()
    rows = []
    if len(receipts) != len(commands):
        raise ValidationFailure("Incomplete Sliquifier player movement receipts")
    dx, dz = direction
    for command, receipt in zip(commands, receipts):
        after = receipt.get("after") or {}
        tick, p = after.get("tick"), after.get("player") or {}
        action = receipt.get("request", {}).get("action", {})
        if (receipt.get("phase") != "executed" or type(tick) is not int
                or type(p.get("goo_contact")) is not bool
                or any(action.get(k) != v for k, v in command.items())
                or after.get("weapon") != "weapon.slipgun_zm"):
            raise ValidationFailure("Expected executed Sliquifier receipts with after.player.goo_contact")
        if rows and tick - rows[-1]["tick"] != command["ticks"]:
            raise ValidationFailure(f"Gap in player slide receipts at tick {tick}")
        x, y, z = (a - b for a, b in zip(p["feet"], start))
        if not p["grounded"] or not p["health"] or abs(y) > .09:
            raise ValidationFailure(f"Player left the level slide lane at tick {tick}")
        vx, _, vz = p["velocity"]
        rows.append(dict(tick=tick, held=command["held"], feet=p["feet"], velocity=p["velocity"],
                         goo=p["goo_contact"], sprint=p["sprinting"], travel=x * dx + z * dz,
                         forward=vx * dx + vz * dz, right=vz * dx - vx * dz))
    return rows


def compare_player_slides(dry, wet, pool):
    def require(condition, detail):
        if not condition:
            raise ValidationFailure(f"Player slide: {detail}")

    require(not any(p["goo"] for p in dry), "dry control already touched a pool")
    contact = [i for i, p in enumerate(wet) if p["goo"]]
    require(contact and 0 < contact[0] <= 12 and 28 <= contact[-1] < len(wet) - 2,
            "expected entry at speed, continuous contact through the turn and a dry exit")
    first, last = contact[0], contact[-1]
    require(contact == list(range(first, last + 1)), "lost contact inside the pool")
    entry, coast, turn = 12, 20, 28
    for rows in (dry, wet):
        require(rows[first - 1]["sprint"] and rows[first - 1]["forward"] > 6.
                and rows[entry]["sprint"] and rows[entry]["forward"] > 6.,
                "did not sprint into the test area")
        require(not any(p["sprint"] for p in rows[entry + 1:]), "sprint remained active after release")
        require(math.hypot(*rows[-1]["velocity"][::2]) < .1, "failed to stop after release on dry ground")
    require(distance(dry[entry]["feet"], wet[entry]["feet"]) < .12
            and abs(dry[entry]["forward"] - wet[entry]["forward"]) < .3,
            "control passes reached the release point at different positions or speeds")
    require(distance(wet[first - 1]["feet"], pool) < 1.6
            and distance(wet[last + 1]["feet"], pool) > 1.5
            and min(distance(p["feet"], pool) for p in wet[first:last]) < .45,
            "contact does not cross the floor shot")
    coast_speed = wet[coast]["forward"]
    require(coast_speed > .9 * wet[entry]["forward"]
            and dry[coast]["forward"] < .65 * dry[entry]["forward"],
            "releasing input should preserve momentum on goo and brake on dry ground")
    require(dry[turn]["right"] > 2.5 and 0.05 < wet[turn]["right"] < 1.
            and wet[turn]["forward"] > .7 * coast_speed,
            "right input must turn the dry control and only steer the glide slightly")
    extra = wet[-1]["travel"] - dry[-1]["travel"]
    require(extra > 1.5 and wet[last + 1]["travel"] - wet[first - 1]["travel"] > 2.8,
            "player did not glide across the pool and come to rest beyond it")
    return dict(entry_tick=wet[first]["tick"], exit_tick=wet[last + 1]["tick"],
                dry_coast_mps=dry[coast]["forward"], wet_coast_mps=coast_speed,
                dry_turn_mps=dry[turn]["right"], wet_turn_mps=wet[turn]["right"],
                extra_glide_m=extra)


def player_slide(run, opening):
    """Repeat the same input from rest on dry ground and through a new floor shot."""
    client = run.client
    report = dict(session=client.session, assisted=["Stage both runs at the same probed start"])
    try:
        state = run.state()
        avoid = [*state["sliquifier"]["pools"],
                 *(e["position"] for e in state["enemies"] if e["life"] == "ActorAlive")]
        start, view = _lane(client, opening, minimum=5.65, avoid=avoid)
        dx, dz = ((view[i] - start[i]) / 12. for i in (0, 2))
        aim = [start[0] + 2.8 * dx, start[1], start[2] + 2.8 * dz]
        report.update(start=start, aim=aim)
        for name in ("dry", "wet"):
            x, y, z = start
            client.send(dict(op="teleport", feet=[x, y + .0254, z]),
                        label=f"Stage at the supported {name} slide start")
            run.face(aim, minimum=16, label="Sight the middle of the player slide lane")
            if name == "wet":
                before = run.state()
                run.check(not any(distance(p, aim) < 2. for p in before["sliquifier"]["pools"]),
                          "Old pool in new slide lane")
                client.input(1, ["fire"], aim=aim, label="Fire one bolt onto the dry comparison lane")
                run.capture("sliquifier_player_impact")
                client.input(40, aim=aim, label="Wait for the new pool to activate")
                state = run.state()
                pools = [p for p in state["sliquifier"]["pools"] if math.dist(aim, p) < .45]
                run.check(len(pools) == 1 and state["firing"]["shots"] == before["firing"]["shots"] + 1,
                          f"Expected one new floor shot near {aim}, found {pools}")
                report["pool"] = pools[0]
            run.capture("sliquifier_player_" + name)
            run.face(view, minimum=12, label="Face along the lane without moving")
            player = run.state()["player"]
            run.check(player["grounded"] and math.dist(player["feet"], start) < .09
                      and not player.get("goo_contact") and math.hypot(*player["velocity"][::2]) < .05,
                      f"Expected a stationary dry approach before the {name} trial")
            first, plan = client.next_id, _stride()
            client.send(plan, label=f"Sprint, release, steer right, then coast on the {name} floor")
            report[name] = _motion(client.receipts(first, len(plan)), start, (dx, dz))
        report["result"] = compare_player_slides(report["dry"], report["wet"], report["pool"])
        return report["result"]
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (client.report / "player-slide.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
