"""Assisted pose review. Isolate one rig and orbit its real head and chest joints."""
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


def _outfitted(state, owner):
    pose = _rig(state, owner)
    return pose and (pose["crew"] == "Signalman" or pose["custom_attachments"])


def _forward(state, owner):
    # Local +Y points forward. The actor can turn its head independently
    # from the shoulder line even in a stationary pose.
    x, y, z, w = next(piece["rotation"] for piece in state["crew"]
                      if piece["owner"] == owner and piece["socket"] == "j_head")
    return math.atan2(2 * (x*y - w*z), 2 * (y*z + w*x))


def _orbit(client, state, owner):
    pose = _rig(state, owner)
    role = pose["crew"]
    azimuth = _forward(state, owner)
    photos = {}
    for name, angle, radius in (
            ("front", 0, 1.09),
            ("quarter", 32, 1.04),
            ("profile", 85, 1.13),
            ("rear", 154, 1.23)):
        theta = azimuth + math.radians(angle)
        # Keep the crosshair beside the face and crown below the debug bar.
        x, y, z = pose["head"]
        point = [x + .275 * math.cos(theta), y + .083, z - .275 * math.sin(theta)]
        feet = [x + radius * math.sin(theta), .065, z + radius * math.cos(theta)]
        aimed = _face(client, feet, point)
        placed = _rig(aimed, owner)
        _require(_outfitted(aimed, owner) and placed["crew"] == role,
                 f"Lost {role} or its clothing while orbiting {name}")
        _require(distance(placed["position"], pose["position"]) < .06,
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
        _stage(client, [])
        # The intro title fades over five seconds and the tally finishes
        # sliding to the corner at six. Advance the ordinary fixed-tick clock.
        client.input(405, label="Wait for the round tally to settle")
        # Keep the gameplay selector untouched. Each successive target has
        # a new ID, which samples the same role assignment as a normal wave.
        for _ in range(24):
            _face(client, ANCHOR, FRONT)
            owner, = _stage(client, [FRONT])
            ready = client.wait(lambda s: _rig(s, owner) is not None, seconds=18)
            role = _rig(ready, owner)["crew"]
            if role in roles and role not in pictures:
                ready = client.wait(lambda s: _outfitted(s, owner), seconds=30)
                pictures[role] = _orbit(client, ready, owner)
            if set(pictures) == roles:
                return report
        raise ValidationFailure(f"Could not stage {roles - set(pictures)}")
    finally:
        (client.report / "crew-portraits.json").write_text(json.dumps(report, indent=2))
        client.send(dict(op="range", targets=[], close=True), label="Restore ordinary waves")
