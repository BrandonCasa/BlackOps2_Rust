//! The Orpheum. A red carpet runs right through the abandoned broadcast hall.
//! The rooftop microphone doubles as a landmark from the other end of the rig.
use super::{stage::rig::Model, wings};
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

const INK: u32 = 0x140f1d;
const WALNUT: u32 = 0x472123 | Model::TIMBER;
const BRASS: u32 = 0xbe7739 | Model::METAL;
const GOLD: u32 = 0xffce74 | Model::METAL;
const PEARL: u32 = 0xf8e5ba;
const VELVET: u32 = 0x83112b | Model::CLOTH;
const GARNET: u32 = 0x460d1a | Model::CLOTH;
const GLOW: u32 = 0x1000000;
const BULB: u32 = 0xffc460 | GLOW;
const NEON: u32 = 0xff2349 | GLOW;
const WINGS: [f32; 2] = [-1., 1.];

// Two banks of seats, piano and sound desk, ticket booths, projectors.
pub(super) const HEIGHTS: [f32; 8] = [1.12, 1.12, 1.65, 2., 3.1, 3.1, 2.3, 2.3];

fn p(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(-x, y + wings::RISE, z)
}

pub(super) fn dress(m: &mut Model) {
    marquee(m);
    auditorium(m);
    debris(m);
    for (i, (base, size)) in wings::props(-1.).enumerate() {
        let (top, paint) = match i {
            0 | 1 => (0.16, GARNET),
            2 | 3 => (0.38, WALNUT),
            4 | 5 => (0.23, BRASS),
            _ => (0.62, INK),
        };
        m.panel(base + Vec3::Y * top * 0.5, size.with_y(top), paint);
        m.panel(base + Vec3::Y * top, size.with_y(0.033), BRASS);
        let stage = base + Vec3::Y * top;
        match i {
            0 | 1 => seats(m, stage),
            2 => piano(m, stage),
            3 => studio(m, stage),
            4 | 5 => tickets(m, stage),
            _ => projector(m, stage),
        }
    }
}

