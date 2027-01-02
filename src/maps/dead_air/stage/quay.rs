//! Four isolated service piers. The damaged cargo lifts are stranded across
//! open water, leaving the end of each boarding lane clear.
use super::rig::Model;
use bevy::prelude::*;
use std::f32::consts::TAU;

const TAR: u32 = 0x151923;
const STEEL: u32 = 0x445863 | Model::METAL;
const RUST: u32 = 0x994229;
const WOOD: u32 = 0x996245 | Model::TIMBER;
const GOLD: u32 = 0xd18932;
const BONE: u32 = 0xd8ccac;
const LAMP: u32 = 0x1000000;
const RED: u32 = 0xfe351f;
const GREEN: u32 = 0x48ffd7;

pub(super) fn dock(side: f32, end: f32) -> Model {
    let mut m = Model::default();
    let floor = super::super::wings::floor(42. * side);
    let west = side < 0.;
    let signal = if west { 0xffb54e } else { GREEN };
    // Keep the east bow pier past the large crane's reach.
    let x = if !west && end < 0. {
        45.
    } else {
        40. + end * 2.
    };
    let pier = Vec3::new(side * x, floor - 1.29, end * 23.76);
    landing(&mut m, pier, end, signal);
    cargo(&mut m, pier, side, end, signal);
    for i in 0..5 {
        let n = i as f32;
        let buoy = Vec3::new(
            side * (33.8 + n * 4.6),
            -4.97,
            end * (32. + (n * 3.63 + end).sin() * 3.63),
        );
        if i == 0 && !west && end < 0. {
            continue;
        }
        marker(&mut m, buoy, if i % 2 == 0 { signal } else { RED });
    }
    m
}

