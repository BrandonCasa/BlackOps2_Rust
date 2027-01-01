//! The abandoned station. Keep the lanes open by hanging the larger props
//! from roof beams or the davits outside the guard rails.
use super::*;

const MAROON: u32 = 0x74201f;
const TAR: u32 = 0x14161c;
const AMBER: u32 = 0xff9f35;
const BRASS: u32 = 0xc6873c | Model::METAL;

// The wayfinding boards face the bow and stern. Keep the reverse sides
// dark so the cross-deck view never shows two sets of directions.
fn marquee(m: &mut Model, side: f32, end: f32) {
    let (text, tint) = if side < 0. {
        ("THEATRE", AMBER)
    } else {
        ("WARD", CYAN)
    };
    let out = Vec3::X * side;
    let board = Vec3::new(5.82 * side, 4.29, 6.83 * end);
    let arm = board + Vec3::Y * 1.21;
    m.beam(arm - out * 2.3, arm + out * 2.6, 0.135, IRON);
    m.beam(
        arm - out * 1.85,
        arm + out * 2.52 + Vec3::Y * 1.04,
        0.083,
        BRASS,
    );
    m.beam(
        arm + out * 2.52 - Vec3::Y * 0.37,
        arm + out * 2.52 + Vec3::Y * 1.17,
        0.13,
        COPPER,
    );
    m.panel(board, Vec3::new(4.21, 1., 0.12), TAR);
    for s in [-1., 1.] {
        let hinge = board + Vec3::X * s * 1.82;
        m.tube(hinge, hinge + Vec3::Y * 1.26, 0.06, STEEL);
        m.panel(
            board + Vec3::Y * s * 0.52,
            Vec3::new(4.42, 0.1, 0.22),
            BRASS,
        );
        m.panel(board + Vec3::X * s * 2.12, Vec3::new(0.09, 1., 0.18), BRASS);
        let face = Vec3::Z * s;
        let p = board + face * 0.094;
        if s != end {
            // Sound baffles, with a single pilot light at the outboard end.
            for i in -6..=6 {
                let fin = p + Vec3::X * (i as f32 * 0.258);
                m.beam(fin - Vec3::Y * 0.286, fin + Vec3::Y * 0.286, 0.071, PAINT);
            }
            m.panel(p + out * 1.9, Vec3::new(0.084, 0.58, 0.05), tint | GLOW);
            continue;
        }
        m.sign(
            text,
            p - out * 0.47,
            face,
            if side < 0. { 0.5 } else { 0.66 },
            tint,
        );
        let tip = p + out * 1.81;
        m.beam(tip, tip - out * 0.77, 0.071, tint | GLOW);
        for dy in [-0.3, 0.3] {
            m.beam(tip, tip - out * 0.33 + Vec3::Y * dy, 0.074, tint | GLOW);
        }
    }
}

// Salvaged navigation lanterns and faded signal pennants on the same rope.
fn bunting(m: &mut Model, a: Vec3, b: Vec3, sag: f32) {
    m.wire(a, b, sag);
    let width = (b - a).with_y(0.).normalize();
    let yaw = Quat::from_rotation_y((-width.z).atan2(width.x));
    for i in 1..12 {
        let t = i as f32 / 12.;
        let root = a.lerp(b, t) - Vec3::Y * (4. * t * (1. - t) * sag);
        if i % 2 == 0 {
            let cloth = Triangle2d::new(
                Vec2::new(-0.26, 0.),
                Vec2::new(0.15, -0.52 - 0.13 * (i as f32).sin()),
                Vec2::new(0.26, 0.),
            );
            let paint = [CREAM, RED, 0x28678c, GOLD, MAROON][i / 2 - 1];
            m.add(
                Extrusion::new(cloth, 0.012).into(),
                root,
                yaw * Quat::from_rotation_x(0.38),
                paint,
            );
        } else {
            let bulb = root - Vec3::Y * 0.19;
            m.tube(root, bulb, 0.038, IRON);
            m.tube(bulb, bulb + Vec3::Y * 0.061, 0.112, BRASS);
            m.tube(
                bulb,
                bulb - Vec3::Y * 0.158,
                0.079,
                if i == 7 { TAR } else { AMBER | GLOW },
            );
            m.tube(bulb - Vec3::Y * 0.158, bulb - Vec3::Y * 0.201, 0.092, IRON);
        }
    }
}