// The façade is legible even in silhouette. A stepped skyline, a ring of
// broken radio waves and a giant ribbed ribbon mic stand above a bulb canopy.
fn marquee(m: &mut Model) {
    for i in -6i32..=6 {
        let h = 6.7 - i.abs() as f32 * 0.82;
        let foot = p(34.8, 6.3, i as f32 * 1.38);
        m.panel(foot + Vec3::Y * (h / 2.), Vec3::new(2., h, 1.36), INK);
        for side in WINGS {
            let base = foot + Vec3::X * side * 1.04;
            m.beam(base, base + Vec3::Y * h, 0.11, BRASS);
            m.panel(base + Vec3::Y * h, Vec3::new(0.21, 0.14, 1.38), BULB);
        }
    }
    let center = p(32.75, 10., 0.);
    for i in 0..32 {
        let radial = Quat::from_rotation_x(PI * i as f32 / 16.) * Vec3::Y;
        let length = if i % 2 == 0 { 3.65 } else { 3. };
        m.beam(center + radial * 1.8, center + radial * length, 0.12, GOLD);
    }
    m.hoop(center, Vec3::X, 2.58, 0.095, NEON);
    m.hoop(center, Vec3::X, 2.35, 0.055, BULB);
    let mic = center + Vec3::X * 0.24;
    m.tube(mic - Vec3::Y * 1.1, mic + Vec3::Y * 1.27, 0.68, GOLD);
    m.beam(mic - Vec3::Y * 2.64, mic - Vec3::Y * 1.1, 0.32, GOLD);
    for i in -4..=4 {
        let a = mic + Vec3::Y * (0.12 + i as f32 * 0.227);
        m.tube(a, a + Vec3::Y * 0.12, 0.695, INK);
    }
    for side in WINGS {
        let a = mic + Vec3::Z * side;
        m.beam(a + Vec3::Y * 0.37, a - Vec3::Y * 1.35, 0.19, PEARL);
        m.beam(a - Vec3::Y * 1.35, mic - Vec3::Y * 1.69, 0.19, PEARL);
        m.beam(mic, a, 0.22, BRASS);
    }
    m.beam(
        mic + Vec3::X * 0.69 - Vec3::Y,
        mic + Vec3::X * 0.69 + Vec3::Y * 1.25,
        0.11,
        BULB,
    );

    for side in WINGS {
        for z in [3.3, 8.9, 10.] {
            let h = if z > 8. { 8. } else { 5.8 };
            let shaft = p(32.72, h * 0.5, z * side);
            m.panel(shaft, Vec3::new(0.14, h, 0.43), BRASS);
            m.panel(shaft + Vec3::X * 0.08, Vec3::new(0.06, h - 0.6, 0.12), NEON);
            m.panel(shaft + Vec3::Y * h * 0.5, Vec3::new(0.36, 0.2, 0.72), GOLD);
        }
        let sign = p(32.75, 2.4, side * 6.);
        m.panel(sign, Vec3::new(0.1, 4.7, 5.2), GARNET);
        m.sign(
            if side > 0. { "LAST SHOW" } else { "MIDNIGHT" },
            sign + Vec3::X * 0.08,
            Vec3::X,
            0.57,
            GOLD,
        );
        for j in WINGS {
            let a = sign + Vec3::X * 0.09 + Vec3::Y * (0.63 * j);
            for i in -5..=5 {
                let d = i as f32 * 0.42;
                m.beam(
                    a + Vec3::Z * d,
                    a + Vec3::Z * d + Vec3::Y * (j * (1.4 - d.abs() * 0.53)),
                    0.08,
                    BRASS,
                );
            }
        }
    }
    let canopy = p(31.65, 4.9, 0.);
    m.panel(canopy, Vec3::new(2.65, 1.54, 13.8), INK);
    m.sign("ORPHEUM", canopy + Vec3::X * 1.37, Vec3::X, 1.14, NEON);
    for sign in WINGS {
        let strip = canopy + Vec3::Y * (sign * 0.81);
        m.panel(strip, Vec3::new(2.86, 0.13, 14.2), BRASS);
        for i in -23..=23 {
            if (i + 17) % 13 != 0 {
                m.panel(
                    strip + Vec3::new(1.44, 0., i as f32 * 0.295),
                    Vec3::splat(0.124),
                    BULB,
                );
            }
        }
        let normal = Vec3::Z * sign;
        m.sign("09", canopy + normal * 6.95, normal, 0.9, GOLD);
    }
}

