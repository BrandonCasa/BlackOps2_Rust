//! The Orpheum and the isolation ward sit above and below the transmitter.
//! Footprints use the bottom centre of a solid, like the original deck.
use super::{
    stage::rig::{Model, set_dressing},
    theatre, ward,
};
use bevy::prelude::*;

pub(super) const EDGE: f32 = 54.;
pub(super) const RISE: f32 = 2.4;
const START: f32 = 24.;
const LANDING: f32 = 30.;
const RUN: f32 = LANDING - START;
const WALL: f32 = 0.4;
const HEADROOM: f32 = 3.8;
const TOP: f32 = 6.;

pub(super) fn floor(x: f32) -> f32 {
    -x.signum() * RISE * ((x.abs() - START) / RUN).clamp(0., 1.)
}

fn at(side: f32, x: f32, z: f32) -> Vec3 {
    Vec3::new(side * x, -side * RISE, z)
}

fn walls(side: f32) -> impl Iterator<Item = (Vec3, Vec3)> {
    // Wide passages aligned with the central aisle and both service yards.
    [-1., 1.].into_iter().flat_map(move |facing| {
        [
            (at(side, 33., facing * 6.75), Vec3::new(WALL, TOP, 7.5)),
            (at(side, 49.5, facing * 6.75), Vec3::new(WALL, TOP, 7.5)),
            (at(side, 36., facing * 10.5), Vec3::new(6., TOP, WALL)),
            (at(side, 47.25, facing * 10.5), Vec3::new(4.5, TOP, WALL)),
        ]
    })
}

pub(super) fn props(side: f32) -> impl Iterator<Item = (Vec3, Vec3)> {
    let heights = if side < 0. {
        theatre::HEIGHTS
    } else {
        ward::HEIGHTS
    };
    [
        (37.5, -5.25),
        (37.5, 5.25),
        (46.5, -5.25),
        (46.5, 5.25),
        (36., -15.),
        (36., 15.),
        (46.5, -15.),
        (46.5, 15.),
    ]
    .into_iter()
    .zip(heights)
    .map(move |((x, z), h)| {
        let size = if f32::abs(z) < 10. {
            Vec3::new(3.3, h, 4.5)
        } else {
            Vec3::new(3.6, h, 3.)
        };
        (at(side, x, z), size)
    })
}

fn pylons(side: f32) -> impl Iterator<Item = (Vec3, Vec3)> {
    [-9., 9.].into_iter().map(move |z| {
        (
            Vec3::new(27. * side, (-side * RISE).min(0.), z),
            Vec3::new(3., 7., 3.6),
        )
    })
}

pub(super) fn obstacles(side: f32) -> impl Iterator<Item = (Vec3, Vec3)> {
    walls(side).chain(props(side)).chain(pylons(side))
}

fn roof(side: f32) -> (Vec3, Vec3) {
    (
        at(side, 41.25, 0.) + Vec3::Y * TOP,
        Vec3::new(16.5 + WALL, 0.3, 21. + WALL),
    )
}

pub(super) fn overhead(side: f32) -> impl Iterator<Item = (Vec3, Vec3)> {
    let up = Vec3::Y * HEADROOM;
    let h = TOP - HEADROOM;
    [
        roof(side),
        (at(side, 33., 0.) + up, Vec3::new(WALL, h, 6.)),
        (at(side, 49.5, 0.) + up, Vec3::new(WALL, h, 6.)),
        (at(side, 42., 10.5) + up, Vec3::new(6., h, WALL)),
        (at(side, 42., -10.5) + up, Vec3::new(6., h, WALL)),
    ]
    .into_iter()
}

// Slabs and rails follow the grade. Making a vertical prism with sloping
// top and bottom faces keeps both seams flush across their entire width.
pub(super) fn incline(side: f32, z: f32, width: f32, lower: f32, upper: f32) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        let x = side * if i & 1 == 0 { START } else { LANDING };
        Vec3::new(
            x,
            floor(x) + if i & 2 == 0 { lower } else { upper },
            z + if i & 4 == 0 { -width / 2. } else { width / 2. },
        )
    })
}

// Each room and apron is culled independently.
pub(super) fn hall(side: f32) -> Model {
    let mut m = Model::default();
    for (p, s) in walls(side).chain([roof(side)]) {
        m.panel(
            p + Vec3::Y * s.y * 0.5,
            s,
            if side < 0. { 0x502431 } else { 0x25424b },
        );
    }
    if side < 0. {
        theatre::dress(&mut m)
    } else {
        ward::dress(&mut m)
    }
    set_dressing::hall(&mut m, side);
    m
}