fn davit(m: &mut Model, anchor: Vec3, outward: Vec3) {
    let foot = anchor.with_y(-0.64);
    let yard = anchor + outward * 2.8;
    m.panel(foot - outward * 0.21, Vec3::new(0.72, 0.36, 1.13), IRON);
    m.beam(foot - outward * 0.52, foot + Vec3::Y * 0.8, 0.156, COPPER);
    m.beam(foot, anchor + Vec3::Y * 0.45, 0.23, PAINT);
    m.beam(anchor, yard, 0.22, COPPER);
    m.beam(anchor - Vec3::Y * 2.21, yard, 0.16, GOLD);
    for h in [0.11, 1., 3.2, 5.13] {
        m.panel(foot + Vec3::Y * h, Vec3::new(0.39, 0.18, 0.39), BRASS);
    }
    let pulley = yard - Vec3::Y * 0.16;
    m.tube(pulley - Vec3::X * 0.09, pulley + Vec3::X * 0.09, 0.32, IRON);
    m.hoop(pulley, Vec3::X, 0.32, 0.04, STEEL);
    m.beam(
        pulley + outward * 0.32,
        yard.with_y(1.1) + outward * 0.32,
        0.046,
        IRON,
    );
    let lens = anchor + Vec3::Y * 0.57;
    m.tube(
        lens - Vec3::Y * 0.15,
        lens + Vec3::Y * 0.16,
        0.14,
        RED | GLOW,
    );
    m.tube(lens + Vec3::Y * 0.16, lens + Vec3::Y * 0.23, 0.186, IRON);
}

// Empty enclosed rescue capsules hang in their davits, out of reach.
fn lifeboat(m: &mut Model, side: f32, end: f32) {
    let direction = Vec3::Z * end;
    let center = Vec3::new(side * 11., 0.24, end * 23.52);
    for dx in [-2.64, 2.64] {
        let hook = Vec3::new(center.x + dx, 6.36, end * 20.4);
        davit(m, hook, direction);
        let roof = hook.with_y(1.7) + direction * 3.12;
        for z in [-0.59, 0.59] {
            m.beam(roof, roof - Vec3::Y * 0.61 + Vec3::Z * z, 0.056, TAR);
        }
    }
    // The faceted keel and canopy are clipped at the bow and transom.
    for (length, height, half, y, finish) in [
        (4.1, 0.9, 1.22, -0.53, MAROON),
        (4.26, 0.22, 1.39, 0., IRON),
        (4.18, 0.55, 1.31, 0.365, 0xe05c18),
        (3.36, 0.47, 0.95, 0.87, 0xd35f21),
        (2.93, 0.25, 0.74, 1.2, CREAM),
    ] {
        let edge = length - 0.86;
        let end_width = half * 0.44;
        let hull = ConvexPolygon::new([
            Vec2::new(length, end_width),
            Vec2::new(edge, half),
            Vec2::new(-edge, half),
            Vec2::new(-length, end_width),
            Vec2::new(-length, -end_width),
            Vec2::new(-edge, -half),
            Vec2::new(edge, -half),
            Vec2::new(length, -end_width),
        ])
        .expect("chamfered hull");
        m.add(
            Extrusion::new(hull, height).into(),
            center + Vec3::Y * y,
            Quat::from_rotation_x(-FRAC_PI_2),
            finish,
        );
    }
    for i in -3..=3 {
        let port = center + Vec3::new(i as f32 * 0.72, 0.86, -end * 0.964);
        m.panel(
            port,
            Vec3::new(0.55, 0.34, 0.052),
            if i == 1 { AMBER | GLOW } else { TAR },
        );
    }
    let beacon = center + Vec3::Y * 1.33;
    m.tube(beacon, beacon + Vec3::Y * 0.18, 0.13, IRON);
    m.tube(
        beacon + Vec3::Y * 0.18,
        beacon + Vec3::Y * 0.41,
        0.095,
        GOLD | GLOW,
    );
    m.sign(
        "09",
        center + Vec3::new(0., 0.36, -end * 1.35),
        -direction,
        0.36,
        CREAM,
    );
}