fn auditorium(m: &mut Model) {
    // Carpet runner, gilt piping and a brass compass rose at the crossing.
    m.panel(p(41.25, 0.007, 0.), Vec3::new(16.8, 0.014, 5.7), VELVET);
    m.panel(p(42., 0.009, 0.), Vec3::new(5.7, 0.014, 21.4), VELVET);
    for side in WINGS {
        for edge in [2.48, 2.72] {
            for (x, len) in [(36., 6.4), (47.25, 4.9)] {
                m.panel(
                    p(x, 0.019, side * edge),
                    Vec3::new(len, 0.007, 0.054),
                    BRASS,
                );
            }
            m.panel(
                p(42. + side * edge, 0.019, side * 6.72),
                Vec3::new(0.054, 0.007, 7.9),
                BRASS,
            );
            m.panel(
                p(42. + side * edge, 0.019, -side * 6.72),
                Vec3::new(0.054, 0.007, 7.9),
                BRASS,
            );
        }
    }
    let hub = p(42., 0.022, 0.);
    m.hoop(hub, Vec3::Y, 1.9, 0.023, GOLD);
    for i in 0..16 {
        let dir = Quat::from_rotation_y(TAU * i as f32 / 16.) * Vec3::X;
        let a = hub + dir * if i % 2 == 0 { 1.8 } else { 1.2 };
        for side in WINGS {
            m.beam(
                hub + Quat::from_rotation_y(0.19 * side) * dir * 0.51,
                a,
                0.038,
                GOLD,
            );
        }
    }

    for sign in WINGS {
        let z = sign * 6.65;
        // Tall pleats of velvet on either side of the rear entrance.
        for i in -17..=17 {
            let x = if i % 2 == 0 { 49.235 } else { 49.265 };
            let shade = if i % 2 == 0 { VELVET } else { GARNET };
            m.panel(
                p(x, 3., z + i as f32 * 0.2),
                Vec3::new(0.068, 6., 0.2),
                shade,
            );
        }
        for i in 0..3 {
            let edge = |step: usize| {
                let t = step as f32 / 8.;
                p(
                    49.16,
                    5.77 - (PI * t).sin() * 0.74,
                    z + (i as f32 - 1.5 + t) * 2.3,
                )
            };
            for step in 0..8 {
                m.beam(edge(step), edge(step + 1), 0.081, GOLD);
            }
        }

        mask(m, p(49.17, 3.55, 7.18 * sign), sign);

        // Four perforated light boxes either side of the audience. Keep the
        // backs of the outboard wall clear for the storm fuse and purchase.
        for (x, w) in [(36., 5.6), (47.25, 4.5)] {
            for (face, plane) in [(-sign, 10.3), (sign, 10.7)] {
                let n = Vec3::Z * face;
                let center = p(x, 2.6, plane * sign) + n * 0.018;
                m.panel(center, Vec3::new(w, 4.9, 0.059), WALNUT);
                let art = center + n * 0.048;
                m.panel(art, Vec3::new(3.21, 4.3, 0.062), BRASS);
                m.panel(art + n * 0.04, Vec3::new(3.03, 4.1, 0.035), INK);
                let glass = art + n * 0.063;
                let title = if x < 40. { "ECHO" } else { "LIVE" };
                m.sign(title, glass - Vec3::Y * 1.38, n, 0.67, GOLD);
                for j in -5..=5 {
                    let d = Quat::from_rotation_z(j as f32 * 0.29) * Vec3::Y;
                    let r = if j % 2 == 0 { 1.46 } else { 1.16 };
                    m.beam(glass + d * 0.32, glass + d * r, 0.077, NEON);
                }
                m.hoop(glass, n, 0.51, 0.055, GOLD);
            }
        }
        // Matching brass mouldings above all four exits.
        for (center, size, n, title) in [
            (
                p(42., 4.9, 10.5 * sign),
                Vec3::new(6.1, 2.2, 0.4),
                Vec3::Z * -sign,
                "EXIT",
            ),
            (
                p(if sign > 0. { 49.5 } else { 33. }, 4.9, 0.),
                Vec3::new(0.4, 2.2, 6.1),
                Vec3::X * sign,
                if sign > 0. { "ON AIR" } else { "EXIT" },
            ),
        ] {
            m.panel(center, size, INK);
            for edge in WINGS {
                m.panel(
                    center + Vec3::Y * edge * 0.99,
                    size.with_y(0.086) + n.abs() * 0.2,
                    BRASS,
                );
            }
            m.sign(title, center + n * 0.26, n, 0.73, NEON);
            m.sign("SHOW", center - n * 0.26, -n, 0.68, GOLD);
        }
        let booth = p(33.27, 2.75, z);
        m.panel(booth, Vec3::new(0.09, 5.5, 6.98), INK);
        // A single pair of eyes behind the broken projection shutters.
        let glass = booth + Vec3::new(-0.055, 1.4, 0.);
        m.panel(glass, Vec3::new(0.02, 1.94, 6.3), 0x1892515);
        for j in -3..=3 {
            let top = glass + Vec3::new(-0.018, 0.97, j as f32 * 0.82);
            m.beam(top, top - Vec3::Y * 1.94, 0.036, INK);
        }
        let face = glass + Vec3::new(-0.024, -0.21, sign * 1.27);
        m.tube(face, face - Vec3::X * 0.018, 0.22, INK);
        m.panel(face - Vec3::Y * 0.53, Vec3::new(0.025, 0.77, 0.62), INK);
        for side in WINGS {
            m.panel(
                face + Vec3::new(-0.028, 0.017, side * 0.084),
                Vec3::new(0.014, 0.044, 0.051),
                BULB,
            );
        }
        for i in -4..=4 {
            if i == 3 || i == -1 {
                continue;
            }
            m.panel(
                booth + Vec3::new(-0.099, 1.4 + i as f32 * 0.21, 0.),
                Vec3::new(0.06, 0.15, 6.7),
                BRASS,
            );
        }
        m.sign(
            "SILENCE",
            booth + Vec3::new(-0.09, -0.74, 0.),
            Vec3::NEG_X,
            0.46,
            NEON,
        );
    }
    for x in [35., 38.5, 42., 45.5, 48.8] {
        m.panel(p(x, 5.85, 0.), Vec3::new(0.18, 0.3, 20.6), BRASS);
    }
    for sign in WINGS {
        // Abandoned lighting bars. Each bank points at one performance.
        for x in [35., 48.8] {
            let a = p(x, 5.29, sign * 5.61);
            m.beam(a - Vec3::Z * 1.3, a + Vec3::Z * 1.3, 0.081, INK);
            for j in WINGS {
                let grip = a + Vec3::Z * j * 1.26;
                m.beam(grip, grip + Vec3::Y * 0.48, 0.064, INK);
            }
            for i in -1..=1 {
                let unit = a + Vec3::Z * i as f32 * 0.76;
                let aim =
                    Vec3::new(if x < 40. { -1. } else { 1. }, -0.86, i as f32 * 0.27).normalize();
                m.tube(unit - aim * 0.19, unit + aim * 0.29, 0.24, INK);
                m.tube(unit + aim * 0.28, unit + aim * 0.36, 0.26, BRASS);
                m.tube(
                    unit + aim * 0.35,
                    unit + aim * 0.38,
                    0.196,
                    if i == 0 { NEON } else { BULB },
                );
            }
        }
    }
    for x in [38.5, 45.5] {
        for z in [-5., 5.] {
            chandelier(m, p(x, 5.7, z));
        }
    }
}

