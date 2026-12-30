"""Combat BRP scenarios. Damage, deaths, rewards and respawns come from fixed ticks."""

from collections import Counter
import json
import math
from pathlib import Path

from modes import Match


LANE = [8., -.60, 4.]
CATALOG = Path(__file__).resolve().parents[2] / "gameplay/multiplayer/arsenal.json"


def kit(*, primary="mp7_mp", attachments=(), perks=(), lethal=None, tactical=None):
    return {
        "primary": {"weapon": primary, "attachments": list(attachments), "camo": "none"},
        "secondary": {"weapon": "fiveseven_mp", "attachments": [], "camo": "none"},
        "perks": [[perk] if perk else [] for perk in perks] if perks else [[], [], []],
        "lethal": [lethal] if lethal else [],
        "tactical": [tactical] if tactical else [],
        "wildcards": [],
    }


def equip(m, loadout, player=None):
    player = m.a if player is None else player
    enemy = m.b if player == m.a else m.a
    m.game.select_class(player, loadout)
    if m.player(player)["health"]:
        m.duel(enemy, player)
    m.game.control(player)
    m.respawn(player)
    assert m.player(player)["loadout"] == loadout, m.player(player)
    m.park()
    m.step(1.1)


def command(m, player, seconds, **control):
    m.game.control(player, **control)
    m.step(seconds)
    return m.player(player)


def pose(m, slot, position=LANE):
    m.respawn(slot)
    m.place(slot, position)
    m.step(.35)
    assert m.player(slot)["grounded"], m.player(slot)


def aim(actor, target):
    x, y, z = actor["position"]
    dx = target[0] - x
    dy = target[1] - (y - actor["height"] * .5 + actor["eye_height"])
    dz = target[2] - z
    return {"yaw": math.atan2(-dx, -dz), "pitch": math.atan2(dy, math.hypot(dx, dz))}


def single_shot(m, attacker, victim, *, head=False):
    goal = list(m.player(victim)["position"])
    if head:
        goal[1] += m.player(victim)["height"] * .4
    angles = aim(m.player(attacker), goal)
    before = command(m, attacker, .6, ads=True, **angles)
    assert before["ads"] >= .99 and before["magazine"] > 0, before
    shot = command(m, attacker, 1 / m.hz, ads=True, fire=True, **angles)
    assert shot["sequence"] > before["sequence"] and shot["magazine"] == before["magazine"] - 1, shot
    return shot


