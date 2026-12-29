"""Exercise the live menu and inspect its actual, redacted launch messages over BRP."""
import json
import os
from pathlib import Path


CATALOG = Path(__file__).resolve().parents[2] / "gameplay" / "multiplayer"
MODES = {
    "Team Deathmatch": "tdm", "Free-for-All": "dm", "Domination": "dom",
    "Demolition": "dem", "Kill Confirmed": "conf", "Hardpoint": "koth",
    "Headquarters": "hq", "Capture the Flag": "ctf", "Search & Destroy": "sd",
    "Gun Game": "gun", "One in the Chamber": "oic", "Sharpshooter": "shrp",
    "Sticks and Stones": "sas", "One Flag CTF": "oneflag",
}
ZOMBIES = {
    "Origins": "origins", "TranZit": "tranzit",
    "Die Rise": "dierise", "Buried": "buried",
}
SECRET = "validator-private"


class Menu:
    def __init__(self, game, page="Main Menu"):
        self.game = game
        self.state = game.wait(lambda s: (s.get("menu") or {}).get("page") == page)
        self.images = os.getenv("ORIGINS_MP_MENU_IMAGES") == "1"

    @property
    def ui(self):
        return self.state["menu"]

    def send(self, command, *, error=False):
        sequence = self.ui["sequence"]
        self.state = self.game.menu(command)
        assert SECRET not in json.dumps(self.state), "Private password exposed in BRP state"
        assert self.ui["sequence"] > sequence, "Menu command was dropped"
        assert bool(self.ui["error"]) == error, (self.ui["page"], self.ui["error"])

    def focus(self, label):
        assert label in self.ui["rows"], (self.ui["page"], label, self.ui["rows"])
        index = self.ui["rows"].index(label)
        if self.ui["selected"] != index:
            self.send({"focus": index})
        assert self.ui["selected"] == index

    def choose(self, label, **kwargs):
        self.focus(label)
        self.send("select", **kwargs)

    def value(self, label):
        return self.ui["values"][self.ui["rows"].index(label)]

    def edit(self, label, text):
        self.choose(label)
        assert self.ui["editing"]
        self.send("clear")
        self.send({"text": text})
        self.send("select")
        assert not self.ui["editing"]

    def back(self, title):
        self.send("back")
        assert self.ui["page"] == title, (title, self.ui)

    def launch(self, label, kind):
        self.choose(label)
        payload = self.state["launch"]
        assert payload and payload["type"] == kind, (self.ui, payload)
        return payload

    def capture(self, name):
        if self.images:
            ready = self.state["frame"] + 15
            self.game.wait(lambda s: s["frame"] >= ready)
            self.game.screenshot(name)


def options(menu):
    menu.choose("Options")
    menu.capture("options")
    menu.edit("Player name", "BRP Test")
    assert menu.value("Player name") == "BRP Test"
    menu.choose("Player name")
    menu.send("clear")
    menu.capture("edit-name")
    menu.send("select", error=True)
    menu.back("Options")
    assert menu.value("Player name") == "BRP Test"
    menu.focus("Multiplayer field of view")
    before = menu.value("Multiplayer field of view")
    menu.send("right")
    assert menu.value("Multiplayer field of view") != before
    menu.choose("Controls")
    menu.capture("controls")
    for label in ["Mouse sensitivity", "Aim sensitivity", "Invert mouse Y",
                  "Aim down sights", "Sprint", "Crouch"]:
        before = menu.value(label)
        menu.choose(label)
        assert menu.value(label) != before
    menu.back("Options")
    menu.choose("Key Bindings")
    menu.capture("key-bindings")
    menu.choose("Fire")
    assert menu.ui["capturing"]
    menu.capture("rebinding")
    menu.send({"bind": {"key": "Escape"}}, error=True)
    assert menu.ui["capturing"]
    menu.send({"bind": {"key": "KeyP"}})
    assert not menu.ui["capturing"] and menu.value("Fire") == "P"
    menu.choose("Fire")
    menu.send({"bind": {"mouse": "Left"}})
    menu.back("Options")
    menu.choose("Audio")
    menu.capture("audio")
    for label in ["Master volume", "Sound effects", "Music", "Dialogue", "Subtitles"]:
        menu.focus(label)
        before = menu.value(label)
        menu.send("left" if before != "0%" else "right")
        assert menu.value(label) != before
    menu.back("Options")
    menu.back("Main Menu")


