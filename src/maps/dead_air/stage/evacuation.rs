//! Both evacuation lines have stopped over the outer lanes. A lit car
//! signals the theatre side, a barred ambulance the ward.
use super::rig::Model;
use bevy::prelude::*;

const IRON: u32 = 0x142230 | Model::METAL;
const STEEL: u32 = 0x788a89 | Model::METAL;
const BRASS: u32 = 0xab682f | Model::METAL;
const BONE: u32 = 0xe4d9bf;
const RED: u32 = 0x1ff341a;
const LAMP: u32 = 0x1ffd383;

fn gondola(m: &mut Model, anchor: Vec3, west: bool, index: usize) {
    let trim = if west { 0xa82329 } else { 0x1e7069 };
    let glass = if west { 0x17a4827 } else { 0x113544e };
    let roof = anchor - Vec3::Y * 1.63;
    let floor = roof - Vec3::Y * 2.45;
    m.panel(roof, Vec3::new(2.6, 0.21, 4.26), IRON);
    m.panel(floor, Vec3::new(2.52, 0.28, 4.18), IRON);
    m.panel(floor + Vec3::Y * 0.64, Vec3::new(2.4, 1., 4.), trim);
    for sign in [-1., 1.] {
        let pulley = anchor + Vec3::Z * sign * 0.62;
        m.beam(pulley, roof + Vec3::Z * sign * 1.26, 0.15, BRASS);
        m.tube(pulley - Vec3::X * 0.21, pulley + Vec3::X * 0.21, 0.26, IRON);
        m.panel(
            roof + Vec3::Z * sign * 1.09,
            Vec3::new(1.35, 0.45, 0.62),
            STEEL,
        );
        let end = floor + Vec3::Z * sign * 2.;
        m.panel(end + Vec3::Y * 1.76, Vec3::new(2.37, 1.28, 0.06), 0x142033);
        for i in -1..=1 {
            let pane = end + Vec3::new(i as f32 * 0.74, 1.76, sign * 0.04);
            m.panel(
                pane,
                Vec3::new(0.66, 1.04, 0.04),
                if index == 1 { IRON } else { glass },
            );
        }
        let normal = Vec3::X * sign;
        let face = floor + normal * 1.2;
        let mark = face + Vec3::Y * 0.61 + normal * 0.065;
        m.sign(
            if west {
                ["01", "02", "03"][index]
            } else {
                "MED"
            },
            mark,
            normal,
            0.44,
            BONE,
        );
        for y in [0.16, 1.1, 2.28] {
            m.panel(face + Vec3::Y * y, Vec3::new(0.09, 0.084, 4.11), BONE);
        }
        for i in 0..5 {
            let p = face + Vec3::new(0., 1.72, (i as f32 - 2.) * 0.8);
            m.panel(p, Vec3::new(0.12, 1.16, 0.79), IRON);
            if (index + i) % 5 != 2 {
                m.panel(
                    p + normal * 0.068,
                    Vec3::new(0.024, 1.03, 0.7),
                    if index == 1 { 0x354154 } else { glass },
                );
            }
            m.panel(p + Vec3::Z * 0.4, Vec3::new(0.15, 1.24, 0.05), BRASS);
            if !west {
                for v in [-0.22, 0., 0.22] {
                    m.panel(
                        p + Vec3::Z * v + normal * 0.11,
                        Vec3::new(0.036, 1.15, 0.034),
                        STEEL,
                    );
                }
            }
        }
        for edge in [-1., 1.] {
            let corner = face + Vec3::Z * 1.96 * edge;
            m.beam(corner, corner + Vec3::Y * 2.38, 0.098, BRASS);
            m.tube(corner - Vec3::Y * 0.21, corner, 0.102, RED);
            let vent = face + Vec3::Z * 1.43 * edge;
            m.panel(vent + Vec3::Y * 0.61, Vec3::new(0.102, 0.65, 0.74), IRON);
            for j in -2..=2 {
                m.panel(
                    vent + Vec3::Y * (0.61 + j as f32 * 0.11) + normal * 0.06,
                    Vec3::new(0.052, 0.038, 0.66),
                    STEEL,
                );
            }
        }
        let pad = floor + Vec3::Z * sign * 1.48;
        m.panel(pad - Vec3::Y * 0.21, Vec3::new(1.8, 0.16, 0.56), BRASS);
        m.panel(
            pad - Vec3::Y * 0.32,
            Vec3::new(1.38, 0.09, 0.26),
            if index == 1 { IRON } else { LAMP },
        );
    }
    // The middle car lost a side window and its ladder is hanging loose.
    if index == 1 {
        let top = floor - Vec3::Y * 0.11;
        for edge in [-1., 1.] {
            let a = top + Vec3::X * edge * 0.36;
            m.beam(a, a - Vec3::Y * 2., 0.049, BRASS);
        }
        for i in 1..=6 {
            let p = top - Vec3::Y * (i as f32 * 0.33);
            m.beam(p - Vec3::X * 0.36, p + Vec3::X * 0.36, 0.04, BONE);
        }
    }
}

