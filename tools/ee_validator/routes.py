"""Watchable route functions. Every step inspects the actual game state."""
import math
import json
import struct
import time
from client import ValidationFailure
import subprocess
import sys
from pathlib import Path


def distance(a, b):
    return math.hypot(a[0] - b[0], a[2] - b[2])


def capture(client, name):
    receipt = client.send({"op": "capture", "name": name}, label=f"Capture: {name}")
    path = client.report / f"{name}.png"
    # Executed means the complete file is already in the report directory.
    try:
        data = path.read_bytes()
    except OSError as exc:
        raise ValidationFailure(f"Cannot read capture {path}: {exc}") from exc
    end_chunk = b"\0\0\0\0IEND" + bytes.fromhex("ae426082")
    if len(data) < 64 or not data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR") or not data.endswith(end_chunk):
        raise ValidationFailure(f"Missing PNG signature or end chunk: {path}")
    width, height = struct.unpack(">II", data[16:24])
    if not width or not height or (width, height) != (receipt["after"]["width"], receipt["after"]["height"]):
        raise ValidationFailure("Capture dimensions disagree with game receipt")
    return {"path": str(path), "width": width, "height": height}


def walk_to(client, point, tolerance=0.8, seconds=30, *, on_tank=False, through_portal=False):
    state = client.state()
    trips = state["portals"]["trips"] if through_portal else None
    local = point if on_tank else None
    tank = state.get("tank") if on_tank else None
    if on_tank:
        point = tank_point(tank, local)
    remaining = distance(state["player"]["feet"], point)
    if remaining <= tolerance and not through_portal:
        return
    deadline = state["control"]["simulation_seconds"] + seconds
    target = [point[0], state["player"]["eye"][1], point[2]]
    feet = state["player"]["feet"]
    yaw = math.atan2(feet[0] - point[0], feet[2] - point[2])
    turn = abs((yaw - state["player"]["yaw"] + math.pi) % math.tau - math.pi)
    if turn > math.radians(10):
        aiming = {"aim_entity": tank["entity"],
                  "aim_offset": [local[0], local[1] + state["player"]["eye"][1] - feet[1], local[2]]} if on_tank else {"aim": target}
        client.send({"op":"input","ticks":math.ceil(turn / (math.pi / 2) * 60),
                     "held":[],"look":[0,0],**aiming}, label="Face walking destination")
    pending = client.send({"op": "input", "ticks": 1800, "held": ["forward"],
                           "aim": None if on_tank else target, "aim_entity": tank["entity"] if on_tank else None,
                           "aim_offset": [local[0], local[1] + state["player"]["eye"][1] - feet[1], local[2]] if on_tank else None,
                           "look": [0, 0], "arrival_radius": tolerance},
                          wait=False, label=f"Walk continuously to {point}")
    command = pending["request"]["id"]
    progress_at = None
    best = remaining
    try:
        while True:
            state = client.state()
            control = state["control"]
            if control["failure"] or control["aborted"]:
                raise ValidationFailure(control["failure"] or "Run aborted")
            if through_portal and state["portals"]["trips"] > trips:
                return
            feet = state["player"]["feet"]
            if on_tank:
                point = tank_point(state["tank"], local)
            remaining = distance(feet, point)
            if control["active"] is None and not control["queued"]:
                if client.receipt(command)["phase"] == "executed":
                    if through_portal:
                        client.wait(lambda s: s["portals"]["trips"] > trips, seconds=5)
                        return
                    state = client.wait(lambda s: math.hypot(s["player"]["velocity"][0],
                                                            s["player"]["velocity"][2]) < 0.05,
                                        seconds=3)
                    feet = state["player"]["feet"]
                    if on_tank:
                        point = tank_point(state["tank"], local)
                    remaining = distance(feet, point)
                    if remaining > tolerance + 0.2:
                        raise ValidationFailure(f"Walking stopped before arrival near {feet}; target {point}")
                    return
            now = control["simulation_seconds"]
            if progress_at is None:
                progress_at = now
            if now >= deadline:
                raise ValidationFailure(f"Walking route deadline: {point}")
            if remaining < best - 0.15:
                best, progress_at = remaining, now
            elif now - progress_at > 2:
                raise ValidationFailure(f"Walking route is blocked near {feet}; target {point}")
            time.sleep(0.05)
    finally:
        if not state["control"]["failure"] and not state["control"]["aborted"]:
            if client.receipt(command)["phase"] == "accepted":
                client.send({"op": "cancel", "command": command}, label="Release walking input")


