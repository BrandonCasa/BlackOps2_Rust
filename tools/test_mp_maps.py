import json
import math
import struct
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from mp_maps import CATALOG, MAPS, environment, loading_zone, match_data, write_collision
from mp_props import demolition_zone, play_modes
from verify_mp_map import check_collision


def brush(half):
    return {"bounds": {"midPoint": dict(x=0, y=0, z=0), "halfSize": dict(zip("xyz", half))}}


def row(cls="script_model", name="", position="0 0 0", **values):
    return dict(classname=cls, targetname=name, origin=position, **values)


class MultiplayerMap(unittest.TestCase):
    def test_worker_reuses_only_shared_layers_from_same_installation(self):
        from mp_maps import SHARED, layers, shared_layers

        walked = []

        def read(path):
            walked.append(path)
            return path

        backend = SimpleNamespace(walk=read)
        sdk = SimpleNamespace(backends=SimpleNamespace(for_fastfile=lambda path: backend))
        self.addCleanup(shared_layers.cache_clear)
        with patch.dict("sys.modules", {"scripts.cod": sdk}):
            for folder, name in (("game", "mp_raid"), ("game", "mp_carrier"), ("other", "mp_raid")):
                zone = Path(folder) / (name + ".ff")
                shared = [str(zone.with_name(layer + ".ff")) for layer in SHARED]
                self.assertEqual(list(layers(zone, name)), [*shared, name])
        self.assertEqual(len(walked), 2 * len(SHARED))

    def test_water_uses_its_technique_family_and_preserves_sparse_slots(self):
        from mp_maps import water_techniques

        slots = {f"techniques[{i}]": None for i in range(36)}
        slots["techniques[4]"] = dict(name="lit", flags=193, passCount=1)
        slots["techniques[7]"] = dict(name="spot", flags=209, passCount=1)
        original = SimpleNamespace(record={"techniqueSet": SimpleNamespace(record=slots)})
        self.assertEqual(water_techniques(original), [
            dict(slot=4, name="lit", flags=193, passCount=1),
            dict(slot=7, name="spot", flags=209, passCount=1),
        ])

    def test_only_resolved_water_moves_out_of_opaque_rendering(self):
        from mp_maps import forward_water

        pool = dict(techniqueSet="wpc_cod7water_q516wf90", cameraRegion="litOpaque")
        other = dict(techniqueSet="unrelated", cameraRegion="litOpaque")
        forward_water(pool)
        forward_water(other)
        self.assertEqual(pool["cameraRegion"], "litTrans")
        self.assertEqual(other["cameraRegion"], "litOpaque")

    def test_all_zone_ids_unique_and_bound_to_their_load_pack(self):
        self.assertEqual(len(json.loads(CATALOG.read_bytes())), len(MAPS))
        self.assertEqual(len(MAPS), 31)
        self.assertEqual(loading_zone("mp_nuketown_2020"), "dlc0_load_mp")
        self.assertEqual(loading_zone("mp_takeoff"), "dlc4_load_mp")
        self.assertEqual(loading_zone("mp_raid"), "code_post_gfx_mp")
        self.assertEqual(sum(d is None for d in MAPS.values()), 14)
        for dlc in range(1, 5):
            self.assertEqual(list(MAPS.values()).count(dlc), 4)

    def test_spawn_axes_and_native_objective_order(self):
        rows = [row("mp_tdm_spawn", position="100 50 25"), row("mp_dm_spawn", angles="0 90 0"),
                row(name="ctf_flag_allies"), row(name="ctf_flag_axis"), row(name="hq_hardpoint"),
                row("script_origin", "koth_zone_center", "500 0 0", script_index="2"),
                row("script_struct", "koth_zone_center", "500 0 0", script_index="2"),
                row("script_origin", "koth_zone_center", "0 0 0", script_index="1"),
                row("trigger_multiple", "koth_zone_trigger", "498 0 0", model="*1"),
                row("trigger_multiple", "koth_zone_trigger", "0 0 0", model="*2")]
        rows += [row(name="bombzone", script_label="_" + key) for key in "ab"]
        rows += [row(name="flag_primary", script_label="_" + key, radius="100") for key in "abc"]
        models = [None, brush([100, 50, 25]), brush([100, 100, 100])]
        data = match_data("mp_raid", rows, models)
        self.assertEqual(data["spawns"][0]["position"], [2.54, .635, -1.27])
        self.assertAlmostEqual(data["spawns"][0]["yaw"], -math.pi / 2)
        self.assertEqual(data["spawns"][1]["yaw"], 0)
        hills = [p for p in data["objectives"] if p["kind"] == "hill"]
        self.assertEqual([p["index"] for p in hills], [1, 2])
        self.assertEqual(hills[1]["half_extents"], [2.54, .635, 1.27])
        self.assertAlmostEqual(hills[1]["position"][0], 498 * .0254)
        with self.assertRaisesRegex(ValueError, "dom_c"):
            match_data("mp_raid", rows[:-1], models)
        rows[-2]["classname"] = "trigger_radius"
        rows.append(row("script_struct", "flag_primary", "0 0 50", script_label="_b", script_index="2"))
        sites = match_data("mp_dockside", rows, models)["objectives"]
        middle, = [point for point in sites if point["kind"] == "dom_b"]
        self.assertEqual((middle["index"], middle["position"], middle["radius"]), (2, [0., 0., 0.], 2.54))

    def test_render_brush_excludes_world_and_collision_only_submodels(self):
        rows = [row("script_brushmodel", model="*1", script_gameobjectname="dom")]
        data = environment(rows, {1: {"origin": [100, 50, 25], "entity": 0}},
                           [None, brush([100, 100, 100])],
                           [{"surfaceCount": i} for i in (20, 1, 0)])
        part, = data["brush_entities"]
        self.assertEqual(part["position"], [2.54, .635, -1.27])
        self.assertEqual(part["source"]["model"], "*1")
        self.assertEqual(part["source"]["script_gameobjectname"], "dom oneflag")
        self.assertEqual(rows[0]["script_gameobjectname"], "dom")
        self.assertEqual(part["visual_meshes"], 1)

    def test_modes_share_their_authored_objects_without_guessing_aliases(self):
        def modes(labels, targets=()):
            return play_modes(row(script_gameobjectname=labels), demolition_zone(targets))
        self.assertEqual(modes("ctf dom"), ["ctf", "dom", "oneflag"])
        self.assertEqual(modes("sd"), ["dem", "sd"])
        self.assertEqual(modes("bombzone"), ["dem", "sd"])
        self.assertEqual(modes("bombzone", [row(name="bombzone_dem")]), ["sd"])
        self.assertEqual(modes("bombzone_dem", [row(name="bombzone_dem")]), ["dem"])
        self.assertEqual(modes("hack tag"), ["hack", "tag"])
        self.assertEqual(modes("dom [all_modes]"), [])

    def test_headless_mesh_welds_positions_preserving_contents_and_mode(self):
        primitive = {"attributes": {"POSITION": 0, "_SURFACE": 2}, "indices": 1}
        doc = {"nodes": [
            {"mesh": 0, "extras": {"group": "soup"}},
            {"mesh": 0, "extras": {"group": "clip", "contents": "0x10000", "entity": 0}},
        ], "meshes": [{"primitives": [primitive]}]}
        # Interleaved position/surface buffer and uint16 faces. Include both
        # a buffer view offset and a per-attribute offset.
        points = [(1., 0., 0.), (0., 1., 0.), (0., 0., 1.)]
        glb = bytearray(b"pad!")
        for point in points:
            glb.extend(struct.pack("<3fB3x", *point, 2))
        glb.extend(struct.pack("<6H", 0, 1, 2, 2, 1, 0))
        doc["bufferViews"] = [
            dict(byteOffset=4, byteLength=48, byteStride=16),
            dict(byteOffset=52, byteLength=12),
        ]
        doc["accessors"] = [
            dict(bufferView=0, type="VEC3", componentType=5126, count=3),
            dict(bufferView=1, type="SCALAR", componentType=5123, count=6),
            dict(bufferView=0, type="SCALAR", componentType=5121, count=3, byteOffset=12),
        ]
        reader = SimpleNamespace(read_glb=lambda path: (doc, glb))
        collision = SimpleNamespace(ENGINE_SURFACES=["default", "unused", "brick"],
                                    SURFACE_TYPES_BY_GAME={"t6": ["default", "brick"]},
                                    SURFACE_TYPE_SHIFT=20)
        sdk = {"scripts.cod.gltf": reader, "scripts.cod.collision": collision}
        with tempfile.TemporaryDirectory() as tmp, patch.dict("sys.modules", sdk):
            path = Path(tmp) / "collision.bin"
            modes, flags = write_collision(None, path, [row(name="bombzone_dem", script_gameobjectname="bombzone_dem")])
            self.assertEqual(modes, {1: ("dem",)})
            self.assertEqual(flags, {0: 1 << 20, 1: 1 << 20})
            binary = path.read_bytes()
            self.assertEqual(struct.unpack_from("<4sI", binary), (b"MPC1", 2))
            self.assertEqual(struct.unpack_from("<III", binary, 8), (1, 3, 2))
            self.assertEqual(struct.unpack_from("<III", binary, 80), (65536, 3, 2))
            self.assertEqual(len(binary), 152)
            self.assertEqual(binary[20:56], b"".join(struct.pack("<3f", *p) for p in points))
            self.assertEqual(struct.unpack_from("<6I", binary, 56), (0, 1, 2, 2, 1, 0))
            for length in range(len(binary)):
                with self.subTest(prefix=length), self.assertRaises(ValueError):
                    check_collision(binary[:length], modes)
            self.assertEqual(check_collision(binary, modes), 4)
            with self.assertRaisesRegex(ValueError, "Invalid collision size"):
                check_collision(binary[:-1], modes)
            with self.assertRaisesRegex(ValueError, "Invalid collision index"):
                check_collision(binary[:-4] + struct.pack("<I", 3), modes)
            with self.assertRaisesRegex(ValueError, "Wrong collision header"):
                check_collision(binary, {"2": ["dem"]})
            glb[16] = 0
            with self.assertRaisesRegex(ValueError, "Mixed surface"):
                write_collision(None, path, [])
            for i in [16, 32, 48]:
                glb[i] = 1
            with self.assertRaisesRegex(ValueError, "Unknown collision surface"):
                write_collision(None, path, [])
            glb.pop()
            with self.assertRaisesRegex(ValueError, "Invalid collision accessor"):
                write_collision(None, path, [])
            self.assertEqual(path.read_bytes(), binary)
