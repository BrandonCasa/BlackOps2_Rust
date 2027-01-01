//! The stern gallery. Both approaches and the deck share one continuous
//! height function for rendering, collision and walker navigation.
use super::stage::{self, rig::Model};
use crate::gameplay::SessionEntity;
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::prelude::*;
use bevy_pbr::MeshMaterial3d;

const HEIGHT: f32 = 3.;
const HALF: f32 = 9.;
const RUN: f32 = 7.5;
const FRONT: f32 = 16.76;
const REAR: f32 = 20.;
pub(super) const HARPOON: Vec3 = Vec3::new(0., HEIGHT + 1.29, REAR - 0.62);
pub(super) const PULSE: Vec3 = Vec3::new(6., HEIGHT + 1.21, REAR - 0.65);

pub(super) fn height(x: f32) -> f32 {
    (1. - (x.abs() - HALF) / RUN).clamp(0., 1.) * HEIGHT
}

// The gallery is just behind the starting position, but reaching the floor
// means walking to the end of a ramp, then doubling back around the shutters.
pub(super) fn across_shutters(a: Vec3, b: Vec3) -> bool {
    (a.z < FRONT) != (b.z < FRONT) && a.x.abs().max(b.x.abs()) < HALF + RUN
}

pub(super) fn lane(p: Vec3) -> Option<Vec3> {
    if p.x.abs() >= 24. {
        Some(p.with_y(super::wings::floor(p.x)))
    } else if p.z >= FRONT {
        Some(p.with_y(height(p.x)))
    } else if p.z > FRONT - 0.55 && p.x.abs() < HALF + RUN + 0.55 {
        None
    } else {
        Some(p)
    }
}

pub(super) fn collision(commands: &mut Commands) {
    use crate::assets::{MapRoot, WorldCollider, WorldContents, world_collision_layers};
    use crate::movement::physics::SurfaceFlags;
    use avian3d::prelude::{Collider, RigidBody};

    let mut hull = |pose, collider| {
        commands.spawn((
            MapRoot,
            WorldCollider,
            WorldContents(1),
            world_collision_layers(1),
            SurfaceFlags(13 << 20),
            RigidBody::Static,
            collider,
            pose,
        ));
    };
    hull(
        Transform::from_xyz(0., HEIGHT * 0.5, (REAR + FRONT) * 0.5),
        Collider::cuboid(HALF * 2., HEIGHT, REAR - FRONT),
    );
    for side in [-1., 1.] {
        let x = side * HALF;
        let tip = side * (HALF + RUN);
        let points = [FRONT, REAR].map(|z| {
            [
                Vec3::new(x, 0., z),
                Vec3::new(x, HEIGHT, z),
                Vec3::new(tip, 0., z),
            ]
        });
        hull(
            Transform::IDENTITY,
            Collider::convex_hull(points.as_flattened()).expect("triangular ramp"),
        );
    }
    for center in [HARPOON, PULSE] {
        hull(
            Transform::from_xyz(center.x, HEIGHT + 1., REAR - 0.22),
            Collider::cuboid(if center.x == 0. { 3.6 } else { 1.65 }, 2., 0.44),
        );
    }
}

const LAMP: u32 = 0x1000000;
const BLACK: u32 = 0x11242e;
const IRON: u32 = 0x365061 | Model::METAL;
const WHITE: u32 = 0xdde5d8;
const GOLD: u32 = 0xffb42f;
const RED: u32 = 0xff4b28;
const BRASS: u32 = 0xaa602b | Model::METAL;
const ICE: u32 = 0x45e4fa;

