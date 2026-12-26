"""Zone load order for the supported solo Zombies worlds."""
from pathlib import Path

MAPS = {
    "origins": ("zm_tomb", 4),
    "dierise": ("zm_highrise", 1),
    "tranzit": ("zm_transit", None),
    "buried": ("zm_buried", 3),
}


def zones_for(zone, *, images=False):
    zone = Path(zone)
    name = zone.stem
    dlc = dict(MAPS.values())[name]
    yield "code_post_gfx_zm"
    if images and dlc:
        yield f"dlc{dlc}_load_zm"
    yield "common_zm"
    yield "patch_zm"
    yield name
    if name == "zm_transit":
        # The preallocation zones contain no scenery. Each district supplies
        # its own higher-detail materials, props and image references.
        for part in sorted(zone.parent.glob("zm_transit_gump_*.ff")):
            if "_prealloc_" not in part.stem:
                yield part.stem
    if name in ("zm_transit", "zm_buried"):
        yield "so_zclassic_" + name
    yield name + "_patch"
