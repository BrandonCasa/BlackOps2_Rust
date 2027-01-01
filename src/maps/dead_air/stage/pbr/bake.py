"""Bake the Dead Air finish library. Offline only, Python 3 + NumPy.

All fields are periodic. A height gradient, rather than a unit normal, can
be linearly filtered and composited between projections and material layers.
RG is the signed gradient, B the wear mask, A a cavity or colour mask.
The first and last slices instead store weather masks and sky radiance.
"""
from pathlib import Path
import numpy as np


N = 512
TAU = 2 * np.pi
rng = np.random.default_rng(62149)
y, x = (np.indices((N, N)) + 0.5) / N
fx = np.fft.rfftfreq(N) * N
fy = np.fft.fftfreq(N)[:, None] * N


def limit(a):
    return np.clip(a, 0, 1)


def ramp(a, b, t):
    u = limit((t - a) / (b - a))
    return u * u * (3 - 2 * u)


def field(u, v=None, decay=0):
    """Independent tileable fields with optional power-law falloff."""
    r = (fx / u) ** 2 + (fy / (v or u)) ** 2
    spectrum = np.exp(-r * 0.5) if not decay else (1 + r) ** (-0.5 * decay)
    f = np.fft.rfft2(rng.standard_normal((N, N)))
    a = np.fft.irfft2(f * spectrum)
    return (a - a.mean()) / a.std()


def cuts(count, length, width, bias=0):
    """Clusters of shallow, tapering scuffs left by sliding hardware."""
    mask = np.zeros((N, N))
    for _ in range(count):
        angle = rng.uniform(-np.pi / 2, np.pi / 2) * (1 - bias)
        u, v = rng.uniform(0, N, 2)
        for _ in range(rng.integers(1, 5)):
            a = angle + rng.normal(0, 0.05)
            dx, dy = np.cos(a), np.sin(a)
            t = np.arange(0, length * rng.uniform(0.2, 1.2), 0.42)
            bend = rng.normal(0, 0.0003) * t**2 + rng.normal(0, 4)
            strength = np.sin(np.pi * t / t.size / 0.42) ** 0.4 * rng.uniform(0.35, 1)
            for offset in np.arange(-width, width + 0.5, 0.5):
                px = np.rint(u + dx * t - dy * (bend + offset)).astype(int) % N
                py = np.rint(v + dy * t + dx * (bend + offset)).astype(int) % N
                np.maximum.at(mask, (py, px), strength * (1 - (offset / width) ** 2))
    return mask


def relief(h, amplitude, gloss, tint):
    du, dv = [np.roll(h, -1, axis=i) - np.roll(h, 1, axis=i) for i in (1, 0)]
    scale = 0.5 * amplitude / np.sqrt(np.mean(du * du + dv * dv))
    return np.stack((0.5 + du * scale, 0.5 + dv * scale, gloss, tint), axis=2)


def weather():
    # Dry oxide, vertical rain tracks, water film and mineral tide marks.
    dirt = field(4, decay=1.44)
    fringe = field(17, decay=1.21)
    wet = field(3, decay=1.7) + 0.21 * fringe
    tide = np.exp(-((wet + 0.36) / 0.16) ** 2)
    drain = field(51, 3, 1.63) + 0.48 * field(148, 5)
    streak = ramp(0.25, 2.24, drain) * ramp(-1.2, 0.6, field(12, 5, 1.49))
    return np.stack((0.5 + 0.19 * dirt, 0.82 * streak + 0.11 * fringe + 0.16,
                     0.5 + 0.22 * wet, 0.64 * tide + 0.18 * fringe + 0.17), axis=2)


def scuffed():
    gouge = cuts(39, 83, 1.6)
    brush = cuts(102, 42, 1, 0.75)
    fracture = field(10, decay=1.19) + 0.27 * field(165)
    pit = ramp(1.88, 2.6, fracture)
    rim = ramp(1.59, 1.92, fracture) * (1 - pit)
    abrasion = np.maximum(gouge, brush * 0.53)
    h = 0.18 * field(7, decay=1.62) - 0.84 * pit + 0.19 * rim - 0.53 * abrasion
    wear = 0.35 + 0.12 * fracture + 0.26 * pit + 0.68 * abrasion
    return relief(h, 0.092, wear, 1 - 0.46 * pit - 0.15 * rim - 0.53 * abrasion)


def enamel():
    # Shot-blast stipple, sprayed orange peel and small pinholes in the finish.
    sand = field(179)
    peel = field(55, decay=1.78)
    pores = ramp(1.7, 2.85, sand - 0.27 * peel)
    h = 0.18 * sand + 0.53 * peel - 1.6 * pores
    return relief(h, 0.105, 0.51 + 0.15 * peel + 0.28 * pores, 0.92 - 0.48 * pores + 0.04 * sand)


def milled():
    brush = field(5, 193)
    finish = field(8, 56, 1.52)
    rub = field(6, decay=1.2)
    score = cuts(31, 96, 1.25, 0.88) + cuts(13, 67, 1.33)
    h = 0.6 * brush + 0.19 * finish - 2.1 * score + 0.13 * field(142)
    return relief(h, 0.089, 0.5 + 0.1 * brush + 0.14 * rub - 0.32 * score,
                  0.75 + 0.082 * finish + 0.043 * brush - 0.38 * score)


