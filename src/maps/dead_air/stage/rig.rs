//! Enamelled steel, copper and fluorescent tube assemblies. Each station
//! is one mesh, including its lamps, stencil lettering and pipe fittings.
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

mod props;

const GLOW: u32 = 0x1000000;
const IRON: u32 = 0x1c292e | Model::METAL;
const PAINT: u32 = 0x405563;
const STEEL: u32 = 0x90a7a7 | Model::METAL;
const COPPER: u32 = 0xb0653c | Model::METAL;
const CREAM: u32 = 0xe2d6af;
const RED: u32 = 0xff401e;
const GOLD: u32 = 0xffb731;
const CYAN: u32 = 0x2cffe6;

fn color(c: u32) -> Color {
    Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

#[derive(Default)]
pub(in crate::maps::dead_air) struct Model(Option<Mesh>);

impl Model {
    // All primitives share one draw. Their high byte selects a surface
    // in storm.wesl, with GLOW taking precedence on illuminated lettering.
    pub(in crate::maps::dead_air) const METAL: u32 = 1 << 25;
    pub(in crate::maps::dead_air) const TIMBER: u32 = 1 << 26;
    pub(in crate::maps::dead_air) const CLOTH: u32 = 1 << 27;
    pub(in crate::maps::dead_air) const DECK: u32 = 1 << 28;

    pub(in crate::maps::dead_air) fn build(self) -> Mesh {
        let mut mesh = self.0.expect("non-empty rig");
        mesh.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
        mesh
    }

    pub(in crate::maps::dead_air) fn add(
        &mut self,
        mut piece: Mesh,
        position: Vec3,
        rotation: Quat,
        paint: u32,
    ) {
        piece.transform_by(Transform::from_translation(position).with_rotation(rotation));
        let mut tint = color(paint).to_linear().to_f32_array();
        tint[3] = match paint & 0xff00_0000 {
            Self::DECK => 0.875,
            Self::METAL => 0.75,
            Self::TIMBER => 0.5,
            Self::CLOTH => 0.25,
            0 => 1.,
            _ => 0.,
        };
        piece.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![tint; piece.count_vertices()]);
        if let Some(mesh) = &mut self.0 {
            mesh.merge(&piece).expect("indexed rig primitives");
        } else {
            self.0 = Some(piece);
        }
    }

    pub(in crate::maps::dead_air) fn panel(&mut self, center: Vec3, size: Vec3, paint: u32) {
        self.add(
            Cuboid::from_size(size).into(),
            center,
            Quat::IDENTITY,
            paint,
        );
    }

    pub(in crate::maps::dead_air) fn beam(&mut self, a: Vec3, b: Vec3, width: f32, paint: u32) {
        self.add(
            Cuboid::new(width, a.distance(b) + width * 0.4, width).into(),
            (a + b) * 0.5,
            Quat::from_rotation_arc(Vec3::Y, (b - a).normalize()),
            paint,
        );
    }

    pub(in crate::maps::dead_air) fn tube(&mut self, a: Vec3, b: Vec3, radius: f32, paint: u32) {
        self.add(
            Cylinder::new(radius, a.distance(b))
                .mesh()
                .resolution(if radius > 0.4 {
                    32
                } else if radius > 0.085 {
                    12
                } else {
                    8
                })
                .build(),
            (a + b) * 0.5,
            Quat::from_rotation_arc(Vec3::Y, (b - a).normalize()),
            paint,
        );
    }

    pub(in crate::maps::dead_air) fn hoop(
        &mut self,
        center: Vec3,
        axis: Vec3,
        radius: f32,
        width: f32,
        paint: u32,
    ) {
        self.add(
            Torus::new(radius - width, radius + width)
                .mesh()
                .major_resolution(if radius < 0.36 { 16 } else { 32 })
                .minor_resolution(6)
                .build(),
            center,
            Quat::from_rotation_arc(Vec3::Y, axis),
            paint,
        );
    }

    fn wire(&mut self, a: Vec3, b: Vec3, sag: f32) {
        let mut prev = a;
        for step in 1..=12 {
            let t = step as f32 / 12.;
            let p = a.lerp(b, t) - Vec3::Y * (4. * t * (1. - t) * sag);
            self.beam(prev, p, 0.046, IRON);
            prev = p;
        }
    }

    // Bend neon along a 3x5 jig. The top row is 012 and the foot is CDE.
    pub(in crate::maps::dead_air) fn sign(
        &mut self,
        text: &str,
        center: Vec3,
        normal: Vec3,
        height: f32,
        ink: u32,
    ) {
        let width = Vec3::Y.cross(normal);
        let pitch = height * 0.86;
        for (i, letter) in text.chars().enumerate() {
            let glyph = match letter {
                'A' => "C31 15E 68",
                'B' => "C01576 67BDC",
                'C' => "210CE",
                'D' => "C015BDC",
                'E' => "20CE 68",
                'F' => "20C 68",
                'G' => "20CE87",
                'H' => "0C 2E 68",
                'I' => "02 1D CE",
                'J' => "02 2D9",
                'K' => "0C 26E",
                'L' => "0CE",
                'M' => "C072E",
                'N' => "C0E2",
                'O' => "02EC0",
                'P' => "C0286",
                'Q' => "02EC0 AE",
                'R' => "C0286 7E",
                'S' => "2068EC",
                'T' => "02 1D",
                'U' => "0CE2",
                'V' => "0D2",
                'W' => "0C7E2",
                'X' => "0E 2C",
                'Y' => "072 7D",
                'Z' => "02CE",
                '0' => "02EC0 2C",
                '1' => "31D CE",
                '2' => "0286CE",
                '3' => "02EC 68",
                '4' => "068 2E",
                '5' => "2068EC",
                '6' => "20CE86",
                '7' => "02C",
                '8' => "02EC0 68",
                '9' => "8602EC",
                ' ' => continue,
                _ => unreachable!("missing station letter {letter}"),
            };
            let base = center + width * pitch * (i as f32 - (text.len() as f32 - 1.) * 0.5);
            let pin = |c: u8| {
                let n = (c as char).to_digit(16).unwrap();
                base + height
                    * (width * (n % 3) as f32 * 0.26 - width * 0.26
                        + Vec3::Y * (0.5 - (n / 3) as f32 * 0.25))
            };
            for stroke in glyph.split_whitespace() {
                for segment in stroke.as_bytes().windows(2) {
                    self.beam(pin(segment[0]), pin(segment[1]), height * 0.083, ink | GLOW);
                }
            }
        }
    }
}

