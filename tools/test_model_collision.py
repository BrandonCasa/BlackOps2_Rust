"""Source plane coordinates, brush ownership and mover collision contracts."""
import json
import tempfile
import unittest
from pathlib import Path

from native_model_inputs import export_collision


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