fn landing(m: &mut Model, p: Vec3, end: f32, signal: u32) {
    let out = Vec3::Z * end;
    m.panel(p - Vec3::Y * 0.41, Vec3::new(14.8, 0.66, 3.8), STEEL);
    for i in -18..=18 {
        let board = p + Vec3::X * (i as f32 * 0.4);
        m.panel(
            board - Vec3::Y * 0.055,
            Vec3::new(0.386, 0.11, 3.96),
            if i % 7 == 0 {
                WOOD
            } else {
                0x694437 | Model::TIMBER
            },
        );
    }
    for s in [-1., 1.] {
        let edge = p + out * s * 1.96;
        m.beam(edge - Vec3::X * 7.46, edge + Vec3::X * 7.46, 0.113, GOLD);
        for i in -2..=2 {
            let post = p + out * s * 1.51 + Vec3::X * (i as f32 * 3.35);
            m.tube(post.with_y(-5.6), post + Vec3::Y * 0.47, 0.162, TAR);
            m.tube(post + Vec3::Y * 0.29, post + Vec3::Y * 0.48, 0.172, BONE);
            m.tube(post - Vec3::Y * 0.84, post - Vec3::Y * 0.61, 0.197, RUST);
            if i < 2 {
                m.beam(
                    post.with_y(-5.24),
                    post + Vec3::new(3.35, -0.55, 0.),
                    0.16,
                    STEEL,
                );
            }
            if s < 0. {
                let tire = post - out * 0.53 - Vec3::Y * 0.44;
                m.hoop(tire, out, 0.426, 0.107, TAR);
                m.beam(tire + Vec3::Y * 0.39, post + Vec3::Y * 0.26, 0.083, WOOD);
            }
        }
    }
    // Marked tide boards on the exposed piles. A broken ladder stops
    // short of the swell at each end of the landing.
    for x in [-5.1, 5.1] {
        let top = p + Vec3::X * x - out * 2.11;
        for s in [-1., 1.] {
            let rim = top + Vec3::X * 0.31 * s;
            m.tube(rim - Vec3::Y * 2.62, rim + Vec3::Y * 0.71, 0.047, STEEL);
            m.beam(
                rim + Vec3::Y * 0.69,
                rim + Vec3::Y * 0.46 + out * 0.28,
                0.065,
                GOLD,
            );
            m.beam(
                rim + Vec3::Y * 0.46 + out * 0.28,
                rim + out * 0.28,
                0.065,
                GOLD,
            );
        }
        for rung in 0..9 {
            let mid = top - Vec3::Y * rung as f32 * 0.29;
            m.beam(
                mid - Vec3::X * 0.31,
                mid + Vec3::X * 0.31,
                0.05,
                if rung % 3 == 0 { GOLD } else { STEEL },
            );
        }
        let top = top + Vec3::X * x.signum() * 0.75;
        m.panel(top - Vec3::Y * 1.51, Vec3::new(0.29, 3.21, 0.071), BONE);
        for i in 0..15 {
            let tick = top - Vec3::Y * (i as f32 * 0.2) - out * 0.047;
            m.panel(
                tick,
                Vec3::new(if i % 5 == 0 { 0.28 } else { 0.143 }, 0.071, 0.031),
                RUST,
            );
        }
    }
    let center = p + out * 1.43;
    let low = center + Vec3::Y * 5.9;
    let high = low + Vec3::Y * 1.46;
    for side in [-1., 1.] {
        let root = center + Vec3::X * 6.71 * side;
        let tip = root + Vec3::Y * 7.36;
        m.tube(root, tip, 0.156, STEEL);
        m.beam(
            root + Vec3::Y * 3.42,
            root - Vec3::X * side * 1.78,
            0.14,
            RUST,
        );
        m.beam(root + Vec3::Y * 3., root - out * 1.84, 0.12, STEEL);
        for h in [0.2, 0.97, 3.17, 3.44, 5.28, 6.41, 7.28] {
            let mark = root + Vec3::Y * h;
            m.tube(
                mark,
                mark + Vec3::Y * 0.114,
                0.19,
                if h < 2. { BONE } else { GOLD },
            );
        }
        m.tube(tip, tip + Vec3::Y * 0.39, 0.108, RED | LAMP);
        let beam = tip - Vec3::Y * 0.62;
        m.beam(beam - Vec3::X * 1.21, beam + Vec3::X * 1.21, 0.093, STEEL);
        for j in -1..=1 {
            let support = beam + Vec3::X * (j as f32 * 0.84);
            let lens = support - out * 0.38;
            let axis = (-out - Vec3::Y * 0.35).normalize();
            m.tube(support, lens, 0.18, STEEL);
            m.tube(lens, lens + axis * 0.31, 0.33, TAR);
            m.tube(
                lens + axis * 0.31,
                lens + axis * 0.34,
                0.292,
                if j == 0 && side > 0. {
                    0x333941
                } else {
                    LAMP | 0xffde92
                },
            );
            m.hoop(lens + axis * 0.34, axis, 0.324, 0.032, GOLD);
            for x in [-0.11, 0.11] {
                let bar = lens + axis * 0.365 + Vec3::X * x;
                let up = Vec3::new(0., 0.292, -0.103 * end);
                m.beam(bar - up, bar + up, 0.024, STEEL);
            }
        }
    }
    // Lightning arrestor and a row of dim bulbs on a sagging cable.
    let mut prev = low - Vec3::X * 6.71;
    for i in 1..=24 {
        let f = i as f32 / 24.;
        let joint = low + Vec3::new((f - 0.5) * 13.42, -6.44 * f * (1. - f), 0.);
        m.beam(prev, joint, 0.038, TAR);
        prev = joint;
        if i % 2 == 1 {
            let lamp = joint - Vec3::Y * 0.396;
            m.beam(joint, lamp, 0.033, TAR);
            m.tube(lamp, lamp + Vec3::Y * 0.066, 0.145, GOLD);
            m.tube(
                lamp,
                lamp - Vec3::Y * 0.227,
                0.084,
                if i % 5 == 0 { RUST } else { signal | LAMP },
            );
            m.tube(lamp - Vec3::Y * 0.227, lamp - Vec3::Y * 0.281, 0.118, TAR);
        }
    }
    m.beam(high - Vec3::X * 6.71, high + Vec3::X * 6.71, 0.107, STEEL);
    for i in -6..=6 {
        let cap = high + Vec3::X * (i as f32 * 0.98);
        let low = cap - Vec3::Y * 0.48;
        m.beam(cap, low, 0.07, RUST);
        m.beam(low - Vec3::X * 0.49, low + Vec3::X * 0.49, 0.093, RUST);
        m.beam(low, cap + Vec3::X * 0.49, 0.061, GOLD);
    }
    let board = high - Vec3::Y * 0.48 - out * 0.174;
    m.panel(board, Vec3::new(4.34, 1.41, 0.194), TAR);
    let sector = match (p.x < 0., end < 0.) {
        (true, true) => "A1",
        (true, false) => "A2",
        (false, true) => "B1",
        (false, false) => "B2",
    };
    m.sign(sector, board - out * 0.124, -out, 0.93, signal);
    for dx in [-1.86, 1.86] {
        m.panel(
            board + Vec3::X * dx - out * 0.115,
            Vec3::new(0.136, 1.2, 0.04),
            signal | LAMP,
        );
    }
}

