"""Capture the unmodified multiplayer AN-94 in daylight and beneath a solid roof."""

import math

from PIL import Image, ImageChops, ImageStat

from arsenal import gun
from arsenal_visual import local_rig
from viewmodel import EquipmentCapture, STREET, _camera, _crop, _player


# Ground -1.45 m, solid ceiling at 1.80 m. The camera looks down an open
# stretch on the ground floor of the two-storey house beside the truck.
INDOOR = [18.5, -.50, -2.3]
# Interior of the rear cover, clear of numerals, seams, sights and the HUD.
COVER = (1320 / 1920, 865 / 1080, 1440 / 1920, 955 / 1080)


def _surface(visible, hidden, box):
    rgb = _crop(visible, box)
    y = rgb.convert("L")
    scene = _crop(hidden, box).convert("L")
    mask = ImageChops.difference(y, scene).point(lambda v: 255 if v >= 15 else 0)
    coverage = ImageStat.Stat(mask).mean[0] / 255
    assert coverage > .20, f"Weapon absent from sample ({coverage:.1%} foreground)"
    # Neighbor-to-neighbor contrast measures fine texture independently of
    # broad highlights. Only compare adjacent pixels on the visible model.
    def sides(im):
        return im.crop((0, 0, im.width - 1, im.height)), im.crop((1, 0, im.width, im.height))

    edges = ImageChops.difference(*sides(y))
    samples = ImageStat.Stat(edges, ImageChops.darker(*sides(mask)))
    assert samples.count[0], "No adjacent weapon pixels"
    detail = samples.mean[0]
    return {"foreground": coverage, "mean_rgb": ImageStat.Stat(rgb, mask).mean,
            "luma_sd": ImageStat.Stat(y, mask).stddev[0], "mean_adjacent_delta": detail}


def validate(game):
    camera = EquipmentCapture(game)
    rows, images = {}, camera.images
    report = {"images": images, "poses": rows, "weapon": "an94_mp",
              "assists": ["BRP class selection, respawn and placement",
                          "Paired paused captures with only local equipment hidden"]}
    selection = gun("an94_mp")
    for scene, position in (("outdoor", STREET), ("indoor", INDOOR)):
        camera.use(selection, position)
        for aimed, label in ((False, "hip"), (True, "ads")):
            name = f"{scene}-{label}"
            state = camera.capture(name, ads=aimed, pair=True)
            rig, player = local_rig(state), _player(state)
            assert rig["gun"] == selection and not rig["coated"] and player["grounded"]
            assert player["magazine"] == 30 and player["signal"] == "Idle"
            assert math.dist(player["position"], position) < .18, player["position"]
            assert state["renderer"]["mode"] == "original"
            visible, hidden = images[name], images[name + "-hidden"]
            with Image.open(visible) as image:
                size = image.size
            box = (.447, .63, .553, .86) if aimed else (.59, .65, .735, .85)
            rows[name] = {"size": size, "camera": _camera(state), "models": rig["models"],
                          "muzzle": rig["sockets"]["tag_flash"], "gear": state["renderer"]["gear"],
                          "channels": rig.get("channels"),
                          "receiver": _surface(visible, hidden, box)}
            if not aimed:
                rows[name]["grip"] = _surface(visible, hidden, (.52, .74, .585, .87))
                rows[name]["rear_cover"] = _surface(visible, hidden, COVER)
            game.save("an94", report)
            print(name, size, rows[name]["receiver"], flush=True)
        hip, ads = rows[scene + "-hip"], rows[scene + "-ads"]
        assert hip["models"] == ads["models"] == rows["outdoor-hip"]["models"]
        assert math.dist(hip["muzzle"], ads["muzzle"]) > .01
    assert all(row["size"] == (1920, 1080) for row in rows.values()), "Expected 1920x1080 captures"
    outside, inside = rows["outdoor-hip"]["gear"], rows["indoor-hip"]["gear"]
    assert outside["ambient"] != inside["ambient"], "No lighting grid change under cover"
    return report
