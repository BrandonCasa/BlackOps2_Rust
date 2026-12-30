"""Regression checks for the live BRP muzzle measurements."""

import unittest

from tracers import flash


class MuzzleTests(unittest.TestCase):
    shot = {"start": [1., 2., 3.], "end": [1., 2., -6.]}
    plume = {"start": shot["start"], "tip": [1., 2., 2.76], "length": .24, "opacity": .95}

    def test_a_flash_at_the_wrong_socket_or_behind_the_muzzle_fails(self):
        flash([self.plume], self.shot, "assaultrifle", 0.)
        for bad in ([], [self.plume, self.plume], [dict(self.plume, start=[1.02, 2., 3.])],
                    [dict(self.plume, tip=[1., 2., 3.24])], [dict(self.plume, tip=[1., 2.01, 2.76])]):
            with self.assertRaises(AssertionError):
                flash(bad, self.shot, "assaultrifle", 0.)

    def test_fade_is_measured_before_extinction(self):
        dim = dict(self.plume, opacity=.06)
        flash([dim], self.shot, "assaultrifle", 1 / 60)
        flash([], self.shot, "assaultrifle", 2 / 60)
        for active, tick in (([dim], 0), ([], 1), ([self.plume], 1), ([dim], 2)):
            with self.assertRaises(AssertionError):
                flash(active, self.shot, "assaultrifle", tick / 60)

    def test_length_follows_weapon_and_close_obstruction(self):
        short = dict(self.shot, end=[1., 2., 2.87])
        flash([dict(self.plume, length=.13, tip=short["end"])], short, "assaultrifle", 0.)
        for shot, family in ((short, "assaultrifle"), (self.shot, "pistol"), (self.shot, "lmg")):
            with self.assertRaisesRegex(AssertionError, "length"):
                flash([self.plume], shot, family, 0.)
