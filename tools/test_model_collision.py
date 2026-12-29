"""Source plane coordinates, brush ownership and mover collision contracts."""
import json
import struct
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

from native_model_inputs import collision_triangles, export_collision
from mp_props import export, placements, surfaces, visible_surfaces
from verify_mp_map import check_collision, check_owners


class Record(dict):
    def unpack(self, fmt, key):
        return self[key]


def surface(contents=1, *, reverse=False):
    # Extents are 2 inches by 3 inches, translated to (5, 7, 11).
    plane = (0., 0., -1., -11.) if reverse else (0., 0., 1., 11.)
    triangle = Record(plane=plane, svec=(.5, 0., 0., 2.5), tvec=(0., 1/3, 0., 7/3))
    return Record(contents=contents, boneIdx=1, mins=[5., 7., 11.], maxs=[7., 10., 11.],
                  collTris=[triangle], surfFlags=5 << 20)


class MoverCollision(unittest.TestCase):
    def test_only_solid_surfaces_ship_with_original_bones_and_winding(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            model = dict(collSurfs=[surface(16), surface(), surface(reverse=True)])
            export_collision(model, root, "veh_t6_civ_bus_zombie", ["base", "door"])
            data = json.loads((root / "model_export/veh_t6_civ_bus_zombie.collision.json").read_bytes())
            self.assertEqual(data["triangles"], [[0, 1, 2], [3, 4, 5]])
            self.assertEqual(data["parts"], [dict(bone="door", start=0, end=1), dict(bone="door", start=1, end=2)])
            a, b, c = [5., 7., 11.], [7., 7., 11.], [5., 10., 11.]
            for point, expected in zip(data["vertices"], [a, b, c, a, c, b], strict=True):
                for actual, want in zip(point, expected, strict=True):
                    self.assertAlmostEqual(actual, want)

    def test_required_mover_rejects_empty_geometry(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(AssertionError, "collision surfaces are required"):
                export_collision({"collSurfs": []}, Path(tmp), "veh_t6_dlc_mkiv_tank", [])

    def test_out_of_bounds_triangle_is_rejected(self):
        part = surface()
        part["maxs"][0] = 6.
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(AssertionError, "exceed their native bounds"):
                export_collision({"collSurfs": [part]}, Path(tmp), "door", ["base", "door"])

    def test_mover_plane_reconstruction_preserves_hundredth_inch_tolerance(self):
        part = surface()
        part["maxs"][0] = 6.991
        self.assertEqual(len(list(collision_triangles(part))), 1)
        part["maxs"][0] = 6.989
        with self.assertRaisesRegex(AssertionError, "exceed their native bounds"):
            list(collision_triangles(part))


class MultiplayerProps(unittest.TestCase):
    def test_long_cables_can_round_less_than_a_millimetre_outside_the_surface(self):
        cable = surface()
        model = dict(collSurfs=[cable])
        for length, error in [(4000., .036), (1653., .0191)]:
            cable["mins"][1] = -length
            cable["maxs"][0] = 7. - error
            self.assertEqual(len(list(surfaces(model))), 1)
        cable["maxs"][0] = 6.959
        with self.assertRaisesRegex(AssertionError, "exceed their native bounds"):
            list(surfaces(model))

    def test_static_and_scripted_instances_match_at_scaled_rotated_axes(self):
        placement = dict(model="panel", origin=dict(x=10, y=20, z=30),
                         invScaledAxis=[[0., -.5, 0.], [.5, 0., 0.], [0., 0., .5]])
        row = dict(classname="script_model", model="preview", origin="10 20 30", angles="0 90 0", targetname="bombzone_dem",
                   modelscale="2", script_gameobjectname="bombzone_dem", destructibledef="break_panel")
        model = SimpleNamespace(name="panel", record=dict(collSurfs=[surface()], contents=1))
        obj = SimpleNamespace(name="break_panel", record=dict(model=model, pieces=[dict(health=45)]))
        walk = SimpleNamespace(by_type=lambda key: {"xmodel": [model], "destructibledef": [obj]}[key])
        props = list(placements([row], dict(dynEnts=[])))
        with tempfile.TemporaryDirectory() as tmp:
            assets = Path(tmp)
            (assets / "collision.bin").write_bytes(struct.pack("<4sI", b"MPC1", 0))
            (assets / "match.json").write_text('{"collision_modes":{},"collision_surface_flags":{}}')
            export(assets, [walk], props, [placement])
            data = (assets / "collision.bin").read_bytes()
            game = json.loads((assets / "match.json").read_bytes())
            self.assertEqual(check_collision(data, game["collision_modes"]), 2)
            self.assertEqual(game["collision_modes"], {"1": ["dem"]})
            self.assertEqual(game["collision_props"], {"1": 0})
            self.assertEqual(game["collision_surface_flags"], {"0": 5 << 20, "1": 5 << 20})
            self.assertEqual(data[8:68], data[68:128])
            for value, want in zip(struct.unpack_from("<3f", data, 20), [-4., 52., -30.]):
                self.assertAlmostEqual(value, want * .0254, places=6)
            prop, = json.loads((assets / "props.json").read_bytes())
            self.assertEqual((prop["health"], prop["contents"]), (45, 1))
            self.assertEqual(prop["model"], "panel")
            check_owners(data, game, [prop])
            with self.assertRaisesRegex(ValueError, "Out-of-range"):
                check_owners(data, game, [])
            with self.assertRaisesRegex(ValueError, "different modes"):
                check_owners(data, game, [dict(modes=["sd"])])
            with self.assertRaisesRegex(ValueError, "surface binding"):
                check_owners(data, dict(game, collision_surface_flags={}), [prop])

    def test_clip_weapon_stays_out_of_render_lods_without_reindexing(self):
        materials = {"clip": dict(cameraRegion="none", techniqueSet="mc_tools_example"),
                     "shadow": dict(cameraRegion="none", techniqueSet="mc_shadowcaster_example"),
                     "plastic": dict(cameraRegion="lit", techniqueSet="mc_lit")}
        def model():
            return dict(lods=[dict(surfaces=[dict(material="clip"), dict(material="shadow"),
                                              dict(material="plastic", firstIndex=6)])])
        world = dict(modelGeometry=dict(stool=model()))
        native = dict(chair=model())
        with tempfile.TemporaryDirectory() as tmp:
            assets = Path(tmp)
            (assets / "model_export").mkdir()
            visible_surfaces(assets, world, native, materials)
            sidecar = json.loads((assets / "model_export/chair.native_model").read_bytes())
            for obj in [world["modelGeometry"]["stool"], native["chair"], sidecar]:
                self.assertEqual(obj["lods"][0]["surfaces"], [dict(material="plastic", firstIndex=6)])

    def test_dynamic_quaternion_conversion_and_mode_model_exclusions(self):
        dynamic = dict(model=",panel", origin=dict(x=1, y=2, z=3), health=20, contents=-1,
                       quat=dict(x=.5, y=.5, z=.5, w=.5))
        rows = [dict(classname="script_model", model=name)
                for name in ["tag_origin", "mp_flag_neutral", "prop_suitcase_bomb", "*1"]]
        prop, = placements(rows, dict(dynEnts=[[dynamic], [dict(model=None)]]))
        self.assertEqual(prop["model"], "panel")
        self.assertEqual(prop["rotation"], [.5, .5, -.5, .5])
        self.assertEqual(prop["contents"], 0xffffffff)
