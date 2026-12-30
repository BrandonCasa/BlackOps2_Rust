"""MP audio evidence from the real weapon, options UI and live Bevy sinks."""

import math

from combat import command, equip, kit
from menu import Menu
from modes import Match


START = "wpn_vulcan_fire_loop_start_npc"
CLOSE = "wpn_vulcan_fire_loop_npc"
DISTANT = "wpn_vulcan_dist_loop_npc"
END = "wpn_vulcan_fire_loop_ring_npc"
LOOPS = (CLOSE, DISTANT)
MASTER, EFFECTS = "Master volume", "Sound effects"
SHOOTER, LISTENER = [8., -.60, 4.], [8., -.60, 1.5]


def _recent(state):
    assert state["paused"], "Audio checks require fixed-step control"
    mix = (state.get("arsenal") or {}).get("mix")
    assert mix is not None, "Rebuild dev-tools with arsenal.mix sink telemetry"
    return mix["recent"]


def _find(state, owner, aliases, after):
    events = _recent(state)
    assert events or not after, "Audio trace reset"
    if events:
        assert events[0]["seq"] <= after + 1 <= events[-1]["seq"] + 1, "Audio trace reset or overrun"
    selected = [e for e in events if e["seq"] > after and e["owner"] == owner and e["alias"] in aliases]
    layers = {e["alias"]: e for e in selected}
    assert len(layers) == len(selected), ("Duplicated voice", selected)
    return layers


def _verify(event, *, local, master, effects):
    assert event["local"] is local and event["looping"] == (event["alias"] in LOOPS), event
    assert event["samples"] > 0 and event["first_sink_gain"] is not None, event
    for key in ("base_gain", "master", "effects", "gain", "attenuation", "distance", "first_sink_gain", "sink_gain"):
        value = event[key]
        assert type(value) in (int, float) and math.isfinite(value) and value >= 0, (key, event)
    assert event["base_gain"] > 0 and event["attenuation"] <= 1, event
    assert math.isclose(event["master"], master, abs_tol=1e-6), event
    assert math.isclose(event["effects"], effects, abs_tol=1e-6), event
    expected = event["base_gain"] * event["attenuation"] * effects
    assert math.isclose(event["gain"], expected, abs_tol=1e-6), event
    assert math.isclose(event["sink_gain"], expected * master, abs_tol=1e-6), event
    if local:
        assert event["distance"] == 0 and event["attenuation"] == 1, event
    if not event["looping"]:
        assert event["first_sink_gain"] > 0 and event["sink_gain"] > 0, event


def _crossover(pair, reference, distance, *, ended=False, expected="near"):
    close, distant = (pair[k] for k in LOOPS)
    near, far = distant["range"]
    assert close["range"] == [near, near] and 0 < near < far, pair
    for key in LOOPS:
        event = pair[key]
        assert event["seq"] == reference[key]["seq"] and event["ended"] is ended, pair
        assert abs(event["distance"] - distance) < 1., (distance, pair)
    if expected == "near":
        assert distance < near * .25, (distance, pair)
        assert close["attenuation"] == 1 and distant["attenuation"] == 0, pair
    elif expected == "blended":
        assert near * .3 < distance < near, (distance, pair)
        assert all(0 < e["attenuation"] < 1 for e in pair.values()), pair
    else:
        assert expected == "far" and near <= distance < far, (distance, pair)
        assert close["attenuation"] == 0 and 0 < distant["attenuation"] < 1, pair


class _Probe:
    def __init__(self, match, report):
        self.m = match
        self.game = match.game
        self.report = report
        self.master = self.effects = 1.

    def mark(self):
        events = _recent(self.game.state())
        return events[-1]["seq"] if events else 0

    def read(self, label, owner, aliases, after, *, ended=False):
        latest = {}

        def sampled(state):
            nonlocal latest
            latest = _find(state, owner, aliases, after)
            return (state["frame"] >= self.m.state["frame"] + 2 and len(latest) == len(aliases)
                    and all(e["samples"] and (not ended or e["ended"]) for e in latest.values()))

        try:
            state = self.game.wait(sampled, timeout=8.)
        except TimeoutError as exc:
            self.report["missing"] = dict(label=label, owner=owner, aliases=aliases, after=after, observed=latest)
            raise AssertionError(f"{label}: missing sink evidence for {aliases}, got {latest}") from exc
        self.report["checks"].append(dict(label=label, frame=state["frame"], tick=state["tick"],
                                          owner=owner, voices=latest))
        for event in latest.values():
            _verify(event, local=owner == self.m.a, master=self.master, effects=self.effects)
        return latest

    def loops(self, label, *, ended=False, expected="near"):
        m = self.m
        current = self.read(label, m.b, LOOPS, self.after, ended=ended)
        distance = math.dist(m.player(m.a)["position"], m.player(m.b)["position"])
        _crossover(current, self.reference, distance, ended=ended, expected=expected)
        assert all(current[k]["samples"] > self.reference[k]["samples"] for k in LOOPS), label
        return current