def test_combat(game):
    m = Match(game, "tdm")
    a, b = m.a, m.b
    ally = next(i for i in m.ids if i != a and m.player(i)["team"] == m.team)
    pose(m, a)
    initial = command(m, a, 1.)
    assert initial["weapon"] == "mp7_mp" and initial["action"] == "Ready"
    walk = command(m, a, .3, movement=[0., 1.])
    assert initial["position"][2] - walk["position"][2] > .65, walk
    run = command(m, a, .3, movement=[0., 1.], sprint=True)
    assert run["sprinting"] and -run["velocity"][2] > -walk["velocity"][2], run
    assert run["sprint_remaining"] < walk["sprint_remaining"]
    jumping = command(m, a, .15, jump=True)
    assert not jumping["grounded"] and jumping["velocity"][1] > 0., jumping
    standing = command(m, a, 1.1)
    assert standing["grounded"] and standing["health"] == initial["health"]
    crouched = command(m, a, .5, crouch=True)
    # Reverse midway through the asymmetric prone curve. Sampling just the
    # endpoints misses a camera jump that lasts a single physics tick.
    descending = command(m, a, .3, prone=True)
    reversing = command(m, a, 1 / m.hz, crouch=True)
    eye_step = abs(reversing["eye_height"] - descending["eye_height"])
    assert descending["eye_height"] < crouched["eye_height"] and eye_step < .1, (
        descending, reversing)
    recovered = command(m, a, .5, crouch=True)
    assert abs(recovered["eye_height"] - crouched["eye_height"]) < .001, recovered
    prone = command(m, a, .8, prone=True)
    assert crouched["crouched"] and not crouched["prone"]
    assert prone["prone"] and prone["height"] < crouched["height"] < standing["height"], prone
    raised = command(m, a, .8, jump=True)
    assert not raised["crouched"] and not raised["prone"] and raised["grounded"], raised
    game.save("mobility", {"walk": walk, "sprint": run, "jump": jumping, "prone": prone,
                           "prone_reversal_m": eye_step})

    # Team protection and a single partially damaging body shot.
    pose(m, a)
    pose(m, ally, [8., -.60, 1.5])
    immune = single_shot(m, a, ally)
    assert immune["hit_marker"] == 0 and m.player(ally)["health"] == 100
    command(m, a, .35)
    pose(m, ally, [-30., -.60, 9.5])
    pose(m, b, [8., -.60, 1.5])
    hit = single_shot(m, a, b)
    wounded = m.player(b)
    assert 0 < wounded["health"] < 100 and wounded["damage_flash"] > 0., wounded
    assert hit["hit_marker"] > 0. and hit["status"]["spotted"] > 0.
    command(m, a, .25)
    reload_start = command(m, a, .1, reload=True)
    assert "Reloading" in reload_start["action"] and reload_start["magazine"] == hit["magazine"]
    reloaded = command(m, a, 3.)
    assert reloaded["magazine"] == initial["capacity"], reloaded
    assert reloaded["reserve"] + reloaded["magazine"] == hit["reserve"] + hit["magazine"]
    assert m.player(b)["health"] == wounded["health"]
    m.step(3.)
    assert m.player(b)["health"] == 100 and m.player(b)["damage_flash"] == 0.
    pistol = command(m, a, 2., slot=1)
    assert pistol["slot"] == 1 and pistol["weapon"] == "fiveseven_mp", pistol
    primary = command(m, a, 1.5, cycle=True)
    assert primary["slot"] == 0 and primary["weapon"] == initial["weapon"]

    # One player damages the target and their teammate finishes with a headshot.
    pose(m, a, [8., -.60, 7.])
    pose(m, ally)
    single_shot(m, ally, b)
    command(m, ally, .25)
    pose(m, ally, [-30., -.60, 9.5])
    pose(m, a)
    new_class = kit(primary="an94_mp", attachments=("silencer",), perks=("ghost", "fast_hands", "extreme_conditioning"))
    old = m.player(b)["weapon"]
    game.select_class(b, new_class)
    assert m.player(b)["weapon"] == old
    for _ in range(5):
        single_shot(m, a, b, head=True)
        if m.player(b)["health"] == 0:
            break
        command(m, a, .08)
    assert m.player(b)["killer"] == a and m.player(b)["respawn"] > 0., m.player(b)
    assert m.stats(a)["kills"] == 1 and m.stats(a)["headshots"] == 1, m.stats(a)
    assert m.stats(ally)["assists"] == 1 and m.stats(b)["deaths"] == 1
    assert m.rules["scores"][m.team] == 1
    game.save("headshot", m.state)
    command(m, a, .45)
    assert m.player(b)["health"] == 0
    m.respawn(b)
    fresh = m.player(b)
    assert fresh["health"] == 100 and fresh["weapon"] == "an94_mp" and fresh["loadout"] == new_class
    assert fresh["sprint_remaining"] > 1.75 * initial["sprint_remaining"], fresh
    pose(m, b)
    ghost = command(m, b, 1.2, movement=[0., 1.])
    assert ghost["status"]["ghosted"], ghost
    quiet = command(m, b, .15, fire=True)
    assert quiet["magazine"] < quiet["capacity"] and quiet["status"]["spotted"] == 0., quiet
    m.park()
    game.select_class(b, kit(primary=initial["weapon"]))
    m.duel(a, b)
    assert m.stats(a)["kills"] == 2
    # Exchange weapons without refilling the dropped magazine or changing the next class.
    dropped, = [d for d in devices(m, b, "Kit") if abs(d["position"][2] - 3.) < .25]
    m.move_to(a, dropped["position"])
    m.step(.5)
    original = m.player(a)
    rounds = original["magazine"] + original["reserve"]
    picked = command(m, a, 1.9, interact=True)
    assert picked["weapon"] == "an94_mp" and picked["magazine"] == quiet["magazine"], picked
    assert picked["loadout"]["primary"] == new_class["primary"] and devices(m, a, "Kit")
    suppressed = command(m, a, .1, fire=True)
    assert suppressed["magazine"] < picked["magazine"] and suppressed["status"]["spotted"] == 0.

    # The next spawn owns the discarded MP7. Its partly spent ammunition
    # should go to reserve without replacing the magazine or filling the pool.
    m.respawn(b)
    m.park()
    discarded, = devices(m, a, "Kit")
    m.move_to(b, discarded["position"])
    before = command(m, b, .5)
    assert before["weapon"] == original["weapon"]
    after = command(m, b, .2, interact=True)
    assert after["reserve"] == before["reserve"] + rounds, (rounds, before, after)
    assert after["magazine"] == before["magazine"] and not devices(m, a, "Kit")
    m.duel(b, a)
    m.respawn(a)
    assert m.player(a)["weapon"] == "mp7_mp"
    return {"ticks": m.ticks, "damage": 100 - wounded["health"], "headshots": m.stats(a)["headshots"],
            "assists": m.stats(ally)["assists"], "respawn_class": fresh["weapon"],
            "picked_up": picked["weapon"], "recovered_rounds": rounds}


