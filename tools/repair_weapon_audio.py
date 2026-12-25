"""Restore alias levels and stereo routing from the original sound records."""
import argparse
import csv
import json
import math
from pathlib import Path


def stereo_pan(preset):
    front, back, center, lfe, left, right = (
        float(preset[key]) for key in ("front", "back", "center", "lfe", "left", "right")
    )
    surround = math.sqrt(0.5)
    sides = front + back * surround
    mono = [sides * side + (center + lfe) * surround for side in (left, right)]
    stereo = [(sides + (center * 0.7 + lfe * 0.5) * surround) * side
              for side in (left, right)]
    return [mono, stereo]


def group_gains(groups):
    by_name = {group["name"]: group for group in groups}
    gains = []
    for group in groups:
        gain = 1.
        while group:
            gain *= int(group["attenuationMp"]) / 65535.
            group = by_name[group["parent"]] if group["parent"] else None
        gains.append(gain)
    return gains


def repair(assets, catalog, pans, groups):
    gains = group_gains(groups)
    sounds = {sound["id"]: sound for sound in catalog["sounds"]}
    records = {}
    for bank in ("code_post_gfx_zm", "en_code_post_gfx_zm", "common_zm", "en_common_zm",
                 "patch_zm", "dlc3_load_zm", "dlc4_load_zm", "zm_tomb", "zm_tomb_patch", "en_zm_tomb"):
        for path in (assets / "audio/source" / bank / "sound_aliases").glob("*.json"):
            record = json.loads(path.read_text())
            records[record["name"].lower()] = record["entries"]
    aliases = catalog["audio"]["aliases"]
    for name, alias in aliases.items():
        entries = records[name.lower()]
        for sound, original in zip(alias["native"], entries, strict=True):
            if sound["id"] != original["id"]:
                raise ValueError(f"Source alias identity mismatch for {name}")
            gain = gains[(original["flags0"] >> 17) & 31]
            if sound["sound"] is not None:
                sounds[sound["sound"]]["volume"] = original["volMin"] / 65535. * gain
            sound["volume_max"] = original["volMax"] / 65535. * gain
            if not sound["panning"]:
                sound["pan"] = stereo_pan(pans[original["pan"]])
    return {"source_aliases": len(aliases)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--catalog", type=Path, required=True)
    parser.add_argument("--pans", type=Path, required=True,
                        help="Original soundbank/globals/pan.csv")
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    catalog = json.loads(args.catalog.read_text())
    with args.pans.open(encoding="utf-8", newline="") as stream:
        pans = list(csv.DictReader(stream))
    with args.pans.with_name("group.csv").open(encoding="utf-8", newline="") as stream:
        groups = list(csv.DictReader(stream))
    report = repair(args.assets, catalog, pans, groups)
    args.catalog.write_text(json.dumps(catalog, indent=2) + "\n", encoding="utf-8", newline="\n")
    args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Restored original levels for {report['source_aliases']} aliases")