fn gallery() -> Model {
    let mut m = Model::default();
    let center = (FRONT + REAR) * 0.5;
    m.panel(
        Vec3::new(0., 1.49, center),
        Vec3::new(18., 2.98, REAR - FRONT),
        IRON,
    );
    // Steel access shutters, wheel locks, riveted frames and inset portholes.
    for i in -2..=2 {
        let x = i as f32 * 3.6;
        let q = Vec3::new(x, 1.32, FRONT);
        m.panel(q, Vec3::new(3.4, 2.52, 0.07), BLACK);
        for side in [-1., 1.] {
            m.panel(
                q + Vec3::X * side * 1.59,
                Vec3::new(0.14, 2.68, 0.16),
                BRASS,
            );
            for j in 0..5 {
                m.panel(
                    q + Vec3::new(1.59 * side, j as f32 * 0.54 - 1.08, -0.091),
                    Vec3::new(0.067, 0.067, 0.043),
                    WHITE,
                );
            }
        }
        if i == 0 {
            for n in 0..11 {
                m.panel(
                    Vec3::new(x, 0.15 + n as f32 * 0.207, FRONT - 0.045),
                    Vec3::new(2.9, 0.17, 0.044),
                    if n == 1 { GOLD } else { IRON },
                );
            }
            m.sign(
                "DECK",
                Vec3::new(0., 2.15, FRONT - 0.105),
                Vec3::NEG_Z,
                0.42,
                ICE,
            );
        } else {
            for j in [-1., 1.] {
                let c = q + Vec3::new(0.73 * j, 0.13, -0.07);
                m.panel(c, Vec3::new(1.36, 2.1, 0.04), IRON);
                m.hoop(c + Vec3::Y * 0.36, Vec3::Z, 0.35, 0.05, BRASS);
                m.tube(
                    c + Vec3::Y * 0.36,
                    c + Vec3::new(0., 0.36, -0.03),
                    0.31,
                    ICE | LAMP,
                );
                for k in [-1., 0., 1.] {
                    let r = c + Vec3::new(k * 0.15, 0.36, -0.068);
                    m.beam(r - Vec3::Y * 0.3, r + Vec3::Y * 0.3, 0.032, BLACK);
                }
                for n in 0..5 {
                    m.panel(
                        c + Vec3::new(0., -0.35 - n as f32 * 0.09, -0.038),
                        Vec3::new(0.9, 0.049, 0.03),
                        BLACK,
                    );
                }
            }
        }
    }
    for i in -9..9 {
        m.panel(
            Vec3::new(i as f32 + 0.5, HEIGHT - 0.025, center),
            Vec3::new(0.989, 0.05, REAR - FRONT),
            BLACK,
        );
    }
    for side in [-1., 1.] {
        // Narrow grating treads follow the walkable ramp, with copper ribs
        // and a solid skirt that occludes the space beneath the incline.
        for i in 0..30 {
            let x = side * (HALF + (i as f32 + 0.5) * RUN / 30.);
            let h = height(x);
            m.panel(
                Vec3::new(x, h * 0.5, center),
                Vec3::new(0.25, h, REAR - FRONT),
                IRON,
            );
            m.panel(
                Vec3::new(x, h, center),
                Vec3::new(0.07, 0.027, REAR - FRONT),
                if i % 4 == 0 { GOLD } else { BLACK },
            );
            if i % 4 == 0 {
                m.panel(Vec3::new(x, h * 0.5, FRONT), Vec3::new(0.06, h, 0.1), BRASS);
                m.panel(
                    Vec3::new(x, h + 0.019, FRONT + 0.21),
                    Vec3::new(0.15, 0.025, 0.14),
                    ICE | LAMP,
                );
            }
        }
        for (z, paint) in [(FRONT + 0.06, GOLD), (REAR - 0.02, BLACK)] {
            let a = Vec3::new(0., HEIGHT, z);
            let b = a + Vec3::X * (side * HALF);
            let c = Vec3::new(side * (HALF + RUN), 0., z);
            for (start, end) in [(a, b), (b, c)] {
                m.beam(start, end, 0.085, paint);
                if z > center {
                    for y in [0.6, 1.1] {
                        m.beam(start + Vec3::Y * y, end + Vec3::Y * y, 0.08, GOLD);
                    }
                    for j in 0..6 {
                        let foot = start.lerp(end, j as f32 / 6.);
                        m.beam(foot, foot + Vec3::Y * 1.13, 0.1, IRON);
                    }
                }
            }
        }
    }
    // The harpoon rack and the strike controller are visible from the deck.
    for (p, width, title, accent) in [(HARPOON, 3.6, "TORPEDO", ICE), (PULSE, 1.65, "PULSE", GOLD)]
    {
        let origin = Vec3::new(p.x, HEIGHT, REAR - 0.22);
        m.panel(origin + Vec3::Y, Vec3::new(width, 2., 0.44), IRON);
        m.panel(
            origin + Vec3::new(0., 1.17, -0.22),
            Vec3::new(width - 0.13, 1.22, 0.04),
            BLACK,
        );
        m.panel(
            origin + Vec3::Y * 2.09,
            Vec3::new(width + 0.14, 0.55, 0.49),
            BLACK,
        );
        m.sign(
            title,
            origin + Vec3::new(0., 2.09, -0.27),
            Vec3::NEG_Z,
            0.32,
            accent,
        );
        for j in [-1., 1.] {
            m.panel(
                origin + Vec3::new((width * 0.5 - 0.13) * j, 1.13, -0.25),
                Vec3::new(0.042, 1.17, 0.042),
                accent | LAMP,
            );
        }
    }
    for n in 0..6 {
        let q = PULSE + Vec3::new(-0.4 + n as f32 * 0.16, -0.24, 0.145);
        m.panel(q, Vec3::new(0.11, 0.08, 0.046), RED | LAMP);
    }
    for radius in [0.15, 0.22, 0.29] {
        m.hoop(
            PULSE + Vec3::new(0., 0.19, 0.15),
            Vec3::Z,
            radius,
            0.018,
            GOLD | LAMP,
        );
    }
    m
}

pub(super) fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<stage::Surface>>,
) {
    commands.spawn((
        SessionEntity,
        Name::new("Stern gallery"),
        Mesh3d(meshes.add(gallery().build())),
        MeshMaterial3d(surfaces.add(stage::surface(Color::WHITE))),
    ));
}

#[test]
fn gallery_geometry_covers_the_walkable_span() {
    use bevy::mesh::VertexAttributeValues;
    let mesh = gallery().build();
    let Some(VertexAttributeValues::Float32x3(points)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!()
    };
    assert!(points.iter().flatten().all(|v| v.is_finite()));
    for side in [-1., 1.] {
        for i in 0..=11 {
            let x = i as f32 * side * 1.5;
            assert!(
                points
                    .iter()
                    .any(|p| (p[0] - x).abs() < 0.3 && (p[1] - height(x)).abs() < 0.12)
            );
        }
    }
}