def test_final_assist(game):
    """End a one-point match with one MP7 hit and a teammate's melee."""
    m = Match(game, "tdm")
    helper, victim = m.a, m.b
    killer = next(i for i in m.ids if i != helper and m.player(i)["team"] == m.team)
    pose(m, helper)
    pose(m, victim, [8., -.60, 1.5])
    pose(m, killer, [9., -.60, 1.5])
    single_shot(m, helper, victim)
    game.control(helper)
    damage = 100 - m.player(victim)["health"]
    assert 0 < damage < 50 and not m.stats(helper)["assists"], m.player(victim)
    game.save("wounded", m.state)

    command(m, killer, .4, melee=True, **aim(m.player(killer), m.player(victim)["position"]))
    m.win(killer)
    assert m.player(victim)["killer"] == killer and m.stats(victim)["deaths"] == 1
    assert m.stats(killer)["kills"] == 1 and m.stats(killer)["assists"] == 0
    credit = m.stats(helper)
    assert (credit["assists"], credit["score"], credit["xp"], credit["streak"]) == (1, 25, 25, 25), credit
    return {"damage": damage, "helper": helper, "killer": killer, "victim": victim,
            "credit": credit, "winner": m.rules["winner"]}


def test_scope_reload(game):
    """Hold aim through a miss and magazine reload on a variable-zoom DSR."""
    shooter, opponent = [p["id"] for p in game.state()["players"]]
    stages = {}

    def step(name, ticks, **controls):
        game.control(shooter, **controls)
        state = game.step(ticks)
        stages[name] = next(p for p in state["players"] if p["id"] == shooter)
        return stages[name]

    game.control(shooter)
    game.control(opponent)
    game.place(shooter, [8., -.60, 3.])
    game.place(opponent, [8., -.60, 4.])
    game.step(90)
    game.select_class(shooter, kit(primary="dsr50_mp", attachments=("vzoom", "silencer")))
    game.control(opponent, melee=True, pitch=-.18)
    assert step("dead", 45)["health"] == 0
    game.control(opponent)
    game.place(opponent, [-34., -.60, 9.5])
    fresh = step("fresh", 180)
    assert fresh["weapon"] == "dsr50_mp", fresh
    game.place(shooter, [8., -.60, 4.])
    aim = step("aim", 55, ads=True, pitch=.8)
    assert aim["ads"] > .99
    zoom = step("zoom", 2, ads=True, pitch=.8, alternate=True)
    assert zoom["ads"] > .99 and zoom["weapon"] == fresh["weapon"], zoom
    miss = step("miss", 2, ads=True, pitch=.8, fire=True)
    assert miss["magazine"] == fresh["magazine"] - 1 and miss["hit_marker"] == 0, miss
    other = next(p for p in game.state()["players"] if p["id"] == opponent)
    assert other["health"] == 100 and miss["status"]["spotted"] == 0, miss
    step("rechamber", 105, ads=True, pitch=.8)
    during = step("reload", 45, ads=True, pitch=.8, reload=True)
    assert "Reloading" in during["action"] and during["ads"] < .05, during
    assert during["magazine"] == miss["magazine"]
    back = step("back", 240, ads=True, pitch=.8)
    assert back["ads"] > .99 and back["magazine"] == fresh["magazine"], back
    assert back["reserve"] == fresh["reserve"] - 1
    step("swap", 2, cycle=True)
    side = step("sidearm", 120)
    assert side["weapon"] == "fiveseven_mp" and side["ads"] < .01, side
    game.save("stages", stages)
    return {"weapon": fresh["weapon"], "miss_ammo": miss["magazine"], "ads_during": during["ads"],
            "ads_restored": back["ads"], "reserve": back["reserve"], "swap": side["weapon"]}


def devices(m, owner, kind):
    return [item for item in m.player(owner)["devices"] if item["kind"] == kind]


def throw(m, owner, tactical=False, *, pitch=-1.36, seconds=1.2, yaw=0.):
    button = "tactical" if tactical else "lethal"
    key = "tactical" if tactical else "grenades"
    before = m.player(owner)[key]
    assert before > 0
    priming = command(m, owner, .08, pitch=pitch, yaw=yaw, **{button: True})
    assert priming["throwing"], priming
    after = command(m, owner, seconds, pitch=pitch, yaw=yaw)
    assert after[key] == before - 1, after
    return after


