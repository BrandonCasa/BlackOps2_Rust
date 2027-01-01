"""Controlled BRP poses for the display-resolution weapon pass and indirect lighting."""
import math

from PIL import Image, ImageChops, ImageFilter, ImageStat

from client import ValidationFailure
from look import FOV
from routes import capture


def region(frame, box):
    """Crop a region specified in the reference 1920 by 1080 captures."""
    with Image.open(frame["path"]) as image:
        factors = (image.width / 1920, image.height / 1080) * 2
        return image.crop(tuple(round(v * k) for v, k in zip(box, factors))).convert("RGB")


def detail(frame, box):
    image = region(frame, box).convert("L")
    w, h = image.size
    stats = ImageStat.Stat(image)
    if stats.stddev[0] < 1:
        raise ValidationFailure(f"Flat weapon crop in {frame['path']}")
    differences = [ImageChops.difference(image.crop((x, y, w, h)), image.crop((0, 0, w - x, h - y)))
                   for x, y in ((1, 0), (0, 1))]
    return dict(box=box, luma=stats.mean[0],
                mean_gradient=sum(ImageStat.Stat(d).mean[0] for d in differences) / 2)


def diner_wall(frames):
    # Count each affected pixel only once, regardless of which channel or frame varied.
    wall = [region(frame, (380, 300, 870, 409)) for frame in frames]
    peak = Image.new("L", wall[0].size)
    for a, b in zip(wall, wall[1:]):
        for channel in ImageChops.difference(a, b).split():
            peak = ImageChops.lighter(peak, channel)
    spikes = sum(peak.histogram()[20:])
    pixels = peak.width * peak.height
    # The unfiltered native reference had 7,995 affected pixels out of 53,410.
    if spikes > pixels * 0.05:
        raise ValidationFailure(f"Diner wall flicker across six frames: {spikes}/{pixels}")
    return dict(spikes=spikes, pixels=pixels, threshold=20, rgb=ImageStat.Stat(wall[0]).mean)


def origins_pillar(client):
    feet = [69.900803, -9.340868, -139.801605]
    if math.dist(client.state()["player"]["feet"], feet) > 0.1:
        client.send(dict(op="teleport", feet=feet))
    aim = [feet[0], feet[1] + 1.02, feet[2] + 3]
    client.input(120, aim=aim, label="Look toward the lantern from spawn")
    frames = [capture(client, f"lantern-{i}") for i in range(6)]
    # The opening robot shakes the camera. Measure isolated warm peaks on
    # the gray pillar in each frame instead of differencing moving edges.
    box = (545, 215, 666, 593)
    counts = []
    for frame in frames:
        r, _, b = region(frame, box).split()
        warm = ImageChops.subtract(r, b)
        radius = max(1, round(6 * frame["width"] / 1920))
        excess = ImageChops.subtract(warm, warm.filter(ImageFilter.BoxBlur(radius)))
        counts.append(sum(excess.histogram()[12:]))
    pixels = warm.width * warm.height
    if sum(counts) > pixels * len(frames) * 0.005:
        raise ValidationFailure(f"Warm speckles on the Origins pillar: {counts} per {pixels} pixels")
    return dict(box=box, frames=frames, counts=counts, pixels=pixels, threshold=12, feet=feet, aim=aim)


def scope_frame(client, gun):
    frame = capture(client, f"{gun}-scope")
    # A loaded 480-line scope covers the sides with black and leaves a visible aperture.
    sides = ((120, 260, 285, 630), (1600, 260, 1750, 630))
    if any(max(ImageStat.Stat(region(frame, box)).mean) > 1 for box in sides):
        raise ValidationFailure(f"Missing scope mask in {frame['path']}")
    detail(frame, (784, 360, 1136, 720))
    return frame


def check_scope(client, gun, aim, variable=False):
    # A capture queued after the input completes sees the sight being lowered.
    hold = dict(op="input", ticks=120, held=["aim"], aim=aim)
    commands = [hold]
    if variable:
        commands.extend((dict(hold, ticks=1, held=["aim", "staff_secondary"]), hold))
    receipt = client.send(commands, wait=False)
    state = client.wait(lambda s: s["firing"]["ads"] == 1, seconds=3)
    views = [scope_frame(client, gun + "-wide" if variable else gun)]
    if variable:
        # The selected FOV changes immediately. Capture after the lens finishes moving.
        wide = state["firing"]["ads_fov"]
        zoomed = client.wait(lambda s: s["firing"]["ads_fov"] != wide and
                            math.isclose(s["camera"][FOV], s["firing"]["ads_fov"], abs_tol=.002),
                            seconds=5)
        views.append(scope_frame(client, gun + "-narrow"))
        for frame, sample, source in zip(views, (state, zoomed), (35, 15)):
            actual = sample["firing"]["ads_fov"]
            vertical = math.degrees(2 * math.atan(0.75 * math.tan(math.radians(source) / 2)))
            if abs(actual - vertical) > .001 or abs(sample["camera"][FOV] - vertical) > .002:
                raise ValidationFailure(f"Unexpected {gun} zoom: {actual} vs {vertical}")
            frame["ads_fov"] = actual
    client.wait(lambda _: client.receipt(receipt["request"]["id"])["phase"] == "executed", seconds=5)
    return views


