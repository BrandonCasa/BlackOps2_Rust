"""Assisted four-slot lineup on the deck. Placeholders must never pass as skinned originals."""
import json
import os

from dead_air_armory import _face
from range_tests import _require, _stage
from routes import capture


ROSTER = ("Mara Venn", "Ellis Pike", "Kit Beaumont", "Dr. June Park")
SUITS = ("mara", "ellis", "kit", "june")


def _check(cast, only=None):
    _require(only is None or only in SUITS, f"Unknown survivor {only!r}")
    _require(tuple(cast["names"]) == ROSTER, "Incorrect station roster")
    slots = sorted(cast["costumes"], key=lambda c: c["slot"])
    _require([c["slot"] for c in slots] == list(range(4)), "Expected four distinct survivors")
    for suit, pose in zip(SUITS, slots, strict=True):
        if only is not None and only != suit:
            continue
        source = (pose.get("asset") or "").replace("\\", "/")
        _require(source.startswith("embedded://") and source.endswith(f"/maps/dead_air/cast/{suit}.glb"),
                 f"Missing original skinned outfit for {suit}")
        _require(pose["visible"] == pose["surfaces"] > 0 and pose["joints"] >= 20,
                 f"Unbound or invisible {suit} skin: {pose}")
        _require(cast["visible_source_surfaces"][pose["slot"]] == 0,
                 f"Original render surfaces showing through {suit}")


def validate(client):
    state = client.state()
    _require(state.get("map") == "deadair" and "cast" in state, "Needs Station 09 dev-tools")
    only = os.environ.get("DEAD_AIR_REVIEW_CAST")
    _require(only is None or only in SUITS, f"Unknown survivor {only!r}")
    report = dict(assisted=["staged roster", "frozen waves", "teleport", "god"], photos={},
                  review_only=only, required_suits=[only] if only else list(SUITS))
    client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
    try:
        _stage(client, [])
        _face(client, [0., .04, 14.], [0., 1.01, 9.])
        ready = client.wait(lambda s: len(s["cast"]["costumes"]) == 4 and
                            all(c["visible"] or not c["asset"] for c in s["cast"]["costumes"]),
                            seconds=30)
        # Render all material permutations in the lineup first. The ECS
        # visibility flag alone can precede GPU pipeline readiness.
        settled = ready["control"]["simulation_seconds"] + 4.
        ready = client.wait(lambda s: s["control"]["simulation_seconds"] >= settled,
                            seconds=10)
        _check(ready["cast"], only)
        report["cast"] = ready["cast"]
        report["photos"]["all"] = capture(client, "cast-lineup")
        for i, suit in enumerate(SUITS):
            if only is not None and only != suit:
                continue
            x = (i - 1.5) * 1.4
            _face(client, [x + .27, .04, 10.16], [x, 1.36, 9.])
            report["photos"][suit] = capture(client, f"cast-{suit}")
            _face(client, [x - .51, .04, 11.32], [x, .95, 9.])
            report["photos"][suit + "_full"] = capture(client, f"cast-{suit}-full")
            _face(client, [x + .35, .04, 7.44], [x, 1.21, 9.])
            report["photos"][suit + "_back"] = capture(client, f"cast-{suit}-back")
    finally:
        (client.report / "cast.json").write_text(json.dumps(report, indent=2), encoding="utf8")
        client.send(dict(op="range", targets=[], close=True), label="Restore ordinary waves")
    return report
