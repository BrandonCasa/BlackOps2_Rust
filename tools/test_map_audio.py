"""Exercise the shared Die Rise alias graph without an installation or any recordings."""
import json
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import map_audio


SHOT = "wpn_bal_knife_fire_plr"
UPGRADED = SHOT + "_pap"
LEFT = "wpn_bal_knife_flux_l_plr_pap"
RIGHT = "wpn_bal_knife_flux_r_plr_pap"
EMPTY = "wpn_crossbow_dryfire_plr"
RELOAD = "fly_bal_knife_load"


def sound_graph(zone="zm_highrise", *, missing=None, local=()):
    shared = dict.fromkeys(("dst_spark_pop", "dst_spark_thin", "zmb_pwr_rm_bolt_impact",
                            "zmb_pwr_rm_trail", "evt_fridge_locker_close", "evt_fridge_locker_open",
                            "zmb_vault_bank_withdraw", "zmb_vault_bank_deposit",
                            "wpn_bal_knife_pickup_npc", "dst_spark_sml", EMPTY, RELOAD, SHOT))
    shared.update({UPGRADED: LEFT, LEFT: RIGHT, RIGHT: SHOT})
    shared.pop(missing, None)

    def walk(path):
        bank = Path(path).stem
        aliases = shared if bank == "so_zclassic_zm_transit" else dict.fromkeys(local)
        rows = [{"name": key, "secondary": value} for key, value in aliases.items()]
        asset = SimpleNamespace(name=bank, record=dict(ducks=[], radverbs=[], alias=rows))
        return SimpleNamespace(check=lambda: None, by_type=lambda _: [asset])

    def alias_list(bank, row, *_):
        return {"entries": [dict(bank=bank, secondary=row["secondary"])]}

    driver = SimpleNamespace(master={}, entry=lambda name, index, row, *_: row)
    modules = {
        "scripts.cod": SimpleNamespace(backends=SimpleNamespace(for_fastfile=lambda _: SimpleNamespace(walk=walk))),
        "scripts.cod.t6.dumpers.sound": SimpleNamespace(alias_list=alias_list),
    }
    args = SimpleNamespace(zone=Path(zone + ".ff"), game=Path("."))
    with patch.dict(sys.modules, modules), patch.object(map_audio, "Driver", return_value=driver), \
            patch.object(map_audio, "sound_zones", return_value=[args.zone]):
        return map_audio.catalog(args, None)[0]["audio"]


class BallisticKnifeAudio(unittest.TestCase):
    def test_upgraded_shot_keeps_the_complete_secondary_chain_and_local_priority(self):
        audio = sound_graph(local=[SHOT])
        aliases = audio["aliases"]
        for name, secondary in ((UPGRADED, LEFT), (LEFT, RIGHT), (RIGHT, SHOT), (SHOT, None)):
            self.assertEqual(aliases[name]["native"][0]["secondary"], secondary)
        self.assertEqual(aliases[SHOT]["native"][0]["bank"], "zm_highrise")
        self.assertFalse(audio["absent"])
        self.assertNotIn(SHOT, sound_graph("zm_buried")["aliases"])

    def test_missing_flux_is_reported_instead_of_silently_losing_the_base_shot(self):
        with self.assertRaisesRegex(ValueError, RIGHT):
            sound_graph(missing=RIGHT)

    def test_knife_variants_bind_fire_dry_fire_and_the_reload_note(self):
        audio = sound_graph()
        audio["ambient"] = {}
        weapons = {f"knife_ballistic_{variant}{upgrade}zm": {
            "info": {"fireSoundPlayer": UPGRADED if upgrade else SHOT, "emptyFireSoundPlayer": EMPTY}}
            for variant in ("", "bowie_", "no_melee_") for upgrade in ("", "upgraded_")}
        clip = "viewmodel_b_knife_reload"
        fixtures = {
            "entities": {"fx": {"placements": []}},
            "fx_catalog": {"effects": {}},
            "source-weapons": weapons,
            "source-viewmodel-clips": {clip: {"fps": 30, "notes": [["sndnt#" + RELOAD, 0.5]]}},
            "weapons": {"animations": [{"id": "animation." + clip}]},
        }
        with patch.dict(sys.modules, {"scripts.cod.t6.sab": SimpleNamespace(snd_hash=lambda _: 0)}), \
                patch.object(Path, "read_bytes", lambda p: json.dumps(fixtures[p.stem]).encode()):
            result = map_audio.gameplay(Path("."), audio)
        for name in weapons:
            expected = UPGRADED if "upgraded" in name else SHOT
            for action in ("shot", "throw"):
                self.assertEqual(result["bindings"][f"weapon.{name}.{action}"], expected)
            self.assertEqual(result["bindings"][f"weapon.{name}.dry_fire"], EMPTY)
        self.assertEqual(result["timelines"]["animation." + clip], [{"seconds": 0.5, "alias": RELOAD}])
