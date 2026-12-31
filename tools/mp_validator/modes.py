"""Headless multiplayer scenarios on Nuketown using only BRP placement, input and fixed ticks."""

import math


def mode_args(mode):
    """Keep the public match defaults unless the scenario needs a shorter round or a modifier."""
    if mode == "modifiers":
        return ["--teams", "3", "--hardcore", "--score-limit", "2", "--time-limit", "90"]
    limits = {
        "tdm": (6, 120),
        "dm": (2, 60),
        "conf": (2, 90),
        "dom": (6, 25),
        "koth": (65, 150),
        "hq": (30, 120),
        "ctf": (1, 60),
        "oneflag": (2, 60),
        "sd": (2, 20),
        "dem": (2, 75),
        "sas": (0, 40),
    }
    if mode not in limits:
        return []
    score, seconds = limits[mode]
    return ["--score-limit", str(score), "--time-limit", str(seconds)]


class Match:
    # Default test geometry in Nuketown. Other exported maps need a clear
    # lane for the scripted respawn duel and separate idle bot locations.
    duel_origin = (8., -.60, 4.)

    @staticmethod
    def parked_position(index):
        return [-36. + 2 * index, -.60, 9.5]

    def __init__(self, game, mode):
        self.game = game
        game.pause(True)
        self.state = game.state()
        self.hz = game.hz
        self.ticks = 0
        assert self.rules["mode"] == mode
        assert self.rules["phase"] == "Playing"
        self.ids = [p["id"] for p in self.state["players"]]
        assert len(self.ids) >= 4, "The mode scenarios need at least four server bots"
        self.a = self.ids[0]
        self.team = self.player(self.a)["team"]
        self.enemies = [i for i in self.ids if i != self.a and
                        (self.rules["settings"]["team_count"] == 1 or self.player(i)["team"] != self.team)]
        self.b = self.enemies[0]
        self.park()

    @property
    def rules(self):
        return self.state["rules"]

    @property
    def objectives(self):
        return self.rules["objectives"]

    @property
    def finished(self):
        return self.rules["phase"] == "Finished"

    def player(self, slot):
        return next(p for p in self.state["players"] if p["id"] == slot)

    def stats(self, slot):
        return self.rules["players"][str(slot)]

    def step(self, seconds):
        ticks = max(1, round(seconds * self.hz))
        while ticks and not self.finished:
            count = min(ticks, 300)
            self.state = self.game.step(count)
            self.ticks += count
            ticks -= count

    def park(self):
        for index, slot in enumerate(self.ids):
            self.game.control(slot)
            if self.player(slot)["health"]:
                self.game.place(slot, self.parked_position(index))
        self.step(0.35)

    def place(self, slot, point, **controls):
        self.game.control(slot, **controls)
        self.game.place(slot, point)

    def move_to(self, slot, ground, **controls):
        x, y, z = ground
        self.place(slot, [x, y + self.player(slot)["height"] / 2 + 0.15, z], **controls)

    def respawn(self, slot):
        for _ in range(48):
            if self.player(slot)["health"] > 0:
                return
            assert self.stats(slot)["lives"], f"Player {slot} eliminated"
            assert not self.finished
            self.step(0.25)
        raise AssertionError(f"Failed to respawn slot {slot} in {self.rules['mode']}")

    def next_round(self):
        assert self.rules["phase"] == "Intermission", self.rules["phase"]
        old = self.rules["round"]
        self.step(self.rules["remaining"] + 0.25)
        assert self.rules["round"] == old + 1
        assert self.rules["phase"] == "Playing"
        for slot in self.ids:
            self.respawn(slot)
        self.park()

    def duel(self, attacker, victim, action="melee", *, friendly=False):
        self.respawn(attacker)
        self.respawn(victim)
        before = self.stats(attacker)["kills"]
        deaths = self.stats(victim)["deaths"]
        weapon = self.player(attacker)["weapon"]
        rocket = action == "fire" and weapon in ("smaw_mp", "usrpg_mp", "crossbow_mp")
        distance = {"melee": 1.0, "fire": 15.0 if rocket else 2.5, "lethal": 2.5}[action]
        # Clear, level lane in the exported map. World yaw zero faces -Z.
        x, y, z = self.duel_origin
        self.place(victim, [x, y, z - distance])
        self.place(attacker, [x, y, z])
        pitch = -math.atan2(0.38, distance)
        firing = action == "fire"
        # ADS is the left trigger on dual weapons. Keep both hands idle while aligning.
        ads = firing and self.player(attacker)["left_magazine"] is None
        self.game.control(attacker, pitch=pitch, ads=ads)
        self.step(0.7)
        for _ in range(10 if firing else 2):
            if self.stats(victim)["deaths"] > deaths:
                break
            assert self.player(attacker)["health"], f"Self damage from {weapon}"
            if firing and not self.player(attacker)["magazine"]:
                self.game.control(attacker, reload=True)
                self.step(0.1)
                self.game.control(attacker, pitch=pitch, ads=ads)
                self.step(3.)
            self.game.control(attacker, pitch=pitch, ads=ads, **{action: True})
            self.step(0.2)
            self.game.control(attacker, pitch=pitch, ads=ads and self.player(attacker)["weapon"] == weapon)
            self.step(1.5 if rocket or action == "lethal" else 0.12 if firing else 0.55)
        self.game.control(attacker)
        assert self.stats(victim)["deaths"] == deaths + 1, (
            action, weapon, self.player(attacker), self.player(victim))
        assert self.stats(attacker)["kills"] == before + (0 if friendly else 1), (action, weapon)

    def win(self, slot):
        assert self.finished, (self.rules["mode"], self.rules["phase"], self.rules["scores"])
        team = self.player(slot)["team"]
        winner = {"Player": slot} if self.rules["settings"]["team_count"] == 1 else {"Team": team}
        assert self.rules["winner"] == winner, (self.rules["winner"], winner)


