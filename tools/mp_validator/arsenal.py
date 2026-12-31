"""Drive MP weapon inputs in a paused TDM and compare the results with the catalog."""

import json
import math
from pathlib import Path

from combat import aim
from modes import Match

CATALOG = Path(__file__).resolve().parents[2] / "gameplay/multiplayer/arsenal.json"


def gun(weapon, *attachments, camo="none"):
    return {"weapon": weapon, "attachments": list(attachments), "camo": camo}


def loadout(primary=None, secondary=None):
    return dict(primary=primary, secondary=secondary, perks=[[], [], []], lethal=[], tactical=[], wildcards=[])


def coverage(data):
    """Keep every regular gun and exercise every distinct auxiliary definition."""
    weapons = data["weapons"]
    modes = {"dw", "sf", "gl"}
    remaining = {v["id"] for v in data["attachments"]} - modes
    rarity = {key: sum(key in w["attachments"] for w in weapons) for key in remaining}
    selections = []
    for weapon in sorted(weapons, key=lambda w: len(w["attachments"])):
        choices = remaining.intersection(weapon["attachments"])
        addons = []
        if choices:
            addon = min(choices, key=lambda key: (rarity[key], key))
            remaining.remove(addon)
            addons.append(addon)
        selections.append((weapon, addons))
    for addon in sorted(remaining):
        selections.append((next(w for w in weapons if addon in w["attachments"]), [addon]))
    for weapon in weapons:
        for addon in weapon["attachments"]:
            if addon in modes:
                selections.append((weapon, [addon]))
    camos = [c["id"] for c in data["camos"] if c["id"] != "none"]
    while len(selections) < len(camos):
        selections.append((weapons[len(selections) % len(weapons)], []))
    # By the last class change the opponent has earned a UAV for the FHJ test.
    selections.sort(key=lambda entry: entry[0]["id"] == "fhj18_mp")
    for index, (weapon, addons) in enumerate(selections):
        chosen = gun(weapon["id"], *addons, camo=camos[index % len(camos)])
        if weapon["id"] == "an94_mp" and modes.intersection(addons):
            yield loadout(chosen, gun("fiveseven_mp"))
        else:
            yield loadout(primary=chosen) if weapon["primary"] else loadout(secondary=chosen)


def equip(match, selection):
    slot = match.a
    was = match.player(slot)["loadout"]
    match.game.select_class(slot, selection)
    match.step(.05)
    assert match.player(slot)["loadout"] == was, "Class changed before respawn"
    match.duel(match.b, slot)
    match.respawn(slot)
    match.place(match.b, match.parked_position(0))
    match.place(slot, list(match.duel_origin))
    match.step(1.5)
    state = match.player(slot)
    assert state["loadout"] == selection, (selection, state)
    return state


def reject(game, slot, selection):
    try:
        game.select_class(slot, selection)
    except RuntimeError as err:
        assert "command failed" in str(err), err
        return
    raise AssertionError(f"Server accepted an invalid class {selection}")


def variant(pick):
    name = pick["weapon"]
    if "dw" in pick["attachments"]:
        return name.removesuffix("_mp") + "_dw_mp"
    for addon in ("sf", "gl"):
        if addon in pick["attachments"]:
            return addon + "_" + name
    return name


