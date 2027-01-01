//! Low-pressure delivery manifold, oxygen vessel and a serviceable
//! two-stage regulator. Hose barbs and unions are visible on the bench.
use super::*;

fn coupling(m: &mut Model, c: Vec3, axis: Vec3) {
    m.lathe(c, axis, &[
        (0., 0.), (0., 0.032), (0.006, 0.037), (0.018, 0.037),
        (0.021, 0.028), (0.035, 0.028), (0.038, 0.022),
        (0.042, 0.022), (0.042, 0.027), (0.049, 0.024),
        (0.049, 0.019), (0.04, 0.016), (0., 0.016),
    ], BRASS);
    m.hoop(c + axis * 0.029, axis, 0.028, 0.003, RUBBER);
    m.tube(c, c + axis * 0.034, 0.016, DARK);
}

pub(super) fn manifold(m: &mut Model, labels: &mut Plate) {
    let mut c = Vec3::ZERO;
    m.bevel(c, p(0.407, 0.154, 0.118), 0.026, TEAL);
    m.bevel(Vec3::Z * 0.049, p(0.369, 0.14, 0.035), 0.014, DARK);
    m.bevel(Vec3::Z * 0.065, p(0.351, 0.125, 0.011), 0.005, TEAL);
    for x in [-0.14, 0., 0.14] {
        c = Vec3::X * x;
        m.lathe(c, Vec3::Y, &[
            (-0.20, 0.), (-0.20, 0.044), (-0.197, 0.051), (-0.186, 0.053),
            (-0.169, 0.053), (-0.165, 0.045), (-0.156, 0.044),
            (0.153, 0.044), (0.163, 0.038), (0.163, 0.),
        ], STEEL);
        for s in [-1., 1.] {
            let axis = Vec3::Y * s;
            m.tube(c + axis * 0.074, c + axis * 0.103, 0.053, BRASS);
            m.hoop(c + axis * 0.091, axis, 0.052, 0.003, DARK);
            m.hoop(c + axis * 0.12, axis, 0.044, 0.002, CHROME);
        }
        m.tube(c + Vec3::Y * 0.129, c + Vec3::Y * 0.154, 0.052, IVORY);
        m.tube(c + Vec3::Y * 0.146, c + Vec3::Y * 0.153, 0.053, TEAL);
        m.fastener(c + Vec3::Y * 0.162, Vec3::Y, 0.026, BRASS);
        if x != 0. {
            let boss = c + Vec3::Z * 0.069;
            coupling(m, boss, Vec3::Z);
            labels.reverse(boss + p(0., 0.048, 0.003), Quat::IDENTITY, 0.021,
                IVORY, if x < 0. { "IN" } else { "OUT" });
        }
    }
    // Wheel in front of the packing nut. A separate colour at the end of
    // the rim marks the valve's closed position.
    m.tube(Vec3::Z * 0.07, Vec3::Z * 0.128, 0.022, BRASS);
    c = Vec3::Z * 0.117;
    m.hoop(c, Vec3::Z, 0.084, 0.011, VERMILION);
    for i in 0..5 {
        let v = Quat::from_rotation_z(TAU * i as f32 / 5.) * Vec3::Y;
        m.tube(c, c + 0.084 * v, 0.008, VERMILION);
        m.tube(c + 0.084 * v, c + 0.084 * v + 0.012 * Vec3::Z, 0.011,
            if i == 0 { IVORY } else { OXBLOOD });
    }
    m.fastener(c + Vec3::Z * 0.011, Vec3::Z, 0.021, STEEL);
    // Copper equalization lines with swaged return ends.
    for s in [-1., 1.] {
        let a = p(0.14 * s, -0.154, 0.);
        let b = p(0.14 * s, 0.126, 0.);
        m.hose([a, a + Vec3::X * s * 0.11, b + Vec3::X * s * 0.11, b], 0.008, COPPER);
        for u in [a, b] {
            m.tube(u + Vec3::X * s * 0.03, u + Vec3::X * s * 0.06, 0.013, BRASS);
        }
    }
}