def deathmatch(m):
    team = m.rules["mode"] == "tdm"
    target = m.rules["settings"]["score_limit"]
    for index in range(target):
        m.duel(m.a, m.b, "fire" if index == 0 else "melee")
        if team:
            assert m.rules["scores"][m.team] == index + 1
        if index == 4 and team and not m.finished:
            assert m.stats(m.a)["ready"][0]
            m.game.control(m.a, streak=0)
            m.step(0.2)
            m.game.control(m.a)
            assert not m.stats(m.a)["ready"][0], "UAV was not spent"
    m.win(m.a)


def confirmed(m):
    denier = m.enemies[1]
    ally = next(i for i in m.ids if i != m.a and m.player(i)["team"] == m.team)
    m.duel(m.a, m.b, "fire")
    assert m.rules["scores"][m.team] == 0 and len(m.objectives) == 1
    m.move_to(denier, m.objectives[0]["position"])
    m.step(0.2)
    assert not m.objectives and m.stats(denier)["defends"] == 1
    m.park()
    m.duel(m.a, m.b, "fire")
    m.respawn(m.b)
    m.park()
    m.step(30.)
    assert not m.objectives and m.rules["scores"][m.team] == 0
    for collector in (ally, m.a):
        m.duel(m.a, m.b, "fire")
        assert len(m.objectives) == 1
        before = m.stats(m.a)["score"]
        m.move_to(collector, m.objectives[0]["position"])
        m.step(0.2)
        assert m.stats(collector)["captures"] == 1
        if collector == ally:
            assert m.stats(m.a)["score"] == before + 25
            m.park()
    m.win(m.a)


def domination(m):
    a = m.objectives[0]["position"]
    m.move_to(m.a, a)
    m.step(2.)
    assert 0 < m.objectives[0]["progress"] < 1
    m.move_to(m.b, [a[0], a[1], a[2] + 1.5])
    m.step(0.5)
    assert m.objectives[0]["contested"]
    m.place(m.b, [-34., -0.60, 9.5])
    m.step(9.)
    assert m.objectives[0]["owner"] == m.team
    assert m.stats(m.a)["captures"] == 1
    for _ in range(m.rules["settings"]["round_limit"]):
        m.step(m.rules["remaining"] + 0.1)
        if m.finished:
            break
        m.next_round()
        assert all(flag["owner"] is None for flag in m.objectives)
        m.move_to(m.a, a)
    assert m.rules["round"] == 2 and m.stats(m.a)["captures"] == 2
    m.win(m.a)


