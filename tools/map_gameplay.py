"""Bind the solo scenarios to the local entity, path and animation exports."""
import argparse
import collections
import copy
import json
import math
from pathlib import Path
import shutil

from zombie_maps import MAPS

GAMEPLAY = Path(__file__).resolve().parents[1] / "gameplay"
ORIGINS = GAMEPLAY / "origins"
INCH = 0.0254


def load(path):
    return json.loads(path.read_bytes())


def save(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, separators=(",", ":"),
                               allow_nan=False) + "\n", encoding="utf-8")


def xyz(vector):
    x, y, z = map(float, vector.split() if isinstance(vector, str) else vector)
    return [x * INCH, z * INCH, -y * INCH]


def at(row):
    return xyz(row["origin"])


def yaw(row):
    return math.radians(float(row.get("angles", "0 0 0").split()[1]))


def rotation(row):
    pitch, angle, roll = [math.radians(float(v)) * .5 for v in row.get("angles", "0 0 0").split()]
    x, y, z = map(math.sin, (roll, angle, -pitch))
    a, b, c = map(math.cos, (roll, angle, -pitch))
    return [b * c * x + y * z * a, y * c * a + b * z * x,
            b * z * a - y * c * x, b * c * a - y * z * x]


def zone_id(name):
    return name.replace("zone_", "zone.", 1)


def node_id(node):
    return f'node.native.{node["index"]}'


def classic(row):
    return (not row.get("script_gameobjectname") or "zclassic" in row["script_gameobjectname"])


def navigation(nodes, endpoints):
    def endpoint(node):
        return dict(index=node["index"], type=node["type"], spawn_flags=node["spawnflags"],
                    position=at(node), yaw=math.radians(node["angle"]),
                    targetname=node["targetname"], link_name=node["script_linkName"],
                    noteworthy=node["script_noteworthy"], target=node["target"],
                    **endpoints[str(node["index"])])

    links = []
    for node in nodes:
        for i, link in enumerate(node["links"]):
            if not link["negotiationLink"]:
                continue
            target = nodes[link["target"]]
            name = node["animscript"]
            if not name:
                raise ValueError(f"Traversal node {node['index']} has no animscript")
            links.append({
                "id": f'link.native.{node["index"]}.{i}', "from": node_id(node),
                "to": node_id(target), "traversal": "jump" if "jump" in name else "climb",
                "source_animation": name,
                "negotiation": dict(cost=link["fDist"] * INCH, flags=link["flags"],
                                    disconnect_count=link["disconnectCount"],
                                    start=endpoint(node), end=endpoint(target)),
            })
    return links


