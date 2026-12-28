"""Check a real first-person rifle, material swap and ADS pose in the Nuketown renderer."""

import math

from arsenal import equip, gun, loadout
from first_person import changed_fraction
from modes import Match


def local_rig(state):
    return next((actor for actor in state["arsenal"]["actors"] if actor["local"]), None)


def validate(game):
    match = Match(game, "tdm")
    slot = match.a
    images = {}
    cameras = {}
    assert match.state["map"] == "mp_nuketown_2020" and match.player(slot)["local"]

    def capture(name, rifle, aimed):
        game.control(slot, pitch=-.035, ads=aimed)
        match.step(.8)
        player = match.player(slot)
        assert player["weapon"] == rifle["weapon"] and player["health"] > 0, player
        assert abs(player["ads"] - int(aimed)) < .01, player

        def ready(state):
            rig = local_rig(state)
            return (rig and rig["gun"] == rifle and rig["ready"] == rig["players"] > 0
                    and rig["visible"] > 0 and "tag_flash" in rig["sockets"])

        # Let Update finish raising the rifle and refresh the HUD between fixed-tick steps.
        game.wait(ready, timeout=90)
        start = game.pause(False)
        game.wait(lambda s: s["tick"] >= start["tick"] + 150 and ready(s), timeout=90)
        match.state = game.pause(True)
        state = game.wait(lambda s: s["frame"] >= match.state["frame"] + 8 and ready(s), timeout=90)
        game.save(name, state)
        player = next(p for p in state["players"] if p["id"] == slot)
        cameras[name] = [*player["position"], player["yaw"], player["pitch"], player["ads"]]
        assert abs(player["ads"] - int(aimed)) < .01, player
        path = game.screenshot(name)
        images[name] = str(path)
        rig = local_rig(state)
        print(f"{path}  {rig['visible']} visible meshes, {rig['coated']} coated", flush=True)
        assert (rig["coated"] > 0) == (rifle["camo"] != "none"), rig
        return rig

    for finish in ("none", "tiger_blue"):
        rifle = gun("an94_mp", camo=finish)
        equip(match, loadout(rifle))
        game.place(slot, [8., -.60, 5.5], pitch=-.035)
        hip = capture(f"an94-{finish}", rifle, False)

    aim = capture("an94-tiger_blue-ads", rifle, True)
    assert hip["models"] == aim["models"] and hip["coated"] == aim["coated"]
    movement = math.dist(hip["sockets"]["tag_flash"], aim["sockets"]["tag_flash"])
    assert movement > .01, f"ADS did not move the rifle muzzle ({movement:.4f} m)"
    assert math.dist(cameras["an94-none"], cameras["an94-tiger_blue"]) < .001, cameras
    pixels = changed_fraction(images["an94-none"], images["an94-tiger_blue"], (.56, .59, .74, .78))
    assert pixels > .06, f"Blue Tiger camo did not reach the framebuffer ({pixels:.3%})"
    return {"images": images, "coated": hip["coated"], "movement_m": movement, "camo_pixels": pixels}