def rendering(client, dlss, reconstruction):
    level = client.state()["map"]
    gun, box = {
        "dierise": ("svu", (1090, 652, 1190, 750)),
        "tranzit": ("m14", (1180, 706, 1345, 790)),
        "buried": ("slowgun", (1195, 856, 1318, 1012)),
        "origins": ("dsr50", (1236, 523, 1355, 590)),
    }[level]
    client.send(dict(op="assist", god=True, points=100000, ammo=True, doors=True))
    client.input(80 if level == "origins" else 60)
    pillar = origins_pillar(client) if level == "origins" else None
    weapon = f"weapon.{gun}_zm"
    client.send(dict(op="loadout", active=weapon))
    state = client.wait(lambda s: s["player"]["weapon"] == weapon and s["firing"]["ready"], seconds=10)
    initial = state["renderer"]
    if level == "dierise":
        feet, aim = [48.489, 86.697, -27.026], [48.539497, 84.442474, -13.855728]
    elif level == "tranzit":
        feet, aim = [213.715988, 1.235141, 144.730209], [221.94, 2.1, 149.68]
    else:
        x, y, z = state["player"]["eye"]
        feet, aim = state["player"]["feet"], [x + 0.2, y - 1.2, z - 11]
    if level in ("dierise", "tranzit"):
        client.send(dict(op="teleport", feet=feet))
    client.input(205, aim=aim, label="Hold a fixed weapon camera")
    frames = [capture(client, f"{gun}-idle-{i}") for i in range(6 if level == "tranzit" else 1)]
    result = dict(session=client.session, weapon=weapon, dlss=dlss, ray_reconstruction=reconstruction,
                  feet=feet, aim=aim, frames=frames, detail=detail(frames[0], box))
    if level == "tranzit":
        result["wall"] = diner_wall(frames)
    if pillar:
        result["pillar"] = pillar
    if gun in ("svu", "dsr50"):
        frames.extend(check_scope(client, gun, aim))
    else:
        client.input(75, ("aim",), aim=aim)
    frames.append(capture(client, f"{gun}-release"))
    client.input(50, aim=aim)
    frames.append(capture(client, f"{gun}-steady"))
    result["steady"] = detail(frames[-1], box)
    state = client.state()
    if (state["session"] != result["session"] or state["player"]["weapon"] != weapon
            or math.dist(state["player"]["feet"], feet) > 0.1):
        raise ValidationFailure("The session, weapon or camera position changed during the rendering check")
    gpu = state["renderer"]
    scaled = dlss not in ("off", "dlaa")
    result["weapon_resolves"] = gpu["weapon_resolves"] - initial["weapon_resolves"]
    if (result["weapon_resolves"] > 0) != scaled:
        raise ValidationFailure(f"Unexpected display-resolution weapon pass for {dlss}: {gpu}")
    if gpu["mode"] != "original":
        if gpu["completed_frames"] <= initial["completed_frames"] or gpu["camera_only_models"] <= 0:
            raise ValidationFailure(f"Missing live ray scene or camera-only weapon meshes: {gpu}")
        if gpu["spatial_denoise"] == reconstruction:
            raise ValidationFailure(f"Incorrect spatial denoiser selection: {gpu}")
        output = [frames[0]["width"], frames[0]["height"]]
        if (gpu["size"] != output) != scaled:
            raise ValidationFailure(f"Unexpected internal size for {dlss}: {gpu['size']} vs {output}")
    if level != "origins":
        rifle = "barretm82_upgraded" if level == "tranzit" else "svu_upgraded"
        weapon = f"weapon.{rifle}_zm"
        client.send(dict(op="loadout", active=weapon, attachment="vzoom"))
        client.wait(lambda s: s["player"]["weapon"] == weapon and s["firing"]["ready"]
                    and s["firing"]["attachment"] == "vzoom", seconds=10)
        client.input(120, aim=aim, label="Settle the mounted variable optic")
        result["zoom"] = check_scope(client, rifle, aim, variable=True)
    return result
