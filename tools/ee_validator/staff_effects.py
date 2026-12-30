"""Real staff shots against isolated, rigged Origins zombies, with live FX and captures."""
import json
import math
from pathlib import Path

from client import ValidationFailure
from range_tests import (_events, _inputs, _lanes, _outcome, _plan, _prepare, _require,
                         _source, _stage)
from routes import capture
from weapons import Blocked, _read, _roster


STAFF = "weapon/zmb_staff/fx_zmb_staff_"
ELEMENTS = ("fire", "ice", "lightning", "wind")
JOINTS = {
    "fire": {"j_spinelower": "env/fire/fx_fire_zombie_torso", "j_head": "env/fire/fx_fire_zombie_md"},
    "ice": {"j_spine4": STAFF + "ice_trail_bolt"},
    "lightning": {"j_spineupper": STAFF + "elec_ug_impact_hit_torso"},
}
FIELDS = {"wind": "air_ug_impact_miss", "ice": "ice_ug_impact_hit",
          "lightning": "elec_ug_impact_miss", "fire": "fire_ug_impact_exp_loop"}


def _cases(root, guns):
    cases = []
    for row in _plan(_roster("origins"), guns, _read(root / "source-weapons.json")):
        if row["test"] != "effect" or not row["weapon"].startswith("weapon.staff_"):
            continue
        source = _source(row, guns[row["weapon"]])
        payload = guns[source]
        level = row.get("charge", 0)
        element = payload["category"]
        cases.append(dict(row, element=element, source=source, level=level,
                          name=f"staff-{element}-{level}", impact=payload["mechanics"]["projectile_effect"]))
    expected = {(element, level) for element in ELEMENTS for level in range(4)}
    _require(len(cases) == len(expected) and {(r["element"], r["level"]) for r in cases} == expected,
             "Installed staff roster does not provide all four base, upgrade and charge levels")
    return sorted(cases, key=lambda r: (ELEMENTS.index(r["element"]), r["level"]))


def _frame(state, row, prior):
    target = row["target"]
    fx = state["staff_effects"]
    actor = next((a for a in state["enemies"] if a["entity"] == target), {})
    effects = next((t for t in fx["targets"] if t["target"] == target), {})
    fields = [f for f in fx["fields"] if f["owner"] == row["owner"] and f["weapon"] == row["source"]]
    emitters = [e for e in fx["emitters"] if e["id"] not in prior and not e["stopped"]
                and e["target"] in (None, target)]
    return dict(tick=state["control"]["tick"], status=effects, visible=actor.get("visible"),
                action=actor.get("action"), position=actor.get("position"), fields=fields,
                emitters=emitters, body=next((r for r in state["ragdolls"] if r["owner"] == target), None))


def _draws(frame):
    return [e for e in frame["emitters"] if e["particles"] and e["draws"] and e["max_width"] > 0]


def _reaction(frame, row):
    """Identify the physical actor or field that produced geometry on this tick."""
    status = frame["status"]
    draws = _draws(frame)
    element = row["element"]
    if element == "wind":
        if row["level"] < 2:
            return next((("cone", e["id"]) for e in draws if e["name"] == row["impact"]
                         and frame["action"] == "Death"), None)
        field = status.get("wind")
        if field is not None and any(f["id"] == field for f in frame["fields"]):
            return next((("vortex", e["id"]) for e in draws if e["following"] == field
                         and e["name"] == STAFF + FIELDS["wind"]), None)
        return None
    if element == "fire" and status.get("disintegrated") and frame["visible"] is False:
        return next((("disintegrated", e["id"]) for e in draws
                     if e["name"].startswith(STAFF + "fire_ug_impact")), None)
    timer = {"fire": "burning", "ice": "frozen", "lightning": "electrical"}[element]
    if status.get(timer, 0) <= 0:
        return None
    if element in ("ice", "fire"):
        amount, frozen = status["surface"][:2]
        if amount <= 0 or frozen != int(element == "ice"):
            return None
    ids = []
    for socket, name in JOINTS[element].items():
        match = next((d for d in draws if d["target"] == row["target"] and d["name"] == name
                      and d["socket"] == socket), None)
        if not match:
            return None
        _require(len(match["scale"]) == 3 and all(math.isclose(s, 1, abs_tol=0.001) for s in match["scale"]),
                 f"{socket} attached FX inherited an incorrect scale {match['scale']}")
        ids.append(match["id"])
    return (timer, *ids)


def _field(frame, row):
    ids = {f["id"] for f in frame["fields"]}
    name = STAFF + FIELDS[row["element"]]
    # The fire bolt impact runs its own timed loop. Other fields own a following emitter.
    return bool(ids) and any(d["name"] == name and (d["following"] in ids or row["element"] == "fire")
                             for d in _draws(frame))


def _advanced(first, second, ids):
    age = {e["id"]: e["elapsed_ms"] for e in first["emitters"]}
    current = {e["id"]: e["elapsed_ms"] for e in second["emitters"]}
    return second["tick"] - first["tick"] >= 3 and all(
        k in age and k in current and current[k] > age[k] for k in ids)


