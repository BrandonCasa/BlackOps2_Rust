"""Track the translated WESL, sharing identical programs across maps."""

import argparse
import collections
import hashlib
import json
import re
from pathlib import Path

from map_shaders import RENDERING, common_source, materials, validate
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


def check(level, assets, report):
    directory = catalog(level)
    modules = json.loads(text(directory / "shader_modules.json"))
    coverage = json.loads(text(report / "map-shaders.json"))
    if modules.keys() != coverage.keys():
        raise ValueError(f"{level} material families differ from the tracked shader catalog")
    if not level.startswith("mp_"):
        if json.loads(text(assets / "fx_shaders.json")) != json.loads(text(directory / "fx_shaders.json")):
            raise ValueError(f"{level} effect bindings differ from the tracked contracts")
        if text(assets / "native_fx_source.wesl") != text(SOURCES / f"{level}_fx.wesl"):
            raise ValueError(f"{level} effects differ from the tracked WESL")
    header = common_source()
    for family, source in modules.items():
        records = coverage[family]["materials"]
        if not records:
            raise ValueError(f"No material references {family}")
        program = None
        for record in records:
            material = json.loads(text(assets / record))
            if material["techniqueSet"] != family or not material.get("sourceProgram"):
                raise ValueError(f"Missing {family} shader binding in {record}")
            if program is not None and program != material["sourceProgram"]:
                raise ValueError(f"Inconsistent {family} shader layout in {record}")
            program = material["sourceProgram"]
            validate(material, program)
        translated = assets / "shaders" / (family + ".wesl")
        body = text(SOURCES / source)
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
        if text(translated) != header + body:
            raise ValueError(f"{translated} differs from the checked-in program {source}")
    return len(modules)


def refresh_multiplayer(library, reports, levels):
    _track_multiplayer((level, library / level, reports / level) for level in levels)


def verify_multiplayer(level, assets, report):
    """Bootstrap a newly imported map once, then enforce its checked-in catalog."""
    if not level.startswith("mp_"):
        raise ValueError(f"Expected a multiplayer zone, got {level}")
    if not (catalog(level) / "shader_modules.json").exists():
        coverage = json.loads(text(report / "map-shaders.json"))
        expected = collections.defaultdict(list)
        for family, name, _, material in materials(assets):
            if not material.get("sourceProgram"):
                raise ValueError(f"Missing {family} shader binding in {name}")
            validate(material, material["sourceProgram"])
            expected[family].append(name)
        if not expected or dict(expected) != {f: row["materials"] for f, row in coverage.items()}:
            raise ValueError(f"{level} shader coverage does not match visible material references")
        print(f"Tracking {len(expected)} material families for first import of {level}")
        _track_multiplayer([(level, assets, report)])
    return check(level, assets, report)


def _track_multiplayer(staged):
    """Reuse existing Zombie programs without moving them or changing their catalogs."""
    header = common_source()
    programs = {}
    for path in sorted(SOURCES.glob("*/*.wesl")):
        programs.setdefault(text(path), path.relative_to(SOURCES).as_posix())
    for level, assets, report in staged:
        modules = {}
        for family in sorted(json.loads(text(report / "map-shaders.json"))):
            path = assets / "shaders" / (family + ".wesl")
            module = text(path)
            if not module.startswith(header):
                raise ValueError(f"Re-export {path} after changing the renderer declarations")
            body = module[len(header):]
            if body not in programs:
                relative = f"multiplayer/{family}.wesl"
                if (SOURCES / relative).exists():
                    suffix = hashlib.sha256(body.encode()).hexdigest()[:12]
                    relative = f"multiplayer/{family}_{suffix}.wesl"
                write(SOURCES / relative, body)
                programs[body] = relative
            modules[family] = programs[body]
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
    parser.add_argument("--write", action="store_true", help="Refresh the tracked ports from complete exports")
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
        print(f"Verified {key}", check(key, args.library / key, args.reports / key))
