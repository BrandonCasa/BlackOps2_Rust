// The shaker is a flywheel-driven impact ram with an oil-cooled solenoid.
// All three castings rest on a common -200 mm base plane.
use super::*;
use bevy::mesh::{Indices, PrimitiveTopology};

// Five swept spokes flare into broad feet at both the hub and the tyre.
// The near-oval cross-section has a flat crown and rolled edges, like a
// casting pulled out of a sand mold along the wheel axis.
fn casting() -> Mesh {
    const LENGTH: usize = 21;
    const SIDES: usize = 20;
    let mut xyz = Vec::with_capacity(5 * LENGTH * SIDES);
    let mut uv = Vec::with_capacity(xyz.capacity());
    let mut indices = Vec::with_capacity(5 * (LENGTH - 1) * SIDES * 6);
    for arm in 0..5 {
        for i in 0..LENGTH {
            let t = i as f32 / (LENGTH - 1) as f32;
            let angle = TAU * arm as f32 / 5. + 0.55 * t + 0.16 * (std::f32::consts::PI * t).sin();
            let radial = Quat::from_rotation_z(angle) * Vec3::Y;
            let across = Vec3::Z.cross(radial);
            let root = (1. - t).powi(5);
            let end = t.powi(8);
            let width = 0.019 + 0.022 * root + 0.034 * end;
            let depth = 0.024 + 0.014 * root + 0.006 * end;
            let center = radial * (0.041 + 0.122 * t);
            let ring = xyz.len() as u32;
            for j in 0..SIDES {
                let (a, b) = (TAU * j as f32 / SIDES as f32).sin_cos();
                let rim = |v: f32| v.signum() * v.abs().powf(0.72);
                let point = center + across * (width * rim(b)) + Vec3::Z * (depth * rim(a));
                xyz.push(point.to_array());
                uv.push([0.5 + point.x * 2., 0.5 + point.y * 2.]);
                if i + 1 < LENGTH {
                    let current = ring + j as u32;
                    let next = ring + ((j + 1) % SIDES) as u32;
                    let step = SIDES as u32;
                    indices.extend([current, next, current + step, next, next + step, current + step]);
                }
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, xyz)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices))
        .with_computed_smooth_normals()
}

pub(super) fn flywheel(m: &mut Model, labels: &mut Plate) {
    let axis = Vec3::Z;
    m.add(casting(), Vec3::ZERO, Quat::IDENTITY, VERMILION);
    m.lathe(Vec3::ZERO, axis, &[
        (-0.039, 0.161), (-0.042, 0.182), (-0.038, 0.194), (-0.029, 0.197),
        (0.023, 0.197), (0.034, 0.191), (0.04, 0.183), (0.04, 0.164),
        (0.037, 0.154), (0.028, 0.149), (-0.021, 0.149), (-0.033, 0.154),
        (-0.039, 0.161),
    ], VERMILION);
    // Turned contact tracks with a bare-metal rim all around the visible edge.
    m.lathe(Vec3::ZERO, axis, &[
        (-0.036, 0.187), (-0.036, 0.197), (-0.032, 0.20), (-0.016, 0.20),
        (-0.014, 0.198), (0.006, 0.198), (0.008, 0.20), (0.030, 0.20),
        (0.037, 0.198), (0.042, 0.194), (0.042, 0.178), (0.039, 0.176),
        (0.034, 0.176), (0.032, 0.188), (-0.036, 0.187),
    ], ZINC);
    m.hoop(axis * 0.041, axis, 0.177, 0.0016, STEEL);
    m.hoop(axis * 0.041, axis, 0.193, 0.0011, CHROME);
    // Fitted journal with an actual open shaft bore and a keyed slot.
    m.lathe(Vec3::ZERO, axis, &[
        (-0.076, 0.02), (-0.076, 0.041), (-0.067, 0.045), (-0.044, 0.045),
        (-0.035, 0.058), (0.026, 0.058), (0.039, 0.051), (0.041, 0.022),
        (-0.076, 0.02),
    ], VERMILION);
    m.lathe(Vec3::ZERO, axis, &[
        (0.027, 0.011), (0.027, 0.043), (0.044, 0.047), (0.051, 0.044),
        (0.051, 0.028), (0.057, 0.026), (0.076, 0.026), (0.08, 0.023),
        (0.08, 0.014), (0.077, 0.011), (0.027, 0.011),
    ], BRASS);
    m.hoop(axis * 0.05, axis, 0.029, 0.002, DARK);
    m.bevel(p(0., 0.014, 0.08), p(0.006, 0.007, 0.002), 0.0008, DARK);
    for i in 0..5 {
        let radial = Quat::from_rotation_z(TAU * i as f32 / 5.) * Vec3::Y;
        m.fastener(radial * 0.037 + axis * 0.051, axis, 0.006, STEEL);
        // Paired shallow balance drillings.
        for a in [0.32, 0.36] {
            let hole = Quat::from_rotation_z(a) * radial * 0.187;
            m.tube(hole + axis * 0.041, hole + axis * 0.0424, 0.0019, DARK);
        }
    }
    labels.reverse(p(0., -0.185, 0.0427), Quat::IDENTITY, 0.012, 0xac9878 | Model::CERAMIC, "0 TDC");
}

