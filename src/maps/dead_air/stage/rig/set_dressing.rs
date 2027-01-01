//! The last shift's salvage job. Small scatter stays flat on the deck;
//! the heavy gear is suspended above the lanes or beyond the guardrails.
use super::*;
use crate::maps::dead_air::wings;

const RUBBER: u32 = 0x17181c;
const OCHRE: u32 = 0xe89629;
const BLOOD: u32 = 0x561b1b;
const LAMP: u32 = 0xffb86c | GLOW;

// The paired feeds come out of the mast's four corner ducts and terminate
// under the station shutters. Bind them in saddles at the drain crossings.
fn feeder(m: &mut Model, side: f32, end: f32, trim: u32) {
    let point = |step: i32| {
        let t = step as f32 / 32.;
        let slack = (t * PI).sin() * (t * TAU * 1.6 + side + end).sin();
        Vec3::new(
            side * (2.3 + 8.7 * t),
            0.041,
            end * (2.3 + 4.25 * t + 1.36 * slack),
        )
    };
    for i in 0..32 {
        let a = point(i);
        let b = point(i + 1);
        let across = (b - a).normalize().cross(Vec3::Y);
        for (offset, ink) in [(0., RUBBER), (0.105, trim)] {
            let shift = Vec3::Z * offset * end;
            m.tube(
                a + shift - (b - a) * 0.035,
                b + shift + (b - a) * 0.035,
                0.038,
                ink,
            );
        }
        if matches!(i, 3 | 13 | 23 | 29) {
            let seat = (a + b) * 0.5 + Vec3::Z * end * 0.05 + Vec3::Y * 0.032;
            m.beam(seat - across * 0.16, seat + across * 0.16, 0.052, STEEL);
            for s in [-1., 1.] {
                let bolt = seat + across * (0.15 * s);
                m.tube(bolt.with_y(0.), bolt + Vec3::Y * 0.031, 0.035, IRON);
            }
        }
    }
    // Crossing lamps hang from the pipe bridge, with a loose return lead.
    let a = Vec3::new(2.36 * side, 4.93, 2.34 * end);
    let b = Vec3::new(10.71 * side, 4.56, 3.2 * end);
    m.wire(a, b, 0.74);
    m.wire(a, b, 0.92 + end * side * 0.06);
    for i in [3, 6, 9] {
        let t = i as f32 / 12.;
        let root = a.lerp(b, t) - Vec3::Y * (4. * t * (1. - t) * 0.74);
        let cap = root - Vec3::Y * if i == 6 { 0.51 } else { 0.24 };
        m.beam(root, cap, 0.038, RUBBER);
        m.tube(cap, cap - Vec3::Y * 0.09, 0.166, trim);
        m.tube(
            cap - Vec3::Y * 0.09,
            cap - Vec3::Y * 0.31,
            0.086,
            if i == 3 && end < 0. { RUBBER } else { LAMP },
        );
        m.tube(cap - Vec3::Y * 0.31, cap - Vec3::Y * 0.35, 0.119, IRON);
        for axis in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let rib = cap + axis * 0.107;
            m.beam(rib - Vec3::Y * 0.09, rib - Vec3::Y * 0.31, 0.014, STEEL);
        }
    }
}

// A dropped magnetic reel, its leader unwound across the floor.
fn tape(m: &mut Model, p: Vec3, yaw: f32) {
    let rot = Quat::from_rotation_y(yaw);
    let hub = p + Vec3::Y * 0.043;
    m.tube(p, hub, 0.226, RUBBER);
    m.tube(hub, hub + Vec3::Y * 0.014, 0.272, STEEL);
    m.tube(hub, hub + Vec3::Y * 0.018, 0.085, OCHRE);
    m.tube(hub, hub + Vec3::Y * 0.024, 0.028, IRON);
    for i in 0..5 {
        let hole = hub + Quat::from_rotation_y(i as f32 * TAU / 5.) * Vec3::X * 0.169;
        m.tube(hole, hole + Vec3::Y * 0.016, 0.065, RUBBER);
    }
    let mut last = p + rot * Vec3::new(0., 0.019, 0.22);
    for i in 1..=30 {
        let t = i as f32 / 30.;
        let next = p + rot
            * Vec3::new(
                t * 2.6 + (t * TAU * 2.).sin() * 0.31,
                0.018,
                0.22 + (t * TAU * 1.5).sin() * 0.41,
            );
        m.beam(last, next, 0.031, if i > 27 { CREAM } else { 0x341b19 });
        last = next;
    }
}

