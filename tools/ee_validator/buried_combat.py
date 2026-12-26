"""Survive the maze and earn the resonator award without a round or quest override."""
import math

from buried import _clock, _game, _gear, _offset, _place, _ring, _set_device
from routes import shoot_at


STREET = [-15.42, 0.12, -3.4]
RESONATOR = "ZM_DLC3_DEATH_FROM_BELOW"
MAZE = "ZM_DLC3_MAZED_AND_CONFUSED"


def _nearest_lane(run, state, center):
    if not state["round"]["pending"] or not state["spawn_candidates"]:
        return
    site = min(state["spawn_candidates"], key=lambda c: (
        c["zone"] not in state["access"]["occupied"], math.dist(c["position"], center)))
    run.client.send(dict(op="spawn_choice", candidate=site["candidate"]), allow_rejection=True,
                    label="Choose an open entry in this zone")


def _resonator(run):
    parts = {name: run.build(name, take=False) for name in ("subwoofer_zm", "turbine")}
    aim = _offset(STREET, [0, 1, 0], 1)
    attempts = 0
    _gear(run, "ray_gun_upgraded")
    start = last = _clock(run.state())
    credited = 0
    kills = {}
    center = STREET
    while True:
        state = run.state()
        for device in state["devices"]:
            if device["recipe"] == "subwoofer_zm":
                kills[device["entity"]] = device["kills"]
        if RESONATOR in state["achievements"]:
            run.capture("buried_death_from_below")
            return dict(parts=parts, round=state["round"]["number"], devices=kills)
        if state["evidence"]["kills"] != credited:
            last = _clock(state)
            credited = state["evidence"]["kills"]
        run.check(_clock(state) - start < 420, f"Still missing Death From Below, devices {kills}")
        active = {d["recipe"]: d for d in state["devices"] if d["remaining"] > 0}
        if "subwoofer_zm" not in active or "turbine" not in active:
            if "subwoofer_zm" not in active:
                _set_device(run, "subwoofer_zm", STREET, aim, [3.2, 4.5])
            if "turbine" not in active:
                _set_device(run, "turbine", STREET, aim, [4.25, 5.5])
            speaker = next(d for d in run.state()["devices"] if d["recipe"] == "subwoofer_zm")
            center = _offset(speaker["position"], speaker["direction"], 5)
            center[1] += 0.9
            state = _place(run, center, aim=aim)
            last = _clock(state)
        if _clock(state) - last > 22:
            living = [e for e in state["enemies"] if e["life"] == "ActorAlive" and e["visible"]]
            if living:
                target = max(living, key=lambda e: math.dist(center, e["position"]))
                point = target["position"]
                if next(_ring(run, point, point, (3., 2., 4., 1.5)), None):
                    shoot_at(run.client, target["entity"], shots=3, label="Hunt an isolated straggler")
                    _place(run, center, aim=aim)
            last = _clock(state)
            continue
        if state["spawning"]["attempts"] != attempts:
            attempts = state["spawning"]["attempts"]
            _nearest_lane(run, state, center)
        run.client.input(160, aim=aim, label="Keep the group inside the resonator cone")


def _maze(run):
    source = _game(run.state())["fountain"]["impact"]
    state = _place(run, _offset(source, [1, 0, 0], 4.5), aim=source)
    run.check("zone.maze" in state["access"]["occupied"], "Did not enter the maze")
    run.capture("buried_maze_start")
    return state["player"]["feet"]


def combat(run):
    resonator = _resonator(run)
    rounds = []
    maze = False
    home = STREET
    previous = 0
    last = None
    attempts = 0
    while True:
        state = run.state()
        number = state["round"]["number"]
        if MAZE in state["achievements"]:
            run.check(maze and number >= 20, "Mazed and Confused awarded too early")
            return dict(rounds=rounds, resonator=resonator, achievements=state["achievements"],
                        kills=state["evidence"]["kills"])
        if number != previous:
            previous = number
            rounds.append(dict(number=number, tick=state["control"]["tick"], kills=state["evidence"]["kills"]))
            if number >= 19 and not maze:
                home = _maze(run)
                maze = True
                continue
            if number in (5, 10, 15, 20):
                run.capture(f"buried_round_{number}")
        if maze:
            run.check("zone.maze" in state["access"]["occupied"], "Left the maze during survival")
        run.check(number <= 20, "Survived round 20 but did not earn Mazed and Confused")
        now = _clock(state)
        progress = (number, state["round"]["pending"], state["evidence"]["kills"])
        if progress != last:
            last, start, hunt = progress, now, now
        run.check(now - start < 210, f"Survival stalled at {progress}")
        if state["spawning"]["attempts"] != attempts:
            attempts = state["spawning"]["attempts"]
            _nearest_lane(run, state, home)
        eye = state["player"]["eye"]
        alive = [e for e in state["enemies"] if e["life"] == "ActorAlive"]
        if now - hunt > 20 and alive:
            hunt = now
            if maze:
                source = _game(state)["fountain"]["impact"]
                side = (-1 if state["player"]["feet"][0] > source[0] else 1)
                _place(run, _offset(source, [side, 0, 0], 4.5), aim=source)
            else:
                point = min(alive, key=lambda e: math.dist(eye, e["position"]))["position"]
                next(_ring(run, point, point, (3., 1.7, 4.2, 6.)), None)
            continue
        targets = [e for e in alive if e["visible"] and (e["emerged"] or now - start > 5)]
        if targets:
            if not state["firing"]["magazine"] and not state["firing"]["reserve"]:
                run.client.send(dict(op="assist", god=True, ammo=True, doors=False,
                                     points=state["round"]["points"]),
                                label="Refill the exhausted ammunition reserve")
                continue
            target = min(targets, key=lambda e: math.dist(eye, e["position"]))
            shoot_at(run.client, target["entity"], shots=2, label="Fire the upgraded Ray Gun at the nearest attacker")
        else:
            run.client.input(64, label="Wait for the next attacker to emerge")