def twill():
    # A two-over-two twill. Yarn ends bow over the neighbouring threads.
    warp = x * 64 + field(12, 3) * 0.07
    weft = y * 64 + field(3, 12) * 0.07
    over = (np.floor(warp) + np.floor(weft)) % 4 < 2
    yarn = np.where(over, warp, weft)
    fuzz = np.where(over, field(147, 16), field(16, 147))
    strand = np.sin(np.pi * (yarn % 1)) ** 0.67
    h = 0.82 * strand + 0.18 * np.sin((warp + weft) * TAU * 0.5) + 0.09 * fuzz
    return relief(h, 0.4, 0.54 + 0.17 * fuzz + 0.14 * over, 0.27 + 0.55 * h)


def timber():
    # Growth rings bending around knots. Offset across the grain is periodic.
    vein = x + 0.006 * field(5, 2, 2.31) + 0.001 * field(43, 9)
    knot = np.zeros_like(x)
    for u, v, r in ((0.14, 0.58, 0.041), (0.64, 0.21, 0.022), (0.8, 0.83, 0.029)):
        dx = (x - u + 0.5) % 1 - 0.5
        dy = (y - v + 0.5) % 1 - 0.5
        ring = np.hypot(dx, 0.61 * dy) / r
        vein -= dx * np.exp(-0.27 * ring**2) * 0.88
        knot += np.exp(-ring**2) * (0.78 + 0.32 * np.cos(ring * 23))
    rings = (0.5 + 0.5 * np.sin(vein * TAU * 42)) ** 4
    pores = ramp(1.22, 2.2, field(141, 9, 1.36))
    h = 0.36 * field(48, 6, 1.23) - rings - 1.4 * pores - knot
    return relief(h, 0.16, 0.55 - 0.21 * rings + 0.13 * field(28, 6, 1.55),
                  0.71 + 0.12 * h - 0.22 * rings - 0.35 * knot + 0.11 * field(19, 4))


def tread():
    # Rolled chequer plate with worn shoulders, flush fasteners and seams.
    u = ((x + y) * 12) % 1 - 0.5
    v = ((x - y) * 12) % 1 - 0.5
    bar = np.minimum(np.hypot(u * 2.6, v * 9), np.hypot((abs(u) - 0.5) * 9, (abs(v) - 0.5) * 2.6))
    edge = np.minimum(np.minimum(x, 1 - x), np.minimum(y, 1 - y))
    bolt = np.hypot(abs(x - 0.5) - 0.466, abs(y - 0.5) - 0.466)
    stud = 1 - ramp(0.006, 0.009, bolt)
    seam = 1 - ramp(0.0015, 0.0065, edge)
    seat = 1 - ramp(0.012, 0.017, bolt)
    crest = (1 - ramp(0.24, 0.93, bar)) * ramp(0.013, 0.02, edge) * (1 - seat)
    h = crest - 1.3 * seam + 1.47 * stud - 0.96 * seat
    return relief(h, 0.138, 0.68 * crest + stud, 1 - 0.68 * seam - 0.59 * seat + 0.52 * stud)


def probe():
    # Long-lat probe. Separate cold louvred skylights, eclipse and warm
    # practicals from the much darker hull below the rail.
    az = (x - 0.5) * TAU
    el = (y - 0.5) * np.pi
    haze = np.exp(-((el - 0.08) * 2.8) ** 2)
    sky = (0.14 + 0.10 * haze + 0.036 * field(7, 6, 1.62)) * ramp(-0.13, 0.14, el)
    sky *= 0.24 + 0.76 * ramp(0.045, 0.082, el - 0.086 * np.sin(7 * az))
    low = 0.021 + 0.013 * np.cos(az * 11) * np.exp(-abs(el) * 3)
    light = (sky + low)[:, :, None] * (0.58, 0.77, 1)

    def panel(a, h, width, height, tint, blades=0):
        da = (az - a + np.pi) % TAU - np.pi
        r = np.maximum(abs(da) / width, abs(el - h) / height)
        body = 1 - ramp(0.92, 1.06, r)
        if blades:
            body *= 0.21 + 0.79 * ramp(-1, -0.78, np.cos(da * blades))
        light[:] += (body + 0.19 * np.exp(-r**2 * 0.41))[:, :, None] * tint

    panel(-1.22, 0.29, 0.62, 0.081, (0.57, 1.05, 1.52), 43)
    panel(0.33, 0.54, 0.65, 0.044, (0.91, 1.17, 1.39))
    panel(1.37, 0.32, 0.073, 0.39, (2.3, 1.26, 0.56))
    panel(-2.49, 0.45, 0.083, 0.42, (0.69, 1.26, 1.67))
    panel(-2.69, 0.45, 0.039, 0.42, (0.83, 1.31, 1.69))
    panel(2.74, 0.23, 0.2, 0.165, (1.87, 0.73, 0.29))
    panel(0.32, -0.23, 0.41, 0.028, (0.31, 0.109, 0.049))
    return light


def bake():
    layers = (weather, scuffed, enamel, milled, twill, timber, tread, probe)
    with Path(__file__).with_name("surfaces.rgba").open("wb") as output:
        for layer in layers:
            data = layer()
            while True:
                # Average radiance before square-root encoding for the GPU.
                if layer is probe:
                    rgb = np.sqrt(data * 0.25)
                    packed = np.dstack((rgb, np.ones(rgb.shape[:2])))
                else:
                    packed = limit(data)
                output.write(np.rint(limit(packed) * 255).astype(np.uint8).tobytes())
                n = len(data) // 2
                if n == 0:
                    break
                data = data.reshape(n, 2, n, 2, -1).mean(axis=(1, 3))


if __name__ == "__main__":
    bake()
