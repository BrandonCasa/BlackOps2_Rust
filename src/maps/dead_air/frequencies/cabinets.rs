//! Station 09's vending machines. Plate glass, stamped chrome, moulded
//! housings and the top instruments are batched separately from the bottle.
use super::{BRASS, HARBOR, SHORTWAVE, Vendor, stage::rig::Model};
use crate::maps::dead_air::stamps::Plate;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

mod heads;

const CAST: u32 = 0x303e42 | Model::METAL;
const GOLD: u32 = 0xc29152 | Model::MACHINED;
const TRIM: u32 = 0xb6bcb6 | Model::MACHINED;
const DARK: u32 = 0x101820 | Model::CERAMIC;
const CREAM: u32 = 0xe9ddba | Model::CERAMIC;
const BULB: u32 = 0xffcc81 | Model::PHOSPHOR;
const INK: u32 = 0x172529 | Model::MACHINED;
const P: fn(f32, f32, f32) -> Vec3 = Vec3::new;

impl Vendor {
    fn paint(&self) -> (u32, u32, u32) {
        let (paint, lamp, trim) = match self.id {
            SHORTWAVE => (0x872845, 0xff6995, TRIM),
            HARBOR => (0x116763, 0x5ddcaa, GOLD),
            BRASS => (0x8e421e, 0xffb234, GOLD),
            _ => unreachable!(),
        };
        (paint | Model::CERAMIC, lamp | Model::PHOSPHOR, trim)
    }
}

#[derive(Component)]
pub(super) struct Bottle;

pub(super) fn bottle_position(_: &Vendor) -> Vec3 {
    P(-0.1, 0.776, 0.43)
}

pub(super) fn spin(time: Res<Time>, mut bottles: Query<&mut Transform, With<Bottle>>) {
    for mut pose in &mut bottles {
        pose.rotate_y(time.delta_secs() * 0.57);
    }
}

pub(super) fn bottle(v: &Vendor) -> Mesh {
    let mut m = Model::default();
    let (paint, light, trim) = v.paint();
    // Slowly turning metal platter and ribbed push-up in the bottle base.
    m.lathe(
        Vec3::ZERO,
        Vec3::Y,
        &[
            (0., 0.),
            (0., 0.094),
            (0.004, 0.099),
            (0.012, 0.099),
            (0.016, 0.095),
            (0.016, 0.082),
            (0.019, 0.079),
            (0.019, 0.),
        ],
        TRIM,
    );
    m.hoop(Vec3::Y * 0.012, Vec3::Y, 0.098, 0.0018, light);
    m.lathe(
        Vec3::ZERO,
        Vec3::Y,
        &[
            (0.022, 0.),
            (0.019, 0.038),
            (0.021, 0.047),
            (0.026, 0.051),
            (0.032, 0.052),
            (0.039, 0.052),
            (0.052, 0.049),
            (0.068, 0.0455),
            (0.084, 0.046),
            (0.166, 0.046),
            (0.177, 0.048),
            (0.189, 0.0465),
            (0.20, 0.041),
            (0.213, 0.031),
            (0.229, 0.023),
            (0.244, 0.020),
            (0.277, 0.019),
            (0.280, 0.022),
            (0.285, 0.022),
            (0.29, 0.019),
            (0.29, 0.),
        ],
        paint,
    );
    for i in 0..18 {
        let d = Quat::from_rotation_y(TAU * i as f32 / 18.) * Vec3::X;
        m.hose(
            [
                d * 0.050 + 0.029 * Vec3::Y,
                d * 0.052 + 0.044 * Vec3::Y,
                d * 0.045 + 0.06 * Vec3::Y,
                d * 0.044 + 0.074 * Vec3::Y,
            ],
            0.0015,
            paint,
        );
    }
    // Paper wrap, foil borders, stamped emblem, and a crimped crown cap.
    m.tube(Vec3::Y * 0.078, Vec3::Y * 0.167, 0.0468, CREAM);
    for y in [0.081, 0.086, 0.158, 0.164, 0.181, 0.249] {
        m.hoop(
            Vec3::Y * y,
            Vec3::Y,
            if y == 0.249 {
                0.020
            } else if y > 0.17 {
                0.048
            } else {
                0.0469
            },
            0.0013,
            trim,
        );
    }
    for dir in [-1., 1.] {
        let n = Vec3::Z * dir;
        let at = |x, y: f32, z: f32| P(x, 0.122 + y, z * dir);
        m.tube(at(0., 0., 0.04), at(0., 0., 0.0475), 0.031, paint);
        m.hoop(at(0., 0., 0.0475), n, 0.027, 0.0016, trim);
        match v.id {
            HARBOR => {
                m.hoop(at(0., 0.013, 0.049), n, 0.004, 0.0015, CREAM);
                m.beam(at(0., 0.009, 0.049), at(0., -0.016, 0.049), 0.003, CREAM);
                m.beam(
                    at(-0.009, 0.006, 0.049),
                    at(0.009, 0.006, 0.049),
                    0.003,
                    CREAM,
                );
                m.hose(
                    [
                        at(-0.015, -0.006, 0.049),
                        at(-0.011, -0.02, 0.049),
                        at(0.011, -0.02, 0.049),
                        at(0.015, -0.006, 0.049),
                    ],
                    0.002,
                    CREAM,
                );
            }
            SHORTWAVE => {
                for (x, y) in [
                    (-0.015, 0.004),
                    (-0.008, 0.009),
                    (0., 0.017),
                    (0.008, 0.009),
                    (0.015, 0.004),
                ] {
                    m.beam(at(x, -y, 0.049), at(x, y, 0.049), 0.003, CREAM);
                }
            }
            _ => {
                for x in [-0.011, 0., 0.011] {
                    m.beam(at(x, -0.012, 0.049), at(x, 0.013, 0.049), 0.006, CREAM);
                    m.beam(at(x, -0.016, 0.049), at(x, -0.014, 0.049), 0.008, CREAM);
                }
            }
        }
    }
    m.lathe(
        Vec3::ZERO,
        Vec3::Y,
        &[
            (0.287, 0.),
            (0.287, 0.024),
            (0.297, 0.022),
            (0.300, 0.018),
            (0.300, 0.),
        ],
        trim,
    );
    for i in 0..21 {
        let d = Quat::from_rotation_y(TAU * i as f32 / 21.) * Vec3::X;
        m.beam(
            d * 0.024 + 0.287 * Vec3::Y,
            d * 0.022 + 0.296 * Vec3::Y,
            0.0024,
            trim,
        );
    }
    m.build()
}

