"""Assisted costume review. Isolate one rig and orbit its real head and chest joints."""
import json
import math
import os

from client import ValidationFailure
from dead_air_armory import _face
from dead_air_crew import _samples
from dead_air_range import ANCHOR, FRONT
from range_tests import _require, _stage
from routes import capture, distance


def _rig(state, owner):
    return next((s for s in _samples(state) if s["owner"] == owner), None)


def _forward(state, owner):
    # The actor's chest has local +Y forward, +X up. Use the sampled chest
    # frame rather than guessing the yaw of the particular idle stance.
    x, y, z, w = next(piece["rotation"] for piece in state["crew"]
                      if piece["owner"] == owner and piece["socket"] == "j_spine4")
    return math.atan2(2 * (x*y - w*z), 2 * (y*z + w*x))


def _orbit(client, state, owner):
    costume = _rig(state, owner)
    role = costume["crew"]
    azimuth = _forward(state, owner)
    photos = {}
    for name, angle, radius, head_weight in (
            ("front", 0, 1.12, .51),
            ("quarter", 32, .81, .64),
            ("profile", 85, .94, .59),
            ("rear", 154, 1.12, .34)):
        theta = azimuth + math.radians(angle)
        point = [neck * head_weight + chest * (1. - head_weight)
                 for neck, chest in zip(costume["head"], costume["chest"])]
        feet = [point[0] + radius * math.sin(theta), .065,
                point[2] + radius * math.cos(theta)]
        aimed = _face(client, feet, point)
        placed = _rig(aimed, owner)
        _require(placed and placed["crew"] == role, f"Lost {role} while orbiting {name}")
        _require(distance(placed["position"], costume["position"]) < .06,
                 f"Frozen pose moved during {role} turntable")
        _require(distance(aimed["player"]["feet"], feet) < .14,
                 f"Obstructed {role} {name} photo position")
        photos[name] = dict(angle=angle, eye=aimed["player"]["eye"], pose=placed,
                            **capture(client, f"crew-{role.lower()}-{name}"))
    return photos


def validate(client):
    state = client.state()
    roles = {"Diver", "Rigger", "Signalman"}
    choose = os.environ.get("DEAD_AIR_REVIEW_ROLE", "all").strip().title()
    if choose != "All":
        _require(choose in roles, f"Unknown crew role {choose}")
        roles = {choose}
    _require(state.get("map") == "deadair" and "crew" in state, "Needs Station 09 dev-tools")
    client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
    pictures = {}
    report = dict(assists=["isolated range", "frozen rounds", "frozen enemies",
                           "player teleport", "target spawn", "god"], photos=pictures)
    try:
        # Keep the gameplay selector untouched. Each successive target has
        # a new ID, which samples the same role assignment as a normal wave.
        for _ in range(24):
            _face(client, ANCHOR, FRONT)
            owner, = _stage(client, [FRONT])
            ready = client.wait(lambda s: _rig(s, owner) is not None, seconds=18)
            role = _rig(ready, owner)["crew"]
            if role in roles and role not in pictures:
                pictures[role] = _orbit(client, ready, owner)
            if set(pictures) == roles:
                return report
        raise ValidationFailure(f"Could not stage {roles - set(pictures)}")
    finally:
        (client.report / "crew-portraits.json").write_text(json.dumps(report, indent=2))
        client.send(dict(op="range", targets=[], close=True), label="Restore ordinary waves")