pub(super) fn deck() -> Model {
    let mut m = Model::default();
    m.panel(
        Vec3::NEG_Y * 0.38,
        Vec3::new(48., 0.76, 40.),
        PAINT | Model::DECK,
    );
    for normal in [Vec3::Z, Vec3::NEG_Z] {
        let span = 24;
        let along = Vec3::Y.cross(normal);
        let edge = normal * 19.92;
        let half = along * span as f32;
        for (y, width, c) in [
            (0.12, 0.24, IRON),
            (0.59, 0.052, STEEL),
            (1.08, 0.084, GOLD),
        ] {
            let p = edge + Vec3::Y * y;
            if normal == Vec3::Z {
                // The raised observation gallery has its own balustrade.
                for side in [-1., 1.] {
                    m.beam(p + half * side, p + along * (16.5 * side), width, c);
                }
            } else {
                m.beam(p - half, p + half, width, c);
            }
        }
        m.panel(
            edge - normal * 0.52,
            half.abs() * 2. + normal.abs() * 0.075 + Vec3::Y * 0.015,
            GOLD,
        );
        for i in -span / 2..span / 2 {
            if normal == Vec3::Z && (-8..=8).contains(&i) {
                continue;
            }
            let p = edge + along * (i * 2) as f32;
            m.beam(p, p + Vec3::Y * 1.1, 0.097, STEEL);
            if i % 3 == 0 {
                m.beam(p + Vec3::Y * 1.1, p + Vec3::Y * 1.37, 0.16, IRON);
                m.beam(p + Vec3::Y * 1.25, p + Vec3::Y * 1.44, 0.115, RED | GLOW);
            }
            if i % 5 == 1 {
                let buoy = p + along - normal * 0.09 + Vec3::Y * 0.66;
                m.hoop(buoy, normal, 0.315, 0.083, RED);
                for v in [Vec3::Y, along, Vec3::NEG_Y, -along] {
                    m.beam(buoy + v * 0.25, buoy + v * 0.38, 0.12, CREAM);
                }
            }
        }
        // Runway chevrons leading through the open cross-lanes.
        for i in 0..5 {
            let point = normal * (6. + i as f32 * 1.32);
            for sign in [-1., 1.] {
                let tip = point + along * sign * 1.82;
                m.add(
                    Cuboid::new(0.108, 0.018, 0.74).into(),
                    tip,
                    Quat::from_rotation_y(sign * 0.54),
                    CREAM,
                );
            }
        }
    }
    for sign in [-1., 1.] {
        let foot = Vec3::new(sign * 2.76, 0., -20.17);
        m.tube(foot - Vec3::Y * 3., foot + Vec3::Y * 4.82, 0.13, IRON);
        m.tube(
            foot + Vec3::Y * 4.82,
            foot + Vec3::Y * 5.03,
            0.1,
            RED | GLOW,
        );
        for side in [-1., 1.] {
            // Outboard capstans, their hawsers still trailing into the swell.
            let seat = Vec3::new(18. * sign, -0.12, 21.42 * side);
            m.panel(seat, Vec3::new(2.64, 0.42, 2.96), IRON);
            m.tube(seat, seat + Vec3::Y * 1.55, 0.54, COPPER);
            for row in 0..8 {
                let top = seat + Vec3::Y * (0.47 + row as f32 * 0.115);
                m.hoop(top, Vec3::Y, 0.58, 0.057, CREAM);
            }
            for y in [0.27, 1.42] {
                let disc = seat + Vec3::Y * y;
                m.tube(disc, disc + Vec3::Y * 0.13, 0.73, GOLD);
            }
            m.wire(
                seat + Vec3::Y,
                seat + Vec3::new(6. * sign, -5., 6. * side),
                0.8,
            );
            // Paired drains and inspection covers on either side of the mast.
            let trench = Vec3::new(5.95 * sign, 0., side * 5.6);
            m.panel(trench, Vec3::new(0.74, 0.012, 6.6), IRON);
            for i in -23..=23 {
                m.panel(
                    trench + Vec3::Z * (i as f32 * 0.14),
                    Vec3::new(0.69, 0.022, 0.068),
                    STEEL,
                );
            }
            let hatch = Vec3::new(16. * sign, 0., 4.28 * side);
            m.tube(hatch, hatch + Vec3::Y * 0.012, 0.89, IRON);
            m.tube(hatch, hatch + Vec3::Y * 0.018, 0.74, PAINT);
            for i in 0..12 {
                let radial = Quat::from_rotation_y(TAU * i as f32 / 12.) * Vec3::X;
                let bolt = hatch + radial * 0.81;
                m.tube(bolt, bolt + Vec3::Y * 0.022, 0.037, STEEL);
            }
            for side in [-1., 1.] {
                m.panel(
                    hatch + Vec3::X * (side * 0.47),
                    Vec3::new(0.093, 0.05, 0.41),
                    GOLD,
                );
            }
        }
    }
    m.panel(Vec3::new(0., 4., -20.15), Vec3::new(5.64, 1.21, 0.16), IRON);
    m.sign("UPLINK", Vec3::new(0., 4., -20.04), Vec3::Z, 0.83, GOLD);
    // Service trusses and sagging high-voltage leads between roofs.
    for side in [-1., 1.] {
        for x in [10.71, 11.29] {
            let p = Vec3::new(x * side, 4.56, -6.91);
            m.tube(p, p + Vec3::Z * 13.82, 0.19, COPPER);
            for i in -3..=3 {
                let a = Vec3::new(x * side, 4.56, i as f32 * 2.);
                m.tube(a, a + Vec3::Z * 0.1, 0.235, IRON);
            }
        }
        for z in [-1., 1.] {
            let anchor = Vec3::new(8.32 * side, 5.4, z * 6.78);
            m.wire(anchor, Vec3::new(side * 0.8, 16., z * 0.8), 2.1);
            m.wire(anchor, Vec3::new(side * 0.8, 17.95, z * 0.8), 2.6);
        }
    }
    props::deck(&mut m);
    m
}

