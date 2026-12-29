use super::Trail;
use crate::rendering::native_effect::{
    NativeEffectGeometry, NativeEffectVertexLayout, PackedSprite,
};
use bevy::{camera::primitives::Aabb, math::Affine2, prelude::*};

// Native binary16 packing truncates and saturates.
fn packed_half(value: f32) -> u16 {
    let bits = value.to_bits();
    let narrowed = ((bits.wrapping_mul(2) ^ 0x8000_3fff) as i32) >> 14;
    let narrowed = if narrowed < 0x3fff {
        if narrowed < -0x3fff { 0 } else { narrowed }
    } else {
        0x3fff
    };
    (narrowed as u16 & 0x3fff) | ((bits >> 16) as u16 & 0xc000)
}

fn packed_vertex(position: Vec3, color: [u8; 4], uv: Vec2, normal: u32, tangent: u32) -> [u8; 32] {
    let mut bytes = [0u8; 32];
    for (word, value) in bytes
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([position.x, position.y, position.z, -1.])
    {
        *word = value.to_le_bytes();
    }
    bytes[16..20].copy_from_slice(&color);
    bytes[20..22].copy_from_slice(&packed_half(uv.x).to_le_bytes());
    bytes[22..24].copy_from_slice(&packed_half(uv.y).to_le_bytes());
    bytes[24..28].copy_from_slice(&normal.to_le_bytes());
    bytes[28..32].copy_from_slice(&tangent.to_le_bytes());
    bytes
}

pub(super) fn vertex(bytes: &mut Vec<u8>, position: Vec3, color: [u8; 4], uv: Vec2, normal: u32) {
    bytes.extend_from_slice(&packed_vertex(position, color, uv, normal, 0));
}

// CVTPS2DQ rounds shifted components to nearest-even before masking.
pub(super) fn pack_normal(normal: Vec3) -> u32 {
    let normal = normal.clamp(Vec3::NEG_ONE, Vec3::ONE);
    ((normal.x * 511.).round_ties_even() as i32 as u32 & 0x3ff)
        | ((normal.y * 523264.).round_ties_even() as i32 as u32 & 0xffc00)
        | ((normal.z * 535822336.).round_ties_even() as i32 as u32 & 0x3ff00000)
}

// The flare vertex shader expands coincident quads. Red selects a lens
// sprite, and the fourth position component holds the emitter start time.
pub(super) fn flare(
    first: u8,
    count: u8,
    seed: u8,
    started: f32,
    alpha: u8,
) -> (NativeEffectGeometry, Aabb, u32) {
    let mut vertices = Vec::with_capacity(usize::from(count) * 128);
    let mut indices = Vec::with_capacity(usize::from(count) * 12);
    for i in 0..count {
        for uv in [Vec2::Y, Vec2::ZERO, Vec2::X, Vec2::ONE] {
            let start = vertices.len();
            vertex(
                &mut vertices,
                Vec3::ZERO,
                [first + i, seed, 255, alpha],
                uv,
                0,
            );
            vertices[start + 12..start + 16].copy_from_slice(&started.to_le_bytes());
        }
        for index in [0, 1, 2, 2, 3, 0] {
            indices.extend_from_slice(&(u16::from(i) * 4 + index).to_le_bytes());
        }
    }
    (
        NativeEffectGeometry {
            layout: NativeEffectVertexLayout::Packed32,
            vertices,
            indices,
        },
        Aabb::from_min_max(Vec3::ZERO, Vec3::ZERO),
        u32::from(count) * 6,
    )
}

#[test]
fn the_sun_submits_distinct_sprites_in_one_draw() {
    let (data, _, indices) = flare(0, 30, 11, -63., 127);
    assert_eq!(indices, 30 * 6);
    assert_eq!(data.indices.len(), indices as usize * 2);
    assert_eq!(data.vertices.len(), 30 * 4 * 32);
    for (i, v) in data.vertices.as_chunks::<32>().0.iter().enumerate() {
        assert_eq!(v[12..16], (-63_f32).to_le_bytes());
        assert_eq!(v[16..20], [(i / 4) as u8, 11, 255, 127]);
    }
    assert_eq!(&data.indices[12..14], &4_u16.to_le_bytes());
}

