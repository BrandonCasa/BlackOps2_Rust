//! Each drink uses its own upper casting, top instrument and controls.
use super::*;

fn knob(m: &mut Model, p: Vec3, r: f32, metal: u32) {
    m.lathe(
        p,
        Vec3::Z,
        &[
            (0., 0.),
            (0., r),
            (0.012, r),
            (0.018, r * 0.87),
            (0.047, r * 0.87),
            (0.054, r * 0.76),
            (0.054, 0.),
        ],
        INK,
    );
    for i in 0..22 {
        let radial = Quat::from_rotation_z(TAU * i as f32 / 22.) * Vec3::Y;
        let at = p + radial * (0.87 * r);
        m.beam(at + Vec3::Z * 0.017, at + Vec3::Z * 0.045, 0.004, CAST);
    }
    m.tube(p + Vec3::Z * 0.052, p + Vec3::Z * 0.057, r * 0.63, metal);
    m.beam(
        p + Vec3::Z * 0.058,
        p + P(-0.47 * r, 0.46 * r, 0.058),
        0.006,
        DARK,
    );
}

pub(super) fn receiver(m: &mut Model, paint: u32, light: u32) {
    let p = P(0., 1.84, 0.003);
    m.bevel(p, P(1.071, 0.556, 0.738), 0.081, paint);
    m.bevel(p + Vec3::Z * 0.352, P(0.983, 0.43, 0.058), 0.026, TRIM);
    m.bevel(p + Vec3::Z * 0.38, P(0.946, 0.393, 0.04), 0.019, CAST);
    // Scored tuning window above a slatted cloth speaker grille.
    let dial = p + P(0., 0.071, 0.4);
    m.bevel(dial, P(0.827, 0.179, 0.025), 0.011, GOLD);
    m.bevel(dial + Vec3::Z * 0.013, P(0.801, 0.152, 0.017), 0.008, DARK);
    for i in -24..=24 {
        let h = if i % 4 == 0 { 0.039 } else { 0.017 };
        let a = dial + P(i as f32 * 0.0155, -0.011, 0.023);
        m.beam(
            a,
            a + Vec3::Y * h,
            if i % 4 == 0 { 0.004 } else { 0.002 },
            CREAM,
        );
    }
    m.panel(dial + P(0., -0.025, 0.023), P(0.761, 0.003, 0.002), GOLD);
    let pnt = dial + P(-0.142, 0., 0.027);
    m.beam(pnt - Vec3::Y * 0.055, pnt + Vec3::Y * 0.069, 0.006, light);
    m.bevel(pnt - Vec3::Y * 0.06, P(0.032, 0.012, 0.009), 0.004, light);
    m.bevel(
        p + P(0., -0.101, 0.4),
        P(0.49, 0.137, 0.014),
        0.006,
        0x423a33 | Model::CLOTH,
    );
    for i in 0..6 {
        m.bevel(
            p + P(0., -0.155 + i as f32 * 0.022, 0.413),
            P(0.482, 0.009, 0.015),
            0.004,
            TRIM,
        );
    }
    for s in [-1., 1.] {
        knob(m, p + P(0.354 * s, -0.096, 0.397), 0.061, TRIM);
        let root = p + P(s * 0.219, 0.272, -0.137);
        let axis = P(0.56 * s, 1., 0.).normalize();
        m.tube(root - 0.028 * Vec3::Y, root + 0.024 * Vec3::Y, 0.045, INK);
        m.lathe(
            root,
            axis,
            &[
                (0., 0.),
                (0., 0.023),
                (0.08, 0.023),
                (0.084, 0.014),
                (0.182, 0.014),
                (0.184, 0.008),
                (0.289, 0.008),
                (0.289, 0.),
            ],
            TRIM,
        );
        m.tube(root + axis * 0.279, root + axis * 0.291, 0.013, GOLD);
        for y in [-0.161, 0.161] {
            m.fastener(p + P(0.443 * s, y, 0.4), Vec3::Z, 0.011, TRIM);
        }
    }
    m.gauge(p + P(0., 0.294, 0.247), Vec3::Z, 0.112);
}

