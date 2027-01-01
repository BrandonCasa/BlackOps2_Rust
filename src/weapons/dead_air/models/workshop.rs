//! Shared bore lathe and pressure-gauge details for the station workshop.
use super::*;
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
};

// Revolve a closed section around the bore. Split the profile at each
// shoulder for sharp highlights but keep normals smooth around the barrel.
// Unlike a stack of cylinders the muzzle has an actual hollow interior.
pub(super) fn sleeve(m: &mut Model, start: f32, end: f32, outer: f32, inner: f32, finish: u32) {
    let chamfer = ((outer - inner) * 0.35).min((end - start) * 0.22).min(2.4);
    let profile = [
        (start, inner),
        (start, outer - chamfer),
        (start + chamfer, outer),
        (end - chamfer, outer),
        (end, outer - chamfer),
        (end, inner),
        (start, inner),
    ];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    const SIDES: u32 = 32;
    for pair in profile.windows(2) {
        let [(a, r), (b, s)] = [pair[0], pair[1]];
        let offset = positions.len() as u32;
        for i in 0..=SIDES {
            let t = i as f32 / SIDES as f32;
            let (sin, cos) = (t * TAU).sin_cos();
            let radial = Vec3::new(0., cos, sin);
            let normal = (Vec3::X * (r - s) + radial * (b - a)).normalize();
            positions.extend([
                (Vec3::X * a + r * radial).to_array(),
                (Vec3::X * b + s * radial).to_array(),
            ]);
            normals.extend([normal.to_array(); 2]);
            uv.extend([[0., t], [1., t]]);
            if i < SIDES {
                let j = offset + 2 * i;
                indices.extend([j, j + 2, j + 1, j + 1, j + 2, j + 3]);
            }
        }
    }
    let shell = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(indices));
    m.add(shell, Vec3::ZERO, Quat::IDENTITY, finish);
}

// Small pressure gauges face back towards the player. The needle and
// index marks sit in front of the dial, inside the raised bezel.
pub(super) fn gauge(m: &mut Model, p: Vec3, light: u32) {
    m.add(tube(13., 5., p), Vec3::ZERO, Quat::IDENTITY, BLUED);
    let face = p - Vec3::X * 2.7;
    m.add(winding(11.4, 1.55, face), Vec3::ZERO, Quat::IDENTITY, BRASS);
    m.add(tube(9.9, 0.8, face), Vec3::ZERO, Quat::IDENTITY, RUBBER);
    for tick in -4..=4 {
        let radial = Quat::from_rotation_x(tick as f32 * 0.48) * Vec3::Y;
        let center = face - Vec3::X * 0.64;
        m.beam(
            center + 7. * radial,
            center + 9. * radial,
            0.81,
            if tick == 4 { light } else { BONE },
        );
    }
    let hub = face - Vec3::X * 1.15;
    m.beam(hub, hub + Vec3::new(0., 5., -4.), 0.9, light);
    m.add(tube(1.6, 1., hub), Vec3::ZERO, Quat::IDENTITY, NICKEL);
}
