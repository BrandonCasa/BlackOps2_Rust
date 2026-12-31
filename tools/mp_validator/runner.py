"""Run multiplayer gameplay checks against a dev-tools executable on loopback."""

import argparse
import http.client
import json
import os
import socket
import subprocess
import sys
import time
import traceback
from functools import partial
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MAP = "mp_nuketown_2020"
SURVIVAL_MAPS = ("origins", "tranzit", "dierise", "buried")


def _complete_png(path):
    # Bevy writes asynchronously. Only inspect the signature and final chunk
    # while waiting, so a capture does not need to be read into memory twice.
    with path.open("rb") as stream:
        header = stream.read(8)
        if len(header) < 8:
            return False
        if header != b"\x89PNG\r\n\x1a\n":
            raise ValueError(f"Invalid PNG screenshot in {path}")
        stream.seek(-8, os.SEEK_END)
        return stream.read(8) == b"IEND\xaeB\x60\x82"


class Game:
    """A real app process with its own profile, logs and BRP listener."""

    hz = 60

    def __init__(self, exe, args, log_dir, *, paused=False, name="game", env=None, asset_root=None,
                 background=False, graphical_clients=False, loading_checks=False):
        self.args = [str(Path(exe).resolve()), *args]
        self.loading_checks = loading_checks
        self.asset_root = asset_root
        self.loading = None
        if graphical_clients and "--join" in args and "--headless" in args:
            self.args.remove("--headless")
        if asset_root is not None:
            self.args.extend(["--asset-root", str(asset_root)])
        self.directory = (Path(log_dir) / name).resolve()
        self.directory.mkdir(parents=True, exist_ok=True)
        self.profile = self.directory / "profile"
        self.profile.mkdir(exist_ok=True)
        self.capture = self.directory / "capture.png"
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            self.port = sock.getsockname()[1]
        self.env = {k: v for k, v in os.environ.items()
                    if not k.startswith(("ORIGINS_MP_", "ORIGINS_VALIDATOR_", "ORIGINS_MATCH_"))}
        self.env.update(LOCALAPPDATA=str(self.profile), ORIGINS_MP_BRP_PORT=str(self.port),
                        ORIGINS_MP_BRP_INTERCEPT="1",
                        DISABLE_VK_LAYER_reshade_1="1", DISABLE_VULKAN_OW_OBS_CAPTURE="1",
                        ORIGINS_MP_CAPTURE=str(self.capture))
        if paused:
            self.env["ORIGINS_MP_PAUSE"] = "1"
        if env:
            self.env.update(env)
        self.music_samples = [] if self.env.get("ORIGINS_MP_MUSIC_DIR") else None
        if background:
            self.env["ORIGINS_MP_BACKGROUND"] = "1"
        else:
            self.env.pop("ORIGINS_MP_BACKGROUND", None)
        self.seq = 0
        self.last = None

    def __enter__(self):
        with (self.directory / "game.log").open("wb") as output:
            self.process = subprocess.Popen(
                self.args, env=self.env, cwd=ROOT, stdout=output,
                stderr=subprocess.STDOUT)
        try:
            if self.loading_checks:
                from loading import capture_loading
                self.loading = capture_loading(self, self.asset_root)
            else:
                self.wait(lambda s: s["ready"], timeout=180 if "--headless" in self.args else 360)
        except BaseException as error:
            self.stop()
            if isinstance(error, ConnectionError) and self.process.returncode:
                raise self.exit_error(self.process.returncode) from error
            raise
        return self

    def __exit__(self, exc_type, *_):
        try:
            if exc_type and self.last:
                self.save("failure", self.last)
        finally:
            self.stop()
        if exc_type is None and self.process.returncode:
            raise self.exit_error(self.process.returncode)

    def exit_error(self, code):
        path = self.directory / "game.log"
        detail = ""
        try:
            with path.open(encoding="utf-8", errors="replace") as log:
                for line in log:
                    if " ERROR " in line:
                        detail = line.partition(" ERROR ")[2].strip()
                        if detail.endswith(":"):
                            detail += " " + next(log, "").strip()
                        break
        except OSError:
            pass
        reason = f" {detail[:500]}" if detail else ""
        return RuntimeError(f"Game exited with {code}.{reason} See {path}")

    def save(self, label, state):
        (self.directory / f"{label}.json").write_text(json.dumps(state, indent=2), encoding="utf-8")

    def stop(self):
        if self.process.poll() is not None:
            return
        # The renderer may still be releasing GPU resources after BRP has stopped.
        headless = "--headless" in self.args or "--dedicated" in self.args
        if self.last is not None:
            try:
                self.call("quit")
            except (OSError, RuntimeError, ValueError, http.client.HTTPException):
                if self.process.poll() is not None:
                    return
        try:
            self.process.wait(timeout=6 if headless else 30)
        except subprocess.TimeoutExpired:
            if self.process.poll() is None:
                self.process.terminate()
                try:
                    self.process.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    self.process.kill()
                    self.process.wait()

    def rpc(self, method, params=None):
        code = self.process.poll()
        if code is not None:
            raise self.exit_error(code)
        self.seq += 1
        data = {"jsonrpc": "2.0", "id": self.seq, "method": f"origins/mp/{method}"}
        if params is not None:
            data["params"] = params
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=90)
        try:
            connection.request("POST", "/", json.dumps(data), {"Content-Type": "application/json"})
            response = connection.getresponse()
            if response.status != 200:
                raise RuntimeError(f"BRP HTTP {response.status} {response.reason}")
            reply = json.loads(response.read())
        finally:
            connection.close()
        if not isinstance(reply, dict) or reply.get("id") != self.seq:
            raise RuntimeError("Mismatched BRP response")
        if "error" in reply:
            raise RuntimeError(f"{method} failed {reply['error']}")
        if "result" not in reply:
            raise RuntimeError(f"{method} missing BRP result")
        result = reply["result"]
        samples = getattr(self, "music_samples", None)
        if samples is not None and isinstance(result, dict) and result.get("music"):
            current = result["music"]
            if not samples or samples[-1]["music"] != current:
                samples.append(dict(frame=result["frame"], tick=result["tick"],
                                    ready=result["ready"], music=current))
        return reply["result"]

    def call(self, method, **kwargs):
        return self.rpc("command", {"action": method, **kwargs, "process_id": self.process.pid})

    def state(self):
        state = self.rpc("state")
        if not isinstance(state, dict) or state.get("process_id") != self.process.pid:
            self.last = None
            raise RuntimeError("BRP state belongs to a different game process or an outdated build")
        self.last = state
        return self.last

    def wait(self, predicate, timeout=10.0):
        end = time.monotonic() + timeout
        while True:
            try:
                state = self.state()
                if predicate(state):
                    return state
            except (ConnectionRefusedError, ConnectionResetError, http.client.RemoteDisconnected):
                if self.last is not None:
                    raise
            if time.monotonic() >= end:
                raise TimeoutError(f"State check timed out after {timeout}s in {self.directory}")
            time.sleep(0.04)

    def pause(self, paused=True):
        self.call("pause", paused=paused)
        return self.wait(lambda state: state["paused"] == paused)

    def step(self, ticks=1):
        if ticks < 1:
            raise ValueError("Positive ticks required")
        while ticks:
            chunk = min(ticks, 600)
            self.last = self.call("step", ticks=chunk)
            ticks -= chunk
        return self.last

    def control(self, player, **control):
        self.call("control", id=player, control=control)

    def release(self, player):
        self.call("release", id=player)

    def place(self, player, position, yaw=0.0, pitch=0.0):
        self.call("place", id=player, position=position, yaw=yaw, pitch=pitch)

    def select_class(self, player, loadout):
        self.call("select_class", id=player, loadout=loadout)

    def select_streaks(self, player, streaks):
        self.call("select_streaks", id=player, streaks=streaks)

    def menu(self, command):
        receipt = self.call("menu", command=command)
        return self.wait(lambda s: s["frame"] >= receipt["frame"] + 2)

    def screenshot(self, name):
        self.capture.unlink(missing_ok=True)
        self.call("screenshot")
        end = time.monotonic() + 30
        while time.monotonic() < end:
            code = self.process.poll()
            if code is not None:
                raise self.exit_error(code)
            try:
                if self.capture.is_file() and _complete_png(self.capture):
                    return self.capture.replace(self.directory / f"{name}.png")
            except PermissionError:
                # The last bytes can be visible before Windows releases the writer.
                if time.monotonic() >= end:
                    raise
            time.sleep(.1)
        raise TimeoutError(f"Waiting for screenshot {name} in {self.directory}")


