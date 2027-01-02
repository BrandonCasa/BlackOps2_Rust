//! Isolation ward. The diving crew brought a colony up from the seabed.
//! Its branching tendrils follow the ventilation pipes out of containment.
use super::{stage::rig::Model, wings};
use bevy::prelude::*;
use std::f32::consts::TAU;

const STEEL: u32 = 0x8dafa7 | Model::METAL;
const TILE: u32 = 0xc9d3bd;
const PIPE: u32 = 0xa75530 | Model::METAL;
const ENAMEL: u32 = 0x215754;
const BLACK: u32 = 0x101920;
const VEIN: u32 = 0x5a1731;
const ROSE: u32 = 0x1ff3459;
const MINT: u32 = 0x15effb7;
const LAMP: u32 = 0x1ecffd5;

fn growth(m: &mut Model, a: Vec3, b: Vec3, side: Vec3) {
    let mut prev = a;
    for i in 1..=9 {
        let t = i as f32 / 9.;
        let r = (1. - 0.78 * t) * 0.14;
        let node = a.lerp(b, t) + side * ((t * TAU * 1.5).sin() * 0.42);
        m.beam(prev, node, r, VEIN);
        if i % 3 == 2 {
            let branch = node + side * 0.35 + (b - a) * 0.08;
            m.beam(node, branch, r * 0.67, VEIN);
            m.tube(
                branch - Vec3::Y * 0.06,
                branch + Vec3::Y * 0.07,
                r * 0.83,
                ROSE,
            );
        }
        prev = node;
    }
}

fn operating_light(m: &mut Model, anchor: Vec3, side: f32) {
    let hinge = anchor + Vec3::new(-0.5, -0.47, side * 0.8);
    let end = anchor + Vec3::new(0., -1.88, side * 0.3);
    let axis = Vec3::new(-0.4, -1., -0.2 * side).normalize();
    let u = axis.cross(Vec3::X).normalize();
    let v = axis.cross(u);
    m.beam(anchor, hinge, 0.11, TILE);
    m.beam(hinge, end, 0.08, STEEL);
    m.tube(hinge - Vec3::Z * 0.08, hinge + Vec3::Z * 0.08, 0.14, ENAMEL);
    m.tube(end, end + axis * 0.22, 0.54, TILE);
    m.tube(end + axis * 0.2, end + axis * 0.235, 0.48, BLACK);
    for i in 0..7 {
        let angle = i as f32 * TAU / 7.;
        let p = end + (u * angle.cos() + v * angle.sin()) * 0.33;
        m.tube(p + axis * 0.22, p + axis * 0.25, 0.106, LAMP);
    }
    m.tube(end + axis * 0.21, end + axis * 0.45, 0.048, STEEL);
}

pub(super) const HEIGHTS: [f32; 8] = [3.65, 1.22, 2.6, 2.45, 4., 2.35, 1.45, 3.25];

fn p(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y - wings::RISE, z)
}

pub(super) fn dress(m: &mut Model) {
    linoleum(m);
    for (i, (base, size)) in wings::props(1.).enumerate() {
        match i {
            0 | 4 => cylinders(m, base, size, i == 0),
            1 => operating_tables(m, base, size),
            2 | 7 => morgue(m, base, size),
            3 | 5 => pumps(m, base, size, i == 3),
            6 => supply_drop(m, base, size),
            _ => unreachable!(),
        }
    }
    for (door, normal, label) in [
        (p(33., 0., 0.), Vec3::NEG_X, "WARD 09"),
        (p(49.5, 0., 0.), Vec3::X, "TRIAGE"),
        (p(42., 0., -10.5), Vec3::NEG_Z, "OXYGEN"),
        (p(42., 0., 10.5), Vec3::Z, "REMOVAL"),
    ] {
        facade(m, door, normal, label);
    }
    ceiling(m);
    roof(m);
}