// A line's velocity specifies its axis even when its travel in metres
// per millisecond is tiny, as on the Mystery Box's stationary light shaft.
pub(super) fn line_rotation(velocity: Vec3, to_eye: Vec3) -> Option<Quat> {
    let up = velocity.try_normalize()?;
    let right = up.cross(to_eye);
    let right = if right.length_squared() > f32::EPSILON * to_eye.length_squared() {
        right.normalize()
    } else {
        up.any_orthonormal_vector()
    };
    Some(Quat::from_mat3(&Mat3::from_cols(
        right,
        up,
        right.cross(up),
    )))
}

#[test]
fn origins_box_marker_keeps_its_axis_when_viewed_from_below() {
    let catalog = &*crate::test_support::FX;
    let marker = &catalog.effects["maps/zombie_tomb/fx_tomb_marker"];
    let facing = crate::staff_puzzles::native_rotation(-90., 0., -90.);
    for line in &marker.elements[..2] {
        let velocity = facing * super::native(line.velocity_samples[0].local.velocity.base);
        for eye in [Vec3::X, Vec3::new(0., -10., 1.), -velocity, Vec3::ZERO] {
            let rotation = line_rotation(velocity, eye).unwrap();
            assert!((rotation * Vec3::Y).distance(Vec3::Y) < 0.00001);
        }
    }
    assert!(line_rotation(Vec3::ZERO, Vec3::X).is_none());
}

pub(super) fn quad(
    pose: Transform,
    normal: Vec3,
    color: [u8; 4],
    uv: Affine2,
    trim: [f32; 2],
) -> (PackedSprite, Aabb) {
    let normal = Vec3::new(normal.x, -normal.z, normal.y).clamp(Vec3::NEG_ONE, Vec3::ONE);
    let packed_normal = pack_normal(normal);
    let tangent = pose.rotation * Vec3::X;
    let tangent = pack_normal(Vec3::new(tangent.x, -tangent.z, tangent.y));
    let mut minimum = Vec3::splat(f32::INFINITY);
    let mut maximum = Vec3::splat(f32::NEG_INFINITY);
    let [top, bottom] = trim;
    let vertices = [
        (
            Vec3::new(-bottom * 0.5, -0.5, 0.),
            Vec2::new((1. - bottom) * 0.5, 1.),
        ),
        (
            Vec3::new(-top * 0.5, 0.5, 0.),
            Vec2::new((1. - top) * 0.5, 0.),
        ),
        (
            Vec3::new(top * 0.5, 0.5, 0.),
            Vec2::new((1. + top) * 0.5, 0.),
        ),
        (
            Vec3::new(bottom * 0.5, -0.5, 0.),
            Vec2::new((1. + bottom) * 0.5, 1.),
        ),
    ]
    .map(|(position, texcoord)| {
        // Visibility bounds must remain entity-local.
        minimum = minimum.min(position);
        maximum = maximum.max(position);
        let position = pose.rotation * (pose.scale * position);
        packed_vertex(
            Vec3::new(position.x, -position.z, position.y) / 0.0254,
            color,
            uv.transform_point2(texcoord),
            packed_normal,
            tangent,
        )
    });
    (vertices, Aabb::from_min_max(minimum, maximum))
}

#[test]
fn spawn_lantern_tapers_at_the_lens_and_opens_away_from_it() {
    let catalog = &*crate::test_support::FX;
    let ray = catalog.effects["maps/zombie_tomb/fx_tomb_light_md"]
        .elements
        .iter()
        .find(|e| e.kind == 3)
        .unwrap();
    let trim = ray.billboard_trim.unwrap().widths();
    // The red lamp by the spawn stairs is turned 303 degrees on the map.
    let facing = super::map::rotation([0., 303., 0.]);
    let velocity = facing * super::native(ray.velocity_samples[0].local.velocity.base);
    let size = Vec2::from_array(ray.visual_samples[0].base.size);
    let (geometry, _) = directional(
        Vec3::ZERO,
        Vec3::Y,
        velocity,
        size,
        ray.initial_rotation.base,
        [255; 4],
        Affine2::IDENTITY,
        trim,
        Vec2::from_array(ray.billboard_pivot),
    )
    .unwrap();
    let position = |i: usize| {
        let p = &geometry[i];
        Vec3::from_array(std::array::from_fn(|k| {
            f32::from_le_bytes(p[k * 4..k * 4 + 4].try_into().unwrap())
        }))
    };
    let lens = (position(0) + position(3)) * 0.5;
    let end = (position(1) + position(2)) * 0.5;
    let axis = crate::rendering::world::source_frame()
        .transform_vector3(end - lens)
        .normalize();
    assert!(axis.dot(facing * Vec3::X) > 0.999);
    assert!((position(0).distance(position(3)) - size.x * 0.2).abs() < 0.001);
    assert!((position(1).distance(position(2)) - size.x * 2.).abs() < 0.001);
    for (i, (u, v)) in [(0.45, 1.), (0., 0.), (1., 0.), (0.55, 1.)]
        .into_iter()
        .enumerate()
    {
        let uv = &geometry[i][20..24];
        assert_eq!(uv[0..2], packed_half(u).to_le_bytes());
        assert_eq!(uv[2..4], packed_half(v).to_le_bytes());
    }
}

