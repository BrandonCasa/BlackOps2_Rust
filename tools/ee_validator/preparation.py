"""Preparation through the existing generator, crafting and portal owners."""
import math
import json
from client import ValidationFailure
from routes import activate_generator, capture, distance, shoot_at, target_of, use_target, walk_to


def opportunity_rejections(client):
    client.send({"op": "pause"}, label="Inspect opportunity rejection accounting while simulation is paused")
    client.wait(lambda s: s["game_state"] == "Paused")
    results = []
    for action in ({"op": "spawn_choice", "candidate": 4294967295},
                   {"op": "robot_choice", "robot": 99, "foot": 0},
                   {"op": "powerup_choice", "id": "powerup.invalid"}):
        before = client.state()
        accepted = client.send(action, wait=False)
        command = accepted["request"]["id"]
        client.wait(lambda s: client.receipt(command)["phase"] != "accepted", realtime=True)
        receipt = client.receipt(command)
        after = client.state()
        if receipt["phase"] != "rejected" or after["control"]["failure"]:
            raise ValidationFailure(f"Ineligible opportunity did not reject normally: {receipt}")
        if any(before[key] != after[key] for key in ("round", "robots", "weather", "parts")):
            raise ValidationFailure(f"Rejected opportunity changed paused gameplay accounting: {action}")
        results.append(receipt)
    accepted = client.send({"op": "weather_choice", "kind": "snow"}, wait=False)
    command = accepted["request"]["id"]
    client.wait(lambda s: client.receipt(command)["phase"] != "accepted", realtime=True)
    results.append(client.receipt(command))
    if results[-1]["phase"] == "executed":
        before = client.state()
        accepted = client.send({"op": "weather_choice", "kind": "snow"}, wait=False)
        command = accepted["request"]["id"]
        client.wait(lambda s: client.receipt(command)["phase"] != "accepted", realtime=True)
        receipt = client.receipt(command)
        if receipt["phase"] != "rejected" or client.state()["weather"] != before["weather"]:
            raise ValidationFailure("A duplicate weather selection changed the pending opportunity")
        results.append(receipt)
    (client.report / "opportunity-rejections.json").write_text(json.dumps(results, indent=2))
    client.send({"op": "resume"})
    client.wait(lambda s: s["game_state"] == "Playing")
    return [{"op": r["request"]["action"]["op"], "phase": r["phase"]} for r in results]


def stage_near(client, target, label, *, focus=False, radii=(1.4,), view=None,
               heights=(-1.3, -0.2, 0.8), elevation=(-0.4, 2.1), bullet_view=False):
    """Inspect nearby floors before requesting the collision-checked staging cheat."""
    x, y, z = target["position"]
    kind = target.get("target", {}).get("kind")
    if view is None and kind:
        offset = {"craft_part": 0.35, "bench": 0.35, "capture_reward": 0.8128,
                  "mound": 0.508, "hidden": 0.508, "generator": 1.6256}.get(kind, 0)
        view = [x, y + offset, z]

    def face_target(player=None):
        ticks = 120
        if kind in ("bench", "mound"):
            # Turn while settling. The controller caps each axis at 90 degrees/s.
            player = player or client.state()["player"]
            dx, dy, dz = (b - a for a, b in zip(player["eye"], view))
            yaw = math.remainder(math.atan2(-dx, -dz) - player["yaw"], math.tau)
            pitch = math.atan2(dy, math.hypot(dx, dz)) - player["pitch"]
            ticks = max(12, math.ceil(max(abs(yaw), abs(pitch)) * 60 / (math.pi / 2)) + 3)
        client.input(ticks, aim=view or target["position"], label=f"Inspect the ordinary interaction for {label}")
        state = client.state()
        if (state["interaction"]["target"] == target["entity"]
                and (kind not in ("bench", "mound") or state["player"]["grounded"])):
            return state

    if focus and kind == "bench":
        # Adjacent staff pedestals can share a standing spot even when the
        # remaining floor is crowded. Let normal targeting decide visibility.
        player = client.state()["player"]
        if player["grounded"] and math.dist(player["eye"], view) <= 2.54:
            if state := face_target(player):
                return state
    points = [[x + radius * math.cos(i * math.pi / 4), y + height,
               z + radius * math.sin(i * math.pi / 4)] for radius in radii
              for height in heights for i in range(8)]
    probes = []
    for start in range(0, len(points), 64):
        probes.extend(client.rpc("origins/validator/jump_probes", [
            {"feet": p, "velocity": [0, 0, 0], "aim": p, "view": view, "include_tank": True,
             "bullet_view": bullet_view}
            for p in points[start:start+64]])["results"])
    floors = [p["staging_feet"] for p in probes if p["landed"] is not None and p["clear"] and p["playable"]
              and elevation[0] <= y - p["feet"][1] <= elevation[1] and (view is None or p["view_clear"])]
    if not floors:
        raise ValidationFailure(f"No clear supporting floor beside {label}: {target['position']}")
    if kind == "bench":
        # A probe can be deflected. Leave room for a shove during the hold.
        current = target["position"]
    elif kind == "pack_a_punch":
        current = [x - 2, y, z]
    else:
        current = client.state()["player"]["feet"]
    for feet in sorted(floors, key=lambda p: distance(p, current)):
        receipt = client.send({"op": "teleport", "feet": feet}, label=f"Stage beside {label}", allow_rejection=True)
        if receipt["phase"] == "rejected":
            continue
        if not focus or kind not in ("bench", "mound"):
            client.input(12)
        if not focus:
            return
        if state := face_target():
            return state
    raise ValidationFailure(f"No inspected floor gives ordinary interaction access to {label}")