// A dropped sheaf of logs. Different offsets and headings break up
// repetition between the four service alleys.
fn logbook(m: &mut Model, p: Vec3, angle: f32) {
    for i in 0..6 {
        let n = i as f32;
        let rot = Quat::from_rotation_y(n * 1.24 + angle);
        let page = p + rot * Vec3::X * (0.047 + 0.218 * n) + Vec3::Y * (0.007 + 0.003 * n);
        m.add(
            Cuboid::new(0.31, 0.002, 0.42).into(),
            page,
            rot,
            if i == 2 { BRASS } else { 0xb8ae91 },
        );
        for (z, w) in [(-0.12, 0.136), (-0.05, 0.22), (0., 0.19), (0.05, 0.22)] {
            m.add(
                Cuboid::new(w, 0.002, 0.022).into(),
                page + rot * Vec3::new(-0.108 + w * 0.5, 0.002, z),
                rot,
                if z < -0.1 { MAROON } else { PAINT },
            );
        }
    }
}

fn trail(m: &mut Model, start: Vec3, angle: f32) {
    let direction = Quat::from_rotation_y(angle);
    for i in 0..11 {
        let n = i as f32;
        let side = if i % 2 == 0 { 1. } else { -1. };
        let step =
            start + direction * Vec3::new(0.145 * side + (0.63 * n).sin() * 0.23, 0.008, -n * 0.52);
        let rot = direction * Quat::from_rotation_y(-0.21 * side + 0.24 * n.sin());
        for (z, length) in [(0.12, 0.087), (-0.051, 0.175)] {
            m.add(
                Cuboid::new(0.136, 0.003, length).into(),
                step + rot * Vec3::Z * z,
                rot,
                MAROON,
            );
        }
        for s in 1..4 {
            let t = s as f32 * (n + 0.66);
            let drop = step + Vec3::new(0.33 * t.sin(), -0.002, 0.22 * t.cos());
            m.tube(
                drop,
                drop + Vec3::Y * 0.002,
                0.029 + 0.014 * (3. * t).sin(),
                0x651412,
            );
        }
    }
}

// The brass compass is inlaid in the spawn lane. Its long needle points
// directly at the transmitter and sits below the live broadcast circle.
fn compass(m: &mut Model) {
    let base = Vec3::new(0., 0., 8.37);
    m.tube(base, base + Vec3::Y * 0.006, 1.52, IRON);
    m.tube(base, base + Vec3::Y * 0.009, 1.42, BRASS);
    m.tube(base, base + Vec3::Y * 0.012, 1.354, TAR);
    for i in 0..48 {
        let rot = Quat::from_rotation_y(i as f32 * TAU / 48.);
        let major = i % 6 == 0;
        let width = if major { 0.104 } else { 0.044 };
        m.add(
            Cuboid::new(width, 0.002, if major { 0.24 } else { 0.096 }).into(),
            base + rot * Vec3::new(0., 0.015, 1.214),
            rot,
            if major { GOLD } else { STEEL },
        );
        if !major {
            continue;
        }
        let height = if i % 12 == 0 { 1.04 } else { 0.732 };
        for (side, paint) in [
            (-1., if i == 0 { RED } else { CREAM }),
            (1., if i == 0 { MAROON } else { BRASS }),
        ] {
            let triangle = Triangle2d::new(
                Vec2::ZERO,
                Vec2::new(0., height),
                Vec2::new(0.166 * side, 0.213),
            );
            m.add(
                Extrusion::new(triangle, 0.003).into(),
                base + Vec3::Y * 0.017,
                rot * Quat::from_rotation_x(-FRAC_PI_2),
                paint,
            );
        }
    }
    for (radius, y, paint) in [
        (0.211, 0.02, BRASS),
        (0.17, 0.023, TAR),
        (0.091, 0.026, AMBER),
    ] {
        m.tube(base, base + Vec3::Y * y, radius, paint);
    }
}