def countermeasures(m):
    a, b = m.a, m.b
    # Fast Hands returns a cooked enemy grenade and starts a fresh fuse.
    equip(m, kit(lethal="frag_grenade_mp"))
    equip(m, kit(perks=(None, "fast_hands", None)), b)
    pose(m, a)
    command(m, a, 1.75, lethal=True, pitch=-1.48)
    command(m, a, .9, pitch=-1.48)
    grenade, = devices(m, a, "Frag")
    m.place(a, [-30., -.60, 9.5])
    m.move_to(b, grenade["position"])
    returned = command(m, b, .1, interact=True, pitch=-1.48)
    assert not devices(m, a, "Frag") and devices(m, b, "Frag"), returned
    m.place(b, [-33., -.60, 9.5])
    m.step(2.)
    assert devices(m, b, "Frag"), "Fast Hands did not reset the cooked grenade"
    m.step(2.)
    assert not devices(m, b, "Frag")

    # Engineer can retreat during the extended proximity trigger delay.
    equip(m, kit(lethal="claymore_mp"))
    equip(m, kit(perks=(None, None, "engineer")), b)
    pose(m, a)
    throw(m, a, pitch=0.)
    mine, = devices(m, a, "Claymore")
    x, y, z = mine["position"]
    m.place(a, [-30., -.60, 9.5])
    m.place(b, [x, y + .98, z - 1.])
    m.step(.7)
    assert m.player(b)["health"] == 100 and devices(m, a, "Claymore")
    m.place(b, [-33., -.60, 9.5])
    m.step(1.5)
    assert devices(m, a, "Claymore")
    m.place(b, [x, y + .98, z - 1.])
    m.step(2.)
    assert m.player(b)["killer"] == a
    m.respawn(b)

    # Repeat the unprotected tactical scenarios with the defensive classes.
    equip(m, kit(perks=(None, "hard_wired", "tactical_mask")), b)
    for tactical, field in (("emp_grenade_mp", "emp"), ("concussion_grenade_mp", "concussion")):
        equip(m, kit(tactical=tactical))
        pose(m, a)
        pose(m, b, [8., -.60, 2.35])
        throw(m, a, True, seconds=2.2)
        victim = m.player(b)
        if field == "emp":
            assert victim["status"][field] > 0. and not victim["jammed"], victim
        else:
            assert victim["status"][field] == 0. and victim["health"] == 99, victim

    equip(m, kit(perks=(None, "cold_blooded", None)), b)
    equip(m, kit(tactical="sensor_grenade_mp"))
    pose(m, a)
    pose(m, b, [8., -.60, 2.35])
    throw(m, a, True, seconds=2.2)
    assert devices(m, a, "Sensor") and m.player(b)["status"]["spotted"] == 0.
    equip(m, kit(tactical="emp_grenade_mp", perks=(None, "scavenger", None)))
    pose(m, a, [8., -.60, 8.])
    assert throw(m, a, True, seconds=2.2)["tactical"] == 0
    m.duel(a, b)
    assert m.player(a)["tactical"] == 1, "No supplies recovered from enemy equipment"
    m.respawn(b)
    return ["fast_hands", "engineer", "hard_wired", "tactical_mask", "cold_blooded", "scavenger"]


def hack_sensor(m):
    hacker, owner = m.a, m.b
    ally = next(i for i in m.ids if i != hacker and m.player(i)["team"] == m.team)
    equip(m, kit(tactical="pda_hack_mp"))
    equip(m, kit(tactical="sensor_grenade_mp"), owner)
    pose(m, ally, [8.85, -.60, 2.35])
    pose(m, hacker, [8., -.60, 1.5])
    pose(m, owner)
    throw(m, owner, True)
    sensor, = devices(m, owner, "Sensor")
    assert m.player(ally)["status"]["spotted"] > 0. and m.player(owner)["status"]["spotted"] == 0.

    throw(m, hacker, True, **aim(m.player(hacker), sensor["position"]))
    m.step(.9)  # Let the old reveal expire and a new pulse reach the former owner.
    assert not devices(m, owner, "Sensor") and devices(m, hacker, "Sensor")
    assert m.player(ally)["status"]["spotted"] == 0. and m.player(owner)["status"]["spotted"] > 0.


def cooked_frag(m):
    a = m.a
    pose(m, a)
    cooking = command(m, a, 2., lethal=True)
    assert cooking["throwing"] and cooking["grenades"] == 1
    cooked = command(m, a, 2.3, lethal=True)
    assert cooked["health"] == 0 and cooked["killer"] is None, cooked
    m.respawn(a)
    held = command(m, a, .3, lethal=True)
    assert not held["throwing"] and held["grenades"] == 1, held
    command(m, a, .1)


