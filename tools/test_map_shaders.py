"""Contract coverage for tracked map shaders, independent of any installed game."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import track_map_shaders as tracking


class ShaderCatalog(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.library = root / "levels"
        self.reports = root / "reports"
        self.sources = root / "rendering/maps"
        self.gameplay = root / "gameplay"
        context = patch.multiple(tracking, SOURCES=self.sources, CATALOGS=self.gameplay)
        context.start()
        self.addCleanup(context.stop)

    def stage(self, level, family, body):
        assets, report = self.library / level, self.reports / level
        tracking.write(assets / "shaders" / f"{family}.wesl", tracking.common_source() + body)
        tracking.write(assets / "materials/example.json", json.dumps({
            "techniqueSet": family, "sourceProgram": {"textures": [], "constants": []},
        }))
        tracking.write(report / "map-shaders.json", json.dumps({
            family: {"materials": ["materials/example.json"]},
        }))
        tracking.write(assets / "fx_shaders.json", "{}")
        tracking.write(assets / "native_fx_source.wesl", f"// {level}")

    def test_three_zombie_maps_share_identical_programs_and_detect_drift(self):
        self.assertEqual(set(tracking.LEVELS), {"tranzit", "buried", "dierise"})
        for level in tracking.LEVELS:
            self.stage(level, "lit_" + level, "fn shared() {}\n")
        tracking.refresh(self.library, self.reports)
        for level in tracking.LEVELS:
            self.assertEqual(tracking.check(level, self.library / level, self.reports / level), 1)
        self.assertEqual(len(list((self.sources / "shared").glob("*.wesl"))), 1)
        level = "dierise"
        assets = self.library / level
        tracking.write(assets / "shaders/lit_dierise.wesl", "stale")
        with self.assertRaisesRegex(ValueError, "differs from the checked-in program"):
            tracking.check(level, assets, self.reports / level)
        tracking.write(assets / "fx_shaders.json", '{"changed":true}')
        with self.assertRaisesRegex(ValueError, "effect bindings differ"):
            tracking.check(level, assets, self.reports / level)

    def test_maps_never_share_same_name_with_different_code(self):
        for level in tracking.LEVELS:
            self.stage(level, "lit", f"// {level}\n")
        tracking.refresh(self.library, self.reports)
        for level in tracking.LEVELS:
            self.assertEqual((self.sources / level / "lit.wesl").read_text(), f"// {level}\n")


if __name__ == "__main__":
    unittest.main()
