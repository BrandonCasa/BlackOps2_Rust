import copy
import math
import unittest

from client import ValidationFailure
from dead_air_range import _aimed_sights, _assembly, _check_recoil, _check_sights, _review_cases


WEAPON = "weapon.riptide_zm"


def rig():
    groups = [dict(part=name, translation=[0, 0, 0], rotation=[0, 0, 0, 1], visible=True)
              for name in ("ActionRoot", "Body", "Trigger", "Magazine")]
    hands = {name: dict(position=[1, 2, 3], rotation=[0, 0, 0, 1])
             for name in ("right_wrist", "left_wrist", "trigger_finger", "support_finger")}
    return dict(rig=1, weapon=WEAPON, held=True, visible=True, hands=hands, groups=groups,
                source="embedded://origins/weapons/dead_air/models/socket.gltf#Scene0",
                glb="embedded://origins/weapons/dead_air/models/riptide.glb",
                draws=12, visible_draws=12,
                native_surfaces=0, visible_native_surfaces=0)


class StationRange(unittest.TestCase):
    def test_focused_review_keeps_both_capacities_and_default_runs_all_families(self):
        self.assertEqual(len(_review_cases(None)), 8)
        self.assertEqual(_review_cases("riptide"), (("riptide", 36, 54, 0.065),))
        for typo in ("", "whitewater", "Riptide"):
            with self.assertRaises(ValidationFailure):
                _review_cases(typo)

    def test_review_batch_preserves_order_and_rejects_partial_matches(self):
        self.assertEqual(_review_cases("relay, corona"),
                         (("relay", 9, 18, 0.37), ("corona", 6, 12, 0.44)))
        for invalid in ("relay,", "relay,relay", "relay,unknown"):
            with self.assertRaises(ValidationFailure):
                _review_cases(invalid)

    def test_front_and_rear_must_both_meet_the_camera_axis(self):
        rear, front = [0., .0002, -.25], [0., -.0001, -.7]
        self.assertEqual(_check_sights(dict(sights_in_camera=[rear, front]))["error_mm"], [.2, .1])
        for bad in ([front, rear], [[0., .06, -.25], front], [rear, [.06, 0., -.7]]):
            with self.assertRaises(ValidationFailure):
                _check_sights(dict(sights_in_camera=bad))

    def test_leviathan_scope_requires_mask_open_center_and_hidden_gun(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from PIL import Image

        name = "weapon.harpoon_upgraded_zm"
        model = rig() | dict(weapon=name, visible=False, visible_draws=0)
        state = dict(weapon_assemblies=[model])
        with TemporaryDirectory() as folder:
            frame = dict(path=str(Path(folder) / "optic.png"))
            for fill in (0, 255):
                Image.new("L", (100, 50), fill).save(frame["path"])
                with self.assertRaises(ValidationFailure):
                    _aimed_sights(state, name, frame)
            image = Image.new("L", (100, 50))
            image.paste(180, (30, 10, 70, 40))
            image.save(frame["path"])
            self.assertEqual(_aimed_sights(state, name, frame), dict(scope=True, rig=1))
            model["visible_draws"] = 1
            with self.assertRaises(ValidationFailure):
                _aimed_sights(state, name, frame)

    def test_native_mesh_or_static_display_cannot_pass_as_equipped(self):
        state = dict(weapon_assemblies=[rig() | {"held": False}, rig()])
        self.assertEqual(_assembly(state, WEAPON)["rig"], 1)
        for override in (dict(held=False), dict(visible=False), dict(hands={}),
                         dict(glb=None), dict(glb=rig()["glb"].replace("riptide", "morse")),
                         dict(draws=0, visible_draws=0), dict(visible_draws=11),
                         dict(native_surfaces=1), dict(source="model_export/rifle.glb#Scene0")):
            state["weapon_assemblies"][-1] = rig() | override
            with self.assertRaises(ValidationFailure):
                _assembly(state, WEAPON)

    def test_upgraded_weapon_retains_its_family_assembly(self):
        name = "weapon.riptide_upgraded_zm"
        state = dict(weapon_assemblies=[rig() | dict(weapon=name)])
        self.assertEqual(_assembly(state, name)["glb"], rig()["glb"])

    def test_actual_trigger_and_finger_both_have_to_move(self):
        idle, shot = rig(), rig()
        shot["groups"][0]["translation"] = [-18, 0, 0]
        shot["hands"]["right_wrist"]["position"][0] -= .018
        shot["groups"][2]["rotation"] = [0, 0, math.sin(.14), math.cos(.14)]
        shot["hands"]["trigger_finger"]["rotation"] = [0, 0, math.sin(.11), math.cos(.11)]
        _check_recoil({}, idle, shot)
        for key in ("hands", "groups"):
            static = copy.deepcopy(shot)
            # Negating a quaternion cannot count as angular displacement.
            part = static[key]["trigger_finger"] if key == "hands" else static[key][2]
            part["rotation"] = [0, 0, 0, -1]
            with self.assertRaises(ValidationFailure):
                _check_recoil({}, idle, static)
