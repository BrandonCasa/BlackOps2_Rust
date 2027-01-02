"""Watch the first wave approach and attack with the normal AI and clip clocks."""
import math

from client import ValidationFailure
from routes import capture, distance


def _relative(head, spine):
    # Inverse(spine) * head, in Bevy's xyzw order. Moving a static model
    # or rotating the whole enemy to face the camera cannot pass this check.
    x, y, z, w = spine
    a, b, c, d = head
    return (w*a - x*d - y*c + z*b, w*b - y*d - z*a + x*c,
            w*c - z*d - x*b + y*a, w*d + x*a + y*b + z*c)


def _samples(state):
    poses = {}
    for part in state["crew"]:
        if not part["visible"]:
            continue
        socket = part["socket"]
        pieces = poses.setdefault(part["owner"], {})
        if socket not in ("j_head", "j_spine4") or socket in pieces:
            raise ValidationFailure(f"Unexpected or duplicate skeletal joint: {part}")
        pieces[socket] = part
    for enemy in state["enemies"]:
        owner = enemy["entity"]
        if (enemy["life"] != "ActorAlive" or not enemy["skeletal_ready"]
                or not enemy["emerged"] or not enemy["visible"]):
            continue
        pieces = poses.get(owner, {})
        if len(pieces) != 2:
            continue  # Both skins must have entered the scene.
        head, spine = pieces["j_head"], pieces["j_spine4"]
        if head["crew"] != spine["crew"] or head["crew"] not in ("Diver", "Signalman", "Rigger"):
            raise ValidationFailure(f"Mismatched Station 09 role on {owner}: {pieces}")
        for part in pieces.values():
            if (not 0.99 < math.hypot(*part["rotation"]) < 1.01
                    or not math.dist(part["position"], enemy["position"]) < 2.0):
                raise ValidationFailure(f"Invalid socket transform on {owner}: {part}")
        if not 0.10 < math.dist(head["position"], spine["position"]) < 0.65:
            raise ValidationFailure(f"Head and chest are not attached to the same skeleton: {pieces}")
        yield {
            "owner": owner, "crew": head["crew"], "action": enemy["action"],
            "tick": state["control"]["tick"], "position": enemy["position"],
            "distance": distance(enemy["position"], state["player"]["feet"]),
            "head": head["position"], "chest": spine["position"],
            "custom_attachments": any(p.get("attachment", False) for p in pieces.values()),
            "relative_rotation": _relative(head["rotation"], spine["rotation"]),
        }


def _face(client, state, sample):
    eye = state["player"]["eye"]
    x, _, z = sample["position"]
    yaw = math.atan2(eye[0] - x, eye[2] - z)
    turn = math.remainder(yaw - state["player"]["yaw"], math.tau)
    # The validator slews by at most 1.5 degrees per tick.
    ticks = math.ceil(abs(math.degrees(turn)) / 1.5) + 15
    client.send({"op": "input", "ticks": ticks, "aim_entity": sample["owner"],
                 "aim_offset": [0., 0.36, 0.]}, label=f"Frame approaching {sample['crew']}")


def validate(client):
    state = client.state()
    if state.get("map") != "deadair" or state["speed"] != 1 or "crew" not in state:
        raise ValidationFailure("Crew validation needs the Dead Air dev-tools build at --speed 1")
    start_tick = state["control"]["tick"]
    client.send({"op": "assist", "god": True, "ammo": False, "doors": False,
                 "points": state["round"]["points"]}, label="Survive the first wave without firing")
    seen, first, walked, attacked = {}, {}, {}, {}
    nearest = None

    def observe(state, phase):
        nonlocal nearest
        if not state["control"]["god"] or state["control"]["paused"]:
            raise ValidationFailure("Expected uninterrupted play with player protection")
        candidates = []
        for sample in _samples(state):
            owner = sample["owner"]
            if seen.setdefault(owner, sample["crew"]) != sample["crew"]:
                raise ValidationFailure(f"Role changed while tracking zombie {owner}")
            if sample["action"] in ("Walk", "Run", "Sprint"):
                group = walked
            elif sample["action"] == "Attack":
                group = attacked
            else:
                continue
            start = first.setdefault((owner, sample["action"]), sample)
            dot = sum(a*b for a, b in zip(start["relative_rotation"], sample["relative_rotation"]))
            angle = math.degrees(2 * math.acos(min(1., abs(dot))))
            travel = distance(start["position"], sample["position"])
            if (sample["tick"] - start["tick"] >= 4 and angle > 2.
                    and (group is attacked or travel > 0.15)):
                group.setdefault(owner, {"start": start, "end": sample,
                                         "head_turn_deg": angle, "travel_m": travel})
            if owner in walked and group is phase and owner in phase:
                candidates.append(sample)
        nearest = min(candidates, key=lambda s: s["distance"], default=None)
        return nearest is not None and nearest["distance"] <= (6.0 if phase is walked else 2.5)

    approach = client.wait(lambda s: observe(s, walked), seconds=120)
    _face(client, approach, nearest)
    walking_frame = capture(client, "crew-approach")
    melee = client.wait(lambda s: observe(s, attacked), seconds=90)
    attacker = nearest
    _face(client, melee, attacker)
    # The turn can span the end of a short swipe. Wait for the same actor to
    # resume attacking, without freezing, teleporting or replacing the wave.
    client.wait(lambda s: any(p["owner"] == attacker["owner"] and p["action"] == "Attack"
                              for p in _samples(s)), seconds=20)
    attacking_frame = capture(client, "crew-attack")
    return {"assists": ["god"], "crew_seen": seen, "tracked_owner": attacker["owner"],
            "approach_ticks": approach["control"]["tick"] - start_tick,
            "melee_ticks": melee["control"]["tick"] - start_tick,
            "spawning": melee["spawning"],
            "locomotion": walked[attacker["owner"]], "attack": attacked[attacker["owner"]],
            "captures": [walking_frame, attacking_frame]}