def expected(data, pick, *, reward=False):
    """Resolve only values tested here, independently of BRP's active weapon."""
    name = variant(pick)
    source = data["specs"][name]
    base = source["base"]
    mechanics = base["mechanics"]
    motion = data["motion"] | source["motion"]
    parent = data["specs"][pick["weapon"]]
    pool = parent["base"] if name.startswith("sf_") else base
    capacity = base["magazine"]
    reserve = pool["reserve"] if reward else min(pool["reserve"], pool["mechanics"]["starting_reserve"])
    factors = {}
    for key in pick["attachments"]:
        if key not in ("dw", "gl", "sf"):
            modifier = data["modifiers"][parent.get("variants", {}).get(key, key)]
            for field in ("magazine", "reload", "transfer", "empty_reload", "ads_in", "ads_out", "interval"):
                if field in modifier:
                    factors[field] = factors.get(field, 1.) * modifier[field]
    if "magazine" in factors:
        extended = int(capacity * factors["magazine"])
        reserve = reserve // capacity * extended
        capacity = extended
    # One in the Chamber supplies one round from the player's score.
    initial = capacity
    if name == "kard_wager_mp":
        initial, reserve = 1, 0
    interval = factors.get("interval", 1.)
    empty = capacity == 1
    reload_time = (mechanics["empty_reload"] * factors.get("empty_reload", 1.) if empty
                   else base["reload_seconds"] * factors.get("reload", 1.))
    transfer = mechanics["reload_transfer_seconds"][int(empty)] * factors.get("transfer", 1.)
    projectile = None
    if mechanics["delivery"] == "projectile":
        projectile = {"rocketlauncher": "Rocket", "grenade": "Shell", "pistol": "Blade", "rifle": "Bolt"}[
            mechanics["weapon_class"]]
    return dict(
        name=name, capacity=capacity, initial=initial, reserve=reserve, delivery=mechanics["delivery"],
        projectile=projectile, pellets=3 if "stackfire" in pick["attachments"] else mechanics["pellets"],
        damage=base["damage"], melee=mechanics["melee_seconds"],
        ads=mechanics["ads_enabled"],
        ads_seconds=[time * factors.get(key, 1.) for time, key in zip(mechanics["ads_seconds"], ("ads_in", "ads_out"))],
        mode=mechanics["fire"]["mode"], burst=mechanics["fire"].get("shots", 1),
        interval=base["fire_interval"] * interval, burst_delay=float(motion["burstFireDelay"]),
        intro=int(motion["introFireLength"]), intro_seconds=float(motion["introFireTime"]) * interval,
        last_seconds=float(motion["lastFireTime"]) * interval,
        cycle=max(1, int(motion["shotsBeforeRechamber"])) if motion["boltAction"] == "1" else 0,
        rechamber=float(motion["rechamberTime"]), reload=reload_time, transfer=min(transfer or reload_time, reload_time),
        shell=mechanics["shell_reload"], start=mechanics["reload_start_seconds"],
        first_shell=mechanics["reload_start_insert"], next_shell=mechanics["shell_seconds"] * factors.get("transfer", 1.),
        end=mechanics["reload_end_seconds"], left=base.get("dual_weapon", "").removeprefix("weapon."),
    )


def ticks(seconds, hz):
    return math.ceil(seconds * hz - 1e-6)


def cadence(spec, hz):
    """Tick 1 is the trigger edge. Quantize the cumulative clock, including bolt cycles."""
    count = spec["burst"]
    if spec["mode"] == "automatic":
        count = max(5, spec["intro"] + 3, spec["cycle"] + 1)
    shots, bolts, elapsed = [], [], 0.
    for index in range(1, count + 1):
        shots.append(1 + ticks(elapsed, hz))
        if index == spec["initial"] and spec["last_seconds"]:
            elapsed += spec["last_seconds"]
        elif index <= spec["intro"] and spec["intro_seconds"]:
            elapsed += spec["intro_seconds"]
        else:
            elapsed += spec["interval"]
        if spec["mode"] == "burst" and index == count:
            elapsed += spec["burst_delay"]
        if spec["cycle"] and index % spec["cycle"] == 0 and index < spec["capacity"]:
            bolts.append(1 + ticks(elapsed, hz))
            elapsed += spec["rechamber"]
    return dict(shots=shots, bolts=bolts, ready=1 + ticks(elapsed, hz))


