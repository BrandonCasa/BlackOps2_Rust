//! Split tool chest with a rolled steel lip, laminated top and three
//! removable rubber-lined mounting jigs. +Z is the operator's side.
use super::*;

fn drawer(m: &mut Model, c: Vec3, height: f32, paint: u32) {
    m.bevel(c, p(0.806, height, 0.052), 0.009, paint);
    // Bent sheet handle with the open edge over a recessed grip.
    let hand = c + p(-0.076, height * 0.13, 0.026);
    m.bevel(hand, p(0.426, 0.072, 0.012), 0.006, DARK);
    for sign in [-1., 1.] {
        let end = hand + p(sign * 0.192, 0.009, 0.018);
        m.bevel(end, p(0.032, 0.063, 0.038), 0.006, STEEL);
        m.fastener(end + Vec3::Z * 0.019, Vec3::Z, 0.007, BRASS);
    }
    m.bevel(hand + p(0., 0.028, 0.044), p(0.408, 0.022, 0.048), 0.006, ZINC);
    m.bevel(hand + p(0., 0.012, 0.064), p(0.38, 0.028, 0.011), 0.004, STEEL);
    let card = c + p(0.263, 0.008, 0.027);
    m.bevel(card, p(0.161, 0.069, 0.012), 0.004, BRASS);
    m.bevel(card + Vec3::Z * 0.006, p(0.145, 0.053, 0.005), 0.002, PAPER);
}

fn chest(m: &mut Model, labels: &mut Plate, kind: Kind) {
    let paint = enamel(kind);
    m.bevel(p(0., -0.75, -0.16), p(1.83, 0.80, 0.593), 0.035, DARK);
    for s in [-1., 1.] {
        for z in [-0.388, 0.13] {
            let foot = p(s * 0.873, -1.24, z);
            m.lathe(foot, Vec3::Y, &[(0., 0.), (0., 0.065), (0.006, 0.074), (0.036, 0.074),
                (0.047, 0.054), (0.047, 0.)], RUBBER);
            m.tube(foot + 0.043 * Vec3::Y, foot + 0.13 * Vec3::Y, 0.034, ZINC);
            m.bevel(foot + 0.504 * Vec3::Y, p(0.116, 0.836, 0.112), 0.016, paint);
        }
        let mut top = -0.38;
        for (i, h) in [0.134, 0.134, 0.178, 0.252].into_iter().enumerate() {
            let c = p(s * 0.416, top - h * 0.5, 0.127);
            drawer(m, c, h, paint);
            let words = if s < 0. { ["GAUGES", "DRILLS", "NOZZLES", "CLAMPS"] }
                        else { ["SHIMS", "BOLTS", "FUSES", "CABLES"] };
            labels.reverse(c + p(0.263, 0.008, 0.037), Quat::IDENTITY, 0.028, PAPER, words[i]);
            top -= h + 0.012;
        }
        let lock = p(s * 0.875, -0.44, 0.191);
        m.tube(lock - Vec3::Z * 0.01, lock + Vec3::Z * 0.004, 0.027, ZINC);
        m.tube(lock + Vec3::Z * 0.003, lock + Vec3::Z * 0.008, 0.015, BRASS);
        m.bevel(lock + Vec3::Z * 0.008, p(0.005, 0.019, 0.003), 0.001, DARK);
    }
    // End grain, folded front return, and a dark resilient floor mat.
    m.bevel(p(0., -0.328, -0.13), p(1.958, 0.094, 0.728), 0.012, WOOD);
    m.bevel(p(0., -0.285, -0.13), p(1.96, 0.032, 0.73), 0.009, ZINC);
    m.bevel(p(0., -0.327, 0.224), p(1.96, 0.094, 0.026), 0.009, STEEL);
    for i in -5..=5 {
        m.fastener(p(i as f32 * 0.184, -0.33, 0.236), Vec3::Z, 0.008, DARK);
    }
}