def classes(menu):
    catalog = json.loads((CATALOG / "arsenal.json").read_text(encoding="utf-8"))
    menu.choose("Create a Class")
    assert len(menu.ui["rows"]) == 5
    menu.capture("classes")
    names = menu.ui["rows"]
    menu.choose(names[1])
    menu.capture("edit-class")
    menu.choose("Rename class")
    menu.send("clear")
    menu.send({"text": names[0].lower()})
    menu.send("select", error=True)
    assert menu.ui["editing"]
    menu.back("Edit Class")
    assert menu.value("Rename class") == names[1]
    menu.edit("Rename class", "Marksman")
    assert menu.value("Rename class") == "Marksman"
    preset = menu.ui["values"]
    menu.choose("Clear class")
    assert menu.ui["points"] == 0
    menu.choose("Primary camo", error=True)
    menu.choose("Secondary attachments", error=True)
    menu.choose("Reset to preset")
    assert menu.ui["values"] == preset
    menu.choose("Clear class")
    assert menu.ui["points"] == 0
    menu.choose("Primary")
    primaries = [w["name"] for w in catalog["weapons"] if w["primary"]]
    assert menu.ui["rows"][1:] == primaries
    menu.focus("AN-94")
    menu.capture("primary")
    menu.send("select")
    assert menu.value("Primary") == "AN-94"
    menu.choose("Primary attachments")
    menu.choose("Reflex Sight")
    menu.choose("Fast Mag")
    menu.capture("attachments")
    menu.back("Edit Class")
    assert menu.ui["points"] == 3
    menu.choose("Primary camo")
    assert menu.ui["rows"][1:] == [c["name"] for c in catalog["camos"] if c["id"] != "none"]
    menu.focus("Gold")
    menu.capture("camo")
    menu.send("select")
    assert menu.ui["points"] == 3 and menu.value("Primary camo") == "Gold"
    menu.choose("Secondary")
    secondaries = [w["name"] for w in catalog["weapons"] if not w["primary"]]
    assert menu.ui["rows"][1:] == secondaries
    menu.focus("Five-seven")
    menu.capture("secondary")
    menu.choose("Five-seven")
    menu.choose("Secondary camo")
    menu.choose("Gold")
    assert menu.value("Secondary camo") == "Gold" and menu.ui["points"] == 4
    menu.choose("Secondary attachments")
    menu.choose("Suppressor")
    menu.capture("secondary-attachments")
    menu.choose("Extended Clip", error=True)
    menu.back("Edit Class")
    assert menu.value("Secondary attachments") == "Suppressor" and menu.ui["points"] == 5
    menu.send("clear")
    assert menu.ui["points"] == 4
    menu.choose("Secondary camo")
    menu.choose("Remove")
    assert menu.value("Secondary camo") != "Gold"
    menu.choose("Wildcards")
    menu.choose("Overkill")
    menu.back("Edit Class")
    menu.choose("Secondary")
    permitted = set(primaries + secondaries) - {"AN-94"}
    assert set(menu.ui["rows"][1:]) == permitted
    menu.choose("MP7")
    assert menu.value("Secondary") == "MP7"
    menu.choose("Wildcards")
    menu.choose("Remove")
    menu.choose("Save and equip", error=True)
    menu.choose("Secondary")
    menu.choose("Five-seven")
    assert menu.ui["points"] == 4
    for slot, item in [
        ("Perk 1", "Lightweight"), ("Perk 2", "Toughness"), ("Perk 3", "Dexterity"),
        ("Lethal", "Grenade"), ("Tactical", "Concussion"), ("Wildcards", "Primary Gunfighter"),
    ]:
        menu.choose(slot)
        menu.choose(item)
        menu.capture(slot.lower().replace(" ", "-"))
        menu.back("Edit Class")
        assert menu.value(slot) == item
    assert menu.ui["points"] == 10
    menu.choose("Tactical")
    menu.choose("Concussion")
    menu.back("Edit Class")
    assert menu.ui["points"] == 11
    menu.choose("Save and equip", error=True)
    assert menu.ui["page"] == "Edit Class"
    menu.capture("invalid-loadout")
    menu.choose("Tactical")
    menu.choose("Concussion")
    menu.back("Edit Class")
    menu.capture("pick-10")
    menu.choose("Save and equip")
    assert menu.ui["class"] == 1 and menu.value("Marksman") == "EQUIPPED"
    menu.choose("Marksman")
    assert menu.ui["points"] == 10 and menu.value("Primary camo") == "Gold"
    menu.send("page_down")
    assert menu.ui["selected"] == 10
    menu.send("page_up")
    assert menu.ui["selected"] == 0
    menu.choose("Clear class")
    menu.back("Create a Class")
    assert menu.ui["points"] == 10, "Backing out must discard the uncommitted class"
    menu.back("Multiplayer")
    menu.choose("Scorestreaks")
    equipped = menu.ui["values"]
    menu.capture("scorestreaks")
    menu.choose("Scorestreak 1")
    assert len(menu.ui["rows"]) == len(catalog["scorestreaks"])
    menu.choose(equipped[1], error=True)
    assert menu.ui["page"] == "Choose Scorestreak"
    new = next(label for label in menu.ui["rows"] if label not in equipped)
    menu.focus(new)
    menu.capture("scorestreak-picker")
    menu.send("select")
    assert menu.value("Scorestreak 1") == new
    menu.back("Multiplayer")


