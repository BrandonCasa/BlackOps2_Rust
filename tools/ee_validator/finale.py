"""Little Lost Girl, from the four upgraded staffs through natural ending playback."""
import math

from client import ValidationFailure
from preparation import enter_robot, exit_robot, stage_near
from routes import capture, distance, fight, shoot_at, target_of, use_target, walk_to
from upgrades import charger, enter, leave, take_staff

RIFT_CENTER = [262.636, -8.5344, 200.8124]


def equip_rifle(client):
    state = client.wait(lambda s: s["firing"]["ready"], seconds=8)
    if state["player"]["weapon"] != "weapon.m14_upgraded_zm":
        client.input(1, ("cycle_weapon",), label="Switch to the Pack-a-Punched M14")
        client.wait(lambda s: s["player"]["weapon"] == "weapon.m14_upgraded_zm"
                    and s["firing"]["ready"], seconds=8)


def rituals(client):
    client.wait(lambda s: s["quest"]["stage"] == "PlaceStaffs")
    equip_rifle(client)
    for index, volume in enumerate(("pf2277_auto7", "pf2277_auto2", "pf2277_auto3", "pf2277_auto5")):
        stage_near(client, target_of(client.state(), volume), f"footprint {index}", radii=(0.5, 1))
        fight(client, f"Fill footprint chest {index}", lambda s: s["chests"]["complete"][index],
              radius=3)
    state = client.state()
    box = min((t for t in state["targets"] if t["target"]["kind"] == "challenge_box"),
              key=lambda t: distance(state["player"]["feet"], t["position"]))
    stage_near(client, box, "challenge reward", focus=True)
    for _ in range(4):
        if "One Inch Punch" in client.state()["interaction"]["prompt"]:
            break
        client.input(1, ("buildable",))
        client.input(1)
    if "One Inch Punch" not in client.state()["interaction"]["prompt"]:
        raise ValidationFailure("Missing One Inch Punch reward")
    state = use_target(client, box, "Take One Inch Punch")
    if not state["fists"]["unlocked"]:
        raise ValidationFailure("One Inch Punch was not unlocked")
    bunker = target_of(state, "trigger_oneinchpunch_bunker_table")
    church = target_of(state, "trigger_oneinchpunch_church_birdbath")
    for stage, target in enumerate((bunker, church, church, bunker, bunker), 1):
        stage_near(client, target, "G-Strike tablet", focus=True, radii=(1.1, 1.4, 1.7))
        state = use_target(client, target, "Advance the tablet ritual")
        if state["tablet"]["stage"] != (1, 2, 4, 5, 7)[stage - 1]:
            raise ValidationFailure(f"Unexpected tablet stage {state['tablet']}")
        if stage in (2, 4):
            site = "church" if stage == 2 else "bunker"
            volume = target_of(state, f"oneinchpunch_{site}_volume")
            stage_near(client, volume, site, radii=(1, 2, 4))
            fight(client, f"Charge the {site} tablet", lambda s: s["tablet"]["stage"] in (3, 6),
                  melee=True)
            client.input(245, label="Wait for the tablet reward")
    return {"g_strike": capture(client, "g-strike")}


def placements(client):
    client.wait(lambda s: s["quest"]["stage"] == "PlaceStaffs")
    for index, robot in ((1, 2), (2, 0), (3, 1), (0, None)):
        take_staff(client, index)
        target = target_of(client.state(), "quest_pedestal", index)
        x, y, z = target["position"]
        aim = [x, y + 0.6, z]
        if robot is not None:
            # Shoot the hatch with the other weapon, then switch back inside.
            equip_rifle(client)
            state = enter_robot(client, robot)
            client.wait(lambda s: s["firing"]["ready"], seconds=8)
            take_staff(client, index)
            walk_to(client, aim, tolerance=1.4)
        else:
            stage_near(client, target, "fifth pedestal", view=aim, focus=True)
        placed = use_target(client, target, "Place the upgraded staff", aim=aim)
        # The last staff returns automatically once all four have been accepted.
        returned = robot is None and placed["quest"]["stage"] == "BreakSeal"
        if not returned and ("Fire", "Ice", "Wind", "Lightning")[index] not in placed["quest"]["placed"]:
            raise ValidationFailure("Pedestal did not retain the upgraded staff")
        if placed["player"]["weapon"] != "weapon.m14_upgraded_zm":
            raise ValidationFailure("Placing the staff did not return the upgraded M14")
        if robot is not None:
            exit_robot(client, state)
    client.wait(lambda s: s["quest"]["stage"] == "BreakSeal" and not s["quest"]["placed"])