pub(super) fn hammer(m: &mut Model, labels: &mut Plate) {
    let axis = Vec3::Y;
    // Hydraulic cylinder body, broad bolted foot and oil wiper.
    m.lathe(Vec3::ZERO, axis, &[
        (-0.20, 0.), (-0.20, 0.085), (-0.193, 0.104), (-0.185, 0.111),
        (-0.163, 0.111), (-0.16, 0.104), (-0.16, 0.092), (-0.146, 0.087),
        (0.006, 0.087), (0.02, 0.099), (0.025, 0.109), (0.052, 0.109),
        (0.057, 0.098), (0.057, 0.),
    ], VERMILION);
    m.lathe(Vec3::ZERO, axis, &[
        (0.055, 0.), (0.055, 0.078), (0.061, 0.081), (0.069, 0.081),
        (0.073, 0.071), (0.083, 0.071), (0.091, 0.065), (0.091, 0.),
    ], STEEL);
    m.hoop(axis * 0.078, axis, 0.073, 0.003, RUBBER);
    m.tube(axis * 0.088, axis * 0.10, 0.068, BRASS);
    m.tube(axis * 0.10, axis * 0.11, 0.062, DARK);
    m.tube(axis * 0.11, axis * 0.23, 0.056, CHROME);
    for x in [-0.084, 0.084] {
        for z in [-0.072, 0.072] {
            let tie = p(x, 0., z);
            m.tube(tie - axis * 0.18, tie + axis * 0.267, 0.0104, STEEL);
            for (y, h) in [(-0.167, 0.028), (0.029, 0.042), (0.24, 0.041)] {
                let boss = p(x, y, z);
                m.bevel(boss * p(0.91, 1., 0.84), p(0.066, h, 0.076), 0.01, VERMILION);
                m.fastener(boss + axis * (h * 0.5), axis, 0.016, ZINC);
                m.tube(boss - (h * 0.5 + 0.009) * axis, boss - h * 0.5 * axis, 0.014, DARK);
            }
        }
    }
    let head = p(0., 0.235, 0.);
    m.bevel(head, p(0.209, 0.052, 0.177), 0.016, VERMILION);
    m.tube(head + 0.025 * axis, head + 0.03 * axis, 0.043, DARK);
    m.fastener(head + 0.03 * axis, axis, 0.028, ZINC);
    // Armoured high-pressure return and an inlet pressure gauge.
    let tap = p(0.145, 0.043, 0.);
    m.tube(tap - Vec3::X * 0.058, tap + Vec3::X * 0.044, 0.011, BRASS);
    m.tube(tap, tap + axis * 0.077, 0.009, BRASS);
    m.tube(tap - axis * 0.013, tap + axis * 0.014, 0.017, BRASS);
    let dial = tap + p(0., 0.089, 0.014);
    m.gauge(dial, Vec3::Z, 0.042);
    m.hose([p(0.18, 0.043, 0.), p(0.224, 0.021, 0.), p(0.171, -0.163, 0.),
          p(0.107, -0.163, 0.)], 0.009, BRAID);
    for (a, b) in [(0.101, 0.124), (0.157, 0.181)] {
        m.tube(p(a, 0.043, 0.), p(b, 0.043, 0.), 0.015, STEEL);
    }
    m.tube(p(0.091, -0.163, 0.), p(0.131, -0.163, 0.), 0.014, BRASS);
    let serial = p(0., -0.067, 0.086);
    m.bevel(serial, p(0.094, 0.079, 0.018), 0.006, BRASS);
    m.bevel(serial + 0.01 * Vec3::Z, p(0.085, 0.073, 0.005), 0.002, DARK);
    for x in [-0.039, 0.039] {
        for y in [-0.027, 0.027] {
            m.fastener(serial + p(x, y, 0.013), Vec3::Z, 0.0031, BRASS);
        }
    }
    for (y, label) in [(0.021, "H-150"), (0., "772-19"), (-0.021, "38 BAR")] {
        labels.text(serial + p(0., y, 0.0135), Quat::IDENTITY, 0.016, PAPER, label);
    }
}

