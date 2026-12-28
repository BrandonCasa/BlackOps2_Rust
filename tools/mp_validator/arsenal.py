"""Exercise every class weapon, attachment and camo through BRP in a live TDM."""

import json
from pathlib import Path

from modes import Match

CATALOG = Path(__file__).resolve().parents[2] / "gameplay/multiplayer/arsenal.json"


def gun(weapon, *attachments, camo="none"):
    return {"weapon": weapon, "attachments": list(attachments), "camo": camo}


def loadout(primary=None, secondary=None):
    return dict(primary=primary, secondary=secondary, perks=[[], [], []], lethal=[], tactical=[], wildcards=[])


def coverage(data):
    """Place rare attachments first, then fill any remaining camo/attachment slots."""
    weapons = data["weapons"]
    remaining = {v["id"] for v in data["attachments"]}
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
    camos = [c["id"] for c in data["camos"] if c["id"] != "none"]
    while len(selections) < len(camos):
        selections.append((weapons[len(selections) % len(weapons)], []))
    for index, (weapon, addons) in enumerate(selections):
        chosen = gun(weapon["id"], *addons, camo=camos[index % len(camos)])
        yield loadout(primary=chosen) if weapon["primary"] else loadout(secondary=chosen)


def equip(match, selection):
    slot = match.a
    was = match.player(slot)["loadout"]
    match.game.select_class(slot, selection)
    match.step(.05)
    assert match.player(slot)["loadout"] == was, "Class changed before respawn"
    match.duel(match.b, slot)
    match.respawn(slot)
    match.place(match.b, [-36., -.60, 9.5])
    match.place(slot, [8., -.60, 4.])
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
    assert equip(match, loadout())["weapon"] == "knife_held_mp"
    overkill = loadout(gun("an94_mp", "grip", "reflex", "fmj", camo="gold"), gun("mp7_mp"))
    overkill["wildcards"] = ["overkill", "primary_gunfighter"]
    assert equip(match, overkill)["weapon"] == "an94_mp"
    tested, finishes, mods = set(), set(), set()
    for selection in coverage(data):
        pick = selection["primary"] or selection["secondary"]
        weapon, attachments = pick["weapon"], pick["attachments"]
        dual = "dw" in attachments
        actual = weapon.removesuffix("_mp") + "_dw_mp" if dual else weapon
        state = equip(match, selection)
        assert state["weapon"] == actual, (selection, state)
        assert state["magazine"] == state["capacity"] > 0, state
        assert (state["left_magazine"] is not None) == dual, state
        tested.add(weapon)
        finishes.add(pick["camo"])
        mods.update(attachments)
        # Point away from the other players so explosives do not score extra eliminations.
        match.game.control(slot, pitch=.8, fire=True, ads=dual)
        match.step(.05)
        after = match.player(slot)
        match.game.control(slot)
        if weapon == "fhj18_mp":
            assert after["magazine"] == state["magazine"], "FHJ fired without a lock"
        elif weapon == "riotshield_mp":
            assert after["health"] > 0
        else:
            assert after["magazine"] < state["magazine"], (selection, state, after)
            if dual:
                assert after["left_magazine"] < state["left_magazine"], after
        match.step(.25)
    assert tested == {w["id"] for w in data["weapons"]}
    assert finishes == {c["id"] for c in data["camos"]} - {"none"}
    assert mods == {a["id"] for a in data["attachments"]}

    for addon in ("sf", "gl"):
        chosen = loadout(gun("an94_mp", addon), gun("fiveseven_mp"))
        base = equip(match, chosen)
        match.game.control(slot, alternate=True)
        match.step(.1)
        match.game.control(slot)
        match.step(1.2)
        alt = match.player(slot)
        assert alt["weapon"] == addon + "_an94_mp", alt
        assert alt["magazine"] == (base["magazine"] if addon == "sf" else 1), alt
        match.game.control(slot, alternate=True)
        match.step(.1)
        match.game.control(slot)
        match.step(1.2)
        assert match.player(slot)["weapon"] == "an94_mp"
        match.game.control(slot, cycle=True)
        match.step(.1)
        match.game.control(slot)
        match.step(1.5)
        assert match.player(slot)["weapon"] == "fiveseven_mp"

    rifle = equip(match, loadout(gun("an94_mp", "extclip", "grip", camo="diamond")))
    assert rifle["capacity"] > data["specs"]["an94_mp"]["base"]["magazine"]
    game.control(slot, ads=True)
    match.step(.6)
    assert match.player(slot)["ads"] > .95
    game.control(slot, ads=True, fire=True)
    match.step(.35)
    game.control(slot)
    match.step(.3)
    reduced = match.player(slot)["magazine"]
    assert 0 < reduced < rifle["magazine"]
    game.control(slot, reload=True)
    match.step(.1)
    game.control(slot)
    match.step(4.)
    loaded = match.player(slot)
    assert loaded["magazine"] == rifle["capacity"]
    assert loaded["reserve"] == rifle["reserve"] - rifle["capacity"] + reduced
    game.save("arsenal", dict(weapons=sorted(tested), attachments=sorted(mods), camos=sorted(finishes),
                             final_player=loaded, elapsed_ticks=match.ticks))
    return {"weapons": len(tested), "attachments": len(mods), "camos": len(finishes), "ticks": match.ticks}