fn chandelier(m: &mut Model, hook: Vec3) {
    let a = hook - Vec3::Y * 0.85;
    m.beam(hook, a - Vec3::Y * 0.76, 0.057, BRASS);
    for i in 0..3 {
        let crown = a - Vec3::Y * (i as f32 * 0.35);
        let radius = 0.84 - i as f32 * 0.24;
        m.hoop(crown, Vec3::Y, radius, 0.046, BRASS);
        for j in 0..12 {
            let glass = crown + Quat::from_rotation_y(TAU * j as f32 / 12.) * Vec3::Z * radius;
            if j % 3 == 0 {
                m.beam(crown + Vec3::Y * 0.23, glass, 0.039, GOLD);
            }
            m.beam(
                glass,
                glass - Vec3::Y * 0.27,
                0.104,
                if j % 7 == 0 { PEARL } else { BULB },
            );
        }
    }
}

fn seats(m: &mut Model, origin: Vec3) {
    for row in -1..=1 {
        for i in 0..6 {
            let pos = origin + Vec3::new(row as f32 * 1.04, 0., (i as f32 - 2.5) * 0.72);
            let paint = if i == row + 2 { GARNET } else { VELVET };
            m.panel(pos + Vec3::Y * 0.18, Vec3::new(0.43, 0.36, 0.49), INK);
            m.panel(pos + Vec3::Y * 0.4, Vec3::new(0.65, 0.15, 0.6), paint);
            let back = pos + Vec3::new(0.32, 0.61, 0.);
            // An aisle of torn-out seat backs cuts across the rows.
            if i != row + 3 {
                m.panel(back, Vec3::new(0.14, 0.58, 0.59), paint);
                m.panel(back + Vec3::Y * 0.3, Vec3::new(0.13, 0.082, 0.48), paint);
                m.panel(
                    back + Vec3::new(0.076, 0.12, 0.),
                    Vec3::new(0.019, 0.14, 0.19),
                    BRASS,
                );
            }
            for side in WINGS {
                let arm = pos + Vec3::new(0., 0.58, 0.325 * side);
                m.panel(arm, Vec3::new(0.62, 0.071, 0.06), WALNUT);
                m.beam(
                    arm - Vec3::X * 0.22,
                    arm - Vec3::new(0.22, 0.58, 0.),
                    0.048,
                    BRASS,
                );
            }
        }
    }
}

