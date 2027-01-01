//! Arc sections on all twelve edges meet at spherical corner patches.
//! Each face shares its boundary normals with its neighbours, while the
//! main flat span stays a single quad, independent of the aspect ratio.
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

pub(super) fn block(size: Vec3, radius: f32) -> Mesh {
    assert!(size.min_element() > 0. && radius > 0.);
    let half = size * 0.5;
    // Keep an interior, even on exceptionally thin sheet.
    let radius = radius.min(half.min_element() * 0.96);
    let flat = half - Vec3::splat(radius);
    let mut positions = Vec::with_capacity(216);
    let mut normals = Vec::with_capacity(216);
    let mut texcoords = Vec::with_capacity(216);
    let mut indices = Vec::with_capacity(900);
    let range = |d: f32| {
        [
            -d - radius,
            -d - radius * 0.41421357,
            -d,
            d,
            d + radius * 0.41421357,
            d + radius,
        ]
    };
    for (n, u, v) in [
        (Vec3::X, Vec3::Y, Vec3::Z),
        (Vec3::Y, Vec3::Z, Vec3::X),
        (Vec3::Z, Vec3::X, Vec3::Y),
    ] {
        for sign in [-1., 1.] {
            let offset = positions.len() as u32;
            let w = u.dot(flat);
            let h = v.dot(flat);
            for (row, y) in range(h).into_iter().enumerate() {
                for (col, x) in range(w).into_iter().enumerate() {
                    let sample = sign * n * n.dot(half) + sign * u * x + v * y;
                    let base = sample.clamp(-flat, flat);
                    let normal = (sample - base).normalize();
                    let p = base + normal * radius;
                    positions.push(p.to_array());
                    normals.push(normal.to_array());
                    texcoords.push([
                        0.5 + sign * p.dot(u) / u.dot(size),
                        0.5 - p.dot(v) / v.dot(size),
                    ]);
                    if col < 5 && row < 5 {
                        let a = offset + (row * 6 + col) as u32;
                        indices.extend([a, a + 1, a + 6, a + 6, a + 1, a + 7]);
                    }
                }
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, texcoords)
    .with_inserted_indices(Indices::U32(indices))
}

#[test]
fn rolled_edges_stay_within_the_collider_and_face_outward() {
    for size in [Vec3::splat(0.3), Vec3::new(0.001, 1., 0.22)] {
        let mesh = block(size, 0.013);
        let attr = |id| mesh.attribute(id).unwrap().as_float3().unwrap();
        let pos = attr(Mesh::ATTRIBUTE_POSITION);
        let normals = attr(Mesh::ATTRIBUTE_NORMAL);
        let mut bounds = Vec3::ZERO;
        for face in mesh
            .indices()
            .unwrap()
            .iter()
            .collect::<Vec<_>>()
            .chunks_exact(3)
        {
            let [a, b, c] = std::array::from_fn(|i| Vec3::from_array(pos[face[i]]));
            let normal = (b - a).cross(c - a).normalize();
            for i in face {
                bounds = bounds.max(Vec3::from_array(pos[*i]).abs());
                assert!(normal.dot(Vec3::from_array(normals[*i])) > 0.85);
            }
        }
        assert!((bounds - size * 0.5).length() < 1e-6);
    }
}