// Wire ends emerge through two separate insulating bushings.
fn winding() -> Mesh {
    const TURNS: usize = 32;
    const STEPS: usize = TURNS * 48;
    const STRIDE: usize = 13;
    let mut positions = Vec::with_capacity((STEPS + 1) * STRIDE);
    let mut normals = Vec::with_capacity(positions.capacity());
    let mut uv = Vec::with_capacity(positions.capacity());
    let mut indices = Vec::with_capacity(STEPS * (STRIDE - 1) * 6);
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let radial = Quat::from_rotation_y(t * TAU * TURNS as f32) * Vec3::Z;
        let center = radial * 0.102 + Vec3::Y * (0.232 * t - 0.116);
        let tangent = Vec3::Y.cross(radial) + Vec3::Y * (0.00725 / (TAU * 0.102));
        let up = radial.cross(tangent).normalize();
        for j in 0..STRIDE {
            let f = j as f32 / (STRIDE - 1) as f32;
            let (s, c) = (f * TAU).sin_cos();
            let n = radial * c + up * s;
            positions.push((center + n * 0.00350).to_array());
            normals.push(n.to_array());
            uv.push([0.15 + 0.7 * t, 0.15 + 0.7 * f]);
            if i < STEPS && j + 1 < STRIDE {
                let a = (i * STRIDE + j) as u32;
                let b = a + STRIDE as u32;
                indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices))
}

pub(super) fn inductor(m: &mut Model, labels: &mut Plate) {
    m.tube(-0.184 * Vec3::Y, 0.164 * Vec3::Y, 0.099, OXBLOOD);
    m.add(winding(), Vec3::ZERO, Quat::IDENTITY, COPPER);
    for s in [-1., 1.] {
        let axis = Vec3::Y * s;
        m.lathe(Vec3::ZERO, axis, &[
            (0.118, 0.), (0.118, 0.104), (0.121, 0.11), (0.132, 0.11),
            (0.135, 0.116), (0.135, 0.),
        ], DARK);
        m.hoop(axis * 0.125, axis, 0.109, 0.002, BRASS);
        // Rolled edges and an annular recess below each row of retaining nuts.
        m.lathe(Vec3::ZERO, axis, &[
            (0.134, 0.), (0.134, 0.118), (0.136, 0.122), (0.141, 0.124),
            (0.159, 0.124), (0.169, 0.118), (0.174, 0.109), (0.174, 0.085),
            (0.179, 0.081), (0.179, 0.),
        ], IVORY);
        for i in 0..6 {
            let fastener = Quat::from_rotation_y(TAU * (i as f32 + 0.5) / 6.) * Vec3::Z * 0.101;
            m.fastener(fastener + axis * 0.174, axis, 0.011, BRASS);
        }
    }
    m.tube(Vec3::NEG_Y * 0.20, Vec3::NEG_Y * 0.179, 0.082, STEEL);
    let tag = p(0., -0.152, 0.123);
    m.bevel(tag, p(0.087, 0.027, 0.014), 0.005, BRASS);
    labels.reverse(tag + Vec3::Z * 0.008, Quat::IDENTITY, 0.023, PAPER, "440 V");
    for (i, s) in [-1., 1.].into_iter().enumerate() {
        let post = p(s * 0.042, 0.178, 0.);
        m.tube(post, post + Vec3::Y * 0.017, 0.017, BRASS);
        m.tube(post + Vec3::Y * 0.017, post + Vec3::Y * 0.036, 0.011, DARK);
        let start = post + Vec3::Y * 0.036;
        let elbow = p(s * 0.042 + 0.024, 0.24 - 0.018 * i as f32, 0.);
        m.hose([start, start + Vec3::Y * 0.019, elbow - Vec3::X * 0.014, elbow], 0.009, BRASS);
        m.tube(elbow, elbow + Vec3::X * 0.022, 0.012, ZINC);
        let end = p(0.088, -0.144, -0.065);
        m.hose([elbow + Vec3::X * 0.022, p(0.256, 0.241, -0.043),
              p(0.166 + 0.023 * i as f32, -0.202, -0.070), end], 0.009, BRAID);
    }
}