fn tower(m: &mut Model, p: Vec3) {
    let a = p - Vec3::Y * 15.;
    m.panel(a, Vec3::new(3., 2., 2.8), STEEL);
    for sign in [-1., 1.] {
        let foot = a + Vec3::X * sign * 0.87;
        m.beam(foot, foot + Vec3::Y * 15., 0.21, BRASS);
        for i in 0..9 {
            let step = foot + Vec3::Y * (i as f32 * 1.6);
            m.beam(step, step + Vec3::new(-1.74 * sign, 1.6, 0.), 0.11, IRON);
        }
        for i in 0..5 {
            let mount = p + Vec3::new(1.12 * sign, -0.83 - i as f32 * 2.67, 0.);
            m.panel(mount, Vec3::new(0.84, 0.2, 1.09), STEEL);
            let coil = mount + Vec3::X * sign * 0.22;
            m.tube(coil, coil + Vec3::Y * 0.87, 0.097, IRON);
            for ring in 1..=5 {
                let q = coil + Vec3::Y * (0.131 * ring as f32);
                m.tube(
                    q,
                    q + Vec3::Y * 0.065,
                    0.203,
                    if ring == 5 { RED } else { BONE },
                );
            }
        }
    }
    m.panel(p, Vec3::new(4.23, 0.55, 1.62), IRON);
    for i in 0..5 {
        let a = p + Vec3::X * (i as f32 - 2.) * 0.83;
        m.tube(a + Vec3::Y * 0.28, a + Vec3::Y * 0.51, 0.179, BRASS);
        m.tube(a + Vec3::Y * 0.51, a + Vec3::Y * 0.88, 0.129, RED);
    }
    for j in 0..20 {
        let q = a + Vec3::Y * (j as f32 * 0.69);
        m.beam(q - Vec3::X * 0.89, q + Vec3::X * 0.89, 0.072, STEEL);
    }
}

// Breaker bays on the downslope side of each gate. The switches, analog
// indicators and exposed feed lines share the pylon's collision footprint.
fn breaker(m: &mut Model, base: Vec3, normal: Vec3, ink: u32) {
    let u = Vec3::Y.cross(normal);
    let panel =
        |m: &mut Model, p, w, h, d, c| m.panel(p, u.abs() * w + Vec3::Y * h + normal.abs() * d, c);
    panel(m, base, 2.79, 2.2, 0.1, IRON);
    for i in -2..=2 {
        let p = base + u * (i as f32 * 0.51) + normal * 0.065;
        panel(m, p, 0.47, 2., 0.048, 0x394e50);
        let dial = p + Vec3::Y * 0.62;
        m.tube(dial, dial + normal * 0.07, 0.192, BRASS);
        m.tube(dial + normal * 0.07, dial + normal * 0.08, 0.155, BONE);
        let center = dial + normal * 0.092;
        let angle = base.z + i as f32 * 1.9;
        m.beam(
            center,
            center + u * 0.115 * angle.sin() + Vec3::Y * 0.09 * angle.cos(),
            0.019,
            IRON,
        );
        for k in [-1., 1.] {
            let channel = p + u * 0.098 * k;
            panel(m, channel - Vec3::Y * 0.23, 0.115, 0.8, 0.08, IRON);
            let latch = channel - Vec3::Y * if k > 0. { 0.29 } else { 0.11 } + normal * 0.06;
            panel(m, latch, 0.133, 0.144, 0.068, BRASS);
            panel(
                m,
                channel + Vec3::Y * 0.263,
                0.105,
                0.068,
                0.142,
                if i == 0 { RED } else { ink },
            );
            for j in 0..4 {
                panel(
                    m,
                    channel - Vec3::Y * (0.68 + j as f32 * 0.074),
                    0.165,
                    0.035,
                    0.082,
                    IRON,
                );
            }
        }
    }
}

pub(super) fn line(side: f32) -> Model {
    let mut m = Model::default();
    let x = 20.9 * side;
    let top = Vec3::new(x, 10.6, 0.);
    for end in [-1., 1.] {
        tower(&mut m, top + Vec3::Z * end * 21.32);
        let a = top + Vec3::X * end * 0.157;
        m.beam(a - Vec3::Z * 21.32, a + Vec3::Z * 21.32, 0.102, IRON);
        let ink = if side < 0. { LAMP } else { 0x128d7d3 };
        let p = Vec3::new(27. * side, 1.21 - side * 1.2, 9. * end);
        for sign in [-1., 1.] {
            let n = Vec3::Z * sign;
            breaker(&mut m, p + n * 1.85, n, ink);
        }

        // Drain plates sit flush with the boarding lane. The perimeter
        // staples and grate teeth run parallel to the rain channels.
        for i in 0..8 {
            let c = Vec3::new(22.86 * side, 0.011, end * (1.35 + i as f32 * 2.3));
            m.panel(c, Vec3::new(0.78, 0.022, 1.93), IRON);
            for lip in [-1., 1.] {
                m.panel(
                    c + Vec3::X * lip * 0.37,
                    Vec3::new(0.054, 0.026, 1.9),
                    BRASS,
                );
                m.panel(
                    c + Vec3::Z * lip * 0.89,
                    Vec3::new(0.67, 0.027, 0.08),
                    STEEL,
                );
            }
            for n in -10i32..=10 {
                let rib = c + Vec3::Z * n as f32 * 0.078;
                m.panel(
                    rib,
                    Vec3::new(0.64, 0.033, 0.04),
                    if n.abs() == 10 { ink } else { 0x44535b },
                );
            }
        }
    }
    for (i, z) in [-12.6, 0., 12.6].into_iter().enumerate() {
        gondola(&mut m, top + Vec3::Z * (z + side * 1.1), side < 0., i);
    }
    m
}