pub(super) fn directional(
    origin: Vec3,
    eye: Vec3,
    direction: Vec3,
    size: Vec2,
    rotation: f32,
    color: [u8; 4],
    uv: Affine2,
    trim: [f32; 2],
    pivot: Vec2,
) -> Result<(PackedSprite, Aabb), String> {
    if !origin.is_finite()
        || !eye.is_finite()
        || !direction.is_finite()
        || !size.is_finite()
        || !rotation.is_finite()
        || !pivot.is_finite()
        || trim.iter().any(|width| !width.is_finite())
        || !uv.matrix2.is_finite()
        || !uv.translation.is_finite()
    {
        return Err("original directional sprite has non-finite inputs".into());
    }
    let source_frame = crate::rendering::world::source_frame();
    let source_from_bevy = source_frame.inverse();
    // A zero divisor leaves the direction at zero.
    let normalize = |value: Vec3| {
        let length = value.length();
        value * (1. / if length > 0. { length } else { 1. })
    };
    let up = normalize(source_from_bevy.transform_vector3(direction));
    let center = -up * size.y;
    let to_eye = source_from_bevy.transform_vector3(eye - origin) - center;
    let right = normalize(up.cross(to_eye));
    let normal = pack_normal(right.cross(up));
    let (sin, cos) = rotation.sin_cos();
    let a = (right * cos + up * sin) * size.x;
    let b = (right * sin - up * cos) * size.y;
    let center = center + a * pivot.x + b * pivot.y;
    let positions = [
        center - a * trim[1] + b,
        center - a * trim[0] - b,
        center + a * trim[0] - b,
        center + a * trim[1] + b,
    ];
    if positions.iter().any(|position| !position.is_finite()) {
        return Err("original directional sprite has non-finite positions".into());
    }
    let mut minimum = Vec3::splat(f32::INFINITY);
    let mut maximum = Vec3::splat(f32::NEG_INFINITY);
    let texcoords = [
        Vec2::new((1. - trim[1]) * 0.5, 1.),
        Vec2::new((1. - trim[0]) * 0.5, 0.),
        Vec2::new((1. + trim[0]) * 0.5, 0.),
        Vec2::new((1. + trim[1]) * 0.5, 1.),
    ];
    let vertices = std::array::from_fn(|i| {
        let position = positions[i];
        let engine_position = source_frame.transform_vector3(position);
        minimum = minimum.min(engine_position);
        maximum = maximum.max(engine_position);
        packed_vertex(
            position,
            color,
            uv.transform_point2(texcoords[i]),
            normal,
            0,
        )
    });
    Ok((vertices, Aabb::from_min_max(minimum, maximum)))
}

