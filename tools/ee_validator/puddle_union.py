"""Matched views and ordinary player movement through connected floor shots."""

import json
import math
from statistics import median

from client import ValidationFailure
from map_run import MapRun
from perks import _lane
from routes import distance


check = MapRun.check
GUN = "weapon.slipgun_zm"
STRIDE = dict(op="input", ticks=1, held=["forward", "sprint"])


def _layout(run, opening, overlap):
    """Find a standing side view perpendicular to a clear, level sprint lane."""
    client = run.client
    start, view = _lane(client, opening, minimum=5.65)
    dx, dz = ((view[i] - start[i]) / 12 for i in (0, 2))

    def point(along, side=0.):
        return [start[0] + dx * along - dz * side, start[1], start[2] + dz * along + dx * side]

    def probe(poses):
        return client.rpc("origins/validator/jump_probes", poses, timeout=15)["results"]

    # One case overlaps by nearly a metre. The other joins only through
    # smoothing. Both use actual horizontal floor hit coordinates.
    half = 1.05 if overlap else 1.61
    offsets = (1.5, -1.5, 1.75, -1.75) if overlap else (1.05, -1.05, 1.2, -1.2)
    middle = point(3.52)
    near = [point(3.52 + side) for side in (-half, half)]
    stands = [point(3.52, s) for s in offsets]
    ring = [point(4.5 * math.cos(a), 4.5 * math.sin(a)) for a in (i * math.pi / 8 for i in range(16))]
    far = [] if overlap else [p for p in ring if min(distance(p, target) for target in near) > 4.]
    results = probe([dict(feet=[x, y + .35, z], aim=middle, velocity=[0, 0, 0], include_tank=True)
                     for x, y, z in stands + far])

    def supported(p):
        return (p["landed"] is not None and p["clear"] and p["playable"]
                and abs(p["feet"][1] - start[1]) < .08)

    def visible(feet, targets):
        return [p["view_clear"] for p in probe([
            dict(feet=feet, aim=t, view=t, velocity=[0, 0, 0], pose_only=True, include_tank=True)
            for t in targets])]

    # Reject staging poses displaced by a rail or wall and check a small
    # fan around the projectile path in addition to the centre ray.
    sights = [[t[0] + x, t[1], t[2] + z] for t in near + [middle]
              for x, z in ((0., 0.), (.12, 0.), (-.12, 0.), (0., .12), (0., -.12))]
    side = next((p["feet"] for p, desired in zip(results, stands)
                 if supported(p) and distance(p["feet"], desired) < .16
                 and min(distance(p["feet"], t) for t in near) > 1.7
                 and all(visible(p["feet"], sights))), None)
    check(side, f"No supported overhead sightline at {middle}")
    layout = dict(start=start, view=view, side=side, middle=middle, targets=near)
    if overlap:
        return layout
    # Hull resolution can move a proposed target towards the join. Measure
    # the settled position and leave room for projectile collision too.
    isolated = [p["feet"] for p in results[len(stands):] if supported(p)
                and min(distance(p["feet"], target) for target in near) > 3.95]
    isolated.sort(key=lambda p: -min(distance(p, t) for t in near))
    check(isolated, f"No separate floor near {start}")
    third = next((p for p, clear in zip(isolated, visible(start, isolated)) if clear), None)
    check(third, f"No clear sightline to an isolated floor near {start}")
    layout["targets"].append(third)
    return layout


def _stage(run, feet, aim):
    x, y, z = feet
    run.client.send(dict(op="teleport", feet=[x, y + .0254, z]), label="Set up a probed floor viewpoint")
    run.face(aim, minimum=20, label="Settle on the floor and hold the view")
    p = run.state()["player"]
    check(p["grounded"] and math.dist(p["feet"], feet) < .08 and not p["goo_contact"]
          and not p["prone"] and not p["crouched"] and math.hypot(*p["velocity"][::2]) < .05,
          f"Expected a stationary dry viewpoint at {feet}, got {p['feet']}")