class Scenario:
    def __init__(self, key, root):
        self.key = key
        self.zone = MAPS[key][0]
        self.root = root
        self.rules = load(GAMEPLAY / key / "rules.json")
        self.entities = load(root / "entities.json")["entities"]
        self.by_name = collections.defaultdict(list)
        for row in self.entities:
            if row.get("targetname"):
                self.by_name[row["targetname"]].append(row)
        self.nodes = load(root / "pathdata.json")["nodes"]
        self.models = load(root / "clipmap.json")["cmodels"]
        self.hulls = load(root / "brush_hulls.json")
        self.game = load(ORIGINS / "game.json")
        self.game["solo_revive"]["downed_weapon"] = "weapon.m1911_upgraded_zm"
        self.shared = self.game["content"]
        self.content = self.game["content"] = {k: [] for k in self.shared}
        self.content["localized_strings"] = self.shared["localized_strings"]
        self.content["navigation_links"] = navigation(self.nodes, load(root / "path_endpoints.json"))
        self.access = self.game["access"] = dict(spawns=[], spawners=[], entrances=[], doors=[],
                                               flag_links=[])
        self.game["environment"] = dict(brush_entities=[], ownership=[])
        self.game.pop("navigation_zones")
        self.game["waypoints"] = []
        self.game["survey_views"] = []
        self.bounds = []
        self.links = collections.defaultdict(list)
        self.stations = dict(boxes=[])
        self.presentations = {}
        self.bind_presentations()
        self.zones()
        self.start()

    def bind_presentations(self):
        for file in sorted((self.root / "model_export").glob("*_lod0.glb")):
            name = file.name.removesuffix("_lod0.glb")
            self.presentations["actor." + name] = dict(
                id="actor." + name, scene=f"model_export/{file.name}#Scene0",
                sounds=[], animations=[])
        aliases = {row["id"]: row for row in self.shared["presentations"]}
        for item in self.shared["powerups"]:
            if item["id"] == "powerup.zombie_blood":
                continue
            source = aliases[item["presentation"]]
            if (self.root / source["scene"].split("#")[0]).is_file():
                self.presentations[source["id"]] = source
                self.content["powerups"].append(item)
        self.content["powerups"].extend([
            dict(id="powerup.random_perk", duration=0, presentation="actor.zombie_pickup_perk_bottle"),
            dict(id="powerup.carpenter", duration=0, presentation="actor.zombie_carpenter"),
        ])
        self.content["animations"] = [a for a in self.shared["animations"]
                                      if a["skeleton"].startswith("actor.p6_anim_zm_barricade_board_")]

    def hulls_for(self, row):
        model = self.models[int(row["model"][1:])]
        for index in model["brushes"]:
            hull = self.hulls[str(index)]
            vertices = list(dict.fromkeys(map(tuple, hull["vertices"])))
            yield dict(id=f'volume.{row["id"]}.{index}', position=at(row), vertices=vertices,
                       contents=hull["contents"])

    def zones(self):
        names = set()
        for row in self.entities:
            if row["classname"] != "info_volume":
                continue
            name = row.get("targetname")
            if row.get("script_noteworthy") != "player_volume" and name != "zone_start_lower":
                continue
            names.add(name)
            for hull in self.hulls_for(row):
                axes = list(zip(*hull["vertices"]))
                bounds = [(x + min(v), x + max(v)) for x, v in zip(at(row), axes)]
                self.bounds.append((bounds, zone_id(name)))
        start = set(self.rules["start"])
        if start - names:
            raise ValueError(f"Initial zones without volumes: {start - names}")
        self.content["zones"] = [dict(id=zone_id(n), initially_open=n in start)
                                 for n in sorted(names)] + [dict(id="zone.unassigned", initially_open=False)]
        for src, dest, flag in self.rules["links"]:
            if src not in names or dest not in names:
                raise ValueError(f"Unknown zone in {src} -> {dest}")
            self.connection(zone_id(src), zone_id(dest), flag)
        reachable = start.copy()
        while True:
            before = len(reachable)
            for src, dest, _ in self.rules["links"]:
                if src in reachable or dest in reachable:
                    reachable.update((src, dest))
            if len(reachable) == before:
                break
        if names - reachable:
            raise ValueError(f"Disconnected player volumes in {self.key}: {sorted(names - reachable)}")

    def nearest(self, position):
        def distance(volume):
            return sum(max(lo - v, v - hi, 0) ** 2 for (lo, hi), v in zip(volume[0], position))
        return min(self.bounds, key=distance)[1]

    def connection(self, start, end, flag):
        cid = f"connection.{flag}.{start}.{end}"
        if cid not in self.links[flag]:
            self.content["zone_connections"].append({
                "id": cid, "from": start, "to": end,
                "initially_open": flag in ("always_on", "init_classic_adjacencies"),
            })
            self.links[flag].append(cid)

    def start(self):
        starts = [e for e in self.by_name["initial_spawn_points"] if e.get("script_int") == "1"]
        self.game["spawn_points"] = [at(e) for e in starts]
        self.game["spawn"] = at(starts[0])
        self.game["yaw"] = yaw(starts[0]) - math.pi / 2

    def interaction(self, row, key, definition, action, reach=2., hold=0.):
        placement = "placement." + key
        self.content["placements"].append(dict(
            id=placement, definition=definition, position=at(row), yaw=yaw(row),
            zone=self.nearest(at(row))))
        self.content["interactions"].append(dict(
            id="interaction." + key, placement=placement, action=action, reach=reach,
            hold_seconds=hold, hidden_prompt=False))
        return placement

    def spawns(self, archetypes):
        zones = {zone["id"] for zone in self.content["zones"]}
        goals = {}
        entries = {n["targetname"]: n for n in self.nodes if n["type"] == 17 and n["targetname"]}
        for goal in self.by_name["exterior_goal"]:
            node = entries.get(goal.get("target"))
            if node is None:
                continue
            self.access["entrances"].append(dict(node=node_id(node), position=at(goal)))
            if goal.get("script_string"):
                goals[goal["script_string"]] = at(goal)
        aliases = {"zone_bar": "zone_underground_bar", "zone_church": "zone_church_main",
                   "zone_courthouse": "zone_underground_courthouse",
                   "zone_courthouse2": "zone_underground_courthouse2"}
        for row in self.entities:
            kinds = set(row.get("script_noteworthy", "").split())
            if not (kinds & {"spawn_location", "riser_location", "faller_location"}):
                continue
            name = row.get("targetname", "")
            if not name.endswith("_spawners") or not classic(row):
                continue
            name = name.removesuffix("_spawners")
            if self.key == "buried":
                name = aliases.get(name, name)
            zone = zone_id(name)
            if zone not in zones:
                zone = self.nearest(at(row))
            mode = row.get("script_string")
            # zm_highrise_ffotd changes this blue-building entry to a ground rise.
            if self.key == "dierise" and row.get("guid") == "C94D6720":
                kinds = {"riser_location"}
            self.access["spawns"].append(dict(
                id=f'spawn.native.{row["id"]}', position=at(row), zone=zone, yaw=yaw(row),
                rising="riser_location" in kinds, falling="faller_location" in kinds,
                find_flesh=mode == "find_flesh" or "faller_location" in kinds,
                desired_origin=goals.get(mode)))
        for archetype in archetypes:
            sources = [e for e in self.entities if e["classname"] == archetype]
            for source in sources or [None]:
                self.access["spawners"].append(dict(
                    id=f"spawner.{archetype}.{len(self.access['spawners'])}",
                    archetype=archetype, position=at(source) if source else [0., 0., 0.],
                    yaw=yaw(source) if source else 0., desired_origin=None))

        for row in self.entities:
            if not row["classname"].startswith("zbarrier_zmcore_BasicWoodBarrier"):
                continue
            name = row.get("targetname")
            node = entries.get(name)
            if not node:
                continue
            repair = next((e for e in self.by_name[name] if e["classname"] == "script_struct"
                           and "radius" in e), None)
            target = next((self.nodes[l["target"]] for l in node["links"]
                           if l["negotiationLink"]), None)
            if not repair or not target:
                raise ValueError(f"Missing repair or entry link for window {name}")
            key = "barrier." + name
            placement = self.interaction(row, key, key, dict(kind="barrier", barrier=key),
                                         2.392934, 1.)
            self.content["barriers"].append(dict(
                self.shared["barriers"][0], id=key, placement=placement,
                entry=node_id(node), exit=node_id(target), attack_yaw=yaw(row),
                initially_open="hide_pieces" in row["classname"],
                repair_origin=at(repair), repair_yaw=yaw(repair),
                repair_radius=float(repair["radius"]) * INCH,
                repair_height=float(repair["height"]) * INCH))

    def doors(self):
        targets = collections.defaultdict(list)
        for row in self.by_name["zombie_door"] + self.by_name["zombie_debris"]:
            if row.get("target") and classic(row):
                targets[row["target"]].append(row)
        for name, triggers in targets.items():
            primary = triggers[0]
            if self.key == "tranzit" and primary.get("script_noteworthy") in ("local_electric_door", "electric_door"):
                continue
            flag = primary.get("script_flag") or "door_" + name
            debris = primary["targetname"] == "zombie_debris"
            if not self.links[flag]:
                zone = self.nearest(at(primary))
                self.connection(zone, zone, flag)
            props, blocks = [], []
            for row in self.by_name[name]:
                if row["classname"] == "script_brushmodel":
                    blocks.extend(self.hulls_for(row))
                if row["classname"] != "script_model" or not row.get("model"):
                    continue
                visual = "actor." + row["model"]
                if visual not in self.presentations:
                    raise ValueError(f"Missing door model {visual}")
                props.append(dict(presentation=visual, position=at(row), yaw=yaw(row),
                                  offset=xyz(row.get("script_vector", "0 0 0")),
                                  turn=math.radians(float(row.get("script_angles", "0 0 0").split()[1]))))
            links = self.links[flag]
            door = dict(connection=links[0], connections=links, debris=debris,
                        seconds=1. if debris else .5, props=props, blocks=blocks,
                        sound="sound.door.debris" if debris else "sound.door.bunker")
            self.access["doors"].append(door)
            for trigger in triggers:
                if "zombie_cost" in trigger:
                    self.interaction(trigger, f'door.{trigger["id"]}', links[0],
                                     dict(kind="door", connection=links[0],
                                          price=int(trigger["zombie_cost"])), 2.3)
                    self.content["interactions"][-1]["source_trigger"] = f'trigger.native.{trigger["id"]}'
        self.access["flag_links"] = [dict(flag=f, connections=c) for f, c in self.links.items()]

    def brushes(self):
        meshes = load(self.root / "world.json")["models"]
        triangles = load(self.root / "brush_partitions.json")
        doors = {row.get("target") for row in self.by_name["zombie_door"] + self.by_name["zombie_debris"]}
        environment = self.game["environment"]
        rendered = set()
        for row in self.entities:
            if not row.get("model", "").startswith("*"):
                continue
            index = int(row["model"][1:])
            count = meshes[index]["surfaceCount"]
            if row["classname"] != "script_brushmodel" and count == 0:
                continue
            rendered.add(index)
            target = row.get("targetname", "")
            visual = target not in ("atd2_marker_lit", "elevator_dragon_lit", "sq_lantern_symbol")
            solid = (target not in doors and target not in ("elevator_delete", "elevator_mantle",
                     "ghost_zone_door_clip", "reactor_core_stairs_blocker", "atd2_marker_lit",
                     "zombie_traversal_clip", "leaper_traversal_clip", "leaper_clip")
                     and row.get("script_noteworthy") != "atd2_marker_unlit"
                     and not target.startswith("elevator_"))
            if self.key == "tranzit" and target in (
                    "bus_path_blocker", "bus_door_blocker", "trigger_plow", "hatch_mantle",
                    "hatch_clip", "ladder_mantle", "plow_clip", "cow_catcher_path_blocker",
                    "diner_hatch_mantle"):
                solid = False
            ident = f'brush.native.{row["id"]}'
            model = self.models[index]
            box = model["bounds"]
            center = xyz(box["midPoint"].values())
            half = list(map(abs, xyz(box["halfSize"].values())))
            bounds = [[v + sign * h for v, h in zip(center, half)] for sign in (-1, 1)]
            shapes = [dict(hull, position=[0, 0, 0]) for hull in self.hulls_for(row)]
            environment["brush_entities"].append(dict(
                id=ident, position=at(row), rotation=rotation(row), bounds=bounds,
                source={k: v for k, v in row.items() if isinstance(v, str)},
                volumes=shapes, triangle_shapes=[triangles[str(p)] for p in model["partitions"]],
                visual_meshes=count,
                initial_state=dict(visible=visual, solid=solid, removed=not classic(row))))
            environment["ownership"].append(dict(id=ident, owner="access" if target in doors else "native",
                                                   shootable=row.get("script_noteworthy")=="bullseye"))
        missing = {i for i, m in enumerate(meshes) if i and m["surfaceCount"]} - rendered
        if missing:
            raise ValueError(f"Unbound brush models {missing}")

    def walls(self):
        melee = {"tazer_knuckles_zm": 6000, "bowie_knife_zm": 3000}
        for row in self.entities:
            if row.get("targetname") not in ("weapon_upgrade", "tazer_upgrade",
                                              "bowie_upgrade", "claymore_purchase"):
                continue
            mode = row.get("script_noteworthy", "")
            if mode and "zclassic" not in mode:
                continue
            key = row["zombie_weapon_upgrade"]
            price = melee[key] if key in melee else self.rules["weapons"][key]["price"]
            weapon = "weapon." + key
            self.interaction(row, f'wall.{row["id"]}', weapon,
                             dict(kind="weapon", weapon=weapon, price=price,
                                  ammo_price=None if key in melee else price // 2))

    def machines(self):
        perks = {p["id"]: p for p in self.shared["perks"]}
        names = dict(quickrevive="quick_revive", armorvest="juggernog", fastreload="speed_cola",
                     longersprint="stamin_up", additionalprimaryweapon="mule_kick", rof="double_tap",
                     scavenger="whos_who",
                     nomotionsensor="vulture_aid")
        unique = dict(whos_who=("Who's Who", 2000, "whoswho"),
                      vulture_aid=("Vulture Aid Elixir", 3000, "vulture"))
        for row in self.by_name["zm_perk_machine"]:
            if "zclassic" not in row.get("script_string", ""):
                continue
            kind = row["script_noteworthy"].removeprefix("specialty_")
            if kind == "weapupgrade":
                self.stations["pack"] = dict(position=at(row), yaw=yaw(row))
                continue
            if kind == "scavenger" and self.key == "tranzit":
                # solo_tombstone_removal removes the machine and trigger in Classic.
                continue
            name = names[kind]
            model = row["model"]
            if self.key == "dierise":
                if name == "stamin_up":
                    name, model = "mule_kick", "zombie_vending_three_gun"
                if name == "whos_who":
                    model = "p6_zm_vending_chugabud"
            ident = "perk." + name
            if name in unique:
                title, price, bottle = unique[name]
                perk = dict(id=ident, name=title, price=price, icon="ui." + name,
                            drink=dict(perks["perk.quick_revive"]["drink"],
                                       bottle="weapon.zombie_perk_bottle_" + bottle))
            else:
                perk = copy.deepcopy(perks[ident])
            perk.update(generator=None, presentation="actor." + model + "_on",
                        off_presentation="actor." + model, bump_trigger=None)
            for label in ("presentation", "off_presentation"):
                if perk[label] not in self.presentations:
                    raise ValueError(f"Missing perk model {perk[label]}")
            self.content["perks"].append(perk)
            self.interaction(row, name, ident, dict(kind="perk", perk=ident))
        boxes = [e for e in self.entities if e["classname"] == "zbarrier_zmcore_MagicBox" and classic(e)]
        boxes.sort(key=lambda row: row["script_noteworthy"] != "start_chest_zbarrier")
        self.stations["boxes"] = [dict(position=at(row), yaw=yaw(row)) for row in boxes]
        self.stations["weapons"] = ["weapon." + w for w in self.rules["box"]]

    def ui(self):
        directory = self.root / "ui"
        directory.mkdir(exist_ok=True)
        # The rangefinder pass loads its atlas directly, outside the HUD catalog.
        scope = "mtl_t6_attach_rfo_reticle.svg"
        shutil.copyfile(ORIGINS / "ui" / scope, directory / scope)
        catalog = self.content["ui_assets"]
        for row in self.shared["ui_assets"]:
            if row["path"].endswith(".svg"):
                if row["id"].startswith(("ui.tomb_", "ui.hud_tomb_", "ui.waypoint_arrow_tomb",
                                         "ui.zm_capture_meter_", "ui.zm_hud_icon_",
                                         "ui.zom_hud_craftable_", "ui.chalkmarks_hellcatraz_")):
                    continue
                shutil.copyfile(ORIGINS / row["path"], self.root / row["path"])
            elif not (self.root / row["path"]).with_suffix(".dds").exists() and not (self.root / row["path"]).exists():
                continue
            catalog.append(row)
        for family in ("maps", self.key):
            for path in sorted((GAMEPLAY / family / "ui").glob("*.svg")):
                shutil.copyfile(path, directory / path.name)
                catalog.append(dict(id="ui." + path.stem, path="ui/" + path.name))
        catalog.append(dict(id="ui.hud_40mmgrenade", path="ui/hud_40mmgrenade_32x32.svg"))
        loading, menu = {
            "tranzit": ("loadscreen_transit_classic", "loadscreen_transit_classic"),
            "dierise": ("loadscreen_dierise", "menu_zm_map_highrise_large"),
            "buried": ("loadscreen_buried_zclassic_processing", "menu_zm_map_buried_large"),
        }[self.key]
        for name, image in (("loadscreen", loading), ("menu_map", menu)):
            catalog.append(dict(id="ui." + name, path=f"images/{image}.ktx2"))
        weapons = load(self.root / "weapons.json")
        ids = [row["id"] for row in catalog + weapons["ui_assets"]]
        if len(ids) != len(set(ids)):
            raise ValueError(f"Duplicate HUD images for {self.key}")
        required = {"ui." + row["icon"] for row in load(GAMEPLAY / self.key / "parts.json")}
        required.update(p["icon"] for p in self.content["perks"] if p.get("icon"))
        required.update(w["hud"][field] for w in weapons["weapons"] for field in ("center", "side")
                        if w.get("hud") and w["hud"].get(field))
        if missing := required.difference(ids):
            raise ValueError(f"Missing {self.key} HUD images: {sorted(missing)}")

    def write(self):
        from map_loadouts import weapons, enemies
        self.spawns(enemies(self))
        weapons(self)
        self.doors()
        self.brushes()
        self.walls()
        self.machines()
        self.ui()
        self.content["presentations"] = list(self.presentations.values())
        save(self.root / "game.json", self.game)
        save(self.root / "stations.json", self.stations)
        save(self.root / "map.json", self.key)
        print(self.key, {k: len(v) for k, v in self.access.items()},
              {k: len(v) for k, v in self.content.items() if v})


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--map", choices=("tranzit", "dierise", "buried"), required=True)
    parser.add_argument("--assets", type=Path, required=True)
    args = parser.parse_args()
    Scenario(args.map, args.assets).write()
