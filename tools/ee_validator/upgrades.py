"""Play the four elemental upgrades using ordinary shots, kills, portals and use prompts."""
from client import ValidationFailure
from preparation import bench_target, enter_portal, leave_portal, stage_near
from routes import capture, distance, fight, target_of, use_target

FAMILY = ("fire", "water", "air", "lightning")
PORTAL = (0, 3, 1, 2)


def enter(client, index):
    enter_portal(client, FAMILY[index], PORTAL[index])


def leave(client, index):
    leave_portal(client, FAMILY[index], PORTAL[index])


def take_staff(client, index):
    state = client.state()
    family = FAMILY[index]
    expected = f"weapon.staff_{family}{'_upgraded' if state['staffs']['charged'][index] else ''}_zm"
    if state["player"]["weapon"] == expected:
        return state
    if any(w["id"] == expected for w in state["player"]["inventory"]):
        client.input(1, ("cycle_weapon",))
    else:
        bench = bench_target(state, f"elemental_staff_{family}")
        stage_near(client, bench, f"{family} pedestal", focus=True, radii=(1.3, 1.8))
        use_target(client, bench, f"Take the {family} staff from its pedestal")
    return client.wait(lambda s: s["player"]["weapon"] == expected and s["firing"]["ready"], seconds=6)


def charger(client, index):
    state = client.state()
    inserted = state["staffs"]["inserted"][index]
    target = target_of(state, "charger", index)
    stage_near(client, target, f"{FAMILY[index]} charger", focus=True,
               radii=(1.3, 1.9), elevation=(0, 2.8))
    after = use_target(client, target, f"{'Retrieve' if inserted else 'Insert'} the {FAMILY[index]} staff")
    if after["staffs"]["inserted"][index] == inserted:
        raise ValidationFailure(f"Charger did not change state for {FAMILY[index]}")
    if inserted and after["player"]["weapon"] != f"weapon.staff_{FAMILY[index]}_upgraded_zm":
        raise ValidationFailure("The upgraded staff did not reach the player's hands")
    return after


def fire_at(client, point, label, wait=65):
    state = client.wait(lambda s: s["firing"]["ready"], seconds=8)
    if not state["firing"]["magazine"]:
        client.input(1, ("reload",))
        client.wait(lambda s: s["firing"]["ready"] and s["firing"]["magazine"], seconds=9)
    client.send([{"op": "input", "aim": point, "held": buttons, "ticks": ticks}
                 for buttons, ticks in ((["aim"], 120), (["aim", "fire"], 1), ([], wait))], label=label)
    return client.state()["staffs"]


def wind(client):
    for i, goal in enumerate((0, 3, 2, 3)):
        p = [285.877 + 2.286 + i * 1.524, -1.7748, 220.0402]
        stage_near(client, {"position": p}, "wind ceiling ring", heights=(-7, -6, -5),
                   elevation=(5, 10), view=p, bullet_view=True)
        for _ in range(5):
            if client.state()["staffs"]["wind"][i] == goal:
                break
            fire_at(client, p, f"Turn wind ring {i}")
    client.wait(lambda s: s["staffs"]["first"][2], seconds=5)
    leave(client, 2)
    for i, point in client.state()["staffs"]["incense"]:
        x, y, z = point
        r = distance(point, [0, 0, 0])
        approach = [x + 4*x/r, y - 1, z + 4*z/r]
        stage_near(client, {"position": approach}, "incense facing excavation",
                   radii=(0.4, 1), heights=(-2, 0, 2), elevation=(-2, 4), view=point, bullet_view=True)
        fire_at(client, point, f"Blow incense {i} toward excavation", 78)
        client.wait(lambda s: s["staffs"]["smoke"][i], seconds=3)


def lightning(client):
    keys = dict(client.state()["staffs"]["keys"])
    stage_near(client, {"position": [246.82, -8.72, 178.38]}, "lightning keyboard", radii=(0.5, 1))
    for i, chord in enumerate(("ace", "egb", "dfa")):
        for note in chord:
            fire_at(client, keys[note], f"Play lightning note {note}")
        client.wait(lambda s: s["staffs"]["chords"] > i, seconds=5)
        client.input(250)
    leave(client, 3)
    for name, goal in zip(("elec", "ice", "village", "air", "start", "tank_platform", "ruins"),
                          (0, 3, 2, 2, 1, 0, 2)):
        panel = target_of(client.state(), "relay", name)
        stage_near(client, panel, name, focus=True, radii=(1, 0.7, 1.2))
        for _ in range((goal - client.state()["staffs"]["relays"][name]) % 4):
            use_target(client, panel, f"Turn {name} electrical panel")


