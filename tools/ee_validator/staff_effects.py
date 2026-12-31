"""Real staff shots against isolated, rigged Origins zombies, with live FX and captures."""
import json
import math
from itertools import chain
from pathlib import Path

import staff_flight
from client import ValidationFailure
from range_tests import (_events, _inputs, _lanes, _outcome, _plan, _prepare, _require,
                         _source, _stage)
from routes import capture
from weapons import Blocked, _read, _roster


STAFF = "weapon/zmb_staff/fx_zmb_staff_"
ASH = "staff/fire_body_ash"
FIRE_LOOP = "wpn_firestaff_grenade_loop"
ASH_RETRIES = 4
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
                emitters=emitters, fire_voices=fx.get("fire_voices", []),
                body=next((r for r in state["ragdolls"] if r["owner"] == target), None))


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
                     if e["name"] == ASH and e["target"] == row["target"]), None)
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


def _mature(row, frame):
    """Confirm the same target reaction after the slower layers switch on."""
    if not (first := row["samples"].get("sustained")):
        return False
    original = _reaction(first, row)
    if not original or original != _reaction(frame, row):
        return False
    current = {f["id"] for f in frame["fields"]}
    if not any(f["id"] in current for f in first["fields"]):
        return False
    age = 1000 if row["element"] == "wind" else 550
    return _field(frame, row) and any(e["id"] in original[1:] and e["elapsed_ms"] >= age
                                     for e in _draws(frame))