// Open field kit. The brass couplers, loose tools and broken glass lie
// where the reel cart overturned. In the ward these are oxygen ampoules.
fn kit(m: &mut Model, p: Vec3, yaw: f32, medical: bool) {
    let rot = Quat::from_rotation_y(yaw);
    let x = rot * Vec3::X;
    let z = rot * Vec3::Z;
    let ink = if medical { 0x256662 } else { 0xb34221 };
    m.add(
        Cuboid::new(0.76, 0.028, 0.44).into(),
        p + Vec3::Y * 0.014,
        rot,
        IRON,
    );
    for side in [-1., 1.] {
        let rim = p + Vec3::Y * 0.056;
        m.add(
            Cuboid::new(0.78, 0.11, 0.025).into(),
            rim + z * side * 0.22,
            rot,
            ink,
        );
        m.add(
            Cuboid::new(0.025, 0.11, 0.42).into(),
            rim + x * side * 0.38,
            rot,
            ink,
        );
    }
    for i in 0..9 {
        let n = i as f32;
        let angle = yaw + 2.4 * n;
        let axis = Quat::from_rotation_y(angle) * Vec3::X;
        let origin = if i < 3 {
            p + x * (n - 1.) * 0.22 + Vec3::Y * 0.066
        } else {
            p + x * (0.58 + 0.14 * n) + z * (n * 1.81).cos() * 0.46 + Vec3::Y * 0.038
        };
        let neck = origin + axis * 0.087;
        m.tube(
            origin - axis * 0.089,
            neck,
            0.037,
            if medical { CREAM } else { COPPER },
        );
        m.tube(
            neck,
            neck + axis * 0.043,
            0.024,
            if medical { RED } else { STEEL },
        );
        m.tube(origin, origin + axis * 0.029, 0.039, ink);
    }
    let wrench = p - z * 0.44 + Vec3::Y * 0.023;
    m.beam(wrench, wrench + x * 0.45, 0.043, STEEL);
    m.beam(wrench + x * 0.26, wrench + x * 0.45, 0.052, ink);
    for side in [-1., 1.] {
        m.beam(wrench, wrench - x * 0.034 + z * side * 0.061, 0.038, STEEL);
        let tip = wrench - x * 0.034 + z * side * 0.061;
        m.beam(tip, tip - x * 0.083, 0.038, STEEL);
    }
}

pub(super) fn deck(m: &mut Model) {
    for side in [-1., 1.] {
        for end in [-1., 1.] {
            feeder(m, side, end, if side < 0. { 0xb24224 } else { 0x246268 });
            // The switchgear service perimeter stops at each console.
            for i in 0..9 {
                let p = Vec3::new(side * (1.05 + i as f32 * 0.292), 0.008, end * 3.84);
                let tilt = Quat::from_rotation_y(side * end * 0.58);
                m.add(Cuboid::new(0.148, 0.008, 0.45).into(), p, tilt, OCHRE);
            }
        }
    }
    kit(m, Vec3::new(-3.38, 0., 8.6), 0.63, false);
    kit(m, Vec3::new(12.72, 0., -5.19), -1.32, false);
    tape(m, Vec3::new(3.82, 0., 6.16), -1.35);
    tape(m, Vec3::new(-9.1, 0., -4.96), 3.56);
}

pub(in crate::maps::dead_air) fn hall(m: &mut Model, side: f32) {
    let at = |x: f32, z| Vec3::new(x * side, wings::floor(x * side) + 0.021, z);
    if side < 0. {
        tape(m, at(37.4, -1.8), -0.64);
        tape(m, at(43.6, 7.4), 1.2);
        tape(m, at(45.8, 2.1), 3.81);
        // Two fallen microphone stands, one still trailing its lead.
        for (foot, angle) in [(at(46., -2.12), -0.42), (at(40.46, 2.2), 1.39)] {
            let axis = Quat::from_rotation_y(angle) * Vec3::X;
            let base = foot + Vec3::Y * 0.042;
            let mic = base + axis * 1.32;
            m.tube(base, mic, 0.022, STEEL);
            m.tube(mic, mic + 0.23 * axis, 0.04, RUBBER);
            m.tube(mic + 0.2 * axis, mic + 0.31 * axis, 0.058, COPPER);
            for s in [-1., 1.] {
                m.beam(
                    base,
                    base - axis * 0.28 + axis.cross(Vec3::Y) * 0.16 * s,
                    0.033,
                    IRON,
                );
            }
        }
    } else {
        for (p, angle) in [
            (at(36.7, 2.21), 0.57),
            (at(44.24, -5.9), 1.9),
            (at(47.61, -2.), -1.),
        ] {
            kit(m, p, angle, true);
            // Dark stains bleed out from under the emergency trays.
            for i in 0..10 {
                let n = i as f32;
                let q = p + Quat::from_rotation_y(n * 2.4) * Vec3::Z * (0.14 + n * 0.05);
                m.tube(
                    q - Vec3::Y * 0.006,
                    q - Vec3::Y * (0.001 + n * 0.0004),
                    0.22 - n * 0.021,
                    BLOOD,
                );
            }
        }
    }
}