def ice(client):
    for _ in range(6):
        p = client.state()["staffs"]
        point = dict(p["tiles"])[p["ice_value"]]
        stage_near(client, {"position": point}, "ice ceiling tile", view=point, bullet_view=True,
                   heights=(-5, -4, -3), elevation=(3, 9))
        after = fire_at(client, point, f"Flip ice tile {p['ice_value']}", 85)
        if len(after["remaining"]) >= len(p["remaining"]):
            raise ValidationFailure(f"Ice tile {p['ice_value']} did not flip")
    leave(client, 1)
    for i, point in client.state()["staffs"]["stones"]:
        stage_near(client, {"position": point}, "ice stone", radii=(2, 4, 6, 8),
                   heights=(-3, -1, 1), elevation=(-1, 5), view=point, bullet_view=True)
        fire_at(client, point, f"Freeze stone {i}")
        client.wait(lambda s: s["staffs"]["frozen"][i], seconds=3)
        client.input(1, ("cycle_weapon",))
        client.wait(lambda s: "staff" not in s["player"]["weapon"] and s["firing"]["ready"], seconds=6)
        fire_at(client, point, f"Shatter stone {i}")
        client.wait(lambda s: s["staffs"]["broken"][i], seconds=3)
        take_staff(client, 1)


def fire(client):
    grate = target_of(client.state(), "fire_sacrifice_volume")
    stage_near(client, grate, "fire grate", radii=(0.3, 0.6))
    x, y, z = client.state()["player"]["feet"]
    for _ in range(12):
        state = client.state()
        if state["staffs"]["first"][0]:
            break
        kills = state["evidence"]["kills"]
        fight(client, "Kill zombies on the fire grate",
              lambda s: s["evidence"]["kills"] >= kills + 6 or s["staffs"]["first"][0], radius=1.8)
        fire_at(client, [x, y, z - 0.9], "Ignite the grate with the fire staff", 380)
    client.wait(lambda s: s["staffs"]["first"][0], seconds=8)
    leave(client, 0)
    client.input(1, ("reload",))
    client.input(235)
    state = client.state()["staffs"]
    points = [dict(state["church"])[n] for n in state["torches"]]
    # Pick a single firing position before starting the 15-second torch window.
    probes = client.rpc("origins/validator/jump_probes", [
        {"feet": [x, 2.8, z], "velocity": [0, 0, 0], "aim": [x, 2.8, z], "view": p,
         "bullet_view": True, "include_tank": True}
        for x in (9, 12, 15, 18) for z in (64, 66, 68, 70) for p in points])["results"]
    for i in range(0, len(probes), len(points)):
        spots = probes[i:i+len(points)]
        if all(s["landed"] and s["clear"] and s["playable"] and s["view_clear"] for s in spots):
            client.send({"op": "teleport", "feet": spots[0]["staging_feet"]}, label="Stage in the church")
            client.send([{"op": "input", "aim": p, "ticks": n, "held": held}
                         for p in points for n, held in ((120, ["aim"]), (1, ["aim", "fire"]), (30, []))],
                        label="Light the four indicated church torches")
            return
    for point in points:
        stage_near(client, {"position": point}, "church torch", view=point, radii=(1.8, 3),
                   heights=(-2, -1, 0), elevation=(0.2, 3), bullet_view=True)
        fire_at(client, point, "Light church torch", 15)


def align(client, index):
    state = client.wait(lambda s: s["staffs"]["second"][index]
                        and index in dict(s["staffs"]["orbs"]), seconds=50)
    goal = (2, 0, 3, 1)[index]
    for i, value in enumerate(state["staffs"]["rings"]):
        if value == goal:
            continue
        lever = target_of(state, "lever", i)
        stage_near(client, lever, f"excavation lever {i}", radii=(1.3, 2), focus=True)
        for _ in range((value - goal) % 4):
            use_target(client, lever, f"Align excavation ring {i}")
            client.input(65)
    state = client.state()["staffs"]
    if state["rings"] != [goal] * 4:
        raise ValidationFailure(f"Incorrect excavation alignment: {state['rings']}")
    point = dict(state["orbs"])[index]
    stage_near(client, {"position": point}, "excavation orb", view=point, bullet_view=True,
               radii=(2, 3, 4), heights=(-4, -3), elevation=(3, 6))
    fire_at(client, point, f"Shoot the {FAMILY[index]} orb")
    client.wait(lambda s: s["staffs"]["unlocked"][index], seconds=30)


def upgrades(client):
    result = {}
    for index, puzzle in ((1, ice), (2, wind), (3, lightning), (0, fire)):
        take_staff(client, index)
        enter(client, index)
        puzzle(client)
        align(client, index)
        enter(client, index)
        charger(client, index)
        state = fight(client, f"Charge the {FAMILY[index]} staff with 20 souls",
                      lambda s: s["staffs"]["charged"][index])
        if state["staffs"]["souls"][index] != 20:
            raise ValidationFailure("Staff was charged without twenty souls")
        client.input(45)
        result[FAMILY[index]] = capture(client, f"charged-{FAMILY[index]}")
        charger(client, index)
        leave(client, index)
    state = client.wait(lambda s: s["quest"]["stage"] == "PlaceStaffs", seconds=15)
    if len(state["quest"]["upgraded"]) != 4 or any(state["staffs"]["inserted"]):
        raise ValidationFailure("Not all four upgraded staffs were retrieved")
    return result