def reload_plan(spec, spent, hz):
    """Return ammo transfers and completion relative to the reload start marker."""
    if not spec["shell"]:
        return {ticks(spec["transfer"], hz): spent}, ticks(spec["reload"], hz)
    transfers = {}
    if spec["first_shell"] <= spec["start"]:
        transfers[ticks(spec["first_shell"], hz)] = 1
    elapsed = ticks(spec["start"], hz)
    for _ in range(spent - len(transfers)):
        transfers[elapsed + ticks(spec["next_shell"], hz)] = 1
        elapsed += ticks(spec["reload"], hz)
    return transfers, elapsed + ticks(spec["end"], hz)


class Probe:
    """Collect compact weapon evidence before asserting, including the failing tick."""

    def __init__(self, match, spec, evidence):
        self.match = match
        self.spec = spec
        self.evidence = evidence
        self.trace = evidence["samples"] = []
        self.controls = {}

    def control(self, **controls):
        self.controls = controls
        self.match.game.control(self.match.a, **controls)

    def sample(self, phase, count=0):
        m = self.match
        before = m.state["tick"]
        if count:
            m.step(count / m.hz)
        p = m.player(m.a)
        frame = {key: p[key] for key in ("weapon", "action", "signal", "sequence", "ads", "magazine",
                                          "left_magazine", "capacity", "reserve", "health", "hit_marker",
                                          "hand_reload", "hand_signals") if key in p}
        frame.update(tick=m.state["tick"], phase=phase, controls=self.controls)
        self.trace.append(frame)
        assert m.state["paused"] and frame["tick"] == before + count, frame
        assert p["health"] > 0 and p["weapon"] == self.spec["name"], frame
        assert p["capacity"] == self.spec["capacity"], frame
        return p

    def check_ads(self, angles):
        spec = self.spec
        initial = self.match.player(self.match.a)["magazine"]
        for aiming, duration in zip((True, False), spec["ads_seconds"]):
            self.control(ads=aiming, **angles)
            total = max(1, ticks(duration, self.match.hz))
            if total > 1:
                p = self.sample("aim transition", total - 1)
                fraction = (total - 1) / (duration * self.match.hz)
                expected_ads = (fraction if aiming else 1. - fraction) if spec["ads"] else 0.
                assert abs(p["ads"] - expected_ads) < .0001, self.trace[-1]
            p = self.sample("aim endpoint", 1)
            assert p["ads"] == float(aiming and spec["ads"]), self.trace[-1]
            assert p["magazine"] == initial and p["reserve"] == spec["reserve"], self.trace[-1]
        if spec["ads"]:
            self.control(ads=True, **angles)
            assert self.sample("aim before firing", ticks(spec["ads_seconds"][0], self.match.hz))["ads"] == 1.

    def lock_uav(self):
        m = self.match
        self.control(ads=True, fire=True, pitch=.8)
        denied = self.sample("unlocked trigger", 4)
        assert denied["status"]["locked"] is None and denied["magazine"] == 1, self.trace[-1]
        assert denied["signal"] == "Idle", self.trace[-1]
        self.control(ads=True)
        index = m.stats(m.b)["streaks"].index("spyplane")
        assert m.stats(m.b)["ready"][index], m.stats(m.b)
        m.place(m.b, [8., -.60, -3.], streak=index)
        self.sample("enemy deployment", 4)
        m.game.control(m.b)
        uav = next((d for d in m.player(m.b)["devices"] if d["streak"] == "Uav"), None)
        assert uav, m.player(m.b)["devices"]
        self.evidence["target"] = uav
        angles = aim(m.player(m.a), uav["position"])
        self.control(ads=True, **angles)
        p = self.sample("launcher lock", 2)
        self.trace[-1]["locked"] = p["status"]["locked"]
        assert p["status"]["locked"] == uav["id"], self.trace[-1]
        return angles

    def melee(self, angles, victim):
        spec, m = self.spec, self.match
        before = m.player(victim)["health"]
        hit, end = (ticks(t, m.hz) for t in spec["melee"])
        self.control(fire=True, **angles)
        start = self.sample("melee press", 1)
        assert start["signal"] == "Melee", self.trace[-1]
        self.sample("before contact", hit - 1)
        assert m.player(victim)["health"] == before
        impact = self.sample("melee contact", 1)
        self.trace[-1]["target_health"] = m.player(victim)["health"]
        assert m.player(victim)["health"] == max(0, before - spec["damage"]), self.trace[-1]
        assert impact["action"]["Melee"]["hit"] and impact["hit_marker"] > 0, self.trace[-1]
        assert "Melee" in self.sample("melee recovery", end - hit - 1)["action"], self.trace[-1]
        done = self.sample("melee complete", 1)
        assert done["action"] == "Ready" and done["magazine"] == spec["capacity"], self.trace[-1]
        self.control()

    def fire(self, angles, plans, *, tap=False, victim=None):
        """Observe each trigger tick, including ticks where firing must be suppressed."""
        spec, m = self.spec, self.match
        p = m.player(m.a)
        rounds = {key: p[key] for key in plans}
        prior_health = m.player(victim)["health"] if victim is not None else None
        self.control(fire="magazine" in plans, ads=spec["ads"] or "left_magazine" in plans, **angles)
        stop = max(plan["shots"][-1] for plan in plans.values())
        ready = max(plan["ready"] for plan in plans.values())
        signal = "Fire"
        for tick in range(1, ready + 1):
            if (tap and tick == 2) or (spec["mode"] == "automatic" and tick == stop + 1):
                self.control(**angles)
            previous = p
            p = self.sample("tap" if tap else "hold", 1)
            fired = False
            for key, plan in plans.items():
                if tick in plan["shots"]:
                    rounds[key] -= 1
                    fired = True
                    signal = "Fire"
                if tick in plan["bolts"]:
                    signal = "Rechamber"
            for key in ("magazine", "left_magazine"):
                assert p[key] == rounds.get(key, previous[key]), (tick, rounds, self.trace[-1])
            if fired:
                assert p["signal"] == "Fire" and p["sequence"] > previous["sequence"], self.trace[-1]
                if spec["delivery"] == "projectile":
                    existing = {d["id"] for d in previous["devices"]}
                    projectiles = [d for d in p["devices"] if d["in_flight"] and d["id"] not in existing]
                    self.trace[-1]["projectiles"] = projectiles
                    assert len(projectiles) == spec["pellets"], self.trace[-1]
                    assert all(d["kind"] == spec["projectile"] and d["owner"] == m.a
                               for d in projectiles), self.trace[-1]
            if tick == 1 and victim is not None:
                after = m.player(victim)["health"]
                self.trace[-1]["target_health"] = [prior_health, after]
                assert after < prior_health and p["hit_marker"] > 0., self.trace[-1]
            if spec["left"]:
                assert p["ads"] == 0., self.trace[-1]
                hands = ["Fire" if key in plans and tick < plans[key]["ready"] else "Idle"
                         for key in ("magazine", "left_magazine")]
                assert p.get("hand_signals") == hands, self.trace[-1]
            assert p["reserve"] == spec["reserve"], self.trace[-1]
            if tick < ready:
                assert p["action"] == "Ready" and p["signal"] == signal, self.trace[-1]
        if p["magazine"] or not p["reserve"]:
            assert p["action"] == "Ready" and p["signal"] == "Idle", self.trace[-1]
        self.control()

    def reload(self):
        spec, m = self.spec, self.match
        p = m.player(m.a)
        if not spec["reserve"]:
            self.control(reload=True)
            empty = self.sample("no spare rounds", 1)
            assert empty["action"] == "Ready" and empty["reserve"] == 0, self.trace[-1]
            assert empty["magazine"] == p["magazine"], self.trace[-1]
            if not empty["magazine"]:
                self.control(fire=True)
                dry = self.sample("empty trigger", 1)
                assert dry["signal"] == "DryFire" and dry["magazine"] == 0, self.trace[-1]
            self.control()
            return
        keys = ("magazine", "left_magazine") if spec["left"] else ("magazine",)
        initial = [p[key] for key in keys]
        spent = spec["capacity"] - initial[0]
        assert spent > 0 and len(set(initial)) == 1, initial
        transfers, done = reload_plan(spec, spent, m.hz)
        self.evidence["reload"] = dict(transfers=transfers, ready=done, spent_per_hand=spent)
        if p["magazine"]:
            self.control(reload=True)
            self.sample("manual reload", 1)
            self.control()
        # A one-round weapon auto-reloads on the very first tick off cooldown.
        timeline = {0, done - 1, done}
        for marker in transfers:
            timeline.update((marker - 1, marker))
        previous = 0
        for offset in sorted(timeline):
            p = self.sample("reload", offset - previous)
            previous = offset
            inserted = sum(count for at, count in transfers.items() if at <= offset)
            assert all(p[key] == start + inserted for key, start in zip(keys, initial)), self.trace[-1]
            assert p["reserve"] == spec["reserve"] - inserted * len(keys), self.trace[-1]
            if spec["left"]:
                assert "hand_reload" in p, "Dual-wield timing requires a current dev-tools build"
                if offset == done:
                    assert p["hand_reload"] == [None, None] and p["hand_signals"] == ["Idle", "Idle"], self.trace[-1]
                else:
                    assert p["hand_signals"] == ["Reload", "Reload"], self.trace[-1]
                    for duration, remaining in p["hand_reload"]:
                        assert abs(duration - spec["reload"]) < .0001, self.trace[-1]
                        assert abs(remaining - duration + offset / m.hz) < .0001, self.trace[-1]
            elif offset == done:
                assert p["action"] == "Ready" and p["signal"] == "Idle", self.trace[-1]
            elif spec["shell"]:
                assert "ShellReload" in p["action"], self.trace[-1]
            else:
                assert "Reloading" in p["action"], self.trace[-1]
                assert p["action"]["Reloading"]["empty"] == (initial[0] == 0), self.trace[-1]
                assert p["action"]["Reloading"]["transferred"] == bool(inserted), self.trace[-1]
        assert p["magazine"] == spec["capacity"] and p["ads"] == 0., self.trace[-1]

    def exercise(self, data):
        spec, m = self.spec, self.match
        start = self.sample("equipped")
        assert start["action"] == "Ready" and start["ads"] == 0., self.trace[-1]
        assert start["magazine"] == spec["initial"], self.trace[-1]
        assert start["reserve"] == spec["reserve"], self.trace[-1]
        assert start["left_magazine"] == (spec["capacity"] if spec["left"] else None), self.trace[-1]
        angles = {"pitch": .8}
        victim = None
        # Wager scenarios deliberately miss to preserve the mode's scoring checks.
        if spec["delivery"] != "projectile" and not spec["name"].endswith("_wager_mp"):
            victim = m.enemies[1]
            m.respawn(victim)
            m.place(victim, [8., -.6, 3. if spec["delivery"] == "melee" else 2.5])
            self.sample("target placement", 15)
            angles = aim(m.player(m.a), m.player(victim)["position"])
        if not spec["left"]:
            self.check_ads(angles)
        if spec["delivery"] == "melee":
            self.melee(angles, victim)
            return
        if spec["name"] == "fhj18_mp":
            angles = self.lock_uav()
        plans = self.evidence["cadence"] = {"magazine": cadence(spec, m.hz)}
        self.fire(angles, plans, victim=victim)
        if spec["left"]:
            partner = expected(data, gun(spec["left"]))
            left = cadence(partner, m.hz)
            self.fire(angles, {"left_magazine": left})
            self.sample("release left", 1)
            plans["left_magazine"] = left
            self.fire(angles, plans, tap=spec["mode"] == "burst")
        elif spec["mode"] != "automatic" and start["magazine"] > 1:
            self.sample("release trigger", 1)
            self.fire(angles, plans, tap=True)
        self.reload()
        if spec["name"] == "fhj18_mp":
            assert all(d["id"] != self.evidence["target"]["id"] for d in m.player(m.b)["devices"]), "UAV survived"


