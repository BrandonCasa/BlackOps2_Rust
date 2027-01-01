//! Cold-formed housings, turned bells and bent tubing in millimetres.
//! All faces are indexed and can share the same per-part material draw.
use super::Model;
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::f32::consts::TAU;

#[derive(Default)]
struct Skin {
    vertices: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Skin {
    fn vertex(&mut self, p: Vec3, normal: Vec3, uv: Vec2) {
        self.vertices.push(p.to_array());
        self.normals.push(normal.to_array());
        self.uv.push(uv.to_array());
    }

    // Split along each crease. The normal is constant across a machined
    // facet, including when the side profile runs diagonally in two axes.
    fn face(&mut self, points: &[Vec3]) {
        let x = (points[1] - points[0]).normalize();
        let normal = x.cross(points[2] - points[0]).normalize();
        let y = normal.cross(x);
        let base = self.vertices.len() as u32;
        for (i, &point) in points.iter().enumerate() {
            let p = point - points[0];
            self.vertex(point, normal, Vec2::new(x.dot(p), y.dot(p)) / 48.);
            if i > 1 {
                self.indices
                    .extend([base, base + i as u32 - 1, base + i as u32]);
            }
        }
    }

    fn add_to(self, model: &mut Model, finish: u32) {
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.vertices)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_indices(Indices::U32(self.indices));
        model.add(mesh, Vec3::ZERO, Quat::IDENTITY, finish);
    }
}

/// Extrude a convex cheek plate about Z. The miter follows the local angle,
/// so long edges and little corner cuts both have the same highlight width.
pub(super) fn cheek(
    m: &mut Model,
    z: f32,
    depth: f32,
    bevel: f32,
    outline: &[(f32, f32)],
    finish: u32,
) {
    let mut shape: Vec<_> = outline.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    let count = shape.len();
    let area: f32 = (0..count)
        .map(|i| shape[i].perp_dot(shape[(i + 1) % count]))
        .sum();
    if area < 0. {
        shape.reverse();
    }
    let bevel = bevel.clamp(0., depth * 0.45);
    let inset: Vec<_> = (0..count)
        .map(|i| {
            let a = (shape[i] - shape[(i + count - 1) % count]).normalize();
            let b = (shape[(i + 1) % count] - shape[i]).normalize();
            let normal = (a + b).normalize().perp();
            shape[i] + normal * bevel / normal.dot(a.perp()).max(0.38)
        })
        .collect();
    let mut mesh = Skin::default();
    let edge = depth * 0.5 - bevel;
    for i in 0..count {
        let j = (i + 1) % count;
        mesh.face(&[
            shape[i].extend(z - edge),
            shape[j].extend(z - edge),
            shape[j].extend(z + edge),
            shape[i].extend(z + edge),
        ]);
        if bevel > 0. {
            mesh.face(&[
                shape[i].extend(z + edge),
                shape[j].extend(z + edge),
                inset[j].extend(z + depth * 0.5),
                inset[i].extend(z + depth * 0.5),
            ]);
            mesh.face(&[
                shape[j].extend(z - edge),
                shape[i].extend(z - edge),
                inset[i].extend(z - depth * 0.5),
                inset[j].extend(z - depth * 0.5),
            ]);
        }
    }
    mesh.face(
        &inset
            .iter()
            .map(|p| p.extend(z + depth * 0.5))
            .collect::<Vec<_>>(),
    );
    mesh.face(
        &inset
            .iter()
            .rev()
            .map(|p| p.extend(z - depth * 0.5))
            .collect::<Vec<_>>(),
    );
    mesh.add_to(m, finish);
}

/// Turn a profile of (axial X, centre Y, radius) around the bore. Traverse
/// the exterior from breech to muzzle and the inner wall in reverse.
pub(super) fn bell(m: &mut Model, profile: &[(f32, f32, f32)], finish: u32) {
    const SIDES: u32 = 32;
    let mut mesh = Skin::default();
    let mut distance = 0.;
    for pair in profile.windows(2) {
        let (x, y, r) = pair[0];
        let (end, offset, radius) = pair[1];
        let dx = end - x;
        let dy = offset - y;
        let dr = radius - r;
        let length = Vec3::new(dx, dy, dr).length();
        let base = mesh.vertices.len() as u32;
        for i in 0..=SIDES {
            let v = i as f32 / SIDES as f32;
            let (sin, cos) = (v * TAU).sin_cos();
            let radial = Vec3::new(0., cos, sin);
            let normal = (radial * dx - Vec3::X * (dr + dy * cos)).normalize();
            mesh.vertex(
                Vec3::new(x, y, 0.) + r * radial,
                normal,
                Vec2::new(distance / 48., v),
            );
            mesh.vertex(
                Vec3::new(end, offset, 0.) + radius * radial,
                normal,
                Vec2::new((distance + length) / 48., v),
            );
            if i < SIDES {
                let j = base + 2 * i;
                mesh.indices.extend([j, j + 2, j + 1, j + 1, j + 2, j + 3]);
            }
        }
        distance += length;
    }
    mesh.add_to(m, finish);
}

/// Sweep a six-sided conductor along a centreline using parallel transport.
pub(super) fn trim(m: &mut Model, path: &[Vec3], radius: f32, finish: u32) {
    let mut mesh = Skin::default();
    let mut normal = (path[1] - path[0]).normalize().any_orthonormal_vector();
    let mut distance = 0.;
    for (i, point) in path.iter().enumerate() {
        let prev = path[i.saturating_sub(1)];
        let next = path[(i + 1).min(path.len() - 1)];
        let tangent = (next - prev).normalize();
        let binormal = tangent
            .cross(normal)
            .normalize_or(tangent.any_orthonormal_vector());
        normal = binormal.cross(tangent);
        distance += point.distance(prev);
        for k in 0..=6 {
            let (s, c) = (TAU * k as f32 / 6.).sin_cos();
            let axis = normal * c + binormal * s;
            mesh.vertex(
                *point + axis * radius,
                axis,
                Vec2::new(distance / 24., k as f32 / 6.),
            );
            if i != 0 && k < 6 {
                let j = (i as u32 - 1) * 7 + k;
                mesh.indices.extend([j, j + 1, j + 7, j + 7, j + 1, j + 8]);
            }
        }
    }
    mesh.add_to(m, finish);
}

pub(super) fn pin(m: &mut Model, center: Vec3, axis: Vec3, radius: f32, finish: u32) {
    let normal = axis.normalize();
    let rot = Quat::from_rotation_arc(Vec3::Y, normal);
    let disk = |r, h| Cylinder::new(r, h).mesh().resolution(12).build();
    m.add(disk(radius, radius * 0.28), center, rot, super::RUBBER);
    m.add(
        disk(radius * 0.78, radius * 0.3),
        center + normal * radius * 0.14,
        rot,
        finish,
    );
    m.add(
        Cuboid::new(radius * 1.2, radius * 0.05, radius * 0.19).into(),
        center + normal * radius * 0.285,
        rot * Quat::from_rotation_y(0.58),
        super::RUBBER,
    );
}