def hardpoint(m):
    start = m.objectives[0]["position"]
    m.place(m.a, [0.5, -0.7, 9.5])
    m.step(2.)
    assert m.rules["scores"][m.team] > 0
    m.place(m.b, [2., -0.7, 9.5])
    m.step(0.2)
    assert m.objectives[0]["contested"]
    points = m.rules["scores"][m.team]
    m.step(2.)
    assert m.rules["scores"][m.team] == points
    m.place(m.b, [-34., -0.60, 9.5])
    m.step(56.)
    assert m.objectives[0]["position"] != start
    m.place(m.a, [-19., -0.5, -12.])
    m.step(m.rules["remaining"] + 0.1)
    m.win(m.a)


def headquarters(m):
    zone = m.objectives[0]
    assert zone["state"] == "Locked"
    m.place(m.a, [-1., -0.7, -3.])
    m.step(30.)
    assert m.objectives[0]["state"] == "Active"
    m.step(20.)
    assert m.objectives[0]["owner"] == m.team
    m.duel(m.b, m.a)
    m.step(3.)
    assert m.player(m.a)["health"] == 0, "HQ defenders cannot respawn"
    m.place(m.b, [-1., -0.7, -3.])
    m.step(20.5)
    assert m.objectives[0]["position"] != zone["position"]
    m.respawn(m.a)
    m.step(m.rules["remaining"] + 0.1)
    m.win(m.a)


def flags(m):
    neutral = m.rules["mode"] == "oneflag"
    settings = m.rules["settings"]
    if not neutral:
        home, enemy = m.rules["bases"][m.team], m.rules["bases"][1 - m.team]
        m.move_to(m.b, home)
        m.move_to(m.a, enemy)
        m.step(0.2)
        m.place(m.b, [8., -0.60, 1.5])
        m.move_to(m.a, home)
        m.step(0.2)
        assert all(o["carrier"] is not None for o in m.objectives)
        assert m.stats(m.a)["captures"] == 0
        m.duel(m.a, m.b, "fire")
        dropped = m.objectives[m.team]
        assert dropped["state"] == "Dropped"
        m.move_to(m.a, dropped["position"])
        m.step(0.2)
        assert m.objectives[m.team]["position"] == home
        assert m.stats(m.a)["defends"] >= 1
    for _ in range(settings["score_limit"] * settings["round_limit"]):
        if m.finished:
            break
        base = m.rules["bases"][1 - m.team if neutral else m.team]
        flag = m.objectives[0 if neutral else 1 - m.team]
        if flag["state"] == "Locked":
            m.step(10.)
        if flag["carrier"] != m.a:
            m.move_to(m.a, flag["position"])
            m.step(0.2)
        assert any(o["carrier"] == m.a for o in m.objectives)
        captures = m.stats(m.a)["captures"]
        if neutral:
            m.move_to(m.a, m.rules["bases"][m.team])
            m.step(0.2)
            assert m.stats(m.a)["captures"] == captures
        m.move_to(m.a, base)
        m.step(0.2)
        assert m.stats(m.a)["captures"] == captures + 1
        if m.rules["phase"] == "Intermission":
            m.next_round()
        elif neutral and not m.finished:
            assert m.objectives[0]["state"] == "Locked"
    m.win(m.a)


def search(m):
    for attempt in range(2):
        bomb = m.objectives[2]
        carrier = bomb["carrier"]
        if carrier is None:
            carrier = m.a
            m.move_to(carrier, bomb["position"])
            m.step(0.2)
        assert m.objectives[2]["carrier"] == carrier
        m.place(carrier, [22.5, -0.5, -14.5], interact=True)
        if attempt == 0:
            m.step(2.)
            assert 0 < m.objectives[0]["progress"] < 1
            m.game.control(carrier)
            m.step(0.2)
            assert m.objectives[0]["progress"] == 0
            m.game.control(carrier, interact=True)
        m.step(5.2)
        assert m.objectives[0]["state"] == "Planted"
        assert 44. < m.rules["remaining"] <= 45., "Clock must show the bomb fuse"
        m.park()
        if attempt == 0:
            m.place(m.b, [22.5, -0.5, -14.5], interact=True)
            m.step(5.2)
            assert m.stats(m.b)["defends"] == 1
        else:
            for attacker in m.ids:
                if m.player(attacker)["team"] == m.team:
                    m.duel(m.b, attacker)
            assert m.rules["phase"] == "Playing", "The planted bomb is still live"
            m.step(m.rules["remaining"] + 0.1)
        assert m.rules["scores"][1 - attempt] == 1
        m.next_round()
    for _ in range(m.rules["settings"]["score_limit"] - 1):
        for enemy in m.enemies:
            m.duel(m.a, enemy)
            assert m.stats(enemy)["lives"] == 0
        if not m.finished:
            m.next_round()
    m.win(m.a)