def part_target(state, name):
    return next(t for t in state["targets"] if t["target"]["kind"] in ("part", "craft_part", "capture_reward")
                and t["target"]["value"] == name)


def draw_zombies_away(client, place):
    stage_near(client, {"position": [20.02, 3.52, -11.95]}, "open combat area")
    client.input(1100, label=f"Draw zombies away from the {place}")


def collect_part(client, name, *, stage=True):
    state = client.state()
    if state["parts"]["pieces"].get(name, {}).get("state") in ("owned", "consumed"):
        return
    target = part_target(state, name)
    label = "crystal" if name.endswith(".gem") else "quest item"
    if stage and target["target"]["kind"] == "part":
        if state["interaction"]["target"] == target["entity"]:
            client.input(12, ("interact",), aim=target["position"], label="Take the exposed staff part")
            client.input(1)
            state = client.state()
        if state["parts"]["pieces"][name]["state"] != "owned":
            draw_zombies_away(client, "dig")
            stage_near(client, target, label, focus=True, radii=(0.8, 1.4))
            state = use_target(client, target, "Collect the exposed staff part")
    else:
        if stage:
            stage_near(client, target, label, focus=True)
        if name == "part.elemental_staff_fire.lower_staff":
            capture(client, "panzer-fire-part")
        state = use_target(client, target, f"Collect the {label}")
    part = state["parts"]["pieces"].get(name, {})
    if part.get("state") != "owned" or part.get("player") != state["player"]["entity"]:
        raise ValidationFailure(f"Part was not collected by this player: {name}")


def bench_target(state, recipe):
    choices = [t for t in state["targets"] if t["target"]["kind"] == "bench"
               and t["target"]["recipe"] == recipe]
    return min(choices, key=lambda t: distance(t["position"], state["player"]["feet"]))


def focus_staff_bench(client, target, state):
    if state["interaction"]["target"] == target["entity"] and state["player"]["grounded"]:
        return state
    if any(e["life"] == "ActorAlive" and math.dist(e["position"], target["position"]) <= 2.54
           for e in state["enemies"]):
        draw_zombies_away(client, "staff workbench")
    return stage_near(client, target, "staff workbench", focus=True, radii=(1.4, 1.8))