def _shot(run, aim, count):
    run.face(aim, minimum=12, label=f"Sight floor shot {count}")
    before = run.wait(lambda s: s["firing"]["ready"], seconds=3)
    check(before["firing"]["weapon"] == GUN and len(before["sliquifier"]["pools"]) == count - 1,
          f"Unexpected weapon or previous pool count before shot {count}")
    press = run.client.input(1, ["fire"], aim=aim, label=f"Fire floor shot {count}")
    tick = press["after"]["tick"]
    run.client.input(60, aim=aim, label="Hold through the impact and spreading liquid")
    state = run.state()
    wet = state["sliquifier"].get("wet", [])
    check(state["firing"]["shots"] == before["firing"]["shots"] + 1
          and state["firing"]["magazine"] == before["firing"]["magazine"] - 1
          and not state["sliquifier"]["kills"] and len(wet) == len(state["sliquifier"]["pools"]) == count,
          f"Shot {count} must consume one round and leave {count} active floor pools, got {wet}")
    pool = min(wet, key=lambda p: math.dist(p["origin"], aim))
    delay = (state["control"]["tick"] - tick) / 60 - pool["age"]
    check(math.dist(pool["origin"], aim) < .42 and -.025 <= delay <= .075
          and abs(pool["radius"] - 1.524) < .03 and pool["normal"][1] > .97
          and abs(pool["remaining"] + pool["age"] - 24.) < .05,
          f"Shot {count} missed its floor or activation window at {aim}: {pool}, delay {delay}")
    return dict(fire_tick=tick, observed_tick=state["control"]["tick"], delay_seconds=delay, pool=pool)


def _rendered(frames, overlap=False):
    last = -1
    controls = (("clean", 0), ("one", 1), ("pair", 2), ("later", 2))
    controls += (("approach", 2), ("floor", 2)) if overlap else (("far_clean", 2), ("far", 3), ("floor", 3))
    for name, count in controls:
        gel = frames[name]["gel"]
        check(gel.get("pools") == count and gel.get("draws_per_frame") == int(count > 0)
              and type(gel.get("completed_frames")) is int and gel["completed_frames"] > last,
              f"Expected {count} wet pools in {int(count > 0)} surface draws for {name}: {gel}")
        last = gel["completed_frames"]
    check(frames["later"]["tick"] >= frames["pair"]["tick"] + 30,
          "Missing elapsed simulation time between held views")