def demolition(m):
    m.place(m.a, [0., -0.7, 1.], interact=True)
    m.step(5.2)
    assert m.objectives[0]["state"] == "Planted"
    m.park()
    before = m.rules["remaining"]
    m.step(10.)
    assert m.rules["remaining"] == before, "The planted bomb pauses the round clock"
    m.step(35.)
    assert m.objectives[0]["state"] == "Destroyed"
    assert m.rules["remaining"] > before
    m.place(m.a, [22.5, -0.5, -14.5], interact=True)
    m.step(5.2)
    assert m.objectives[1]["state"] == "Planted"
    m.park()
    m.step(45.)
    assert m.rules["scores"][m.team] == 1
    m.next_round()
    m.step(m.rules["remaining"] + 0.1)
    m.win(m.a)


def gun_game(m):
    first = m.player(m.a)["weapon"]
    m.duel(m.a, m.b, "fire")
    assert m.player(m.a)["weapon"] != first
    m.duel(m.b, m.a)
    m.respawn(m.a)
    assert m.stats(m.a)["score"] == 0 and m.player(m.a)["weapon"] == first
    seen = set()
    for tier in range(20):
        weapon = m.player(m.a)["weapon"]
        assert weapon not in seen, (tier, weapon)
        seen.add(weapon)
        m.duel(m.a, m.b, "fire")
        assert m.stats(m.a)["score"] == 10 * (tier + 1)
    m.win(m.a)


def chamber(m):
    from arsenal import validate_wager

    validate_wager(m, "kard_wager_mp")
    assert m.stats(m.a)["bullets"] == m.player(m.a)["magazine"] == 0
    for enemy in m.enemies:
        for lives in (2, 1, 0):
            m.duel(m.a, enemy, "melee" if not m.stats(m.a)["bullets"] else "fire")
            assert m.stats(enemy)["lives"] == lives
            assert m.stats(m.a)["bullets"] == 1
    m.win(m.a)


def sticks(m):
    assert m.player(m.b)["weapon"] == "crossbow_mp"
    m.duel(m.b, m.a, "fire")
    assert m.stats(m.b)["score"] == 10
    m.duel(m.a, m.b, "lethal")
    assert m.stats(m.b)["score"] == 0 and m.stats(m.a)["score"] == 5
    m.game.control(m.a, slot=1)
    m.step(1.5)
    m.game.control(m.a)
    assert m.player(m.a)["weapon"] == "knife_ballistic_mp"
    m.duel(m.a, m.b, "fire")
    assert m.stats(m.a)["score"] == 15
    m.step(m.rules["remaining"] + 0.1)
    m.win(m.a)


def sharpshooter(m):
    from arsenal import validate_wager

    seen = set()
    m.duel(m.a, m.b)
    assert m.stats(m.a)["score"] == 5
    for index in range(7):
        weapon = m.player(m.a)["weapon"]
        assert all(m.player(slot)["weapon"] == weapon for slot in m.ids)
        assert weapon not in seen
        seen.add(weapon)
        if index < 2:
            validate_wager(m, ("m32_wager_mp", "minigun_wager_mp")[index])
        if index < 6:
            m.step(45.)
    m.duel(m.a, m.b)
    assert m.stats(m.a)["score"] == 15, "Final weapon doubles melee points"
    m.step(m.rules["remaining"] + 0.1)
    m.win(m.a)


SCENARIOS = {
    "tdm": deathmatch, "dm": deathmatch, "conf": confirmed, "dom": domination,
    "koth": hardpoint, "hq": headquarters, "ctf": flags, "oneflag": flags,
    "sd": search, "dem": demolition, "gun": gun_game, "oic": chamber,
    "shrp": sharpshooter, "sas": sticks,
}


