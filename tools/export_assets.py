"""Schedule the local client export after export_assets.ps1 has checked the installation."""
import argparse
import asyncio
from concurrent.futures import ProcessPoolExecutor
from contextlib import redirect_stderr, redirect_stdout
import gc
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import perf_counter

import mp_maps
import zombie_maps

SCRIPTS = Path(__file__).resolve().parent
TARGET = SCRIPTS.parent / "target"
TOOLS = TARGET / "tools"
OAT = TARGET / "extracted/oat"
LIBRARY = TARGET / "assets"
REPORTS = TARGET / "reports"


def command(log, *args):
    with log.open("wb") as output:
        result = subprocess.run(args, stdout=output, stderr=subprocess.STDOUT)
    if result.returncode:
        tail = log.read_text(encoding="utf-8", errors="replace").splitlines()[-12:]
        raise RuntimeError(f"{log.stem} failed. See {log}\n" + "\n".join(tail))


def mp_world(log, assets, sdk, zone, report):
    path = SCRIPTS / "export_world_inputs.py"
    # Each worker can retain its four read-only MP layers across maps. The script
    # globals (including the much larger map-specific walk) live for one job.
    argv, search = sys.argv, sys.path[:]
    try:
        sys.argv = list(map(str, (path, assets, sdk, zone, report)))
        with log.open("w", encoding="utf-8") as output, redirect_stdout(output), redirect_stderr(output):
            runpy.run_path(str(path), run_name="__main__")
    except (Exception, SystemExit) as error:
        raise RuntimeError(f"World export failed for {zone}. See {log}: {error}") from error
    finally:
        sys.argv, sys.path = argv, search
        gc.collect()


def unlink(log, zone, names, multiplayer):
    options = (["--include-assets", "techset"] if multiplayer else
               ["--exclude-assets", "image,soundbank", "--model-format", "GLB", "--image-format", "DDS"])
    preload = "code_post_gfx_mp.ff" if multiplayer else "code_post_gfx_zm.ff"
    command(log, TOOLS / "oat/Unlinker.exe", "--no-color", "--load", zone / preload, *options,
            "--output-folder", OAT / "?zone?", "--search-path", zone, *(zone / (n + ".ff") for n in names))
    text = log.read_text(encoding="utf-8", errors="replace")
    if not re.search(r"Finished with .* 0 errors", text, re.I) or re.search("^ERROR:", text, re.I | re.M):
        raise RuntimeError(f"OAT extraction failed. See {log}")


def holster(log, source):
    command(log, TOOLS / "oat/Unlinker.exe", "--no-color", "--include-assets", "xanim",
            "--output-folder", OAT / "?zone?", "--search-path", source.parent, source)
    if not (OAT / source.stem / "xanim/viewmodel_m1911_dw_putaway_empty").is_file():
        raise RuntimeError(f"Could not resolve the patched M1911 animation. See {log}")


def origins_files(assets, game):
    root = SCRIPTS.parent / "gameplay/origins"
    for name in ("game", "cinematics", "enemies", "weapons", "audio", "fx_catalog"):
        shutil.copyfile(root / (name + ".json"), assets / (name + ".json"))
    shutil.copytree(root / "ui", assets / "ui")
    (assets / "cinematics").mkdir()
    for name in ("zm_tomb_load.webm", "zm_tomb_ee.webm"):
        shutil.copyfile(game / "video" / name, assets / "cinematics" / name)


def models(assets, names):
    # Copy each file once, with later zones overriding earlier ones.
    files = {}
    for name in names:
        folder = OAT / name / "model_export"
        for path in folder.rglob("*"):
            if path.is_file():
                files[path.relative_to(folder)] = path
    output = assets / "model_export"
    for parent in {path.parent for path in files}:
        (output / parent).mkdir(parents=True, exist_ok=True)
    for relative, source in files.items():
        shutil.copyfile(source, output / relative)


def publish(assets, destination):
    # Same volume. Move whole new trees, replacing only staged entries on a refresh.
    if not destination.exists():
        assets.rename(destination)
        return
    for source in assets.iterdir():
        target = destination / source.name
        if source.is_dir():
            publish(source, target)
        else:
            source.replace(target)


def timed(function, *args):
    start = perf_counter()
    function(*args)
    return round(perf_counter() - start, 3)