fn facade(m: &mut Model, door: Vec3, normal: Vec3, label: &str) {
    let right = Vec3::Y.cross(normal);
    let size = |w: f32, h: f32, d: f32| right.abs() * w + Vec3::Y * h + normal.abs() * d;
    let lintel = door + Vec3::Y * 4.9;
    m.panel(lintel, size(6., 2.2, 0.4), BLACK);
    // The canopy and the emergency lights at either end frame the escape route.
    let canopy = door + Vec3::Y * 3.94 + normal * 0.85;
    m.panel(canopy, size(6.6, 0.23, 1.4), ENAMEL);
    m.panel(canopy + normal * 0.71, size(6.6, 0.11, 0.025), ROSE);
    for side in [-1., 1.] {
        let arm = right * (side * 3.18);
        m.beam(
            canopy + arm + normal * 0.6,
            door + arm + normal * 0.25 + Vec3::Y * 5.32,
            0.074,
            PIPE,
        );
        m.panel(door + arm + Vec3::Y * 1.9, size(0.32, 3.8, 0.55), BLACK);
        for face in [-1., 1.] {
            let outward = normal * face;
            m.panel(
                door + arm + Vec3::Y * 2. + outward * 0.29,
                size(0.089, 3.52, 0.032),
                MINT,
            );
        }
    }
    // The rear x face sits over the playable fuse and weapon mount.
    for face in [-1., 1.] {
        let outward = normal * face;
        m.sign(
            if face == 1. { label } else { "EXIT" },
            lintel + outward * 0.25 + Vec3::Y * 0.15,
            outward,
            0.79,
            if face == 1. { ROSE } else { MINT },
        );
        for side in [-1., 1.] {
            let width = if normal.x != 0. {
                7.45
            } else if side * right.x < 0. {
                5.88
            } else {
                4.38
            };
            let bay = door + outward * 0.2 + right * side * (3. + width * 0.5);
            m.panel(
                bay + Vec3::Y * 3.,
                size(width, 5.99, 0.04),
                if face > 0. { ENAMEL } else { TILE },
            );
            m.panel(
                bay + Vec3::Y * 0.55,
                size(width, 1.1, 0.075),
                if face > 0. { BLACK } else { ENAMEL },
            );
            for (h, tint) in [(0.09, STEEL), (1.1, PIPE), (3.17, STEEL), (5.72, BLACK)] {
                m.panel(bay + Vec3::Y * h, size(width, 0.09, 0.15), tint);
            }
            // Frosted clerestory, blown lamps, and a barred observation port.
            let window = bay + Vec3::Y * 4.41 + outward * 0.07;
            m.panel(window, size(width - 0.48, 2.04, 0.1), BLACK);
            let span = (width - 0.7) / 6.;
            for j in 0..6 {
                let glow = if (j == 4 && side > 0.) || (j == 2 && face < 0.) {
                    0x193334
                } else {
                    0x131847d
                };
                let pane = window + right * ((j as f32 - 2.5) * span) + outward * 0.072;
                m.panel(pane, size(span - 0.056, 1.72, 0.055), glow);
                if glow == 0x193334 {
                    m.beam(
                        pane - right * (span * 0.43) - Vec3::Y * 0.78 + outward * 0.05,
                        pane + right * (span * 0.43) + Vec3::Y * 0.65 + outward * 0.05,
                        0.078,
                        PIPE,
                    );
                }
            }
            // Shapes pressed against the remaining panes. The bars sit
            // outside the silhouette, keeping it behind the glass.
            if normal.x != 0. && side > 0. || normal.z < 0. && side < 0. {
                let head = window - right * span * 0.5 + Vec3::Y * 0.15 + outward * 0.11;
                let chest = head - Vec3::Y * 0.48;
                m.tube(head - outward * 0.023, head + outward * 0.012, 0.186, BLACK);
                m.panel(chest - Vec3::Y * 0.11, size(0.49, 0.73, 0.031), BLACK);
                for hand in [-1., 1.] {
                    let eye = head + right * hand * 0.076 + Vec3::Y * 0.034;
                    m.panel(eye + outward * 0.024, size(0.045, 0.027, 0.014), 0x1ff9a39);
                    let elbow = chest + right * hand * 0.52 - Vec3::Y * 0.17;
                    let palm = head + right * hand * 0.78 + Vec3::Y * hand * 0.19;
                    m.beam(chest, elbow, 0.113, BLACK);
                    m.beam(elbow, palm, 0.095, BLACK);
                    m.panel(palm, size(0.16, 0.16, 0.053), BLACK);
                    for i in -2..=2 {
                        let tip = palm
                            + right * 0.069 * i as f32
                            + Vec3::Y * (0.24 - 0.02 * (i as f32).abs());
                        m.beam(palm + right * 0.025 * i as f32, tip, 0.024, BLACK);
                    }
                }
            }
            for height in [-0.4, 0.4] {
                m.panel(
                    window + outward * 0.12 + Vec3::Y * height,
                    size(width - 0.48, 0.074, 0.05),
                    STEEL,
                );
            }
            if outward == Vec3::X && face > 0. {
                continue;
            }
            let port = bay + Vec3::Y * 2.18 + outward * 0.085;
            if side * face > 0. {
                m.panel(port, size(2.75, 1.34, 0.08), BLACK);
                m.panel(port + outward * 0.048, size(2.58, 1.18, 0.035), 0x163f49);
                ecg(m, port + outward * 0.077, right, 1., MINT);
            } else {
                m.panel(port, size(2.64, 1.38, 0.1), BLACK);
                for j in -4..=4 {
                    m.panel(
                        port + outward * 0.07 + Vec3::Y * (j as f32 * 0.14),
                        size(2.48, 0.054, 0.038),
                        STEEL,
                    );
                }
                growth(
                    m,
                    port + right * 0.88 + Vec3::Y * 0.56 + outward * 0.15,
                    port - right * 0.97 - Vec3::Y * 0.49 + outward * 0.15,
                    Vec3::Y,
                );
            }
        }
    }
}

