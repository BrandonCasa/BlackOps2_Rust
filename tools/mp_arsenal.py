"""Export the shared multiplayer loadout, character, weapon and effect library."""

import argparse
import filecmp
import hashlib
import json
from pathlib import Path
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory

import mp_arsenal_catalog as catalog
import mp_arsenal_clips as animation
from mp_arsenal_images import Images
import mp_arsenal_models as models
import mp_arsenal_sources as native

COMMON = ("common_mp", "common_patch_mp", "patch_mp")
UI = ("code_post_gfx_mp", "ui_mp", "patch_ui_mp")
ENGLISH = ("en_code_post_gfx_mp", "en_common_mp", "en_patch_mp", "en_ui_mp", "en_patch_ui_mp")
ASSETS = "weapon,attachment,attachmentunique,stringtable,material,xmodel,xanim,camo,image"


def extraction(game):
    zone = game / "zone/all"
    factions = sorted(path.stem for path in zone.glob("faction_*_mp.ff") if "multiteam" not in path.stem)
    return [
        ("image,material", [zone / (key + ".ff") for key in UI]),
        (ASSETS, [zone / (key + ".ff") for key in COMMON]),
        ("image,material,xmodel", [zone / (key + ".ff") for key in factions]),
        ("localize", [game / "zone/english" / (key + ".ff") for key in ENGLISH]),
    ]