class FireProof:
    """Follow each charged bolt through its separate field, voice and delayed burst."""
    def __init__(self, row):
        self.row = row
        self.fields = {}
        self.impacts = {}
        self.voices = {}
        self.heard = set()
        self.ash = set()
        self.bursts = {}
        self.drawn = set()
        self.disintegrated = False
        self.peak = 0

    def observe(self, frame):
        samples = self.row["samples"]
        target = self.row["target"]
        self.disintegrated |= bool(frame["status"].get("disintegrated"))
        for field in frame["fields"]:
            key, voice = field["id"], field["loop_voice"]
            self.fields.setdefault(key, field["position"])
            self.impacts.setdefault(key, frame["tick"] - round(60 * (5 - field["remaining"])))
            if voice is not None:
                _require(self.voices.setdefault(key, voice) == voice, "Fire field restarted its loop")
        active = {v["id"]: v for v in frame["fire_voices"] if v["accepted"] and v["looping"]}
        for voice in active.values():
            if voice["alias"] == FIRE_LOOP and voice["source"] in self.fields:
                _require(self.voices.get(voice["source"]) == voice["id"],
                         "Fire field owns an extra loop")
        audible = 0
        for key, voice in self.voices.items():
            if voice not in active:
                continue
            playing = active[voice]
            _require(playing["source"] == key and playing["alias"] == FIRE_LOOP,
                     "Fire loop detached from its owning field")
            self.heard.add(key)
            audible += 1
        self.peak = max(self.peak, audible)
        if audible >= 2:
            samples.setdefault("overlap", frame)
        for e in frame["emitters"]:
            if e["name"] == ASH and e["target"] == target:
                self.ash.add(e["id"])
                _require(len(self.ash) == 1, "Disintegration restarted the victim's ash burst")
            if e["name"] == STAFF + "fire_ug_impact_exp" and e["position"] is not None:
                if e["id"] not in self.bursts:
                    # A projectile field is offset from the collision by one
                    # inch. Do not count two explosions at one field for a
                    # different projectile that never detonates.
                    near = sorted((math.dist(p, e["position"]), key)
                                  for key, p in self.fields.items()
                                  if math.dist(p, e["position"]) <= 0.1)
                    if not near:
                        continue
                    key = next((key for _, key in near if key not in self.bursts.values()), None)
                    _require(key is not None, "Fire field detonated twice")
                    age = (frame["tick"] - self.impacts[key]) / 60 - e["elapsed_ms"] / 1000
                    _require(abs(age - 5) <= 0.5, f"Fire field detonated at {age:.2f}s, expected 5s")
                    self.bursts[e["id"]] = key
                if e["draws"] and e["particles"] and e["max_width"] > 0:
                    self.drawn.add(e["id"])
                    samples.setdefault("detonation", frame)
        if any(e["name"] == ASH and e["target"] == target for e in _draws(frame)):
            samples.setdefault("ash", frame)

    def drained(self, frame):
        # Allow the last smoke sprites to age out. The delayed explosion leaves
        # a longer-lived scorch mark, which is a separate, non-looping effect.
        alive = any(v["id"] in self.voices.values() or
                    (v["alias"] == FIRE_LOOP and v["source"] in self.fields) or
                    v["alias"] == "wpn_firestaff_proj_loop" or
                    (v["alias"] == "zmb_fire_loop" and v["source"] == self.row["target"])
                    for v in frame["fire_voices"])
        lingering = any(e["name"] in (ASH, STAFF + FIELDS["fire"], STAFF + "fire_ug_trail_bolt_charge")
                        for e in frame["emitters"])
        return (not frame["fields"] and not alive and not lingering
                and len(self.drawn) == self.row["level"])

    def verify(self, frame):
        level, samples = self.row["level"], self.row["samples"]
        self.row["fire_proof"] = dict(ash=sorted(self.ash), fields=self.fields, voices=self.voices,
                                      accepted=sorted(self.heard), overlapping=self.peak,
                                      detonations=self.bursts, drawn=sorted(self.drawn),
                                      disintegrated=self.disintegrated)
        if self.disintegrated or self.ash:
            _require(level > 0 and self.disintegrated and len(self.ash) == 1 and "ash" in samples,
                     "Disintegration needs one visible victim-bound ash burst")
        if level < 2:
            _require(not self.fields and not self.voices and not self.bursts,
                     "Uncharged Fire shot produced a lingering charged field")
            return
        _require(len(self.fields) == level and len(set(self.voices.values())) == level,
                 "Each charged Fire projectile must start a separate field and loop")
        _require(self.heard == set(self.fields) and self.peak >= 2,
                 "The Fire fields did not produce overlapping accepted loops")
        _require(len(self.bursts) == level and len(self.drawn) == level and "detonation" in samples,
                 "A charged Fire field lost its delayed detonation")
        _require(self.drained(frame), "Expired Fire field, voice or looping emitter survived cleanup")
        samples["drained"] = frame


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
    if row["element"] == "fire" and "fire_voices" not in before["staff_effects"]:
        raise Blocked("The running build does not expose Fire voice ownership")
    prior = {e["id"] for e in before["staff_effects"]["emitters"]}
    commands = _inputs(row, gun, payload, player, actor, 0)[:-1]
    row["commands"] = commands
    speed = int(before["speed"])
    if speed != 1:
        client.send(dict(op="speed", value=1), label="Observe staff impact in real time")
    try:
        if row.get("medium"):
            release = staff_flight.shoot(client, row, commands, before, payload)
        else:
            release = client.send(commands, label=f"Fire {row['name']} at zombie {row['target']}")
        released = release["after"]["firing"]
        _require(released["shots"] == before["firing"]["shots"] + 1, "Expected a single staff discharge")
        spent = before["firing"]["magazine"] - released["magazine"]
        _require(spent == (1, 1, 3, 6)[row["level"]], f"Unexpected charge cost of {spent}")
        row.update(release_tick=release["after"]["tick"], spent=spent)
        samples = row["samples"]
        witnessed = {}
        fire = FireProof(row) if row["element"] == "fire" else None
        late = row["level"] >= 2 and row["element"] in ("wind", "lightning")

        def observe(state):
            frame = _frame(state, row, prior)
            if fire:
                fire.observe(frame)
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
            if late and "active" not in samples and _mature(row, frame):
                samples["active"] = frame
                row["captures"]["active"] = capture(client, row["name"] + "-active")
            if (row["element"] == "ice" and "shatter" not in samples
                    and frame["status"].get("shattered") and not frame["visible"]
                    and any(e["name"] == STAFF + "ice_exp" for e in _draws(frame))):
                samples["shatter"] = frame
                row["captures"]["shatter"] = capture(client, row["name"] + "-shatter")
            return (any(e["kind"] == "kill" for e in events) and "sustained" in samples
                    and (row["level"] < 2 or "field" in samples)
                    and (not late or "active" in samples)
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
        _require(not late or "active" in samples, "Field or victim reaction disappeared before its later layers")
        _require(row["element"] != "ice" or "shatter" in samples, "Missing shatter geometry on frozen death")
        if fire:
            frame = _frame(after, row, prior)
            if row["level"] >= 2:
                def finish(state):
                    nonlocal frame
                    frame = _frame(state, row, prior)
                    fire.observe(frame)
                    for kind in ("ash", "overlap", "detonation"):
                        if kind in samples and kind not in row["captures"]:
                            row["captures"][kind] = capture(client, row["name"] + "-" + kind)
                    return fire.drained(frame) or frame["tick"] - row["release_tick"] >= 840

                client.wait(finish, seconds=16)
            fire.verify(frame)
    finally:
        if speed != 1:
            client.send(dict(op="speed", value=speed), label="Restore range speed")


def _ash_result(rows, trials):
    # The base weapon can ignite but cannot disintegrate a victim.
    eligible = [r for r in rows if r["element"] == "fire" and r["level"] > 0] + trials
    verified = [r["name"] for r in eligible if r["status"] == "passed"
                and r.get("fire_proof", {}).get("disintegrated")]
    failed = sum(r["status"] == "failed" for r in eligible)
    blocked = sum(r["status"] == "blocked" for r in eligible)
    return dict(status=("failed" if failed else "blocked" if blocked else
                        "verified" if verified else "inconclusive"),
                shots=sum("release_tick" in r for r in eligible), extra_attempts=len(trials),
                burning=sum(r["status"] == "passed" for r in eligible) - len(verified),
                failed=failed, blocked=blocked, verified=verified)


def _shots(rows, trials):
    # Take the recipe before the range populates it with the first victim's
    # state. Every retry must start with a fresh, ordinary upgraded shot.
    recipe = next(r.copy() for r in rows if r["element"] == "fire" and r["level"] == 1)
    for row in rows:
        yield row
        if row["element"] == "fire" and row["level"] == 3:
            for number in range(1, ASH_RETRIES + 1):
                if _ash_result(rows, trials)["status"] != "inconclusive":
                    break
                trial = dict(recipe, name=f"staff-fire-1-ash-{number}")
                trials.append(trial)
                yield trial


def validate(client, map_name, assets):
    if map_name != "origins":
        raise ValidationFailure("The staff range requires Origins")
    root = Path(assets)
    guns = {g["id"]: g for g in _read(root / "weapons.json")["weapons"]}
    rows = _cases(root, guns)
    medium = [dict(r, medium=True, name=r["name"] + "-medium", status="blocked", error="Not reached")
              for r in rows if r["level"] == 2 and r["element"] in ("wind", "lightning")]
    for row in rows:
        row.update(status="blocked", error="Not reached")
    report = dict(map=map_name, session=client.session, cases=rows, ash_trials=[], medium_cases=[], closed=False,
                  assisted=["god", "loadout", "stationary live range targets", "frozen round"],
                  unverified=["pixel-level visual fidelity", "moving AI", "cooperative play"])
    path = client.report / "staff-effects.json"
    path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    try:
        client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
        _stage(client, [])
        player = client.wait(lambda s: s["player"]["grounded"], seconds=10)["player"]
        lane = _lanes(client, player)
        report["lane"] = {k: v for k, v in lane.items() if k != "long"}
        extra = report["medium_lane"] = staff_flight.supported_lane(client, player)
        if extra:
            report["medium_cases"] = medium
            report["assisted"].append("Paused single-step flight on supported medium-range lane")
        else:
            report["unverified"].append("No clear medium-range lane at 6.25–6.75 m")
        with (client.report / "staff-effects.jsonl").open("w", encoding="utf-8") as progress:
            for row in chain(_shots(rows, report["ash_trials"]), report["medium_cases"]):
                row.pop("error")
                try:
                    _exercise(client, row, guns, extra if row.get("medium") else lane)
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
        ash = report["ash_probe"] = _ash_result(rows, report["ash_trials"])
        medium_counts = report["medium_counts"] = {
            k: sum(r["status"] == k for r in report["medium_cases"]) for k in counts}
        if ash["status"] == "inconclusive":
            report["unverified"].append(f"No disintegration in {ash['shots']} ordinary upgraded Fire shots")
        report["counts"] = counts
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    if (counts["passed"] != len(rows) or ash["failed"] or ash["blocked"]
            or medium_counts["failed"] or medium_counts["blocked"]
            or not report["closed"] or "drain_error" in report):
        raise ValidationFailure(f"Staff checks {counts}, medium {medium_counts}, ash {ash}. See {path}")
    return dict(counts=counts, ash_probe=ash, medium_counts=medium_counts, report=path.name,
                closed=True, unverified=report["unverified"])