def switch(m, **controls):
    m.game.control(m.a, **controls)
    m.step(1 / m.hz)
    m.game.control(m.a)
    m.step(1.5)
    return m.player(m.a)


def earn(m, name):
    index = m.stats(m.a)["streaks"].index(name.removesuffix("_mp"))
    for _ in range(10):
        if m.stats(m.a)["ready"][index]:
            break
        m.duel(m.a, m.b)
    assert m.stats(m.a)["ready"][index], m.stats(m.a)
    m.respawn(m.b)
    m.park()
    m.place(m.a, [8., -.60, 4.])
    m.game.control(m.a, streak=index)
    m.step(1 / m.hz)
    m.game.control(m.a)
    m.step(2.)
    assert not m.stats(m.a)["ready"][index] and m.player(m.a)["slot"] == 2, m.player(m.a)


def weapon_channels(match, weapon):
    """Record loaded local material inputs without advancing gameplay."""
    if "renderer" not in match.state:
        return None

    def active(state):
        return next((rig for rig in state["arsenal"]["actors"]
                     if rig["local"] and rig["weapon"] == weapon), None)

    def ready(state):
        rig = active(state)
        if not rig:
            return False
        assert rig.get("channels") is not None, "Material counts require a current dev-tools build"
        return (rig["ready"] == rig["players"] > 0 and rig["visible"] > 0
                and rig["channels"]["meshes"] > 0 and not rig["channels"]["pending"])

    state = match.state
    if not ready(state):
        try:
            state = match.game.wait(ready, timeout=45)
        except TimeoutError as error:
            raise AssertionError(f"{weapon} material inputs did not settle") from error
    assert state["tick"] == match.state["tick"] and state["paused"]
    rig = active(state)
    counts = rig["channels"]
    assert 0 < counts["color"] <= counts["meshes"] <= rig["meshes"], counts
    assert counts["encoded_color"] <= counts["color"], counts
    assert all(0 <= counts[k] <= counts["meshes"]
               for k in ("slopes", "specular_gloss", "occlusion", "detail", "unlit")), counts
    assert counts["finish_layers"] >= rig["coated"], counts
    return counts