fn hood(m: &mut Model, labels: &mut Plate, kind: Kind) {
    let paint = enamel(kind);
    m.bevel(p(0., 0.19, -0.43), p(1.884, 1.102, 0.103), 0.023, paint);
    m.bevel(p(0., 0.145, -0.374), p(1.818, 1., 0.03), 0.012, BOARD);
    // The strip sits inside an open raceway with a crimped reflector.
    m.bevel(p(0., 0.489, -0.069), p(1.926, 0.067, 0.652), 0.021, paint);
    m.bevel(p(0., 0.456, -0.06), p(1.871, 0.027, 0.59), 0.012, IVORY);
    m.bevel(p(0., 0.462, 0.235), p(1.923, 0.10, 0.041), 0.009, paint);
    m.bevel(p(0., 0.439, 0.145), p(1.773, 0.026, 0.144), 0.011, STEEL);
    for z in [0.114, 0.174] {
        m.tube(p(-0.834, 0.409, z), p(0.834, 0.409, z), 0.017, GLOW | 0xffebca);
        for s in [-1., 1.] {
            m.tube(p(s * 0.819, 0.409, z), p(s * 0.867, 0.409, z), 0.022, DARK);
            m.bevel(p(s * 0.858, 0.426, z), p(0.039, 0.069, 0.049), 0.006, IVORY);
        }
    }
    for s in [-1., 1.] {
        let x = s * 0.911;
        m.bevel(p(x, 0.114, -0.312), p(0.086, 1.066, 0.142), 0.014, DARK);
        m.bevel(p(x, 0.107, -0.237), p(0.067, 1.054, 0.021), 0.008, paint);
        m.bevel(p(x, 0.426, -0.073), p(0.09, 0.094, 0.60), 0.012, DARK);
        // Galvanized angle brace, mounting lugs and visible cable gland.
        let a = p(x, 0.112, -0.221);
        let b = p(x, 0.403, 0.128);
        m.tube(a, b, 0.021, ZINC);
        for end in [a, b] {
            m.bevel(end, p(0.064, 0.062, 0.044), 0.008, STEEL);
            m.fastener(end + s * 0.032 * Vec3::X, Vec3::X * s, 0.016, BRASS);
        }
        for y in [-0.2, 0.01, 0.23, 0.459] {
            m.fastener(p(x, y, -0.226), Vec3::Z, 0.012, ZINC);
        }
        m.hose([p(x, 0.036, -0.205), p(x, -0.152, -0.004),
                p(x, 0.166, 0.087), p(x, 0.377, 0.044)], 0.011, BRAID);
        m.tube(p(x, 0.036, -0.23), p(x, 0.036, -0.191), 0.022, BRASS);
    }
    let title = match kind { Kind::Shaker => "DECK SHAKER", Kind::Lifeline => "LIFELINE" };
    let c = p(0., 0.626, -0.287);
    m.bevel(c, p(1.76, 0.223, 0.16), 0.022, paint);
    m.bevel(c + 0.078 * Vec3::Z, p(1.678, 0.186, 0.018), 0.008, BRASS);
    m.bevel(c + 0.088 * Vec3::Z, p(1.65, 0.158, 0.012), 0.005, DARK);
    labels.text(c + 0.095 * Vec3::Z, Quat::IDENTITY, 0.137, PAPER, title);
    for s in [-1., 1.] {
        for y in [-0.05, 0.05] {
            m.fastener(c + p(0.795 * s, y, 0.094), Vec3::Z, 0.008, BRASS);
        }
    }
    labels.reverse(p(-0.656, 0.464, 0.257), Quat::IDENTITY, 0.048, PAPER, "STATION 09");
    labels.reverse(p(0.65, 0.464, 0.257), Quat::IDENTITY, 0.048, WARNING, "ISOLATE 440 V");
}