fn ecg(m: &mut Model, center: Vec3, right: Vec3, scale: f32, color: u32) {
    let mut last = center - right * 1.2 * scale;
    for (x, y) in [
        (-0.92, 0.),
        (-0.83, 0.13),
        (-0.74, 0.),
        (-0.49, 0.),
        (-0.36, -0.21),
        (-0.16, 0.5),
        (0.04, -0.43),
        (0.22, 0.),
        (0.41, 0.),
        (0.62, 0.14),
        (0.82, 0.),
        (1.2, 0.),
    ] {
        let next = center + (right * x + Vec3::Y * y) * scale;
        m.beam(last, next, 0.039 * scale, color);
        last = next;
    }
}

fn ceiling(m: &mut Model) {
    for z in [-9., -5.25, 0., 5.25, 9.] {
        m.panel(p(41.25, 5.78, z), Vec3::new(16.5, 0.48, 0.24), BLACK);
        for x in [34.9, 41.25, 48.] {
            m.panel(p(x, 5.42, z), Vec3::new(2.22, 0.26, 0.47), STEEL);
            for offset in [-0.1, 0.1] {
                m.panel(
                    p(x, 5.27, z + offset),
                    Vec3::new(2.07, 0.07, 0.074),
                    if z == 0. { ROSE } else { LAMP },
                );
            }
        }
    }
    for x in [35.5, 39., 43.5, 47.5] {
        m.tube(p(x, 5.12, -10.29), p(x, 5.12, 10.29), 0.17, PIPE);
        for z in [-8., -4., 0., 4., 8.] {
            m.tube(p(x, 5.12, z - 0.07), p(x, 5.12, z + 0.07), 0.21, STEEL);
            m.beam(p(x, 5.12, z), p(x, 6., z), 0.09, BLACK);
        }
    }
    for (x, z, other) in [
        (39., -8., 43.5),
        (43.5, -3., 47.5),
        (39., 3., 35.5),
        (43.5, 6., 47.5),
    ] {
        let mut prev = p(x, 5.12, z);
        for step in 1..=8 {
            let t = step as f32 / 8.;
            let pos = p(x + (other - x) * t, 5.12 - 4. * t * (1. - t), z + 1.5 * t);
            m.beam(prev, pos, 0.055, BLACK);
            prev = pos;
        }
    }
}