pub(super) fn build(v: &Vendor) -> Mesh {
    let mut m = Model::default();
    let (paint, light, trim) = v.paint();
    // A rolled steel plinth seats the enamel door. Thin trim lines catch
    // the sky instead of painting large emissive strips over the housing.
    for (y, w, h, d, r, finish) in [
        (0.049, 1.16, 0.098, 0.848, 0.026, INK),
        (0.111, 1.196, 0.065, 0.873, 0.019, CAST),
        (0.153, 1.175, 0.026, 0.859, 0.009, trim),
        (0.402, 1.13, 0.534, 0.807, 0.073, paint),
        (0.672, 1.16, 0.091, 0.842, 0.03, CAST),
        (0.699, 1.18, 0.038, 0.869, 0.014, trim),
        (1.405, 1.165, 0.436, 0.837, 0.074, paint),
        (1.206, 1.174, 0.053, 0.881, 0.019, trim),
    ] {
        m.bevel(Vec3::Y * y, P(w, h, d), r, finish);
    }
    // Crown nameplate. The printed art lies just inside the chrome rebate.
    m.bevel(P(0., 1.412, 0.412), P(1.11, 0.322, 0.058), 0.027, trim);
    m.bevel(P(0., 1.412, 0.441), P(1.065, 0.286, 0.016), 0.007, INK);
    for side in [-1., 1.] {
        for y in [1.302, 1.522] {
            m.fastener(P(0.53 * side, y, 0.443), Vec3::Z, 0.012, TRIM);
        }
        m.bevel(
            P(side * 0.49, 0.947, -0.009),
            P(0.17, 0.548, 0.796),
            0.056,
            paint,
        );
        let post = P(side * 0.502, 0.711, 0.361);
        m.lathe(
            post,
            Vec3::Y,
            &[
                (0., 0.),
                (0., 0.060),
                (0.024, 0.067),
                (0.038, 0.063),
                (0.051, 0.048),
                (0.081, 0.045),
                (0.394, 0.045),
                (0.42, 0.056),
                (0.428, 0.061),
                (0.451, 0.061),
                (0.476, 0.054),
                (0.476, 0.),
            ],
            trim,
        );
        for y in [0.045, 0.065, 0.409, 0.43] {
            m.hoop(
                post + Vec3::Y * y,
                Vec3::Y,
                if y == 0.045 || y == 0.43 {
                    0.060
                } else {
                    0.048
                },
                0.004,
                INK,
            );
        }
        for x in [-0.017, 0., 0.017] {
            let p = post + P(x, 0.09, 0.044 - x * x * 11.);
            m.beam(p, p + Vec3::Y * 0.285, 0.004, INK);
        }
        for y in [0.252, 0.536] {
            m.bevel(P(side * 0.483, y, 0.4), P(0.06, 0.115, 0.039), 0.014, trim);
            let center = P(side * 0.479, y, 0.428);
            m.tube(
                center - Vec3::Y * 0.063,
                center + Vec3::Y * 0.063,
                0.012,
                CAST,
            );
        }
        m.bevel(
            P(side * 0.566, 0.399, -0.022),
            P(0.022, 0.369, 0.517),
            0.01,
            DARK,
        );
        for row in 0..7 {
            let fin = P(side * 0.579, 0.253 + row as f32 * 0.047, -0.022);
            m.bevel(fin, P(0.024, 0.02, 0.463), 0.008, paint);
        }
    }
    // The lower access door has a replaceable louver pack, slotted locks,
    // manufacturer's tag and kick strips. No giant price behind the use HUD.
    m.bevel(P(0., 0.401, 0.402), P(0.911, 0.456, 0.021), 0.009, INK);
    m.bevel(P(0., 0.4, 0.414), P(0.893, 0.438, 0.021), 0.009, paint);
    m.bevel(P(0., 0.39, 0.431), P(0.588, 0.314, 0.022), 0.009, trim);
    m.bevel(P(0., 0.39, 0.441), P(0.557, 0.29, 0.018), 0.008, DARK);
    for row in 0..8 {
        let y = 0.271 + row as f32 * 0.034;
        m.bevel(P(0., y, 0.452), P(0.518, 0.015, 0.028), 0.006, CAST);
        m.beam(
            P(-0.256, y + 0.004, 0.465),
            P(0.256, y + 0.004, 0.465),
            0.0026,
            TRIM,
        );
    }
    for x in [-0.38, 0.38] {
        for y in [0.24, 0.548] {
            m.fastener(P(x, y, 0.424), Vec3::Z, 0.018, TRIM);
        }
        for d in [-0.014, 0., 0.014] {
            m.bevel(P(x + d, 0.392, 0.427), P(0.006, 0.171, 0.009), 0.0026, trim);
        }
    }
    for x in [-0.28, 0., 0.28] {
        m.bevel(P(x, 0.079, 0.434), P(0.241, 0.018, 0.01), 0.004, trim);
    }
    dispenser(&mut m, paint, trim, light);
    match v.id {
        SHORTWAVE => heads::receiver(&mut m, paint, light),
        HARBOR => heads::porthole(&mut m, paint, light),
        BRASS => heads::hopper(&mut m, paint, light),
        _ => unreachable!(),
    }
    m.build()
}