pub(super) fn cargo() -> Model {
    let mut m = Model::default();
    m.panel(Vec3::Y * 0.81, Vec3::new(2.87, 1.58, 1.9), 0x873923);
    for s in [-1., 1.] {
        for x in -6..=6 {
            m.panel(
                Vec3::new(x as f32 * 0.215, 0.81, s * 0.963),
                Vec3::new(0.105, 1.48, 0.048),
                COPPER,
            );
        }
        for t in [-1., 1.] {
            m.panel(
                Vec3::new(1.424 * t, 0.82, 0.932 * s),
                Vec3::new(0.15, 1.64, 0.136),
                IRON,
            );
            m.panel(
                Vec3::new(1.46 * t, 0.82, 0.33 * s),
                Vec3::new(0.072, 1.41, 0.042),
                STEEL,
            );
        }
        for y in [0.076, 1.563] {
            m.panel(
                Vec3::new(0., y, s * 0.93),
                Vec3::new(2.96, 0.15, 0.14),
                IRON,
            );
        }
        m.panel(
            Vec3::new(-0.37 * s, 1.03, 0.99 * s),
            Vec3::new(0.6, 0.34, 0.018),
            CREAM,
        );
        for i in 0..3 {
            m.panel(
                Vec3::new(-0.37 * s, 0.95 + 0.07 * i as f32, s * 1.),
                Vec3::new(0.5 - 0.07 * i as f32, 0.038, 0.01),
                IRON,
            );
        }
    }
    props::cargo(&mut m);
    m
}

fn station_id(center: Vec3) -> (&'static str, u32) {
    match (center.x > 0., center.z > 0.) {
        (false, false) => ("TURBINE", RED),
        (true, false) => ("SONAR", CYAN),
        (false, true) => ("DOCK", GOLD),
        (true, true) => ("RADIO", CREAM),
    }
}

pub(super) fn zone_color(center: Vec3) -> Color {
    color(station_id(center).1)
}

// A pair of pressure lines feed each station from the deck. The valve wheels
// and service dials flank the perk cabinet without entering the walk lane.
fn valve(m: &mut Model, base: Vec3, face: Vec3, hand: f32) {
    let along = Vec3::Y.cross(face);
    let pipe = base + face * 0.075;
    m.tube(pipe, pipe + Vec3::Y * 2.54, 0.081, COPPER);
    for y in [0.27, 0.71, 1.24, 2.34] {
        let p = pipe + Vec3::Y * y;
        m.tube(p, p + Vec3::Y * 0.076, 0.114, IRON);
    }
    let valve = pipe + Vec3::Y + face * 0.115;
    m.tube(valve - face * 0.12, valve + face * 0.045, 0.067, STEEL);
    m.hoop(valve, face, 0.273, 0.034, RED);
    for i in 0..3 {
        let radial = Quat::from_axis_angle(face, i as f32 * TAU / 3.) * along;
        m.beam(valve, valve + radial * 0.256, 0.033, RED);
    }
    let dial = pipe + Vec3::Y * 1.78 + face * 0.07;
    m.tube(dial - face * 0.15, dial, 0.299, IRON);
    m.hoop(dial, face, 0.264, 0.022, STEEL);
    m.tube(dial, dial + face * 0.01, 0.241, 0xffce81 | GLOW);
    for tick in -4..=4 {
        let radial = Quat::from_axis_angle(face, tick as f32 * 0.49) * Vec3::Y;
        m.beam(
            dial + face * 0.018 + radial * 0.182,
            dial + face * 0.018 + radial * 0.237,
            0.018,
            IRON,
        );
    }
    let pivot = dial + face * 0.028;
    let needle = Quat::from_axis_angle(face, hand) * Vec3::Y;
    m.beam(pivot - needle * 0.075, pivot + needle * 0.19, 0.026, IRON);
}

pub(super) fn fan() -> Model {
    let mut m = Model::default();
    for j in 0..8 {
        let axis = Quat::from_rotation_x(TAU * j as f32 / 8.);
        let blade = axis * Quat::from_rotation_z(0.26);
        m.add(
            Cuboid::new(0.038, 0.19, 0.646).into(),
            axis * Vec3::Z * 0.437,
            blade,
            if j == 0 { GOLD } else { STEEL },
        );
    }
    m
}

pub(super) const ROTOR: Vec3 = Vec3::new(0., 10.8, 0.86);

pub(super) fn turbine() -> Model {
    let mut m = Model::default();
    for i in 0..3 {
        let spin = Quat::from_rotation_z(i as f32 * TAU / 3.);
        let radial = spin * Vec3::Y;
        m.tube(radial * 0.29, radial * 0.91, 0.14, COPPER);
        for (distance, length, width, paint) in [
            (1.68, 1.89, 0.61, CREAM),
            (3.04, 0.83, 0.49, CREAM),
            (3.73, 0.55, 0.4, RED),
            (4.17, 0.33, 0.35, CREAM),
            (4.48, 0.29, 0.31, RED),
        ] {
            m.add(
                Cuboid::new(width, length, 0.12).into(),
                radial * distance,
                spin * Quat::from_rotation_y(0.38),
                paint,
            );
        }
    }
    m.tube(Vec3::NEG_Z * 0.27, Vec3::Z * 0.35, 0.47, IRON);
    m.tube(Vec3::Z * 0.34, Vec3::Z * 0.52, 0.34, RED | GLOW);
    m
}

