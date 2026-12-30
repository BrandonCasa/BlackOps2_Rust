"""Measure an ordinary Die Rise bolt in flight using the existing BRP single-step controls."""
import json
import math

from client import ValidationFailure

# Project weapon metadata, in metres per simulation tick.
STEP = 162.56 / 60


def _sightline(run):
    # Use the same accessible dragon roof as the normal leaper validation.
    run.stage([53.94325, 80.3, -18.712688])
    player = run.state()["player"]
    eye = player["eye"]
    # Probe each side of the path too. A single ray can thread a narrow fence.
    for rise in (.025, .20, .45):
        probes = []
        for i in range(16):
            for offset in (-.05, 0., .05):
                yaw = i * math.tau / 16 + offset
                point = [eye[0] + math.sin(yaw) * 28, eye[1] + 28 * rise,
                         eye[2] - math.cos(yaw) * 28]
                probes.append(dict(feet=player["feet"], aim=point, view=point,
                                   velocity=[0, 0, 0], pose_only=True, include_tank=True))
        results = run.client.rpc("origins/validator/jump_probes", probes, timeout=15)["results"]
        for i in range(0, len(probes), 3):
            if all(row["view_clear"] for row in results[i:i + 3]):
                return probes[i + 1]["view"]
    raise ValidationFailure("No clear 28 m sightline from the dragon roof")


def check_flight(frames):
    """Require a live bolt, a moving emitter and spatially separate drawn droplets."""
    if len(frames) < 4:
        raise ValidationFailure("Need at least four successive in-flight ticks")
    first = frames[0]
    if first["projectile"] is None or first["trail"] is None or first["projectile"] == first["trail"]:
        raise ValidationFailure("Expected a distinct projectile and trail")
    spans = []
    for a, b in zip(frames, frames[1:]):
        if b["tick"] != a["tick"] + 1 or (b["projectile"], b["trail"]) != (a["projectile"], a["trail"]):
            raise ValidationFailure("Flight changed identity or skipped a fixed tick")
        delta = [y - x for x, y in zip(a["bolt"], b["bolt"])]
        step = math.hypot(*delta)
        if not math.isclose(step, STEP, abs_tol=.02) or math.dist(b["bolt"], b["tip"]) > .01:
            raise ValidationFailure(f"Unexpected bolt displacement or detached tip at {b['tick']}")
        # Count only particles immediately behind the moving tip. Leftover muzzle
        # smoke and an old stationary spray cannot satisfy the repeated check.
        trail = []
        for point in b["droplets"]:
            tail = [x - y for x, y in zip(b["bolt"], point)]
            along = sum(t * d for t, d in zip(tail, delta)) / step
            cross = math.hypot(*(t - along * d / step for t, d in zip(tail, delta)))
            if -.12 <= along <= step + .12 and cross < .35:
                trail.append(along)
        if len(trail) < 5 or min(trail) > .4 or max(trail) - min(trail) < 1.5:
            raise ValidationFailure(f"No distributed spray behind live bolt at {b['tick']}: {trail}")
        spans.append(dict(tick=b["tick"], travel=step, droplets=len(trail),
                          trail_m=max(trail) - min(trail)))
    distance = math.dist(first["bolt"], frames[-1]["bolt"])
    if distance < (len(frames) - 1) * STEP - .04:
        raise ValidationFailure("Projectile doubled back instead of crossing the lane")
    return dict(projectile=first["projectile"], trail=first["trail"], distance_m=distance, spans=spans)


def flight(run):
    from sliquifier import floor_pixels

    client = run.client
    report = dict(session=run.session, assisted=["Stage on the dragon roof", "Pause and single-step"],
                  frames=[], captures=[])
    try:
        aim = _sightline(run)
        run.face(aim, minimum=30, label="Sight a clear long-range lane over the roof")
        ready = run.wait(lambda s: s["firing"]["ready"] and not s["sliquifier"]["flight"], seconds=3)
        run.check(ready["game_state"] == "Playing" and ready["evidence"]["pauses"] == 0,
                  "The ordinary floor, chain and player checks must precede any pause")
        client.send(dict(op="pause"), label="Freeze before the long-range Sliquifier shot")

        def paused():
            return client.wait(lambda s: run.validate(s)["game_state"] == "Paused",
                               seconds=15, realtime=True)

        before = paused()
        report.update(eye=before["player"]["eye"], aim=aim, tick=before["control"]["tick"])
        run.check(before["firing"]["weapon"] == "weapon.slipgun_zm", "Need the tested Sliquifier")
        report["clean"] = run.capture("sliquifier_flight_clean")
        pending = client.send(dict(op="input", ticks=1, held=["fire"], aim=aim),
                              label="Queue a single ordinary bolt", wait=False)
        tick = report["tick"]
        for i in range(5):
            client.send(dict(op="step"), label=f"Advance flight by one tick ({i + 1}/5)")
            state = paused()
            tick += 1
            run.check(state["control"]["tick"] == tick, "Paused flight step did not advance one tick")
            run.check(math.isclose(state["physics_seconds"] - before["physics_seconds"],
                                   (i + 1) / 60, abs_tol=1e-6), "Unexpected physics time during flight")
            rows = state["sliquifier"]["flight"]
            run.check(len(rows) == 1 and rows[0]["bolt"] is not None,
                      f"Expected one live projectile at tick {tick}, found {rows}")
            report["frames"].append(dict(tick=tick, **rows[0]))
            if i in (1, 4):
                report["captures"].append(run.capture(f"sliquifier_flight_{i + 1}"))
        receipt = client.receipt(pending["request"]["id"])
        run.check(receipt["phase"] == "executed" and receipt["executed_tick"] == report["tick"] + 1,
                  "The queued firing press was not applied on the first step")
        run.check(state["firing"]["shots"] == before["firing"]["shots"] + 1
                  and state["firing"]["magazine"] == before["firing"]["magazine"] - 1,
                  "The flight must use exactly one round")
        report["result"] = check_flight(report["frames"])
        report["result"]["purple_pixels"] = floor_pixels(report["clean"], report["captures"][0])
        client.send(dict(op="resume"), label="Resume normal time after the five flight samples")
        resumed = run.wait(lambda s: s["game_state"] == "Playing", seconds=3)
        # Entering pause counts once, and each completed step returns to pause.
        pauses = resumed["evidence"]["pauses"]
        run.check(pauses == 6, f"Expected only the flight pause and five fixed steps, saw {pauses}")
        report["result"]["pauses"] = pauses
        return report["result"]
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (client.report / "sliquifier-flight.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