def use_staff_bench(client, target, state, *, take=False):
    recipe = target["target"]["recipe"]
    entity = target["entity"]
    x, y, z = target["position"]
    aim = [x, y + 0.35, z]
    pieces = [f"part.{recipe}.{part}" for part in ("gem", "upper_staff", "middle_staff", "lower_staff")]
    action = "Take the crafted staff" if take else "Craft the staff"
    for _ in range(3):
        state = focus_staff_bench(client, target, state)
        before = state["interaction"]
        if (before["target"] != entity or before["rejection"] or not state["player"]["grounded"]
                or not before["prompt"].startswith("Press " if take else "Hold ")
                or (recipe in state["crafting"]["crafted"]) != take):
            raise ValidationFailure(f"{action}: {recipe} is unavailable: {before}")
        owned = {"state": "owned", "player": state["player"]["entity"]}
        if not take and any(state["parts"]["pieces"].get(piece) != owned for piece in pieces):
            raise ValidationFailure(f"Missing owned parts for {recipe}")
        # Keep the inspected sight line for the entire hold and release on
        # the next tick, without an extra round trip while zombies approach.
        client.send([{"op": "input", "ticks": 12 if take else 240, "held": ["interact"], "aim": aim},
                     {"op": "input", "ticks": 1}], label=action)
        state = client.state()
        after = state["interaction"]
        if after["accepted"] == before["accepted"] + 1:
            if (recipe in state["crafting"]["crafted"]
                    and all(piece in state["crafting"]["consumed"] for piece in pieces)
                    and any(e["kind"] == "interaction" and e["data"]["target"] == entity
                            and e["data"]["accepted"] == after["accepted"] for e in state["evidence"]["events"])):
                return state
            break
        # Lost focus resets progress. Never repeat an accepted interaction,
        # a rejected action, or a full uninterrupted hold that failed.
        if (after["accepted"] != before["accepted"] or after["rejection"] or after["target"] == entity
                or (recipe in state["crafting"]["crafted"]) != take):
            break
    raise ValidationFailure(f"{action} did not complete for {recipe}: {after}")


def craft(client, recipe):
    state = client.state()
    target = bench_target(state, "open_table" if recipe == "equip_dieseldrone_zm" else recipe)
    if recipe.startswith("elemental_staff_"):
        state = use_staff_bench(client, target, state)
        focus_staff_bench(client, target, state)
        x, y, z = target["position"]
        client.input(60, aim=[x, y + 0.75, z], label="Look at the staff on the pedestal")
        capture(client, f"pedestal-{recipe.removeprefix('elemental_staff_')}")
        state = use_staff_bench(client, target, client.state(), take=True)
        expected = f"weapon.{recipe.removeprefix('elemental_')}_zm"
        if state["player"]["weapon"] != expected:
            raise ValidationFailure(f"Taking {recipe} did not equip {expected}")
        return
    stage_near(client, target, "Maxis Drone workbench", focus=True, radii=(1.4, 1.8))

    def focused_prompt():
        focus = client.state()["interaction"]
        if focus["target"] != target["entity"] or focus["rejection"]:
            raise ValidationFailure(f"The requested recipe is not focused: {recipe}; {focus}")
        return focus["prompt"]

    prompt = focused_prompt()
    # A complete Drone can already be the table's default choice.
    if "Zombie Shield" in prompt and "Switch recipe" in prompt:
        client.input(1, ("buildable",), aim=target["position"], label="Select Maxis Drone on the ordinary workbench")
        client.input(1, aim=target["position"])
        prompt = focused_prompt()
    if not prompt.startswith("Hold ") or " to craft the Maxis Drone" not in prompt:
        raise ValidationFailure(f"Workbench is not offering the Maxis Drone for crafting: {prompt}")
    client.input(240, ("interact",), aim=target["position"], label="Craft the Maxis Drone")
    client.input(1)
    if recipe not in client.state()["crafting"]["crafted"]:
        raise ValidationFailure(f"Crafting did not complete: {recipe}")
    state = use_target(client, target, "Take the crafted Maxis Drone")
    if recipe not in state["buildables"]["owned"]:
        raise ValidationFailure("The crafted Maxis Drone was not taken")


def collect_crystal(client, element, index):
    enter_portal(client, element, index)
    take_crystal_and_return(client, element, index)


