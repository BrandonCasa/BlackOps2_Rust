//! Enamelled steel, copper and fluorescent tube assemblies. Each station
//! is one mesh, including its lamps, stencil lettering and pipe fittings.
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const GLOW: u32 = 0x1000000;
const IRON: u32 = 0x1c292e;
const PAINT: u32 = 0x405563;
const STEEL: u32 = 0x90a7a7;
const COPPER: u32 = 0xb0653c;
const CREAM: u32 = 0xe2d6af;
const RED: u32 = 0xff401e;
const GOLD: u32 = 0xffb731;
const CYAN: u32 = 0x2cffe6;

fn color(c: u32) -> Color {
    Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

#[derive(Default)]
pub(super) struct Model(Option<Mesh>);

impl Model {
    pub(super) fn build(self) -> Mesh {
        let mut mesh = self.0.expect("non-empty rig");
        mesh.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
        mesh
    }

    fn add(&mut self, mut piece: Mesh, position: Vec3, rotation: Quat, paint: u32) {
        piece.transform_by(Transform::from_translation(position).with_rotation(rotation));
        let mut tint = color(paint).to_linear().to_f32_array();
        tint[3] = if paint & GLOW != 0 { 0. } else { 1. };
        piece.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![tint; piece.count_vertices()]);
        if let Some(mesh) = &mut self.0 {
            mesh.merge(&piece).expect("indexed rig primitives");
        } else {
            self.0 = Some(piece);
        }
    }

    fn panel(&mut self, center: Vec3, size: Vec3, paint: u32) {
        self.add(
            Cuboid::from_size(size).into(),
            center,
            Quat::IDENTITY,
            paint,
        );
    }

    fn beam(&mut self, a: Vec3, b: Vec3, width: f32, paint: u32) {
        self.add(
            Cuboid::new(width, a.distance(b) + width * 0.4, width).into(),
            (a + b) * 0.5,
            Quat::from_rotation_arc(Vec3::Y, (b - a).normalize()),
            paint,
        );
    }

    fn tube(&mut self, a: Vec3, b: Vec3, radius: f32, paint: u32) {
        self.add(
            Cylinder::new(radius, a.distance(b))
                .mesh()
                .resolution(if radius > 0.4 { 32 } else { 12 })
                .build(),
            (a + b) * 0.5,
            Quat::from_rotation_arc(Vec3::Y, (b - a).normalize()),
            paint,
        );
    }

    fn hoop(&mut self, center: Vec3, axis: Vec3, radius: f32, width: f32, paint: u32) {
        self.add(
            Torus::new(radius - width, radius + width)
                .mesh()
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
    fn sign(&mut self, text: &str, center: Vec3, normal: Vec3, height: f32, ink: u32) {
        let width = Vec3::Y.cross(normal);
        let pitch = height * 0.86;
        for (i, letter) in text.chars().enumerate() {
            let glyph = match letter {
                'A' => "C31 15E 68",
                'B' => "C01576 67BDC",
                'C' => "210CE",
                'D' => "C015BDC",
                'E' => "20CE 68",
                'I' => "02 1D CE",
                'K' => "0C 26E",
                'L' => "0CE",
                'N' => "C0E2",
                'O' => "02EC0",
                'P' => "C0286",
                'R' => "C0286 7E",
                'S' => "2068EC",
                'T' => "02 1D",
                'U' => "0CE2",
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
    m.panel(Vec3::NEG_Y * 0.38, Vec3::new(48., 0.76, 40.), PAINT);
    for (normal, span, offset) in [
        (Vec3::X, 20, 24.),
        (Vec3::NEG_X, 20, 24.),
        (Vec3::Z, 24, 20.),
        (Vec3::NEG_Z, 24, 20.),
    ] {
        let along = Vec3::Y.cross(normal);
        let edge = normal * (offset - 0.08);
        let half = along * span as f32;
        for (y, width, c) in [
            (0.12, 0.24, IRON),
            (0.59, 0.052, STEEL),
            (1.08, 0.084, GOLD),
        ] {
            let p = edge + Vec3::Y * y;
            m.beam(p - half, p + half, width, c);
        }
        m.panel(
            edge - normal * 0.52,
            half.abs() * 2. + normal.abs() * 0.075 + Vec3::Y * 0.015,
            GOLD,
        );
        for i in -span / 2..span / 2 {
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
                    Quat::from_rotation_y(FRAC_PI_2 * normal.x.abs() + sign * 0.54),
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
        }
        // Paired exhaust fans on the seaward wall.
        let fan = -normal * 2.99 + edge * 1.03 + Vec3::Y * 1.33;
        m.tube(fan, fan - normal * 0.08, 0.88, IRON);
        m.hoop(fan - normal * 0.11, normal, 0.82, 0.044, STEEL);
        for j in 0..8 {
            let axis = Quat::from_axis_angle(normal, TAU * j as f32 / 8.);
            let blade = fan - normal * 0.112;
            m.beam(
                blade + axis * Vec3::Z * 0.14,
                blade + axis * Vec3::Y * 0.71,
                0.128,
                PAINT,
            );
        }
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
            m.beam(p, p - Vec3::X * 5.32 * s, 0.044, STEEL);
        }
    }
    if center.z > 0. {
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
        let models = [deck(), mast(), coil(), cargo(), dish(), repeater()]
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
