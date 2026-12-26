"""Extract the recordings used by the tracked sound and cinematic catalogs."""
import json
import argparse
import sys
from pathlib import Path


def export_recordings(out, banks, catalog, movies):
    from scripts.cod.t6 import sab

    paths = {sound["path"] for sound in catalog["sounds"]}
    paths.update(stem["path"] for movie in movies.values() for stem in movie["stems"])
    for path in sorted(paths):
        destination = out / path
        # OAT strips the raw or devraw root and appends the playback extension.
        name = str(Path(path).with_suffix("")).replace("/", "\\")
        found = banks.find(sab.snd_hash("raw\\" + name)) or banks.find(sab.snd_hash("devraw\\" + name))
        if not found:
            raise ValueError(f"Missing recording: {path}")
        bank, entry = found
        extension, data = bank.clip(entry)
        if extension != destination.suffix:
            raise ValueError(f"Unexpected recording format for {path}: {extension}")
        if destination.is_file() and destination.read_bytes() == data:
            continue
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(data)
    print(f"Verified and exported {len(paths)} recordings from the installed sound banks")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--tool", type=Path, required=True)
    parser.add_argument("--game", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--zone", action="append", help="Export only these source banks; repeat for a bounded audit.")
    args = parser.parse_args()
    sys.path.insert(0, str(args.tool.resolve()))
    from scripts.cod import backends

    from scripts.cod.t6 import sab

    if args.zone:
        for name in args.zone:
            language = "english" if name.startswith("en_") else "all"
            zone = args.game / "zone" / language / (name + ".ff")
            output = args.out / "audio" / "source" / name
            backends.for_fastfile(str(zone)).dump(str(zone), str(output), "sound")
        return

    catalog = json.loads((args.out / "audio.json").read_bytes())
    movies = json.loads((args.out / "cinematics.json").read_bytes())
    export_recordings(args.out, sab.Banks(args.game / "sound"), catalog, movies)


if __name__ == "__main__":
    main()