def stuck_semtex(m):
    a, b = m.a, m.b
    ally = next(i for i in m.ids if i != a and m.player(i)["team"] == m.team)
    equip(m, kit(lethal="sticky_grenade_mp"))
    pose(m, a)
    pose(m, b, [8., -.60, 1.5])
    throw(m, a, pitch=-.22, seconds=.8)
    stuck, = devices(m, a, "Semtex")
    assert math.dist(stuck["position"], m.player(b)["position"]) < 1., stuck

    # Follow the living target, then stay at the death site through respawn.
    m.place(b, [8., -.60, 2.])
    m.place(ally, [8., -.60, 3.])
    command(m, ally, .18, melee=True, pitch=-.18)
    assert m.player(b)["health"] == 0 and m.player(b)["killer"] == ally
    dropped, = devices(m, a, "Semtex")
    assert abs(dropped["position"][2] - stuck["position"][2] - .5) < .05
    m.park()
    m.step(m.player(b)["respawn"] + .06)
    assert m.player(b)["health"] == 100
    after, = devices(m, a, "Semtex")
    assert math.dist(dropped["position"], after["position"]) < .05, (dropped, after)
    m.step(.4)
    assert not devices(m, a, "Semtex") and m.player(b)["health"] == 100


def smoke_sightline(m):
    """Release the same bot down the same lane, first through smoke and then in clear air."""
    owner, bot = m.a, m.enemies[1]
    equip(m, kit(tactical="willy_pete_mp"))
    equip(m, kit(lethal="frag_grenade_mp"), bot)
    pose(m, owner)
    throw(m, owner, True)
    pose(m, owner, [8., -.60, 1.5])
    lane = [8., -.60, 7.]
    pose(m, bot, lane)
    smoke, = devices(m, owner, "Smoke")
    assert not smoke["in_flight"] and math.dist(smoke["position"], m.player(owner)["position"]) < 4.
    start = m.player(bot)
    assert start["bot"] and start["magazine"] == start["capacity"]
    m.game.release(bot)
    m.step(.85)
    covered = m.player(bot)
    travel = math.dist(start["position"], covered["position"])
    assert travel > .5 and devices(m, owner, "Smoke"), covered
    assert covered["magazine"] == start["magazine"] and m.player(owner)["health"] == 100, covered
    m.game.save("smoke-blocked", m.state)

    pose(m, bot, lane)
    m.step(12.5)
    assert not devices(m, owner, "Smoke")
    m.game.release(bot)
    for _ in range(20):
        m.step(.1)
        if m.player(owner)["health"] < 100:
            break
    m.game.control(bot)
    clear = m.player(bot)
    damage = 100 - m.player(owner)["health"]
    assert clear["magazine"] < start["magazine"] and damage > 0, (clear, m.player(owner))
    m.game.save("smoke-cleared", m.state)
    m.park()
    return {"bot": bot, "covered_travel_m": travel, "clear_damage": damage}


def hacked_trophy(m):
    """Steal a Trophy, exhaust both charges, then repeat the throw without protection."""
    hacker, owner, teammate = m.a, m.b, m.enemies[1]
    equip(m, kit(tactical="pda_hack_mp"))
    loadout = kit(tactical="trophy_system_mp", lethal="frag_grenade_mp")
    loadout["lethal"] *= 2
    loadout["wildcards"] = ["danger_close"]
    equip(m, loadout, owner)
    pose(m, owner)
    throw(m, owner, True)
    sentry, = devices(m, owner, "Trophy")
    lane = [8., -.60, 7.]
    m.place(owner, lane)
    pose(m, hacker, [8., -.60, 1.5])
    throw(m, hacker, True, **aim(m.player(hacker), sentry["position"]))
    stolen, = devices(m, hacker, "Trophy")
    assert not devices(m, owner, "Trophy") and stolen["id"] == sentry["id"]
    for remaining in (1, 0):
        throw(m, owner, pitch=-.45)
        assert not devices(m, owner, "Frag") and m.player(owner)["health"] == 100
        assert len(devices(m, hacker, "Trophy")) == remaining
        m.game.save(f"trophy-{remaining}-left", m.state)
        m.step(.4)
    m.place(owner, [-34., -.60, 9.5])
    pose(m, teammate, lane)
    throw(m, teammate, pitch=-.45)
    frag, = devices(m, teammate, "Frag")
    m.game.save("trophy-exhausted", m.state)
    return {"intercepted": 2, "unblocked_frag": frag["id"]}