def enter_portal(client, element, index):
    state = client.state()
    gramophone = target_of(state, "gramophone", index + 1)
    entrance = min((t for t in state["targets"] if t["target"]["kind"] == "portal_entrance"),
                   key=lambda t: distance(t["position"], gramophone["position"]))
    stage_near(client, gramophone, f"{element} gramophone site")
    use_target(client, gramophone, f"Place the gramophone for the {element} portal")
    record = ("fire", "air", "electric", "ice")[index]
    client.wait(lambda s: s["portals"].get("record") == f"mus_gramophone_{record}", seconds=10, realtime=True)
    client.wait(lambda s: s["portals"]["entrances"][index] == "Open", seconds=20)
    if element == "fire" and not (client.report / "open-fire-portal.png").exists():
        x, y, z = entrance["position"]
        client.input(125, aim=[x, y + 1.4, z], label="Inspect the fully opened portal")
        capture(client, "open-fire-portal")
    stage_near(client, entrance, f"open {element} portal approach")
    walk_to(client, entrance["position"], tolerance=0.35, seconds=10, through_portal=True)
    client.input(150, label="Watch the ordinary portal transit finish")
    state = client.state()
    if not state["portals"]["visited"][index] or state["player"]["feet"][0] < 200:
        raise ValidationFailure(f"The {element} portal did not deliver this player to the Crazy Place")


def take_crystal_and_return(client, element, index):
    state = client.state()
    name = f"part.elemental_staff_{element}.gem"
    crystal = part_target(state, name)
    stage_near(client, crystal, f"{element} crystal plinth")
    client.input(900, aim=crystal["position"], label=f"Watch the {element} plinth reveal its crystal")
    capture(client, f"crazy-place-{element}")
    if not client.state()["portals"]["crystals_ready"][index]:
        raise ValidationFailure(f"The {element} plinth did not reveal its crystal")
    collect_part(client, name, stage=False)
    leave_portal(client, element, index)


def leave_portal(client, element, index):
    returning = target_of(client.state(), "portal_return", index)
    stage_near(client, returning, f"{element} return portal")
    trips = client.state()["portals"]["trips"]
    use_target(client, returning, f"Activate the {element} return portal")
    client.wait(lambda s: s["portals"]["trips"] > trips, seconds=40)
    client.input(150, label="Watch the return transit finish")
    if client.state()["player"]["feet"][0] > 200:
        raise ValidationFailure("Return portal did not leave the Crazy Place")
    gramophone = target_of(client.state(), "gramophone", index + 1)
    stage_near(client, gramophone, "gramophone retrieval")
    state = use_target(client, gramophone, "Retrieve the gramophone through interaction")
    if not state["crafting"]["gramophone"]:
        raise ValidationFailure("Gramophone was not retrieved after portal travel")


def select_snow(client):
    if client.state()["weather"]["selection"] is not None:
        return
    accepted = client.send({"op": "weather_choice", "kind": "snow"}, wait=False,
                           label="Choose snow only at the owner's eligible next round opportunity")
    command = accepted["request"]["id"]
    client.wait(lambda s: client.receipt(command)["phase"] != "accepted", realtime=True)
    if client.receipt(command)["phase"] not in ("executed", "rejected"):
        raise ValidationFailure("Weather opportunity did not resolve normally")


def dig_mound(client, mound):
    x, y, z = mound["position"]
    entity = mound["entity"]
    for _ in range(3):
        # Use the grounded focus we just observed. A second poll or a fixed
        # two-second turn gives approaching zombies time to block the shovel.
        before = stage_near(client, mound, f"snow dig in {mound['zone']}", focus=True)
        if not before["player"]["shovel"] or before["weather"]["kind"] != "snow":
            raise ValidationFailure("Snow dig requires a shovel and active snowfall")
        if before["interaction"]["rejection"]:
            raise ValidationFailure(f"Snow dig is unavailable: {before['interaction']}")
        accepted = before["interaction"]["accepted"]
        client.input(12, ("interact",), aim=[x, y + 0.508, z], label="Dig the ordinary snow mound")
        client.input(1)
        after = client.state()
        focus = after["interaction"]
        present = any(t["entity"] == entity for t in after["targets"])
        if focus["accepted"] == accepted + 1 and not present and any(
                event["kind"] == "interaction" and event["data"]["target"] == entity
                and event["data"]["accepted"] == accepted + 1 for event in after["evidence"]["events"]):
            return
        if (focus["accepted"] != accepted or not present or focus["rejection"]
                or focus["target"] == entity):
            break
    raise ValidationFailure(f"Snow mound {entity} was not dug: {focus}")


