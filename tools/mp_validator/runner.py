"""Run multiplayer gameplay checks against a dev-tools executable on loopback."""

import argparse
from functools import partial
import http.client
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import time
import traceback

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MAP = "mp_nuketown_2020"


class Game:
    """A real app process with its own profile, logs and BRP listener."""

    hz = 60

    def __init__(self, exe, args, log_dir, *, paused=False, name="game", env=None, asset_root=None):
        self.args = [str(Path(exe).resolve()), *args]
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
                        ORIGINS_MP_BACKGROUND="1", ORIGINS_MP_BRP_INTERCEPT="1",
                        DISABLE_VK_LAYER_reshade_1="1", DISABLE_VULKAN_OW_OBS_CAPTURE="1",
                        ORIGINS_MP_CAPTURE=str(self.capture))
        if paused:
            self.env["ORIGINS_MP_PAUSE"] = "1"
        if env:
            self.env.update(env)
        self.seq = 0
        self.last = None

    def __enter__(self):
        with (self.directory / "game.log").open("wb") as output:
            self.process = subprocess.Popen(
                self.args, env=self.env, cwd=ROOT, stdout=output,
                stderr=subprocess.STDOUT, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        try:
            self.wait(lambda s: s["ready"], timeout=180 if "--headless" in self.args else 360)
        except BaseException:
            self.stop()
            raise
        return self

    def __exit__(self, exc_type, *_):
        if exc_type and self.last:
            self.save("failure", self.last)
        self.stop()

    def save(self, label, state):
        (self.directory / f"{label}.json").write_text(json.dumps(state, indent=2), encoding="utf-8")

    def stop(self):
        if self.process.poll() is not None:
            return
        # The renderer may still be releasing GPU resources after BRP has stopped.
        headless = "--headless" in self.args or "--dedicated" in self.args
        try:
            self.call("quit")
        except (OSError, RuntimeError, http.client.HTTPException):
            if self.process.poll() is not None:
                return
        try:
            self.process.wait(timeout=6 if headless else 30)
        except subprocess.TimeoutExpired:
            if self.process.poll() is None:
                self.process.terminate()
                self.process.wait(timeout=30)

    def rpc(self, method, params=None):
        code = self.process.poll()
        if code is not None:
            raise RuntimeError(f"Game exited with {code}. See {self.directory / 'game.log'}")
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
        if reply.get("error"):
            raise RuntimeError(f"{method} failed {reply['error']}")
        if reply.get("id") != self.seq:
            raise RuntimeError("Mismatched BRP response")
        return reply["result"]

    def call(self, method, **kwargs):
        return self.rpc("command", {"action": method, **kwargs})

    def state(self):
        self.last = self.rpc("state")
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
            if self.capture.is_file() and self.capture.read_bytes().endswith(b"IEND\xaeB\x60\x82"):
                return self.capture.replace(self.directory / f"{name}.png")
            time.sleep(.1)
        raise TimeoutError("Waiting for screenshot")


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
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/debug/origins.exe")
    parser.add_argument("--log-dir", type=Path, default=ROOT / "target/reports/mp" / time.strftime("%Y%m%d-%H%M%S"))
    suites = ["menu", "maps", "combat", "arsenal", "modes", "network", "zombies",
              "render", "coop_render", "coop_doors"]
    parser.add_argument("--suite", nargs="+", choices=suites)
    parser.add_argument("--arena", action="store_true",
                        help="Use a generated test floor for headless multiplayer and survival checks")
    parser.add_argument("--mode", nargs="+")
    parser.add_argument("--map", nargs="+")
    parser.add_argument("--stop-on-failure", action="store_true")
    options = parser.parse_args(argv)
    if not __debug__:
        parser.error("The gameplay checks require Python assertions. Disable -O and PYTHONOPTIMIZE.")
    if not options.exe.is_file():
        parser.error(f"{options.exe} is missing. Build with cargo build --locked --features dev-tools.")
    survival_suites = ("zombies", "coop_doors")
    arena_suites = ["combat", "arsenal", "modes", "network", *survival_suites]
    selected = options.suite or (arena_suites if options.arena else suites)
    if options.arena and (options.map or not set(selected).issubset(arena_suites)):
        parser.error(f"--arena supports {', '.join(arena_suites)} without --map")
    options.log_dir.mkdir(parents=True, exist_ok=True)
    arena = None
    if options.arena:
        from arena import build_arena
        arena = build_arena(options.log_dir, DEFAULT_MAP, survival=any(s in selected for s in survival_suites))
        print(f"Using synthetic test arena in {arena}", flush=True)
    start_game = partial(Game, options.exe, asset_root=arena)
    results = {}

    def check(name, test):
        start = time.monotonic()
        try:
            evidence = test()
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

    def local(name, args, test, paused=True):
        with start_game(args, options.log_dir, name=name, paused=paused) as game:
            result = test(game)
            game.save("end", game.state())
            return result

    for suite in selected:
        if suite == "maps":
            catalog = json.loads((ROOT / "gameplay/multiplayer/maps.json").read_text(encoding="utf-8"))
            for zone in options.map or [entry["id"] for entry in catalog]:
                check(zone, lambda: local(zone, dedicated(zone, "tdm"), lambda game: test_level(game, zone)))
        elif suite == "modes":
            from modes import SCENARIOS, mode_args, test_mode, test_modifiers
            if not options.mode or "modifiers" in options.mode:
                check("modifiers", lambda: local("modifiers", dedicated(DEFAULT_MAP, "tdm", bots=6)
                                                 + mode_args("modifiers"), test_modifiers))
            for mode in options.mode or SCENARIOS:
                if mode == "modifiers":
                    continue
                check(mode, lambda: local(mode, dedicated(DEFAULT_MAP, mode) + mode_args(mode),
                                          lambda game: test_mode(game, mode)))
        elif suite == "combat":
            from combat import (test_bot_sightlines, test_bots, test_combat, test_equipment,
                                test_scope_reload, test_streaks)
            check(suite, lambda: local(suite, dedicated(DEFAULT_MAP, "tdm"), test_combat))
            check("scope_reload", lambda: local("scope_reload", dedicated(DEFAULT_MAP, "tdm", bots=2),
                                                test_scope_reload))
            check("equipment", lambda: local("equipment", dedicated(DEFAULT_MAP, "tdm"), test_equipment))
            check("bot_sightlines", lambda: local("bot_sightlines", dedicated(DEFAULT_MAP, "tdm", bots=4),
                                                 test_bot_sightlines))
            check("streaks", lambda: local("streaks", dedicated(DEFAULT_MAP, "tdm")
                                          + ["--time-limit", "1800", "--score-limit", "500"], test_streaks))
            for name, mode in (("bots", "tdm"), ("bot_tags", "conf")):
                check(name, lambda: local(name, dedicated(DEFAULT_MAP, mode, bots=8)
                                          + ["--time-limit", "240", "--score-limit", "8"], test_bots))
        elif suite == "arsenal":
            from arsenal import validate
            check(suite, lambda: local(suite, dedicated(DEFAULT_MAP, "tdm")
                                       + ["--time-limit", "3600", "--score-limit", "1000"], validate))
        elif suite == "menu":
            from menu import test_menu
            check(suite, lambda: local(suite, ["--menu"], test_menu, False))
        elif suite == "network":
            from network import test_network
            check(suite, lambda: test_network(start_game, options.log_dir))
        elif suite == "zombies":
            from zombies import test_survival
            zones = ["origins"] if arena else options.map or ["origins", "tranzit", "dierise", "buried"]
            for zone in zones:
                label = "survival-arena" if arena else f"survival-{zone}"
                check(label, lambda: test_survival(start_game, options.log_dir, zone))
        elif suite == "coop_render":
            from network import test_coop_render
            for zone in options.map or ["origins"]:
                check(f"coop-render-{zone}", lambda: test_coop_render(start_game, options.log_dir, zone))
        elif suite == "coop_doors":
            from network import test_coop_doors
            check(suite, lambda: test_coop_doors(start_game, options.log_dir))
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

            zones = options.map or [DEFAULT_MAP, "mp_raid"]
            for zone in zones:
                check(f"render-{zone}", lambda: local(f"render-{zone}", ["--mp", "--map", zone], capture, False))
            if DEFAULT_MAP in zones:
                from first_person import validate as first_person
                from arsenal_visual import validate as coated_weapon
                args = ["--mp", "--mode", "tdm", "--map", DEFAULT_MAP, "--bots", "5"]
                check("render-weapons", lambda: local("render-weapons", args, first_person))
                check("render-camo", lambda: local("render-camo", args, coated_weapon))
                check("render-ctf", lambda: local("render-ctf", ["--mp", "--mode", "ctf", "--map",
                                                       DEFAULT_MAP, "--bots", "5"], test_objective_render))
    print(f"{sum(row['passed'] for row in results.values())}/{len(results)} passed in {options.log_dir}")
    return 0 if results and all(row["passed"] for row in results.values()) else 1


if __name__ == "__main__":
    sys.exit(main())