def test_equipment(game):
    m = Match(game, "tdm")
    a, b = m.a, m.b
    checked = []

    def checked_item(item):
        checked.append(item)
        game.save("used", {"ticks": m.ticks, "equipment": checked})

    cooked_frag(m)
    checked_item("frag_grenade_mp")

    equip(m, kit(lethal="sticky_grenade_mp", perks=("flak_jacket", None, None)))
    pose(m, a)
    sticky = throw(m, a, seconds=.9)
    assert devices(m, a, "Semtex") and sticky["health"] == 100
    m.step(2.)
    assert 0 < m.player(a)["health"] < 100 and not devices(m, a, "Semtex"), m.player(a)
    stuck_semtex(m)
    checked_item("sticky_grenade_mp")

    equip(m, kit(lethal="hatchet_mp"))
    m.duel(a, b, "lethal")
    assert m.player(a)["grenades"] == 0
    checked_item("hatchet_mp")

    for item, kind in (("bouncingbetty_mp", "Betty"), ("satchel_charge_mp", "C4"), ("claymore_mp", "Claymore")):
        equip(m, kit(lethal=item))
        pose(m, a)
        throw(m, a, pitch=0. if kind == "Claymore" else -1.28)
        charge, = devices(m, a, kind)
        x, y, z = charge["position"]
        m.place(a, [-28., -.60, 9.5])
        m.place(b, [x, y + .98, z - 1.])
        if kind == "C4":
            command(m, a, .35, lethal=True)
        else:
            m.step(.4)
        assert m.player(b)["health"] == 0 and m.player(b)["killer"] == a, (item, m.player(b))
        checked_item(item)
        m.respawn(b)

    for item, status in (("concussion_grenade_mp", "concussion"), ("flash_grenade_mp", "flash"),
                         ("emp_grenade_mp", "emp"), ("sensor_grenade_mp", "spotted"),
                         ("proximity_grenade_mp", "concussion")):
        equip(m, kit(tactical=item))
        pose(m, a)
        pose(m, b, [8., -.60, 2.35])
        throw(m, a, True, seconds=2.2)
        victim = m.player(b)
        assert victim["status"][status] > 0., (item, victim)
        if status == "emp":
            assert victim["jammed"]
        checked_item(item)
        m.step(6.)

    smoke = smoke_sightline(m)
    checked_item("willy_pete_mp")

    equip(m, kit(tactical="tactical_insertion_mp"))
    pose(m, a, [8., -.60, 8.])
    insertion = m.player(a)["position"]
    throw(m, a, True, seconds=2.4)
    assert devices(m, a, "Insertion")
    m.duel(b, a)
    m.respawn(a)
    assert math.dist(m.player(a)["position"], insertion) < .2, m.player(a)
    assert not devices(m, a, "Insertion")
    checked_item("tactical_insertion_mp")

    perks = countermeasures(m)
    hack_sensor(m)

    trophy = hacked_trophy(m)
    checked_item("trophy_system_mp")
    checked_item("pda_hack_mp")

    catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
    assert set(checked) == {item["id"] for item in catalog["lethal"] + catalog["tactical"]}
    return {"ticks": m.ticks, "equipment": checked, "countermeasures": perks,
            "smoke": smoke, "trophy": trophy}


def test_rc_car(game):
    """Earn and drive an RC-XD, then verify the actual kill and its score attribution."""
    m = Match(game, "tdm")
    owner, victim = m.a, m.b
    game.select_streaks(owner, ["rcbomb", "spyplane", "missile_drone"])
    equip(m, kit())
    assert m.stats(owner)["streaks"][0] == "rcbomb" and not m.stats(owner)["ready"][0]
    for _ in range(5):
        m.duel(owner, victim)
    assert m.stats(owner)["ready"][0], m.stats(owner)
    m.respawn(victim)
    pose(m, owner, [8., -.60, 8.])
    pose(m, victim, [8., -.60, 1.5])
    m.step(3.1)  # A newly spawned player is protected from scorestreak damage.
    before = m.stats(owner)
    deaths = m.stats(victim)["deaths"]
    score = m.rules["scores"][m.team]
    pilot = command(m, owner, .05, streak=0)
    start, = devices(m, owner, "Car")
    assert pilot["status"]["remote"]["prop"] == start["id"] and not m.stats(owner)["ready"][0]
    command(m, owner, .65, movement=[0., 1.])
    car, = devices(m, owner, "Car")
    travel = math.dist(start["position"], car["position"])
    assert travel > 4. and math.dist(car["position"], m.player(victim)["position"]) < 1.5, car
    assert m.player(victim)["health"] == 100 and m.player(owner)["health"] == 100
    game.save("driven", m.state)
    exited = command(m, owner, 1 / m.hz, fire=True)
    assert exited["status"]["remote"] is None and not devices(m, owner, "Car"), exited
    assert exited["health"] == 100 and m.player(victim)["killer"] == owner
    assert m.player(victim)["health"] == 0 and m.stats(victim)["deaths"] == deaths + 1
    assert m.rules["scores"][m.team] == score + 1
    delta = {key: m.stats(owner)[key] - before[key] for key in ("kills", "score", "xp")}
    assert delta == {"kills": 1, "score": 25, "xp": 100}, delta
    return {"owner": owner, "victim": victim, "travel_m": travel, "credit": delta}