def dig_snow_parts(client):
    regions = {"lower_staff": "bunker", "middle_staff": "nml", "upper_staff": "village"}
    client.input(180, label="Allow native snow presentation and mound replenishment")
    while True:
        state = client.state()
        missing = {f"part.elemental_staff_water.{piece}": region for piece, region in regions.items()
                   if state["parts"]["pieces"].get(f"part.elemental_staff_water.{piece}", {}).get("state") != "owned"}
        for name in list(missing):
            if state["parts"]["pieces"].get(name, {}).get("state") == "available":
                collect_part(client, name)
                del missing[name]
        if not missing or state["weather"]["kind"] != "snow":
            return
        mounds = [t for t in state["targets"] if t["target"]["kind"] == "mound"
                  and any(region in t["zone"] for region in missing.values())]
        if not mounds:
            return
        mound = min(mounds, key=lambda t: distance(t["position"], state["player"]["feet"]))
        dig_mound(client, mound)
        client.input(60, label="Let the normal dig reward rise")


def clear_round(client):
    state = client.state()
    round_number = state["round"]["number"]
    deadline = state["control"]["simulation_seconds"] + 600
    sequence = state["evidence"]["sequence"]
    last_progress = state["control"]["simulation_seconds"]
    previous_kills = state["evidence"]["kills"]
    while state["round"]["number"] == round_number:
        if state["control"]["simulation_seconds"] > deadline:
            raise ValidationFailure(f"Normal combat could not finish round {round_number}")
        if state["evidence"]["kills"] != previous_kills:
            previous_kills = state["evidence"]["kills"]
            last_progress = state["control"]["simulation_seconds"]
        planes = [p for p in state["planes"] if not p["quest"]]
        if planes:
            shoot_at(client, planes[0]["entity"], shots=2, label="Shoot the glowing fire-part plane normally")
        else:
            live = [e for e in state["enemies"] if e["life"] == "ActorAlive" and e["visible"] and e["head"] is not None
                    and e["generator"] is None]
            if live:
                enemy = min(live, key=lambda e: (not e["emerged"], math.dist(e["position"], state["player"]["position"])))
                if (enemy["emerged"] and distance(enemy["position"], state["player"]["feet"]) > 38.608
                        and enemy["zone"] is not None and enemy["definition"] != "enemy.panzer"):
                    eye = state["player"]["eye"]
                    away = [2 * eye[0] - enemy["position"][0], eye[1],
                            2 * eye[2] - enemy["position"][2]]
                    client.input(120, aim=away, label="Look away while the native distant-actor owner checks its ordinary opportunity")
                    state = client.state()
                    continue
                if (distance(enemy["position"], state["player"]["feet"]) > 25
                        or state["control"]["simulation_seconds"] - last_progress > 20):
                    stage_near(client, enemy, "ordinary combat approach", radii=(1.4, 3, 5, 8, 12, 20),
                               heights=(-1.3, -0.2, 0.8, 2, 4), elevation=(-4, 6),
                               view=enemy["aim"], bullet_view=True)
                    last_progress = client.state()["control"]["simulation_seconds"]
                if state["firing"]["magazine"] < 4:
                    client.send({"op": "assist", "god": True, "points": state["round"]["points"], "ammo": True, "doors": False})
                shoot_at(client, enemy["entity"], shots=8 if enemy["definition"] == "enemy.panzer" else 4, head=enemy["definition"] == "enemy.panzer",
                         label=f"Clear round {round_number} with player-attributed weapon fire")
            else:
                client.input(60, label=f"Wait for the next native round {round_number} spawn")
        state = client.state()
    kills = [e for e in state["evidence"]["events"] if e["sequence"] > sequence and e["kind"] == "kill"]
    if not kills:
        raise ValidationFailure("Round advanced without any observed player-attributed kill")
    return {"round": round_number, "kills": len(kills)}