def unpack(unlinker, game, batches, stage, log):
    zone = game / "zone/all"
    with log.open("wb") as report:
        for kinds, files in batches:
            result = subprocess.run([
                str(unlinker), "--no-color", "--model-format", "GLB", "--image-format", "DDS",
                "--include-assets", kinds, "--output-folder", str(stage / "?zone?"),
                "--search-path", str(zone), "--load", str(zone / "code_post_gfx_mp.ff"),
                *map(str, files),
            ], stdout=report, stderr=subprocess.STDOUT,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            if result.returncode:
                raise RuntimeError(f"Multiplayer asset extraction failed. See {log}")
    # Cross-zone iPak images are recovered with the native reader before publication.
    lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
    errors = [line for line in lines if line.startswith("ERROR:") and "Could not find data for image" not in line]
    if errors:
        raise RuntimeError(f"{errors[0]}. See {log}")
    order = (UI[0], *COMMON, *UI[1:], *(p.stem for p in batches[2][1]), *ENGLISH)
    return [stage / key for key in order]


def write(path, value):
    path.write_text(json.dumps(value, separators=(",", ":"), ensure_ascii=False) + "\n", encoding="utf-8")


def refresh_catalog(game, sources, guns):
    from scripts.cod import backends
    path = str(game / "zone/all/patch_mp.ff")
    walk = backends.for_fastfile(path).walk(path)
    walk.check()
    raw = next(a.record["buffer"].bytes() for a in walk.by_type("rawfile") if a.name == "info/bullet_penetration_mp")
    facts = catalog.build(sources, guns, catalog.records(sources, "attachment"), catalog.penetration_depths(bytes(raw)))
    catalog.write_catalog(facts)


def export(game, sources, output, stage, update=False):
    output.mkdir(parents=True, exist_ok=True)
    zone = game / "zone/all"
    recovery = stage / "cross_zone"
    guns = catalog.records(sources, "weapons")
    if update:
        refresh_catalog(game, sources, guns)
    items = json.loads(catalog.CATALOG.read_bytes())
    mods = catalog.records(sources, "attachmentunique")
    paths = models.model_names(sources)
    images = Images(sources, output)
    extras, map_effects = native.objective_models(game, stage / "objectives", images)
    paths.update(extras)
    weapons = {key: models.weapon(guns[key], mods) for key in items["specs"]}
    soldiers = models.actors(sources, paths)
    objects = models.object_models(paths, guns, items)
    used = models.used_models(objects, soldiers, weapons)
    icons = images.menu_textures(sources, items)
    images.recover(sources, zone, recovery, set(icons.values()))
    images.write_icons(icons)
    images.write_scopes(guns, mods)
    camos = images.camos(sources, items)
    roots = models.export_models(sources, paths, used, images, output, zone, recovery)
    zones = [s.name for s in sources if s.name in COMMON or s.name.startswith("faction_")]
    records = native.read(game, zones, used)
    print("Converting multiplayer weapon and character clips", flush=True)
    clips, effects = animation.export_clips(sources, output, paths, records["frames"], soldiers, weapons)
    sounds = native.recordings(game, output, map_effects | records["aliases"], effects)
    manifest = dict(objects=objects, actors=soldiers, weapons=weapons, roots=roots,
                    camos=camos, clips=clips, sounds=sounds)
    write(output / "manifest.json", manifest)
    counts = dict(models=len(used), icons=len(icons), weapons=len(weapons), camos=len(items["camos"]) - 1,
                  clips=len(clips), effects=len(sounds), textures=len(images.staged))
    print("Multiplayer arsenal", counts, flush=True)


def fingerprint(game, batches, unlinker):
    digest = hashlib.sha256()
    for path in [catalog.CATALOG, *sorted(Path(__file__).parent.glob("mp_arsenal*.py"))]:
        digest.update(path.read_bytes())
    dependencies = [unlinker, game / "zone/all/mp_carrier.ff", *(p for _, paths in batches for p in paths),
                    *sorted((game / "sound").glob("*mp*.sab*")), *sorted((game / "zone/all").glob("*mp*.ipak"))]
    for path in dependencies:
        stat = path.stat()
        digest.update(f"{path.name}/{stat.st_size}/{stat.st_mtime_ns}".encode())
    return digest.hexdigest()


def file_stamp(path):
    info = path.stat()
    if not stat.S_ISREG(info.st_mode):
        raise OSError(f"Expected a file at {path}")
    return [info.st_size, info.st_mtime_ns]


def current(output, cache, digest):
    # This report is disposable. An interrupted write or an older schema
    # must trigger an export even when a previous manifest is still present.
    try:
        entries = json.loads(cache.read_bytes())
        if not isinstance(entries, dict) or entries.get("source") != digest:
            return False
        files = entries.get("files")
        if not isinstance(files, dict) or "manifest.json" not in files:
            return False
        for name, stamp in files.items():
            path = Path(name)
            if path.anchor or ".." in path.parts or file_stamp(output / path) != stamp:
                return False
    except (OSError, ValueError):
        return False
    return True


def publish(stage, output):
    # A completed export always writes the manifest last. Require it before
    # touching the previous library, and install it after its dependencies.
    manifest = stage / "manifest.json"
    if not manifest.is_file():
        raise FileNotFoundError(manifest)
    files = {}
    paths = [p for p in stage.rglob("*") if p.is_file() and p != manifest]
    for src in [*paths, manifest]:
        relative = src.relative_to(stage)
        target = output / relative
        if not target.is_file() or not filecmp.cmp(src, target, shallow=False):
            target.parent.mkdir(parents=True, exist_ok=True)
            src.replace(target)
        files[relative.as_posix()] = file_stamp(target)
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("game", "tools", "target"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--force", action="store_true", help="Disregard the multiplayer arsenal cache")
    parser.add_argument("--write-catalog", action="store_true", help="Refresh the checked-in numeric gameplay catalog")
    args = parser.parse_args()
    game, tools, target = args.game.resolve(), args.tools.resolve(), args.target.resolve()
    sdk = next(tools.glob("open-fastfile-*/scripts")).parent
    sys.path[:0] = [str(sdk / "scripts"), str(sdk)]
    output = target / "assets/multiplayer/arsenal"
    reports = target / "reports/multiplayer"
    reports.mkdir(parents=True, exist_ok=True)
    cache = reports / "arsenal.json"
    unlinker = tools / "oat/Unlinker.exe"
    batches = extraction(game)
    if not (args.force or args.write_catalog) and current(output, cache, fingerprint(game, batches, unlinker)):
        print("Multiplayer arsenal is current")
        return
    cache.unlink(missing_ok=True)
    temporary = target / "extracted"
    temporary.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="mp-arsenal-", dir=temporary) as folder:
        stage = Path(folder)
        sources = unpack(unlinker, game, batches, stage, reports / "arsenal-oat.log")
        export(game, sources, stage / "library", stage, args.write_catalog)
        files = publish(stage / "library", output)
    write(cache, dict(source=fingerprint(game, batches, unlinker), files=files))


if __name__ == "__main__":
    main()
