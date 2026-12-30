"""Assisted, single-session campaign routes using the live BRP controller."""
import importlib
import math

from client import ValidationFailure
from routes import capture


class MapRun:
    def __init__(self, client, level, side, *, protect_only=False):
        self.client = client
        self.session = client.session
        self.level = level
        self.side = side
        self.route = importlib.import_module(level)
        self.assists = (dict(god=True, points=self.state()["round"]["points"], ammo=False, doors=False)
                        if protect_only else dict(god=True, points=100000, ammo=True, doors=True))
        self.client.send(dict(op="assist", **self.assists), label="Set up the assisted session")
        self.client.input(60, label="Settle on the opening floor")
        start = self.state()
        self.check(start["player"]["grounded"], "Player did not settle onto the starting floor")
        self.check(start["round"]["number"] == 1, "Expected a live round-one start")
        self.capture(f"{level}_start")

    @staticmethod
    def check(condition, message):
        if not condition:
            raise ValidationFailure(message)

    def validate(self, state):
        self.check(state["session"] == self.session and state["map"] == self.level,
                   "Map or session changed during an uninterrupted run")
        self.check(state["control"]["owned"] and not state["control"]["aborted"],
                   "Lost control of the live session")
        self.check(not state["control"]["failure"], state["control"]["failure"])
        return state

    def state(self):
        return self.validate(self.client.state())

    def wait(self, predicate, seconds=30):
        return self.client.wait(lambda s: predicate(self.validate(s)), seconds=seconds)

    def capture(self, name):
        return capture(self.client, name)

    def milestone(self, name):
        before = self.state()["control"]["tick"]
        if name == "collectibles":
            outcomes = self.collectibles()
        elif name == "combat" and self.level == "buried":
            from buried_combat import combat
            outcomes = combat(self)
        else:
            outcomes = getattr(self.route, name)(self)
            if name == "finale" and self.level in ("dierise", "buried"):
                outcomes["collectibles"] = self.collectibles()
        state = self.state()
        self.check(isinstance(outcomes, dict) and outcomes and state["control"]["tick"] > before,
                   f"No gameplay evidence recorded for {name}")
        return dict(start_tick=before, end_tick=state["control"]["tick"], session=self.session,
                    evidence=outcomes, interactions=state["interaction"]["accepted"],
                    screenshot=self.capture(f"{self.level}_{name}"))

    def collectibles(self):
        name = "activate bottle" if self.level == "buried" else "activate teddy bear"
        sites = [s for s in self.state()["map_interactions"] if s["enabled"] and s["prompt"] == name]
        self.check(len(sites) == 3, f"Expected three distinct objects for {name}")
        for count, site in enumerate(sites, 1):
            self.stage(site["position"], entity=site["entity"])
            self.capture(f"{self.level}_secret_{count}")
            before = self.state()["control"]["simulation_seconds"]
            after = self.use(site, stage=False)
            self.check(after["collectibles"]["found"] == count, f"Wrong counter after {name} {count}")
            self.check(all(other["entity"] != site["entity"] for other in after["map_interactions"]),
                       f"Could activate the same object twice after {name}")
            if count < len(sites):
                self.check(not after["collectibles"]["activated"], "Secret activated too soon")
        final = self.wait(lambda s: s["collectibles"]["activated"], seconds=3)
        elapsed = final["control"]["simulation_seconds"] - before
        self.check(elapsed >= 1.0 - 1.0 / 60, "Missing delay after the third collectible")
        return dict(positions=[site["position"] for site in sites], **final["collectibles"])

    def find(self, predicate):
        sites = self.state()["map_interactions"]
        found = next((s for s in sites if predicate(s)), None)
        if not found:
            raise ValidationFailure(f"No matching map interaction among {len(sites)} live sites")
        return found

    def candidates(self, position, aim, reach):
        """Use the ordinary frozen-world physics probe to find supported, visible poses."""
        x, y, z = position
        # Favor short approaches. Try a second ring where nearby debris blocks the first.
        for radii in ((1.0, 1.5), (0.53, 1.25)):
            points = [[x + radius * math.cos(i * math.pi / 4), y + height,
                       z + radius * math.sin(i * math.pi / 4)]
                      for radius in radii for height in (-1.25, -0.45, 0.22, 0.95) for i in range(8)]
            probes = self.client.rpc("origins/validator/jump_probes", [
                dict(feet=p, aim=p, velocity=[0, 0, 0], view=aim, include_tank=True)
                for p in points], timeout=15)["results"]
            player = self.state()["player"]
            origins = player["feet"]
            eye_height = player["eye"][1] - origins[1]
            seen = set()
            for p in sorted(probes, key=lambda p: (not p["view_clear"], math.dist(p["feet"], origins))):
                if p["landed"] is None or not p["clear"] or not p["playable"]:
                    continue
                feet = p["staging_feet"]
                if not -0.4 <= y - feet[1] <= 2.25:
                    continue
                if reach and math.dist([feet[0], p["feet"][1] + eye_height, feet[2]], aim) > reach + 0.08:
                    continue
                key = tuple(round(v, 2) for v in feet)
                if key not in seen:
                    seen.add(key)
                    yield feet

    def stage(self, position, *, aim=None, entity=None, reach=None):
        aim = aim or position
        for feet in self.candidates(position, aim, reach):
            receipt = self.client.send(dict(op="teleport", feet=feet), allow_rejection=True,
                                       label="Stage on a supported, collision-tested floor")
            if receipt["phase"] != "executed":
                continue
            self.face(aim, minimum=12, label="Settle and inspect the target")
            state = self.state()
            if entity is None or state["interaction"]["target"] == entity:
                return state
        raise ValidationFailure(f"No reachable staging floor near {position}, target {entity}")

    def face(self, aim, *, minimum=4, label="Face the target"):
        player = self.state()["player"]
        x, y, z = (end - start for start, end in zip(player["eye"], aim))
        yaw = math.remainder(math.atan2(-x, -z) - player["yaw"], math.tau)
        pitch = math.atan2(y, math.hypot(x, z)) - player["pitch"]
        # The live controller limits rotation to 90 degrees per second.
        ticks = math.ceil(max(abs(yaw), abs(pitch)) * 60 / (math.pi / 2))
        self.client.input(max(minimum, ticks + 3), aim=aim, label=label)

    def use(self, site, *, stage=True):
        if site.get("hint") or not site.get("enabled", True):
            raise ValidationFailure(f"Interaction is unavailable: {site['prompt']}")
        for _ in range(3):
            aim = site["position"]
            before = self.state()
            if stage and before["interaction"]["target"] != site["entity"]:
                before = self.stage(aim, entity=site["entity"], reach=site.get("reach"))
            self.check(before["interaction"]["target"] == site["entity"], f"Lost focus on {site['prompt']}")
            self.client.input(math.ceil(site["seconds"] * 60) + 6, ("interact",), aim=aim,
                              label=site["prompt"])
            self.client.input(4, aim=aim)
            after = self.state()
            focus = after["interaction"]
            if focus["accepted"] > before["interaction"]["accepted"]:
                return after
            # A crossing zombie can occlude a previously visible object during the hold.
            if not stage or focus["rejection"] or focus["target"] == site["entity"]:
                break
            current = next((s for s in after["map_interactions"] if s["entity"] == site["entity"]), None)
            if not current or not current["enabled"] or current["hint"] or current["prompt"] != site["prompt"]:
                break
            site = current
        raise ValidationFailure(f"Rejected interaction with {site['prompt']}: {focus}")

    def build(self, recipe, take=True):
        sites = self.state()["map_interactions"]
        parts = [s for s in sites if s["part"] and s["part"]["recipe"] == recipe]
        self.check(parts, f"Missing unassembled parts for {recipe}")
        for part in parts:
            source = part["part"]["source"]
            carried = self.use(part)["assembly"]["held"]
            self.check(any(p and p["source"] == source for p in carried), f"Failed to carry {source}")
            assembly = self.use(self.find(lambda s: s["bench"] == recipe))["assembly"]
            self.check(any(p["source"] == source for p in assembly["attached"]),
                       f"Bench did not install {source}")
        self.check(recipe in assembly["completed"], f"{recipe} is incomplete after {len(parts)} parts")
        if take:
            assembly = self.use(self.find(lambda s: s["bench"] == recipe))["assembly"]
            self.check(assembly["equipment"] == recipe or recipe in assembly["taken"],
                       f"Did not collect the finished {recipe}")
        self.capture(f"built_{recipe}")
        return [s["part"]["model"] for s in parts]

    def power(self):
        self.check(not self.state()["power"]["on"], "Power already active before switch")
        site = self.find(lambda s: s["prompt"] == "turn on the power")
        before = self.use(site)
        started = before["control"]["simulation_seconds"]
        state = self.wait(lambda s: s["power"]["on"], seconds=35)
        seconds = state["control"]["simulation_seconds"] - started
        if self.level == "tranzit":
            self.check(28 < seconds < 34, f"Unexpected reactor timing of {seconds:.2f} seconds")
        self.capture(f"{self.level}_power")
        return seconds

    def deploy(self, recipe, *, aim=None):
        before = self.state()
        self.check(before["assembly"]["equipment"] == recipe, f"No {recipe} equipped for placement")
        previous = {d["entity"] for d in before["devices"]}
        eye = before["player"]["eye"]
        yaw = before["player"]["yaw"]
        for angle in (0, 90, -90, 180, 45, -45, 135, -135):
            a = yaw + math.radians(angle)
            point = aim or [eye[0] - 2 * math.sin(a), eye[1] - 1, eye[2] - 2 * math.cos(a)]
            self.face(point, label=f"Face the placement for {recipe}")
            self.client.input(4, ("buildable",), aim=point, label=f"Deploy {recipe}")
            self.client.input(6, aim=point)
            after = self.state()
            device = next((d for d in after["devices"]
                           if d["recipe"] == recipe and d["entity"] not in previous), None)
            if device:
                self.check(after["assembly"]["equipment"] is None, f"Duplicated {recipe}")
                self.check(device["remaining"] > 0, f"Invalid lifetime for {recipe}")
                return device
            if aim:
                break
        raise ValidationFailure(f"Could not place {recipe} from {before['player']['feet']}")

    def recover(self, device):
        site = self.find(lambda s: s["entity"] == device["entity"])
        state = self.use(site)
        self.check(state["assembly"]["equipment"] == device["recipe"], "Placed equipment was lost")
        self.check(not any(d["entity"] == device["entity"] for d in state["devices"]),
                   "Recovered equipment is still in the world")
        return state["assembly"]["durability"]