pub(super) fn station(center: Vec3) -> Model {
    let mut m = Model::default();
    let (label, accent) = station_id(center);
    // Recessed weapon locker on the face looking into the centre lane.
    let normal = Vec3::X * -center.x.signum();
    let rack = normal * 3. + Vec3::Y * 1.36;
    let rim = match (center.z < 0., center.x < 0.) {
        (true, true) => CYAN,
        (true, false) => 0xff7127,
        _ => CREAM,
    };
    m.panel(rack, Vec3::new(0.1, 1.3, 2.32), IRON);
    for side in [-1., 1.] {
        let edge = rack + normal * 0.075;
        m.panel(
            edge + Vec3::Z * side * 1.1,
            Vec3::new(0.07, 1.12, 0.04),
            rim | GLOW,
        );
        m.panel(
            edge + Vec3::Y * side * 0.58,
            Vec3::new(0.07, 0.04, 2.23),
            rim | GLOW,
        );
        m.panel(
            rack + normal * 0.13 + Vec3::Z * side * 0.46 - Vec3::Y * 0.12,
            Vec3::new(0.19, 0.11, 0.065),
            COPPER,
        );
        let jamb = normal * 3. + Vec3::Z * side * 1.93;
        // Three banks of breaker switches and their insulated copper leads.
        for k in -1..=1 {
            let p = jamb + Vec3::Z * (k as f32 * 0.145);
            m.tube(p, p + Vec3::Y * 2.52, 0.042, COPPER);
            let strip = p + Vec3::Y * 1.32 + normal * 0.075;
            m.panel(strip, Vec3::new(0.12, 0.84, 0.145), IRON);
            for row in -1..=1 {
                let slot = strip + Vec3::Y * (row as f32 * 0.19) + normal * 0.064;
                m.panel(
                    slot,
                    Vec3::new(0.031, 0.087, 0.081),
                    if k == row { accent | GLOW } else { PAINT },
                );
            }
        }
    }
    for y in -4..=4 {
        m.panel(
            rack + normal * 0.052 + Vec3::Y * (y as f32 * 0.115),
            Vec3::new(0.012, 0.016, 2.),
            PAINT,
        );
    }
    m.panel(Vec3::Y * 2.22, Vec3::new(5.93, 4.44, 4.94), PAINT);
    for y in [0.15, 2.57, 3.31, 4.32] {
        m.panel(Vec3::Y * y, Vec3::new(6., 0.185, 5.), IRON);
    }
    for s in [-1., 1.] {
        for t in [-1., 1.] {
            m.panel(
                Vec3::new(s * 2.85, 2.29, t * 2.39),
                Vec3::new(0.3, 4.58, 0.22),
                IRON,
            );
            m.tube(
                Vec3::new(s * 2.66, 4.42, t * 2.22),
                Vec3::new(s * 2.66, 5.44, t * 2.22),
                0.055,
                STEEL,
            );
            m.panel(
                Vec3::new(s * 2.845, 2.76, t * 2.4),
                Vec3::new(0.332, 0.41, 0.223),
                accent | GLOW,
            );
        }
        let edge = Vec3::Z * s;
        let wall = edge * 2.49;
        for x in [-2.31, -1.43, 1.43, 2.31] {
            let foot = wall + Vec3::new(x, 0.18, 0.);
            m.beam(foot, foot + Vec3::Y * 2.36, 0.052, IRON);
        }
        // Recessed storm shutters. Leave the outer face for perk cabinets.
        if s == -center.z.signum() {
            m.panel(wall + Vec3::Y * 1.32, Vec3::new(2.65, 2.32, 0.08), IRON);
            for i in 0..14 {
                let y = 0.32 + i as f32 * 0.151;
                let c = if i == 1 || i == 11 { COPPER } else { PAINT };
                m.panel(
                    wall + edge * 0.047 + Vec3::Y * y,
                    Vec3::new(2.48, 0.136, 0.024),
                    c,
                );
            }
            for x in [-1.8, 1.8] {
                let port = wall + Vec3::new(x, 1.5, 0.);
                // Armoured lamp feed with a removable junction box beneath
                // the porthole. Mount the conduit proud of the wall ribs.
                let box_face = port - Vec3::Y * 0.86 + edge * 0.06;
                m.panel(box_face, Vec3::new(0.46, 0.52, 0.16), IRON);
                m.panel(box_face + edge * 0.09, Vec3::new(0.39, 0.45, 0.04), PAINT);
                for y in [-0.12, -0.06, 0., 0.06] {
                    m.panel(
                        box_face + edge * 0.12 + Vec3::Y * y,
                        Vec3::new(0.28, 0.025, 0.04),
                        IRON,
                    );
                }
                let feed = box_face + edge * 0.016;
                m.tube(feed + Vec3::Y * 0.26, feed + Vec3::Y * 0.57, 0.038, COPPER);
                let riser = feed + Vec3::X * (x.signum() * 0.68);
                m.tube(feed + Vec3::X * (x.signum() * 0.22), riser, 0.04, COPPER);
                m.tube(riser, riser + Vec3::Y * 1.93, 0.04, COPPER);
                for y in [0., 0.72, 1.66] {
                    m.panel(riser + Vec3::Y * y, Vec3::new(0.15, 0.081, 0.12), IRON);
                }
                m.tube(port, port + edge * 0.045, 0.32, IRON);
                m.hoop(port + edge * 0.068, edge, 0.28, 0.035, COPPER);
                m.tube(
                    port + edge * 0.045,
                    port + edge * 0.059,
                    0.22,
                    0xf18b43 | GLOW,
                );
                m.beam(
                    port + edge * 0.09 - Vec3::Y * 0.24,
                    port + edge * 0.09 + Vec3::Y * 0.24,
                    0.033,
                    IRON,
                );
            }
        } else {
            for x in [-1.92, 1.92] {
                valve(&mut m, wall + Vec3::X * x, edge, x * s * 0.72);
            }
        }
        // Paired exhaust fans on the seaward wall.
        let fan = -normal * 2.99 + edge * 1.03 + Vec3::Y * 1.33;
        m.tube(fan, fan - normal * 0.08, 0.88, IRON);
        m.hoop(fan - normal * 0.11, normal, 0.82, 0.044, STEEL);
        m.tube(fan, fan - normal * 0.21, 0.164, COPPER);
        for i in -2..=2 {
            let x = i as f32 * 0.27;
            let y = (0.82_f32.powi(2) - x * x).sqrt();
            let p = fan - normal * 0.23 + Vec3::Z * x;
            m.beam(p - Vec3::Y * y, p + Vec3::Y * y, 0.032, IRON);
        }
        m.panel(
            edge * 2.53 + Vec3::Y * 3.85,
            Vec3::new(5.78, 0.98, 0.155),
            IRON,
        );
        m.sign(label, edge * 2.632 + Vec3::Y * 3.85, edge, 0.7, accent);
        // Drip cap, faceplate bolts and the two cantilever brackets below
        // the overhanging light shelf.
        m.panel(
            edge * 2.61 + Vec3::Y * 4.37,
            Vec3::new(5.96, 0.074, 0.42),
            PAINT,
        );
        for x in [-2.6, 2.6] {
            let post = wall + Vec3::X * x;
            m.beam(post + Vec3::Y * 2.5, post + Vec3::Y * 3.23, 0.086, IRON);
            m.beam(
                post + Vec3::Y * 2.59,
                post + Vec3::Y * 3.19 + edge * 0.74,
                0.079,
                PAINT,
            );
            for y in [3.46, 4.21] {
                let pin = post + Vec3::Y * y + edge * 0.11;
                m.tube(pin, pin + edge * 0.052, 0.041, STEEL);
            }
        }
        m.panel(
            edge * 2.77 + Vec3::Y * 3.27,
            Vec3::new(6.37, 0.145, 1.),
            COPPER,
        );
        m.panel(
            edge * 3. + Vec3::Y * 3.18,
            Vec3::new(3.88, 0.06, 0.1),
            accent | GLOW,
        );
        for i in -3..=3 {
            let x = i as f32 * 0.746;
            m.panel(
                Vec3::new(x, 2.93, 2.478 * s),
                Vec3::new(0.65, 0.45, 0.025),
                if i % 3 == 0 { IRON } else { 0xf18b43 | GLOW },
            );
            m.panel(
                Vec3::new(x, 2.93, 2.493 * s),
                Vec3::new(0.024, 0.45, 0.014),
                IRON,
            );
        }
        for i in 0..7 {
            m.panel(
                Vec3::new(2.96 * s, 3.43 + 0.12 * i as f32, 0.),
                Vec3::new(0.074, 0.075, 3.95),
                STEEL,
            );
        }
        m.panel(
            Vec3::new(2.96 * s, 2.83, 0.),
            Vec3::new(0.073, 0.13, 4.22),
            accent | GLOW,
        );
        for y in [4.91, 5.37] {
            let p = Vec3::new(2.66 * s, y, 2.22);
            m.beam(p, p - Vec3::Z * 4.44, 0.044, STEEL);
            m.beam(
                Vec3::new(-2.66, y, 2.22 * s),
                Vec3::new(2.66, y, 2.22 * s),
                0.044,
                STEEL,
            );
        }
    }
    if center.z < 0. && center.x < 0. {
        // Upright nacelle with a visible service ladder.
        m.tube(Vec3::Y * 4.42, Vec3::Y * ROTOR.y, 0.39, CREAM);
        m.panel(
            Vec3::Y * ROTOR.y - Vec3::Z * 0.43,
            Vec3::new(1.21, 1.04, 2.23),
            IRON,
        );
        for side in [-1., 1.] {
            let foot = Vec3::new(side * 0.31, 4.44, -0.49);
            m.beam(foot, foot + Vec3::Y * 5.84, 0.066, RED);
            let tip = Vec3::new(side * 0.9, 4.44, -0.65);
            m.beam(tip, Vec3::Y * 8., 0.18, PAINT);
        }
        for step in 0..18 {
            let p = Vec3::new(0., 4.57 + step as f32 * 0.313, -0.49);
            m.beam(p - Vec3::X * 0.31, p + Vec3::X * 0.31, 0.044, IRON);
        }
    } else if center.z > 0. && center.x > 0. {
        // Directional aerials joined by a low hanging curtain of wire pairs.
        for side in [-1., 1.] {
            let base = Vec3::new(1.86 * side, 4.35, 0.);
            m.tube(base, base + Vec3::Y * 7.2, 0.156, PAINT);
            for y in [0.52, 2.41, 4.28, 6.15] {
                let p = base + Vec3::Y * y;
                m.beam(p - Vec3::Z * 1.28, p + Vec3::Z * 1.28, 0.12, COPPER);
                for z in [-1.14, 1.14] {
                    let cap = p + Vec3::Z * z;
                    m.tube(cap, cap + Vec3::Y * 0.24, 0.105, CREAM);
                    if side > 0. {
                        m.wire(cap, cap - Vec3::X * 3.72, 0.54);
                    }
                }
            }
            m.tube(
                base + Vec3::Y * 7.2,
                base + Vec3::Y * 7.66,
                0.145,
                RED | GLOW,
            );
        }
    } else if center.z > 0. {
        for (x, height) in [(-1.32, 3.5), (0., 4.8), (1.32, 3.5)] {
            let p = Vec3::new(x, 4.42, 0.);
            m.tube(p, p + Vec3::Y * height, 0.48, IRON);
            for y in [0.12, 1.1, height - 0.84, height - 0.23] {
                m.tube(p + Vec3::Y * y, p + Vec3::Y * (y + 0.21), 0.52, COPPER);
            }
            m.tube(
                p + Vec3::Y * height,
                p + Vec3::Y * (height + 0.13),
                0.495,
                RED | GLOW,
            );
        }
    } else {
        m.tube(Vec3::Y * 4.42, Vec3::Y * 5.31, 0.45, COPPER);
    }
    props::station(&mut m, center, normal, accent);
    m
}