def private_matches(menu):
    menu.choose("Private Match")
    menu.capture("private-match")
    menu.choose("Map")
    maps = json.loads((CATALOG / "maps.json").read_text(encoding="utf-8"))
    assert len(maps) == 31 and menu.ui["rows"] == [m["name"] for m in maps]
    for level in maps:
        menu.choose(level["name"])
        assert menu.ui["map"] == level["id"] and menu.value("Map") == level["name"]
        menu.choose("Map")
    menu.focus("Raid")
    menu.capture("map-picker")
    menu.send("select")
    assert menu.ui["map"] == "mp_raid"
    match = menu.launch("Start Match", "multiplayer")
    assert match["map"] == "mp_raid" and match["host"] is None and not match["join"]
    assert match["loadout"]["primary"]["weapon"] == "an94_mp"
    assert match["loadout"]["primary"]["camo"] != "none"
    assert len(match["loadout"]["primary"]["attachments"]) == 2
    menu.choose("Map")
    menu.choose("Nuketown 2025")
    menu.choose("Bots")
    assert menu.value("Bots") == "6"
    for title, mode in MODES.items():
        menu.choose("Game Mode")
        assert set(menu.ui["rows"]) == set(MODES)
        if mode == "koth":
            menu.focus(title)
            menu.capture("modes")
        menu.choose(title)
        assert menu.ui["mode"] == mode
        menu.choose("Edit Game Rules")
        if mode in {"tdm", "conf", "koth"}:
            menu.choose("Teams")
            assert menu.value("Teams") == "3"
            if mode == "tdm":
                menu.capture("multi-team")
        else:
            assert "Teams" not in menu.ui["rows"]
        if mode == "gun":
            for expected in ["Close Quarters", "Marksman", "Random", "Standard"]:
                menu.choose("Weapon set")
                assert menu.value("Weapon set") == expected
            menu.capture("gun-game")
        else:
            assert "Weapon set" not in menu.ui["rows"]
        menu.back("Private Match")
        match = menu.launch("Start Match", "multiplayer")
        assert (match["map"], match["mode"], match["bots"]) == ("mp_nuketown_2020", mode, 6)
    menu.choose("Game Mode")
    menu.choose("Team Deathmatch")
    menu.choose("Edit Game Rules")
    defaults = menu.ui["values"]
    for label in ["Score limit", "Time limit", "Round limit", "Hardcore", "Friendly fire"]:
        before = menu.value(label)
        menu.choose(label)
        assert menu.value(label) != before
    menu.capture("game-rules")
    menu.choose("Restore defaults")
    assert menu.ui["values"] == defaults
    menu.back("Private Match")
    menu.choose("Player limit")
    capacity = int(menu.value("Player limit"))
    menu.choose("Lobby")
    assert menu.value("Lobby") == "Direct IP"
    menu.edit("Password", SECRET)
    assert menu.value("Password") == "Set"
    menu.capture("private-host")
    private = menu.launch("Start Match", "multiplayer")["host"]
    assert private["capacity"] == capacity and not private["public"]
    assert (private["map"], private["mode"], private["bots"]) == ("mp_nuketown_2020", "tdm", 6)
    menu.choose("Lobby")
    assert menu.value("Lobby") == "LAN"
    assert menu.launch("Start Match", "multiplayer")["host"]["public"]
    menu.back("Multiplayer")


