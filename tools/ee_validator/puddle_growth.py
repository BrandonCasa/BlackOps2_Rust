"""Step a single floor shot from impact through the expanding wet footprint."""
import json
import math

from map_run import MapRun
from perks import _lane
from puddle_union import GUN, _stage


check = MapRun.check
CAPTURES = (0, 2, 9, 21, 42, 54)


def _growth(samples, aim):
    check(len(samples) == CAPTURES[-1] + 1, "Incomplete growth timeline")
    first = samples[0]
    check(math.dist(first["origin"], aim) < .32 and first["normal"][1] > .97,
          f"Floor shot missed its supported target at {aim}")
    for i, row in enumerate(samples):
        seconds = i / 60
        expected = 1.524 - (1.524 - .06) * max(0., 1. - seconds / .8) ** 3
        check(row["tick"] == first["tick"] + i and math.isclose(row["age"], seconds, abs_tol=.001)
              and math.isclose(row["remaining"] + seconds, 24., abs_tol=.001)
              and math.dist(row["origin"], first["origin"]) < .002
              and abs(row["radius"] - expected) < .01,
              f"Discontinuous or delayed liquid spread at +{i} ticks: {row}, expected {expected:.3f} m")
    return {str(i): samples[i]["radius"] for i in CAPTURES}


def _pixels(clean, frames):
    from PIL import ImageChops
    from rendering import region

    def mask(frame):
        # Measure the left flank, away from the bright vertical splash at
        # the impact point and the weapon on the right of the frame.
        r, g, b = region(frame, (400, 500, 780, 710)).split()
        return ImageChops.subtract(ImageChops.darker(r, b), g)

    base = mask(clean)
    previous = -1
    areas = {}
    for i in CAPTURES:
        shot = frames[i]
        gel = shot["gel"]
        check(gel["pools"] == gel["draws_per_frame"] == 1 and gel["completed_frames"] > previous,
              f"No new rendered single-pool frame at +{i}: {gel}")
        previous = gel["completed_frames"]
        added = ImageChops.subtract(mask(shot), base)
        areas[i] = sum(added.histogram()[15:]) / (added.width * added.height)
    check(areas[54] > .25 and areas[2] < .40 * areas[54] and areas[9] < .75 * areas[54]
          and areas[21] > 1.15 * areas[9] and abs(areas[42] - areas[54]) < .15,
          f"Floor pixels did not show an advancing front followed by a stable pool: {areas}")
    return areas


def validate(run):
    client = run.client
    frames, samples = {}, []
    report = dict(session=run.session, frames=frames, samples=samples,
                  assisted=["Equip and protect the shooter", "Stage on level ground", "Step physics while paused"])

    def paused():
        return client.wait(lambda s: run.validate(s)["game_state"] == "Paused", seconds=15, realtime=True)

    try:
        start, forward = _lane(client, run.state()["player"], minimum=4.)
        aim = [a + (b - a) * .2 for a, b in zip(start, forward)]
        aim[1] = start[1]
        report.update(start=start, aim=aim)
        _stage(run, start, aim)
        ready = run.state()
        check(ready["firing"]["weapon"] == GUN and ready["firing"]["ready"]
              and ready["evidence"]["pauses"] == 0 and not ready["sliquifier"]["pools"],
              "Expected a clear floor and a ready Sliquifier before pausing")
        client.send(dict(op="pause"), label="Pause before measuring a single floor impact")
        before = paused()
        report["clean"] = run.capture("growth_clean")
        pending = client.send(dict(op="input", ticks=1, held=["fire"], aim=aim),
                              label="Queue one ordinary floor shot", wait=False)
        steps = 0
        while len(samples) <= CAPTURES[-1]:
            client.send(dict(op="step"), label="Measure liquid spreading over one physics tick")
            state = paused()
            steps += 1
            tick = state["control"]["tick"]
            check(tick == before["control"]["tick"] + steps
                  and math.isclose(state["physics_seconds"] - before["physics_seconds"], steps / 60, abs_tol=1e-6),
                  f"Skipped a physics step at tick {tick}")
            pools, wet = (state["sliquifier"][key] for key in ("pools", "wet"))
            if not pools and not samples and steps <= 3:
                continue
            check(len(pools) == len(wet) == 1 and not state["sliquifier"]["kills"],
                  f"The first floor impact must be wet immediately at tick {tick}: {pools}, {wet}")
            offset = len(samples)
            samples.append(dict(tick=tick, **wet[0]))
            if offset in CAPTURES:
                frame = run.capture(f"growth_{offset:02d}")
                rendered = paused()
                check(rendered["control"]["tick"] == tick, "Gameplay moved during a growth capture")
                frames[offset] = dict(**frame, tick=tick, camera=state["camera"], gel=rendered["renderer"]["gel"])
        fired = client.receipt(pending["request"]["id"])
        check(fired["phase"] == "executed" and fired["executed_tick"] == before["control"]["tick"] + 1
              and state["firing"]["shots"] == before["firing"]["shots"] + 1
              and state["firing"]["magazine"] == before["firing"]["magazine"] - 1,
              "Growth must come from exactly one firing tick and one round")
        radii = _growth(samples, aim)
        coverage = _pixels(report["clean"], frames)
        client.send(dict(op="resume"), label="Resume after measuring the full pool")
        resumed = run.wait(lambda s: s["game_state"] == "Playing", seconds=4)
        pauses = resumed["evidence"]["pauses"]
        check(pauses == steps + 1, f"Unexpected growth pause count: {pauses}")
        result = dict(fire_tick=fired["executed_tick"], impact_tick=samples[0]["tick"],
                      radii_m=radii, area_fraction=coverage, steps=steps, pauses=pauses)
        report["result"] = result
        return result
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (client.report / "puddle-growth.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