fn piano(m: &mut Model, origin: Vec3) {
    let keys = origin + Vec3::new(0.68, 0.71, 0.);
    m.panel(keys, Vec3::new(0.53, 0.11, 2.94), INK);
    // Keyboard with missing ivory and a full octave pattern of accidental keys.
    for key in 0..42 {
        let q = keys + Vec3::new(0.07, 0.081, (key as f32 - 20.5) * 0.065);
        if !matches!(key, 11 | 16 | 17 | 33) {
            m.panel(q, Vec3::new(0.34, 0.052, 0.061), PEARL);
        }
        if !matches!(key % 7, 2 | 6) {
            m.panel(
                q + Vec3::new(-0.065, 0.043, 0.032),
                Vec3::new(0.21, 0.04, 0.038),
                INK,
            );
        }
    }
    for (x, z) in [(0.65, -1.38), (0.65, 1.38), (-1.23, 0.49)] {
        let foot = origin + Vec3::new(x, 0., z);
        m.tube(foot, foot + Vec3::Y * 0.68, 0.089, INK);
        m.tube(foot, foot + Vec3::Y * 0.087, 0.117, BRASS);
    }
    // Stepped curved outer rim. The top is missing, exposing the brass strings.
    for i in 0..18 {
        let z = (i as f32 - 8.5) * 0.16;
        let depth = 1.26 + 0.77 * (z * 1.69).sin() - 0.29 * z * z;
        let tail = keys + Vec3::new(-0.25, 0., z);
        let length = depth.max(0.49);
        m.panel(
            tail - Vec3::X * (length / 2.),
            Vec3::new(length, 0.29, 0.162),
            INK,
        );
        m.beam(
            tail + Vec3::Y * 0.16,
            tail + Vec3::Y * 0.16 - Vec3::X * (length - 0.04),
            0.022,
            GOLD,
        );
    }
    m.panel(
        origin + Vec3::new(0.21, 1., 0.),
        Vec3::new(0.066, 0.46, 0.98),
        WALNUT,
    );
    for i in 0..8 {
        let page = origin + Vec3::new(0.263, 0.91 + i as f32 * 0.035, 0.);
        m.panel(page, Vec3::new(0.021, 0.027, 0.82), PEARL);
    }
    let stool = origin + Vec3::X * 1.3;
    m.tube(stool, stool + Vec3::Y * 0.43, 0.106, BRASS);
    m.panel(stool + Vec3::Y * 0.44, Vec3::new(0.53, 0.15, 0.89), VELVET);
    for side in WINGS {
        let foot = origin + Vec3::Z * (1.92 * side);
        m.tube(foot, foot + Vec3::Y * 0.051, 0.19, INK);
        m.tube(foot, foot + Vec3::Y * 1.15, 0.023, GOLD);
        m.tube(foot + Vec3::Y * 1.02, foot + Vec3::Y * 1.25, 0.1, BRASS);
        for i in 0..4 {
            let a = foot + Vec3::Y * (1.04 + i as f32 * 0.052);
            m.tube(a, a + Vec3::Y * 0.021, 0.102, INK);
        }
    }
}

fn reel(m: &mut Model, p: Vec3, r: f32) {
    m.tube(p - Vec3::X * 0.15, p, r, BRASS);
    for i in 0..6 {
        let q = p + Quat::from_rotation_x(i as f32 * TAU / 6.) * Vec3::Y * (r * 0.62);
        m.tube(q, q + Vec3::X * 0.011, r * 0.23, INK);
    }
    m.tube(p, p + Vec3::X * 0.047, r * 0.16, PEARL);
}