def test_mode(game, mode):
    match = Match(game, mode)
    SCENARIOS[mode](match)
    return {
        "mode": mode, "winner": match.rules["winner"], "rounds": match.rules["round"],
        "ticks": match.ticks, "kills": sum(p["kills"] for p in match.rules["players"].values()),
    }


def test_objective_render(game):
    """Follow a CTF flag from home to a teammate's back and through a capture."""
    # A graphical app can expose its menu before the map has started ticking.
    game.wait(lambda s: s["tick"] >= 3 and len(s["players"]) >= 4, timeout=120.)
    m = Match(game, "ctf")
    assert m.state["map"] == "mp_nuketown_2020"
    assert m.team == 0 and m.player(m.a)["local"]
    carrier = next(i for i in m.ids if i != m.a and m.player(i)["team"] == m.team)
    flag = m.objectives[1]["position"]
    home = m.rules["bases"][m.team]
    images = {}

    def photograph(name):
        # HUD timers run in Update, outside the fixed ticks advanced by BRP.
        start = game.pause(False)
        game.wait(lambda state: state["tick"] >= start["tick"] + 6)
        m.state = game.pause(True)
        # On first load the renderer can report visible geometry before the
        # skinned meshes and textures have finished uploading to the GPU.
        earliest = m.state["frame"] + (180 if not images else 30)
        subjects = {m.a, m.objectives[1]["carrier"]} - {None}

        def visible(state):
            if state["frame"] < earliest or not state["arsenal"]:
                return False
            actors = [a for a in state["arsenal"]["actors"] if a["id"] in subjects]
            if len(actors) != len(subjects) or not all(
                    a["visible"] and a["ready"] == a["players"] > 0 for a in actors):
                return False
            # No other soldier is in view. The flag must contribute visible geometry
            # beyond the weapon, hands and (during pickup) the carrier's model.
            return state["meshes"]["visible"] > sum(a["meshes"] for a in actors)

        state = game.wait(visible, timeout=120.)
        game.save(name, state)
        images[name] = str(game.screenshot(name))

    # The lane from the west garden to the flag is clear in the exported collision.
    m.place(m.a, [flag[0], flag[1] + 1.05, flag[2] + 3.8], pitch=-0.12)
    m.step(2.)
    assert m.player(m.a)["grounded"] and m.objectives[1]["carrier"] is None
    photograph("enemy-base")
    m.move_to(carrier, flag, yaw=-0.7)
    m.step(0.8)
    assert m.objectives[1]["carrier"] == carrier
    photograph("flag-carrier")
    m.move_to(carrier, home)
    m.step(0.4)
    assert m.stats(carrier)["captures"] == 1 and m.rules["scores"][:2] == [1, 0]
    assert m.objectives[1]["carrier"] is None and m.objectives[1]["position"] == flag
    photograph("flag-returned")
    return {"images": images, "carrier": carrier, "score": m.rules["scores"][:2]}


def test_modifiers(game):
    m = Match(game, "tdm")
    assert m.rules["settings"]["hardcore"]
    teams = [[i for i in m.ids if m.player(i)["team"] == team] for team in range(3)]
    assert [len(members) for members in teams] == [2, 2, 2]
    assert all(m.player(i)["health"] == 30 for i in m.ids)
    attacker, friendly = teams[0]
    m.duel(attacker, friendly, friendly=True)
    assert m.rules["scores"][:3] == [0, 0, 0]
    assert m.stats(friendly)["respawn_delay"] > 8.
    m.step(5.)
    assert m.player(friendly)["health"] == 0
    m.respawn(friendly)
    assert m.player(friendly)["health"] == 30
    m.park()
    m.duel(teams[2][0], teams[1][0], "fire")
    assert m.rules["scores"][:3] == [0, 0, 1]
    m.park()
    m.duel(attacker, teams[1][1])
    m.duel(attacker, teams[2][0])
    m.win(attacker)
    assert m.rules["scores"][:3] == [2, 0, 1]
    return {"teams": 3, "starting_health": 30, "friendly_fire": True, "ticks": m.ticks}
