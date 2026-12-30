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
                 background=False, graphical_clients=False):
        self.args = [str(Path(exe).resolve()), *args]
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
    parser.add_argument("--log-dir", type=Path, default=ROOT / "target/reports/mp" / time.strftime("%Y%m%d-%H%M%S"))
    suites = ["menu", "maps", "combat", "arsenal", "modes", "network", "zombies",
              "render", "coop_render", "coop_doors"]
    parser.add_argument("--suite", nargs="+", choices=suites)
    parser.add_argument("--background", action="store_true", help="Hide graphical test windows")
    parser.add_argument("--graphical-clients", action="store_true",
                        help="Render every joining player in network and co-op checks")
    parser.add_argument("--arena", action="store_true",
                        help="Use a generated test floor for headless multiplayer and survival checks")
    parser.add_argument("--mode", nargs="+", choices=[*SCENARIOS, "modifiers"])
    parser.add_argument("--map", nargs="+")
    parser.add_argument("--stop-on-failure", action="store_true")
    options = parser.parse_args(argv)
    if options.graphical_clients and options.arena:
        parser.error("--graphical-clients needs exported levels and cannot use --arena")
    if not __debug__:
        parser.error("The gameplay checks require Python assertions. Disable -O and PYTHONOPTIMIZE.")
    if not options.exe.is_file():
        parser.error(f"{options.exe} is missing. Build with cargo build --locked --features dev-tools.")
    survival_suites = ("zombies", "coop_doors")
    arena_suites = ["combat", "arsenal", "modes", "network", *survival_suites]
    selected = options.suite or (arena_suites if options.arena else suites)
    if options.arena and (options.map or not set(selected).issubset(arena_suites)):
        parser.error(f"--arena supports {', '.join(arena_suites)} without --map")
    # Zone IDs double as report subdirectories. Validate them before
    # touching disk and route mixed filters only to their own game type.
    zones = [entry["id"] for entry in json.loads((ROOT / "gameplay/multiplayer/maps.json").read_bytes())]
    mp_filter = [name for name in options.map or [] if name in zones]
    survival_filter = [name for name in options.map or [] if name in SURVIVAL_MAPS]
    if options.map:
        if len(mp_filter) + len(survival_filter) != len(options.map):
            parser.error("Unknown map ID")
        if {"maps", "render"}.intersection(selected) and not mp_filter:
            parser.error("The maps and render suites require a multiplayer zone ID")
        if {"zombies", "coop_render"}.intersection(selected) and not survival_filter:
            parser.error("The survival suites require a Zombies map name")
    options.log_dir.mkdir(parents=True, exist_ok=True)
    arena = None
    if options.arena:
        from arena import build_arena
        arena = build_arena(options.log_dir, DEFAULT_MAP, survival=any(s in selected for s in survival_suites))
        print(f"Using synthetic test arena in {arena}", flush=True)
    start_game = partial(Game, options.exe, asset_root=arena, background=options.background,
                         graphical_clients=options.graphical_clients)
    results = {}

    def check(name, test, *args):
        start = time.monotonic()
        try:
            evidence = test(*args)
            result = {"passed": True, "evidence": evidence}
        except Exception as err:
            traceback.print_exc()
            result = {"passed": False, "reason": str(err)}
        result["seconds"] = round(time.monotonic() - start, 2)
        if arena is not None:
            result["arena"] = arena.name
        results[name] = result
        print(name, "PASS" if result["passed"] else "FAIL", result["seconds"], flush=True)
        (options.log_dir / "results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
        if not result["passed"] and options.stop_on_failure:
            sys.exit(1)

    def local(name, args, test, *params, paused=True):
        def run():
            with start_game(args, options.log_dir, name=name, paused=paused) as game:
                result = test(game, *params)
                game.save("end", game.state())
                return result
        check(name, run)

    for suite in selected:
        if suite == "maps":
            for zone in mp_filter or zones:
                local(zone, dedicated(zone, "tdm"), test_level, zone)
        elif suite == "modes":
            for mode in options.mode or ["modifiers", *SCENARIOS]:
                if mode == "modifiers":
                    local(mode, dedicated(DEFAULT_MAP, "tdm", bots=6) + mode_args(mode), test_modifiers)
                else:
                    local(mode, dedicated(DEFAULT_MAP, mode) + mode_args(mode), test_mode, mode)
        elif suite == "combat":
            from combat import (
                test_bot_sightlines,
                test_bots,
                test_combat,
                test_equipment,
                test_scope_reload,
                test_streaks,
            )
            local(suite, dedicated(DEFAULT_MAP, "tdm"), test_combat)
            local("scope_reload", dedicated(DEFAULT_MAP, "tdm", bots=2), test_scope_reload)
            local("equipment", dedicated(DEFAULT_MAP, "tdm"), test_equipment)
            local("bot_sightlines", dedicated(DEFAULT_MAP, "tdm", bots=4), test_bot_sightlines)
            local("streaks", dedicated(DEFAULT_MAP, "tdm")
                  + ["--time-limit", "1800", "--score-limit", "500"], test_streaks)
            for name, mode in (("bots", "tdm"), ("bot_tags", "conf")):
                local(name, dedicated(DEFAULT_MAP, mode, bots=8)
                      + ["--time-limit", "240", "--score-limit", "8"], test_bots)
        elif suite == "arsenal":
            from arsenal import validate
            local(suite, dedicated(DEFAULT_MAP, "tdm")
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
        elif suite == "coop_render":
            from network import test_coop_render
            for zone in survival_filter or ["origins"]:
                check(f"coop-render-{zone}", test_coop_render, start_game, options.log_dir, zone)
        elif suite == "coop_doors":
            from network import test_coop_doors
            check(suite, test_coop_doors, start_game, options.log_dir)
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
                local(f"render-{zone}", ["--mp", "--map", zone], capture, paused=False)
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