def shoot_at(client, entity, *, shots=4, head=False, label="Fire equipped weapon at its native cadence"):
    state = client.state()
    firing = state["firing"]
    if not firing["magazine"] and firing["ready"]:
        client.input(1, ("reload",), label="Reload the empty equipped weapon")
    if not firing["ready"] or not firing["magazine"]:
        state = client.wait(lambda s: s["firing"]["ready"] and s["firing"]["magazine"] > 0,
                            seconds=10)
        firing = state["firing"]
    observed = next((e for e in state["enemies"] + state.get("robot_feet", []) + state.get("planes", [])
                     if e["entity"] == entity), None)
    if observed is None:
        return
    target = observed.get("head") if head else observed.get("aim", observed.get("position"))
    if target is None:
        raise ValidationFailure("The requested visible head target has no hit volume")
    eye = state["player"]["eye"]
    yaw = math.atan2(eye[0] - target[0], eye[2] - target[2])
    pitch = math.atan2(target[1] - eye[1], distance(eye, target))
    turn = max(abs((yaw - state["player"]["yaw"] + math.pi) % math.tau - math.pi),
               abs(pitch - state["player"]["pitch"]))
    aiming = {"op": "input", "aim_entity": entity, "look": [0, 0]}
    if head:
        aiming["aim_offset"] = observed["head_offset"]
    steps = []
    track = 1
    if "robot" in observed:
        clock = state["robots"]["passes"][observed["robot"]]["clock"]
        track = math.ceil((36.95 - clock) * 60)
    steps.append({**aiming, "ticks": max(track, math.ceil(turn / (math.pi / 2) * 60),
                                        math.ceil(firing["aim_seconds"] * 60) + 1), "held": ["aim"]})
    count = min(shots, firing["magazine"])
    interval = max(2, math.ceil(firing["interval"] * 60))
    if firing["automatic"]:
        steps.append({**aiming, "ticks": interval * count, "held": ["aim", "fire"]})
    else:
        for _ in range(count):
            steps.extend([{**aiming, "ticks": 1, "held": ["aim", "fire"]},
                          {**aiming, "ticks": interval - 1, "held": ["aim"]}])
    steps.append({**aiming, "ticks": 1, "held": []})
    client.send(steps, label=label)


