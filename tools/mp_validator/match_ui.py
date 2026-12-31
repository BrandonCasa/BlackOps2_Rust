"""Hold a scoreboard through real menu transitions, a kill and a class change."""
import time

from combat import command, pose
from hud import COUNTERS, Frame, inspect_frame
from menu import Menu
from modes import Match


PAGES = {
    # Menu status page, displayed heading, first row and vertical spacing.
    "Match Menu": ("MATCH MENU", 195, 48),
    "Leave Match?": ("LEAVE MATCH?", 282, 52),
    "Create a Class": ("CHOOSE CLASS", 155, 43),
}
WEAPONS = {"mp7_mp": "MP7", "mk48_mp": "MK 48"}
COLUMNS = ("score", "kills", "deaths", "assists", "captures", "defends")


def _roster(state):
    rules = state["rules"]
    assert rules["mode"] == "tdm" and rules["phase"] == "Playing"
    players = {actor["id"]: actor for actor in state["players"]}
    local, = [actor["id"] for actor in players.values() if actor["local"]]
    stats = {int(key): value for key, value in rules["players"].items()}
    assert players.keys() == stats.keys()
    order = sorted(stats, key=lambda i: (-stats[i]["score"], -stats[i]["kills"], stats[i]["deaths"], i))
    return players, local, stats, order


def _board(state):
    """Independently rank the TDM roster and compare the actual spawned text."""
    rules = state["rules"]
    players, local, stats, order = _roster(state)
    title = "TEAM DEATHMATCH"
    expected = [title, f"NUKETOWN 2025   /   {title}   /   ROUND {rules['round']}"]
    for index, score in enumerate(rules["scores"][:2]):
        expected.extend([f"TEAM {index+1}", str(score)])
    expected.extend(["PLAYER", *(column.upper() for column in COLUMNS)])
    for slot in order:
        row = stats[slot]
        assert players[slot]["team"] == row["team"]
        expected.extend([str(row["team"] + 1), players[slot]["name"]])
        expected.extend(str(row[column]) for column in COLUMNS)
    expected.append("ESC / START    MATCH MENU")
    actual, = state["match_ui"]["boards"]
    assert actual == expected, {"expected": expected, "board": actual}
    return order.index(local)


def _check_state(state, page, held):
    assert "match_ui" in state, "Missing dev-tools match UI telemetry"
    ui = state["match_ui"]
    assert state["menu"]["page"] == page and state["launch"] is None
    menu = page != "Playing"
    board = held and not menu
    # The HUD reports effective GameInput. The open menu clears gameplay
    # input even while the test driver continues to hold the score key.
    assert ui["scoreboard"] == board and ui["blocked"] == menu, ui
    assert len(ui["boards"]) == int(board), ui
    assert ui["layers"] >= 2 and ui["hidden"] == (ui["layers"] if menu or board else 0), ui
    return _board(state) if board else None


def _stable_capture(before, state, after, page, held):
    assert all(s["paused"] and s["tick"] == before["tick"] for s in (before, state, after)), (
        "Simulation advanced during the match UI readback", before["tick"], state["tick"], after["tick"])
    rank = _check_state(state, page, held)
    assert _check_state(after, page, held) == rank
    assert state["menu"] == after["menu"] and state["match_ui"] == after["match_ui"]
    return rank


def _highlight(frame, count, expected, left, right, top, stride):
    """The orange selection bar must follow the focused row, with no stale copy."""
    coverage = []
    for index in range(count):
        start = top + stride * index
        orange = total = 0
        for y in range(start + 4, start + stride - 6, 3):
            for x in range(left, right, 4):
                r, g, b = frame.pixels[frame.position(x, y)][:3]
                orange += r >= 130 and 25 <= g < .78 * r and b < .65 * g
                total += 1
        coverage.append(round(orange / total, 4))
    assert coverage[expected] > .35 and all(
        amount < .12 for i, amount in enumerate(coverage) if i != expected
    ), {"expected_highlight": expected, "orange_coverage": coverage}
    return coverage


def _score_pixels(frame, state, top):
    """Read all score, kill and death cells, including black text on the orange local row."""
    players, local, stats, order = _roster(state)
    choices = {"0", "1", "100"} | {str(row["score"]) for row in stats.values()}
    scores = []
    for index, slot in enumerate(order):
        ink = "local_stat" if slot == local else "other_stat"
        result = {"name": players[slot]["name"]}
        for column, key in enumerate(COLUMNS[:3]):
            box = (530 + 100 * column, top + 25 * index + 2, 100, 21, 18)
            cell = frame.text(ink, choices, bounds=box)
            assert cell["value"] == str(stats[slot][key]), (slot, key, stats[slot][key], cell)
            result[key] = cell
        scores.append(result)
    return scores


