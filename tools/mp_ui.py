"""Stage multiplayer menu illustrations from the local game's UI zones."""
import argparse
import io
import sys
from pathlib import Path

from PIL import Image

from native_images import _sources


# Gameplay icons and frames are authored SVGs. Large illustrations and lettering
# belong to the player's installation and stay in the local asset directory.
ART = {
    "menu_mp_background_main2",
    "menu_mp_soldiers",
    "menu_zm_background_main",
    "menu_mp_playlist_map",
    "menu_mp_title_screen",
    "playlist_tdm",
    "playlist_ffa",
    "playlist_domination",
    "playlist_demolition",
    "playlist_kill_confirm",
    "playlist_koth",
    "playlist_headquarters",
    "playlist_ctf",
    "playlist_search_destroy",
    "playlist_gungame",
    "playlist_oic",
    "playlist_sharpshooter",
    "playlist_sticksnstones",
    "playlist_single_ctf",
}


def export(game, output):
    from scripts.cod import backends

    zone = game / "zone" / "all"
    walks = []
    for name in ("ui_mp", "patch_ui_mp"):
        path = zone / f"{name}.ff"
        walk = backends.for_fastfile(str(path)).walk(str(path))
        walk.check()
        walks.append(walk)
    images, _, _ = _sources(walks)
    selected = {entry["name"]: entry for entry in images if entry["name"] in ART}
    missing = ART - selected.keys()
    if missing:
        raise ValueError(f"Missing multiplayer menu art in {zone}: {', '.join(sorted(missing))}")

    output.mkdir(parents=True, exist_ok=True)
    for name, entry in selected.items():
        with Image.open(io.BytesIO(entry["dds"])) as picture:
            picture.save(output / f"{name}.png")
    print(f"Staged {len(selected)} multiplayer illustrations in {output}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game-dir", type=Path, required=True)
    parser.add_argument("--tool", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    sys.path.insert(0, str(args.tool.resolve()))
    export(args.game_dir, args.output)


if __name__ == "__main__":
    main()