def fire_and_ice_parts(client):
    result = []
    names = [f"part.elemental_staff_fire.{p}" for p in ("middle_staff", "lower_staff")]
    names += [f"part.elemental_staff_water.{p}" for p in ("upper_staff", "middle_staff", "lower_staff")]
    while True:
        state = client.state()
        for name in names:
            if state["parts"]["pieces"].get(name, {}).get("state") == "available":
                collect_part(client, name)
        if state["round"]["number"] > 15:
            raise ValidationFailure("Fire and snow opportunities did not yield their normal parts by round 15")
        if state["weather"]["kind"] == "snow":
            dig_snow_parts(client)
        pieces = client.state()["parts"]["pieces"]
        if all(pieces.get(name, {}).get("state") == "owned" for name in names):
            return result
        select_snow(client)
        stage_near(client, {"position": [20.024852, 3.519932, -11.958066]}, "open No Man's Land combat area")
        result.append(clear_round(client))


def pack_a_punch(client, *, powered):
    machine = target_of(client.state(), "pack_a_punch")
    aim = machine["position"]
    stage_near(client, machine, "Pack-a-Punch", focus=True, view=aim, radii=(1.6, 1.9))
    before = client.state()
    if not powered:
        client.input(12, ("interact",), aim=aim, label="Try Pack-a-Punch without full power")
        client.input(1)
        after = client.state()
        if (after["interaction"]["rejection"] != "NoPower" or
                before["interaction"]["accepted"] != after["interaction"]["accepted"] or
                before["round"]["points"] != after["round"]["points"]):
            raise ValidationFailure("Pack-a-Punch did not reject the unpowered purchase")
        return capture(client, "pack-a-punch-unpowered")
    after = use_target(client, machine, "Deposit the M14 in Pack-a-Punch", aim=aim)
    if (before["round"]["points"] - after["round"]["points"] != 5000 or
            any(w["id"] == "weapon.m14_zm" for w in after["player"]["inventory"])):
        raise ValidationFailure("Pack-a-Punch did not take the M14 and 5000 points")
    client.wait(lambda s: s["interaction"]["target"] == machine["entity"]
                and "collect" in s["interaction"]["prompt"], seconds=10)
    client.input(75, aim=aim, label="Inspect the upgraded weapon on the tray")
    capture(client, "pack-a-punch-ready")
    after = use_target(client, machine, "Collect the upgraded M14", aim=aim)
    if after["player"]["weapon"] != "weapon.m14_upgraded_zm":
        raise ValidationFailure("Pack-a-Punch did not equip the upgraded M14")
    return capture(client, "pack-a-punch-upgraded")


def enter_robot(client, index):
    footprint = ([32.04, 2.52, 5.97], [13.22, -3.99, -79.34], [24.42, 6.96, 79.26])[index]
    stage_near(client, {"position": footprint}, f"robot {index} footprint",
               radii=(0.3, 1.0), elevation=(-2, 3))
    state = client.state()
    if state["firing"]["magazine"] < 14:
        client.send({"op": "assist", "god": True, "points": state["round"]["points"], "ammo": True, "doors": False})
        client.input(1, ("reload",), label="Reload before the robot approaches")
        client.input(210)
    deadline = state["control"]["simulation_seconds"] + 480
    while state["control"]["simulation_seconds"] < deadline:
        robots = state["robots"]
        if robots["occupancy"]:
            if robots["occupancy"]["robot"] != index:
                raise ValidationFailure("Entered the wrong robot")
            return state
        if not any(robots["passes"]) and not robots["selection"]:
            client.send({"op": "robot_choice", "robot": index, "foot": 1}, allow_rejection=True)
        foot = next((f for f in state["robot_feet"] if f["robot"] == index
                     and f["side"] == 1 and f["openable"]), None)
        walking = robots["passes"][index]
        if walking and walking["hatch"] == "Entered":
            return client.wait(lambda s: (s["robots"]["occupancy"] or {}).get("robot") == index,
                               seconds=6)
        # The burst must precede the 39.17 s impact notification.
        if foot and walking["step"] == 1 and 29 <= walking["clock"] < 38.9:
            shoot_at(client, foot["entity"], shots=14, label="Shoot the lit hatch before impact")
        else:
            client.input(45, label="Wait for the selected foot to reach its footprint")
        state = client.state()
    raise ValidationFailure(f"Robot {index} did not admit the player through its hatch")