def _exercise(client, row, guns, lane):
    gun, payload = guns[row["weapon"]], guns[row["source"]]
    # A travelling lightning field needs room to discharge twice before it passes the target.
    point = lane["rear"] or lane["front"]
    before, targets = _prepare(client, row, lane, [point])
    actor, player = targets[0], before["player"]
    row.update(target=actor["entity"], owner=player["entity"], initial=actor, captures={},
               samples={}, trace=[])
    if "staff_effects" not in before:
        raise Blocked("The running build does not expose staff_effects")
    prior = {e["id"] for e in before["staff_effects"]["emitters"]}
    commands = _inputs(row, gun, payload, player, actor, 0)[:-1]
    row["commands"] = commands
    speed = int(before["speed"])
    if speed != 1:
        client.send(dict(op="speed", value=1), label="Observe staff impact in real time")
    try:
        release = client.send(commands, label=f"Fire {row['name']} at zombie {row['target']}")
        released = release["after"]["firing"]
        _require(released["shots"] == before["firing"]["shots"] + 1, "Expected a single staff discharge")
        spent = before["firing"]["magazine"] - released["magazine"]
        _require(spent == (1, 1, 3, 6)[row["level"]], f"Unexpected charge cost of {spent}")
        row.update(release_tick=release["after"]["tick"], spent=spent)
        samples = row["samples"]
        witnessed = {}

        def observe(state):
            frame = _frame(state, row, prior)
            events = _events(before, state, targets)
            row["events"] = events
            if not row["trace"] or frame["tick"] - row["trace"][-1]["tick"] >= 12:
                row["trace"].append(frame)
            key = _reaction(frame, row)
            if key and "sustained" not in samples:
                first = witnessed.setdefault(key, frame)
                if _advanced(first, frame, key[1:]):
                    samples.update(first=first, sustained=frame)
                    row["reaction"] = key[0]
                    row["captures"]["reaction"] = capture(client, row["name"])
            if row["level"] >= 2 and "field" not in samples and _field(frame, row):
                samples["field"] = frame
            if (row["element"] == "ice" and "shatter" not in samples
                    and frame["status"].get("shattered") and not frame["visible"]
                    and any(e["name"] == STAFF + "ice_exp" for e in _draws(frame))):
                samples["shatter"] = frame
                row["captures"]["shatter"] = capture(client, row["name"] + "-shatter")
            return (any(e["kind"] == "kill" for e in events) and "sustained" in samples
                    and (row["level"] < 2 or "field" in samples)
                    and (row["element"] != "ice" or "shatter" in samples)
                    or frame["tick"] - row["release_tick"] >= 360)

        after = client.wait(observe, seconds=8)
        if not row["captures"]:
            row["captures"]["after"] = capture(client, row["name"] + "-after")
        hits = _outcome(actor, row["events"], after, row["source"], row["owner"])
        _require(hits and hits[-1]["lethal"] and all(h["category"] == row["element"] for h in hits),
                 "No matching lethal elemental damage on the staged zombie")
        _require("sustained" in samples, "No two matching target reaction frames with active particle draws")
        _require(row["level"] < 2 or "field" in samples, "Charged field had no matching visible effect")
        _require(row["element"] != "ice" or "shatter" in samples, "Missing shatter geometry on frozen death")
    finally:
        if speed != 1:
            client.send(dict(op="speed", value=speed), label="Restore range speed")


def validate(client, map_name, assets):
    if map_name != "origins":
        raise ValidationFailure("The staff range requires Origins")
    root = Path(assets)
    guns = {g["id"]: g for g in _read(root / "weapons.json")["weapons"]}
    rows = _cases(root, guns)
    for row in rows:
        row.update(status="blocked", error="Not reached")
    report = dict(map=map_name, session=client.session, cases=rows, closed=False,
                  assisted=["god", "loadout", "stationary live range targets", "frozen round"],
                  unverified=["pixel-level visual fidelity", "moving AI", "cooperative play"])
    path = client.report / "staff-effects.json"
    path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    try:
        client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
        _stage(client, [])
        lane = _lanes(client, client.wait(lambda s: s["player"]["grounded"], seconds=10)["player"])
        report["lane"] = {k: v for k, v in lane.items() if k != "long"}
        with (client.report / "staff-effects.jsonl").open("w", encoding="utf-8") as progress:
            for row in rows:
                row.pop("error")
                try:
                    _exercise(client, row, guns, lane)
                    row["status"] = "passed"
                except (KeyError, Blocked) as error:
                    row.update(status="blocked", error=f"{type(error).__name__}: {error}")
                except ValidationFailure as error:
                    row.update(status="failed", error=str(error))
                progress.write(json.dumps(row) + "\n")
                progress.flush()
                if row["status"] != "passed":
                    control = client.state()["control"]
                    if control["failure"] or control["aborted"] or control["paused"]:
                        break
    finally:
        try:
            _stage(client, [])
        except (OSError, KeyError, ValidationFailure) as error:
            report["drain_error"] = str(error)
        try:
            end = client.send(dict(op="range", targets=[], close=True), label="Close staff range")
            report["closed"] = end["after"].get("closed") is True
        except (OSError, KeyError, ValidationFailure) as error:
            report["cleanup_error"] = str(error)
        counts = {k: sum(r["status"] == k for r in rows) for k in ("passed", "failed", "blocked")}
        report["counts"] = counts
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    if counts["passed"] != len(rows) or not report["closed"] or "drain_error" in report:
        raise ValidationFailure(f"Staff effect checks {counts}, closed={report['closed']}. See {path}")
    return dict(counts=counts, report=path.name, closed=True, unverified=report["unverified"])