pub(super) fn porthole(m: &mut Model, paint: u32, light: u32) {
    let c = P(0., 1.957, 0.);
    // A sealed hydrophone face with a pressed flange, gasket and dog nuts.
    m.lathe(
        c,
        Vec3::Z,
        &[
            (-0.351, 0.),
            (-0.351, 0.333),
            (-0.337, 0.381),
            (-0.31, 0.407),
            (-0.29, 0.417),
            (0.238, 0.417),
            (0.28, 0.407),
            (0.306, 0.384),
            (0.313, 0.351),
            (0.313, 0.),
        ],
        paint,
    );
    m.lathe(
        c,
        Vec3::Z,
        &[
            (0.241, 0.362),
            (0.241, 0.408),
            (0.257, 0.418),
            (0.282, 0.418),
            (0.303, 0.402),
            (0.329, 0.38),
            (0.333, 0.35),
            (0.319, 0.326),
            (0.291, 0.32),
        ],
        GOLD,
    );
    m.tube(c + 0.313 * Vec3::Z, c + 0.318 * Vec3::Z, 0.324, INK);
    m.hoop(c + 0.318 * Vec3::Z, Vec3::Z, 0.291, 0.009, TRIM);
    m.hoop(c + 0.322 * Vec3::Z, Vec3::Z, 0.273, 0.003, light);
    for i in 0..16 {
        let d = Quat::from_rotation_z(TAU * i as f32 / 16.) * Vec3::Y;
        m.fastener(c + d * 0.36 + Vec3::Z * 0.334, Vec3::Z, 0.019, TRIM);
        let a = c + d * 0.237 + Vec3::Z * 0.321;
        m.beam(a, a + d * 0.019, 0.006, CREAM);
    }
    // A forged anchor with two curved flukes. The eye and shank are one
    // visible assembly sitting proud of the enamel dial.
    let med = c + Vec3::Z * 0.35;
    m.hoop(med + Vec3::Y * 0.151, Vec3::Z, 0.044, 0.013, GOLD);
    m.tube(med + Vec3::Y * 0.115, med - Vec3::Y * 0.182, 0.018, GOLD);
    m.bevel(med + Vec3::Y * 0.071, P(0.237, 0.028, 0.027), 0.012, GOLD);
    for side in [-1., 1.] {
        m.hose(
            [
                med - Vec3::Y * 0.164,
                med + P(0.068 * side, -0.164, 0.),
                med + P(0.147 * side, -0.13, 0.),
                med + P(0.16 * side, -0.056, 0.),
            ],
            0.016,
            GOLD,
        );
        let tip = med + P(0.16 * side, -0.053, 0.);
        m.beam(
            tip + P(-0.043 * side, -0.03, 0.),
            tip + Vec3::Y * 0.018,
            0.018,
            GOLD,
        );
        m.beam(
            tip + P(0.024 * side, -0.042, 0.),
            tip + Vec3::Y * 0.018,
            0.018,
            GOLD,
        );
        let tank = P(0.478 * side, 1.552, 0.009);
        m.lathe(
            tank,
            Vec3::Y,
            &[
                (0., 0.),
                (0., 0.069),
                (0.025, 0.089),
                (0.298, 0.089),
                (0.323, 0.082),
                (0.347, 0.06),
                (0.356, 0.039),
                (0.40, 0.039),
                (0.404, 0.),
            ],
            CAST,
        );
        for y in [0.098, 0.278] {
            m.hoop(tank + Vec3::Y * y, Vec3::Y, 0.088, 0.008, GOLD);
        }
        m.hose(
            [
                tank + 0.389 * Vec3::Y,
                tank + 0.672 * Vec3::Y,
                c + P(0.454 * side, 0.25, 0.),
                c + P(0.322 * side, 0.2, 0.),
            ],
            0.022,
            GOLD,
        );
        m.gauge(tank + P(0., 0.207, 0.122), Vec3::Z, 0.099);
    }
}