def direct_connect(menu, zombies):
    parent = "Zombies" if zombies else "Multiplayer"
    menu.choose("Server Browser")
    menu.choose("Refresh")
    assert menu.value("Password") == "None"
    menu.capture(f"{parent.lower()}-servers")
    menu.choose("Direct Connect")
    menu.edit("Server Address", "0.0.0.0:0")
    menu.choose("Join Server", error=True)
    assert menu.state["launch"] is None
    menu.edit("Server Address", "127.0.0.1:28967")
    menu.edit("Password", SECRET)
    menu.capture(f"{parent.lower()}-direct")
    join = menu.launch("Join Server", "zombies_join" if zombies else "multiplayer")
    if not zombies:
        assert join["join"] and join["host"] is None and join["bots"] == 0
        assert join["loadout"]["primary"]["weapon"] == "an94_mp"
    menu.edit("Server Address", "[::1]:18412")
    assert menu.value("Password") == "None"
    menu.edit("Password", SECRET)
    menu.back("Server Browser")
    assert menu.value("Password") == "None"
    menu.back(parent)


def zombies(menu):
    menu.choose("Zombies")
    menu.capture("zombies")
    for title, zone in ZOMBIES.items():
        menu.choose("Map")
        assert set(menu.ui["rows"]) == set(ZOMBIES)
        if title == "TranZit":
            menu.capture("zombies-maps")
        menu.choose(title)
        assert menu.ui["map"] == zone
        assert menu.launch("Play Solo", "zombies")["map"] == zone
        menu.choose("Host Zombies")
        menu.choose("List on LAN")
        menu.edit("Password", SECRET)
        if title == "Origins":
            menu.capture("zombies-host")
        assert menu.launch("Start Server", "zombies_host")["map"] == zone
        menu.back("Zombies")
    direct_connect(menu, True)
    menu.back("Main Menu")


