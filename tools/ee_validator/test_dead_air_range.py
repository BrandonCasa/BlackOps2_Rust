import copy
import math
import unittest

from client import ValidationFailure
from dead_air_range import _assembly, _check_recoil


WEAPON = "weapon.riptide_zm"


def rig():
    groups = [dict(part=name, translation=[0, 0, 0], rotation=[0, 0, 0, 1], visible=True)
              for name in ("ActionRoot", "Body", "Trigger", "Magazine")]
    hands = {name: dict(position=[1, 2, 3], rotation=[0, 0, 0, 1])
             for name in ("right_wrist", "left_wrist", "trigger_finger", "support_finger")}
    return dict(rig=1, weapon=WEAPON, held=True, visible=True, hands=hands, groups=groups,
                source="embedded://origins/weapons/dead_air/models/socket.gltf#Scene0",
                native_surfaces=0, visible_native_surfaces=0)


class StationRange(unittest.TestCase):
    def test_native_mesh_or_static_display_cannot_pass_as_equipped(self):
        state = dict(weapon_assemblies=[rig() | {"held": False}, rig()])
        self.assertEqual(_assembly(state, WEAPON)["rig"], 1)
        for override in (dict(held=False), dict(visible=False), dict(hands={}),
                         dict(native_surfaces=1), dict(source="model_export/rifle.glb#Scene0")):
            state["weapon_assemblies"][-1] = rig() | override
            with self.assertRaises(ValidationFailure):
                _assembly(state, WEAPON)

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