def rain_fire(client):
    client.wait(lambda s: s["quest"]["stage"] == "BreakSeal" and not s["quest"]["placed"])
    seal = target_of(client.state(), "fire_link_damage")["position"]
    # Find an accessible throw position on the Generator 5 side before starting the timer.
    stage_near(client, {"position": [-70.7, 5, -15.65]}, "Generator 5", radii=(1, 2, 4))
    feet = client.state()["player"]["feet"]
    feet[1] += 0.05
    # The pass already under way when the staffs return can still be a solo pass.
    client.wait(lambda s: not any(s["robots"]["passes"]), seconds=140)
    state = enter_robot(client, 0)
    if not all(state["robots"]["passes"]):
        raise ValidationFailure("Odin entered without the other two robots")
    button = target_of(state, "strike_button", 0)
    walk_to(client, button["position"], tolerance=2.15)
    client.input(120, aim=button["position"])
    client.wait(lambda s: s["interaction"]["target"] == button["entity"])
    # Hold use as we back into the evacuation tubes. The 25 s window includes
    # the eight-second exit and more than ten seconds for the first shell.
    client.send([{"op": "input", "ticks": n, "held": held, "aim": button["position"]}
                 for n, held in ((1, ["interact"]), (1, ["backward"]), (135, ["backward", "interact"]))],
                label="Authorize the strike and evacuate Odin")
    landed = client.wait(lambda s: s["robots"]["evacuations"] > state["robots"]["evacuations"],
                         seconds=14)
    if not landed["quest"]["authorized"]:
        raise ValidationFailure("Odin did not authorize the G-Strike before evacuation")
    staging = client.send({"op": "teleport", "feet": feet}, label="Stage at the throwing position", wait=False)
    # High arc, with the beacon's native upward impulse and allowance for its first bounce.
    span = distance(feet, seal)
    pitch = math.acos((span - 2) / 45) - 0.02
    aim = [seal[0], feet[1] + 1.62 + span * math.tan(pitch), seal[2]]
    yaw = math.atan2(feet[0] - seal[0], feet[2] - seal[2])
    turn = abs((yaw - landed["player"]["yaw"] + math.pi) % math.tau - math.pi)
    prime = max(94, math.ceil(turn * 120 / math.pi))
    client.send([{"op": "input", "ticks": n, "held": held, "aim": aim}
                 for n, held in ((prime, ["tactical"]), (3, []))],
                label="Throw G-Strike at the sealed pit")
    if client.receipt(staging["request"]["id"])["phase"] != "executed":
        raise ValidationFailure("Could not reach the throwing position")
    client.wait(lambda s: s["encounter"]["seal"])
    client.input(1, ("drone",), label="Send Maxis through the broken seal")
    client.wait(lambda s: s["encounter"]["drone"])
    state = fight(client, "Defeat the Panzer wave", lambda s: s["quest"]["stage"] == "RecoverDrone",
                  radius=40)
    return {"panzer": state["encounter"]}


def recover(client):
    client.wait(lambda s: s["quest"]["stage"] == "RecoverDrone")
    deadline = client.state()["control"]["simulation_seconds"] + 1200
    while client.state()["control"]["simulation_seconds"] < deadline:
        state = client.state()
        if any(t["target"]["kind"] == "drone_pickup" for t in state["targets"]):
            target = target_of(state, "drone_pickup")
            stage_near(client, target, "Maxis Drone", focus=True, radii=(0.4, 0.8))
            state = use_target(client, target, "Recover the pilot's Maxis Drone")
            if "equip_dieseldrone_zm" not in state["buildables"]["owned"]:
                raise ValidationFailure("The recovered drone was not returned to the player")
            return
        if not state["blood"]:
            state = fight(client, "Earn Zombie Blood", lambda s: s["blood"] or s["blood_pickups"], blood=True)
            if not state["blood"]:
                stage_near(client, {"position": state["blood_pickups"][0]}, "Zombie Blood", radii=(0.5, 1))
                if not client.state()["blood"]:
                    continue
            stage_near(client, {"position": [20.025, 3.52, -11.96]}, "watch the excavation sky")
        elif state.get("pilot"):
            pilot = next(e for e in state["enemies"] if e["entity"] == state["pilot"])
            stage_near(client, pilot, "pilot", radii=(3, 6, 10), bullet_view=True, view=pilot["aim"])
            shoot_at(client, pilot["entity"], head=bool(pilot["head"]), shots=10, label="Kill the visible pilot")
        elif plane := next((p for p in state["planes"] if p["quest"]), None):
            shoot_at(client, plane["entity"], shots=3, label="Shoot down the Zombie Blood plane")
        else:
            client.input(30)
    raise ValidationFailure("Maxis Drone recovery timed out")