def test_streaks(game):
    m = Match(game, "tdm")
    a, b = m.a, m.b
    catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
    rewards = [item["id"] for item in catalog["scorestreaks"]]
    # Wait out active support before earning the next set, without idling for
    # long-lived sentry guns after a group that only deployed handheld weapons.
    lifetimes = {
        "spyplane": 30, "counteruav": 30, "spyplane_direction": 45,
        "missile_drone": 20, "supply_drop": 55, "microwave_turret": 90,
        "planemortar": 5, "auto_turret": 90, "ai_tank_drop": 60,
        "helicopter_comlink": 45, "helicopter_guard": 45, "straferun": 18,
        "dogs": 45, "missile_swarm": 20,
    }
    supports = {
        "missile_drone": "Hunter", "supply_drop": "Package", "microwave_turret": "Guardian",
        "planemortar": "Lightning", "auto_turret": "Sentry", "ai_tank_drop": "Tank",
        "helicopter_comlink": "Chopper", "helicopter_guard": "Escort", "straferun": "Warthog",
        "dogs": "Dogs", "missile_swarm": "Swarm",
    }
    triggered = []
    for start in range(0, len(rewards), 3):
        group = rewards[start:start + 3]
        selection = group + rewards[:3 - len(group)]
        game.select_streaks(a, selection)
        loadout = kit(perks=("hardline", None, None))
        if "minigun" in group:
            loadout["secondary"] = None
        equip(m, loadout)
        assert m.stats(a)["streaks"] == selection
        for _ in range(20):
            if all(m.stats(a)["ready"][:len(group)]):
                break
            m.duel(a, b)
        assert all(m.stats(a)["ready"][:len(group)]), (group, m.stats(a))
        m.respawn(b)
        m.park()
        pose(m, a)
        for index, name in enumerate(group):
            command(m, a, .08)
            player = command(m, a, .05, streak=index)
            assert not m.stats(a)["ready"][index], (name, m.stats(a))
            if name == "spyplane":
                assert player["status"]["radar"] > 0.
            elif name == "counteruav":
                assert m.player(b)["jammed"]
            elif name == "spyplane_direction":
                assert player["status"]["satellite"] > 0.
            elif name == "emp":
                assert m.player(b)["status"]["emp"] > 0.
            elif name in ("minigun", "m32"):
                assert player["weapon"] == name + "_mp" and player["slot"] == 2, player
            elif name in ("rcbomb", "remote_missile", "qrdrone", "remote_mortar", "helicopter_player_gunner"):
                assert player["status"]["remote"], (name, player)
                command(m, a, .36, movement=[0., 1.])
                exited = command(m, a, .15, interact=True)
                assert exited["status"]["remote"] is None, (name, exited)
            else:
                assert any(d["streak"] == supports[name] for d in player["devices"]), (name, player)
            triggered.append(name)
            game.save("used", {"ticks": m.ticks, "scorestreaks": triggered, "earned_score": m.stats(a)["score"]})
        command(m, a, .1)
        m.step(1 + max(lifetimes.get(name, 0) for name in group))
        assert not [d for d in m.player(a)["devices"] if d["streak"]], group
        for slot in m.ids:
            m.respawn(slot)
        m.park()
    assert triggered == rewards
    return {"ticks": m.ticks, "scorestreaks": triggered, "earned_score": m.stats(a)["score"]}


