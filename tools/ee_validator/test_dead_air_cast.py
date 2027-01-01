import unittest

from client import ValidationFailure
from dead_air_cast import ROSTER, SUITS, _check


def lineup():
    skins = [dict(slot=i, asset=f"embedded://origins/maps/dead_air/cast/{name}.glb",
                  surfaces=14, visible=14, joints=122) for i, name in enumerate(SUITS)]
    return dict(names=list(ROSTER), costumes=skins, visible_source_surfaces=[0] * 4)


class CastReview(unittest.TestCase):
    def test_actor_order_is_independent_of_asset_load_order(self):
        cast = lineup()
        cast["costumes"].reverse()
        _check(cast)

    def test_explicit_single_review_never_passes_as_the_roster(self):
        cast = lineup()
        cast["costumes"][1].update(asset=None, visible=0, surfaces=0, joints=0)
        _check(cast, only="mara")
        for target in (None, "ellis", "", "mara.glb"):
            with self.assertRaises(ValidationFailure):
                _check(cast, only=target)

    def test_native_or_unbound_mesh_cannot_pass_as_replacement(self):
        for patch in (dict(slot=0), dict(asset=None), dict(joints=1), dict(visible=13),
                      dict(surfaces=0, visible=0), dict(asset=lineup()["costumes"][2]["asset"])):
            cast = lineup()
            cast["costumes"][1].update(patch)
            with self.assertRaises(ValidationFailure):
                _check(cast)
        cast = lineup()
        cast["visible_source_surfaces"][2] = 1
        with self.assertRaises(ValidationFailure):
            _check(cast)
