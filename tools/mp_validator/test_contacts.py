"""The contact suite needs new GPU draws and localized, repeatable image changes."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, call, patch

from PIL import Image

import contacts


def renderer(enabled, count, mode="original"):
    passes = dict(enabled=enabled, completed_frames=count, late_frames=count, weapon_resolves=0)
    return dict(mode=mode, completed_frames=count, tlas_instances=24, contact_shadows=passes,
                gear=dict(exposure=.4, actors=4, reflection_probe=1))


class ContactTests(unittest.TestCase):
    def test_only_enabled_passes_must_advance(self):
        contacts._passes(renderer(True, 4), renderer(True, 12), "original", True)
        contacts._passes(renderer(False, 4), renderer(False, 4), "original", False)
        for enabled, count in ((True, 4), (False, 12)):
            with self.assertRaises(AssertionError):
                contacts._passes(renderer(enabled, 4), renderer(enabled, count), "original", enabled)
        with self.assertRaisesRegex(AssertionError, "Requested quality"):
            contacts._passes(renderer(True, 4), renderer(True, 12), "quality", True)
        with self.assertRaisesRegex(AssertionError, "traced"):
            contacts._passes(renderer(False, 4, "quality"), renderer(False, 4, "quality"), "quality", False)

    def test_toggle_failure_restores_visibility_and_initial_flags(self):
        game = Mock(env={"ORIGINS_BSP_SUN": "0"})
        game.wait.side_effect = [{"renderer": renderer(True, 2), "tick": 14}, TimeoutError]
        game.call.return_value = {"frame": 10}
        with patch.object(contacts, "EquipmentCapture"), self.assertRaises(TimeoutError):
            contacts.validate(game, "original")
        self.assertEqual(game.call.call_args_list[-3:], [
            call("viewmodel", visible=True),
            call("render_feature", feature="contact_shadows", enabled=True),
            call("render_feature", feature="bsp_sun", enabled=False),
        ])

    def test_measured_contacts_exclude_sky_and_distinguish_traced_floor(self):
        with TemporaryDirectory() as directory:
            paths = {}
            for prefix in ("gear", "world", "sun"):
                for phase in (("off", "restored") if prefix == "sun" else ("off", "on", "repeat")):
                    scene = Image.new("L", (320, 180), 155)
                    if prefix == "gear":
                        scene.paste(80 if phase == "on" else 90, (145, 108, 244, 174))
                    if prefix == "world" and phase == "on":
                        scene.paste(145, (24, 132, 48, 139))
                        scene.paste(145, (45, 105, 101, 114))
                    if prefix == "sun" and phase == "off":
                        scene.paste(95, (185, 120, 266, 162))
                    key = f"{prefix}-{phase}"
                    paths[key] = Path(directory) / f"{key}.png"
                    scene.save(paths[key])
            report = contacts._measure(paths)
            contacts._verify(report, "original")
            with self.assertRaisesRegex(AssertionError, "twice"):
                contacts._verify(report, "quality")
            for name in ("floor", "grille"):
                with self.assertRaisesRegex(AssertionError, name):
                    contacts._verify({**report, name: report["sky"]}, "original")
                for change in ({"means": [155, 152, 151]}, {"darkened_two": .10, "brightened_two": .09}):
                    with self.assertRaisesRegex(AssertionError, name):
                        contacts._verify({**report, name: {**report[name], **change}}, "original")
            report["floor"] = report["grille"] = report["sky"]
            contacts._verify(report, "quality")
            with self.assertRaisesRegex(AssertionError, "floor"):
                contacts._verify(report, "original")
            for name in ("hand", "rifle"):
                with self.assertRaisesRegex(AssertionError, name):
                    contacts._verify({**report, name: report["sky"]}, "quality")
            with self.assertRaisesRegex(AssertionError, "sky"):
                contacts._verify(dict(report, sky=report["rifle"]), "quality")
            paths["gear-off"] = paths["world-off"]
            with self.assertRaisesRegex(AssertionError, "silhouette"):
                contacts._measure(paths)


if __name__ == "__main__":
    unittest.main()