def test_bot_sightlines(game):
    """Separate combat decisions from routing. Place two pairs, then let bots play."""
    state = game.state()
    assert len(state["players"]) == 4 and all(p["bot"] for p in state["players"])
    for index, player in enumerate(state["players"]):
        side = player["team"]
        game.place(player["id"], [7.25 + index // 2 * 1.45, -.6, 7. if side == 0 else 1.7],
                   yaw=math.pi if side else 0.)
    shots, deaths, revived = set(), set(), set()
    for _ in range(12):
        state = game.step(30)
        for player in state["players"]:
            slot = player["id"]
            if player["magazine"] < player["capacity"]:
                shots.add(slot)
            if state["rules"]["players"][str(slot)]["deaths"] > 0:
                deaths.add(slot)
                if player["health"] > 0:
                    revived.add(slot)
        if revived and len(shots) >= 2:
            break
    scores = state["rules"]["scores"]
    assert len(shots) >= 2 and deaths and revived and sum(scores) > 0, (shots, deaths, revived, scores)
    return {"ticks": state["tick"], "scores": scores, "shooters": sorted(shots),
            "deaths": sorted(deaths), "revived": sorted(revived)}


def bot_movers(state, starts):
    """Measure horizontal travel within a single life, excluding respawn teleports."""
    for player in state["players"]:
        slot = player["id"]
        x, y, z = player["position"]
        assert all(math.isfinite(v) for v in (x, y, z)), player
        if not player["health"]:
            starts.pop(slot, None)
            continue
        deaths = state["rules"]["players"][str(slot)]["deaths"]
        if slot not in starts or starts[slot][0] != deaths:
            starts[slot] = (deaths, (x, z))
        elif math.dist(starts[slot][1], (x, z)) > 2.:
            yield slot


def test_bot_domination(game):
    """No placement or control overrides. Verify capture credit and every flag payout."""
    state = game.state()
    rules = state["rules"]
    assert rules["mode"] == "dom" and rules["phase"] == "Playing"
    assert len(state["players"]) == 8 and all(p["bot"] for p in state["players"])
    assert [flag["label"] for flag in rules["objectives"]] == ["A", "B", "C"]
    assert all(flag["owner"] is None for flag in rules["objectives"])
    starts = {}
    moved = set(bot_movers(state, starts))
    captures, payouts = [], []
    # Rules advance at 20 Hz. Sample immediately before and after five-second
    # payouts, since captures on that same tick pay on the following cycle.
    period = 5 * 20
    while rules["phase"] == "Playing" and state["tick"] < 120 * game.hz:
        before = rules
        owners = [flag["owner"] for flag in before["objectives"]]
        until = period - before["round_ticks"] % period
        ticks = min(20, until - 1) if until > 1 else 1
        state = game.step(ticks * game.hz // 20)
        rules = state["rules"]
        moved.update(bot_movers(state, starts))
        scores = rules["scores"][:2]
        expected = before["scores"][:2]
        if until == 1:
            expected = [score + owners.count(team) for team, score in enumerate(expected)]
            payouts.append({"tick": state["tick"], "owners": owners, "scores": scores})
        assert scores == expected, (state["tick"], owners, scores, expected)
        for old, flag in zip(owners, rules["objectives"]):
            if flag["owner"] == old:
                continue
            credited = [slot for slot, player in rules["players"].items()
                        if player["team"] == flag["owner"]
                        and player["captures"] > before["players"][slot]["captures"]]
            assert credited, (flag, rules["players"])
            captures.append({"tick": state["tick"], "flag": flag["label"],
                             "team": flag["owner"], "credited": credited})
            game.save("capture", state)
        if until == 1:
            game.save("bot_progress", {"captures": captures, "payouts": payouts, "moved": sorted(moved)})
    assert len(moved) >= 6 and {capture["team"] for capture in captures} == {0, 1}, (moved, captures)
    scores = rules["scores"][:2]
    assert min(scores) > 0 and max(scores) >= rules["settings"]["score_limit"], scores
    winner = None if scores[0] == scores[1] else {"Team": scores.index(max(scores))}
    assert rules["phase"] == "Finished" and rules["winner"] == winner, rules
    return {"ticks": state["tick"], "movers": sorted(moved), "captures": captures,
            "payouts": payouts, "winner": winner}


def test_bots(game):
    """No placement or scripted inputs. Finish by score with autonomous opponents."""
    start = game.state()
    assert start["rules"]["phase"] == "Playing" and len(start["players"]) == 8
    assert all(player["bot"] for player in start["players"])
    starts = {}
    moved, shot, deaths = set(bot_movers(start, starts)), set(), Counter()
    revived = set()
    for epoch in range(120):
        state = game.step(2 * game.hz)
        rules = state["rules"]
        moved.update(bot_movers(state, starts))
        for player in state["players"]:
            key = player["id"]
            if player["magazine"] < player["capacity"]:
                shot.add(key)
            deaths[key] = rules["players"][str(key)]["deaths"]
            if deaths[key] and player["health"] > 0:
                revived.add(key)
        if epoch % 5 == 0 or rules["phase"] == "Finished":
            game.save("bot_progress", {
                "ticks": state["tick"], "scores": rules["scores"], "phase": rules["phase"],
                "moved": sorted(moved), "fired": sorted(shot), "respawned": sorted(revived),
                "deaths": dict(deaths),
                "positions": {p["id"]: p["position"] for p in state["players"]},
            })
        if rules["phase"] == "Finished":
            break
    assert len(moved) >= 6 and len(shot) >= 3 and revived, (moved, shot, revived)
    assert rules["phase"] == "Finished" and max(rules["scores"]) >= 8, rules["scores"]
    assert sum(deaths.values()) >= 8 and rules["winner"] is not None
    result = {"ticks": state["tick"], "shooters": len(shot), "movers": len(moved),
              "respawned": len(revived), "deaths": sum(deaths.values()), "scores": rules["scores"]}
    if rules["mode"] == "conf":
        stats = rules["players"].values()
        confirmed = sum(player["captures"] for player in stats)
        denied = sum(player["defends"] for player in stats)
        assert confirmed == sum(rules["scores"])
        assert confirmed + denied <= sum(deaths.values())
        result.update(confirmed=confirmed, denied=denied)
    return result