def fight(client, label, done, *, melee=False, blood=False, radius=7):
    """Stay in the objective volume and let the normal round owner supply enemies."""
    from preparation import stage_near

    state = client.state()
    home = state["player"]["feet"]
    return_home = False
    wave = state["quest"]["stage"] == "PanzerEncounter"
    tracked = None
    last_kill = state["control"]["simulation_seconds"]
    last_progress = last_kill
    deadline = last_kill + 900
    while not done(state):
        now = state["control"]["simulation_seconds"]
        if now >= deadline or now - last_kill > 120:
            raise ValidationFailure(f"{label} stalled in round {state['round']['number']}")
        kills = state["evidence"]["kills"]
        center = state["player"]["position"]
        if blood:
            client.send({"op": "powerup_choice", "id": "powerup.zombie_blood"}, allow_rejection=True)
        elif melee and state["quest"]["stage"] == "UpgradeFists":
            spawn = min((p for p in state["spawn_candidates"] if p["zone"] == "zone.ug_bottom_zone"),
                        key=lambda p: math.dist(center, p["position"]), default=None)
            if spawn:
                client.send({"op": "spawn_choice", "candidate": spawn["candidate"]},
                            allow_rejection=True)
        enemy = min((e for e in state["enemies"] if e["life"] == "ActorAlive" and e["visible"]
                     and e["head"] and e["emerged"] and (not wave or e["definition"] == "enemy.panzer")),
                    default=None, key=lambda e: math.dist(e["position"], center))
        span = math.dist(enemy["position"], center) if enemy else math.inf
        target = (enemy["entity"], enemy["health"]) if enemy else None
        if tracked != target:
            tracked, last_progress = target, now
        if enemy and now - last_progress > (8 if wave else 20):
            last_progress = now
            view = enemy["head"] if radius >= 2 else enemy["aim"]
            try:
                stage_near(client, enemy, "a clear shot", radii=(1.5, 3, 5, 8, 12),
                           elevation=(-1, 4), view=view, bullet_view=True)
                return_home = not wave and not blood
            except ValidationFailure as error:
                if not str(error).startswith("No clear supporting floor"):
                    raise
        elif enemy and span > 38.608 and enemy["zone"] and now - last_kill > 6:
            away = [2 * a - b for a, b in zip(center, enemy["position"])]
            client.input(120, aim=away, label="Look away for distant zombie relocation")
        elif not enemy or span > (2.5 if melee else radius) and now - last_kill < 20:
            client.input(45, label=label)
        elif melee and span <= 2.5:
            show_punch = state["quest"]["stage"] == "UpgradeFists" and not (client.report / "one-inch-punch.png").exists()
            client.send([{"op": "input", "aim_entity": enemy["entity"], "ticks": n, "held": held}
                         for n, held in ((55, []), (1, ["melee"]), (8 if show_punch else 30, []))], label=label)
            if show_punch:
                capture(client, "one-inch-punch")
        else:
            if state["firing"]["magazine"] < 5:
                client.send({"op": "assist", "god": True, "points": state["round"]["points"],
                             "ammo": True, "doors": False})
            shoot_at(client, enemy["entity"], shots=1 if radius < 2 else 8, head=radius >= 2, label=label)
        state = client.state()
        if state["evidence"]["kills"] > kills:
            last_kill = state["control"]["simulation_seconds"]
            if return_home:
                x, y, z = home
                receipt = client.send({"op": "teleport", "feet": [x, y + 0.08, z]},
                                      label="Return to the objective", allow_rejection=True)
                if receipt["phase"] == "rejected":
                    stage_near(client, {"position": home}, "the objective", radii=(0.4, 0.9),
                               heights=(0.1, 0.4), elevation=(-0.6, 0.6))
                return_home = False
                state = client.state()
    return state


