"""Compare the native image stage against another checkout on generated iPak data.

Run with the exporter's Python after staging its SDK. Point --baseline at the
old checkout's tools directory. No installed game data is read.
"""
import argparse
import multiprocessing
import random
import struct
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
from types import SimpleNamespace

TOOLS = Path(__file__).resolve().parent
# IWI format, edge, faces. Full BC1, BC3, BC5 mip chains and a cubemap.
TEXTURES = [(11, 1024, 1), (13, 1024, 1), (14, 1024, 1), (11, 256, 6)]


def make_pack(folder):
    import lzo
    from scripts.cod.t6 import ipak

    rng = random.Random(42)
    index, data = bytearray(), bytearray()
    for i, (fmt, edge, faces) in enumerate(TEXTURES, 1):
        start = len(data)
        size = ipak.IWI27.size
        sizes = [0] * 8
        for k in reversed(range(edge.bit_length())):
            size += ipak.level_size(fmt, edge, edge, k) * faces
            if k < 8:
                sizes[k] = size
        header = ipak.IWI27.pack(b"IWi", 27, fmt, ipak.CUBEMAP if faces == 6 else 0,
                                 edge, edge, 1, 1.0, *([0] * 16), *sizes)
        # Alternate stored and compressed commands. Repeated 8-byte blocks
        # give the latter many short matches, like a tiled surface.
        palette = [rng.randbytes(8) for _ in range(256)]
        payload = header + b"".join(rng.choices(palette, k=(size - len(header)) // 8))
        for offset in range(0, size, 32768):
            piece = payload[offset:offset + 32768]
            kind = ipak.LZO if (offset // 32768) % 2 else ipak.STORED
            if kind == ipak.LZO:
                piece = lzo.compress(piece, 1, False)
            data.extend(struct.pack("<2I120x", 1 << 24 | offset, kind << 24 | len(piece)))
            data.extend(piece)
            data.extend(bytes(-len(data) % ipak.BLOCK))
        index.extend(ipak.ENTRY.pack(i, i, start, len(data) - start))

    base = (48 + len(index) + 127) // 128 * 128
    header = struct.pack("<4s11I", ipak.MAGIC, ipak.VERSION, base + len(data), 2,
                         ipak.INDEX, 48, len(index), len(TEXTURES), ipak.DATA, base, len(data), 0)
    (folder / "sample.ipak").write_bytes((header + index).ljust(base, b"\0") + data)


def zone(folder, name):
    class Record(dict):
        def captured(self, key):
            return None

    assets = []
    for i, (_, edge, _) in enumerate(TEXTURES, 1):
        record = Record(width=edge, height=edge, streamedPartCount=1, hash=i)
        record["streamedParts[0].hash"] = i
        assets.append(SimpleNamespace(name=f"{name}_{i}", record=record))
    return SimpleNamespace(path=folder / (name + ".ff"), by_type=lambda kind: assets)


def stage(path):
    from native_images import stage_source_images

    return stage_source_images([zone(path.parent.parent, path.name)], path)


def setup_worker(tools, sdk):
    sys.path[:0] = [str(tools), str(sdk)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--sdk", type=Path)
    parser.add_argument("--maps", type=int, default=31)
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    if not (args.baseline / "native_images.py").is_file() or min(args.jobs, args.maps) < 1:
        parser.error("Supply the baseline tools directory and positive job and map counts")
    if not args.sdk:
        args.sdk, = [p for p in (TOOLS.parent / "target/tools").glob("open-fastfile-*") if p.is_dir()]
    sys.path.insert(0, str(args.sdk))

    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        make_pack(root)

        def run(label, tools, jobs):
            start = perf_counter()
            with ProcessPoolExecutor(jobs, mp_context=multiprocessing.get_context("spawn"),
                                     initializer=setup_worker, initargs=(tools, args.sdk)) as pool:
                reports = list(pool.map(stage, [root / label / f"map{i}" for i in range(args.maps)]))
            seconds = perf_counter() - start
            print(f"{label} with {jobs} worker(s) on {args.maps} synthetic maps took {seconds:.3f} s", flush=True)
            return reports, seconds

        before, old = run("before", args.baseline.resolve(), 1)
        after, new = run("after", TOOLS, args.jobs)
        if before != after or any(r["counts"]["images"] != len(TEXTURES) for r in after):
            raise ValueError("Coverage, payload or DDS checksum mismatch")
        count = sum(r["counts"]["images"] for r in after)
        print(f"Identical reports and DDS checksums for {count} images. Time reduction of {1 - new / old:.1%}.")


if __name__ == "__main__":
    main()