pub(super) fn deck(m: &mut Model) {
    compass(m);
    for side in [-1., 1.] {
        for end in [-1., 1.] {
            marquee(m, side, end);
            lifeboat(m, side, end);
            for corner in [-1., 1.] {
                let near = Vec3::new(11. * side + corner * 2.66, 5.36, 11.22 * end);
                let far = Vec3::new(11. * side + corner * 2.64, 6.36, 20.4 * end);
                // Leave headroom over the 3 m stern gallery.
                let lift = if end > 0. { 1.35 } else { 0. };
                let post = near + Vec3::Y * (0.33 + lift);
                if end > 0. {
                    m.beam(far, far + Vec3::Y * lift, 0.14, PAINT);
                }
                m.beam(near, post, 0.073, STEEL);
                bunting(m, post, far + Vec3::Y * lift, 0.86);
            }
            // Drop lights on the inner roof cables, high above the crossing.
            bunting(
                m,
                Vec3::new(13.66 * side, 5.37, 6.78 * end),
                Vec3::new(8.34 * side, 6.29, 6.78 * end),
                0.4,
            );
            logbook(m, Vec3::new(4.14 * side, 0., 11.13 * end), side * end);
            logbook(m, Vec3::new(21.7 * side, 0., 6.23 * end), side * 1.24 + end);
            // Painted boarding lanes split around the freight containers.
            for z in [2.41, 2.77] {
                m.panel(
                    Vec3::new(16.1 * side, 0.004, z * end),
                    Vec3::new(15.74, 0.006, 0.093),
                    if side < 0. { BRASS } else { 0x2ca797 },
                );
            }
            for i in 0..7 {
                let tip = Vec3::new(side * (9. + i as f32 * 2.29), 0.008, 3.16 * end);
                for h in [-1., 1.] {
                    let rot = Quat::from_rotation_y(h * 0.78);
                    m.add(
                        Cuboid::new(0.37, 0.008, 0.074).into(),
                        tip + Vec3::new(-side * 0.12, 0., h * side * 0.12),
                        rot,
                        CREAM,
                    );
                }
            }
        }
    }
    for (x, z, angle) in [
        (-4.2, 8., -0.47),
        (1.4, 10.5, -0.31),
        (-8., -13., 1.1),
        (21., -14., -2.14),
        (14., 5.4, -1.52),
        (-22., 3.63, -1.63),
    ] {
        trail(m, Vec3::new(x, 0., z), angle);
    }
}

pub(super) fn cargo(m: &mut Model) {
    // Gloved hand smears, a scratched warning plate and crossed chains
    // on the sealed end of each specimen container.
    for side in [-1., 1.] {
        let face = Vec3::X * side;
        let along = Vec3::Y.cross(face);
        let door = face * 1.455;
        m.panel(door + Vec3::Y * 0.81, Vec3::new(0.013, 1.37, 1.67), PAINT);
        for end in [-1., 1.] {
            let p = door + along * end * 0.68 + face * 0.015;
            m.beam(p + Vec3::Y * 0.17, p + Vec3::Y * 1.46, 0.058, BRASS);
            for y in [0.29, 1.38] {
                m.panel(p + Vec3::Y * y, Vec3::new(0.065, 0.091, 0.21), IRON);
            }
            let top = p + Vec3::Y * 1.1;
            let bottom = p - along * end * 1.36 + Vec3::Y * 0.44;
            m.beam(top, bottom, 0.049, TAR);
            for i in 0..12 {
                let link = top.lerp(bottom, (i as f32 + 0.4) / 12.);
                m.beam(link - face * 0.041, link + face * 0.041, 0.043, STEEL);
            }
        }
        let lock = door + face * 0.036 + Vec3::Y * 0.79;
        m.hoop(lock + Vec3::Y * 0.054, face, 0.081, 0.018, IRON);
        m.panel(lock, Vec3::new(0.068, 0.133, 0.19), GOLD);
        m.panel(lock + face * 0.036, Vec3::new(0.007, 0.066, 0.038), TAR);
        let palm = door + face * 0.013 + along * 0.35 + Vec3::Y * 1.02;
        m.tube(palm, palm + face * 0.008, 0.087, MAROON);
        for digit in -2..=2 {
            let x = digit as f32;
            m.beam(
                palm + along * 0.031 * x,
                palm + along * 0.064 * x + Vec3::Y * (0.246 - x * x * 0.026),
                0.024,
                MAROON,
            );
        }
        for i in 1..4 {
            let p = palm + along * (0.031 * i as f32 - 0.061);
            m.beam(p, p - Vec3::Y * (0.14 + 0.086 * i as f32), 0.012, MAROON);
        }
        let hazard = Vec3::new(0.84 * side, 0.72, 1.01 * side);
        m.add(
            Cuboid::new(0.53, 0.53, 0.024).into(),
            hazard,
            Quat::from_rotation_z(PI * 0.25),
            GOLD,
        );
        let center = hazard + Vec3::Z * side * 0.015;
        m.tube(center, center + Vec3::Z * side * 0.013, 0.042, TAR);
        for k in 0..3 {
            let dir = Quat::from_rotation_z(k as f32 * TAU / 3.) * Vec3::Y;
            m.beam(center + dir * 0.114, center + dir * 0.182, 0.113, TAR);
        }
    }
}

