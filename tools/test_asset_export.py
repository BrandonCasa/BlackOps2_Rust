"""Run with python -m unittest discover -s tools -p test_asset_export.py."""
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from export_fx import dependencies
from zombie_maps import zones_for

TOOLS = Path(__file__).resolve().parent


class ZoneOrder(unittest.TestCase):
    def test_dlc_images_include_only_their_own_load_zone(self):
        for zone, dlc in (("zm_tomb", 4), ("zm_highrise", 1), ("zm_buried", 3)):
            with self.subTest(zone=zone):
                ordered = ["code_post_gfx_zm", "common_zm", "patch_zm", zone]
                if zone == "zm_buried":
                    ordered.append("so_zclassic_zm_buried")
                ordered.append(zone + "_patch")
                self.assertEqual(list(zones_for(zone + ".ff")), ordered)
                ordered.insert(1, f"dlc{dlc}_load_zm")
                self.assertEqual(list(zones_for(zone + ".ff", images=True)), ordered)

    def test_transit_layers_all_districts_before_the_scenario_and_patch(self):
        with tempfile.TemporaryDirectory() as tmp:
            for part in ("town", "prealloc_diner", "diner"):
                (Path(tmp) / f"zm_transit_gump_{part}.ff").touch()
            self.assertEqual(list(zones_for(Path(tmp) / "zm_transit.ff", images=True)), [
                "code_post_gfx_zm", "common_zm", "patch_zm", "zm_transit",
                "zm_transit_gump_diner", "zm_transit_gump_town",
                "so_zclassic_zm_transit", "zm_transit_patch",
            ])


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
        multiplayer = self.authored.parent / "multiplayer"
        multiplayer.mkdir()
        shutil.copyfile(TOOLS.parent / "gameplay/multiplayer/maps.json", multiplayer / "maps.json")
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

    def test_invalid_worker_count_stops_before_staging(self):
        result = self.invoke("-GameplayOnly", "-Jobs", "0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Jobs", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_invalid_install_stops_before_downloads(self):
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("zm_tomb.ff", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_all_remains_the_four_zombie_maps(self):
        result = self.invoke("-Map", "all")
        self.assertNotEqual(result.returncode, 0)
        for zone in ("zm_tomb", "zm_highrise", "zm_buried", "zm_transit"):
            self.assertIn(zone + ".ff", result.stderr)
        self.assertNotIn("common_mp.ff", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_mixed_case_alias_and_comma_selection(self):
        result = self.invoke("-Map", "Transit,Die Rise")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("zm_transit.ff", result.stderr)
        self.assertIn("zm_highrise.ff", result.stderr)
        self.assertNotIn("zm_tomb.ff", result.stderr)
        self.assertNotIn("zm_buried.ff", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_mp_preflight_does_not_require_zombie_zones(self):
        result = self.invoke("-Map", "mp_nuketown_2020,MP_RAID")
        self.assertNotEqual(result.returncode, 0)
        for item in ("common_mp.ff", "mp_nuketown_2020.ff", "dlc0_load_mp.ff", "mp_raid.ff"):
            self.assertIn(item, result.stderr)
        self.assertNotIn("mp_pod.ff", result.stderr)
        self.assertNotIn("common_zm.ff", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_full_multiplayer_requires_shared_ui_and_streaming_data(self):
        result = self.invoke("-Map", "mp")
        self.assertNotEqual(result.returncode, 0)
        for item in ("mp.ipak", "patch_mp.ipak", "ui_mp.ff", "mp_raid.ff", "mp_takeoff.ff",
                     "dlc0_load_mp.ff", "dlc4_load_mp.ff", "mp_nuketown_2020.ff"):
            self.assertIn(item, result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_client_preflight_reports_selected_carrier_once(self):
        result = self.invoke("-Map", "mp_carrier")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stderr.count("mp_carrier.ff"), 1, result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_single_client_map_requires_carrier_and_english_arsenal_inputs(self):
        result = self.invoke("-Map", "mp_nuketown_2020")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("zone/all/mp_carrier.ff", result.stderr)
        for zone in ("code_post_gfx_mp", "common_mp", "patch_mp", "ui_mp", "patch_ui_mp"):
            self.assertIn(f"zone/english/en_{zone}.ff", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_dedicated_selection_needs_only_server_zones(self):
        result = self.invoke("-Map", "mp_raid,mp_takeoff", "-GameplayOnly")
        self.assertNotEqual(result.returncode, 0)
        for item in ("common_mp.ff", "mp_raid.ff", "mp_takeoff.ff"):
            self.assertIn(item, result.stderr)
        for item in ("ui_mp.ff", ".ipak", "dlc4_load_mp", "zm_tomb", "mp_nuketown_2020",
                     "mp_carrier.ff", "zone/english/"):
            self.assertNotIn(item, result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_zombies_refresh_still_requires_previously_staged_endpoints(self):
        result = self.invoke("-Map", "Transit", "-GameplayOnly")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Export tranzit once", result.stderr)
        self.assertFalse((self.root / "target").exists())

    def test_rejects_unrecognized_mp_zone_before_any_export(self):
        result = self.invoke("-Map", "mp_raid,mp_no_such_map")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unknown map 'mp_no_such_map'", result.stderr)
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