// Two upright pressure flasks sit on one sealed skid. In the ward the
// inspection lights pick up a pair of eyes pressed against the glass.
fn cylinders(m: &mut Model, base: Vec3, size: Vec3, live: bool) {
    let h = size.y;
    let along = if live { Vec3::Z } else { Vec3::X };
    let across = Vec3::Y.cross(along);
    for (y, tint) in [(0.21, BLACK), (h - 0.21, ENAMEL)] {
        m.panel(base + Vec3::Y * y, size.with_y(0.42), tint);
        m.panel(
            base + Vec3::Y * (y + 0.095),
            size.with_y(0.06) + Vec3::new(0.03, 0., 0.03),
            if live { MINT } else { TILE },
        );
    }
    for side in [-1., 1.] {
        let center = base + along * side * if live { 1.055 } else { 0.87 };
        let r = if live { 1.015 } else { 0.82 };
        let tint = if live { 0x122b697 } else { TILE };
        m.tube(
            center + Vec3::Y * 0.4,
            center + Vec3::Y * (h - 0.4),
            r,
            tint,
        );
        for y in [0.5, 0.84, h - 0.86, h - 0.5] {
            m.tube(
                center + Vec3::Y * (y - 0.077),
                center + Vec3::Y * (y + 0.077),
                r + 0.05,
                if live { BLACK } else { PIPE },
            );
        }
        if live {
            let plate = center + along * side * r + Vec3::Y * 1.83;
            m.panel(plate, Vec3::new(1.04, 1.98, 0.16), BLACK);
            m.sign(
                if side < 0. { "A" } else { "B" },
                plate + along * side * 0.12,
                along * side,
                0.66,
                MINT,
            );
            for j in 0..5 {
                let mark = plate + along * side * 0.11 + Vec3::X * ((j - 2) as f32 * 0.17);
                m.panel(
                    mark - Vec3::Y * 0.64,
                    Vec3::new(0.092, 0.35, 0.031),
                    if j < 3 { MINT } else { ENAMEL },
                );
            }
        }
        for sign in [-1., 1.] {
            let normal = across * sign;
            let pane = center + normal * r;
            for tilt in [-1., 1.] {
                let axis = center + r * (along * tilt * 0.73 + normal * 0.68);
                m.beam(
                    axis + Vec3::Y * 0.41,
                    axis + Vec3::Y * (h - 0.42),
                    0.112,
                    STEEL,
                );
            }
            if live {
                let eye = pane + Vec3::Y * (1.94 + 0.23 * side);
                growth(m, pane + Vec3::Y * 0.55, eye, along);
                growth(m, eye, pane + Vec3::Y * 3.04, -along);
                // A cluster of brittle spines follows the curvature of the tank.
                for j in 0..11 {
                    let angle = j as f32 * TAU / 11.;
                    let spine = along * angle.cos() + Vec3::Y * angle.sin();
                    m.beam(
                        eye + spine * 0.29,
                        eye + spine * (0.54 + (j % 3) as f32 * 0.065) - normal * 0.12,
                        0.058,
                        VEIN,
                    );
                }
                m.tube(eye - normal * 0.14, eye + normal * 0.071, 0.4, VEIN);
                m.tube(eye, eye + normal * 0.091, 0.34, ROSE);
                m.tube(eye, eye + normal * 0.11, 0.22, BLACK);
                m.tube(
                    eye + Vec3::Y * 0.09,
                    eye + Vec3::Y * 0.09 + normal * 0.12,
                    0.074,
                    LAMP,
                );
            } else {
                m.sign("O2", pane + Vec3::Y * 2., normal, 0.53, ROSE);
            }
        }
    }
    for side in [-1., 1.] {
        let a = base + across * side * if live { 1.39 } else { 1.22 };
        m.tube(a, a + Vec3::Y * h, 0.21, PIPE);
        for y in [0.72, 1.27, 2.66, 3.03] {
            let b = a + Vec3::Y * y;
            m.tube(b, b + Vec3::Y * 0.1, 0.243, STEEL);
        }
        let valve = a + Vec3::Y * 1.6 + across * side * 0.24;
        m.hoop(valve, across, 0.27, 0.035, ROSE);
        for v in [Vec3::Y, along] {
            m.beam(valve - v * 0.28, valve + v * 0.28, 0.046, PIPE);
        }
        if live {
            let cap = base + Vec3::Y * h + Vec3::Z * side * 1.055;
            m.tube(cap, cap + Vec3::Y * 1.1, 0.16, STEEL);
            m.tube(
                cap + Vec3::Y * 1.1,
                Vec3::new(39., cap.y + 1.47, cap.z),
                0.16,
                PIPE,
            );
            growth(m, cap, Vec3::new(35.5, cap.y + 1.47, cap.z), Vec3::Z);
        }
    }
}