def _pixels(path, state, rank):
    from PIL import Image
    menu = state["menu"]
    with Image.open(path) as image:
        frame = Frame(image)
        if rank is not None or menu["page"] != "Playing":
            counters = {field: frame.counter(field)["value"] for field in COUNTERS}
            assert all(value is None for value in counters.values()), counters
            if rank is not None:
                count = len(state["players"])
                top = (720 - 120 - 52 - 25 * count) // 2 + 120
                return {"local_rank": rank + 1,
                        "scores": _score_pixels(frame, state, top),
                        "highlight": _highlight(frame, count, rank, 145, 1140, top, 25)}
            title, top, stride = PAGES[menu["page"]]
            read = frame.text("menu_title", [item[0] for item in PAGES.values()])
            assert read["value"] == title, (title, read)
            return {"heading": read, "highlight": _highlight(
                frame, len(menu["rows"]), menu["selected"], 95, 552, top, stride)}
        local, = [player for player in state["players"] if player["local"]]
        # The left end of the sloped HUD backing exposes bright scenery.
        # Both weapon labels fit inside its fully shaded right end.
        weapon = frame.text("weapon", WEAPONS.values(), bounds=(1133, 589, 84, 22, 18))
        assert weapon["value"] == WEAPONS[local["weapon"]], (weapon, local["weapon"])
    hud = inspect_frame(path, state)
    assert not hud["errors"], hud
    return {"weapon": weapon, "counters": hud["observed"]}


def _loadout(state, current, selected):
    actor, = [player for player in state["players"] if player["local"]]
    assert actor["weapon"] == current["primary"]["weapon"] and actor["loadout"] == current, actor
    assert state["match_ui"]["selected"] == selected, state["match_ui"]
    assert state["menu"]["class"] == (2 if selected["primary"]["weapon"] == "mk48_mp" else 0)


def validate(game):
    """Use ordinary in-match class selection. Only the next spawn may replace the MP7."""
    match = Match(game, "tdm")
    a, b = match.a, match.b
    assert match.player(a)["local"] and match.state["map"] == "mp_nuketown_2020"
    pose(match, a)
    initial = command(match, a, 1.)["loadout"]
    assert initial["primary"]["weapon"] == "mp7_mp"
    evidence = {
        "assisted": ["player placement", "scripted held scoreboard and combat controls",
                     "menu commands", "paused fixed steps except the menu clock check"],
        "unverified": ["physical keyboard and controller routing", "online matches"],
        "checks": [],
    }

    def capture(label, page="Playing", *, held=False):
        # The scoreboard only refreshes every 150 ms on the real clock.
        before = game.state()
        deadline = time.monotonic() + .22
        state = game.wait(lambda s: s["frame"] >= before["frame"] + 5 and time.monotonic() >= deadline)
        game.save(label, state)
        path = game.screenshot(label)
        after = game.state()
        rank = _stable_capture(before, state, after, page, held)
        pixels = _pixels(path, state, rank)
        match.state = after
        evidence["checks"].append(dict(label=label, tick=state["tick"], image=path.name,
                                       state=label + ".json", page=page, held=held, pixels=pixels))
        game.save("match-ui", evidence)
        return state

    game.call("scoreboard", held=False)
    _loadout(capture("hud-start"), initial, initial)
    game.call("scoreboard", held=True)
    first = capture("board-start", held=True)
    menu = Menu(game, "Playing")
    menu.back("Match Menu")
    capture("menu-held", "Match Menu", held=True)
    # Opening the menu must not freeze the match. Temporarily release only the
    # harness pause and observe ordinary time progression under the open menu.
    game.pause(False)
    try:
        running = game.wait(lambda s: s["tick"] >= first["tick"] + match.hz // 2)
        _check_state(running, "Match Menu", True)
        assert running["rules"]["remaining"] < first["rules"]["remaining"] - .4
        evidence["menu_clock"] = [first["rules"]["remaining"], running["rules"]["remaining"]]
    finally:
        game.pause(True)
    # Resume without reissuing the hold. The same board must reappear,
    # proving that opening the menu masked the key rather than releasing it.
    menu.choose("Resume")
    resumed = capture("resume-held", held=True)
    assert resumed["match_ui"]["boards"] == first["match_ui"]["boards"]
    game.call("scoreboard", held=False)
    menu.back("Match Menu")
    menu.choose("Leave Match")
    capture("confirm-leave", "Leave Match?")
    menu.choose("Cancel")
    menu.choose("Choose Class")
    assert menu.value("Custom 1") == "EQUIPPED" and menu.value("Custom 3") == "Mk 48"
    menu.focus("Custom 3")
    capture("choose-class", "Create a Class")
    menu.send("select")
    match.step(.3)
    queued = capture("class-queued")
    selected = queued["match_ui"]["selected"]
    assert selected["primary"]["weapon"] == "mk48_mp"
    _loadout(queued, initial, selected)

    game.call("scoreboard", held=True)
    restored = capture("board-restored", held=True)
    assert restored["match_ui"]["boards"] == first["match_ui"]["boards"]
    match.duel(b, a)
    assert match.player(a)["health"] == 0
    updated = capture("board-after-kill", held=True)
    assert _board(updated) > _board(first), "Local highlight did not move after the enemy kill"
    game.call("scoreboard", held=False)
    match.respawn(a)
    match.park()
    pose(match, a)
    command(match, a, 2.5)
    spawned = capture("class-spawned")
    _loadout(spawned, selected, selected)
    rounds = match.player(a)["magazine"]
    command(match, a, 1 / match.hz, pitch=.65, fire=True)
    command(match, a, .35)
    assert match.player(a)["magazine"] == rounds - 1
    _loadout(capture("new-weapon-fired"), selected, selected)
    return evidence