fn studio(m: &mut Model, origin: Vec3) {
    m.panel(
        origin + Vec3::new(0.63, 0.38, 0.),
        Vec3::new(1.86, 0.76, 3.1),
        INK,
    );
    for side in WINGS {
        let cab = origin + Vec3::Z * (side * 1.86);
        m.panel(cab + Vec3::Y * 0.8, Vec3::new(2.98, 1.6, 0.73), WALNUT);
        for n in WINGS {
            for (h, r) in [(0.5, 0.315), (1.19, 0.194)] {
                let a = cab + Vec3::X * 1.5 * n + Vec3::Y * h;
                m.tube(a, a + Vec3::X * 0.05 * n, r, INK);
                m.tube(a, a + Vec3::X * 0.08 * n, r * 0.29, BRASS);
            }
        }
        let screen = cab + Vec3::new(0., 0.8, side * 0.376);
        m.panel(screen, Vec3::new(2.39, 1.22, 0.044), INK);
        for i in -7..=7 {
            let a = screen + Vec3::new(i as f32 * 0.148, 0., side * 0.034);
            m.beam(a - Vec3::Y * 0.55, a + Vec3::Y * 0.55, 0.048, BRASS);
        }
        let unit = origin + Vec3::new(-0.85, 0., side * 0.72);
        m.panel(unit + Vec3::Y * 0.79, Vec3::new(1.34, 1.58, 1.38), INK);
        m.panel(
            unit + Vec3::new(0.68, 1.079, 0.),
            Vec3::new(0.045, 0.93, 1.31),
            WALNUT,
        );
        for n in WINGS {
            reel(m, unit + Vec3::new(0.85, 1.21, n * 0.33), 0.295);
            m.panel(
                unit + Vec3::new(0.71, 0.831, n * 0.315),
                Vec3::new(0.06, 0.14, 0.47),
                BULB,
            );
        }
    }
    for i in -10..=10 {
        let strip = origin + Vec3::new(0.82, 0.772, i as f32 * 0.133);
        m.panel(strip, Vec3::new(0.97, 0.017, 0.029), BRASS);
        m.panel(
            strip + Vec3::new((i as f32 * 23.).sin() * 0.41, 0.057, 0.),
            Vec3::new(0.12, 0.078, 0.111),
            PEARL,
        );
        m.panel(
            strip - Vec3::X * 0.62,
            Vec3::new(0.12, 0.049, 0.08),
            if i % 5 == 0 { NEON } else { BULB },
        );
    }
}

fn tickets(m: &mut Model, origin: Vec3) {
    m.panel(origin + Vec3::Y * 0.5, Vec3::new(3.18, 1., 2.65), GARNET);
    m.panel(origin + Vec3::Y * 1., Vec3::new(3.48, 0.11, 2.91), BRASS);
    m.panel(origin + Vec3::Y * 2.49, Vec3::new(3.56, 0.74, 2.97), INK);
    for s in WINGS {
        let n = Vec3::Z * s;
        let front = origin + n * 1.3;
        m.sign("TICKETS", front + Vec3::Y * 2.5 + n * 0.21, n, 0.47, GOLD);
        for x in -6i32..=6 {
            let a = front + Vec3::X * (x as f32 * 0.23);
            m.beam(a, a + Vec3::Y, 0.048, BRASS);
            if x.abs() > 1 {
                m.beam(a + Vec3::Y, a + Vec3::Y * 2.16, 0.051, GOLD);
            }
            m.panel(a + Vec3::Y * 2.171 + n * 0.21, Vec3::splat(0.075), NEON);
        }
        for side in WINGS {
            let a = front + Vec3::X * (side * 1.55);
            m.tube(a, a + Vec3::Y * 2.55, 0.109, BRASS);
        }
        let axis = Vec3::X * s;
        let ornament = origin + axis * 1.61 + Vec3::Y * 0.5;
        for j in -2..=2 {
            let q = ornament + Vec3::Z * (j as f32 * 0.48);
            for end in WINGS {
                m.beam(q - Vec3::Y * 0.36, q + Vec3::Z * end * 0.2, 0.053, BRASS);
                m.beam(q + Vec3::Y * 0.36, q + Vec3::Z * end * 0.2, 0.053, BRASS);
            }
        }
        m.sign(
            "09",
            origin + axis * 1.84 + Vec3::Y * 2.48,
            axis,
            0.51,
            NEON,
        );
    }
    // Stacks of unclaimed stubs and a mechanical ticket dispenser.
    let q = origin + Vec3::Y * 1.08;
    m.panel(q + Vec3::Y * 0.22, Vec3::new(0.68, 0.44, 0.48), INK);
    m.panel(
        q + Vec3::new(0., 0.34, 0.24),
        Vec3::new(0.42, 0.1, 0.043),
        BULB,
    );
    for i in 0..5 {
        m.panel(
            q + Vec3::new(0.89, i as f32 * 0.047, (i % 2) as f32 * 0.09),
            Vec3::new(0.39, 0.036, 0.22),
            PEARL,
        );
    }
}