def exit_robot(client, state):
    index = state["robots"]["occupancy"]["robot"]
    if client.state()["robots"]["occupancy"]:
        walk_to(client, [(-170.87, -157.26, -143.95)[index], 4, 161.49], tolerance=2.3)
        client.input(8, ("interact",), label="Use the robot evacuation tube")
        if state["robots"]["entries"] == 1:
            exit_y = state["robots"]["occupancy"]["exit"][1]
            client.wait(lambda s: s["player"]["feet"][1] > exit_y + 60, seconds=8)
            client.input(76, label="Watch the fall from the robot head")
            capture(client, "robot-ejection")
    client.wait(lambda s: s["robots"]["evacuations"] > state["robots"]["evacuations"], seconds=20)
    client.input(1, ("jump",), label="Stand up after robot evacuation")
    client.input(45)


def wind_parts(client):
    for index, piece in enumerate(("upper_staff", "middle_staff", "lower_staff")):
        state = enter_robot(client, index)
        collect_part(client, f"part.elemental_staff_air.{piece}")
        capture(client, f"wind-{piece}")
        exit_robot(client, state)


def preparation(client):
    result = {"opportunities": opportunity_rejections(client)}
    client.input(120, label="Preparation: power the map, gather parts, and craft the four staffs")
    result["unpowered"] = pack_a_punch(client, powered=False)
    for suffix in ("tank_trench", "mid_trench", "nml_right", "nml_left", "church"):
        generator = f"generator.generator_{suffix}"
        if client.state()["generators"]["sites"][generator]["state"] != "Active":
            target = target_of(client.state(), "generator", generator)
            stage_near(client, target, generator)
            result[generator] = activate_generator(client, generator, f"generator-{suffix}-powered")
    if not all(g["state"] == "Active" for g in client.state()["generators"]["sites"].values()):
        raise ValidationFailure("Preparation did not leave all six generators powered")
    result["generators"] = capture(client, "all-generators-powered")
    result["pack_a_punch"] = pack_a_punch(client, powered=True)
    collect_part(client, "part.elemental_staff_fire.upper_staff")
    for record in ("player", "master", "fire", "air", "elec", "ice"):
        collect_part(client, f"part.gramophone_vinyl.{record}")
    gramophone = target_of(client.state(), "gramophone", 0)
    stage_near(client, gramophone, "excavation gramophone")
    use_target(client, gramophone, "Open excavation through the gramophone")
    client.wait(lambda s: s["portals"].get("record") == "zmb_gramophone_main", seconds=12, realtime=True)
    client.wait(lambda s: s["portals"]["excavation_open"], seconds=25)
    use_target(client, gramophone, "Retrieve the gramophone after opening excavation")
    for piece in ("brain", "body", "engine"):
        collect_part(client, f"part.equip_dieseldrone_zm.{piece}")
    craft(client, "equip_dieseldrone_zm")
    result["drone"] = capture(client, "maxis-drone-crafted")
    for index, element in enumerate(("fire", "air", "lightning", "water")):
        collect_crystal(client, element, index)
    for piece in ("middle_staff", "lower_staff"):
        collect_part(client, f"part.elemental_staff_lightning.{piece}")
    wind_parts(client)
    result["fire_and_ice"] = fire_and_ice_parts(client)
    pieces = client.state()["parts"]["pieces"]
    missing = [f"part.elemental_staff_{element}.{piece}"
               for element in ("fire", "air", "lightning", "water")
               for piece in ("upper_staff", "middle_staff", "lower_staff")
               if pieces.get(f"part.elemental_staff_{element}.{piece}", {}).get("state") != "owned"]
    if missing:
        raise ValidationFailure(f"Preparation still needs normal elemental-part acquisition: {missing}")
    if client.state()["player"]["weapon"] == "weapon.m14_upgraded_zm":
        client.input(1, ("cycle_weapon",), label="Keep the upgraded rifle in the other slot")
        client.input(90)
    for element in ("fire", "air", "lightning", "water"):
        craft(client, f"elemental_staff_{element}")
    for generator, site in client.state()["generators"]["sites"].items():
        if site["state"] != "Active":
            stage_near(client, target_of(client.state(), "generator", generator), generator)
            activate_generator(client, generator, f"recapture-{generator.split('.')[-1]}")
    result["staffs"] = capture(client, "four-staffs-crafted")
    client.input(180, label="Preparation complete: inspect the four crafted staffs")
    return result
