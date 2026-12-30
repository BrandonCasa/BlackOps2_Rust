"""Build native multiplayer server levels without the client rendering or UI inputs."""
import argparse
from concurrent.futures import ProcessPoolExecutor
from functools import partial
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

from map_gameplay import save
from mp_maps import MAPS, gameplay, layers
from mp_props import export
from verify_mp_map import verify_gameplay

FILES = ("collision.bin", "props.json", "pathdata.json", "match.json")


def stage(zone, assets, reports):
    from scripts.cod import backends

    backend = backends.for_fastfile(str(zone))
    current = backend.walk(str(zone))
    props, static = gameplay(zone, assets, backend, dedicated=True)
    export(assets, list(layers(zone, current)), props, static)
    result = verify_gameplay(zone.stem, assets)
    reports.mkdir(parents=True, exist_ok=True)
    save(reports / "server-coverage.json", result)
    print(result, flush=True)


def level(args, name):
    zone = args.zone / (name + ".ff")
    print(f"Exporting {name} server data", flush=True)
    with TemporaryDirectory(prefix="mp-stage-", dir=args.assets) as tmp:
        work = Path(tmp) / "assets"
        work.mkdir()
        stage(zone, work, args.reports / name)
        destination = args.assets / name
        destination.mkdir(exist_ok=True)
        for file in FILES:
            (work / file).replace(destination / file)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tool", required=True, type=Path)
    parser.add_argument("--zone", required=True, type=Path)
    parser.add_argument("--assets", required=True, type=Path)
    parser.add_argument("--reports", required=True, type=Path)
    parser.add_argument("--maps", choices=MAPS, nargs="+", required=True)
    parser.add_argument("--jobs", type=int, default=1)
    args = parser.parse_args()
    sys.path.insert(0, str(args.tool))
    args.assets.mkdir(parents=True, exist_ok=True)
    names = list(dict.fromkeys(args.maps))
    with ProcessPoolExecutor(min(args.jobs, len(names))) as pool:
        list(pool.map(partial(level, args), names))


if __name__ == "__main__":
    main()
