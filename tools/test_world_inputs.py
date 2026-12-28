"""Exercise the installed-content contract produced by export_world_inputs.py."""
import json
import os
import unittest
from pathlib import Path

ASSETS = Path(os.getenv("ORIGINS_TEST_ASSETS", "target/assets"))


@unittest.skipUnless((ASSETS / "world.json").is_file(), "Export Origins to check the world inputs")
class WorldInputs(unittest.TestCase):
    def test_staged_zombie_worlds(self):
        for zone, root in (("zm_tomb", ASSETS), ("zm_highrise", ASSETS / "levels/dierise"),
                           ("zm_buried", ASSETS / "levels/buried"), ("zm_transit", ASSETS / "levels/tranzit")):
            if not (root / "world.json").is_file():
                continue
            with self.subTest(zone=zone):
                world = json.loads((root / "world.json").read_bytes())
                self.assertEqual(world["baseName"], zone)
                self.assertTrue(world["surfaces"])
                self.assertEqual(len(world["staticModels"]), world["staticModelCount"])
                self.assertEqual({m["model"] for m in world["staticModels"]}, set(world["modelGeometry"]))
                self.assertEqual(len(world["primaryLights"]), len(world["shadowGeometry"]))
                self.assertEqual((root / world["vertexFile"]).stat().st_size,
                                 world["vertexCount"] * world["vertexStride"])
                self.assertEqual((root / world["indexFile"]).stat().st_size,
                                 world["indexCount"] * world["indexStride"])
                sky = world["sky"]["model"]
                self.assertIn(sky, json.loads((root / "native_models.json").read_bytes()))
                visions = {
                    "zm_tomb": ("zm_tomb", "zm_tomb_rain", "zm_tomb_snow"),
                    "zm_transit": ("zm_transit_base_off", "zm_transit_base_on"),
                    "zm_highrise": ("zm_highrise", "zm_highrise_off", "zm_highrise_on"),
                }
                for vision in visions.get(zone, (zone,)):
                    self.assertTrue((root / "vision" / f"{vision}.vision").is_file(), vision)