// A lip and a recessed black throat make each dispatch horn read when
// viewed both head-on and edge-on from the surrounding gallery.
fn horn(m: &mut Model, base: Vec3, heading: Vec3) {
    let heading = heading.normalize();
    for (start, end, r, paint) in [
        (0., 0.35, 0.147, IRON),
        (0.35, 0.56, 0.19, BRASS),
        (0.56, 0.74, 0.246, CREAM),
        (0.74, 0.86, 0.335, CREAM),
        (0.86, 0.97, 0.41, COPPER),
        (0.97, 1.08, 0.47, CREAM),
        (1.08, 1.12, 0.428, TAR),
        (1.12, 1.145, 0.162, IRON),
    ] {
        m.tube(base + heading * start, base + heading * end, r, paint);
    }
    m.hoop(base + heading * 1.09, heading, 0.465, 0.039, BRASS);
}

pub(super) fn mast(m: &mut Model) {
    // Amber outline, stacked Deco fins, and two ranks of loudspeakers.
    for face in [Vec3::X, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z] {
        let across = Vec3::Y.cross(face);
        let root = face * 2.428 + Vec3::Y * 3.765;
        for end in [-1., 1.] {
            let trim = root + Vec3::Y * 0.496 * end;
            m.beam(trim - across * 2.21, trim + across * 2.21, 0.047, BRASS);
            let start = face * 1.52 + across * 1.28 * end + Vec3::Y * 5.01;
            m.beam(start, start + Vec3::Y * 0.79, 0.15, IRON);
            horn(
                m,
                start + Vec3::Y * 0.77,
                face + across * end * 0.23 - Vec3::Y * 0.16,
            );
        }
        let corner = (face + across) * 2.28;
        for i in -2..=2 {
            let fin = corner + (face + across) * 0.161 + (face - across) * i as f32 * 0.083;
            let height = 5.66 - (i as f32).abs() * 0.27;
            m.beam(
                fin.with_y(2.72),
                fin.with_y(height),
                0.095,
                if i % 2 == 0 { BRASS } else { RED | GLOW },
            );
            m.beam(fin.with_y(height), fin.with_y(height + 0.17), 0.104, CREAM);
        }
        for row in 0..3 {
            let balcony = face * (1.46 - row as f32 * 0.29) + Vec3::Y * (12.38 + row as f32 * 4.97);
            let span = 1.12 - row as f32 * 0.28;
            m.beam(
                balcony - across * span,
                balcony + across * span,
                0.17,
                STEEL,
            );
            m.beam(
                balcony - across * span + Vec3::Y,
                balcony + across * span + Vec3::Y,
                0.057,
                COPPER,
            );
            for post in -2..=2 {
                let rail = balcony + across * post as f32 * span * 0.5;
                m.beam(rail, rail + Vec3::Y, 0.04, IRON);
            }
            let lamp = balcony + Vec3::Y * 1.16;
            m.tube(
                lamp - Vec3::Y * 0.16,
                lamp + Vec3::Y * 0.15,
                0.083,
                RED | GLOW,
            );
        }
    }
    for y in [6.56, 14.26, 20.18] {
        for step in 0..4 {
            m.hoop(
                Vec3::Y * (y + step as f32 * 0.153),
                Vec3::Y,
                if y < 10. { 1.37 } else { 0.86 },
                0.044,
                if step == 1 { CYAN | GLOW } else { COPPER },
            );
        }
    }
}