def fists(client):
    client.wait(lambda s: s["quest"]["stage"] == "UpgradeFists")
    stage_near(client, target_of(client.state(), "quest_pedestal", 0), "bottom of excavation")
    state = fight(client, "Punch glowing zombies", lambda s: s["fist_reward"] or s["fists"]["upgraded"],
                  melee=True)
    # Probe only within the small tablet trigger. A floor probe may otherwise
    # settle beside a blocking zombie, too far away to collect the upgrade.
    for attempt in range(8):
        if not state["fist_reward"]:
            return
        x, y, z = state["fist_reward"]
        if not attempt:
            stage_near(client, {"position": [x, y, z]}, "draw zombies aside",
                       radii=(10, 12, 8), elevation=(-2, 4))
            client.input(500)
        else:
            # Some survivors stay beside the pickup even after the horde moves.
            nearby = [e for e in state["enemies"] if e["life"] == "ActorAlive"
                      and e["head"] and math.dist(e["position"], state["fist_reward"]) < 1.7]
            if nearby:
                enemy = nearby[0]
                shoot_at(client, enemy["entity"], shots=8, head=True, label="Clear the fist reward")
            else:
                client.input(30)
        for dx, dz in ((0, 0), (0.28, 0), (-0.28, 0), (0, 0.24), (0, -0.24)):
            receipt = client.send({"op": "teleport", "feet": [x + dx, y - 1.18, z + dz]},
                                  label="Collect fists reward", allow_rejection=True)
            if receipt["phase"] == "executed":
                client.input(12)
                break
        state = client.state()
    if state["fist_reward"]:
        raise ValidationFailure("Could not reach the fists reward")


def insert_staffs(client):
    client.wait(lambda s: s["quest"]["stage"] == "Finale" and s["fists"]["upgraded"]
                and all(s["staffs"]["charged"]))
    for index in range(4):
        take_staff(client, index)
        enter(client, index)
        charger(client, index)
        if index < 3:
            leave(client, index)


def rift(client):
    client.wait(lambda s: s["finale"]["active"] and all(s["staffs"]["inserted"]))
    stage_near(client, {"position": RIFT_CENTER}, "Crazy Place center", radii=(1, 1.5))
    fight(client, "Open the rift with 100 souls", lambda s: s["finale"]["open"] and s["finale"]["souls"] == 100)


def ending(client):
    state = client.wait(lambda s: s["finale"]["open"] and s["finale"]["souls"] == 100)
    if not 0.5 <= distance(state["player"]["feet"], RIFT_CENTER) <= 2:
        stage_near(client, {"position": RIFT_CENTER}, "open rift", radii=(1, 1.5))
    portal = capture(client, "final-rift")
    client.input(1, ("drone",), label="Send the recovered Maxis Drone through the rift")
    # Maxis finishes speaking in real time, even during accelerated matches.
    client.wait(lambda s: s["finale"]["drone"], seconds=60, realtime=True)
    client.input(125, aim=RIFT_CENTER)
    client.wait(lambda s: "enter the final portal" in s["interaction"]["prompt"])
    client.input(1, ("interact",), aim=RIFT_CENTER, label="Enter the final portal")
    state = client.wait(lambda s: s["game_state"] == "GameOver" and s.get("cinematic", {}).get("complete"),
                        seconds=300, realtime=True)
    return {"portal": portal, "ending": state["cinematic"]}


_STEPS = {
    "rituals": rituals,
    "placements": placements,
    "seal": rain_fire,
    "recovery": recover,
    "fists": fists,
    "finale": insert_staffs,
    "rift": rift,
    "ending": ending,
}
FINALE_STAGES = tuple(_STEPS)


def finale(client, start_at="rituals"):
    """Play from the selected late quest stage through natural ending playback."""
    result = {}
    for name in FINALE_STAGES[FINALE_STAGES.index(start_at):]:
        result.update(_STEPS[name](client) or {})
    return result