pub(super) fn mast() -> Model {
    let mut m = Model::default();
    m.panel(Vec3::Y * 2.48, Vec3::new(4.78, 4.96, 4.78), IRON);
    for (y, c) in [
        (0.21, PAINT),
        (2.57, COPPER),
        (3., CREAM),
        (4.54, COPPER),
        (4.91, PAINT),
    ] {
        m.panel(Vec3::Y * y, Vec3::new(5., 0.11, 5.), c);
    }
    for normal in [Vec3::Z, Vec3::X, Vec3::NEG_Z, Vec3::NEG_X] {
        let across = Vec3::Y.cross(normal);
        let face = normal * 2.43;
        m.sign("DEAD AIR", face + Vec3::Y * 3.78, normal, 0.58, RED);
        // Rain-shedding louvres behind the signal tubes. Tilt each blade
        // down towards the deck so its lip picks up the low sky.
        for row in 0..17 {
            m.add(
                Cuboid::new(4.13, 0.023, 0.083).into(),
                normal * 2.407 + Vec3::Y * (0.39 + row as f32 * 0.121),
                Quat::from_rotation_y(normal.x.atan2(normal.z)) * Quat::from_rotation_x(0.56),
                PAINT,
            );
        }
        for y in [0.36, 2.38] {
            let rail = face + normal * 0.042 + Vec3::Y * y;
            m.beam(rail - across * 2.12, rail + across * 2.12, 0.086, IRON);
            for stud in -3..=3 {
                let bolt = rail + across * (stud as f32 * 0.66);
                m.tube(bolt, bolt + normal * 0.072, 0.032, STEEL);
            }
        }
        // A pair of cable drops runs from the sign ballast to either end
        // of the grille. Keep the centre clear for the broadcast console.
        for side in [-1., 1.] {
            let anchor = face + across * (side * 1.89) + Vec3::Y * 2.82;
            let terminal = face + across * (side * 0.84) + Vec3::Y * 2.82;
            for point in [anchor, terminal] {
                m.panel(
                    point,
                    across.abs() * 0.18 + Vec3::Y * 0.26 + normal.abs() * 0.164,
                    PAINT,
                );
                m.tube(point, point + normal * 0.116, 0.046, COPPER);
            }
            let lead = normal * 0.11;
            m.wire(anchor + lead, terminal + lead, 0.22);
            m.wire(anchor + lead, terminal + lead, 0.35);
        }
        for i in -6..=6 {
            let p = face + across * (i as f32 * 0.33);
            m.beam(p + Vec3::Y * 0.3, p + Vec3::Y * 2.41, 0.047, COPPER);
            let length = 0.48 + (i as f32 * PI * 0.43).cos().abs() * 0.79;
            let mid = p + normal * 0.043 + Vec3::Y * 1.4;
            m.beam(
                mid - Vec3::Y * length * 0.5,
                mid + Vec3::Y * length * 0.5,
                0.033,
                RED | GLOW,
            );
        }
        let corner = (normal + across) * 2.28;
        m.tube(corner, corner + Vec3::Y * 5.16, 0.22, COPPER);
        for y in [0.41, 2.61, 4.81] {
            let p = corner + Vec3::Y * y;
            m.tube(p, p + Vec3::Y * 0.135, 0.25, RED | GLOW);
        }
        // Four tapering open lattice faces.
        for i in 0..8 {
            let y = 5. + i as f32 * 2.6;
            let a = 1.52 - i as f32 * 0.16;
            let lower = normal * a + Vec3::Y * y;
            let upper = normal * (a - 0.16) + Vec3::Y * (y + 2.6);
            let paint = if i % 2 == 0 { COPPER } else { CREAM };
            m.beam(lower + across * a, upper + across * (a - 0.16), 0.17, paint);
            m.beam(lower + across * a, lower - across * a, 0.12, paint);
            for side in [-1., 1.] {
                m.beam(
                    lower + across * a * side,
                    upper - across * (a - 0.16) * side,
                    0.077,
                    paint,
                );
            }
        }
    }
    m.tube(Vec3::Y * 4.94, Vec3::Y * 6.7, 1.23, PAINT);
    m.tube(Vec3::Y * 6.7, Vec3::Y * 16.5, 0.43, CYAN | GLOW);
    m.tube(Vec3::Y * 16.5, Vec3::Y * 30., 0.186, STEEL);
    for y in [6., 11.9, 15., 21., 25.8] {
        m.tube(Vec3::Y * y, Vec3::Y * (y + 0.34), (29. - y) * 0.093, IRON);
        m.hoop(
            Vec3::Y * (y + 0.27),
            Vec3::Y,
            (29. - y) * 0.093,
            0.083,
            RED | GLOW,
        );
    }
    m.tube(Vec3::Y * 30., Vec3::Y * 31., 0.15, RED | GLOW);
    props::mast(&mut m);
    m
}

