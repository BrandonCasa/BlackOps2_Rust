//! Wet-weather gear, in skeleton inches. Each joint carries one draw, with
//! the overlaps hidden in gaiters, bellows, gloves or the buoyancy jacket.
use super::super::stage::rig::{GLOW, Model};
use bevy::prelude::Vec3 as V;
use bevy::{
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::f32::consts::{PI, TAU};

const RUBBER: u32 = 0x192429;
const WEB: u32 = 0x28343a | Model::CLOTH;
const TAPE: u32 = 0xf4efce;
const STEEL: u32 = 0x9eadb1 | Model::MACHINED;
const BRASS: u32 = 0xc68845 | Model::MACHINED;
const GLASS: u32 = 0x112834 | Model::METAL;
const RED: u32 = 0xe53a29;
const MINT: u32 = 0x55efc0 | GLOW;

pub(super) fn cuff(slot: usize) -> Mesh {
    let p = &CUTS[slot];
    let mut m = Model::default();
    let (r, d) = [(2.54, -0.68), (2.48, -0.42), (1.77, -0.18), (2.02, -0.28)][slot];
    let at = V::Z * d;
    m.tube(at - V::X * 0.95, at + V::X * 1.1, r, WEB);
    for t in [-0.83, 0.9] {
        m.hoop(at + V::X * t, V::X, r, 0.1, p.trim);
    }
    m.panel(at + V::Y * r, V::new(1.38, 0.35, 2.), STEEL);
    m.panel(at + V::Y * (r + 0.2), V::new(1.13, 0.17, 1.83), GLASS);
    let face = at + V::Y * (r + 0.3);
    for x in [-0.55, 0.55] {
        for z in [-0.85, 0.85] {
            let pivot = face + V::new(x, -0.17, z);
            m.tube(pivot, pivot + V::Y * 0.14, 0.063, BRASS);
        }
    }
    match slot {
        0 => {
            // Station receiver: illuminated scale, brass tuning needle.
            for i in -5..=5 {
                let h = if i % 2 == 0 { 0.38 } else { 0.22 };
                m.panel(
                    face + V::new(0.3 - h * 0.5, 0., i as f32 * 0.13),
                    V::new(h, 0.05, 0.052),
                    MINT,
                );
            }
            m.panel(
                face + V::new(0., 0.03, -0.24),
                V::new(0.87, 0.06, 0.08),
                p.trim,
            );
            m.panel(face - V::X * 0.3, V::new(0.05, 0.04, 1.4), TAPE);
        }
        1 => {
            m.hoop(face, V::Y, 0.56, 0.092, BRASS);
            for i in 0..12 {
                let spoke = Quat::from_rotation_y(PI * 2. * i as f32 / 12.) * V::Z;
                m.beam(face + spoke * 0.37, face + spoke * 0.47, 0.04, MINT);
            }
            m.beam(face, face + V::new(0.28, 0., 0.27), 0.064, p.trim);
        }
        2 => {
            for (i, h) in [0.38, 0.71, 0.54, 0.23, 0.65, 0.78, 0.48]
                .into_iter()
                .enumerate()
            {
                m.panel(
                    face + V::new(h * 0.5 - 0.4, 0., (i as f32 - 3.) * 0.19),
                    V::new(h, 0.05, 0.1),
                    p.trim | GLOW,
                );
            }
        }
        _ => {
            let trace = [
                (-0.78, 0.),
                (-0.36, 0.),
                (-0.21, 0.14),
                (-0.06, -0.11),
                (0.08, 0.44),
                (0.22, -0.37),
                (0.32, 0.),
                (0.78, 0.),
            ];
            for pair in trace.windows(2) {
                let [a, b] = [pair[0], pair[1]].map(|(x, z)| face + V::new(x, 0., z));
                m.beam(a, b, 0.059, MINT);
            }
        }
    }
    m.build()
}

pub(super) fn body(slot: usize) -> Vec<(&'static str, Mesh)> {
    let p = &CUTS[slot];
    let mut parts = vec![
        ("j_head", helmet(slot, p).build()),
        ("j_spine4", jacket(slot, p).build()),
    ];
    let mut base = Model::default();
    tailor(
        &mut base,
        &[
            [-3.62, 1., 3., 0.],
            [-2., 4., 7.61, 0.],
            [1., 4.8, 7.94, 0.],
            [7., 4.2, 6.6, 0.],
            [12., 4.36, 6.18, 0.],
        ],
        p.suit | Model::CLOTH,
    );
    tailor(
        &mut base,
        &[[2.3, 4.84, 7.84, 0.], [4.41, 4.72, 7.68, 0.]],
        WEB,
    );
    base.panel(V::new(3.32, 4.83, 0.), V::new(1.86, 0.56, 3.65), STEEL);
    base.panel(V::new(3.32, 5.13, 0.), V::new(1.35, 0.42, 2.7), RUBBER);
    for side in [-1., 1.] {
        base.panel(
            V::new(1.58, -0.45, 7.83 * side),
            V::new(5.11, 4., 1.89),
            WEB,
        );
        base.panel(
            V::new(2.7, -0.45, 8.7 * side),
            V::new(1.89, 4.32, 0.48),
            p.trim,
        );
    }
    parts.push(("pelvis", base.build()));
    let mut pair = |left, right, m: Model| {
        let l = m.build();
        let r = l
            .clone()
            .transformed_by(Transform::from_rotation(Quat::from_rotation_z(PI)));
        parts.extend([(left, l), (right, r)]);
    };
    let fabric = p.suit | Model::CLOTH;
    let mut leg = Model::default();
    tailor(
        &mut leg,
        &[
            [-3.4, 0.2, 0.2, 0.],
            [-2., 3.8, 3.4, 0.],
            [1., 4.81, 4.02, 0.],
            [5., 4.71, 4.05, 0.33],
            [10., 4.38, 3.64, 0.26],
            [12.7, 3.54, 3.38, 0.16],
            [13.48, 3.92, 3.62, 0.24],
            [15.1, 3.78, 3.52, 0.2],
            [16.89, 3., 2.88, 0.],
        ],
        fabric,
    );
    leg.panel(V::new(8.1, 0., -3.65), V::new(6.82, 5.25, 1.78), WEB);
    leg.panel(V::new(5.71, 0., -4.52), V::new(1.97, 5.51, 0.58), p.jacket);
    leg.panel(V::new(8.04, 0., -4.48), V::new(2.95, 0.86, 0.2), p.trim);
    pair("j_hip_le", "j_hip_ri", leg);

    let mut shin = Model::default();
    oval(&mut shin, V::ZERO, V::new(3.68, 3.36, 3.16), fabric);
    oval(&mut shin, V::Y * 2.48, V::new(3.12, 1.45, 2.8), RUBBER);
    for x in [-1., 0., 1.] {
        shin.panel(
            V::new(x, 3.8 - 0.13 * x * x, 0.),
            V::new(0.46, 0.4, 2.75),
            WEB,
        );
    }
    tailor(
        &mut shin,
        &[
            [0., 3., 2.88, 0.],
            [3., 3.78, 3.02, -0.52],
            [5., 3.62, 3.13, -0.63],
            [8., 3.16, 2.83, -0.35],
            [11., 2.75, 2.66, -0.26],
            [15., 2.35, 2.42, 0.],
        ],
        fabric,
    );
    tailor(
        &mut shin,
        &[
            [6.6, 3.61, 3.23, -0.3],
            [7., 3.78, 3.44, -0.3],
            [8.9, 3.47, 3.09, -0.3],
            [11.2, 2.96, 2.92, -0.17],
            [12., 3.09, 3.01, -0.14],
            [15.6, 2.68, 2.67, 0.],
        ],
        RUBBER,
    );
    tailor(
        &mut shin,
        &[[7.46, 3.81, 3.41, -0.29], [8.46, 3.63, 3.23, -0.29]],
        p.trim,
    );
    pair("j_knee_le", "j_knee_ri", shin);

    let mut boot = Model::default();
    tailor(
        &mut boot,
        &[
            [-2.5, 2.72, 2.43, 0.],
            [0., 3.12, 2.72, 0.51],
            [1., 4.88, 2.79, 1.97],
            [1.68, 5.94, 2.91, 3.2],
            [3.86, 6.05, 2.98, 3.28],
            [4.38, 5.92, 2.93, 3.3],
            [4.44, 0.1, 0.1, 3.3],
        ],
        RUBBER,
    );
    for y in -1..=5 {
        boot.panel(
            V::new(4.48, y as f32 * 1.53, 0.),
            V::new(0.54, 1.21, 4.15),
            WEB,
        );
    }
    for y in [2.9, 3.62, 4.33, 5.05] {
        boot.beam(
            V::new(0.51, y, -1.53),
            V::new(0.51, y + 0.45, 1.53),
            0.24,
            WEB,
        );
    }
    pair("j_ankle_le", "j_ankle_ri", boot);
    let mut sleeve = Model::default();
    tailor(
        &mut sleeve,
        &[
            [-2.9, 0.5, 0.5, 0.],
            [-1.82, 2.74, 2.55, 0.],
            [0.53, 3.32, 3.23, 0.],
            [2.83, 3.46, 3.26, 0.],
            [5.56, 3.1, 3., 0.],
            [8.72, 2.78, 2.8, 0.],
            [9.51, 3.03, 2.94, 0.],
            [11.8, 2.43, 2.48, 0.],
        ],
        p.jacket | Model::CLOTH,
    );
    tailor(
        &mut sleeve,
        &[[3.46, 3.49, 3.31, 0.], [5.27, 3.28, 3.19, 0.]],
        p.trim,
    );
    tailor(
        &mut sleeve,
        &[[4.29, 3.49, 3.32, 0.], [4.73, 3.47, 3.29, 0.]],
        TAPE,
    );
    pair("j_shoulder_le", "j_shoulder_ri", sleeve);

    let mut forearm = Model::default();
    oval(&mut forearm, V::ZERO, V::splat(2.72), WEB);
    tailor(
        &mut forearm,
        &[
            [-0.5, 2.36, 2.52, 0.],
            [1.42, 2.76, 2.7, 0.],
            [3.88, 2.69, 2.48, 0.],
            [6.16, 2.15, 2.21, 0.],
            [6.7, 2.3, 2.31, 0.],
            [9.61, 1.68, 1.82, 0.],
        ],
        fabric,
    );
    forearm.tube(V::X * 7., V::X * 9.04, 2.14, WEB);
    forearm.hoop(V::X * 8.74, V::X, 2.13, 0.14, p.trim);
    pair("j_elbow_le", "j_elbow_ri", forearm);

    let mut hand = Model::default();
    oval(&mut hand, V::X * 1.47, V::new(3.27, 1.34, 2.07), RUBBER);
    for i in 0..4 {
        let z = 1.54 - i as f32 * 1.04;
        let knuckle = V::new(3.4, -0.21, z);
        let curl = V::new(5.24, 0.21, z);
        hand.tube(knuckle, curl, 0.56, WEB);
        hand.tube(curl, V::new(5.41, 1.86, z), 0.55, RUBBER);
        oval(
            &mut hand,
            knuckle - V::Y * 0.72,
            V::new(0.83, 0.42, 0.5),
            WEB,
        );
    }
    hand.tube(
        V::new(0.4, 0., 1.37),
        V::new(2.68, 1.68, 2.04),
        0.79,
        RUBBER,
    );
    pair("j_wrist_le", "j_wrist_ri", hand);
    parts
}

struct Pattern {
    suit: u32,
    trim: u32,
    jacket: u32,
    width: f32,
    label: &'static str,
}

const CUTS: [Pattern; 4] = [
    Pattern {
        suit: 0x344551,
        trim: 0xfcb12b,
        jacket: 0xba6919,
        width: 0.92,
        label: "RADIO",
    },
    Pattern {
        suit: 0x124345,
        trim: 0x46b9b2,
        jacket: 0x296265,
        width: 1.1,
        label: "DIVE",
    },
    Pattern {
        suit: 0x49375a,
        trim: 0xcf81ec,
        jacket: 0x734c88,
        width: 1.,
        label: "ON AIR",
    },
    Pattern {
        suit: 0x344668,
        trim: RED,
        jacket: 0xdadad0,
        width: 0.94,
        label: "MEDIC",
    },
];

// Cross sections are (height along joint, depth, width, front offset).
// A rounded rectangular profile lets folds and seams carry across the
// contours of the anatomy. The end rings tuck inside adjacent garments.
fn tailor(m: &mut Model, rows: &[[f32; 4]], color: u32) {
    const N: u32 = 20;
    let mut points = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    let round = |v: f32| v.signum() * v.abs().powf(0.79);
    for (i, &[x, y, z, offset]) in rows.iter().enumerate() {
        for j in 0..N {
            let theta = TAU * j as f32 / N as f32;
            let (s, c) = theta.sin_cos();
            let gather = if color & Model::CLOTH != 0 {
                0.035 * (theta * 6. + x * 0.36).sin()
            } else {
                0.
            };
            points.push([
                x + gather,
                offset + round(c) * (y + gather),
                round(s) * (z + gather),
            ]);
            uv.push([0.5 + c * 0.48, 0.5 + s * 0.48]);
            if i > 0 {
                let a = (i as u32 - 1) * N + j;
                let b = (i as u32 - 1) * N + (j + 1) % N;
                indices.extend([a, b, a + N, b, b + N, a + N]);
            }
        }
    }
    m.add(
        Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_indices(Indices::U32(indices))
            .with_computed_smooth_normals(),
        V::ZERO,
        Quat::IDENTITY,
        color,
    );
}

fn oval(m: &mut Model, center: V, radii: V, color: u32) {
    let shape = Sphere::new(1.)
        .mesh()
        .uv(16, 9)
        .transformed_by(Transform::from_scale(radii));
    m.add(shape, center, Quat::IDENTITY, color);
}

fn cross(m: &mut Model, at: V, size: f32, tint: u32) {
    for (w, h) in [(1., 0.34), (0.34, 1.)] {
        m.panel(at, V::new(w * size, 0.1, h * size), tint);
    }
}

fn helmet(slot: usize, p: &Pattern) -> Model {
    let mut m = Model::default();
    let shell = [p.trim, BRASS, p.suit, TAPE][slot];
    // The balaclava seals inside a wraparound smoked lens.
    tailor(
        &mut m,
        &[
            [-2., 1.8, 2., 0.4],
            [-1., 3.4, 2.85, 0.4],
            [0.6, 4., 3.2, 0.3],
            [3., 4.1, 3.55, 0.2],
            [5., 3.7, 3.1, 0.1],
            [6.3, 1., 1., 0.],
        ],
        WEB,
    );
    tailor(
        &mut m,
        &[
            [1., 3.4, 3.1, 0.5],
            [1.35, 4., 3.65, 0.77],
            [2.7, 4.25, 3.9, 0.82],
            [3.98, 4.14, 3.75, 0.72],
            [4.3, 3.4, 3.1, 0.35],
        ],
        GLASS,
    );
    // Raised lip, gasket and crown. No illuminated eyes on living players.
    let brim = if slot == 3 { 5.8 } else { 4.65 };
    tailor(
        &mut m,
        &[
            [3.78, 4.4, 3.8, 0.45],
            [4.08, brim, 4.25, 0.7],
            [4.4, brim, 4.25, 0.7],
            [4.55, 4.35, 4., 0.3],
            [5.8, 3.8, 3.55, 0.12],
            [6.8, 2.3, 2.2, 0.],
            [7.05, 0.04, 0.04, 0.],
        ],
        shell,
    );
    tailor(
        &mut m,
        &[[4.7, 4.38, 4.08, 0.25], [5.16, 4.2, 3.95, 0.22]],
        if slot == 3 { RED } else { TAPE },
    );
    for side in [-1., 1.] {
        let ear = V::new(1.82, -0.42, 3.15 * side);
        let out = V::Z * side;
        let r = [1.66, 1.38, 2.23, 1.3][slot];
        m.tube(ear, ear + out * 1.54, r, RUBBER);
        m.tube(ear + out * 1.5, ear + out * 1.83, r * 0.88, p.trim);
        m.tube(
            ear + out * 1.8,
            ear + out * 1.95,
            r * 0.62,
            if slot == 1 { TAPE } else { STEEL },
        );
        if slot == 2 {
            m.hoop(ear + out * 1.95, out, 0.95, 0.09, p.suit);
            for (i, h) in [0.8, 1.45, 0.62].into_iter().enumerate() {
                m.panel(
                    ear + out * 2. + V::Y * (i as f32 - 1.) * 0.35,
                    V::new(h, 0.16, 0.13),
                    p.suit,
                );
            }
        }
    }
    match slot {
        0 | 2 => {
            // Fold-down broadcaster's boom and a padded spring headband.
            let boom = V::new(-0.72, 3.82, 3.4);
            m.tube(V::new(1.27, 0., 4.65), boom, 0.14, STEEL);
            m.tube(boom, V::new(-0.46, 4.68, 1.16), 0.14, STEEL);
            oval(
                &mut m,
                V::new(-0.46, 4.68, 1.16),
                V::new(0.46, 0.54, 0.8),
                RUBBER,
            );
            if slot == 2 {
                for side in [-1., 1.] {
                    m.beam(
                        V::new(2.8, -0.45, 4.64 * side),
                        V::new(6.43, -0.45, 3.48 * side),
                        0.62,
                        p.trim,
                    );
                    m.beam(
                        V::new(6.43, -0.45, 3.48 * side),
                        V::new(7.38, -0.45, 0.),
                        0.62,
                        p.trim,
                    );
                }
            } else {
                m.tube(V::new(5.48, 3.5, 0.), V::new(5.48, 4.65, 0.), 0.83, RUBBER);
                m.tube(V::new(5.48, 4.56, 0.), V::new(5.48, 4.72, 0.), 0.59, TAPE);
            }
        }
        1 => {
            // Compact rebreather with fluted intake, white temple guards.
            m.tube(V::new(-0.12, 2.7, 0.), V::new(-0.12, 5.15, 0.), 1.84, BRASS);
            m.tube(V::new(-0.12, 5., 0.), V::new(-0.12, 5.31, 0.), 1.42, RUBBER);
            for x in -2..=2 {
                m.panel(
                    V::new(x as f32 * 0.43 - 0.12, 5.35, 0.),
                    V::new(0.12, 0.14, 1.94),
                    STEEL,
                );
            }
            for side in [-1., 1.] {
                let a = V::new(-0.3, 4.1, side);
                let b = V::new(-1.85, 2.3, 3.78 * side);
                m.tube(a, b, 0.54, RUBBER);
                m.tube(b, V::new(0.6, -1., 4.02 * side), 0.54, RUBBER);
                m.beam(
                    V::new(0.2, 2.74, 3.45 * side),
                    V::new(4.2, 3.1, 3.61 * side),
                    0.51,
                    TAPE,
                );
            }
        }
        _ => cross(&mut m, V::new(5.65, 4.14, 0.), 1.9, RED),
    }
    m
}

fn jacket(slot: usize, p: &Pattern) -> Model {
    let mut m = Model::default();
    let w = p.width;
    tailor(
        &mut m,
        &[
            [-7., 3.31, 5.2 * w, 0.],
            [-5., 4.75, 6.76 * w, 0.],
            [-4.36, 4.82, 7.2 * w, 0.],
            [-3.9, 4.53, 7.11 * w, 0.],
            [0.2, 5.1, 7.91 * w, 0.42],
            [3.67, 5.31, 8.62 * w, 0.44],
            [6.45, 4.39, 8.52 * w, 0.04],
            [7.55, 3.9, 6.12 * w, 0.],
            [8.08, 3.5, 3.3, 0.],
        ],
        p.jacket | Model::CLOTH,
    );
    m.tube(V::X * 6.9, V::X * 11.1, 3.1, WEB);
    m.hoop(V::X * 8.4, V::X, 3.36, 0.62, p.trim);
    for side in [-1., 1.] {
        let z = side * 4.03 * w;
        // Buoyancy webbing follows the shoulders down both sides of the pack.
        let path = [
            (-5., 4.18),
            (1.7, 5.39),
            (5.4, 4.74),
            (7.6, 2.37),
            (7.84, -1.),
            (6.26, -3.52),
            (1., -4.9),
            (-5.1, -4.3),
        ];
        for pair in path.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|(x, y)| V::new(x, y, z));
            m.beam(a, b, 1.1, WEB);
        }
        m.panel(V::new(3.45, 5.63, z), V::new(1.6, 0.43, 1.6), STEEL);
        m.panel(V::new(3.45, 5.88, z), V::new(0.93, 0.18, 1.), RUBBER);
        m.panel(
            V::new(-1.4, 5.22, z),
            V::new(4.2, 2.22, 3.03),
            p.suit | Model::CLOTH,
        );
        m.panel(V::new(-0.22, 6.32, z), V::new(1.55, 0.47, 3.24), p.trim);
        m.panel(V::new(-1.15, 6.57, z), V::new(1.55, 0.32, 0.7), WEB);
        m.tube(V::new(-1.26, 6.67, z), V::new(-1.26, 6.86, z), 0.18, STEEL);
    }
    m.beam(V::new(-5., 5.1, 0.), V::new(3.7, 5.94, 0.), 0.23, STEEL);
    m.panel(V::new(3.7, 6., 0.), V::new(0.9, 0.33, 0.52), WEB);
    m.panel(V::new(2., 5.81, 0.), V::new(0.83, 0.25, 5.8), TAPE);
    let pack = V::new(0.4, -6.06, 0.);
    m.panel(pack, V::new(11.6, 3.65, 9.65), WEB);
    let label = V::new(4.3, -8.08, 0.);
    m.panel(label, V::new(2.65, 0.52, 9.75), RUBBER);
    let mut lettering = Model::default();
    lettering.sign(p.label, V::ZERO, V::X, 1.57, TAPE);
    m.add(
        lettering.build(),
        label - V::Y * 0.31,
        Quat::from_rotation_z(-PI * 0.5),
        TAPE,
    );
    match slot {
        0 => {
            // Field transceiver, aerial and ribbed dry-cell cassette.
            m.panel(V::new(-1.3, -7.96, 0.), V::new(7.38, 1.84, 9.55), p.trim);
            for i in 0..6 {
                m.panel(
                    V::new(-3.45 + i as f32 * 0.72, -8.93, -1.56),
                    V::new(0.29, 0.19, 4.62),
                    WEB,
                );
            }
            for x in [0.92, -1.12, -3.16] {
                m.tube(V::new(x, -8.84, 2.86), V::new(x, -9.51, 2.86), 0.68, RUBBER);
            }
            m.tube(V::new(5., -6., 4.), V::new(8., -6., 4.25), 0.62, BRASS);
            m.tube(V::new(8., -6., 4.25), V::new(19., -6., 5.2), 0.13, STEEL);
            m.tube(
                V::new(18., -6., 5.13),
                V::new(19.5, -6., 5.22),
                0.21,
                p.trim,
            );
        }
        1 => {
            for z in [-3.5, 3.5] {
                let at = V::new(-0.9, -8.95, z);
                m.tube(at - V::X * 6., at + V::X * 4., 2.31, p.trim);
                oval(&mut m, at + V::X * 4., V::new(1.6, 2.31, 2.31), p.trim);
                m.tube(at + V::X * 4.8, at + V::X * 6.6, 0.7, BRASS);
                for x in [-4.6, 2.] {
                    m.tube(at + V::X * x, at + V::X * (x + 0.82), 2.37, WEB);
                }
                m.panel(at - V::Y * 2.29, V::new(4.82, 0.19, 0.57), TAPE);
            }
        }
        2 => {
            // Pressed vinyl insignia and VU-meter lights.
            let disk = V::new(-1.2, -8.11, 0.);
            m.tube(disk, disk - V::Y * 0.66, 4.01, GLASS);
            for r in [2.2, 2.85, 3.46] {
                m.hoop(disk - V::Y * 0.65, V::Y, r, 0.066, p.trim);
            }
            m.tube(disk - V::Y * 0.65, disk - V::Y * 0.82, 1.5, p.trim);
            m.tube(disk - V::Y * 0.82, disk - V::Y * 0.91, 0.27, WEB);
        }
        _ => {
            m.panel(V::new(-1.25, -8., 0.), V::new(7.9, 1.84, 10.6), RED);
            cross(&mut m, V::new(-1.25, -8.96, 0.), 5.7, TAPE);
            for z in [-4.26, 4.26] {
                m.panel(V::new(-1.25, -8.97, z), V::new(8.03, 0.2, 0.53), TAPE);
            }
        }
    }
    m
}
