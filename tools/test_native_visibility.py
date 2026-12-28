"""Check exported DPVS leaf indexes and extents."""
import json
import tempfile
import unittest
from pathlib import Path

from native_visibility import export_visibility


class Record(dict):
    address = 1

    def unpack(self, fmt, field=None):
        return self[field] if field else []


class VisibilityExport(unittest.TestCase):
    def export_leaf(self, low, high):
        leaf = Record(mins=low, maxs=high, childrenOffset=0, childCount=0,
                      smodelIndexes=None, smodelIndexCount=0, startSurfIndex=0, surfaceCount=0)
        cell = Record(mins=[-5]*3, maxs=[7]*3, aabbTree=[leaf], aabbTreeCount=1,
                      portals=[], portalCount=0)
        world = {"cells": [cell], "surfaceCount": 0, "dpvs.staticSurfaceCount": 0,
                 "dpvs.smodelCount": 0, "dpvs.sortedSurfIndex": Record(), "dpvs.surfaces": [],
                 "dpvs.smodelInsts": [], "occluders": [], "dpvsPlanes.cellCount": 1, "numOccluders": 0}
        with tempfile.TemporaryDirectory() as assets:
            export_visibility(world, assets)
            return json.loads((Path(assets) / "world_visibility.json").read_bytes())["cells"][0]["trees"][0]

    def test_raid_unused_leaf_extremes_inherit_only_the_owning_cell(self):
        limit = 3.4028234663852886e38
        leaf = self.export_leaf([limit] * 3, [-limit] * 3)
        self.assertEqual(leaf["bounds"], [[-5] * 3, [7] * 3])
        self.assertEqual(leaf["children"], [0, 0])
        self.assertEqual(leaf["surfaces"], [0, 0])
        self.assertEqual(leaf["models"], [])

    def test_empty_leaf_with_authored_bounds_keeps_its_extent_and_indexes(self):
        self.assertEqual(self.export_leaf([1]*3, [2]*3), {
            "bounds": [[1]*3, [2]*3], "children": [0, 0], "surfaces": [0, 0], "models": [],
        })
