"""Capture the unmodified multiplayer AN-94 in daylight and beneath a solid roof."""

import json
import math
from statistics import mean

from PIL import Image, ImageChops, ImageStat

from arsenal import gun
from arsenal_visual import local_rig
from viewmodel import EquipmentCapture, STREET, _camera, _crop, _player


# Ground -1.45 m, solid ceiling at 1.80 m. The camera looks down an open
# stretch on the ground floor of the two-storey house beside the truck.
INDOOR = [18.5, -.50, -2.3]
# Interior of the rear cover, clear of numerals, seams, sights and the HUD.
COVER = (1320 / 1920, 865 / 1080, 1440 / 1920, 955 / 1080)


def comparison_profile(profile, dlss="off"):
    """Pin the requested DLSS setting only inside this comparison's temporary profile."""
    settings = profile / "Origins" / "settings.json"
    settings.parent.mkdir(parents=True, exist_ok=True)
    settings.write_text(json.dumps({"version": 2, "graphics_defaults_revision": 1,
                                   "renderer": "original", "dlss": dlss,
                                   "ray_reconstruction": False}), encoding="utf-8")


def _resolution(renderer, size, dlss="off"):
    resolution = renderer.get("resolution")
    assert resolution, "Missing render-camera resolution"
    assert renderer["mode"] == "original", renderer["mode"]
    if dlss != "default":
        expected = {"off": "off", "quality": "Quality", "ultra_performance": "UltraPerformance"}[dlss]
        assert resolution["dlss"] == expected, f"Requested {dlss}, got {resolution}"
    assert resolution["ray_reconstruction"] is False and math.isfinite(resolution["mip_bias"]), resolution
    assert tuple(resolution["output"]) == tuple(size) == (1920, 1080), (
        f"AN-94 comparison requires 1920x1080 output, got {resolution}, capture {size}")
    if resolution["dlss"] == "off":
        assert tuple(resolution["render"]) == tuple(size), resolution
    else:
        w, h = resolution["render"]
        assert 0 < w < size[0] and 0 < h < size[1] and abs(w - h * 16 / 9) < 2, resolution
    return resolution


def _tritium(image, daylight):
    """Measure both rear sight marks and the metal under each glow's black corners."""
    assert image.size == (1920, 1080)
    rgb = image.convert("RGB")
    marks = []
    for anchor in (893, 1027):
        red = [(x, y) for x in range(anchor - 15, anchor + 16) for y in range(548, 579)
               if (pixel := rgb.getpixel((x, y)))[0] - max(pixel[1:]) >= 85]
        assert 150 <= len(red) <= 550, f"Missing or bloated tritium mark at {anchor}: {len(red)} px"
        cx, cy = (round(mean(axis)) for axis in zip(*red))
        assert abs(cx - anchor) <= 4 and abs(cy - 563) <= 4, (cx, cy)
        # Outer corners of the 30 px glow plane should transmit the metal.
        # Compare green with the same surface below to avoid red bloom.
        corners = mean(rgb.getpixel((cx + x, cy + y))[1]
                       for x in range(-13, 14) for y in range(-13, 14)
                       if x*x + y*y > 11*11)
        metal = mean(rgb.getpixel((cx + x, cy + y))[1]
                     for x in range(-12, 13) for y in range(16, 22))
        if daylight:
            assert metal > 10 and corners >= .4 * metal, (
                f"Opaque tritium surround at {anchor}: {corners:.1f} vs {metal:.1f} green")
        marks.append({"center": [cx, cy], "red_pixels": len(red), "corner_green": corners,
                      "metal_green": metal})
    return marks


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


def validate(game, dlss="off"):
    camera = EquipmentCapture(game)
    rows, images = {}, camera.images
    report = {"images": images, "poses": rows, "weapon": "an94_mp", "requested_dlss": dlss,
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
            visible, hidden = images[name], images[name + "-hidden"]
            with Image.open(visible) as image:
                size = image.size
                resolution = _resolution(state["renderer"], size, dlss)
                if aimed:
                    marks = _tritium(image, scene == "outdoor")
            box = (.447, .63, .553, .86) if aimed else (.59, .65, .735, .85)
            rows[name] = {"size": size, "resolution": resolution,
                          "camera": _camera(state), "models": rig["models"],
                          "muzzle": rig["sockets"]["tag_flash"], "gear": state["renderer"]["gear"],
                          "channels": rig.get("channels"),
                          "receiver": _surface(visible, hidden, box)}
            if aimed:
                rows[name]["tritium"] = marks
            else:
                rows[name]["grip"] = _surface(visible, hidden, (.52, .74, .585, .87))
                rows[name]["rear_cover"] = _surface(visible, hidden, COVER)
            game.save("an94", report)
            print(name, resolution, rows[name]["receiver"], flush=True)
        hip, ads = rows[scene + "-hip"], rows[scene + "-ads"]
        assert hip["models"] == ads["models"] == rows["outdoor-hip"]["models"]
        assert math.dist(hip["muzzle"], ads["muzzle"]) > .01
    outside, inside = rows["outdoor-hip"]["gear"], rows["indoor-hip"]["gear"]
    assert outside["ambient"] != inside["ambient"], "No lighting grid change under cover"
    return report