def _images(frames, overlap=False):
    """Sample the join above the crosshair and compare it with both wet interiors."""
    from PIL import ImageChops, ImageStat
    from rendering import region

    # Standing at right angles to the shot line places the join in the
    # middle of the image. Leave the HUD, crosshair and gun out of the strip.
    clean, one, pair, later = [region(frames[k], (530, 437, 1390, 497))
                                for k in ("clean", "one", "pair", "later")]
    check(len({im.size for im in (clean, one, pair, later)}) == 1, "Puddle image dimensions changed")

    def purple(im):
        r, g, b = im.split()
        return ImageChops.subtract(ImageChops.darker(r, b), g)

    def bands(im):
        # Narrow vertical strips detect a dark line even when its neighbours
        # are bright enough to hide it in the average across the entire join.
        w, h = im.size
        return [im.crop((round(i * w / 80), 0, round((i + 1) * w / 80), h)) for i in range(80)]

    def coverage(im):
        change = ImageChops.subtract(purple(im), purple(clean))
        return [sum(b.histogram()[12:]) / (b.width * b.height) for b in bands(change)]

    before = coverage(one)
    halves = [median(before[:18]), median(before[-18:])]
    check(max(halves) > .42 and min(halves) < .25, f"Single shot did not cover only one side: {halves}")
    results = []
    single_light = [ImageStat.Stat(b).median[0] for b in bands(one.convert("L"))]
    for im in (pair, later):
        wet = coverage(im)
        light = [ImageStat.Stat(b).median[0] for b in bands(im.convert("L"))]
        shoulder = median(light[:18] + light[-18:])
        seam = light[26:54]
        check(median(wet[:18]) > .42 and median(wet[-18:]) > .42 and min(wet[26:54]) > .23,
              f"Missing liquid in the join or an interior: {min(wet[26:54]):.3f}")
        check(shoulder > 0 and min(seam) > .55 * shoulder and max(seam) < 1.65 * shoulder,
              f"Dark or overbright join, interior {shoulder}, seam {min(seam)}..{max(seam)}")
        results.append(dict(min_coverage=min(wet[26:54]), interior_luma=shoulder,
                            seam_luma=[min(seam), max(seam)]))
        if overlap:
            # The centre was already fully wet after the first shot. A
            # second layer of opacity darkens it. Two independent circular
            # borders leave bright ridges away from the middle.
            check(median(before[35:45]) > .42, "The first pool did not cover the overlap")
            ratio = median(light[35:45]) / max(1., median(single_light[35:45]))
            check(.72 < ratio < 1.38, f"Overlap changed the same liquid's brightness by {ratio:.2f}x")
            rim = max(light[i] - median(light[i - 6:i + 7]) for i in range(9, 71))
            check(rim < .42 * shoulder, f"An internal rim brightened the overlap by {rim:.1f}")
            results[-1].update(overlap_ratio=ratio, peak_rim_luma=rim)
    delta = ImageChops.difference(pair, later).convert("L")
    changed = sum(delta.histogram()[4:]) / (delta.width * delta.height)
    check(changed > .025, f"No visible change in the held liquid view: {changed:.4f}")
    return dict(single_coverage=halves, joined=results, moving_fraction=changed)


def _cross(receipts, start, pools, overlap=False):
    check(len(receipts) == 60, "Missing joined-liquid input receipts")
    rows = []
    for r in receipts:
        after = r.get("after") or {}
        p = after.get("player") or {}
        action = r.get("request", {}).get("action", {})
        check(r.get("phase") == "executed" and after.get("weapon") == GUN
              and type(after.get("tick")) is int and type(p.get("goo_contact")) is bool
              and all(action.get(k) == v for k, v in STRIDE.items())
              and (not rows or after["tick"] == rows[-1]["tick"] + 1),
              "Missing or interrupted fixed-tick player input across the join")
        rows.append(dict(tick=after["tick"], **p))
    a, b = pools[:2]
    far = None if overlap else pools[2]
    middle = [(u + v) / 2 for u, v in zip(a, b)]
    if overlap:
        check(1.95 < distance(a, b) < 2.25, f"Expected two overlapping shots about 2.1 m apart: {pools}")
    else:
        check(3.048 < distance(a, b) < 3.302 and min(distance(a, far), distance(b, far)) > 3.5,
              f"Expected two adjacent shots and an isolated third: {pools}")
    first, join, last = [min(range(len(rows)), key=lambda i: distance(rows[i]["feet"], target))
                         for target in (a, middle, b)]
    check(distance(rows[0]["feet"], start) < .1 and not rows[0]["goo_contact"]
          and 0 < first < join < last < len(rows) - 1
          and all(distance(rows[i]["feet"], point) < .25
                  for i, point in zip((first, join, last), (a, middle, b))),
          "Player did not run from dry ground through both pools and their midpoint")
    for i, p in enumerate(rows[:last + 1]):
        check(p["grounded"] and p["health"] and not p["crouched"] and not p["prone"]
              and abs(p["feet"][1] - start[1]) < .09 and (far is None or distance(p["feet"], far) > 1.6)
              and (i < first or (p["goo_contact"] and p["sprinting"] and math.hypot(*p["velocity"][::2]) > 3.))
              and (not i or distance(p["feet"], rows[i - 1]["feet"]) < .16),
              f"Invalid footing, gap or discontinuity while crossing at tick {p['tick']}")
    # Contact is calculated from the feet at the start of the movement tick.
    # The next receipt has that contact flag and the new end-of-tick position.
    ticks = [rows[i + 1]["tick"] for i in range(first, last)
             if all((distance(rows[i]["feet"], p) < 1.524) == overlap for p in (a, b))
             and rows[i + 1]["goo_contact"]]
    check(len(ticks) >= (4 if overlap else 1), "No sustained wet contact in the expected join")
    result = dict(first_tick=rows[first]["tick"], join_tick=rows[join]["tick"],
                  second_tick=rows[last]["tick"], contact_ticks=last - first + 1, spacing_m=distance(a, b))
    result["overlap_ticks" if overlap else "bridge_ticks"] = ticks
    return rows, result