pub(super) fn coil() -> Model {
    let mut m = Model::default();
    for s in [-1., 1.] {
        let axis = Vec3::new(0.52 * s, 1., 0.).normalize();
        m.hoop(Vec3::ZERO, axis, 3.31, 0.104, COPPER);
        m.hoop(Vec3::ZERO, axis, 3.45, 0.041, CYAN | GLOW);
    }
    m.hoop(Vec3::ZERO, Vec3::Y, 3.82, 0.096, CREAM);
    for i in 0..24 {
        let spoke = Quat::from_rotation_y(i as f32 * TAU / 24.) * Vec3::X;
        let p = spoke * 3.82;
        if i % 6 == 0 {
            m.tube(p, spoke * 0.7, 0.14, IRON);
            m.tube(p - Vec3::Y * 0.56, p + Vec3::Y * 0.56, 0.11, RED | GLOW);
        } else {
            m.beam(p, p + spoke * 0.31, 0.079, CYAN | GLOW);
        }
    }
    m
}

pub(super) fn dish() -> Model {
    let mut m = Model::default();
    let aim = Quat::from_rotation_x(0.81);
    let axis = aim * Vec3::Y;
    let base = Vec3::Y * 0.28;
    m.tube(Vec3::ZERO, base, 0.26, IRON);
    m.tube(base, base + axis * 0.3, 0.51, COPPER);
    let focus = base + axis * 1.85;
    for i in 1..=6 {
        let r = i as f32 * 0.32;
        m.hoop(base + axis * (0.27 * r * r), axis, r, 0.046, STEEL);
    }
    for i in 0..16 {
        let spoke = aim * Quat::from_rotation_y(TAU * i as f32 / 16.) * Vec3::X;
        let mid = base + spoke * 0.96 + axis * 0.25;
        let edge = base + spoke * 1.92 + axis;
        m.beam(base, mid, 0.078, CREAM);
        m.beam(mid, edge, 0.078, CREAM);
        if i % 4 == 0 {
            m.beam(edge, focus, 0.056, IRON);
        }
    }
    m.tube(focus - axis * 0.15, focus + axis * 0.2, 0.15, RED | GLOW);
    m
}

