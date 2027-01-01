"""Track the translated WESL, sharing identical programs across maps."""

import argparse
import collections
import hashlib
import json
import re
from pathlib import Path

from map_shaders import RENDERING, common_source, materials, validate, write_module
from zombie_maps import MAPS

SOURCES = RENDERING / "maps"
CATALOGS = RENDERING.parents[1] / "gameplay"
LEVELS = sorted(set(MAPS) - {"origins"})


def text(path):
    return path.read_text(encoding="utf-8")


def write(path, content):
    path.parent.mkdir(exist_ok=True, parents=True)
    path.write_text(content, encoding="utf-8", newline="\n")


def catalog(level):
    return CATALOGS / "multiplayer" / level if level.startswith("mp_") else CATALOGS / level


def fingerprint(body):
    return "sha256:" + hashlib.sha256(body.encode()).hexdigest()


def check(level, assets, report, *, world=None, refresh_header=False):
    directory = catalog(level)
    path = directory / "shader_modules.json"
    if not path.is_file():
        raise ValueError(f"{level} has no tracked shader catalog at {path}")
    modules = json.loads(text(path))
    coverage = json.loads(text(report / "map-shaders.json"))
    if modules.keys() != coverage.keys():
        raise ValueError(f"{level} material families differ from the tracked shader catalog")
    visible = {}
    if level.startswith("mp_"):
        # Use the world as the authority. The report could omit a material
        # without changing its set of families.
        expected = collections.defaultdict(list)
        for family, name, _, material in materials(assets, world):
            expected[family].append(name)
            visible[name] = material
        if not expected or expected != {f: row["materials"] for f, row in coverage.items()}:
            raise ValueError(f"{level} shader coverage does not match visible material references")
    else:
        if json.loads(text(assets / "fx_shaders.json")) != json.loads(text(directory / "fx_shaders.json")):
            raise ValueError(f"{level} effect bindings differ from the tracked contracts")
        if text(assets / "native_fx_source.wesl") != text(SOURCES / f"{level}_fx.wesl"):
            raise ValueError(f"{level} effects differ from the tracked WESL")
    header = common_source()
    updates = {}
    for family, source in modules.items():
        records = coverage[family]["materials"]
        if not records:
            raise ValueError(f"No material references {family}")
        program = None
        for record in records:
            material = visible[record] if visible else json.loads(text(assets / record))
            if material["techniqueSet"] != family or not material.get("sourceProgram"):
                raise ValueError(f"Missing {family} shader binding in {record}")
            if program is not None and program != material["sourceProgram"]:
                raise ValueError(f"Inconsistent {family} shader layout in {record}")
            program = material["sourceProgram"]
            validate(material, program)
        translated = assets / "shaders" / (family + ".wesl")
        module = text(translated)
        if module.startswith(header):
            body = module[len(header):]
        elif refresh_header and (start := module.find("\nstruct SourceVertex {")) >= 0:
            # Preserve the exported program, including fingerprint-only ports.
            # Validate every body and binding before touching any file on this map.
            body = module[start + 1:]
            updates[translated] = header + body
        else:
            raise ValueError(f"{translated} differs from the checked-in program header. Re-export {level}.")
        if source.startswith("sha256:"):
            if fingerprint(body) != source:
                raise ValueError(f"{translated} differs from the checked-in program fingerprint")
        elif body != text(SOURCES / source):
            raise ValueError(f"{translated} differs from the checked-in program {source}")
        layout = program["layout"]
        count = len(program["textures"])
        material_cube = layout.get("material_cube", False)
        if material_cube and (not count or layout["probe"]):
            raise ValueError(f"{family} requires exactly one final material cube and no probe")
        bindings = [(str(i * 2), f"image_{i}", "cube" if material_cube and i == count - 1 else "2d")
                    for i in range(count)]
        if layout["probe"]:
            bindings.append((str(count * 2), "reflection_probe", "cube"))
        declared = re.findall(r"@group\(2\) @binding\((\d+)\) var (\w+): texture_(\w+)<", body)
        if declared != bindings:
            raise ValueError(f"{family} texture bindings differ from {source}. Re-export {level}.")
    for path, module in updates.items():
        write_module(path, module)
    return len(modules)


