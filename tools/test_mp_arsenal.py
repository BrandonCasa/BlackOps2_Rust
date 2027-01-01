"""Small exporter tests plus integrity checks on a locally exported multiplayer library."""

import json
import os
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest

from PIL import Image
from mp_arsenal import current, publish, write
from mp_arsenal_catalog import CATALOG, option_id
from mp_arsenal_images import Images
from mp_arsenal_models import piece, weapon


ROOT = CATALOG.parents[2]
ART = ROOT / "target/assets/multiplayer/arsenal"


class ArsenalTests(unittest.TestCase):
    def test_native_material_keeps_the_active_pass_and_only_stages_bound_maps(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            folder = root / "materials/mc"
            folder.mkdir(parents=True)
            surface = dict(stateBitsEntry=[-1, -1, 0, -1, 1], constants=[dict(name="Reflection_Amount")],
                           textures=[dict(name="Specular_Color_Map", image="spec"),
                                     dict(name="Specular_Gloss_Map", image="gloss"),
                                     dict(name="Normal_Map", image="normal"),
                                     dict(name="Color_Map", image="color"),
                                     dict(name="radiantDiffuseMap", image="editor")])
            write(folder / "lens.json", surface)
            images = Images([root], root / "out")
            images.surfaces.add("mc/lens")
            self.assertEqual(images.surface_textures(), {"color", "spec", "gloss", "normal"})
            self.assertEqual(json.loads((root / "out/materials/mc/lens.json").read_bytes()), surface)

    def test_diamond_uses_both_maps_and_keeps_gold_trim_separate(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for folder in ("mp", "materials", "images", "camo"):
                (root / folder).mkdir()
            (root / "mp/weaponoptions.csv").write_text("1,camo,,1,1\n", encoding="utf-8")
            # The shader expects SparkleMap first regardless of the source texture order.
            write(root / "materials/diamond.json", dict(textures=[
                dict(name="WarpMap", image="facets"), dict(name="SparkleMap", image="spark"),
            ]))
            write(root / "materials/gold.json", dict(textures=[dict(name="colorMap", image="gold")]))
            for name, color in (("spark", "blue"), ("facets", "green"), ("gold", "gold")):
                Image.new("RGB", (4, 4), color).save(root / f"images/{name}.dds")
            uv = [2.5, 1.5, -.25, .125]
            overrides = [
                dict(baseMaterial="body", camoMaterial="diamond"),
                dict(baseMaterial="trim", camoMaterial="gold"),
            ]
            write(root / "camo/test.json", dict(camoSets=[], camoMaterials=[
                dict(materials=[dict(shaderConsts=uv, materialOverrides=overrides)])
            ]))
            items = {"camos": [{"id": "none"}, {"id": "diamond"}]}
            palette = Images([root], root / "out").camos([root], items)
            for part, effect, files in (("body", "diamond", ["spark", "facets"]),
                                        ("trim", "metal", ["gold"])):
                binding = palette["bindings"][part]["diamond"]
                self.assertEqual(binding["uv"], uv)
                textures = [f"images/{name}.dds" for name in files]
                self.assertEqual(palette["finishes"][binding["finish"]],
                                 dict(effect=effect, material="diamond" if part == "body" else "gold",
                                      textures=textures))
                for path in textures:
                    self.assertEqual((root / "out" / path).read_bytes(), (root / path).read_bytes())

    def test_cache_tracks_new_and_changed_outputs_without_replacing_reused_files(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            cache, stage, output = root / "state.json", root / "stage", root / "output"
            for base in (stage, output):
                (base / "models").mkdir(parents=True)
                (base / "models" / "reused").write_bytes(b"same")
            (output / "models" / "changed").write_bytes(b"old")
            (stage / "models" / "changed").write_bytes(b"new")
            write(stage / "manifest.json", {"version": 2})
            stamps = publish(stage, output)
            self.assertTrue((stage / "models" / "reused").is_file())
            self.assertEqual((output / "models" / "changed").read_bytes(), b"new")
            self.assertEqual(json.loads((output / "manifest.json").read_bytes()), {"version": 2})
            write(cache, {"source": "revision", "files": stamps})
            self.assertTrue(current(output, cache, "revision"))
            self.assertFalse(current(output, cache, "different"))
            changed = output / "models" / "changed"
            modified = changed.stat().st_mtime_ns + 2_000_000_000
            changed.write_bytes(b"old")
            os.utime(changed, ns=(modified, modified))
            self.assertFalse(current(output, cache, "revision"))
            changed.write_bytes(b"")
            self.assertFalse(current(output, cache, "revision"))
            changed.unlink()
            self.assertFalse(current(output, cache, "revision"))

    def test_truncated_or_incomplete_cache_entries_request_a_rebuild(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "output"
            output.mkdir()
            write(output / "manifest.json", {"version": 2})
            cache = root / "cache.json"
            cache.write_bytes(b'{"source":"revision",')
            self.assertFalse(current(output, cache, "revision"))
            for entry in (None, [], {}, {"source": "revision"},
                          {"source": "revision", "files": {}},
                          {"source": "revision", "files": {"manifest.json": []}}):
                with self.subTest(entry=entry):
                    write(cache, entry)
                    self.assertFalse(current(output, cache, "revision"))

    def test_incomplete_staging_does_not_replace_live_assets(self):
        with TemporaryDirectory() as directory:
            stage, output = (Path(directory) / d for d in ("stage", "output"))
            for folder, image in ((stage, b"new"), (output, b"old")):
                folder.mkdir()
                (folder / "weapon.dds").write_bytes(image)
            write(output / "manifest.json", {"version": 1})
            with self.assertRaises(FileNotFoundError):
                publish(stage, output)
            self.assertEqual((output / "weapon.dds").read_bytes(), b"old")
            self.assertTrue((stage / "weapon.dds").is_file())

    def test_class_ids_are_unambiguous(self):
        items = json.loads(CATALOG.read_bytes())
        slots = ("weapons", "attachments", "camos", "perks", "wildcards", "lethal", "tactical", "scorestreaks")
        ids = [row["id"] for slot in slots for row in items[slot]]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertNotEqual(option_id("camo_ghost"), "ghost")
        self.assertIn(option_id("camo_ghost"), ids)

    def test_world_and_view_offsets_are_separate(self):
        info = dict(attachViewModel7="clip", attachWorldModel7="clip_world",
                    attachViewModelOffsetZ7="-4", attachViewModelOffsetRoll7="-15",
                    attachWorldModelOffsetX7="7", attachWorldModelTag7="tag_weapon")
        view = piece(info, True, "7")
        world = piece(info, False, "7")
        self.assertEqual(view["offset"], [0., 0., -4.])
        self.assertEqual(view["angles"], [0., 0., -15.])
        self.assertEqual(world["offset"], [7., 0., 0.])
        self.assertEqual(world["tag"], "tag_weapon")

    def test_combo_animation_overrides_a_single_mod_without_duplicating_its_mesh(self):
        info = dict(gunModel="base", worldModel="body", idleAnim="idle",
                    attachmentUniques="au_test_dualclip+grip\nau_test_dualclip")
        mods = {
            "au_test_dualclip": dict(viewModel="fastmag", disableBaseWeaponClip=1, reloadAnim="reload_fast"),
            "au_test_dualclip+grip": dict(viewModel="fastmag", reloadAnim="reload_fast_grip"),
        }
        result = weapon(info, mods)
        single, combo = result["variants"]
        self.assertTrue(single["replace_mag"])
        self.assertEqual(single["view"]["model"], "fastmag")
        self.assertIsNone(combo["view"])
        self.assertEqual(combo["requires"], ["dualclip", "grip"])
        self.assertEqual(combo["actions"], {"reloadAnim": "reload_fast_grip"})


def gltf(path):
    with path.open("rb") as data:
        magic, version, size, length, tag = struct.unpack("<4sIII4s", data.read(20))
        if magic != b"glTF" or version != 2 or tag != b"JSON" or size != path.stat().st_size:
            raise ValueError(f"Invalid GLB {path}")
        return json.loads(data.read(length))


@unittest.skipUnless((ART / "manifest.json").exists(), "requires a local multiplayer export")
class ExportedArsenalTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads((ART / "manifest.json").read_bytes())
        cls.items = json.loads(CATALOG.read_bytes())

    def test_equipped_camo_receivers_and_replacements_resolve_mp_materials(self):
        palette = self.data["camos"]
        mounted = set()
        for path in (ART / "models").glob("*.glb"):
            scene = gltf(path)
            for material in scene.get("materials", []):
                name = material["name"]
                if name not in palette["bindings"]:
                    continue
                index = material["pbrMetallicRoughness"]["baseColorTexture"]["index"]
                image = scene["images"][scene["textures"][index]["source"]]
                mounted.add((name, Path(image["uri"]).stem))
        self.assertTrue(mounted)
        replacements = {(style["material"], Path(style["textures"][0]).stem)
                        for style in palette["finishes"] if style["material"]}
        self.assertTrue(replacements)
        for name, image in mounted | replacements:
            surface = json.loads((ART / "materials" / (name + ".json")).read_bytes())
            images = {t["name"]: t["image"] for t in surface["textures"] if "name" in t}
            self.assertIn(image, {images.get(key) for key in ("colorMap", "Color_Map", "Layer1Map", "SparkleMap")}, name)
            for key in ("normalMap", "specularMap", "occlusionMap", "detailMap", "Camo_Detail_Map", "SpecularAndGloss"):
                if key in images and images[key] != "$identitynormalmap":
                    self.assertTrue((ART / "images" / (images[key] + ".dds")).is_file(), (name, key))

    def test_every_map_has_the_full_faction_set(self):
        maps = self.data["actors"]
        self.assertEqual(len(maps["teams"]), 32)
        for pair in maps["teams"].values():
            for side in pair:
                self.assertEqual(set(maps["groups"][side]), {"assault", "smg", "lmg", "sniper", "shotgun"})
                for rig in maps["groups"][side].values():
                    for name in rig.values():
                        self.assertIn(name, self.data["roots"])

    def test_references_resolve_locally(self):
        for lookup in self.data["objects"].values():
            for name in lookup.values():
                self.assertTrue((ART / "models" / (name + ".glb")).is_file(), name)
        for path in (ART / "models").glob("*.glb"):
            for texture in gltf(path).get("images", []):
                source = (path.parent / texture["uri"]).resolve()
                self.assertTrue(source.is_relative_to(ART.resolve()))
                self.assertTrue(source.is_file(), source)
        for sound in self.data["sounds"].values():
            for voice in sound:
                if voice["file"]:
                    self.assertTrue((ART / "audio" / voice["file"]).is_file())

    def test_scope_overlays_are_valid_dds_textures(self):
        for name in ("ballista", "dsr50", "envg_ir", "specter", "svu", "vzoom", "xpr50"):
            path = ART / "scopes" / f"scope_overlay_{name}.dds"
            with path.open("rb") as data:
                magic, size, _, height, width = struct.unpack("<4sIIII", data.read(20))
            self.assertEqual((magic, size), (b"DDS ", 124))
            self.assertEqual(width, height)
            self.assertGreaterEqual(width, 512)

    def test_weapon_previews_have_alpha_and_equipment_uses_the_large_icons(self):
        for row in self.items["weapons"]:
            with Image.open(ART / "icons" / (row["id"] + ".png")) as icon:
                self.assertEqual(icon.getextrema()[3], (0, 255), row["id"])
        for row in self.items["lethal"] + self.items["tactical"]:
            with Image.open(ART / "icons" / (row["id"] + ".png")) as icon:
                self.assertGreaterEqual(min(icon.size), 128, row["id"])
        for row in self.items["scorestreaks"]:
            with Image.open(ART / "icons" / (row["id"] + ".png")) as icon:
                self.assertEqual(icon.size, (256, 256), row["id"])

    def test_sustained_player_fire_has_a_loop_and_release(self):
        for name in ("minigun_mp", "minigun_wager_mp"):
            actions = self.data["weapons"][name]["actions"]
            for key in ("startFireSoundPlayer", "loopFireSoundPlayer", "loopFireEndSoundPlayer"):
                with self.subTest(weapon=name, event=key):
                    voices = self.data["sounds"][actions[key]]
                    self.assertTrue(voices)
                    if key == "loopFireSoundPlayer":
                        self.assertTrue(any(v["looping"] for v in voices))

    def test_each_clip_label_targets_its_own_animation(self):
        groups = {}
        for name, record in self.data["clips"].items():
            path, index = record["path"].split("#Animation")
            groups.setdefault(path, {})[int(index)] = name
        for path, clips in groups.items():
            filename = ART / path.removeprefix("library://multiplayer/arsenal/")
            animations = gltf(filename)["animations"]
            for index, name in clips.items():
                self.assertEqual(animations[index]["name"], name)
                self.assertTrue(animations[index]["channels"], name)

    def test_catalog_completeness(self):
        self.assertEqual(set(self.items["specs"]), set(self.data["weapons"]))
        camos = {c["id"] for c in self.items["camos"]} - {"none"}
        self.assertEqual(set().union(*(row.keys() for row in self.data["camos"]["bindings"].values())), camos)
        for style in self.data["camos"]["finishes"]:
            for filename in style["textures"]:
                self.assertTrue((ART / filename).is_file(), filename)
        for category in ("weapons", "camos", "attachments", "perks", "lethal", "tactical", "wildcards", "scorestreaks"):
            for item in self.items[category]:
                if item["id"] != "none":
                    self.assertTrue((ART / "icons" / (item["id"] + ".png")).is_file())
        for row in self.items["weapons"]:
            weapon_data = self.data["weapons"][row["id"]]
            self.assertIn(weapon_data["actions"]["idleAnim"], self.data["clips"])
            for field in ("view", "world"):
                self.assertTrue((ART / "models" / (weapon_data[field] + ".glb")).is_file())


if __name__ == "__main__":
    unittest.main()
