"""Repeatable art-review angles at eye level, photographed by the real game."""
import json
import math

from dead_air_armory import _face, power_on
from dead_air_survival import _craft
from range_tests import _require, _stage
from routes import capture, distance

# Feet above the walking surface, optical target in world metres. Use the
# normal lens and player, including postprocessing, to expose scale errors.
ANGLES = (
    ("arrival", [0., .06, 14.], [0., 2.7, 0.]),
    ("turbine", [-6.6, .06, .1], [-11., 2.3, -9.]),
    ("turbine-approach", [-4.15, .06, 8.9], [-11., 2.75, -9.]),
    ("turbine-roof", [-5., .06, 4.7], [-11., 7., -9.]),
    ("turbine-front", [-11., .06, -1.], [-11., 1.95, -9.]),
    ("sonar", [6.6, .06, .1], [11., 2.3, -9.]),
    ("southern-west", [-6.6, .06, -.1], [-11., 2.3, 9.]),
    ("southern-east", [6.6, .06, -.1], [11., 2.3, 9.]),
    ("tower", [4.8, .06, 7.], [0., 3.1, 0.]),
    ("tuning", [-17.15, .06, -8.25], [-19., 1.42, -10.]),
    ("theatre-gate", [-30.65, 2.46, .9], [-33., 4.1, 0.]),
    ("ward-gate", [30.65, -2.34, -.9], [33., -.72, 0.]),
    ("theatre", [-42., 2.46, 6.], [-43., 4.9, -4.]),
    ("ward", [42., -2.34, 6.], [43., .1, -4.]),
    ("stern", [12., .06, 15.], [2., 4.1, 21.]),
)


def validate(client):
    client.send(dict(op="assist", god=True, points=100000, ammo=False, doors=False))
    _stage(client, [])
    shots = {}

    def photo(name, feet, aim):
        _face(client, feet, aim)
        client.input(12, aim=aim, label="Let the temporal history settle")
        state = client.state()
        player = state["player"]
        actual = player["feet"]
        _require(distance(actual, feet) < .5 and abs(actual[1] - feet[1]) < .48,
                 f"{name} was displaced by geometry: {feet} -> {actual}")
        shots[name] = dict(eye=player["eye"], yaw=player["yaw"], pitch=player["pitch"],
                           aim=aim, capture=capture(client, name))

    try:
        for name, feet, aim in ANGLES:
            photo(name, feet, aim)
        power_on(client)
        state = client.state()
        for site in state["frequencies"]["machines"]:
            name = site["id"].removeprefix("perk.").replace("_", "-")
            x, y, z = site["position"]
            ax, _, az = site["button"]
            r = math.hypot(ax-x, az-z)
            nx, nz = (ax-x)/r, (az-z)/r
            for tag, forward, right, height in [
                    ("front", 3.15, 0., 1.22), ("side", 2.6, 1.65, 1.21),
                    ("detail", 1.6, -.38, 1.52)]:
                feet = [x + forward*nx + right*nz, y+.06, z + forward*nz - right*nx]
                photo(f"{name}-{tag}", feet, [x, y+height, z])
        for kind in ("shaker", "lifeline"):
            built = _craft(client, kind)
            x, y, z = built["bench"]["position"]
            photo(f"{kind}-assembled", [x+.55, .06, z+1.66], [x,y,z])
        return dict(assisted=["teleports", "isolated range", "god", "points"], shots=shots)
    finally:
        (client.report / "views.json").write_text(json.dumps(shots, indent=2), encoding="utf8")
        client.send(dict(op="range", targets=[], close=True), label="Close art review")