fn projector(m: &mut Model, origin: Vec3) {
    // The projectionist's carts have been stranded in the rain.
    let axle = origin + Vec3::Y * 0.71;
    m.panel(axle, Vec3::new(1.22, 0.78, 1.99), WALNUT);
    m.panel(axle - Vec3::Y * 0.55, Vec3::new(1.42, 0.32, 2.41), INK);
    for side in WINGS {
        reel(m, axle + Vec3::new(0.77, 0.565, side * 0.578), 0.397);
        let lens = axle + Vec3::Z * side;
        m.tube(lens, lens + Vec3::Z * side * 0.37, 0.24, BRASS);
        m.tube(lens, lens + Vec3::Z * side * 0.39, 0.17, BULB);
        let can = origin + Vec3::new(side * 1.24, 0., side * 0.66);
        for i in 0..(if side > 0. { 6 } else { 4 }) {
            let a = can + Vec3::Y * (i as f32 * 0.17);
            m.tube(
                a,
                a + Vec3::Y * 0.16,
                0.39,
                if i % 2 == 0 { BRASS } else { INK },
            );
        }
    }
}

// Comedy and tragedy. Chips run from the top edge of the porcelain down
// into each eye, leaving black tears on the cheeks.
fn mask(m: &mut Model, c: Vec3, mood: f32) {
    for i in -12..=12 {
        let t = i as f32 / 12.;
        let w = 1.86 - 0.71 * (t - 0.23).powi(2);
        m.panel(c + Vec3::Y * (t * 1.115), Vec3::new(0.042, 0.094, w), PEARL);
    }
    for side in WINGS {
        let eye = c + Vec3::new(0.034, 0.27, 0.397 * side);
        m.tube(eye, eye + Vec3::X * 0.012, 0.21, INK);
        m.tube(eye, eye + Vec3::X * 0.021, 0.066, NEON);
        let mut from = eye;
        for (rise, offset) in [
            (0.24, 0.076),
            (0.45, -0.046),
            (0.48, 0.1),
            (0.62, 0.066),
            (0.85, 0.14),
        ] {
            let to = eye + Vec3::new(0., rise, offset * side * mood);
            m.beam(from, to, 0.026, INK);
            from = to;
        }
        m.beam(
            c + Vec3::new(0.029, -0.06, 0.),
            c + Vec3::new(0.029, -0.2, side * 0.076),
            0.062,
            INK,
        );
        m.beam(
            eye + Vec3::Y * (0.51 + mood * 0.122) - Vec3::Z * side * 0.238,
            eye + Vec3::Y * (0.43 - mood * 0.122) + Vec3::Z * side * 0.274,
            0.099,
            INK,
        );
        for i in 0..4 {
            let a = eye + Vec3::Z * side * (i as f32 * 0.079 - 0.112);
            m.beam(
                a,
                a - Vec3::Y * (0.18 + (3 - i) as f32 * 0.106),
                0.044,
                GARNET,
            );
        }
    }
    for i in -6..=6 {
        let t = i as f32 / 6.;
        let y = -0.575 + mood * (t * t - 0.5) * 0.39;
        let lip = c + Vec3::new(0.03, y, t * 0.58);
        m.panel(
            lip,
            Vec3::new(0.033, 0.19 + 0.1 * (1. - t.abs()), 0.111),
            INK,
        );
        if i % 2 == 0 {
            m.panel(
                lip + Vec3::new(0.025, 0.057, 0.),
                Vec3::new(0.032, 0.085, 0.079),
                GOLD,
            );
        }
    }
}

fn debris(m: &mut Model) {
    // Wind has carried ticket stubs through the aisles. Angle each paper
    // individually, keeping all the fragments flush with the deck.
    for (k, (x, z)) in [
        (36., 12.33),
        (42., -14.9),
        (34., 1.72),
        (44., -2.89),
        (40.7, 5.3),
        (51.46, -3.32),
    ]
    .into_iter()
    .enumerate()
    {
        for i in 0..9 {
            let theta = (i + k * 11) as f32 * 2.39;
            let rotation = Quat::from_rotation_y(theta);
            let arm = 0.28 + i as f32 * 0.158;
            let q = p(x, 0.034, z) + rotation * Vec3::Z * arm;
            m.add(
                Cuboid::new(0.218, 0.004, 0.362).into(),
                q,
                rotation,
                if i % 3 == 1 { GOLD } else { PEARL },
            );
            let mark = q + rotation * Vec3::new(0., 0.004, -0.084);
            m.add(
                Cuboid::new(0.164, 0.003, 0.062).into(),
                mark,
                rotation,
                GARNET,
            );
        }
    }
}
