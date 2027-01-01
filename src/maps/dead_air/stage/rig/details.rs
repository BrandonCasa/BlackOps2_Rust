//! Turned fittings and formed conduit shared by the machinery on the deck.
//! Distances in this module are metres, including profile coordinates.
use super::Model;
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::f32::consts::{PI, TAU};

const DARK: u32 = Model::MACHINED | 0x182127;
const SILVER: u32 = Model::MACHINED | 0xb2b8b2;
const BRONZE: u32 = Model::MACHINED | 0xc88639;
const INK: u32 = Model::CERAMIC | 0x182328;
const HOT: u32 = Model::CERAMIC | 0xba381f;

#[derive(Default)]
struct Skin {
    points: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    triangles: Vec<u32>,
}

impl Skin {
    fn vertex(&mut self, point: Vec3, normal: Vec3, u: f32, v: f32) {
        self.points.push(point.to_array());
        self.normals.push(normal.to_array());
        self.uv.push([u, v]);
    }

    fn finish(self, model: &mut Model, paint: u32) {
        if self.triangles.is_empty() {
            return;
        }
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_indices(Indices::U32(self.triangles));
        model.add(mesh, Vec3::ZERO, Quat::IDENTITY, paint);
    }
}

impl Model {
    /// Revolve an (axial distance, radius) section. Traversing backwards
    /// forms the inside of a hollow part. Split hard edges at 80 degrees
    /// and blend the other rings, including the join of a closed profile.
    pub(in crate::maps::dead_air) fn lathe(
        &mut self,
        center: Vec3,
        axis: Vec3,
        profile: &[(f32, f32)],
        paint: u32,
    ) {
        let axis = axis.normalize();
        let u = axis.any_orthonormal_vector();
        let v = axis.cross(u);
        let radius = profile.iter().map(|&(_, r)| r).fold(0., f32::max);
        let sides = match radius {
            r if r >= 0.34 => 80,
            r if r >= 0.16 => 64,
            r if r >= 0.065 => 48,
            _ => 32,
        };
        let curve: Vec<Vec2> = profile.iter().map(|&(x, r)| Vec2::new(x, r)).collect();
        let normals: Vec<_> = curve
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).normalize_or_zero().perp())
            .collect();
        let closed = curve.first() == curve.last();
        let mut len = 0.;
        let mut mesh = Skin::default();
        for (i, pair) in curve.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let step = a.distance(b);
            if step <= f32::EPSILON || (a.y == 0. && b.y == 0.) {
                continue;
            }
            let face = normals[i];
            let blend = |other: Vec2| {
                if other.dot(face) > 0.17365 {
                    (other + face).normalize()
                } else {
                    face
                }
            };
            let begin = if i > 0 || closed {
                blend(normals[(i + normals.len() - 1) % normals.len()])
            } else {
                face
            };
            let end = if i + 1 < normals.len() || closed {
                blend(normals[(i + 1) % normals.len()])
            } else {
                face
            };
            let base = mesh.points.len() as u32;
            for j in 0..=sides {
                let t = j as f32 / sides as f32;
                let (sin, cos) = (t * TAU).sin_cos();
                let radial = u * cos + v * sin;
                let point = |p: Vec2| center + axis * p.x + radial * p.y;
                let normal = |n: Vec2| axis * n.x + radial * n.y;
                mesh.vertex(point(a), normal(begin), len, t * TAU * radius);
                mesh.vertex(point(b), normal(end), len + step, t * TAU * radius);
                if j == sides {
                    continue;
                }
                let k = base + 2 * j;
                if a.y > 0. {
                    mesh.triangles.extend([k, k + 2, k + 1]);
                }
                if b.y > 0. {
                    mesh.triangles.extend([k + 1, k + 2, k + 3]);
                }
            }
            len += step;
        }
        mesh.finish(self, paint);
    }

    /// Smooth hose with an untwisted cross section. Both ends land exactly
    /// on their fittings, even if a control handle shares its anchor.
    pub(in crate::maps::dead_air) fn hose(
        &mut self,
        [a, b, c, d]: [Vec3; 4],
        radius: f32,
        paint: u32,
    ) {
        let mut mesh = Skin::default();
        let length = a.distance(b) + b.distance(c) + c.distance(d);
        let steps = ((length * 16.).ceil() as u32).clamp(8, 36);
        let sides = if radius > 0.038 { 28 } else { 16 };
        let mut tangent = (b - a).normalize_or((d - a).normalize_or(Vec3::Y));
        let mut up = tangent.any_orthonormal_vector();
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let left = a.lerp(b, t).lerp(b.lerp(c, t), t);
            let right = b.lerp(c, t).lerp(c.lerp(d, t), t);
            let point = left.lerp(right, t);
            tangent = (right - left).normalize_or(tangent);
            let across = tangent
                .cross(up)
                .normalize_or(tangent.any_orthonormal_vector());
            up = across.cross(tangent);
            for j in 0..=sides {
                let v = j as f32 / sides as f32;
                let (sin, cos) = (v * TAU).sin_cos();
                let radial = up * cos + across * sin;
                mesh.vertex(
                    point + radial * radius,
                    radial,
                    t * length,
                    v * TAU * radius,
                );
                if i < steps && j < sides {
                    let k = i * (sides + 1) + j;
                    let n = k + sides + 1;
                    mesh.triangles.extend([k, k + 1, n, n, k + 1, n + 1]);
                }
            }
        }
        mesh.finish(self, paint);
    }

    /// Slotted hex head with a dished washer. Its origin is the surface
    /// plane and it projects by 0.52 radii.
    pub(in crate::maps::dead_air) fn fastener(
        &mut self,
        center: Vec3,
        axis: Vec3,
        radius: f32,
        paint: u32,
    ) {
        let n = axis.normalize();
        let turn = (center.x * 23. + center.y * 41. + center.z * 2.).sin() * PI;
        let q = Quat::from_rotation_arc(Vec3::Y, n) * Quat::from_rotation_y(turn);
        let disc = |r: f32, h: f32, sides: u32| {
            Cylinder::new(r * radius, h * radius)
                .mesh()
                .resolution(sides)
                .build()
        };
        self.add(disc(1., 0.18, 20), center + n * radius * 0.07, q, DARK);
        self.add(disc(0.77, 0.37, 6), center + n * radius * 0.32, q, paint);
        self.add(
            Cuboid::new(radius * 1.03, radius * 0.05, radius * 0.18).into(),
            center + n * radius * 0.505,
            q,
            INK,
        );
    }

    /// Brass pressure gauge. The centre is on the face of the dial.
    pub(in crate::maps::dead_air) fn gauge(&mut self, center: Vec3, axis: Vec3, radius: f32) {
        let n = axis.normalize();
        let x = Vec3::Y.cross(n).normalize_or(Vec3::X);
        let y = n.cross(x);
        let p = |u: f32, v: f32, z: f32| center + radius * (x * u + y * v + n * z);
        let mut ring = |points: &[(f32, f32)], paint| {
            let shape: Vec<_> = points
                .iter()
                .map(|&(d, r)| (d * radius, r * radius))
                .collect();
            self.lathe(center, n, &shape, paint);
        };
        ring(
            &[
                (-0.45, 0.),
                (-0.45, 0.88),
                (-0.35, 0.97),
                (-0.04, 0.97),
                (0., 0.90),
                (0., 0.),
            ],
            DARK,
        );
        ring(
            &[
                (-0.10, 0.83),
                (-0.10, 0.96),
                (-0.07, 1.),
                (0.07, 1.),
                (0.12, 0.94),
                (0.12, 0.86),
                (0.06, 0.81),
                (-0.10, 0.83),
            ],
            BRONZE,
        );
        ring(
            &[(0., 0.82), (0.009, 0.82), (0.009, 0.)],
            0xf6e9bc | Model::CERAMIC,
        );
        let radial = |angle: f32| x * angle.sin() + y * angle.cos();
        let dial = |dir: Vec3, d: f32, z: f32| center + radius * (dir * d + n * z);
        for i in -16..=16 {
            let d = radial(i as f32 * 0.139);
            let (r, w) = if i % 4 == 0 {
                (0.52, 0.034)
            } else {
                (0.63, 0.019)
            };
            self.beam(
                dial(d, r, 0.021),
                dial(d, 0.735, 0.021),
                w * radius,
                if i > 10 { HOT } else { INK },
            );
        }
        for i in 11..16 {
            self.beam(
                dial(radial(i as f32 * 0.139), 0.762, 0.025),
                dial(radial((i + 1) as f32 * 0.139), 0.762, 0.025),
                radius * 0.041,
                HOT,
            );
        }
        let needle = radial(0.85 * (center.x * 11. + center.y * 5.).cos());
        self.beam(
            dial(needle, -0.18, 0.053),
            dial(needle, 0.61, 0.053),
            radius * 0.048,
            HOT,
        );
        self.tube(p(0., 0., 0.02), p(0., 0., 0.086), radius * 0.099, INK);
        self.tube(p(0., 0., 0.086), p(0., 0., 0.092), radius * 0.05, SILVER);
        for v in [-0.44, -0.51] {
            self.beam(p(-0.155, v, 0.025), p(0.155, v, 0.025), radius * 0.023, INK);
        }
    }
}