fn bay(m: &mut Model, labels: &mut Plate, kind: Kind, index: usize) {
    let x = (index as f32 - 1.) * PITCH;
    let paint = enamel(kind);
    // Recessed pad with rolled edges. A second metal lip carries the punched legend.
    m.bevel(p(x, 0.038, -0.353), p(0.544, 0.743, 0.045), 0.017, DARK);
    m.bevel(p(x, 0.038, -0.326), p(0.517, 0.701, 0.018), 0.007, paint);
    m.bevel(p(x, 0.012, -0.317), p(0.478, 0.522, 0.013), 0.006, BOARD);
    let top = p(x, 0.319, -0.30);
    m.bevel(top, p(0.499, 0.103, 0.04), 0.011, ZINC);
    m.bevel(top + Vec3::Z * 0.021, p(0.481, 0.089, 0.012), 0.005, DARK);
    labels.text(top + Vec3::Z * 0.028, Quat::IDENTITY, 0.051, PAPER, kind.parts()[index]);
    // Empty jigs show a printed inspection cross and bay index. Keep the
    // datum marks visible on both sides after the component is installed.
    for s in [-1., 1.] {
        let offset = p(s * 0.198, -0.022, -0.307);
        m.bevel(offset, p(0.052, 0.004, 0.004), 0.001, PAPER);
        for j in -2..=2 {
            m.bevel(offset + p(s * 0.019, j as f32 * 0.017, 0.),
                    p(0.016, 0.003, 0.004), 0.001, PAPER);
        }
        for y in [-0.21, 0.208] {
            m.fastener(p(x + s * 0.2, y, -0.31), Vec3::Z, 0.011, ZINC);
        }
        m.fastener(top + p(s * 0.225, 0., 0.027), Vec3::Z, 0.007, BRASS);
    }
    labels.text(p(x, 0.024, -0.308), Quat::IDENTITY, 0.108, PAPER, ["01", "02", "03"][index]);
    labels.text(p(x, -0.091, -0.308), Quat::IDENTITY, 0.033, PAPER, "FIT PART");
    // Rubber-lined jigs bolt directly through the top. The contact land
    // is at -220 mm so every collected part rests on the same datum.
    m.bevel(p(x, -0.255, -0.038), p(0.535, 0.029, 0.504), 0.009, DARK);
    m.bevel(p(x, -0.231, -0.038), p(0.50, 0.022, 0.448), 0.007, RUBBER);
    for s in [-1., 1.] {
        let side = x + s * 0.234;
        for z in [0.147, -0.223] {
            m.fastener(p(side, -0.221, z), Vec3::Y, 0.012, ZINC);
        }
        m.bevel(p(side, -0.198, -0.041), p(0.026, 0.046, 0.24), 0.006, STEEL);
        m.bevel(p(side - 0.015 * s, -0.194, -0.042), p(0.009, 0.037, 0.213), 0.004, RUBBER);
        let boss = p(x + s * 0.19, -0.203, 0.167);
        m.tube(boss - Vec3::Y * 0.017, boss + Vec3::Y * 0.015, 0.021, BRASS);
        m.fastener(boss + Vec3::Y * 0.015, Vec3::Y, 0.017, STEEL);
    }
    let tag = p(x, -0.25, 0.217);
    m.bevel(tag, p(0.433, 0.071, 0.041), 0.009, paint);
    m.bevel(tag + 0.021 * Vec3::Z, p(0.395, 0.056, 0.006), 0.002, BRASS);
    let instruction = match kind {
        Kind::Shaker => ["01 / LOCK SHAFT", "02 / PIN RAM", "03 / EARTH COIL"],
        Kind::Lifeline => ["01 / CLOSE VALVE", "02 / SECURE O2", "03 / TEST SEAL"],
    };
    labels.reverse(tag + 0.025 * Vec3::Z, Quat::IDENTITY, 0.037, PAPER, instruction[index]);
    for s in [-1., 1.] {
        m.fastener(tag + p(0.181 * s, 0., 0.024), Vec3::Z, 0.007, DARK);
    }
}

pub(super) fn worktop(kind: Kind) -> Assembly {
    let mut unit = Assembly::default();
    chest(&mut unit.body, &mut unit.plate, kind);
    hood(&mut unit.body, &mut unit.plate, kind);
    for i in 0..3 {
        bay(&mut unit.body, &mut unit.plate, kind, i);
    }
    unit
}

pub(super) fn bracket(kind: Kind, index: usize) -> Assembly {
    let mut unit = Assembly::default();
    let m = &mut unit.body;
    let paint = enamel(kind);
    m.bevel(p(0., -0.243, -0.108), p(0.554, 0.051, 0.604), 0.014, paint);
    m.bevel(p(0., -0.208, -0.02), p(0.502, 0.019, 0.405), 0.008, RUBBER);
    m.bevel(p(0., 0.07, -0.286), p(0.549, 0.636, 0.091), 0.024, DARK);
    m.bevel(p(0., 0.067, -0.235), p(0.502, 0.589, 0.02), 0.009, BOARD);
    m.bevel(p(0., 0.297, -0.2), p(0.53, 0.107, 0.063), 0.01, paint);
    for s in [-1., 1.] {
        let x = s * 0.219;
        let base = p(x, -0.5, -0.343);
        m.bevel(base, p(0.061, 0.127, 0.082), 0.01, STEEL);
        m.fastener(base + Vec3::Z * 0.041, Vec3::Z, 0.015, BRASS);
        m.tube(base + Vec3::Y * 0.046, p(x, -0.255, 0.14), 0.019, ZINC);
        m.bevel(p(x, -0.185, 0.117), p(0.031, 0.069, 0.098), 0.011, STEEL);
        m.fastener(p(x, -0.154, 0.117), Vec3::Y, 0.014, BRASS);
        m.fastener(p(x, 0.297, -0.169), Vec3::Z, 0.009, ZINC);
        m.hose([p(x, -0.16, -0.225), p(x, 0.02, -0.093),
                p(x, 0.143, -0.188), p(x, 0.247, -0.211)], 0.009, BRAID);
    }
    unit.plate.text(p(0., 0.297, -0.167), Quat::IDENTITY, 0.042, PAPER, kind.parts()[index]);
    unit.plate.reverse(p(0., -0.242, 0.195), Quat::IDENTITY, 0.037, WARNING,
        ["PART 01 / 03", "PART 02 / 03", "PART 03 / 03"][index]);
    let cap = p(0., 0.377, -0.262);
    m.tube(cap, cap + Vec3::Y * 0.028, 0.047, STEEL);
    m.tube(cap + Vec3::Y * 0.028, cap + Vec3::Y * 0.057, 0.032, pilot(kind));
    m.tube(cap + Vec3::Y * 0.057, cap + Vec3::Y * 0.064, 0.036, DARK);
    unit
}