// The last supply ship. The waterline cuts through the bow as she pitches,
// leaving one lit bridge and a distress call facing the stern gallery.
pub(super) fn wreck() -> Model {
    let mut m = Model::default();
    let contour = [
        Vec2::new(15., 0.),
        Vec2::new(12., 2.25),
        Vec2::new(7., 3.61),
        Vec2::new(-11., 3.61),
        Vec2::new(-14., 2.28),
        Vec2::new(-14., -2.28),
        Vec2::new(-11., -3.61),
        Vec2::new(7., -3.61),
        Vec2::new(12., -2.25),
    ];
    for (bottom, height, paint) in [
        (-7.5, 5.2, 0x8c271d),
        (-2.3, 2.08, IRON),
        (-0.22, 0.22, CREAM),
    ] {
        let hull = ConvexPolygon::new(contour).expect("convex freighter hull");
        m.add(
            Extrusion::new(hull, height).into(),
            Vec3::Y * (bottom + 0.5 * height),
            Quat::from_rotation_x(-FRAC_PI_2),
            paint,
        );
    }
    for i in 0..contour.len() {
        let edge = |p: Vec2| Vec3::new(p.x, 0.74, -p.y);
        let a = edge(contour[i]);
        let b = edge(contour[(i + 1) % contour.len()]);
        m.beam(a, b, 0.086, STEEL);
        let count = (a.distance(b) / 1.46).ceil() as u32;
        for post in 0..count {
            let p = a.lerp(b, post as f32 / count as f32);
            m.beam(p - Vec3::Y * 0.74, p, 0.065, STEEL);
        }
    }
    m.panel(Vec3::new(-8., 2.23, 0.), Vec3::new(6., 4.46, 5.3), CREAM);
    m.panel(Vec3::new(-7., 4.58, 0.), Vec3::new(6., 0.26, 7.3), IRON);
    m.panel(Vec3::new(-7., 5.95, 0.), Vec3::new(5.46, 2.54, 6.6), PAINT);
    m.panel(Vec3::new(-7., 7.26, 0.), Vec3::new(6.1, 0.24, 7.31), IRON);
    for side in [-1., 1.] {
        let sign = Vec3::new(-8., 2.4, side * 2.7);
        m.panel(sign, Vec3::new(4.52, 1.8, 0.12), IRON);
        m.sign(
            "SOS",
            sign + Vec3::Z * (side * 0.11),
            Vec3::Z * side,
            1.26,
            RED,
        );
        for i in -2..=2 {
            let k = i as f32;
            let paint = if i == 1 { IRON } else { 0xffa52b | GLOW };
            m.panel(
                Vec3::new(-7. + k, 6.29, side * 3.31),
                Vec3::new(0.85, 1.18, 0.12),
                paint,
            );
            m.panel(
                Vec3::new(-7. + side * 2.75, 6.29, k * 1.2),
                Vec3::new(0.12, 1.18, 1.07),
                paint,
            );
        }
        for i in -5..=3 {
            let port = Vec3::new(i as f32 * 1.91, -0.99, side * 3.61);
            m.tube(
                port,
                port + Vec3::Z * (side * 0.13),
                0.235,
                if i % 3 == 1 { GOLD | GLOW } else { PAINT },
            );
        }
        let stack = Vec3::new(-11.85, 0., side * 1.24);
        m.tube(stack, stack + Vec3::Y * 6.4, 0.85, IRON);
        m.tube(stack + Vec3::Y * 4.4, stack + Vec3::Y * 5.59, 0.89, RED);
        let aerial = Vec3::new(-6., 11.91, side * 1.96);
        m.tube(aerial.with_y(7.31), aerial, 0.095, PAINT);
        m.wire(aerial, Vec3::new(9., 6.67, 0.), 2.23);
    }
    // Twist-locked cargo, and one box hanging over a broken stack.
    for (x, z, y, angle, paint) in [
        (-1.9, 1.44, 1.19, 0., 0xa74e28),
        (4., 1.44, 1.19, 0., STEEL),
        (-1.9, -1.44, 1.19, 0., PAINT),
        (4., -1.44, 1.19, 0., 0xae5628),
        (-2., -0.76, 3.57, 0.18, GOLD),
        (3.67, -0.49, 3.57, -0.24, IRON),
    ] {
        let mid = Vec3::new(x, y, z);
        let turn = Quat::from_rotation_y(angle);
        m.add(Cuboid::new(5.7, 2.38, 2.71).into(), mid, turn, paint);
        for rib in -7..=7 {
            m.add(
                Cuboid::new(0.122, 2.33, 2.81).into(),
                mid + turn * Vec3::X * (rib as f32 * 0.39),
                turn,
                IRON,
            );
        }
    }
    let bow = Vec3::new(9., 6.67, 0.);
    m.tube(bow.with_y(0.), bow, 0.127, STEEL);
    m.tube(bow, bow + Vec3::Y * 0.59, 0.19, RED | GLOW);
    m.wire(bow, Vec3::new(14.88, 0.67, 0.), 1.);
    m
}

pub(super) const BOOM: Vec3 = Vec3::new(0., 14.3, 16.5);