pub(super) fn trail(
    source: &Trail,
    pose: Transform,
    start: Vec3,
    eye: Vec3,
    size: Vec2,
    rotation: f32,
    color: [u8; 4],
    uv: Affine2,
) -> Result<(NativeEffectGeometry, Aabb, u32), String> {
    let inverse = pose.compute_affine().inverse();
    let local_start = inverse.transform_vector3(start - pose.translation);
    let length = local_start.length();
    if !length.is_finite() || !size.is_finite() || !rotation.is_finite() {
        return Err("original trail has non-finite dimensions".into());
    }
    let source_from_bevy = crate::rendering::world::source_frame().inverse();
    // Source trail vertices span a cross-section. Extruding in local XY
    // collapses flat ribbons when the projectile travels down local X.
    let tangent = (-local_start).try_normalize().unwrap_or(Vec3::X);
    let right = tangent
        .cross(inverse.transform_vector3(eye - pose.translation))
        .try_normalize()
        .unwrap_or_else(|| tangent.any_orthonormal_vector());
    let depth = tangent.cross(right);
    let (sin, cos) = rotation.sin_cos();
    let a = right * cos - depth * sin;
    let b = right * sin + depth * cos;
    let sections = if source.split_distance > 0. {
        (length / (source.split_distance * 0.0254)).ceil().max(1.) as usize
    } else {
        1
    };
    let count = source.vertices.len();
    let vertex_count = sections
        .checked_add(1)
        .and_then(|rings| rings.checked_mul(count))
        .filter(|count| *count > 0 && *count <= u16::MAX as usize + 1)
        .ok_or("original trail exceeds one Uint16 draw or has no vertices")?;
    let (edges, tail) = source.indices.as_chunks::<2>();
    if edges.is_empty() || !tail.is_empty() || source.indices.iter().any(|v| *v as usize >= count) {
        return Err("original trail has an invalid edge index".into());
    }
    let mut vertices = Vec::with_capacity(vertex_count * 32);
    let index_count = (sections * 6)
        .checked_mul(edges.len())
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("original trail exceeds the draw index count")?;
    let mut indices = Vec::with_capacity(index_count as usize * 2);
    let mut minimum = Vec3::splat(f32::INFINITY);
    let mut maximum = Vec3::splat(f32::NEG_INFINITY);
    for ring in 0..=sections {
        let fraction = ring as f32 / sections as f32;
        let center = local_start * (1. - fraction);
        for source_vertex in &source.vertices {
            let position = center
                + a * (source_vertex.position[0] * size.x * 0.0254)
                + b * (source_vertex.position[1] * size.y * 0.0254);
            minimum = minimum.min(position);
            maximum = maximum.max(position);
            let texcoord = Vec2::new(
                if source.repeat_distance > 0. {
                    fraction * length / (source.repeat_distance * 0.0254)
                } else {
                    fraction
                },
                source_vertex.texcoord,
            );
            let source_position =
                source_from_bevy.transform_vector3(pose.rotation * (pose.scale * position));
            let normal =
                pose.rotation * (a * source_vertex.normal[0] + b * source_vertex.normal[1]);
            let normal = Vec3::new(normal.x, -normal.z, normal.y);
            vertex(
                &mut vertices,
                source_position,
                color,
                uv.transform_point2(texcoord),
                pack_normal(normal),
            );
        }
    }
    for ring in 0..sections {
        for &[from, to] in edges {
            let a = ring * count + from as usize;
            let b = ring * count + to as usize;
            let c = a + count;
            let d = b + count;
            for index in [a, b, c, b, d, c] {
                indices.extend_from_slice(&(index as u16).to_le_bytes());
            }
        }
    }
    Ok((
        NativeEffectGeometry {
            layout: NativeEffectVertexLayout::Packed32,
            vertices,
            indices,
        },
        Aabb::from_min_max(minimum, maximum),
        index_count,
    ))
}

#[test]
fn ray_gun_ribbon_has_width_across_the_flight_path() {
    let catalog = &*crate::test_support::FX;
    let effect = &catalog.effects["weapon/raygun2/fx_zm_raygun2_ug_bolt_emit"];
    let source = effect.elements[0].trail.as_ref().unwrap();
    let (_, bounds, _) = trail(
        source,
        Transform::IDENTITY,
        -Vec3::X * 3.,
        Vec3::Y,
        Vec2::ONE,
        0.,
        [255; 4],
        Affine2::IDENTITY,
    )
    .unwrap();
    assert!(bounds.half_extents.z > 0.02);
}

#[test]
fn unrepresentable_trails_never_reach_the_vertex_or_index_upload() {
    let catalog = &*crate::test_support::FX;
    let effect = &catalog.effects["weapon/raygun2/fx_zm_raygun2_ug_bolt_emit"];
    let mut source = effect.elements[0].trail.clone().unwrap();
    let invalid = |source: &Trail, start: Vec3| {
        assert!(
            trail(
                source,
                Transform::IDENTITY,
                start,
                Vec3::Y,
                Vec2::ONE,
                0.,
                [255; 4],
                Affine2::IDENTITY
            )
            .is_err()
        );
    };
    invalid(&source, Vec3::X * f32::MAX);
    invalid(&source, Vec3::splat(f32::NAN));
    source.split_distance = f32::MIN_POSITIVE;
    invalid(&source, Vec3::X);
    source.split_distance = 1.;
    source.indices.clear();
    invalid(&source, Vec3::X);
}