def foundation(client):
    results = {}
    client.send({"op": "assist", "god": True, "points": 100000, "ammo": True, "doors": False}, label="Foundation: assistance enabled")
    client.input(120, label="Watch match settle")
    state = client.state()
    shovels = [t for t in state["targets"] if t["target"]["kind"] == "shovel"]
    if not shovels or state["player"]["shovel"]:
        raise ValidationFailure("Foundation requires an unowned, ordinary shovel")
    shovel = min(shovels, key=lambda t: distance(t["position"], state["player"]["feet"]))
    target = shovel["position"]
    feet = state["player"]["feet"]
    delta = [feet[0] - target[0], 0, feet[2] - target[2]]
    length = math.hypot(delta[0], delta[2]) or 1
    approach = [target[0] + delta[0] / length * 0.65, feet[1], target[2] + delta[2] / length * 0.65]
    walk_to(client, approach)
    aim = [target[0], target[1] + 0.8128, target[2]]
    client.input(120, aim=aim, label="Foundation: inspect shovel")
    state = client.state()
    if state["interaction"]["target"] != shovel["entity"]:
        raise ValidationFailure("The shovel is not the focused interaction")
    accepted = state["interaction"]["accepted"]
    client.input(30, ("interact",), aim=aim, label="Foundation: collect shovel through interaction")
    state = client.state()
    if not state["player"]["shovel"] or state["interaction"]["accepted"] <= accepted:
        raise ValidationFailure("Shovel ownership changed without an accepted interaction")
    client.input(1)
    results["interaction"] = capture(client, "foundation-shovel")
    state = client.wait(lambda s: any(e["emerged"] and e["life"] == "ActorAlive" for e in s["enemies"]), seconds=60)
    target = min((e for e in state["enemies"] if e["emerged"] and e["life"] == "ActorAlive"), key=lambda e: distance(e["position"], state["player"]["feet"]))
    enemy = target["entity"]
    before_kills = state["evidence"]["kills"]
    before_sequence = state["evidence"]["sequence"]
    deadline = state["control"]["simulation_seconds"] + 60
    killed = False
    while client.state()["control"]["simulation_seconds"] < deadline:
        shoot_at(client, enemy, label="Foundation: aim and fire at the equipped weapon's native cadence")
        state = client.state()
        events = [e for e in state["evidence"]["events"] if e["sequence"] > before_sequence]
        if any(e["kind"] == "kill" and e["data"]["target"] == enemy for e in events):
            if not any(e["kind"] == "hit" and e["data"]["target"] == enemy for e in events):
                raise ValidationFailure("A kill without a correlated gameplay hit is not proof")
            killed = True
            break
        client.send({"op": "assist", "god": True, "points": state["round"]["points"], "ammo": True, "doors": False})
    if not killed:
        raise ValidationFailure(f"Could not kill native actor {enemy} through weapon fire")
    if state["evidence"]["kills"] <= before_kills:
        raise ValidationFailure("Combat kill counter did not advance")
    results["combat"] = capture(client, "foundation-combat")

    client.send({"op": "pause"}, label="Foundation: pause")
    paused = client.wait(lambda s: s["game_state"] == "Paused")
    tick = paused["control"]["tick"]
    time.sleep(0.3)
    if client.state()["control"]["tick"] != tick:
        raise ValidationFailure("Simulation advanced while paused")
    client.send({"op": "step"}, label="Foundation: one ordinary simulation tick")
    stepped = client.wait(lambda s: s["game_state"] == "Paused")
    if stepped["control"]["tick"] != tick + 1:
        raise ValidationFailure("Step did not advance exactly one fixed tick")
    if not math.isclose(stepped["physics_seconds"] - paused["physics_seconds"], 1 / 60, abs_tol=1e-7):
        raise ValidationFailure(f"Step did not include exactly one timestep of physics: delta={stepped['physics_seconds'] - paused['physics_seconds']}")
    results["simulation_step"] = {"ticks": stepped["control"]["tick"] - tick,
                                  "physics_seconds": stepped["physics_seconds"] - paused["physics_seconds"]}
    client.send({"op": "resume"}, label="Foundation: resume")
    client.wait(lambda s: s["game_state"] == "Playing")
    pending = client.send({"op": "input", "ticks": 1200, "held": ["fire"], "look": [0, 0], "aim": None, "aim_entity": None}, wait=False)
    client.send({"op": "cancel", "command": pending["request"]["id"]}, label="Foundation: cancel held fire")
    state = client.state()
    cancelled = client.receipt(pending["request"]["id"])
    if cancelled["phase"] != "cancelled":
        raise ValidationFailure("Cancellation did not produce a cancelled receipt")

    client.beat_stop()
    probe = subprocess.Popen([sys.executable, str(Path(__file__).with_name("run.py")),
                              "--watchdog-probe", "--port", str(client.port)],
                             creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    try:
        client.wait(lambda s: s["control"]["active"] is not None and s["control"]["label"] == "Foundation: terminate this controlling runner", seconds=4, realtime=True)
        probe.terminate()
        probe.wait(timeout=5)
        failed = client.wait(lambda s: s["control"]["failure"] == "Runner heartbeat expired" and s["game_state"] == "Paused", seconds=15, allow_failure=True, realtime=True)
    finally:
        if probe.poll() is None:
            probe.terminate()
            probe.wait(timeout=5)
    if failed["control"]["active"] is not None or failed["control"]["queued"]:
        raise ValidationFailure("Watchdog left queued controls active")
    if not (client.report / "game-failure.json").is_file():
        raise ValidationFailure("Watchdog did not save its own failure state")
    tick = failed["control"]["tick"]
    time.sleep(0.3)
    if client.state()["control"]["tick"] != tick:
        raise ValidationFailure("Watchdog did not freeze gameplay")
    client.beat_start()
    client.send({"op": "resume"}, allow_failure=True, label="Foundation: explicit watchdog recovery")
    client.wait(lambda s: s["game_state"] == "Playing")
    client.input(180, label="Foundation passed: inspect scene")
    results["watchdog"] = "Controlling Python runner terminated; game independently cancelled, recorded, and paused"
    results["final_state"] = client.state()
    return results


def target_of(state, kind, value=None):
    matches = [t for t in state["targets"] if t["target"]["kind"] == kind
               and (value is None or t["target"].get("value") == value)]
    if len(matches) != 1:
        raise ValidationFailure(f"Expected one {kind} target {value}; found {len(matches)}")
    return matches[0]


def use_target(client, target, label, *, aim=None):
    aim = target["position"] if aim is None else aim
    before = client.state()
    if before["interaction"]["target"] != target["entity"]:
        client.input(120, aim=aim, label=label)
        before = client.state()
    if before["interaction"]["target"] != target["entity"]:
        raise ValidationFailure(f"{label}: target is not focused; {before['interaction']}")
    client.input(12, ("interact",), aim=aim, label=label)
    client.input(1)
    after = client.state()
    if after["interaction"]["accepted"] <= before["interaction"]["accepted"]:
        raise ValidationFailure(f"{label}: interaction was not accepted; {after['interaction']}")
    return after


def tank_point(tank, local):
    """Authored route points follow the current tank pose, including turns."""
    x, y, z, w = tank["rotation"]
    a, b, c = local
    tx, ty, tz = 2 * (y*c-z*b), 2 * (z*a-x*c), 2 * (x*b-y*a)
    rotated = [a+w*tx+y*tz-z*ty, b+w*ty+z*tx-x*tz, c+w*tz+x*ty-y*tx]
    return [p+d for p, d in zip(tank["position"], rotated)]


def activate_generator(client, generator, capture_name):
    target = target_of(client.state(), "generator", generator)
    if client.state()["firing"]["magazine"] < 7:
        client.input(1, ("reload",), label="Reload before starting capture")
        client.input(210)
    x, y, z = target["position"]
    state = use_target(client, target, "Purchase generator activation", aim=[x, y + 1.6256, z])
    if state["generators"]["sites"][generator]["state"] != "Capturing":
        raise ValidationFailure("Generator interaction did not begin capture")
    sequence = state["evidence"]["sequence"]
    defenders = set()
    deadline = state["control"]["simulation_seconds"] + 30
    while True:
        state = client.state()
        guards = [e for e in state["enemies"] if e["generator"] == generator]
        defenders.update(e["entity"] for e in guards)
        if state["generators"]["sites"][generator]["state"] == "Active":
            break
        if state["control"]["simulation_seconds"] > deadline:
            raise ValidationFailure("Generator capture deadline exceeded")
        live = [e for e in guards if e["emerged"] and e["life"] == "ActorAlive" and e["head"]]
        if live:
            feet = state["player"]["feet"]
            probes = client.rpc("origins/validator/jump_probes", [
                {"feet": feet, "aim": e["aim"], "view": e["aim"], "velocity": [0, 0, 0],
                 "pose_only": True, "bullet_view": True} for e in live])["results"]
            live = [e for e, probe in zip(live, probes) if probe["view_clear"]]
        if live:
            enemy = min(live, key=lambda e: distance(e["position"], state["player"]["feet"]))
            shoot_at(client, enemy["entity"], shots=4,
                     label="Defend the generator at the equipped rifle's native cadence")
        else:
            client.input(12, label="Hold the generator capture area")
    kills = [e for e in state["evidence"]["events"] if e["sequence"] > sequence
             and e["kind"] == "kill" and e["data"]["target"] in defenders]
    if not kills:
        raise ValidationFailure("Generator powered without a player-attributed defender kill")
    return {"id": generator, "defender_kills": len(kills), "capture": capture(client, capture_name)}


def generators_tank(client):
    results = {}
    client.send({"op": "assist", "god": True, "points": 100000, "ammo": True, "doors": True},
                label="Generator and tank: open routes and replenish equipment")
    # Keep the simulated wait identical across speeds. Scaling by the playback
    # rate spawns extra waves and can exceed the per-command tick limit.
    client.input(120, label="Activate and defend generator one, then ride the tank")
    client.send({"op": "teleport", "feet": [63.0, -9.2, -135.3]},
                label="Stage beside the starting-room M14")
    client.input(12)
    rifle = target_of(client.state(), "wall_weapon", "weapon.m14_zm")
    state = use_target(client, rifle, "Buy the starting-room M14 through its ordinary wall interaction")
    if not any(w["id"] == "weapon.m14_zm" for w in state["player"]["inventory"]):
        raise ValidationFailure("The M14 wall purchase did not grant the weapon")
    client.input(120, label="Equip the purchased rifle before defending the generator")
    generator = "generator.generator_start_bunker"
    client.send({"op": "teleport", "feet": [57.25, -7.3914, -122.9]},
                label="Stage on the floor beside generator one")
    client.input(12)
    results["generator"] = activate_generator(client, generator, "generator-one-powered")
    client.input(180, label="Generator one powered: inspect the scene")

    results["boarding"] = board_tank(client)
    client.input(30, ("crouch",), label="Duck under the church exit before starting the tank")
    if not client.state()["player"]["crouched"]:
        raise ValidationFailure("Could not crouch on the tank")
    target = target_of(client.state(), "trig_use_tank")
    state = use_target(client, target, "Tank: purchase the ordinary trip")
    if state["tank"]["phase"] != "Moving":
        raise ValidationFailure("Tank interaction did not start its route")
    results.update(first_lightning_part(client))
    return results


def board_tank(client):

    state = client.state()
    tank = state["tank"]
    if tank["phase"] != "Ready":
        raise ValidationFailure("Tank must be ready at one of its ordinary stations")
    name = "tank-boarded" if tank["trips"] == 0 else f"tank-boarded-{tank['trips']}"
    if state["player"]["platform"] == tank["entity"]:
        return capture(client, name)
    if tank["trips"] == 0:
        client.send({"op": "teleport", "feet": [3.0, 1.05, 67.0]}, label="Inspect the native church tank placement")
        client.input(120, aim=[11.19886, 2.4, 67.925188])
        capture(client, "tank-placement")
    rear = tank_point(tank, [1.5, 0.35, 4.8])
    if tank["station"] == 1:
        floor = client.rpc("origins/validator/jump_probes", [{"feet": rear, "velocity": [0,0,0],
                           "aim": rear, "include_tank": True}])["results"][0]
        if floor["landed"] in (None, tank["entity"]) or not floor["clear"] or not floor["playable"]:
            raise ValidationFailure("No inspected ground outside the tank's rear boarding lip")
        rear = floor["staging_feet"]
    client.send({"op": "teleport", "feet": rear}, label=f"Stage beside the tank at station {tank['station']}")
    client.input(12)
    walk_to(client, tank_point(tank, [1.5, 0.35, 4.2]), tolerance=0.2)
    boarding = tank_point(tank, [1.5, 1.0, 3.5])
    client.input(120, aim=[boarding[0], client.state()["player"]["eye"][1], boarding[2]],
                 label="Inspect the tank boarding route")
    client.send([
        {"op": "input", "ticks": 14, "held": ["jump"], "look": [0, 0], "aim": None, "aim_entity": None},
        {"op": "input", "ticks": 24, "held": ["forward", "jump"], "look": [0, 0], "aim": None, "aim_entity": None},
    ], label="Jump upward, then move over the rear tank lip")
    client.input(24)
    walk_to(client, tank_point(tank, [0.7, 1.272, 2.1]), tolerance=0.12, seconds=8)
    roof = tank_point(tank, [0.7, 1.81, 1.0])
    aim = [roof[0], client.state()["player"]["eye"][1], roof[2]]
    client.input(120, aim=aim, label="Face the raised tank roof")
    client.send([
        {"op": "input", "ticks": 14, "held": ["jump"], "look": [0, 0]},
        {"op": "input", "ticks": 18, "held": ["forward", "jump"], "aim": aim, "look": [0, 0]},
        {"op": "input", "ticks": 30, "held": [], "look": [0, 0]},
    ], label="Jump normally onto the raised native tank roof")
    walk_to(client, tank_point(tank, [0.0, 2.398, -3.5]), tolerance=0.5, seconds=12)
    state = client.state()
    if state["player"]["platform"] != tank["entity"]:
        raise ValidationFailure("Tank boarding did not establish platform support")
    return capture(client, name)


def walk_lightning_bank(client, point):
    def clear_of_thor(state):
        walking = state["robots"]["passes"][1]
        if not walking or walking["delay"] > 0:
            return True
        # The right foot can descend during the turns leading to the staff.
        # Leave room for its five-metre half-width and the player's hull.
        return all(foot["robot"] != 1 or foot["side"] != 1 or
                   min(math.dist(foot["position"], end) for end in (point, state["player"]["feet"])) > 6
                   for foot in state["robot_feet"])

    for attempt in range(5):
        if point[0] >= 49:
            client.wait(clear_of_thor, seconds=40)
        try:
            walk_to(client, point, tolerance=0.25, seconds=15)
            return
        except ValidationFailure as error:
            if attempt == 4 or not str(error).startswith("Walking route is blocked"):
                raise
            state = client.state()
            if point[0] >= 49 and not clear_of_thor(state):
                continue
            feet = state["player"]["feet"]
            blocker = min((e for e in state["enemies"] if e["life"] == "ActorAlive"
                           and e["visible"] and e["emerged"] and distance(feet, e["position"]) < 2),
                          key=lambda e: math.dist(feet, e["position"]), default=None)
            if blocker is None:
                raise
            shoot_at(client, blocker["entity"], shots=4, label="Clear the narrow bank")


def first_lightning_part(client):
    results = {}
    state = client.state()
    tank = state["tank"]
    if state["tank"]["phase"] != "Moving":
        raise ValidationFailure("The paid tank trip must be moving")
    start = state["tank"]["position"]
    deadline = state["control"]["simulation_seconds"] + 150
    supported = 0
    while state["tank"]["position"][2] > -10:
        if state["control"]["simulation_seconds"] > deadline:
            raise ValidationFailure("Tank did not reach the first lightning jump")
        if state["player"]["platform"] != tank["entity"]:
            raise ValidationFailure("Platform support was lost during the tank ride")
        if state["tank"]["position"][2] < 40 and state["player"]["crouched"]:
            client.input(1, ("jump",), label="Stand up after clearing the church")
            client.input(30)
            if client.state()["player"]["crouched"]:
                raise ValidationFailure("Could not stand up on the open tank deck")
        supported += 1
        client.input(12, aim=[100.0, state["player"]["eye"][1], state["player"]["feet"][2]],
                     label="Ride the tank to the first lightning-part platform")
        state = client.state()
    if distance(start, state["tank"]["position"]) < 50 or supported < 5:
        raise ValidationFailure("The tank ride did not demonstrate sustained platform carry")
    results["ride"] = {"supported_observations": supported}
    results["ride_capture"] = capture(client, "tank-ride")
    walk_to(client, [1.5, 2.36, -6.5], tolerance=0.2, seconds=10, on_tank=True)
    client.input(30, label="Settle on the front deck before timing the jump")
    state = client.state()
    sequence = state["evidence"]["sequence"]
    aim = [44.0, -3.76, -84.8]
    tank = state["tank"]
    takeoff = [32.335, 0, -83.08]
    (client.report / "tank-jump-plan.json").write_text(json.dumps({
        "feet":state["player"]["feet"],"velocity":state["player"]["velocity"],
        "tank":tank["position"],"wait_point":takeoff,"runup_ticks":4,"aim":aim,
    },indent=2))
    client.send([
        {"op": "input", "ticks": 1800, "held": [], "aim": aim, "look": [0, 0],
         "arrival_point": takeoff, "arrival_entity":tank["entity"], "arrival_radius": 0.1},
        {"op": "input", "ticks": 4, "held": ["forward", "sprint"], "aim": aim, "look": [0, 0]},
        {"op": "input", "ticks": 18, "held": ["forward", "sprint", "jump"], "aim": aim, "look": [0, 0]},
        {"op": "input", "ticks": 24, "held": ["forward", "sprint"], "aim": aim, "look": [0, 0]},
        {"op": "input", "ticks": 60, "held": [], "aim": aim, "look": [0, 0]},
    ], label="Jump from the tank to the near staff bank and settle after landing")
    state = client.wait(lambda s: s["player"]["grounded"], seconds=5)
    landings = [e for e in state["evidence"]["events"] if e["sequence"] > sequence
                and e["kind"] == "landing" and e["data"]["owner"] == state["player"]["entity"]]
    if not landings or state["player"]["platform"] == tank["entity"] or distance(state["player"]["feet"], [36.5, -2.0, -88.5]) > 2.0:
        raise ValidationFailure("Lightning jump has no landing away from the tank")
    jumps = [e for e in state["evidence"]["events"] if e["sequence"] > sequence
             and e["kind"] == "jump" and e["data"]["platform"] == tank["entity"]]
    if not jumps:
        raise ValidationFailure("Lightning jump has no native takeoff from the tank")
    # Standing idle clears the sprint toggle.
    for point in ([37,-2.1,-88.5], [37,-2.62,-87.5], [37.5,-2.82,-87.5],
                  [37.5,-3.12,-87], [38,-3.29,-87], [38,-3.84,-85.5],
                  [46,-3.75,-85.5], [46,-3.75,-84.5], [49,-3.79,-84.5],
                  [49,-3.71,-84], [52,-3.53,-84], [52,-3.49,-83.5],
                  [52.5,-3.4,-83.5], [52.5,-3.4,-83], [53,-3.38,-83],
                  [53,-3.54,-82.5], [57,-3.56,-82.5], [57.2,-3.4,-76.949554]):
        walk_lightning_bank(client, point)
    part = "part.elemental_staff_lightning.upper_staff"
    target = target_of(client.state(), "craft_part", part)
    client.input(120, aim=target["position"], label="Inspect the lightning part before pickup")
    capture(client, "lightning-on-bank")
    state = use_target(client, target, "Take the lightning staff part through interaction")
    owned = state["parts"]["pieces"][part]
    if owned["state"] != "owned" or owned["player"] != state["player"]["entity"]:
        raise ValidationFailure("Lightning part was not collected by this player")
    results["lightning_part"] = {"id": part, "jump": jumps[-1]["data"],
                                  "landing": landings[-1]["data"], "capture": capture(client, "lightning-first-part")}
    client.input(180, label="Generator and tank checkpoint passed: inspect the part")
    return results