def run_case(m, data, label, pick, selection=None):
    wager = pick["weapon"].endswith("_wager_mp")
    spec = expected(data, pick, reward=selection is None and not wager)
    report = dict(expected=spec, selection=selection, hz=m.hz, passed=False)
    probe = Probe(m, spec, report)
    alternate = spec["name"].startswith(("gl_", "sf_"))
    try:
        if wager:
            m.place(m.a, [8., -.60, 4.])
            m.step(2.)
        elif selection is None:
            earn(m, spec["name"])
        else:
            base = equip(m, selection)
            if alternate:
                assert base["weapon"] == pick["weapon"], base
                switch(m, alternate=True)
        # Wager scenarios belong to the modes suite. They can run against
        # older gameplay builds where the graphical counters do not exist.
        channels = None if wager else weapon_channels(m, spec["name"])
        if channels is not None:
            report["channels"] = channels
        probe.exercise(data)
        if alternate:
            after = m.player(m.a)
            restored = switch(m, alternate=True)
            report["restored"] = {k: restored[k] for k in ("weapon", "magazine", "reserve")}
            assert restored["weapon"] == base["weapon"], restored
            pool = after if spec["name"].startswith("sf_") else base
            assert (restored["magazine"], restored["reserve"]) == (pool["magazine"], pool["reserve"]), restored
            if selection["secondary"]:
                assert switch(m, cycle=True)["weapon"] == selection["secondary"]["weapon"]
        report["passed"] = True
    except AssertionError as error:
        # A gameplay regression should leave evidence for the rest of the catalog too.
        report["error"] = str(error) or repr(error)
        report["failure"] = m.player(m.a)
        print(f"{label} failed at tick {m.state['tick']}. See weapon-{label}.json", flush=True)
    except Exception as error:
        report["error"] = repr(error)
        raise
    finally:
        m.game.save("weapon-" + label, report)
    m.game.control(m.a)
    victim = m.enemies[1]
    if m.player(victim)["health"]:
        m.place(victim, [-30., -.60, 9.5])
    result = {"passed": report["passed"], "file": f"weapon-{label}.json"}
    if "channels" in report:
        result["channels"] = report["channels"]
    return result


