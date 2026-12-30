"""Launch a visible Origins validator run. Failures retain the paused game."""
import argparse
import csv
import datetime
import json
import os
from pathlib import Path
import socket
import subprocess
import time

from client import Client, GAMEPLAY_SPEEDS, ValidationFailure
from routes import foundation, generators_tank
from combat import combat
from preparation import preparation
from upgrades import upgrades
from finale import FINALE_STAGES, finale

ROUTE = {"foundation": foundation, "generators-tank": generators_tank, "preparation": preparation,
         "upgrades": upgrades, "finale": finale}
MILESTONES = tuple(ROUTE)
STARTS = MILESTONES[:-1] + FINALE_STAGES
ROUTE["combat"] = combat

REPO = Path(__file__).resolve().parents[2]


def checkpoint(client, stage):
    client.send({"op": "assist", "god": True, "points": 100000, "ammo": True,
                 "doors": stage != "generators-tank"})
    client.send({"op": "start_at", "stage": stage}, label=f"Seed prerequisites for {stage}")
    client.input(120, label="Let the staged world settle")
    s = client.state()
    (client.report / "start-state.json").write_text(json.dumps(s, indent=2), encoding="utf-8")
    checks = {"shovel": s["player"]["shovel"]}
    if stage == "preparation":
        checks["first generator"] = s["generators"]["completions"] == 1
        checks["tank part"] = s["parts"]["pieces"]["part.elemental_staff_lightning.upper_staff"]["state"] == "owned"
    if stage in ("upgrades", *FINALE_STAGES):
        checks["power"] = sum(g["state"] == "Active" for g in s["generators"]["sites"].values()) == 6
        checks["packed rifle"] = s["player"]["weapon"] == "weapon.m14_upgraded_zm"
        checks["crafting"] = len(s["crafting"]["crafted"]) == 5 and len(s["crafting"]["consumed"]) == 19
        checks["portals"] = s["portals"]["excavation_open"] and all(s["portals"]["visited"])
    if stage in FINALE_STAGES:
        checks["upgraded staffs"] = all(s["staffs"]["charged"]) and s["staffs"]["souls"] == [20] * 4
        checks["Maxis Drone"] = ("equip_dieseldrone_zm" in s["buildables"]["owned"]) == (stage != "recovery")
        if stage != "rituals":
            checks["rituals"] = all(s["chests"]["complete"]) and s["fists"]["unlocked"] and s["tablet"]["stage"] == 7
        if stage in ("recovery", "fists", "finale", "rift", "ending"):
            checks["seal"] = s["encounter"]["seal"] and s["encounter"]["killed"] == 8
        if stage in ("finale", "rift", "ending"):
            checks["fists"] = s["fists"]["upgraded"]
        if stage in ("rift", "ending"):
            checks["Crazy Place"] = s["player"]["feet"][0] > 200 and all(s["staffs"]["inserted"])
            checks["rift"] = s["finale"]["souls"] == (100 if stage == "ending" else 0)
    if missing := [key for key, ok in checks.items() if not ok]:
        raise ValidationFailure(f"Missing {stage} prerequisites: {missing}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--map", choices=("origins", "tranzit", "dierise", "buried"), default="origins")
    parser.add_argument("--side", choices=("maxis", "richtofen"), help="Story branch for the three Victis maps")
    parser.add_argument("--start-at", choices=STARTS, default="foundation")
    parser.add_argument("--setup-only", action="store_true", help="Check prerequisites and pause before the selected step")
    parser.add_argument("--until", choices=(*ROUTE, "rendering", "stations", "collectibles", "equipment", "ejection"))
    parser.add_argument("--seed", type=lambda s: int(s, 0), default=0xB02)
    parser.add_argument("--speed", type=int, choices=GAMEPLAY_SPEEDS, default=2, metavar="1..50",
                        help="Gameplay speed from 1x through 50x. Ending playback remains at 1x.")
    parser.add_argument("--port", type=int, default=15702)
    parser.add_argument("--exe", type=Path, default=REPO / "target/debug/origins.exe")
    parser.add_argument("--assets", type=Path, default=REPO / "target/assets")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--profile", type=Path, help="Shared Victis validation save in a test directory")
    parser.add_argument("--renderer", choices=("original", "balanced", "quality", "ultra"),
                        help="Require the selected rendering path and record its GPU counters")
    parser.add_argument("--dlss", choices=("off", "dlaa", "quality", "balanced", "performance", "ultra_performance"),
                        help="Select a resolution for the isolated rendering check (default off)")
    parser.add_argument("--ray-reconstruction", action="store_true", help="Require DLSS Ray Reconstruction")
    parser.add_argument("--quit", action="store_true", help="Close this run's process after saving its report")
    parser.add_argument("--build", action="store_true")
    display = parser.add_mutually_exclusive_group()
    display.add_argument("--windowed", action="store_true", help="Show a window and keep running when unfocused")
    display.add_argument("--background", action="store_true", help="Render and capture without showing or focusing the game window")
    parser.add_argument("--watchdog-probe", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    if not 0 <= args.seed < 2**64:
        parser.error("--seed must be an unsigned 64-bit integer")
    if args.map != "origins" and (args.setup_only or args.start_at != "foundation" or
            args.until == "generators-tank" or (args.until == "combat" and args.map not in ("dierise", "buried"))):
        parser.error("Victis routes start in one fresh session, without Origins checkpoints")
    if args.map == "origins" and (args.side or args.profile):
        parser.error("--side and --profile select Victis campaign options")
    if args.setup_only and (args.start_at == "foundation" or args.until):
        parser.error("--setup-only requires a checkpoint and cannot be combined with --until")
    first = "finale" if args.start_at in FINALE_STAGES else args.start_at
    until = args.until or ("foundation" if first == "foundation" else "finale")
    if until == "rendering":
        if first != "foundation" or args.side or args.profile:
            parser.error("Rendering checks use a fresh match and an isolated save")
        args.renderer = args.renderer or "balanced"
        args.dlss = args.dlss or "off"
        if args.ray_reconstruction and (args.renderer == "original" or args.dlss == "off"):
            parser.error("Ray Reconstruction requires ray tracing and a DLSS resolution")
        steps = ("rendering",)
    elif args.dlss or args.ray_reconstruction:
        parser.error("--dlss and --ray-reconstruction require --until rendering")
    elif until == "equipment":
        if args.map != "tranzit":
            parser.error("Equipment and lava checks require TranZit")
        steps = ("equipment",)
    elif until == "collectibles":
        if args.map == "origins":
            parser.error("Origins side secrets are part of the original route")
        steps = ("collectibles",)
    elif until == "ejection":
        if args.map != "dierise":
            parser.error("Ejection checks require Die Rise")
        steps = ("ejection",)
    elif until == "stations":
        if args.map != "dierise":
            parser.error("Moving-machine checks require Die Rise")
        steps = ("foundation", "stations")
    elif args.map in ("dierise", "buried") and until == "combat":
        steps = ("combat",)
    elif args.map != "origins":
        route = ("foundation", "preparation", "upgrades", "finale")
        steps = route[:route.index(until) + 1]
    elif until == "combat":
        if first != "foundation":
            parser.error("Combat requires a fresh match")
        steps = ("combat",)
    else:
        steps = MILESTONES[MILESTONES.index(first):MILESTONES.index(until) + 1]
    if not steps:
        parser.error("--until precedes --start-at")
    if args.watchdog_probe:
        client = Client(args.port)
        client.session = client.state()["session"]
        client.beat_start()
        client.input(1800, ("forward", "fire"), label="Foundation: terminate this controlling runner")
        return 0
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    report = (args.report or REPO / "reports/ee-validator" / stamp).resolve()
    report.mkdir(parents=True, exist_ok=False)
    exe, assets = args.exe.resolve(), args.assets.resolve()
    client = Client(args.port, report)
    milestone = "checkpoint" if args.setup_only else until
    result = {"status": "running", "requested_milestone": milestone, "start_at": args.start_at,
              "skipped": STARTS[:STARTS.index(args.start_at)], "seed": args.seed, "speed": args.speed,
              "proves": "Only the assisted gameplay steps completed in this run",
              "does_not_prove": ["normal spawning", "survival balance", "economy", "unscripted timing", "performance"]}
    process = None
    try:
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", args.port))
        if os.name == "nt":
            rows = csv.reader(subprocess.check_output(["tasklist", "/FI", "IMAGENAME eq origins.exe", "/FO", "CSV", "/NH"], text=True).splitlines())
            if any(row and row[0].lower() == "origins.exe" for row in rows):
                raise ValidationFailure("An Origins process already owns the game/capture slot")
        if args.build:
            with (report / "build.log").open("wb") as log:
                subprocess.run(["cargo", "build", "--features", "dev-tools", "--locked"], cwd=REPO, stdout=log, stderr=subprocess.STDOUT, check=True)
        # Only an explicit --profile may carry campaign progress between runs.
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("ORIGINS_VALIDATOR_", "ORIGINS_MP_"))}
        env["LOCALAPPDATA"] = str(report)
        if args.renderer:
            env["ORIGINS_RENDERER"] = args.renderer
        if until == "rendering":
            settings = report / "Origins/settings.json"
            settings.parent.mkdir()
            settings.write_text(json.dumps(dict(version=2, renderer=args.renderer, dlss=args.dlss,
                                                ray_reconstruction=args.ray_reconstruction)), encoding="utf-8")
            result["proves"] = "Renderer selection, completed frames and the recorded image checks"
        if args.profile:
            profile = args.profile.resolve()
            if os.getenv("LOCALAPPDATA") and profile == (Path(os.environ["LOCALAPPDATA"]) / "Origins/victis.json").resolve():
                raise ValidationFailure("Use a separate profile for BRP validation")
            env["ORIGINS_VALIDATOR_PROFILE"] = str(profile)
        if args.windowed:
            env["ORIGINS_VALIDATOR_WINDOWED"] = "1"
        elif args.background:
            env["ORIGINS_VALIDATOR_BACKGROUND"] = "1"
        env.update(ORIGINS_VALIDATOR_REPORT=str(report), ORIGINS_VALIDATOR_SEED=str(args.seed), ORIGINS_VALIDATOR_PORT=str(args.port),
                   ORIGINS_VALIDATOR_SPEED=str(args.speed),
                   DISABLE_VULKAN_OW_OBS_CAPTURE="1", DISABLE_VK_LAYER_reshade_1="1")
        flags = subprocess.CREATE_NO_WINDOW if args.background and os.name == "nt" else 0
        with (report / "game.log").open("wb") as output:
            process = subprocess.Popen(
                [str(exe), "--asset-root", str(assets), "--map", args.map],
                cwd=REPO, env=env, stdout=output, stderr=subprocess.STDOUT, creationflags=flags,
            )
        client.process_id = process.pid
        (report / "process.json").write_text(json.dumps({"pid": process.pid, "exe": str(exe), "port": args.port}), encoding="utf-8")
        client.beat_start()
        deadline = time.monotonic() + 600
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise ValidationFailure(f"Game exited during startup: {process.returncode}; inspect {report / 'game.log'}")
            try:
                state = client.state()
                break
            except OSError:
                pass
            time.sleep(0.25)
        else:
            raise ValidationFailure("Game connection deadline exceeded")
        client.session = state["session"]
        state = client.wait(lambda s: s["ready"] and s["game_state"] == "Playing", seconds=600, realtime=True)
        client.session = state["session"]
        if state["speed"] != args.speed:
            raise ValidationFailure(f"Gameplay speed is {state['speed']}, expected {args.speed}")
        result["map"] = args.map
        if state.get("map") != args.map:
            raise ValidationFailure(f"Loaded {state.get('map')} instead of {args.map}")
        if args.renderer:
            result["renderer"] = state.get("renderer")
            if not result["renderer"] or result["renderer"]["mode"] != args.renderer:
                raise ValidationFailure(f"Expected {args.renderer}, got {result['renderer']}")
        result["increments"] = {}
        run = None
        if args.map != "origins" and until != "rendering":
            from map_run import MapRun
            run = MapRun(client, args.map, args.side or "maxis")
            result.update(session=run.session, side=run.side, skipped=[], assists=run.assists)
        if args.start_at != "foundation":
            checkpoint(client, args.start_at)
        if not args.setup_only:
            for name in steps:
                print(f"Running {name}; report: {report}", flush=True)
                if name == "rendering":
                    from rendering import rendering
                    result["increments"][name] = rendering(client, args.dlss, args.ray_reconstruction)
                elif run:
                    result["increments"][name] = run.milestone(name)
                elif first == "finale":
                    result["increments"][name] = finale(client, args.start_at)
                else:
                    result["increments"][name] = ROUTE[name](client)
        if args.renderer:
            result["renderer"] = client.state()["renderer"]
            gpu = result["renderer"]
            if gpu["mode"] != args.renderer or (args.renderer != "original" and
                any(gpu[k] <= 0 for k in ("completed_frames", "rigid_instances", "skinned_instances", "unique_blas"))):
                raise ValidationFailure(f"Incomplete {args.renderer} rendering evidence: {gpu}")
        if run:
            state = run.state()
            # Finish pauses the game for inspection. Only count earlier pauses.
            if "pauses" in state["evidence"]:
                result["pauses"] = state["evidence"]["pauses"]
                run.check(not result["pauses"], "Victis playthrough was paused before completion")
        client.send({"op": "finish"}, label=f"Milestone {milestone} complete: inspect scene")
        result["status"] = "passed"
    except BaseException as error:
        result["status"] = "failed"
        result["error"] = f"{type(error).__name__}: {error}"
        try:
            if process is None or process.poll() is not None:
                raise ValidationFailure("No owned responsive game process to pause")
            client.session = client.state()["session"]
            client.send({"op": "fail", "reason": result["error"]}, wait=False, allow_failure=True)
            result["failure_state"] = client.wait(lambda s: s["control"]["paused"], seconds=5, allow_failure=True, realtime=True)
        except Exception as recovery:
            result["recovery_error"] = str(recovery)
    finally:
        client.beat_stop()
        if args.quit and process is not None:
            if process.poll() is None:
                try:
                    state = client.state()
                    client.session = state["session"]
                    client.send({"op": "quit"}, wait=False, allow_failure=True)
                    process.wait(timeout=15)
                except Exception as shutdown:
                    result["shutdown_error"] = str(shutdown)
                    if process.poll() is None:
                        process.terminate()
                        try:
                            process.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            process.kill()
                            process.wait()
            result["exit_code"] = process.returncode
            if result["status"] == "passed":
                if "shutdown_error" in result:
                    result.update(status="failed", error=f"Game shutdown failed: {result['shutdown_error']}")
                elif process.returncode:
                    result.update(status="failed", error=f"Game exited with code {process.returncode}")
        (report / "summary.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
        print(json.dumps({"status": result["status"], "report": str(report), "error": result.get("error")}), flush=True)
    return 0 if result["status"] == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