def _set_percent(menu, label, goal):
    menu.focus(label)
    now = int(menu.value(label).removesuffix("%"))
    assert 0 <= goal <= 100 and (now - goal) % 5 == 0 and 0 <= now <= 100
    for _ in range(abs(now - goal) // 5):
        menu.send("left" if now > goal else "right")
    assert menu.value(label) == f"{goal}%", (label, menu.value(label))


def _levels(probe):
    # The runner's profile is isolated. Exercise the shipped options UI while
    # the match is paused, leaving the same two loops alive for every check.
    menu = Menu(probe.game, "Playing")
    menu.back("Match Menu")
    menu.choose("Options")
    menu.choose("Audio")
    assert [menu.value(key) for key in (MASTER, EFFECTS)] == ["100%", "100%"]
    try:
        for label, amount, stage in [(MASTER, 80, "master"), (EFFECTS, 50, "effects"),
                                     (EFFECTS, 0, "muted"), (EFFECTS, 100, "unmuted"),
                                     (MASTER, 100, "restored")]:
            _set_percent(menu, label, amount)
            probe.master = int(menu.value(MASTER)[:-1]) / 100
            probe.effects = int(menu.value(EFFECTS)[:-1]) / 100
            probe.loops(stage)
    finally:
        _set_percent(menu, EFFECTS, 100)
        _set_percent(menu, MASTER, 100)
        menu.back("Options")
        menu.back("Match Menu")
        menu.choose("Resume")


def _ready(m, slot, weapon):
    m.game.wait(lambda s: any(r["id"] == slot and r["weapon"] == weapon and r["ready"] == r["players"] > 0
                              for r in s["arsenal"]["actors"]), timeout=90.)
    assert m.player(slot)["weapon"] == weapon and m.player(slot)["health"] > 0


def _shots(probe):
    m = probe.m
    a, b = m.a, m.b
    m.game.select_streaks(b, ["minigun", "m32", "spyplane"])
    loadout = kit(perks=("hardline", None, None))
    loadout["secondary"] = None
    equip(m, loadout, player=b)
    m.place(a, LISTENER)
    m.place(b, SHOOTER)
    m.step(1.)
    for slot, names in [
        (a, ("wpn_mp7_fire_plr", "wpn_mp7_lfe", "wpn_mp7_fire_plr_decay")),
        (b, ("wpn_mp7_fire_npc", "wpn_mp7_lfe_npc", "wpn_mp7_fire_npc_decay")),
    ]:
        _ready(m, slot, "mp7_mp")
        after = probe.mark()
        ammo = m.player(slot)["magazine"]
        shot = command(m, slot, 1 / m.hz, pitch=.8, fire=True)
        assert shot["magazine"] == ammo - 1
        probe.read("local-shot" if slot == a else "remote-shot", slot, names, after)
        command(m, slot, .3)

    _reload(probe, "standard", .85)
    equip(m, kit(attachments=("dualclip",)))
    m.place(a, LISTENER)
    m.step(.4)
    _ready(m, a, "mp7_mp")
    for stage in ("interrupted", "fast-mag"):
        if stage == "interrupted":
            command(m, a, 1 / m.hz, pitch=.8, fire=True)
            command(m, a, .3)
        _reload(probe, stage, .45)


def _reload(probe, label, insertion):
    m, a = probe.m, probe.m.a
    after = probe.mark()
    start = command(m, a, .1, reload=True)
    assert "Reloading" in start["action"] and start["magazine"] == start["capacity"] - 1
    markers = ("fly_mp7_start", "fly_mp7_mag_out", "fly_mp7_mag_in")
    probe.read(f"{label}-start", a, markers[:1], after)
    assert not _find(m.game.state(), a, markers[1:], after), "Reload markers fired prematurely"
    if label == "interrupted":
        interrupted = command(m, a, .12, melee=True)
        assert "Reloading" not in interrupted["action"]
        assert command(m, a, 2.)["magazine"] == start["magazine"]
        state = m.game.wait(lambda s: s["frame"] >= m.state["frame"] + 2)
        assert not _find(state, a, markers[1:], after), "Cancelled reload emitted a late note"
        return
    command(m, a, .5)
    probe.read(f"{label}-mag-out", a, markers[1:2], after)
    assert not _find(m.game.state(), a, markers[2:], after), "Insertion before transfer"
    inserted = command(m, a, insertion)
    probe.read(f"{label}-mag-in", a, markers[2:], after)
    assert inserted["action"]["Reloading"]["transferred"] and inserted["magazine"] == start["capacity"]
    assert command(m, a, 1.5)["action"] == "Ready"


def _bursts(probe):
    m, a = probe.m, probe.m.a
    report, quiet = "wpn_xm8_fire_plr_burst", "wpn_xm8_silencer_fire_plr"
    for suppressed in (False, True):
        equip(m, kit(primary="xm8_mp", attachments=("silencer",) if suppressed else ()))
        m.place(a, LISTENER)
        m.step(.4)
        _ready(m, a, "xm8_mp")
        prefix = "wpn_xm8_silencer" if suppressed else "wpn_xm8"
        for index in range(4):
            after = probe.mark()
            ammo = m.player(a)["magazine"]
            m.game.control(a, pitch=.8, fire=index == 0)
            for _ in range(8):
                m.step(1 / m.hz)
                if m.player(a)["magazine"] < ammo:
                    break
            assert m.player(a)["magazine"] == ammo - 1, ("Burst stopped", index)
            names = [prefix + "_lfe", prefix + "_fire_plr_decay"]
            if suppressed or index == 0:
                names.append(quiet if suppressed else report)
            probe.read(f"{prefix}-{index + 1}", a, names, after)
            heard = _find(m.game.state(), a, (report, quiet), after)
            assert set(heard) == set(names).intersection((report, quiet)), ("Wrong burst report", heard)


def _sustain(probe):
    m = probe.m
    a, b = m.a, m.b
    assert m.stats(b)["streaks"][0] == "minigun"
    for _ in range(15):
        if m.stats(b)["ready"][0]:
            break
        m.duel(b, a)
    assert m.stats(b)["ready"][0]
    m.respawn(a)
    m.park()
    m.place(a, LISTENER)
    m.place(b, SHOOTER)
    m.step(.5)
    assert command(m, b, .05, streak=0)["weapon"] == "minigun_mp"
    before = command(m, b, 1.5, pitch=.8)
    _ready(m, b, "minigun_mp")
    probe.after = probe.mark()
    shot = command(m, b, .07, pitch=.8, fire=True)
    assert shot["magazine"] < before["magazine"]
    probe.read("spin-up", b, (START,), probe.after)
    assert not _find(m.game.state(), b, LOOPS, probe.after), "Loop played before the 150 ms delay"
    m.step(.10)
    probe.reference = probe.read("near", b, LOOPS, probe.after)
    _crossover(probe.reference, probe.reference, math.dist(LISTENER, SHOOTER))
    assert probe.reference[DISTANT]["first_sink_gain"] == 0
    assert probe.reference[CLOSE]["first_sink_gain"] > 0
    _levels(probe)
    # Move one endpoint per step. Keep firing with the original loop entities.
    for slot, point, label, expected in [(b, [22.5, -.60, -14.5], "moving-shooter", "blended"),
                                         (a, [-26., -.60, 9.5], "beyond-close-report", "far"),
                                         (b, SHOOTER, "returning-shooter", "blended"),
                                         (a, LISTENER, "near-again", "near")]:
        m.game.place(slot, point, pitch=.8 if slot == b else 0.)
        m.step(.08)
        probe.loops(label, expected=expected)
    command(m, b, .35)
    probe.loops("released", ended=True)
    probe.read("release-tail", b, (END,), probe.after)


def validate(game):
    """Run in an isolated, paused graphical Nuketown TDM with at least four bots."""
    assert not game.env.get("ORIGINS_MP_BACKGROUND") and not {"--headless", "--dedicated"}.intersection(game.args)
    m = Match(game, "tdm")
    assert m.player(m.a)["local"] and m.state["map"] == "mp_nuketown_2020"
    report = dict(assisted=["BRP placement", "fixed steps", "class selection", "scripted controls and menu"],
                  unverified=["output waveform and hardware volume", "music playback", "occlusion and panning"],
                  checks=[])
    probe = _Probe(m, report)
    try:
        _shots(probe)
        _bursts(probe)
        _sustain(probe)
    finally:
        game.save("audio-mix", report)
    return dict(checks=len(report["checks"]), file="audio-mix.json", unverified=report["unverified"])