def refresh_multiplayer(library, reports, levels):
    """Reference shared programs and pin local-only translations without publishing their source."""
    header = common_source()
    programs = {}
    for path in sorted(SOURCES.glob("*/*.wesl")):
        programs.setdefault(fingerprint(text(path)), path.relative_to(SOURCES).as_posix())
    for level in levels:
        modules = {}
        for family in sorted(json.loads(text(reports / level / "map-shaders.json"))):
            path = library / level / "shaders" / (family + ".wesl")
            module = text(path)
            if not module.startswith(header):
                raise ValueError(f"Re-export {path} after changing the renderer declarations")
            key = fingerprint(module[len(header):])
            modules[family] = programs.get(key, key)
        write(catalog(level) / "shader_modules.json", json.dumps(modules, indent=2) + "\n")


def refresh(library, reports):
    # Every staged module has the same prefix assembled from the renderer's WESL
    # declarations. Keep those definitions in one place in the repository.
    header = common_source()
    programs = collections.defaultdict(list)
    for level in LEVELS:
        assets = library / level
        for family in json.loads(text(reports / level / "map-shaders.json")):
            path = assets / "shaders" / f"{family}.wesl"
            module = text(path)
            if not module.startswith(header):
                raise ValueError(f"Re-export {path} after changing the renderer declarations")
            programs[module[len(header):]].append((level, family))

    catalogs = {level: {} for level in LEVELS}
    paths = set()
    for source, uses in programs.items():
        levels = {level for level, _ in uses}
        folder = "shared" if len(levels) > 1 else min(levels)
        family = min(name for _, name in uses)
        relative = f"{folder}/{family}.wesl"
        if relative in paths:
            raise ValueError(f"Distinct material programs share the path {relative}")
        paths.add(relative)
        write(SOURCES / relative, source)
        for level, name in uses:
            catalogs[level][name] = relative
    for level, modules in catalogs.items():
        write(CATALOGS / level / "shader_modules.json", json.dumps(modules, indent=2, sort_keys=True) + "\n")
        write(CATALOGS / level / "fx_shaders.json", text(library / level / "fx_shaders.json"))
        write(SOURCES / f"{level}_fx.wesl", text(library / level / "native_fx_source.wesl"))
    for folder in [*LEVELS, "shared"]:
        for path in (SOURCES / folder).glob("*.wesl"):
            if path.relative_to(SOURCES).as_posix() not in paths:
                print(f"Obsolete material program, check before removing: {path}")
    print(f"Tracked {len(programs)} unique material shaders and {len(catalogs)} effect modules")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", type=Path, default=Path("target/assets/levels"))
    parser.add_argument("--reports", type=Path, default=Path("target/reports"))
    parser.add_argument("--multiplayer", nargs="*", metavar="ZONE", help="Select MP zones, defaulting to all 31")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--write", action="store_true", help="Refresh the tracked ports from complete exports")
    mode.add_argument("--refresh-header", action="store_true",
                      help="Update shared renderer code in exported shaders with verified program bodies")
    args = parser.parse_args()
    levels = LEVELS
    if args.multiplayer is not None:
        from mp_maps import MAPS
        levels = args.multiplayer or list(MAPS)
        if unknown := set(levels) - MAPS.keys():
            parser.error(f"Unknown multiplayer zones {sorted(unknown)}")
        if args.write:
            refresh_multiplayer(args.library, args.reports, levels)
    elif args.write:
        refresh(args.library, args.reports)
    for key in levels:
        print(f"Verified {key}", check(key, args.library / key, args.reports / key,
                                      refresh_header=args.refresh_header))
