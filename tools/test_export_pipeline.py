"""Exercise the scheduling and publication boundaries without a game installation."""
import asyncio
from concurrent.futures import ThreadPoolExecutor
from contextlib import redirect_stdout
import io
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from threading import Barrier
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import export_assets as pipeline
import mp_dedicated


class Pipeline(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(TemporaryDirectory(prefix="parallel export ")))
        self.assets = self.root / "assets"
        self.oat = self.root / "extracted/oat"
        self.zone = self.root / "zone/all"
        self.zone.mkdir(parents=True)
        self.enterContext(patch.multiple(pipeline, TARGET=self.root, REPORTS=self.root / "reports",
                                         LIBRARY=self.assets, OAT=self.oat, TOOLS=self.root / "tools"))
        self.enterContext(patch.object(pipeline.mp_maps, "CATALOG", self.root / "maps.json"))
        self.oat_zones = []

    def unpack(self, log, zone, names, multiplayer):
        self.oat_zones.extend(names)
        for name in names:
            folder = self.oat / name / "model_export"
            folder.mkdir(parents=True)
            (folder / "shared.glb").write_text(name)
            (folder / (name + ".glb")).touch()

    def export(self, *names, jobs=2, skip=False):
        args = SimpleNamespace(maps=list(names), jobs=jobs, skip_oat=skip, game=self.root,
                               tool=self.root / "sdk", node=self.root / "node")
        with TemporaryDirectory(dir=self.root) as work, ThreadPoolExecutor(jobs) as pool, \
                patch.object(pipeline, "unlink", self.unpack), redirect_stdout(io.StringIO()):
            return asyncio.run(pipeline.export(args, Path(work), pool))

    def test_levels_overlap_but_publish_only_after_shared_assets_shaders_and_verification(self):
        ready = Barrier(2, timeout=10)
        verified = []

        def world(log, assets, sdk, zone, report):
            ready.wait()
            self.assertEqual(report.name, zone.stem)
            (assets / "world.json").write_text(zone.stem)

        def command(log, *args):
            if log.stem in ("mp_ui", "mp_arsenal"):
                (self.root / log.stem).touch()
                return
            assets = args[args.index("--assets") + 1]
            name = log.parent.name
            self.assertEqual((assets / "world.json").read_text(), name)
            self.assertFalse((self.assets / "levels" / name / "world.json").exists())
            if log.stem == "map_shaders":
                self.assertTrue({name, *pipeline.mp_maps.SHARED} <= set(self.oat_zones))
                self.assertIn("--cache-dir", args)
                (assets / "shaders").touch()
            else:
                self.assertEqual(log.stem, "verify_mp_map")
                self.assertTrue((assets / "shaders").exists())
                self.assertTrue(all((self.root / task).exists() for task in ("mp_ui", "mp_arsenal")))
                verified.append(name)

        names = ["mp_raid", "mp_carrier"]
        with patch.object(pipeline, "command", command), patch.object(pipeline, "mp_world", world):
            timing = self.export(*names)
        self.assertCountEqual(self.oat_zones, [*pipeline.mp_maps.SHARED, *names])
        self.assertEqual(verified, names)  # First-time shader catalogs are added in selection order.
        for name in names:
            self.assertIn("verify_mp_map", timing[name])
            self.assertEqual((self.assets / "levels" / name / "world.json").read_text(), name)

    def test_zombie_dependencies_and_overlay_order(self):
        ready = Barrier(2, timeout=10)
        for part in ("town", "prealloc_farm", "diner"):
            (self.zone / f"zm_transit_gump_{part}.ff").touch()
        done = set()

        def command(log, *args):
            name = log.stem
            if name == "export_world_inputs":
                self.assertIn("map_fx", done)
                models = args[-4] / "model_export"
                self.assertEqual((models / "shared.glb").read_text(), "zm_transit_patch")
                self.assertTrue((models / "zm_transit_gump_diner.glb").exists())
            if name in ("export_animations", "export_world"):
                self.assertIn("export_world_inputs", done)
                ready.wait()
            if name == "export_animations":
                self.assertEqual([args[i + 1].name for i, arg in enumerate(args) if arg == "--overlay"],
                                 ["patch_zm", "so_zclassic_zm_transit", "zm_transit_patch"])
            if name == "map_gameplay":
                self.assertTrue({"export_animations", "export_world"} <= done)
            if name in ("map_audio", "repack_ktx2"):
                self.assertIn("map_gameplay", done)
            if name == "export_fx":
                self.assertIn("repack_ktx2", done)
            if name == "verify_assets":
                self.assertTrue({"collision-bevy", "export_fx", "map_audio", "strip_native_rig_materials"} <= done)
            done.add(name)

        with patch.object(pipeline, "command", command):
            self.export("tranzit")
        self.assertIn("verify_assets", done)
        self.assertEqual(self.oat_zones, list(pipeline.zombie_maps.zones_for(self.zone / "zm_transit.ff")))

    def test_failed_verifier_leaves_previous_level_intact(self):
        destination = self.assets / "levels/mp_raid"
        destination.mkdir(parents=True)
        (destination / "world.json").write_text("previous")

        def fail(log, *args):
            if log.stem == "verify_mp_map":
                raise ValueError("Incomplete world")

        with patch.object(pipeline, "mp_world"), patch.object(pipeline, "command", fail):
            with self.assertRaisesRegex(ValueError, "Incomplete world"):
                self.export("mp_raid", skip=True, jobs=1)
        self.assertEqual((destination / "world.json").read_text(), "previous")
        self.assertEqual(self.oat_zones, [])

    def test_refresh_replaces_only_staged_files_and_preserves_hard_links(self):
        source = self.root / "new"
        (source / "ui").mkdir(parents=True)
        (source / "ui/game.svg").write_bytes(b"new")
        (self.assets / "ui").mkdir(parents=True)
        (self.assets / "unrelated").touch()
        old = self.root / "linked"
        old.write_bytes(b"old")
        (self.assets / "ui/game.svg").hardlink_to(old)
        pipeline.publish(source, self.assets)
        self.assertEqual(old.read_bytes(), b"old")
        self.assertTrue((self.assets / "unrelated").exists())
        self.assertEqual((self.assets / "ui/game.svg").read_bytes(), b"new")

    def test_worker_restores_script_state_and_reports_an_sdk_exit_as_a_failure(self):
        world = self.root / "export_world_inputs.py"
        world.write_text(
            "import sys\n"
            "sys.path.insert(0, sys.argv[2])\n"
            "print(sys.argv[3])\n"
            "raise SystemExit('missing zone')\n"
        )
        log = self.root / "world.log"
        search, argv = sys.path[:], sys.argv[:]
        with patch.object(pipeline, "SCRIPTS", self.root), self.assertRaisesRegex(RuntimeError, "missing zone"):
            pipeline.mp_world(log, self.assets, self.root, self.zone / "mp_raid.ff", self.root)
        self.assertEqual(sys.path, search)
        self.assertEqual(sys.argv, argv)
        self.assertIn("mp_raid.ff", log.read_text())

    def test_native_failure_and_oat_error_lines_are_fatal(self):
        log = self.root / "oat.log"
        with self.assertRaisesRegex(RuntimeError, "failed"):
            pipeline.command(log, sys.executable, "-c", "raise SystemExit(7)")
        for output in ("incomplete", "Error: missing file\nFinished with 1 warning, 0 errors"):
            log.write_text(output)
            with patch.object(pipeline, "command"), self.assertRaisesRegex(RuntimeError, "OAT extraction failed"):
                pipeline.unlink(log, self.zone, ["mp_raid"], True)

    def test_dedicated_refresh_keeps_graphics_and_cleans_up_failure(self):
        args = SimpleNamespace(zone=self.zone, reports=self.root / "reports", assets=self.assets)
        level = self.assets / "mp_raid"
        level.mkdir(parents=True)
        (level / "world.json").touch()

        def stage(zone, work, report):
            for name in mp_dedicated.FILES:
                (work / name).write_text(zone.stem)

        with patch.object(mp_dedicated, "stage", stage):
            mp_dedicated.level(args, "mp_raid")
        with patch.object(mp_dedicated, "stage", side_effect=ValueError), self.assertRaises(ValueError):
            mp_dedicated.level(args, "mp_raid")
        self.assertEqual(list(self.assets.iterdir()), [level])
        self.assertEqual((level / "match.json").read_text(), "mp_raid")
        self.assertTrue((level / "world.json").is_file())