fn operating_tables(m: &mut Model, base: Vec3, size: Vec3) {
    m.panel(base + Vec3::Y * 0.21, size.with_y(0.42), BLACK);
    for side in [-1., 1.] {
        let bed = base + Vec3::X * side * 0.78;
        operating_light(m, bed + Vec3::Y * 6., side);
        m.panel(bed + Vec3::Y * 0.52, Vec3::new(1.36, 0.24, 4.02), STEEL);
        m.panel(
            bed + Vec3::Y * 0.75,
            Vec3::new(1.23, 0.24, 3.93),
            if side < 0. { TILE } else { 0x6e7367 },
        );
        m.panel(
            bed + Vec3::new(0., 0.93, 1.36 * side),
            Vec3::new(1.06, 0.17, 0.72),
            TILE,
        );
        for sign in [-1., 1.] {
            let end = bed + Vec3::Z * sign * 2.06;
            m.panel(end + Vec3::Y * 0.87, Vec3::new(1.33, 0.7, 0.11), ENAMEL);
            m.panel(end + Vec3::Y * 1.17, Vec3::new(1.38, 0.082, 0.14), STEEL);
            let chart = end + Vec3::Y * 0.84 + Vec3::Z * sign * 0.067;
            m.panel(chart, Vec3::new(0.39, 0.46, 0.035), TILE);
            m.panel(
                chart + Vec3::Y * 0.19 + Vec3::Z * sign * 0.029,
                Vec3::new(0.16, 0.086, 0.036),
                STEEL,
            );
            for i in 0..4 {
                m.panel(
                    chart + Vec3::Y * (0.085 - i as f32 * 0.076) + Vec3::Z * sign * 0.024,
                    Vec3::new(0.27, 0.021, 0.012),
                    if i == 0 { VEIN } else { BLACK },
                );
            }
            let rail = bed + Vec3::X * sign * 0.676;
            m.tube(
                rail + Vec3::new(0., 1.06, -2.09),
                rail + Vec3::new(0., 1.06, 2.09),
                0.032,
                STEEL,
            );
            for z in [-1.6, -0.44, 0.44, 1.6] {
                let bar = rail + Vec3::Z * z;
                m.beam(bar + Vec3::Y * 0.54, bar + Vec3::Y * 1.06, 0.036, STEEL);
            }
            m.panel(
                bed + Vec3::new(0., 0.89, sign * 0.69),
                Vec3::new(1.35, 0.055, 0.14),
                BLACK,
            );
        }
        if side > 0. {
            growth(
                m,
                bed + Vec3::new(0., 0.96, -1.05),
                bed + Vec3::new(0., 0.96, 1.37),
                Vec3::X,
            );
        }
    }
}