fn cylinder(m: &mut Model, foot: Vec3, paint: u32) {
    for (start, end, r, tint) in [
        (0., 0.09, 0.249, TAR),
        (0.09, 1.29, 0.235, paint),
        (1.29, 1.39, 0.198, paint),
        (1.39, 1.43, 0.143, STEEL),
        (1.43, 1.56, 0.061, BRASS),
    ] {
        m.tube(foot + Vec3::Y * start, foot + Vec3::Y * end, r, tint);
    }
    for y in [0.81, 1.08] {
        m.tube(
            foot + Vec3::Y * y,
            foot + Vec3::Y * (y + 0.096),
            0.239,
            CREAM,
        );
    }
    m.hoop(foot + Vec3::Y * 1.555, Vec3::Y, 0.13, 0.025, RED);
    m.beam(
        foot + Vec3::Y * 1.555 - Vec3::X * 0.13,
        foot + Vec3::Y * 1.555 + Vec3::X * 0.13,
        0.031,
        STEEL,
    );
}

fn battery(m: &mut Model, foot: Vec3, trim: u32) {
    m.panel(foot + Vec3::Y * 0.43, Vec3::new(0.92, 0.86, 0.77), IRON);
    m.panel(foot + Vec3::Y * 0.83, Vec3::new(1.08, 0.137, 0.85), trim);
    for i in -3..=3 {
        m.panel(
            foot + Vec3::new(i as f32 * 0.128, 0.42, 0.),
            Vec3::new(0.04, 0.67, 0.87),
            STEEL,
        );
    }
    for sign in [-1., 1.] {
        let terminal = foot + Vec3::new(0.32 * sign, 0.89, 0.);
        m.tube(terminal, terminal + Vec3::Y * 0.26, 0.062, BRASS);
        for y in [0.039, 0.121, 0.204] {
            m.tube(
                terminal + Vec3::Y * y,
                terminal + Vec3::Y * (y + 0.034),
                0.125,
                CREAM,
            );
        }
    }
}

fn anchor(m: &mut Model, p: Vec3) {
    let end = p - Vec3::Y * 1.74;
    m.hoop(p, Vec3::X, 0.234, 0.068, STEEL);
    m.beam(p - Vec3::Y * 0.21, end, 0.153, IRON);
    m.beam(
        p - Vec3::Y * 0.54 - Vec3::Z * 0.61,
        p - Vec3::Y * 0.54 + Vec3::Z * 0.61,
        0.143,
        BRASS,
    );
    for side in [-1., 1.] {
        let elbow = end + Vec3::Z * 0.57 * side + Vec3::Y * 0.21;
        let point = elbow + Vec3::Z * side * 0.27 + Vec3::Y * 0.44;
        m.beam(end, elbow, 0.134, IRON);
        m.beam(elbow, point, 0.14, IRON);
        m.beam(
            point,
            point - Vec3::Z * side * 0.28 - Vec3::Y * 0.13,
            0.087,
            STEEL,
        );
        m.beam(
            point,
            point + Vec3::Z * side * 0.07 - Vec3::Y * 0.26,
            0.087,
            STEEL,
        );
    }
}

// Carbon microphone on the old radio booth. The entire grille is visible
// from the spawn point and the opposite stairs.
fn microphone(m: &mut Model, base: Vec3) {
    let center = base + Vec3::Y * 1.7;
    m.tube(base, center - Vec3::Y * 0.81, 0.14, COPPER);
    m.tube(base, base + Vec3::Y * 0.17, 0.53, TAR);
    m.hoop(center, Vec3::X, 1.12, 0.069, BRASS);
    m.hoop(center, Vec3::X, 1.23, 0.037, AMBER | GLOW);
    m.panel(center, Vec3::new(0.6, 1.33, 0.81), TAR);
    for side in [-1., 1.] {
        let cap = center + Vec3::Y * 0.66 * side;
        m.tube(cap - Vec3::X * 0.295, cap + Vec3::X * 0.296, 0.401, TAR);
        m.tube(
            center + Vec3::Z * 0.401 * side,
            center + Vec3::Z * 1.17 * side,
            0.105,
            COPPER,
        );
        for i in -4..=4 {
            let bar = center + Vec3::new(0.306 * side, i as f32 * 0.173, 0.);
            m.panel(bar, Vec3::new(0.072, 0.077, 0.72), CREAM);
        }
    }
    m.panel(center, Vec3::new(0.74, 1.68, 0.078), BRASS);
}

