"""Assisted Zombies loadouts, exercised through fixed-tick player input over BRP."""
import json
from math import ceil
from pathlib import Path

from client import ValidationFailure

GAMEPLAY = Path(__file__).resolve().parents[2] / "gameplay"
HEAT = {"weapon.jetgun_zm": ("tranzit", "jet"),
        "weapon.slowgun_zm": ("buried", "paralyzer"),
        "weapon.slowgun_upgraded_zm": ("buried", "paralyzer")}


class Blocked(ValidationFailure):
    """Missing required data or telemetry. Never count an unobserved check as a pass."""


def _read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def _roster(map_name):
    """Use the checked-in grant/upgrade data so a broken export can't shrink the run."""
    if map_name == "origins":
        rows = _read(GAMEPLAY / "origins/weapons.json")["weapons"]
        partners = {w.get("dual_weapon") for w in rows}
        return {w["id"]: w["upgraded"] for w in rows
                if w.get("upgraded") and w["id"] not in partners and w["magazine"]
                and w["mechanics"].get("weapon_class") != "turret"}
    rules = _read(GAMEPLAY / map_name / "rules.json")["weapons"]
    return {"weapon." + key: "weapon." + rule["upgrade"] if rule["upgrade"] else None
            for key, rule in rules.items() if rule["upgrade"] or key in ("jetgun_zm", "slipgun_zm")}


def _cases(roster, guns):
    # A mode is reached through its owning gun. Directly granting a left hand,
    # charge payload or shared-ammo alternate creates an impossible loadout.
    cases = []
    for base, upgrade in sorted(roster.items()):
        for weapon in (base, upgrade):
            if not weapon:
                continue
            gun = guns.get(weapon, {})
            mechanics = gun.get("mechanics", {})
            case = dict(primary=weapon, weapon=weapon, base=base, upgraded=weapon != base)
            if mechanics.get("fire", {}).get("mode") == "charge":
                payload = weapon
                for level in (1, 2, 3):
                    cases.append(dict(case, charge=level, payload=payload))
                    payload = guns.get(payload, {}).get("mechanics", {}).get("alternate")
                cases.append(dict(case, weapon="weapon.staff_revive_zm"))
                continue
            cases.append(case)
            if alternate := mechanics.get("alternate"):
                cases.append(dict(case, weapon=alternate))
            for name, attachment in gun.get("attachments", {}).items():
                if alternate := attachment.get("alternate"):
                    cases.append(dict(case, attachment=name, weapon=alternate))
    return cases


def _ticks(seconds):
    return max(1, ceil(60 * seconds - 1e-5))