// Cold lockers, one drawer ripped open by the roots.
fn morgue(m: &mut Model, base: Vec3, size: Vec3) {
    let inside = size.z > size.x;
    let (normal, width, depth) = if inside {
        (Vec3::X, size.z, size.x)
    } else {
        (Vec3::Z, size.x, size.z)
    };
    m.panel(base + Vec3::Y * size.y * 0.5, size, BLACK);
    for sign in [-1., 1.] {
        let out = normal * sign;
        let right = Vec3::Y.cross(out);
        let front = base + out * depth * 0.5;
        let dim = |w: f32, h: f32, d: f32| right.abs() * w + Vec3::Y * h + out.abs() * d;
        let count = if inside { 3 } else { 4 };
        let w = (width - 0.3) / 3.;
        for j in -1..=1 {
            for i in 0..count {
                let q = front + right * w * j as f32 + Vec3::Y * (0.42 + i as f32 * 0.62);
                if i == 1 && j == 0 {
                    m.panel(q, dim(w - 0.1, 0.5, 0.019), 0x321527);
                    for t in [-1., 1.] {
                        growth(
                            m,
                            q + out * 0.079,
                            q + right * t * (w - 0.09) + Vec3::Y * 0.85 + out * 0.1,
                            Vec3::Y,
                        );
                    }
                } else {
                    m.panel(
                        q,
                        dim(w - 0.063, 0.565, 0.095),
                        if (i + j) % 3 == 0 { STEEL } else { TILE },
                    );
                    m.panel(q + out * 0.068, dim(0.42, 0.112, 0.061), BLACK);
                    m.panel(
                        q + out * 0.058 - right * 0.35 + Vec3::Y * 0.14,
                        dim(0.2, 0.061, 0.029),
                        if i == j { ROSE } else { ENAMEL },
                    );
                }
            }
        }
        let flank = base + right * width * 0.5;
        m.panel(
            flank + Vec3::Y * size.y * 0.5,
            dim(0.054, size.y - 0.14, depth - 0.22),
            ENAMEL,
        );
        m.sign(
            "COLD",
            flank + right * 0.056 + Vec3::Y * 1.55,
            right,
            0.63,
            MINT,
        );
        for y in [0.28, 0.59, 0.9] {
            m.panel(flank + Vec3::Y * y, dim(0.16, 0.12, depth - 0.14), STEEL);
        }
    }
}

fn pumps(m: &mut Model, base: Vec3, size: Vec3, inside: bool) {
    let center = base + Vec3::Y * size.y * 0.5;
    m.panel(center, size, ENAMEL);
    for f in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        let right = Vec3::Y.cross(f);
        let width = size.dot(right.abs());
        let front = center + f * (size.dot(f.abs()) * 0.5 + 0.019);
        let dim = |w: f32, h: f32, d: f32| right.abs() * w + Vec3::Y * h + f.abs() * d;
        m.panel(front, dim(width - 0.23, 1.95, 0.05), BLACK);
        if inside && f.x != 0. {
            m.sign("VITALS", front + f * 0.08 + Vec3::Y * 0.58, f, 0.35, TILE);
            ecg(m, front + f * 0.08 - Vec3::Y * 0.32, right, 1.36, ROSE);
        } else {
            for j in -5..=5 {
                m.panel(
                    front + f * 0.05 + Vec3::Y * 0.157 * j as f32,
                    dim(width - 0.53, 0.074, 0.072),
                    STEEL,
                );
            }
        }
        for side in [-1., 1.] {
            let a = front + right * side * (width * 0.5 - 0.18);
            m.tube(
                a - Vec3::Y * size.y * 0.5,
                a + Vec3::Y * size.y * 0.5,
                0.105,
                PIPE,
            );
        }
    }
}