def validate_wager(m, weapon):
    result = run_case(m, json.loads(CATALOG.read_bytes()), weapon, gun(weapon))
    assert result["passed"], result["file"]


def validate(game):
    data = json.loads(CATALOG.read_bytes())
    match = Match(game, "tdm")
    slot = match.a
    reject(game, slot, loadout(gun("unknown")))
    reject(game, slot, loadout(gun("an94_mp", camo="../gold")))
    reject(game, slot, loadout(gun("mp7_mp", "reflex", "holo")))
    reject(game, slot, loadout(gun("mp7_mp"), gun("an94_mp")))
    budget = loadout(gun("mp7_mp", "reflex", "grip"), gun("fiveseven_mp", "silencer"))
    budget.update(perks=[["ghost"], ["toughness"], ["dexterity"]],
                  lethal=["frag_grenade_mp"], tactical=["flash_grenade_mp"] * 2)
    reject(game, slot, budget)
    budget["tactical"].pop()
    assert equip(match, budget)["weapon"] == "mp7_mp"
    overkill = loadout(gun("an94_mp", "grip", "reflex", "fmj", camo="gold"), gun("mp7_mp"))
    overkill["wildcards"] = ["overkill", "primary_gunfighter"]
    assert equip(match, overkill)["weapon"] == "an94_mp"
    game.select_streaks(slot, ["minigun", "m32", "spyplane"])
    selections = list(coverage(data))
    picks = [selection["primary"] or selection["secondary"] for selection in selections]
    tested = {p["weapon"] for p in picks}
    finishes = {p["camo"] for p in picks}
    mods = {a for p in picks for a in p["attachments"]}
    assert tested == {w["id"] for w in data["weapons"]}
    assert finishes == {c["id"] for c in data["camos"]} - {"none"}
    assert mods == {a["id"] for a in data["attachments"]}
    auxiliary = {key for key in data["specs"] if key.startswith(("gl_", "sf_")) or key.endswith("_dw_mp")}
    assert {variant(p) for p in picks} == tested | auxiliary

    cases = {}
    for selection in [loadout(), *selections, loadout(gun("an94_mp", "extclip", "grip", camo="diamond"))]:
        pick = selection["primary"] or selection["secondary"] or gun("knife_held_mp")
        name = variant(pick)
        if name in cases:
            name += "-" + "-".join(pick["attachments"])
        cases[name] = run_case(match, data, name, pick, selection)
    for reward in ("minigun_mp", "m32_mp"):
        cases[reward] = run_case(match, data, reward, gun(reward))

    failed = [name for name, result in cases.items() if not result["passed"]]
    game.save("arsenal", dict(weapons=sorted(tested), attachments=sorted(mods), camos=sorted(finishes),
                             cases=cases, failed=failed, final_player=match.player(slot), elapsed_ticks=match.ticks))
    assert not failed, f"Weapon checks failed for {', '.join(failed)}. See weapon-*.json"
    return {"weapons": len(tested), "attachments": len(mods), "camos": len(finishes),
            "cases": len(cases), "ticks": match.ticks}