def validate(run, *, overlap=False):
    from sliquifier import floor_pixels

    client = run.client
    frames, shots = {}, []
    mode = "puddle-overlap" if overlap else "puddle-union"
    report = dict(session=run.session, mode=mode, frames=frames, shots=shots)

    def capture(name):
        state = run.state()
        frames[name] = dict(**run.capture("puddle_" + name), tick=state["control"]["tick"],
                            camera=state["camera"], feet=state["player"]["feet"],
                            gel=state.get("renderer", {}).get("gel", {}))

    try:
        opening = run.state()["player"]
        if overlap:
            try:
                # The accessible dragon roof offers a second floor material
                # away from the rubble beneath the lobby stairs.
                run.stage([53.94325, 80.3, -18.712688])
                layout = _layout(run, run.state()["player"], True)
            except ValidationFailure as error:
                report["roof_unavailable"] = str(error)
                layout = _layout(run, opening, True)
        else:
            layout = _layout(run, opening, False)
        report["layout"] = layout
        start, middle, targets = (layout[k] for k in ("start", "middle", "targets"))
        _stage(run, layout["side"], middle)
        capture("clean")
        for i, name in enumerate(("one", "pair")):
            shots.append(_shot(run, targets[i], i + 1))
            run.face(middle, minimum=18, label="Look down at the same strip of floor")
            capture(name)
        client.input(30, aim=middle, label="Hold the camera still for a second liquid sample")
        capture("later")
        for name in ("one", "pair", "later"):
            check(all(math.dist(frames[name]["camera"][key], frames["clean"]["camera"][key]) < .015
                      for key in ("position", "forward")), f"Overhead framing changed in {name}")
        if overlap:
            _stage(run, start, middle)
            capture("approach")
        else:
            _stage(run, start, targets[2])
            capture("far_clean")
            shots.append(_shot(run, targets[2], 3))
            capture("far")
        run.face(middle, label="Look along the seam from the start of the sprint lane")
        client.input(1, ["prone"], aim=middle, label="Go prone to inspect the floor-level join")
        client.input(32, aim=middle)
        check(run.state()["player"]["prone"], "Could not reach the floor-level viewpoint")
        capture("floor")
        client.input(1, ["prone"], label="Stand up for the unassisted crossing")
        run.face(layout["view"], minimum=32, label="Face along the lane")
        p = run.state()["player"]
        check(not p["goo_contact"] and not p["prone"] and not p["crouched"] and p["grounded"],
              "Expected a standing dry start before crossing")
        first = client.next_id
        client.send([STRIDE] * 60, label="Sprint through the join with normal player inputs")
        pools = [s["pool"]["origin"] for s in shots]
        receipts = client.receipts(first, 60)
        report["crossing"] = [r.get("after") for r in receipts]
        report["crossing"], result = _cross(receipts, start, pools, overlap)
        check(len(run.state()["sliquifier"]["wet"]) == len(pools), "A pool expired during the crossing")
        _rendered(frames, overlap)
        if not overlap:
            result["isolated"] = floor_pixels(frames["far_clean"], frames["far"])
        result["visual"] = _images(frames, overlap)
        report["result"] = result
        return result
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (client.report / f"{mode}.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