fn supply_drop(m: &mut Model, base: Vec3, size: Vec3) {
    let pitch = size / Vec3::new(2., 2., 3.);
    for i in 0..2 {
        for j in 0..3 {
            for k in 0..2 {
                let cr = base
                    + pitch * (Vec3::new(i as f32, k as f32, j as f32) + Vec3::new(-0.5, 0.5, -1.));
                let tint = if (i + j + k) % 3 == 0 {
                    0x542333
                } else {
                    ENAMEL
                };
                m.panel(cr, pitch - Vec3::splat(0.042), tint);
                m.panel(cr + Vec3::Y * 0.26, pitch.with_y(0.09), STEEL);
                for x in [-0.56, 0.56] {
                    m.panel(cr + Vec3::X * x, pitch.with_x(0.12), BLACK);
                }
                if k == 1 {
                    let ctr = cr + Vec3::Y * 0.35;
                    m.panel(ctr, Vec3::new(0.51, 0.018, 0.16), TILE);
                    m.panel(ctr, Vec3::new(0.16, 0.018, 0.51), TILE);
                }
            }
        }
    }
}

// A single illuminated cross above the bowed pipe bridges makes the ward
// identifiable from both levels of the main platform.
fn roof(m: &mut Model) {
    let crown = p(35., 10.35, 0.);
    // Backing bars carry the two neon tracings and tie the four arms
    // of the illuminated cross to the steel hoop.
    for axis in [Vec3::Y, Vec3::Z] {
        m.beam(crown - axis * 2.9, crown + axis * 2.9, 0.16, BLACK);
    }
    let forward = Vec3::NEG_X;
    for (r, thickness, tint) in [
        (2.91, 0.19, BLACK),
        (2.88, 0.074, MINT),
        (2.57, 0.085, STEEL),
    ] {
        m.hoop(
            crown + forward * (if tint == MINT { 0.18 } else { 0. }),
            forward,
            r,
            thickness,
            tint,
        );
    }
    for axis in [Vec3::Z, Vec3::Y] {
        for (depth, tint) in [(0., BLACK), (0.25, ROSE)] {
            let border = if depth > 0. { 0. } else { 0.18 };
            m.panel(
                crown + forward * depth,
                Vec3::new(
                    if depth > 0. { 0.19 } else { 0.47 },
                    1.13 + border,
                    1.13 + border,
                ) + axis * 3.1,
                tint,
            );
        }
    }
    for side in [-1., 1.] {
        let foot = p(35., 6.3, side * 1.7);
        m.beam(foot, foot + Vec3::Y * 1.96, 0.34, STEEL);
        m.beam(foot + Vec3::X * 3., foot + Vec3::Y * 1.96, 0.21, PIPE);
        let strut = foot + Vec3::Y * 1.86 + Vec3::Z * side * 0.58;
        let end = p(35., 8.16, side * 9.2);
        m.beam(strut, end, 0.16, BLACK);
        m.beam(end, end - Vec3::Y * 1.85, 0.21, STEEL);
        for z in [3.57, 6.14, 8.71] {
            m.beam(
                p(35.09, 8.16, z * side),
                p(35.09, 9.44, z * side),
                0.085,
                BLACK,
            );
        }
        m.beam(
            p(35.02, 9.44, 3.45 * side),
            p(35.02, 9.44, 8.84 * side),
            0.1,
            BLACK,
        );
        ecg(m, p(34.94, 9.44, side * 6.14), Vec3::Z, 2.26, MINT);
        for x in [35., 48.] {
            let stack = p(x, 6.3, 8.84 * side);
            let h = if x > 40. { 6.4 + side * 0.73 } else { 2.2 };
            m.tube(stack, stack + Vec3::Y * h, 0.73, ENAMEL);
            for y in [0.18, h * 0.55, h - 0.26] {
                let q = stack + Vec3::Y * y;
                m.tube(
                    q,
                    q + Vec3::Y * 0.2,
                    0.84,
                    if y > h - 0.44 { ROSE } else { PIPE },
                );
            }
            m.tube(
                stack + Vec3::Y * h,
                stack + Vec3::Y * (h + 0.028),
                0.67,
                BLACK,
            );
        }
    }
    // Twin collector mains and a row of extraction ducts bent over the roof.
    for side in [-1., 1.] {
        let z = side * 7.86;
        m.tube(p(35., 6.7, z), p(48., 6.7, z), 0.41, STEEL);
    }
    for i in 0..5 {
        let x = 37.25 + i as f32 * 2.19;
        let mut prev = p(x, 6.69, -7.86);
        for j in 1..=14 {
            let t = j as f32 / 14.;
            let a = p(x, 6.69 + t * (1. - t) * 10., -7.86 + 15.72 * t);
            m.tube(prev, a, 0.28, if i % 2 == 0 { PIPE } else { ENAMEL });
            if j % 4 == 1 {
                m.tube(a.lerp(prev, 0.16), a, 0.34, STEEL);
            }
            prev = a;
        }
    }
}

