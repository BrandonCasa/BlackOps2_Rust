"""Register two measured landmarks in concept art and renders.

Each input JSON is an array of {name, reference, render, referenceLine,
renderLine, notes}. Image paths are relative to the JSON. Lines are matched
[x0,y0,x1,y1] landmarks in original pixels, in the same order. Only similarity
transforms are allowed so changes in width or proportion remain apparent.
"""
import argparse
import base64
import json
import math
from pathlib import Path
import struct


def transform(reference, render):
    def line(coords):
        x0, y0, x1, y1 = coords
        a, b = complex(x0, y0), complex(x1, y1)
        if abs(b-a) < 1 or not all(math.isfinite(n) for n in coords):
            raise ValueError(f"Two distinct pixel positions required, got {coords}")
        return a, b-a

    origin, target = line(reference)
    start, source = line(render)
    factor = target / source
    shift = origin - factor * start
    return [factor.real, factor.imag, -factor.imag, factor.real, shift.real, shift.imag]


def read_png(path):
    raw = path.read_bytes()
    if not raw.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError(f"Expected a PNG capture at {path}")
    w, h = struct.unpack(">II", raw[16:24])
    return {"w": w, "h": h, "src": "data:image/png;base64," + base64.b64encode(raw).decode()}


def generate(paths, destination, proofs):
    rows = []
    pictures = {}
    for path in paths:
        for row in json.loads(path.read_text(encoding="utf-8-sig")):
            row["matrix"] = transform(row["referenceLine"], row["renderLine"])
            for field in ("reference", "render"):
                key = (path.parent / row[field]).resolve()
                if key not in pictures:
                    pictures[key] = read_png(key)
                row[field] = list(pictures).index(key)
                row[field+"File"] = key.name
            rows.append(row)
            if proofs:
                a, b = (list(pictures.values())[row[k]] for k in ("reference", "render"))
                proof = path.with_name(f"{path.stem}-overlay-{len(rows):02d}.svg")
                matrix = " ".join(str(n) for n in row["matrix"])
                proof.write_text(
                    f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" '
                    f'width="{a["w"]}" height="{a["h"]}" viewBox="0 0 {a["w"]} {a["h"]}">'
                    f'<image width="{a["w"]}" height="{a["h"]}" xlink:href="{a["src"]}"/>'
                    f'<image width="{b["w"]}" height="{b["h"]}" transform="matrix({matrix})" '
                    f'opacity="0.5" xlink:href="{b["src"]}"/></svg>', encoding="utf8")
    if not rows:
        raise ValueError("No comparison frames supplied")
    data = json.dumps([rows, list(pictures.values())]).replace("<", r"\u003c")
    template = Path(__file__).with_suffix(".html").read_text(encoding="utf8")
    destination.write_text(template.replace("/*DATA*/null", data), encoding="utf8")
    print(f"{len(rows)} views, {len(pictures)} distinct images, {destination}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path, nargs="+")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--proofs", action="store_true", help="Also emit registered SVG sheets")
    args = parser.parse_args()
    generate(args.manifest, args.output or args.manifest[0].with_suffix(".html"), args.proofs)