def test_menu(game):
    menu = Menu(game)
    start = menu.ui["sequence"]
    assert menu.ui["rows"] == ["Multiplayer", "Zombies", "Campaign", "Options", "Quit Game"]
    menu.capture("main-menu")
    menu.send("up")
    assert menu.ui["selected"] == len(menu.ui["rows"]) - 1
    menu.send("down")
    assert menu.ui["selected"] == 0
    menu.choose("Campaign")
    menu.capture("campaign")
    if "Launch in Steam" in menu.ui["rows"]:
        menu.launch("Launch in Steam", "campaign")
    menu.back("Main Menu")
    options(menu)
    menu.choose("Multiplayer")
    menu.capture("multiplayer")
    menu.choose("Combat Record")
    assert menu.value("Player name") == "BRP Test"
    assert menu.value("Stats") == "Career"
    menu.send("right")
    assert menu.value("Stats") == "Team Deathmatch"
    menu.capture("combat-record")
    filters = {menu.value("Stats")}
    for _ in range(len(MODES) - 1):
        menu.send("right")
        filters.add(menu.value("Stats"))
    assert filters == set(MODES)
    menu.send("right")
    assert menu.value("Stats") == "Career"
    menu.choose("Enter Prestige")
    menu.capture("prestige")
    menu.choose("Enter prestige", error=True)
    menu.back("Combat Record")
    menu.back("Multiplayer")
    classes(menu)
    private_matches(menu)
    menu.choose("Public Match")
    menu.capture("public-match")
    menu.choose("Find Match")
    menu.capture("matchmaking")
    menu.choose("Cancel Search")
    assert menu.ui["page"] == "Public Match"
    menu.choose("Find Match")
    menu.choose("Host LAN Match")
    assert menu.ui["page"] == "Private Match" and menu.value("Lobby") == "LAN"
    assert menu.value("Password") == "None"
    menu.back("Public Match")
    menu.back("Multiplayer")
    # A rejected private setup must not prevent a subsequent direct join.
    menu.choose("Private Match")
    menu.choose("Game Mode")
    menu.choose("One in the Chamber")
    menu.choose("Edit Game Rules")
    menu.focus("Round limit")
    menu.send("left")
    assert menu.value("Round limit") == menu.value("Score limit") == "Unlimited"
    menu.back("Private Match")
    menu.choose("Start Match", error=True)
    assert menu.state["launch"] is None
    menu.back("Multiplayer")
    direct_connect(menu, False)
    menu.back("Main Menu")
    zombies(menu)
    menu.send("back")
    menu.capture("quit")
    menu.choose("Cancel")
    assert menu.ui["page"] == "Main Menu"
    menu.choose("Quit Game")
    menu.launch("Quit Game", "quit")
    saves = list(game.profile.rglob("multiplayer.json"))
    assert len(saves) == 1
    profile = json.loads(saves[0].read_text(encoding="utf-8"))
    assert profile["selected"] == 1 and profile["name"] == "BRP Test"
    assert profile["class_names"][1] == "Marksman"
    assert SECRET not in json.dumps(profile)
    return {"commands": menu.ui["sequence"] - start, "profile_saved": True, "launches_intercepted": True}


def test_match_menu(game):
    """Inspect the live match overlay and resume without terminating the match."""
    menu = Menu(game, "Playing")
    menu.send("back")
    assert menu.ui["page"] == "Match Menu"
    menu.capture("match-menu")
    menu.choose("Choose Class")
    assert menu.ui["page"] == "Create a Class"
    menu.capture("match-choose-class")
    previous = menu.ui["class"]
    selected = (previous + 1) % len(menu.ui["rows"])
    menu.choose(menu.ui["rows"][selected])
    assert menu.ui["page"] == "Playing" and menu.ui["class"] == selected
    menu.send("back")
    menu.choose("Options")
    menu.capture("match-options")
    label = "Multiplayer field of view"
    menu.focus(label)
    before = menu.value(label)
    menu.send("right")
    assert menu.value(label) != before
    menu.send("left")
    assert menu.value(label) == before
    menu.choose("Controls")
    menu.back("Options")
    menu.back("Match Menu")
    menu.choose("Leave Match")
    menu.capture("match-leave")
    menu.choose("Cancel")
    assert menu.ui["page"] == "Match Menu" and menu.state["launch"] is None
    menu.choose("Resume")
    assert menu.ui["page"] == "Playing" and menu.state["launch"] is None
    game.wait(lambda s: s["tick"] > menu.state["tick"] + 3)