// All floor inlays stay below the height of the deck's painted markings.
// The trail breaks at the drain and resumes under the open cold locker.
fn linoleum(m: &mut Model) {
    let scale = Vec3::new(16.5, 0.01, 21.);
    m.panel(p(41.25, 0., 0.), scale, 0x405752);
    for i in -10..=10 {
        m.panel(
            p(41.25, 0.005, i as f32),
            Vec3::new(16.5, 0.004, 0.024),
            BLACK,
        );
    }
    for x in 34..=49 {
        m.panel(p(x as f32, 0.005, 0.), Vec3::new(0.024, 0.004, 21.), BLACK);
    }
    for side in [-1., 1.] {
        let color = if side < 0. { 0x973835 } else { TILE };
        m.panel(
            p(41.25, 0.008, 1.89 * side),
            Vec3::new(16.5, 0.004, 0.14),
            color,
        );
        for z in [-6.25, 6.25] {
            m.panel(
                p(42. + 1.77 * side, 0.008, z),
                Vec3::new(0.14, 0.004, 8.48),
                color,
            );
        }
        for i in 0..8 {
            let offset = side * (0.19 + i as f32 * 0.358);
            for x in [32.3, 50.2] {
                m.panel(
                    p(x, 0.003, offset),
                    Vec3::new(0.8, 0.006, 0.14),
                    if i % 2 == 0 { TILE } else { 0xa23732 },
                );
            }
            for z in [-11.2, 11.2] {
                m.panel(
                    p(42. + offset, 0.003, z),
                    Vec3::new(0.14, 0.006, 0.8),
                    if i % 2 == 0 { TILE } else { 0xa23732 },
                );
            }
        }
    }
    m.panel(p(42., 0.007, 0.), Vec3::new(1.91, 0.006, 1.91), BLACK);
    for i in -7..=7 {
        m.panel(
            p(42. + i as f32 * 0.121, 0.011, 0.),
            Vec3::new(0.074, 0.003, 1.8),
            STEEL,
        );
    }
    for i in 0..20 {
        let t = i as f32 * 0.05;
        let spot = p(
            38.2 + 6.78 * t,
            0.012,
            3.06 - 8.35 * t + 0.46 * (t * TAU).sin(),
        );
        let r = 0.05 + 0.19 * (t * TAU * 2.).cos().abs();
        m.tube(spot, spot + Vec3::Y * 0.002, r, 0x541024);
        let drop = spot + Vec3::X * (t * TAU * 6.).cos() * 0.51;
        m.tube(drop, drop + Vec3::Y * 0.003, r * 0.36, 0x68172e);
    }
}