const IRON: u32 = 0x162635 | Model::METAL;
const BRASS: u32 = 0xb27139 | Model::METAL;
const WHITE: u32 = 0xe1e4cf;

pub(super) fn apron(side: f32) -> Model {
    let mut m = Model::default();
    let west = side < 0.;
    let paint = if west { 0xbf5534 } else { 0x258687 };
    let accent = if west { 0x1ffb542 } else { 0x144ffde };
    let deck = at(side, 42., 0.);
    m.panel(
        deck - Vec3::Y * 0.4,
        Vec3::new(24., 0.8, 40.),
        (if west { 0x61463f } else { 0x385369 }) | Model::DECK,
    );
    let grade = Quat::from_rotation_z(-RISE.atan2(RUN));
    let ramp = Vec3::new(side * 27., -side * RISE * 0.5, 0.);
    let length = RUN.hypot(RISE);
    m.add(
        Cuboid::new(length, 0.65, 40.).into(),
        ramp - grade * Vec3::Y * 0.325,
        grade,
        0x38495b | Model::DECK,
    );
    for i in -6..=6 {
        let z = i as f32 * 3.;
        let c = ramp + Vec3::Z * z;
        m.add(Cuboid::new(length, 0.026, 0.19).into(), c, grade, IRON);
        for j in -3..=3 {
            let p = c + grade * Vec3::new(j as f32 * 0.91, 0.014, 0.);
            m.add(
                Cuboid::new(0.44, 0.018, 0.1).into(),
                p,
                grade,
                if i % 2 == 0 { accent } else { BRASS },
            );
        }
    }

    // Four cable towers frame the approaches. Lamps at their feet point
    // toward the two different venues even in the middle of the storm.
    for (base, size) in pylons(side) {
        let cap = base + Vec3::Y * size.y;
        m.panel(base + Vec3::Y * size.y * 0.5, size, IRON);
        for i in 0..7 {
            m.panel(
                cap - Vec3::Y * (0.15 + i as f32 * 0.91),
                Vec3::new(3.08, 0.094, 3.68),
                BRASS,
            );
        }
        for facing in [-1., 1.] {
            let face = cap + Vec3::Z * facing * 1.86;
            m.sign(
                if west { "FM" } else { "ICU" },
                face - Vec3::Y * 1.6,
                Vec3::Z * facing,
                0.63,
                accent,
            );
            let plate = cap + Vec3::X * 1.56 * facing;
            m.panel(plate - Vec3::Y * 1.35, Vec3::new(0.14, 2.68, 3.2), paint);
            m.sign(
                if west { "87" } else { "09" },
                plate + Vec3::X * 0.09 * facing - Vec3::Y * 1.27,
                Vec3::X * facing,
                1.,
                accent,
            );
            for end in [-1., 1.] {
                let post = cap + Vec3::new(1.44 * facing, 0.3, 1.74 * end);
                m.tube(post - Vec3::Y * 6.2, post, 0.105, BRASS);
                m.tube(post - Vec3::Y * 3.92, post - Vec3::Y * 3., 0.117, accent);
            }
        }
        m.panel(cap + Vec3::Y * 0.12, Vec3::new(3.6, 0.24, 4.), paint);
        let foot = cap + Vec3::Y * 0.2;
        for (r, a, b, c) in [
            (0.82, 0., 0.32, IRON),
            (0.63, 0.32, 1.15, accent),
            (0.77, 1.15, 1.32, BRASS),
            (0.05, 1.32, 4., IRON),
            (0.085, 4., 4.27, 0x1ff3123),
        ] {
            m.tube(foot + Vec3::Y * a, foot + Vec3::Y * b, r, c);
        }
        for i in 0..=4 {
            m.hoop(
                foot + Vec3::Y * (0.32 + i as f32 * 0.21),
                Vec3::Y,
                0.66,
                0.028,
                IRON,
            );
        }
    }
    let height = ramp.y.abs() - side * RISE * 0.5 + 4.82;
    for x in [-0.67, 0.67] {
        let point = Vec3::new(side * 27. + x, height, 0.);
        for i in 0..=12 {
            let p = point + Vec3::Z * (1.5 * i as f32 - 9.);
            if i < 12 {
                m.beam(p, p + Vec3::Z * 1.5, 0.13, BRASS);
            }
            let lift = Vec3::Y * 0.8;
            if i < 12 {
                m.beam(p + lift, p + lift + Vec3::Z * 1.5, 0.13, IRON);
                m.beam(p, p + Vec3::Z * 1.5 + lift, 0.088, paint);
            }
            if i % 3 == 0 {
                m.panel(p - Vec3::Y * 0.13, Vec3::new(0.48, 0.18, 0.61), IRON);
                m.panel(p - Vec3::Y * 0.24, Vec3::new(0.41, 0.05, 0.52), accent);
            }
        }
    }

    // Lifebelts, alternating obstruction lights and storm lanterns.
    let mut rail = |a: Vec3, b: Vec3, n: Vec3, count: i32| {
        for (y, w, ink) in [
            (0.11, 0.2, IRON),
            (0.53, 0.052, WHITE),
            (1.08, 0.082, paint),
        ] {
            m.beam(a + Vec3::Y * y, b + Vec3::Y * y, w, ink);
        }
        for i in 0..count {
            let p = a.lerp(b, i as f32 / count as f32);
            m.beam(p, p + Vec3::Y * 1.12, 0.09, BRASS);
            if i % 4 == 1 {
                let q = p + n * 0.19;
                m.tube(p, q, 0.12, IRON);
                m.tube(q - Vec3::Y * 0.65, q + Vec3::Y * 2.45, 0.083, IRON);
                for (bottom, h, r, c) in [
                    (2.25, 0.18, 0.23, BRASS),
                    (2.43, 0.48, 0.165, accent),
                    (2.91, 0.09, 0.22, IRON),
                ] {
                    m.tube(q + Vec3::Y * bottom, q + Vec3::Y * (bottom + h), r, c);
                }
            } else if i % 4 == 2 {
                let hook = p + (b - a) / count as f32 * 0.5 - n * 0.074 + Vec3::Y * 0.63;
                m.hoop(hook, n, 0.33, 0.079, 0xd13a25);
                for v in [Vec3::Y, Vec3::Y.cross(n), Vec3::NEG_Y, n.cross(Vec3::Y)] {
                    m.beam(hook + v * 0.255, hook + v * 0.4, 0.107, WHITE);
                }
            }
        }
    };
    for sign in [-1., 1.] {
        let z = 19.92 * sign;
        let normal = Vec3::Z * sign;
        rail(
            Vec3::new(START * side, 0., z),
            at(side, LANDING, z),
            normal,
            3,
        );
        rail(at(side, LANDING, z), at(side, EDGE, z), normal, 12);
    }
    rail(
        at(side, 53.92, -20.),
        at(side, 53.92, 20.),
        Vec3::X * side,
        20,
    );

    set_dressing::yard(&mut m, side);
    let normal = Vec3::X * side;
    for (z, label) in [(-6., if west { "M1927" } else { "GALIL" }), (6., "FUSE")] {
        let p = at(side, 49.72, z);
        m.panel(p + Vec3::Y * 1.62, Vec3::new(0.085, 2.56, 3.65), IRON);
        m.sign(
            label,
            p + Vec3::Y * 2.5 + normal * 0.06,
            normal,
            0.38,
            accent,
        );
        for s in [-1., 1.] {
            m.panel(
                p + Vec3::Y * 1.55 + Vec3::Z * s * 1.72,
                Vec3::new(0.16, 2.1, 0.055),
                accent,
            );
        }
        if z > 0. {
            for i in 0..3 {
                let q = p + normal * (1. + i as f32 * 0.9) + Vec3::Y * 0.016;
                for s in [-1., 1.] {
                    m.beam(
                        q + normal * 0.22,
                        q - normal * 0.22 + Vec3::Z * s * 0.45,
                        0.04,
                        accent,
                    );
                }
            }
        }
    }
    m
}

#[test]
fn indoor_and_outdoor_scenery_has_finite_indexed_surfaces() {
    use bevy::mesh::VertexAttributeValues;
    for side in [-1., 1.] {
        for model in [hall(side), apron(side)] {
            let mesh = model.build();
            for key in [Mesh::ATTRIBUTE_NORMAL, Mesh::ATTRIBUTE_POSITION] {
                let Some(VertexAttributeValues::Float32x3(attribute)) = mesh.attribute(key) else {
                    panic!("missing vertex data")
                };
                assert!(attribute.iter().flatten().all(|v| v.is_finite()));
            }
            assert!(
                mesh.indices()
                    .unwrap()
                    .iter()
                    .all(|i| i < mesh.count_vertices())
            );
        }
    }
}