pub(in crate::maps::dead_air) fn yard(m: &mut Model, side: f32) {
    let height = wings::floor(42. * side);
    let ink = if side < 0. { OCHRE } else { 0x368d89 };
    // Salvage tracks between the service piers and the double doors.
    // Keep all steelwork flat and clear of the box pads at the rail.
    for end in [-1., 1.] {
        let middle = Vec3::new(42. * side, height, end * 15.24);
        for i in -7..=7 {
            let sleeper = middle + Vec3::Z * (i as f32 * 0.54 + 0.083);
            m.panel(
                sleeper,
                Vec3::new(3.18, 0.024, 0.185),
                0x714230 | Model::TIMBER,
            );
            for sign in [-1., 1.] {
                let shoe = sleeper + Vec3::X * (1.11 * sign);
                m.panel(shoe, Vec3::new(0.39, 0.036, 0.162), IRON);
            }
        }
        for sign in [-1., 1.] {
            let rail = middle + Vec3::X * (1.11 * sign);
            m.panel(rail + Vec3::Y * 0.022, Vec3::new(0.135, 0.044, 8.44), STEEL);
            let stop = rail + Vec3::Z * end * 3.95;
            m.panel(stop + Vec3::Y * 0.06, Vec3::new(0.24, 0.085, 0.41), ink);
        }
        let landing = Vec3::new(32. * side, height, end * 4.61);
        if side < 0. {
            tape(m, landing, -end * 1.05);
        } else {
            kit(m, landing, -end * 1.79, true);
        }
    }
}

// Offshore recovery platform, its diving bell still hanging over the
// flooded moon pool. The A-frame breaks up the horizon west of Uplink.
pub(in crate::maps::dead_air) fn salvage() -> Model {
    let mut m = Model::default();
    for side in [-1., 1.] {
        let center = Vec3::X * side * 5.18;
        m.panel(center, Vec3::new(5.9, 1.1, 6.8), IRON);
        for z in [-2.8, 2.8] {
            let base = center + Vec3::Z * z;
            m.tube(base - Vec3::Y * 5.3, base, 0.79, PAINT);
            m.beam(base, base.with_x(-base.x) - Vec3::Y * 5., 0.36, COPPER);
        }
        let rail = Vec3::Z * side * 3.12;
        m.panel(rail, Vec3::new(4.7, 1.07, 0.54), PAINT);
        m.beam(
            rail + Vec3::new(-8., 1.64, 0.),
            rail + Vec3::new(8., 1.64, 0.),
            0.093,
            OCHRE,
        );
        for i in -5..=5 {
            let post = rail + Vec3::X * i as f32 * 1.56;
            m.beam(post, post + Vec3::Y * 1.65, 0.074, STEEL);
        }
        let tip = Vec3::new(0., 15., side * 1.28);
        for s in [-1., 1.] {
            let foot = Vec3::new(s * 4.1, 0.48, side * 2.21);
            let width = Vec3::X * s * 0.86;
            m.beam(foot, tip, 0.29, OCHRE);
            m.beam(foot + width, tip + width, 0.28, OCHRE);
            for i in 0..12 {
                let a = foot.lerp(tip, i as f32 / 12.);
                let b = foot.lerp(tip, (i + 1) as f32 / 12.);
                m.beam(a, a + width, 0.146, IRON);
                m.beam(a + width, b, 0.107, STEEL);
            }
        }
        m.tube(tip, tip + Vec3::Y * 0.7, 0.22, RED | GLOW);
        let anchor = Vec3::new(side * 6.84, 0.51, 0.);
        let height = if side < 0. { 8. } else { 4.72 };
        m.panel(
            anchor + Vec3::Y * height * 0.5,
            Vec3::new(2.32, height, 4.13),
            PAINT,
        );
        let roof = anchor + Vec3::Y * height;
        m.panel(roof, Vec3::new(2.7, 0.23, 4.58), COPPER);
        for i in -1..=1 {
            let pane = roof + Vec3::new(i as f32 * 0.68, -0.87, 2.08);
            m.panel(
                pane,
                Vec3::new(0.53, 0.94, 0.06),
                if i == 0 { IRON } else { LAMP },
            );
        }
        let mast = roof + Vec3::Y * 3.74;
        m.beam(roof, mast, 0.14, IRON);
        m.wire(mast, tip, 2.64);
        m.beam(mast, mast + Vec3::Y * 0.26, 0.22, RED | GLOW);
    }
    m.panel(Vec3::Y * 15., Vec3::new(2.5, 0.54, 3.38), IRON);
    for x in [-0.48, 0.48] {
        m.beam(Vec3::new(x, 6., 0.), Vec3::new(x, 15., 0.), 0.094, RUBBER);
    }
    for (y, h, r, paint) in [
        (1.63, 0.38, 1.74, IRON),
        (2., 3.49, 1.47, OCHRE),
        (5.48, 0.4, 1.25, PAINT),
        (5.87, 0.46, 0.84, IRON),
    ] {
        m.tube(Vec3::Y * y, Vec3::Y * (y + h), r, paint);
    }
    for i in 0..6 {
        let normal = Quat::from_rotation_y(i as f32 * TAU / 6.) * Vec3::Z;
        let port = normal * 1.46 + Vec3::Y * 4.;
        m.tube(port - normal * 0.13, port + normal * 0.12, 0.59, IRON);
        m.tube(port, port + normal * 0.14, 0.44, CYAN | GLOW);
    }
    m
}