fn dispenser(m: &mut Model, paint: u32, trim: u32, light: u32) {
    // The vending bay is open; the shelf, drain, filler and safety rails
    // protrude past a ribbed metal liner instead of a painted-on rectangle.
    m.bevel(P(0., 0.944, -0.117), P(1.02, 0.536, 0.576), 0.046, CAST);
    m.bevel(P(-0.096, 0.945, 0.193), P(0.619, 0.45, 0.041), 0.018, INK);
    for i in -9..=9 {
        let x = -0.1 + i as f32 * 0.029;
        m.bevel(P(x, 0.944, 0.215), P(0.012, 0.424, 0.012), 0.005, CAST);
    }
    for x in [-0.423, 0.218] {
        m.bevel(P(x, 0.945, 0.285), P(0.056, 0.485, 0.258), 0.023, trim);
        m.bevel(P(x, 0.939, 0.414), P(0.021, 0.347, 0.01), 0.004, INK);
        for y in [0.754, 1.133] {
            m.fastener(P(x, y, 0.415), Vec3::Z, 0.01, TRIM);
        }
    }
    let nozzle = P(-0.1, 1.18, 0.43);
    m.bevel(P(-0.1, 1.166, 0.386), P(0.568, 0.047, 0.229), 0.019, INK);
    m.lathe(
        nozzle,
        Vec3::NEG_Y,
        &[
            (0., 0.),
            (0., 0.076),
            (0.045, 0.076),
            (0.051, 0.067),
            (0.052, 0.046),
            (0.082, 0.036),
            (0.087, 0.032),
            (0.087, 0.021),
            (0.066, 0.019),
            (0.065, 0.),
        ],
        TRIM,
    );
    m.hoop(nozzle - Vec3::Y * 0.063, Vec3::Y, 0.043, 0.004, trim);
    for x in [-0.308, 0.107] {
        m.bevel(P(x, 1.143, 0.388), P(0.087, 0.014, 0.117), 0.006, BULB);
        for z in [0.36, 0.401] {
            m.tube(P(x - 0.055, 1.131, z), P(x + 0.055, 1.131, z), 0.0033, TRIM);
        }
        m.hose(
            [
                P(x, 0.831, 0.22),
                P(x, 0.855, 0.369),
                P(x, 1.02, 0.249),
                P(x, 1.054, 0.207),
            ],
            0.009,
            trim,
        );
    }
    m.bevel(P(-0.1, 0.746, 0.404), P(0.614, 0.06, 0.308), 0.018, CAST);
    m.bevel(P(-0.1, 0.763, 0.411), P(0.59, 0.022, 0.305), 0.009, TRIM);
    for side in [-1., 1.] {
        for i in 0..4 {
            let x = -0.1 + side * (0.129 + i as f32 * 0.037);
            m.bevel(P(x, 0.774, 0.412), P(0.017, 0.0035, 0.213), 0.0014, INK);
        }
        let x = -0.1 + 0.275 * side;
        m.hose(
            [
                P(x, 0.881, 0.247),
                P(x, 0.881, 0.505),
                P(x, 0.853, 0.532),
                P(x, 0.772, 0.534),
            ],
            0.007,
            trim,
        );
    }
    // Coin acceptor, credit strip, spring-loaded pushbutton and change flap.
    let face = |y, z| P(0.333, y, z);
    m.bevel(face(0.943, 0.298), P(0.209, 0.483, 0.252), 0.027, trim);
    m.bevel(face(0.946, 0.425), P(0.182, 0.434, 0.021), 0.009, DARK);
    m.bevel(face(1.112, 0.438), P(0.17, 0.074, 0.014), 0.006, trim);
    m.bevel(face(1.112, 0.446), P(0.152, 0.057, 0.008), 0.003, INK);
    let slot = face(1.023, 0.431);
    m.lathe(
        slot,
        Vec3::Z,
        &[
            (0., 0.),
            (0., 0.049),
            (0.014, 0.049),
            (0.019, 0.042),
            (0.022, 0.033),
            (0.022, 0.),
        ],
        TRIM,
    );
    m.bevel(slot + Vec3::Z * 0.022, P(0.01, 0.059, 0.005), 0.002, DARK);
    let button = face(0.904, 0.434);
    m.lathe(
        button,
        Vec3::Z,
        &[
            (-0.002, 0.032),
            (-0.002, 0.061),
            (0.008, 0.061),
            (0.016, 0.058),
            (0.019, 0.052),
            (0.021, 0.044),
            (0.017, 0.039),
            (0., 0.039),
        ],
        trim,
    );
    m.lathe(
        button,
        Vec3::Z,
        &[
            (0., 0.),
            (0., 0.039),
            (0.024, 0.039),
            (0.03, 0.034),
            (0.032, 0.023),
            (0.033, 0.),
        ],
        paint,
    );
    m.hoop(button + Vec3::Z * 0.026, Vec3::Z, 0.038, 0.0027, light);
    m.bevel(face(0.783, 0.443), P(0.148, 0.068, 0.016), 0.007, TRIM);
    m.bevel(face(0.783, 0.452), P(0.134, 0.049, 0.01), 0.004, INK);
    m.bevel(face(0.798, 0.458), P(0.136, 0.015, 0.022), 0.006, trim);
}

pub(super) fn labels(v: &Vendor) -> Plate {
    let mut plate = Plate::default();
    plate.soda(P(0., 1.412, 0.4505), v.id);
    plate.text(
        P(0.333, 1.112, 0.4515),
        Quat::IDENTITY,
        0.049,
        CREAM,
        &v.price.to_string(),
    );
    plate.text(
        P(0.333, 0.78, 0.459),
        Quat::IDENTITY,
        0.024,
        CREAM,
        "RETURN",
    );
    plate.text(P(0.333, 0.904, 0.468), Quat::IDENTITY, 0.018, CREAM, "PUSH");
    plate.text(
        P(0., 0.577, 0.426),
        Quat::IDENTITY,
        0.026,
        CREAM,
        "COLD DRINKS   /   STATION 09",
    );
    for side in [-1., 1.] {
        plate.text(
            P(0.568 * side, 0.589, -0.024),
            Quat::from_rotation_y(side * FRAC_PI_2),
            0.035,
            CREAM,
            "110 V   /   60 HZ",
        );
    }
    heads::labels(&mut plate, v);
    plate
}