pub(super) fn station(m: &mut Model, center: Vec3, normal: Vec3, accent: u32) {
    let roof = Vec3::Y * 4.44;
    // Emergency timber braces across the storm shutter. Keep this detail
    // on the inner face, opposite the working perk cabinet.
    let inward = Vec3::NEG_Z * center.z.signum();
    let shutter = inward * 2.578;
    for (y, angle, paint) in [
        (0.69, -0.128, 0x7f4829),
        (1.36, 0.235, 0xb7783b),
        (1.95, -0.104, 0x966340),
    ] {
        let plank = shutter + Vec3::Y * y;
        let tilt = Quat::from_rotation_z(center.x.signum() * angle);
        m.add(Cuboid::new(2.946, 0.172, 0.057).into(), plank, tilt, paint);
        for end in [-1., 1.] {
            let bolt = plank + tilt * Vec3::X * 1.342 * end;
            m.tube(bolt, bolt + inward * 0.042, 0.032, IRON);
        }
    }
    let tilt = Quat::from_rotation_z(center.x.signum() * 0.235);
    for i in -1..=1 {
        let cut = shutter + Vec3::Y * 1.36 + tilt * Vec3::X * (i as f32 * 0.15) + inward * 0.024;
        let scrape = tilt * Vec3::new(0.095, 0.073, 0.);
        m.beam(cut + scrape, cut - scrape, 0.028, MAROON);
    }
    // Standby power and gas racks are against the rails, clear of the
    // moving blades, dish and the wire curtain above the booth.
    for end in [-1., 1.] {
        battery(m, roof - normal * 1.77 + Vec3::Z * end * 1.69, accent);
        for i in 0..3 {
            let foot = roof + normal * (1.92 - 0.54 * i as f32) + Vec3::Z * end * 1.74;
            cylinder(m, foot, if i == 1 { MAROON } else { 0x21606a });
        }
        for lamp in [-1., 1.] {
            let fixture = Vec3::new(2.33 * lamp, 3.18, 2.95 * end);
            m.tube(fixture, fixture - Vec3::Y * 0.17, 0.107, IRON);
            m.tube(
                fixture - Vec3::Y * 0.17,
                fixture - Vec3::Y * 0.26,
                0.166,
                AMBER | GLOW,
            );
            m.tube(
                fixture - Vec3::Y * 0.26,
                fixture - Vec3::Y * 0.29,
                0.18,
                TAR,
            );
        }
    }
    let face = normal * 3.06 + Vec3::Y * 3.78;
    let (label, tint) = match (center.x < 0., center.z < 0.) {
        (true, true) => ("RELAY", CYAN),
        (false, true) => ("SIREN", AMBER),
        (true, false) => ("M14", GOLD),
        (false, false) => ("MP40", CREAM),
    };
    m.panel(face, Vec3::new(0.106, 0.94, 3.81), TAR);
    m.sign(label, face + normal * 0.086, normal, 0.53, tint);
    for end in [-1., 1.] {
        m.panel(
            face + Vec3::Y * end * 0.49,
            Vec3::new(0.18, 0.072, 3.97),
            BRASS,
        );
        let drop = face + Vec3::Z * end * 1.62;
        m.beam(
            drop + Vec3::Y * 0.32,
            drop - Vec3::Y * 0.32,
            0.12,
            tint | GLOW,
        );
    }
    if center.z > 0. {
        if center.x > 0. {
            microphone(m, roof + normal * 2.29);
        } else {
            let davit = roof + normal * 2.21;
            let hook = davit + Vec3::Y * 3.1;
            m.beam(davit, hook, 0.182, PAINT);
            m.beam(hook, hook + normal * 2.24, 0.153, COPPER);
            m.beam(hook - Vec3::Y * 0.97, hook + normal * 1.54, 0.122, STEEL);
            let pulley = hook + normal * 1.96;
            m.tube(
                pulley - Vec3::Z * 0.106,
                pulley + Vec3::Z * 0.106,
                0.3,
                GOLD,
            );
            m.beam(pulley, pulley - Vec3::Y * 0.93, 0.09, TAR);
            anchor(m, pulley - Vec3::Y * 1.13);
        }
    } else {
        let rack = roof - normal * 2.35 + Vec3::Y * 0.52;
        m.beam(rack, rack + Vec3::Y * 1.42, 0.141, STEEL);
        for side in [-1., 1.] {
            horn(
                m,
                rack + Vec3::Y * 1.26,
                -normal + Vec3::Z * side * 0.94 - Vec3::Y * 0.26,
            );
        }
    }
}