pub(super) fn crane() -> Model {
    let mut m = Model::default();
    m.panel(Vec3::ZERO, Vec3::new(8., 1.15, 9.), IRON);
    m.tube(Vec3::Y * 0.5, Vec3::Y * 3.35, 2.31, PAINT);
    m.tube(Vec3::Y * 3.31, Vec3::Y * 4.1, 2.58, GOLD);
    m.panel(Vec3::new(0., 4.7, -1.), Vec3::new(5.85, 1.35, 9.32), IRON);
    let root = Vec3::new(0., 5., 2.54);
    for side in [-1., 1.] {
        for end in [-1., 1.] {
            let pile = Vec3::new(side * 3., 0., end * 3.5);
            m.tube(pile - Vec3::Y * 5., pile, 0.72, IRON);
            m.beam(
                pile - Vec3::Y * 5.,
                pile - Vec3::X * (6. * side),
                0.216,
                PAINT,
            );
            m.beam(
                pile - Vec3::Y * 5.,
                pile - Vec3::Z * (7. * end),
                0.216,
                PAINT,
            );
        }
        let head = Vec3::new(side * 0.87, 12.8, -1.44);
        m.beam(head, Vec3::new(side * 1.86, 5.25, -4.91), 0.32, GOLD);
        m.beam(head, root + Vec3::X * side, 0.32, GOLD);
        m.beam(head, BOOM + Vec3::X * side, 0.092, IRON);
        let offset = Vec3::X * side;
        for i in 0..10 {
            let a = root.lerp(BOOM, i as f32 * 0.1) + offset;
            let b = root.lerp(BOOM, (i + 1) as f32 * 0.1) + offset;
            let up = Vec3::Y * 1.59;
            m.beam(a, b, 0.22, GOLD);
            m.beam(a + up, b + up, 0.22, GOLD);
            m.beam(a, b + up, 0.152, CREAM);
            m.beam(a, a + up, 0.162, GOLD);
            if side > 0. {
                m.beam(a, a - Vec3::X * 2., 0.17, GOLD);
            }
        }
    }
    m.panel(Vec3::new(0., 6.81, -3.67), Vec3::new(5.9, 2.9, 3.43), PAINT);
    m.sign("09", Vec3::new(-3., 6.86, -3.62), Vec3::NEG_X, 1.25, GOLD);
    let cab = Vec3::new(-2.1, 6.74, 1.51);
    m.panel(cab, Vec3::new(2.1, 2.8, 3.15), GOLD);
    for i in -1..=1 {
        m.panel(
            cab + Vec3::new(0., 0.46, i as f32 * 0.95),
            Vec3::new(2.19, 1.45, 0.84),
            0xffae47 | GLOW,
        );
    }
    m.panel(cab + Vec3::Y * 1.41, Vec3::new(2.42, 0.12, 3.42), IRON);
    m.panel(BOOM + Vec3::Y * 0.79, Vec3::new(2.53, 1.91, 1.6), IRON);
    m.tube(
        BOOM + Vec3::Y * 1.72,
        BOOM + Vec3::Y * 2.32,
        0.18,
        RED | GLOW,
    );
    m
}

pub(super) fn sling() -> Model {
    let mut m = Model::default();
    let block = Vec3::NEG_Y * 6.83;
    m.panel(block, Vec3::new(1.09, 0.64, 0.81), GOLD);
    let load = block - Vec3::Y * 3.32;
    m.panel(load, Vec3::new(2.7, 2.52, 5.39), 0xae3a22);
    for i in -7..=7 {
        m.panel(
            load + Vec3::Z * (i as f32 * 0.361),
            Vec3::new(2.78, 2.47, 0.098),
            COPPER,
        );
    }
    for x in [-1., 1.] {
        m.beam(
            Vec3::X * (x * 0.37),
            block + Vec3::X * (x * 0.37),
            0.066,
            IRON,
        );
        for z in [-1., 1.] {
            let corner = load + Vec3::new(x * 1.31, 0., z * 2.64);
            m.beam(block, corner + Vec3::Y * 1.29, 0.082, STEEL);
            m.panel(corner, Vec3::new(0.196, 2.68, 0.192), IRON);
        }
    }
    m
}

// The other offshore relays have gone dark except for their obstruction lights.
pub(super) fn repeater() -> Model {
    let mut m = Model::default();
    for side in [-1., 1.] {
        for z in [-2., 2.] {
            let p = Vec3::new(5. * side, 0., z);
            m.tube(p - Vec3::Y * 5., p, 0.72, IRON);
            m.beam(p - Vec3::Y * 5., p - Vec3::X * 10. * side, 0.28, IRON);
        }
    }
    m.panel(Vec3::ZERO, Vec3::new(15., 1.5, 7.), IRON);
    m.panel(Vec3::new(-3., 2., 0.), Vec3::new(7., 3.5, 5.5), PAINT);
    m.panel(
        Vec3::new(-3., 3., 0.),
        Vec3::new(7.08, 0.41, 5.6),
        GOLD | GLOW,
    );
    let head = Vec3::new(3., 16., 0.);
    for side in [-1., 1.] {
        let p = Vec3::new(3. + side * 2.6, 0., 0.);
        m.beam(p, head, 0.41, IRON);
        if side < 0. {
            continue;
        }
        for i in 1..7 {
            let a = p.lerp(head, i as f32 / 7.);
            let b = Vec3::new(6. - a.x, a.y, a.z);
            m.beam(a, b, 0.29, IRON);
        }
    }
    m.wire(Vec3::new(-5., 3.6, 0.), head, 3.);
    m.tube(head, head + Vec3::Y * 3., 0.15, IRON);
    m.tube(head + Vec3::Y * 3., head + Vec3::Y * 3.62, 0.29, RED | GLOW);
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn complete_set_has_finite_geometry_and_valid_indices() {
        let models = [
            deck(),
            mast(),
            coil(),
            cargo(),
            dish(),
            repeater(),
            fan(),
            turbine(),
            wreck(),
            crane(),
            sling(),
        ]
        .into_iter()
        .chain(super::super::super::BUILDINGS.into_iter().map(station));
        for model in models {
            let mesh = model.build();
            assert!(
                mesh.indices()
                    .unwrap()
                    .iter()
                    .all(|i| i < mesh.count_vertices())
            );
            for attribute in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
                let Some(VertexAttributeValues::Float32x3(data)) = mesh.attribute(attribute) else {
                    panic!("missing positions or normals")
                };
                assert!(data.iter().flatten().all(|v| v.is_finite()));
            }
            assert!(mesh.contains_attribute(Mesh::ATTRIBUTE_COLOR));
        }
    }
}