async def export(args, root, pool):
    game, sdk = args.game, args.tool
    zone = game / "zone/all"
    zombies = {key: zone / (zombie_maps.MAPS[key][0] + ".ff") for key in args.maps if key in zombie_maps.MAPS}
    layers = {key: list(zombie_maps.zones_for(file)) for key, file in zombies.items()}
    mp = [key for key in args.maps if key in mp_maps.MAPS]
    reports = {key: REPORTS if key == "origins" else REPORTS / key for key in [*args.maps, "multiplayer"]}
    timings = {}
    # Bound both running stages and the number of partially built maps on disk.
    slots = asyncio.Semaphore(args.jobs)
    loop = asyncio.get_running_loop()

    async def stage(key, name, function, *params):
        print(f"[{key}] {name}", flush=True)
        seconds = await loop.run_in_executor(pool, timed, function, *params)
        timings.setdefault(key, {})[name] = seconds

    async def run(key, name, *params):
        await stage(key, name, command, reports[key] / (name + ".log"),
                    sys.executable, "-E", "-s", "-u", SCRIPTS / (name + ".py"), *params)

    async def oat(key, names, multiplayer=False):
        if not args.skip_oat:
            name = "oat-techsets" if multiplayer else "oat-assets"
            await stage(key, name, unlink, reports[key] / (name + ".log"), zone, names, multiplayer)

    async def zombie(key, assets):
        report = reports[key]
        file, names = zombies[key], layers[key]
        options = ("--assets", assets, "--oat", OAT, "--reports", report)

        async def inputs():
            await asyncio.gather(oat_jobs[key], oat_jobs[first_zombie])
            prepare = [stage(key, "models", models, assets, names)]
            if key != "origins":
                prepare.append(run(key, "map_fx", "--zone", file, "--tool", sdk, *options))
            await asyncio.gather(*prepare)
            await run(key, "export_world_inputs", assets, sdk, file, report)

        if key == "origins":
            await stage(key, "authored", origins_files, assets, game)
            await asyncio.gather(inputs(), run(key, "export_audio", "--tool", sdk, "--game", game, "--out", assets))
        else:
            await inputs()

        async def world():
            # Spare CPU slots can encode world PNGs alongside the animation job.
            threads = max(1, args.jobs // len(args.maps) - 1) if not mp else 1
            await run(key, "export_world", assets, sdk, file, str(threads))
            await stage(key, "collision-bevy", command, report / "collision-bevy.log",
                        args.node / "node.exe", TOOLS / "gltf-transform/node_modules/@gltf-transform/cli/bin/cli.js",
                        "dequantize", assets / "collision.glb", assets / "collision-bevy.glb", "--pattern", "_SURFACE")

        async def animations():
            if key == "tranzit" and not args.skip_oat:
                siblings = [oat_jobs[k] for k in ("dierise", "buried") if k in oat_jobs]
                if siblings:
                    await asyncio.gather(*siblings)
                else:
                    for name in ("zm_highrise", "zm_buried"):
                        source = zone / (name + ".ff")
                        if source.is_file():
                            await stage(key, "oat-holster", holster, report / "oat-holster.log", source)
                            break
            params = ["--zone", file, "--base", OAT / "common_zm", "--oat", OAT / file.stem,
                      "--tool", sdk, "--out", assets, "--report", report / "full-animation-coverage.json"]
            for name in names:
                if name == "patch_zm" or name.startswith("so_zclassic_") or name.endswith("_patch"):
                    params.extend(("--overlay", OAT / name))
            if key == "origins":
                params.extend(("--game-definition", assets / "game.json"))
            await run(key, "export_animations", *params)

        async def textures():
            await run(key, "repack_ktx2", "--assets", assets, "--library", TOOLS / "ktx/sdk/bin/ktx.dll",
                      "--report", report / "ktx2-repack.json")
            await run(key, "export_fx", *options)

        await asyncio.gather(world(), animations())
        if key != "origins":
            await run(key, "map_gameplay", "--map", key, "--assets", assets)
        pending = [textures(), run(key, "strip_native_rig_materials", "--assets", assets,
                                   "--report", report / "native-rig-material-removal.json")]
        if key != "origins":
            pending.append(run(key, "map_audio", "--zone", file, "--tool", sdk, "--game", game, *options))
        await asyncio.gather(*pending)
        await run(key, "verify_assets", "--assets", assets, "--reports", report, "--mpv", TOOLS / "mpv/mpv.exe")

    async def multiplayer(key, assets, previous_import):
        report = reports[key]
        prepare = [shared_oat, stage(key, "export_world_inputs", mp_world, report / "export_world_inputs.log",
                                     assets, sdk, zone / (key + ".ff"), report)]
        if key != mp[0]:
            prepare.append(oat(key, [key], True))
        await asyncio.gather(*prepare)
        cache = ["--cache-dir", root / "shaders"] if len(mp) > 1 else []
        await run(key, "map_shaders", "--assets", assets, "--oat", OAT, "--reports", report,
                  "--multiplayer", key, *cache)
        await shared_mp
        # Verification of a new map can add programs to the shared tracked library.
        if previous_import:
            await previous_import
        await run(key, "verify_mp_map", "--assets", assets, "--reports", report, "--map", key)

    async def level(key, previous_import):
        async with slots:
            assets = root / key / "assets"
            assets.mkdir(parents=True)
            if key in zombies:
                await zombie(key, assets)
            else:
                await multiplayer(key, assets, previous_import)
            destination = LIBRARY if key == "origins" else LIBRARY / "levels" / key
            await stage(key, "publish", publish, assets, destination)
            await loop.run_in_executor(pool, shutil.rmtree, assets.parent)
            print(f"Verified {key} in {destination}. See {reports[key] / 'asset-coverage.json'}", flush=True)

    for key in args.maps:
        reports[key].mkdir(parents=True, exist_ok=True)
    first_zombie = next(iter(zombies), None)
    oat_jobs = {}
    for key, names in layers.items():
        # The first invocation of each mode owns all of its shared files.
        files = names if key == first_zombie else [n for n in names if n not in zombie_maps.SHARED]
        oat_jobs[key] = asyncio.create_task(oat(key, files))
    tasks = list(oat_jobs.values())
    if mp:
        reports["multiplayer"].mkdir(parents=True, exist_ok=True)
        shared_oat = asyncio.create_task(oat(mp[0], [*mp_maps.SHARED, mp[0]], True))
        shared_mp = asyncio.gather(
            run("multiplayer", "mp_ui", "--tool", sdk, "--game-dir", game, "--output", LIBRARY / "multiplayer/ui"),
            run("multiplayer", "mp_arsenal", "--game", game, "--tools", TOOLS, "--target", TARGET))
        tasks.extend((shared_oat, shared_mp))
    if args.maps != ["origins"]:
        (LIBRARY / "levels").mkdir(parents=True, exist_ok=True)
    previous = None
    for key in args.maps:
        bootstrap = key in mp and not (mp_maps.CATALOG.parent / key / "shader_modules.json").exists()
        task = asyncio.create_task(level(key, previous if bootstrap else None))
        tasks.append(task)
        if bootstrap:
            previous = task
    await asyncio.gather(*tasks)
    return timings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("game", "tool", "node"):
        parser.add_argument("--" + option, required=True, type=Path)
    parser.add_argument("--jobs", type=int, required=True)
    parser.add_argument("--maps", nargs="+", choices=[*zombie_maps.MAPS, *mp_maps.MAPS], required=True)
    parser.add_argument("--skip-oat", action="store_true")
    args = parser.parse_args()
    args.maps = list(dict.fromkeys(args.maps))
    os.environ["PATH"] = str(args.node) + os.pathsep + os.environ["PATH"]
    OAT.parent.mkdir(parents=True, exist_ok=True)
    start = perf_counter()
    with TemporaryDirectory(dir=OAT.parent) as tmp, ProcessPoolExecutor(args.jobs) as pool:
        timings = asyncio.run(export(args, Path(tmp), pool))
    elapsed = round(perf_counter() - start, 3)
    report = dict(maps=args.maps, jobs=args.jobs, skip_oat=args.skip_oat, elapsed_seconds=elapsed, stage_seconds=timings)
    (REPORTS / "export-timing.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Verified {', '.join(args.maps)} in {elapsed:.1f}s (worker limit {args.jobs}).")


if __name__ == "__main__":
    main()