def dedicated(zone, mode, bots=5):
    return ["--dedicated", "mp", "--map", zone, "--mode", mode, "--bots", str(bots),
            "--bind", "127.0.0.1:0"]


def test_level(game, zone):
    """Advance the running simulation. Check all bots actually move and stay on the map."""
    initial = game.state()
    assert initial["map"] == zone and initial["players"]
    starts = {p["id"]: p["position"] for p in initial["players"]}
    moving, grounded = set(), set()
    for _ in range(10):
        state = game.step(30)
        for player in state["players"]:
            pos = player["position"]
            previous = starts[player["id"]]
            assert pos[1] > previous[1] - 60, (zone, player)
            if player["grounded"]:
                grounded.add(player["id"])
            if sum((pos[i] - previous[i]) ** 2 for i in (0, 2)) > .25:
                moving.add(player["id"])
    assert len(grounded) == len(starts), (zone, "never grounded", set(starts) - grounded)
    assert len(moving) == len(starts), (zone, "stationary", set(starts) - moving)
    return {"map": zone, "moving": len(moving), "grounded": len(grounded), "ticks": 300}


def main(argv=None):
    from modes import SCENARIOS, mode_args, test_mode, test_modifiers

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/debug/origins.exe")
    parser.add_argument("--asset-root", type=Path, help="Use the same exported assets when comparing builds")
    parser.add_argument("--log-dir", type=Path, default=ROOT / "target/reports/mp" / time.strftime("%Y%m%d-%H%M%S"))
    suites = ["menu", "maps", "combat", "arsenal", "modes", "network", "zombies",
              "render", "dive", "coop_render", "coop_doors"]
    visuals = ("hud", "match_ui", "viewmodel", "tracers", "audio_mix", "music", "camo",
               "camo_light", "contacts", "blade", "an94", "film")
    goo_suites = ("zombies_goo", "zombies_bench")
    parser.add_argument("--suite", nargs="+", choices=[*suites, "mantle", *goo_suites, *visuals])
    parser.add_argument("--an94-dlss", choices=("off", "default", "ultra_performance", "quality"),
                        default="off", help="DLSS profile for the AN-94 comparison only (default off)")
    parser.add_argument("--loading-checks", action="store_true",
                        help="Require rendered loading previews to match the map images in the render suite")
    parser.add_argument("--speed", type=int, default=1, metavar="1..50",
                        help="Virtual time multiplier for the menu and unpaused map render checks")
    parser.add_argument("--background", action="store_true", help="Hide graphical test windows")
    parser.add_argument("--graphical-clients", action="store_true",
                        help="Render every joining player in network and co-op checks")
    parser.add_argument("--graphical-local", action="store_true",
                        help="Run scripted modes, combat and arsenal with a visible local player")
    parser.add_argument("--arena", action="store_true",
                        help="Use a generated test floor for headless multiplayer and survival checks")
    parser.add_argument("--mode", nargs="+", choices=[*SCENARIOS, "modifiers"])
    parser.add_argument("--map", nargs="+")
    parser.add_argument("--stop-on-failure", action="store_true")
    options = parser.parse_args(argv)
    if not 1 <= options.speed <= 50:
        parser.error("--speed must be an integer from 1 to 50")
    if options.graphical_clients and options.arena:
        parser.error("--graphical-clients needs exported levels and cannot use --arena")
    if options.graphical_local and (options.background or options.arena):
        parser.error("--graphical-local needs visible exported levels")
    if options.asset_root and (options.arena or not options.asset_root.is_dir()):
        parser.error("--asset-root requires an exported assets directory and cannot use --arena")
    if not __debug__:
        parser.error("The gameplay checks require Python assertions. Disable -O and PYTHONOPTIMIZE.")
    if not options.exe.is_file():
        parser.error(f"{options.exe} is missing. Build with cargo build --locked --features dev-tools.")
    survival_suites = ("zombies", "coop_doors")
    arena_suites = ["combat", "arsenal", "modes", "network", *survival_suites]
    selected = options.suite or (arena_suites if options.arena else suites)
    if set(goo_suites).intersection(selected):
        if options.background or options.arena or not options.graphical_clients:
            parser.error("The co-op Sliquifier check requires two visible --graphical-clients")
        if options.map and options.map != ["dierise"]:
            parser.error("The co-op Sliquifier check requires Die Rise")
    if options.loading_checks and ("render" not in selected or options.background):
        parser.error("--loading-checks requires a visible render suite")
    if options.background and set(visuals).intersection(selected):
        parser.error("Presentation checks require visible windows")
    if options.arena and (options.map or not set(selected).issubset(arena_suites)):
        parser.error(f"--arena supports {', '.join(arena_suites)} without --map")
    # Zone IDs double as report subdirectories. Validate them before
    # touching disk and route mixed filters only to their own game type.
    zones = [entry["id"] for entry in json.loads((ROOT / "gameplay/multiplayer/maps.json").read_bytes())]
    mp_filter = [name for name in options.map or [] if name in zones]
    survival_filter = [name for name in options.map or [] if name in SURVIVAL_MAPS]
    if "camo_light" in selected:
        from camo_light import LOCATIONS
        if options.map and (not mp_filter or not set(mp_filter).issubset(LOCATIONS)):
            parser.error(f"The camo_light suite supports {', '.join(LOCATIONS)}")
    if "mantle" in selected:
        from mantle import LEDGES, validate as test_mantle
        if options.background:
            parser.error("The mantle suite requires visible windows")
        if options.map and (not mp_filter or not set(mp_filter).issubset(LEDGES)):
            parser.error(f"The mantle suite supports {', '.join(LEDGES)}")
    if options.map:
        if len(mp_filter) + len(survival_filter) != len(options.map):
            parser.error("Unknown map ID")
        if {"maps", "render"}.intersection(selected) and not mp_filter:
            parser.error("The maps and render suites require a multiplayer zone ID")
        if {"zombies", "coop_render"}.intersection(selected) and not survival_filter:
            parser.error("The survival suites require a Zombies map name")
    options.log_dir.mkdir(parents=True, exist_ok=True)
    if options.speed != 1:
        print(f"Requested {options.speed}x for menu and free-running map renders only. "
              "Fixed-step and network checks are unchanged.", flush=True)
    arena = None
    if options.arena:
        from arena import build_arena
        arena = build_arena(options.log_dir, DEFAULT_MAP, survival=any(s in selected for s in survival_suites))
        print(f"Using synthetic test arena in {arena}", flush=True)
    asset_root = options.asset_root.resolve() if options.asset_root else arena
    start_game = partial(Game, options.exe, asset_root=asset_root, background=options.background,
                         graphical_clients=options.graphical_clients)
    results = {}

    def check(name, test, *args, speed=None):
        start = time.monotonic()
        try:
            evidence = test(*args)
            result = {"passed": True, "evidence": evidence}
        except Exception as err:
            traceback.print_exc()
            result = {"passed": False, "reason": str(err)}
        result["seconds"] = round(time.monotonic() - start, 2)
        if speed is not None:
            result["requested_speed"] = speed
        if arena is not None:
            result["arena"] = arena.name
        results[name] = result
        print(name, "PASS" if result["passed"] else "FAIL", result["seconds"], flush=True)
        (options.log_dir / "results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
        if not result["passed"] and options.stop_on_failure:
            sys.exit(1)

    def local(name, args, test, *params, paused=True, loading_checks=False, overrides=None,
              prepare_profile=None):
        speed = None if paused else options.speed
        env = None if paused else {"ORIGINS_VALIDATOR_SPEED": str(speed)}
        if paused and name == "shrp":
            env = {"ORIGINS_MP_SHARPSHOOTER_SEED": "1480"}
        if overrides:
            env = {**(env or {}), **overrides}

        def run():
            game = start_game(args, options.log_dir, name=name, paused=paused, env=env,
                              loading_checks=loading_checks)
            if prepare_profile:
                prepare_profile(game.profile)
            with game:
                if speed is not None and speed != 1 and game.last.get("speed") != speed:
                    raise RuntimeError(f"Requested {speed}x but BRP reported {game.last.get('speed')!r}. "
                                       "Rebuild with dev-tools to enable acceleration.")
                result = test(game, *params)
                game.save("end", game.state())
                if loading_checks:
                    loading = game.loading
                    if loading["status"] != "passed":
                        raise RuntimeError(f"Loading preview {loading['status']}: {loading['reason']}")
                    return {"gameplay": result, "loading": loading["comparison"]}
                return result
        check(name, run, speed=speed)

    def scripted(zone, mode, bots=5):
        # Replace the first scripted pawn with the local player. Autonomous
        # bot checks and dedicated network servers still need all their bots.
        if options.graphical_local:
            return ["--mp", "--map", zone, "--mode", mode, "--bots", str(bots - 1)]
        return dedicated(zone, mode, bots)

    for suite in selected:
        if suite == "maps":
            for zone in mp_filter or zones:
                local(zone, dedicated(zone, "tdm"), test_level, zone)
        elif suite == "modes":
            for mode in options.mode or ["modifiers", *SCENARIOS]:
                if mode == "modifiers":
                    local(mode, scripted(DEFAULT_MAP, "tdm", bots=6) + mode_args(mode), test_modifiers)
                else:
                    local(mode, scripted(DEFAULT_MAP, mode) + mode_args(mode), test_mode, mode)
        elif suite == "combat":
            from combat import (
                test_bot_domination,
                test_bot_sightlines,
                test_bots,
                test_combat,
                test_equipment,
                test_final_assist,
                test_rc_car,
                test_scope_reload,
                test_streaks,
            )
            local(suite, scripted(DEFAULT_MAP, "tdm"), test_combat)
            local("final_assist", scripted(DEFAULT_MAP, "tdm", bots=4) + ["--score-limit", "1"], test_final_assist)
            local("scope_reload", scripted(DEFAULT_MAP, "tdm", bots=2), test_scope_reload)
            local("equipment", scripted(DEFAULT_MAP, "tdm"), test_equipment)
            local("rc_car", scripted(DEFAULT_MAP, "tdm", bots=4), test_rc_car)
            local("bot_sightlines", dedicated(DEFAULT_MAP, "tdm", bots=4), test_bot_sightlines)
            local("streaks", scripted(DEFAULT_MAP, "tdm")
                  + ["--time-limit", "1800", "--score-limit", "500"], test_streaks)
            for name, mode in (("bots", "tdm"), ("bot_tags", "conf")):
                local(name, dedicated(DEFAULT_MAP, mode, bots=8)
                      + ["--time-limit", "240", "--score-limit", "8"], test_bots)
            if not options.arena:  # Requires real Domination spawns and navigation.
                local("bot_domination", dedicated(DEFAULT_MAP, "dom", bots=8)
                      + ["--time-limit", "120", "--score-limit", "8"], test_bot_domination)
        elif suite == "arsenal":
            from arsenal import validate
            local(suite, scripted(DEFAULT_MAP, "tdm")
                  + ["--time-limit", "3600", "--score-limit", "1000"], validate)
        elif suite == "menu":
            from menu import test_menu
            local(suite, ["--menu"], test_menu, paused=False)
        elif suite == "network":
            from network import test_network
            check(suite, test_network, start_game, options.log_dir)
        elif suite == "zombies":
            from zombies import test_survival
            for zone in (["origins"] if arena else survival_filter or SURVIVAL_MAPS):
                label = "survival-arena" if arena else f"survival-{zone}"
                check(label, test_survival, start_game, options.log_dir, zone)
        elif suite == "zombies_goo":
            from zombies_goo import validate
            check(suite, validate, start_game, options.log_dir)
        elif suite == "zombies_bench":
            from zombies_bench import validate
            check(suite, validate, start_game, options.log_dir)
        elif suite == "coop_render":
            from network import test_coop_render
            for zone in survival_filter or ["origins"]:
                check(f"coop-render-{zone}", test_coop_render, start_game, options.log_dir, zone)
        elif suite == "coop_doors":
            from network import test_coop_doors
            check(suite, test_coop_doors, start_game, options.log_dir)
        elif suite == "dive":
            from dive import validate
            local(suite, ["--mp", "--mode", "tdm", "--map", DEFAULT_MAP, "--bots", "0"], validate)
        elif suite in visuals:
            from importlib import import_module
            validate = import_module(suite).validate
            args = ["--mp", "--mode", "tdm", "--map", DEFAULT_MAP,
                    "--bots", "5" if suite in ("hud", "match_ui") else "4",
                    "--score-limit", "300", "--time-limit", "1800"]
            if suite == "music":
                from music import silent_library
                with silent_library() as directory:
                    for name, mode, score, duration in (("music", "tdm", "10", "120"),
                                                        ("music-missing", "tdm", "1", "120"),
                                                        ("music-rounds", "dom", "200", "12")):
                        enabled = name != "music-missing"
                        path = directory if enabled else directory / "missing"
                        local(name, ["--mp", "--mode", mode, "--map", DEFAULT_MAP, "--bots", "4",
                                     "--score-limit", score, "--time-limit", duration],
                              validate, enabled, overrides={"ORIGINS_MP_MUSIC_DIR": str(path),
                                                           "ORIGINS_MP_MUSIC_TRACE": "1"})
            elif suite == "an94":
                from an94 import comparison_profile
                local(suite, args, validate, options.an94_dlss,
                      prepare_profile=partial(comparison_profile, dlss=options.an94_dlss),
                      overrides={"ORIGINS_RENDERER": "original", "ORIGINS_MP_BRP_NATIVE_WINDOW": "1"})
            elif suite == "camo_light":
                from an94 import comparison_profile
                for zone in mp_filter or LOCATIONS:
                    args[args.index("--map") + 1] = zone
                    local(f"{suite}-{zone}", args, validate, zone, prepare_profile=comparison_profile,
                          overrides={"ORIGINS_RENDERER": "original", "ORIGINS_MP_BRP_NATIVE_WINDOW": "1"})
            elif suite == "contacts":
                for mode in ("original", "quality"):
                    env = {"ORIGINS_RENDERER": mode}
                    if os.environ.get("ORIGINS_MP_BRP_NATIVE_WINDOW") == "1":
                        env["ORIGINS_MP_BRP_NATIVE_WINDOW"] = "1"
                    local(f"contacts-{mode}", args, validate, mode, overrides=env)
            else:
                local(suite, args, validate)
        elif suite == "mantle":
            for zone in mp_filter or LEDGES:
                local(f"mantle-{zone}", ["--mp", "--mode", "tdm", "--map", zone, "--bots", "0"],
                      test_mantle, zone)
        elif suite == "render":
            from menu import test_match_menu
            from modes import test_objective_render

            def capture(game):
                def armed(state):
                    return state["tick"] > 120 and any(
                        actor["local"] and actor["visible"] and actor["ready"] == actor["players"]
                        for actor in state["arsenal"]["actors"])

                state = game.wait(armed, timeout=120)
                game.save("armed", state)
                image = game.screenshot("gameplay")
                test_match_menu(game)
                return str(image)

            render_zones = mp_filter or [DEFAULT_MAP, "mp_raid"]
            for zone in render_zones:
                local(f"render-{zone}", ["--mp", "--map", zone], capture, paused=False,
                      loading_checks=options.loading_checks)
            if DEFAULT_MAP in render_zones:
                from arsenal_visual import validate as coated_weapon
                from first_person import validate as first_person
                args = ["--mp", "--mode", "tdm", "--map", DEFAULT_MAP, "--bots", "5"]
                local("render-weapons", args, first_person)
                local("render-camo", args, coated_weapon)
                local("render-ctf", ["--mp", "--mode", "ctf", "--map", DEFAULT_MAP, "--bots", "5"],
                      test_objective_render)
    print(f"{sum(row['passed'] for row in results.values())}/{len(results)} passed in {options.log_dir}")
    return 0 if results and all(row["passed"] for row in results.values()) else 1


if __name__ == "__main__":
    sys.exit(main())