pub(super) fn bottle(m: &mut Model, labels: &mut Plate) {
    m.lathe(Vec3::ZERO, Vec3::Y, &[
        (-0.199, 0.), (-0.199, 0.084), (-0.197, 0.094), (-0.189, 0.104),
        (-0.179, 0.109), (-0.16, 0.111), (0.049, 0.111), (0.064, 0.11),
        (0.08, 0.106), (0.099, 0.098), (0.114, 0.086), (0.128, 0.069),
        (0.137, 0.046), (0.139, 0.033), (0.151, 0.033), (0.151, 0.),
    ], 0xd1cbb1);
    m.lathe(Vec3::ZERO, Vec3::Y, &[
        (-0.20, 0.), (-0.20, 0.111), (-0.195, 0.118), (-0.173, 0.118),
        (-0.168, 0.116), (-0.168, 0.103), (-0.20, 0.),
    ], RUBBER);
    // Harness tails fasten into shallow buckles on the bottle seam.
    for y in [-0.142, 0.051] {
        let c = Vec3::Y * y;
        m.tube(c - Vec3::Y * 0.015, c + Vec3::Y * 0.015, 0.115, TEAL);
        for s in [-1., 1.] {
            m.hoop(c + Vec3::Y * 0.012 * s, Vec3::Y, 0.115, 0.002, ZINC);
        }
        m.bevel(c + Vec3::Z * 0.115, p(0.055, 0.037, 0.014), 0.005, STEEL);
        m.fastener(c + Vec3::Z * 0.122, Vec3::Z, 0.012, BRASS);
    }
    let valve = p(0., 0.168, 0.);
    m.tube(Vec3::Y * 0.137, Vec3::Y * 0.188, 0.031, BRASS);
    coupling(m, valve + 0.024 * Vec3::X, Vec3::X);
    m.tube(valve, valve - 0.087 * Vec3::X, 0.014, STEEL);
    m.tube(valve - 0.063 * Vec3::X, valve - 0.091 * Vec3::X, 0.036, TEAL);
    for i in 0..12 {
        let lobe = valve + Quat::from_rotation_x(i as f32 * TAU / 12.) * Vec3::Y * 0.036;
        m.tube(lobe - 0.065 * Vec3::X, lobe - 0.09 * Vec3::X, 0.004, TEAL);
    }
    m.fastener(valve - 0.091 * Vec3::X, -Vec3::X, 0.017, BRASS);
    let c = p(0., -0.046, 0.106);
    m.bevel(c, p(0.105, 0.133, 0.019), 0.008, TEAL);
    labels.text(c + p(0., 0.029, 0.0106), Quat::IDENTITY, 0.053, IVORY, "O2");
    labels.reverse(c + p(0., -0.012, 0.0106), Quat::IDENTITY, 0.022, PAPER, "200 BAR");
    labels.reverse(c + p(0., -0.04, 0.0106), Quat::IDENTITY, 0.018, WARNING, "NO OIL");
}

pub(super) fn regulator(m: &mut Model, labels: &mut Plate) {
    let center = p(0., 0.052, 0.041);
    let radius = 0.144;
    m.gauge(center, Vec3::Z, radius);
    for (i, text) in ["0", "5", "10", "15", "20"].into_iter().enumerate() {
        let ray = Quat::from_rotation_z((2. - i as f32) * 1.112) * Vec3::Y;
        labels.reverse(center + ray * 0.058 + 0.0021 * Vec3::Z, Quat::IDENTITY, 0.021,
            0xf6e9bc | Model::CERAMIC, text);
    }
    labels.reverse(center + p(0., -0.044, 0.0021), Quat::IDENTITY, 0.016, IVORY, "BAR");
    labels.reverse(center + p(0., -0.089, 0.0021), Quat::IDENTITY, 0.011, IVORY, "STN 09");
    // Annular clamp, castellated adjustment cap and reducer vanes.
    let block = p(0., -0.139, 0.);
    m.tube(block, Vec3::Y * -0.072, 0.039, BRASS);
    m.bevel(block, p(0.204, 0.122, 0.105), 0.02, STEEL);
    m.tube(block + 0.033 * Vec3::Z, block + 0.074 * Vec3::Z, 0.054, DARK);
    m.hoop(block + 0.073 * Vec3::Z, Vec3::Z, 0.046, 0.004, BRASS);
    m.tube(block + 0.069 * Vec3::Z, block + 0.103 * Vec3::Z, 0.037, TEAL);
    for i in 0..8 {
        let v = Quat::from_rotation_z(i as f32 * TAU / 8.) * Vec3::X;
        let c = block + v * 0.036;
        m.tube(c + Vec3::Z * 0.076, c + Vec3::Z * 0.10, 0.006, TEAL);
    }
    m.fastener(block + Vec3::Z * 0.103, Vec3::Z, 0.013, ZINC);
    for s in [-1., 1.] {
        let axis = Vec3::X * s;
        let valve = block + axis * 0.141;
        coupling(m, block + axis * 0.10, axis);
        let socket = p(s * 0.122, 0.026, -0.014);
        m.hose([valve, valve + axis * 0.103, socket + axis * 0.12, socket], 0.011, BRAID);
        m.tube(socket, socket + 0.045 * axis, 0.016, BRASS);
        m.hoop(socket + 0.037 * axis, axis, 0.016, 0.002, STEEL);
    }
}
