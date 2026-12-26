"""Run with python -m unittest discover -s tools -p test_asset_export.py."""
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from export_fx import dependencies

TOOLS = Path(__file__).resolve().parent


class Effects(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = TOOLS.parent / "gameplay/origins"
        cls.catalog = json.loads((root / "fx_catalog.json").read_bytes())
        cls.tracers = json.loads((root / "tracers.json").read_bytes())

    def test_tracked_effects_resolve(self):
        particles, models = dependencies(self.catalog, {}, self.tracers)
        self.assertTrue(particles)
        self.assertTrue(models)

    def test_missing_placement_effect(self):
        effects = dict(self.catalog["effects"])
        del effects[self.catalog["map_effects"][0]["name"]]
        with self.assertRaisesRegex(ValueError, "Missing FX definitions"):
            dependencies(dict(self.catalog, effects=effects), {}, self.tracers)

    def test_missing_weapon_effect(self):
        weapon = {"info": {"viewFlashEffect": ",missing_flash"}}
        with self.assertRaisesRegex(ValueError, "missing_flash"):
            dependencies(self.catalog, {"test": weapon}, self.tracers)

    def test_missing_tracer_material(self):
        with self.assertRaisesRegex(ValueError, "missing_tracer"):
            dependencies(self.catalog, {}, {"test": {"material": ",missing_tracer"}})


@unittest.skipUnless(shutil.which("pwsh"), "PowerShell 7 required")
class EntryPoint(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="asset setup ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.script = self.root / "tools/export_assets.ps1"
        self.script.parent.mkdir()
        shutil.copyfile(TOOLS / self.script.name, self.script)
        self.authored = self.root / "gameplay/origins"
        (self.authored / "ui").mkdir(parents=True)
        for name in ("game", "weapons", "enemies", "audio", "cinematics", "fx_catalog"):
            (self.authored / (name + ".json")).write_text("{}")
        (self.authored / "ui/test.svg").write_text("<svg/>")

    def invoke(self, *args):
        return subprocess.run(
            ["pwsh", "-NoProfile", "-NonInteractive", "-File", self.script,
             "-GameDir", self.root / "absent game", *args],
            capture_output=True, text=True, errors="replace",
        )

    def test_gameplay_only_needs_no_steam_path(self):
        env = {k: v for k, v in os.environ.items() if k.casefold() != "programfiles(x86)"}
        result = subprocess.run(
            ["pwsh", "-NoProfile", "-NonInteractive", "-File", self.script, "-GameplayOnly"],
            env=env, capture_output=True, text=True, errors="replace",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.root / "target/assets/game.json").is_file())

    def test_invalid_install_stops_before_downloads(self):
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("zm_tomb.ff", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_gameplay_only_stages_all_authored_files_offline(self):
        for _ in range(2):
            result = self.invoke("-GameplayOnly")
            self.assertEqual(result.returncode, 0, result.stderr)
        assets = self.root / "target/assets"
        for file in self.authored.rglob("*"):
            if file.is_file():
                self.assertEqual((assets / file.relative_to(self.authored)).read_bytes(), file.read_bytes())
        self.assertFalse((self.root / "target/tools").exists())
