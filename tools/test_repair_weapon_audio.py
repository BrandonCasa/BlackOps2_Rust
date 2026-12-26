import unittest

from repair_weapon_audio import group_gains


class SoundGroups(unittest.TestCase):
    def test_group_cycles_report_the_repeated_name(self):
        groups = [{"name": "master", "parent": "", "attenuationMp": 32768},
                  {"name": "gun", "parent": "master", "attenuationMp": 10000}]
        master, gun = group_gains(groups)
        self.assertAlmostEqual(gun, master * 10000 / 65535)
        groups[0]["parent"] = "gun"
        with self.assertRaisesRegex(ValueError, "master"):
            group_gains(groups)