pub(super) fn hopper(m: &mut Model, paint: u32, light: u32) {
    let p = P(0., 1.734, 0.);
    m.bevel(p, P(1.044, 0.368, 0.661), 0.062, paint);
    m.bevel(p + Vec3::Y * 0.151, P(1.093, 0.062, 0.717), 0.023, TRIM);
    m.bevel(p + Vec3::Z * 0.331, P(0.95, 0.253, 0.036), 0.017, GOLD);
    m.bevel(p + Vec3::Z * 0.349, P(0.911, 0.222, 0.024), 0.011, DARK);
    for i in -1..=1 {
        let t = i as f32;
        let foot = p + P(t * 0.254, 0.179, -0.05);
        let axis = P(t * 0.182, 1., 0.).normalize();
        let head = if i == 0 { 0. } else { -0.053 };
        // The cartridge shoulders taper into copper ogives, with a crimp
        // ring, extractor groove and a flush pressed retaining collar.
        m.lathe(
            foot,
            axis,
            &[
                (-0.023, 0.),
                (-0.023, 0.124),
                (0.03, 0.124),
                (0.043, 0.106),
                (0.049, 0.099),
                (0.227 + head, 0.094),
                (0.232 + head, 0.092),
                (0.27 + head, 0.065),
                (0.306 + head, 0.065),
                (0.309 + head, 0.062),
                (0.31 + head, 0.),
            ],
            GOLD,
        );
        m.lathe(
            foot,
            axis,
            &[
                (0.301 + head, 0.),
                (0.301 + head, 0.057),
                (0.335 + head, 0.057),
                (0.371 + head, 0.052),
                (0.404 + head, 0.041),
                (0.431 + head, 0.024),
                (0.45 + head, 0.009),
                (0.451 + head, 0.),
            ],
            0xbc6035 | Model::MACHINED,
        );
        m.hoop(foot + axis * 0.029, axis, 0.126, 0.008, INK);
        m.hoop(foot + axis * 0.055, axis, 0.102, 0.004, light);
        let spindle = p + P(t * 0.292, -0.012, 0.36);
        knob(m, spindle, 0.087, GOLD);
        for j in 0..16 {
            let d = Quat::from_rotation_z(TAU * j as f32 / 16.) * Vec3::Y;
            m.beam(spindle + d * 0.089, spindle + d * 0.101, 0.007, TRIM);
        }
    }
    for side in [-1., 1.] {
        let anchor = p + P(0.47 * side, 0.174, 0.17);
        m.hose(
            [
                anchor,
                anchor + 0.18 * Vec3::Y,
                anchor + P(-0.106 * side, 0.13, -0.13),
                anchor + P(-0.158 * side, 0.102, -0.19),
            ],
            0.022,
            CAST,
        );
        m.tube(anchor, anchor + Vec3::Y * 0.039, 0.037, GOLD);
    }
}

pub(super) fn labels(plate: &mut Plate, v: &Vendor) {
    let q = Quat::IDENTITY;
    match v.id {
        SHORTWAVE => {
            for i in -5..=5 {
                plate.text(
                    P(i as f32 * 0.062, 1.961, 0.427),
                    q,
                    0.026,
                    CREAM,
                    &(96 + i * 2).to_string(),
                );
            }
            plate.text(
                P(0., 1.864, 0.427),
                q,
                0.022,
                CREAM,
                "MARINE   /   SHORT WAVE",
            );
            for (x, label) in [(-0.354, "VOL"), (0.354, "TUNE")] {
                plate.text(P(x, 1.663, 0.406), q, 0.019, CREAM, label);
            }
        }
        HARBOR => {
            plate.text(P(0., 1.747, 0.324), q, 0.02, CREAM, "ADMIRALTY");
        }
        BRASS => {
            for (x, label) in [(-0.146, "FEED"), (0.146, "LOAD")] {
                plate.text(P(x, 1.72, 0.363), q, 0.022, CREAM, label);
            }
        }
        _ => unreachable!(),
    }
}