// Cross-braced plywood shipping cases, tarred corners and cargo labels.
fn case(m: &mut Model, foot: Vec3, paint: u32) {
    m.panel(foot + Vec3::Y * 0.534, Vec3::new(1.19, 1.03, 1.156), paint);
    for end in [-1., 1.] {
        let face = foot + Vec3::Z * end * 0.589;
        for side in [-1., 1.] {
            let corner = face + Vec3::X * side * 0.557;
            m.beam(corner, corner + Vec3::Y * 1.055, 0.088, TAR);
            let top = corner + Vec3::Y * 0.97;
            m.beam(
                corner + Vec3::Y * 0.09,
                top - Vec3::X * side * 1.114,
                0.079,
                WOOD,
            );
            m.beam(top - Vec3::Y * 0.71, top - Vec3::Y * 0.59, 0.094, GOLD);
        }
        for h in [0.078, 1.] {
            let brace = face + Vec3::Y * h;
            m.beam(brace - Vec3::X * 0.62, brace + Vec3::X * 0.62, 0.066, STEEL);
            let wrap = brace + Vec3::X * 0.599 * end;
            m.beam(wrap, wrap - Vec3::Z * end * 1.174, 0.077, WOOD);
        }
        // Ratchet webbing runs over the lid and down both faces.
        for x in [-0.388, 0.388] {
            let bottom = face + Vec3::new(x, 0., end * 0.055);
            let buckle = bottom + Vec3::Y * 0.716;
            m.panel(
                bottom + Vec3::Y * 0.523,
                Vec3::new(0.063, 1.046, 0.042),
                RUST,
            );
            m.panel(buckle, Vec3::new(0.114, 0.109, 0.064), GOLD);
            m.panel(
                buckle + Vec3::Z * end * 0.028,
                Vec3::new(0.065, 0.061, 0.022),
                TAR,
            );
            if end > 0. {
                m.panel(
                    foot + Vec3::new(x, 1.042, 0.),
                    Vec3::new(0.063, 0.043, 1.31),
                    RUST,
                );
            }
        }
        let label = face + Vec3::Y * 0.53 + Vec3::Z * end * 0.061;
        m.panel(label, Vec3::new(0.42, 0.225, 0.053), BONE);
        for i in -1..=1 {
            m.panel(
                label + Vec3::Y * (i as f32 * 0.053) + Vec3::Z * end * 0.028,
                Vec3::new(if i == 1 { 0.18 } else { 0.32 }, 0.024, 0.017),
                TAR,
            );
        }
    }
}

fn cargo(m: &mut Model, p: Vec3, side: f32, end: f32, signal: u32) {
    let out = Vec3::Z * end;
    let across = Vec3::X * side * end;
    for column in 0..5 {
        let layers = if side < 0. {
            [1, 3, 3, 2, 1]
        } else {
            [3, 2, 2, 2, 1]
        };
        for row in 0..layers[column] {
            let foot = p
                + across * (column as f32 * 1.31 - 5.37)
                + out * 0.42
                + Vec3::Y * (row as f32 * 1.095);
            case(m, foot, [0x71422e, 0x846247, 0x456169][(column + row) % 3]);
        }
    }
    for i in [0, 2, 3, 5] {
        case(
            m,
            p + across * (i as f32 * 1.29 - 5.38) - out * 0.914,
            if i % 3 == 0 { RUST } else { STEEL },
        );
    }
    // Pressure drums and a broken red return valve.
    for i in 0..7 {
        let foot =
            p + across * (2.81 + (i % 4) as f32 * 0.93) + out * (0.56 - (i / 4) as f32 * 1.15);
        let paint = if i == 1 { RUST } else { 0x36545c };
        m.tube(foot, foot + Vec3::Y * 1.25, 0.418, paint);
        for h in [0.06, 0.41, 0.84, 1.17] {
            let p = foot + Vec3::Y * h;
            m.tube(p, p + Vec3::Y * 0.065, 0.436, STEEL);
        }
        m.tube(
            foot + Vec3::Y * 0.57,
            foot + Vec3::Y * 0.73,
            0.424,
            if i == 1 { BONE } else { signal },
        );
        let pin = foot + Vec3::Y * 1.28;
        m.tube(pin - Vec3::Y * 0.03, pin + Vec3::Y * 0.18, 0.07, TAR);
        m.hoop(pin + Vec3::Y * 0.18, Vec3::Y, 0.146, 0.023, RED);
        for j in 0..3 {
            let q = pin + Vec3::Y * 0.18;
            m.beam(
                q,
                q + Quat::from_rotation_y(TAU * j as f32 / 3.) * Vec3::X * 0.139,
                0.022,
                RED,
            );
        }
    }
}

fn marker(m: &mut Model, p: Vec3, signal: u32) {
    let lower = p - Vec3::Y * 0.61;
    m.tube(lower, p + Vec3::Y * 0.58, 0.89, RUST);
    m.hoop(p + Vec3::Y * 0.32, Vec3::Y, 0.94, 0.126, TAR);
    m.tube(p + Vec3::Y * 0.43, p + Vec3::Y * 0.51, 0.91, BONE);
    let peak = p + Vec3::Y * 2.27;
    for i in 0..4 {
        let ray = Quat::from_rotation_y(TAU * i as f32 / 4.) * Vec3::X;
        m.beam(p + ray * 0.51, peak + ray * 0.14, 0.089, GOLD);
        m.beam(p + ray * 0.51, peak - ray * 0.14, 0.037, STEEL);
    }
    m.tube(peak - Vec3::Y * 0.16, peak, 0.29, STEEL);
    m.tube(peak, peak + Vec3::Y * 0.41, 0.171, signal | LAMP);
    m.tube(peak + Vec3::Y * 0.41, peak + Vec3::Y * 0.47, 0.218, TAR);
}