def _sequence(gun, info, initial, partner=None, charge=None):
    """Each expectation is for the last fixed tick of one continuous button state."""
    mechanics = gun["mechanics"]
    fire = mechanics["fire"]
    mode = fire["mode"]
    capacity = gun["magazine"]
    steps = []
    spent = left = shots = 0
    reserve = initial["reserve"]

    def add(name, ticks, *held, **checks):
        expected = dict(weapon=gun["id"], shots=initial["shots"] + shots,
                        magazine=capacity - spent, left_magazine=capacity - left if partner else None,
                        reserve=reserve, **checks)
        steps.append((name, dict(op="input", ticks=ticks, held=list(held)), expected))

    enter, leave = mechanics["ads_seconds"]
    if partner:
        left = shots = 1
    add("left trigger" if partner else "aim", _ticks(enter), "aim",
        ads=int(mechanics["ads_enabled"] and not partner))
    add("release aim", _ticks(leave), ads=0)
    if gun["id"] in HEAT:
        add("spin or beam", 197 if gun["id"] == "weapon.jetgun_zm" else 120, "fire", ads=0)
        return steps

    interval = float(info.get("fireTime") or 0) or gun["fire_interval"]
    intro = float(info.get("introFireTime") or 0)
    intro_count = int(info.get("introFireLength") or 0)
    bolt = float(info["rechamberTime"]) if info.get("boltAction") == "1" else 0
    cycle = max(1, int(info.get("shotsBeforeRechamber") or 0))
    delay = float(info.get("burstFireDelay") or 0) if mode == "burst" else 0
    if mode == "charge":
        add("start charge", 1, "fire", charge=1)
        for level in range(2, charge + 1):
            add("before charge threshold", 28 if level == 2 else 29, "fire", charge=level - 1)
            add("charge threshold", 1, "fire", charge=level)
        spent = (1, 3, 6)[charge - 1]
        shots += 1
        add("release charge", 1, charge=0, ready=False)
    elif mode in ("automatic", "semi", "burst"):
        spent = 1
        shots += 1
        add("press", 1, "fire", ready=False)
        # Successive automatic and burst shots carry fractional tick time. Check
        # both sides of the first boundary and the end of an intro/rotary cycle.
        first = (intro if intro_count and intro else interval) + (bolt if cycle == 1 else 0)
        if capacity > 1:
            if _ticks(first) > 1:
                add("before next shot", _ticks(first) - 1, "fire", ready=False)
            if mode == "semi":
                add("hold through ready", 1, "fire", ready=True)
                add("release", 1, ready=True)
                spent += 1
                shots += 1
                add("press again", 1, "fire", ready=False)
            else:
                spent += 1
                shots += 1
                add("next shot", 1, "fire", ready=False)
                count = (fire["shots"] if mode == "burst" else
                         min(capacity - 1, max(2, intro_count + 2, cycle + 1)))
                if count > 2:
                    elapsed = sum(intro if i <= intro_count and intro else interval
                                  for i in range(1, count)) + bolt * ((count - 1) // cycle)
                    shots += count - spent
                    spent = count
                    add("end of run", _ticks(elapsed) - _ticks(first), "fire", ready=False)
                if mode == "burst":
                    add("hold after burst", _ticks(interval + delay) + 2, "fire", ready=True)
    else:
        raise Blocked(f"Unsupported trigger {mode}")

    empty = spent == capacity
    if empty:
        add("automatic empty reload", _ticks(float(info.get("lastFireTime") or 0) or interval), ready=False)
    else:
        add("recover", _ticks(max(intro, interval) + bolt + delay) + 1, ready=True)
        add("manual reload", 1, "reload", ready=False)
    if mechanics.get("shell_reload"):
        start = mechanics["reload_start_seconds"]
        if mechanics["reload_start_insert"] <= start:
            spent -= 1
            reserve -= 1
        add("open shell reload", _ticks(start), ready=False)
        duration = spent * _ticks(gun["reload_seconds"]) + _ticks(mechanics["reload_end_seconds"])
        transfer = 0
    else:
        duration = _ticks(mechanics["empty_reload"] if empty else gun["reload_seconds"])
        markers = mechanics.get("reload_transfer_seconds")
        marker = markers[int(empty)] if markers else 0
        transfer = min(_ticks(marker), duration) if marker > 0 else duration
        if partner:
            duration = max(duration, _ticks(partner["reload_seconds"]))
    if not partner and duration > 1:
        if transfer < duration:
            reserve -= spent
            spent = 0
        add("before reload finishes", duration - 1, ready=False)
        duration = 1
    reserve -= spent + left
    spent = left = 0
    # Sample the completion tick itself. A nearby ballistic knife can be
    # recovered on the following movement tick and return a round to reserve.
    add("reload finished", duration, ready=True, ads=0)
    return steps


def _observe(row, name, actual, expected, **details):
    if not isinstance(actual, dict):
        raise Blocked(f"{name} missing firing telemetry")
    if missing := expected.keys() - actual.keys():
        raise Blocked(f"{name} missing firing telemetry {sorted(missing)}")
    values = {key: actual[key] for key in expected}
    row["samples"].append(dict(stage=name, expected=expected, observed=values, **details))
    for key, wanted in expected.items():
        if values[key] != wanted:
            row["errors"].append(f"{name} {key} expected {wanted}, observed {values[key]}")


def _blade_frame(state, row, stage, shots):
    """Require actual geometry even when testing that a fired blade is hidden."""
    firing = state["firing"]
    loaded = stage != "empty"
    if (firing["weapon"] != row["weapon"] or firing["shots"] != shots
            or firing["magazine"] != int(loaded)):
        return False
    blades = state.get("loaded_blades")
    if not isinstance(blades, list):
        raise Blocked("Missing loaded blade telemetry")
    matching = [blade for blade in blades if blade["weapon"] == row["weapon"]]
    frame = dict(tick=state["control"]["tick"], shots=shots, magazine=firing["magazine"], rigs=matching)
    row["blade_frames"][stage] = frame
    return (len(matching) == 1 and matching[0]["meshes"] > 0 and matching[0]["visible"] is loaded
            and sum(bool(blade["visible"]) for blade in blades) == int(loaded))


def _blade_sequence(client, row, steps, before):
    # All input boundaries still run in one batch. At 50x the entire empty
    # interval can fall between rendered frames, so observe these cases at 1x.
    speed = int(before["speed"])
    shots = before["firing"]["shots"]
    row["blade_frames"] = {}
    if speed != 1:
        client.send(dict(op="speed", value=1), label="Observe loaded ballistic knife")
    try:
        client.wait(lambda s: _blade_frame(s, row, "loaded", shots), seconds=10, realtime=True)
        _exercise(client, row, steps, blade_shots=shots + 1)
        client.wait(lambda s: _blade_frame(s, row, "reloaded", shots + 1), seconds=5, realtime=True)
    finally:
        if speed != 1:
            client.send(dict(op="speed", value=speed), label="Restore speed after blade inspection")


def _exercise(client, row, steps, *, blade_shots=None):
    first = client.next_id
    receipt = client.send([step for _, step, _ in steps], label=f"Exercise {row['weapon']}",
                          wait=blade_shots is None)
    if blade_shots is not None:
        hidden = False

        def completed(state):
            nonlocal receipt, hidden
            hidden = hidden or _blade_frame(state, row, "empty", blade_shots)
            receipt = client.receipt(first + len(steps) - 1)
            return receipt["phase"] != "accepted"

        client.wait(completed, seconds=15, realtime=True)
        if not hidden:
            row["errors"].append("No rendered frame hid the blade with an empty magazine")
    # These script clocks continue cooling during receipt reads at high speed.
    hot = client.state() if row["weapon"] in HEAT else None
    samples = [*client.receipts(first, len(steps) - 1), receipt]
    previous = None
    for index, (name, step, expected) in enumerate(steps):
        sample = samples[index]
        after = sample.get("after") or {}
        tick = after.get("tick")
        if sample["phase"] != "executed" or type(tick) is not int:
            raise Blocked(f"{name} lacks an executed fixed-tick receipt")
        if previous is not None and tick - previous != step["ticks"]:
            raise Blocked(f"{name} sampled after {tick - previous} ticks instead of {step['ticks']}")
        previous = tick
        _observe(row, name, after.get("firing"), expected, tick=tick, command=first + index,
                 ticks=step["ticks"], held=step["held"])
    return hot


def _heat(client, row, before, after):
    map_name, key = HEAT[row["weapon"]]
    start = before[map_name][key]
    hot = after[map_name][key]
    client.input(300 if key == "jet" else 60, label=f"Release and cool {key}")
    released = client.state()
    cold = released[map_name][key]
    row["heat"] = dict(before=start, after_trigger=hot, after_release=cold)
    trigger = row["samples"][-1]
    warming, cooling = (17, 1) if key == "jet" else (10, 3)
    idle = trigger["tick"] - trigger["ticks"] - before["control"]["tick"]
    initial = max(0, start["heat"] - cooling * idle / 60)
    peak = initial + warming * trigger["ticks"] / 60
    for phase, state in (("after_trigger", after), ("after_release", released)):
        elapsed = state["control"]["tick"] - trigger["tick"]
        expected = max(0, peak - cooling * elapsed / 60)
        row["heat"][phase + "_expected"] = expected
        if abs(state[map_name][key]["heat"] - expected) > 0.1:
            row["errors"].append(f"{phase} heat expected {expected:.2f}")
    if hot["pulses"] - start["pulses"] < (10 if key == "jet" else 20):
        row["errors"].append("Too few pulses while holding fire")
    if key == "jet":
        if hot["peak_spin"] < 0.99 or cold["firing"] or cold["explosions"] != start["explosions"]:
            row["errors"].append("Jet Gun failed to reach full spin and wind down safely")
    elif cold["active"] or cold["overheated"] or cold["pulses"] != hot["pulses"]:
        row["errors"].append("Paralyzer failed to stop pulsing after release")


def _audio(client, row, aliases, left=(), source_alias=None):
    if not aliases:
        raise Blocked("No shot aliases for this weapon")
    if row.get("partner") and not left:
        raise Blocked("Missing left-hand shot aliases")
    expected = {alias.casefold() for alias in aliases}
    offhand = {alias.casefold() for alias in left}
    # Paired pistols can share an alias. A shared mixer peak cannot prove
    # independent left and right sounds, even when both magazines decremented.
    right = expected - offhand
    row["audio"] = dict(aliases=aliases, left_aliases=left, source_alias=source_alias,
                        shared_alias=bool(left and not right), peaks={})
    if source_alias:
        if source_alias.casefold() not in expected:
            raise ValidationFailure(f"Expected source shot {source_alias} in bindings {aliases}")
        right = {source_alias.casefold()}

    def audible(state):
        firing = state["firing"]
        if firing["weapon"] != row["weapon"] or "peaks" not in firing:
            raise Blocked("Missing per-loadout mixer evidence")
        peaks = {name: peak for name, peak in firing["peaks"].items() if name.casefold() in expected}
        row["audio"]["peaks"] = peaks
        heard = {name.casefold() for name, peak in peaks.items() if peak > 0.001}
        return bool(heard & (right or expected)) and (not offhand or bool(heard & offhand))

    try:
        client.wait(audible, seconds=1.5, realtime=True)
    except Blocked:
        raise
    except ValidationFailure as error:
        raise ValidationFailure(f"Missing shot mixer peak above 0.001 for {aliases}. {error}") from error


def _ammo_key(gun):
    # WeaponDefinition::ammo_key gives revive shots their own reserve even
    # when a staff and its alternate have the same exported ammo group.
    if gun["id"] == "weapon.staff_revive_zm":
        return "ammo.staff_revive"
    return gun.get("ammo_group") or gun["id"]


def _run_case(client, row, guns, sources):
    primary = guns[row["primary"]]
    gun = guns[row["weapon"]]
    partner = guns[gun["dual_weapon"]] if gun.get("dual_weapon") else None
    if not primary.get("presentation") or not gun.get("presentation"):
        raise Blocked("Player weapon presentation missing")
    if row.get("charge") and row.get("payload") not in guns:
        raise Blocked("Staff charge payload missing")
    if row["upgraded"] and guns[row["base"]].get("upgraded") != row["primary"]:
        raise Blocked("Upgrade link missing from installed catalog")
    info = sources[gun["id"].removeprefix("weapon.")]["info"]
    row.update(mode=gun["mechanics"]["fire"], partner=gun.get("dual_weapon"))
    client.send(dict(op="loadout", active=primary["id"], attachment=row.get("attachment")),
                label=f"Equip {primary['id']}")

    def ready(weapon):
        return client.wait(lambda s: s["player"]["weapon"] == weapon and s["firing"]["ready"], seconds=8)

    before = ready(primary["id"])
    if gun is not primary:
        client.input(1, ["staff_secondary"], label=f"Switch to {gun['id']}")
        before = ready(gun["id"])
    initial = before["firing"]
    pool = primary if _ammo_key(gun) == _ammo_key(primary) else gun
    _observe(row, "equipped", initial, dict(weapon=gun["id"], ads=0,
             ads_enabled=gun["mechanics"]["ads_enabled"] and not partner, magazine=gun["magazine"],
             left_magazine=gun["magazine"] if partner else None,
             reserve=min(pool["reserve"], pool["mechanics"]["starting_reserve"])))
    steps = _sequence(gun, info, initial, partner, row.get("charge"))
    if gun["id"].startswith("weapon.knife_ballistic_") and "loaded_blades" in before:
        hot = _blade_sequence(client, row, steps, before)
    else:
        hot = _exercise(client, row, steps)
    if gun["id"] in HEAT:
        _heat(client, row, before, hot)
    # The first round of some bursts has a distinct attack. A low-frequency
    # layer alone would not establish that the authored attack played.
    empty = any(expected["magazine"] == 0 for _, _, expected in steps)
    alias = info.get("lastShotSoundPlayer") if empty else None
    if row["mode"]["mode"] == "burst":
        alias = info.get("startFireSoundPlayer") or alias
    _audio(client, row, initial.get("shot_aliases"), initial.get("left_shot_aliases", []),
           alias or info.get("fireSoundPlayer"))
    if gun is not primary:
        client.input(1, ["staff_secondary"], label=f"Restore {primary['id']}")
        restored = ready(primary["id"])["firing"]
        expected_reserve = (steps[-1][2]["reserve"] if pool is primary else
                            min(primary["reserve"], primary["mechanics"]["starting_reserve"]))
        _observe(row, "primary restored", restored, dict(weapon=primary["id"],
                 magazine=primary["magazine"], reserve=expected_reserve))


def weapons(client, map_name, assets):
    root = Path(assets) if map_name == "origins" else Path(assets) / "levels" / map_name
    guns = {w["id"]: w for w in _read(root / "weapons.json")["weapons"]}
    sources = _read(root / "source-weapons.json")
    roster = _roster(map_name)
    rows = _cases(roster, guns)
    if not rows:
        raise ValidationFailure(f"No player weapons discovered for {map_name}")
    covered = {row["weapon"] for row in rows}
    covered.update(row.get("payload") for row in rows)
    covered.update(guns.get(weapon, {}).get("dual_weapon") for weapon in list(covered))
    report = dict(map=map_name, session=client.session, assisted=["god", "loadout"],
                  scope="Player firearm input, ammunition, mode changes, heat and shot mixer levels",
                  unverified=["acquisition", "target damage", "projectile effects", "visuals", "equipment", "melee"],
                  outside_roster=sorted(guns.keys() - covered), cases=rows)
    for row in rows:
        row.update(status="blocked", error="Not reached")
    path = client.report / "weapons.json"
    path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    try:
        client.send(dict(op="assist", god=True, points=500, ammo=False, doors=False))
        with (client.report / "weapons.jsonl").open("w", encoding="utf-8") as progress:
            for row in rows:
                row.pop("error")
                row.update(samples=[], errors=[])
                try:
                    _run_case(client, row, guns, sources)
                    row["status"] = "failed" if row["errors"] else "passed"
                except (Blocked, KeyError) as error:
                    row.update(status="blocked", error=f"{type(error).__name__}: {error}")
                except ValidationFailure as error:
                    row.update(status="failed", error=str(error))
                progress.write(json.dumps(row) + "\n")
                progress.flush()
                if row["status"] != "passed":
                    control = client.state()["control"]
                    if control["aborted"] or control["failure"] or control["paused"]:
                        break
    finally:
        counts = {status: sum(row["status"] == status for row in rows)
                  for status in ("passed", "failed", "blocked")}
        report["counts"] = counts
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
    if counts["passed"] != len(rows):
        raise ValidationFailure(f"{map_name} weapon checks {counts}. See {path}")
    return dict(counts=counts, primary_loadouts=sum(1 + bool(upgrade) for upgrade in roster.values()),
                report=path.name, unverified=report["unverified"])
