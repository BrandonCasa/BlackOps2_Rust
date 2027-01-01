//! One linear data array and a native reflection probe shared by held
//! models and stage. The bake includes every mip for every layer.
use bevy::{
    asset::{RenderAssetUsages, uuid_handle},
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{
        Extent3d, TextureDataOrder, TextureDimension, TextureFormat, TextureViewDescriptor,
        TextureViewDimension,
    },
};

pub(super) const MAPS: Handle<Image> = uuid_handle!("f90d7606-32a2-4ea5-b8ef-e4f429ac0db7");
pub(super) const PROBE: Handle<Image> = uuid_handle!("18fea1ea-b970-44d3-9367-f466f439c3b9");
const ACTOR_PROBE: Handle<Image> = uuid_handle!("45fbc2be-6cd3-4ceb-9f1f-82f447ab53d4");
const SIDE: u32 = 512;
const LAYERS: u32 = 22;
const PROBE_SIDE: u32 = 128;
const fn mip_chain_bytes(side: u32) -> usize {
    ((4 * side * side - 1) / 3 * 4) as usize
}
const SLICE_BYTES: usize = mip_chain_bytes(SIDE);
const SURFACES: &[u8; SLICE_BYTES * LAYERS as usize] = include_bytes!("pbr/surfaces.rgba");
const CUBE: &[u8; mip_chain_bytes(PROBE_SIDE) * 6] = include_bytes!("pbr/storm.rgba");

fn texture(side: u32, layers: u32, bytes: &[u8], label: &'static str) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: layers,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.label = Some(label);
    image.texture_descriptor.mip_level_count = side.ilog2() + 1;
    image.data_order = TextureDataOrder::LayerMajor;
    image.data = Some(bytes.to_vec());
    image
}

pub(super) fn install(app: &mut App) {
    let mut image = texture(SIDE, LAYERS, SURFACES, "Dead Air / native finishes");
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        anisotropy_clamp: 4,
        ..ImageSamplerDescriptor::linear()
    });
    let mut sky = texture(PROBE_SIDE, 6, CUBE, "Dead Air / reflection probe");
    sky.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    sky.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    let mut actors = sky.clone();
    actors.texture_descriptor.label = Some("Dead Air / native Z-up reflections");
    actors.data = Some(native_cube());
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    images
        .insert(MAPS.id(), image)
        .expect("fixed surface array UUID");
    images.insert(PROBE.id(), sky).expect("fixed probe UUID");
    images
        .insert(ACTOR_PROBE.id(), actors)
        .expect("actor probe UUID");
}

// Native model shaders address a cube with +Z up. Map a native ray (x,y,z)
// to the exact texel for (x,z,-y) in the Y-up stage probe, preserving RGBD
// and the authored roughness mips without interpolating the divisor.
fn native_cube() -> Vec<u8> {
    let mut bytes = Vec::with_capacity(CUBE.len());
    for (face, source) in [0, 1, 5, 4, 2, 3].into_iter().enumerate() {
        let mut offset = source * mip_chain_bytes(PROBE_SIDE);
        let mut side = PROBE_SIDE as usize;
        while side > 0 {
            let end = side - 1;
            for y in 0..side {
                for x in 0..side {
                    let (s, t) = match face {
                        0 => (end - y, x),
                        1 => (y, end - x),
                        2 | 5 => (end - x, end - y),
                        _ => (x, y),
                    };
                    let pos = offset + 4 * (s + side * t);
                    bytes.extend_from_slice(&CUBE[pos..pos + 4]);
                }
            }
            offset += side * side * 4;
            side /= 2;
        }
    }
    bytes
}

pub(crate) fn actor_sky() -> (Handle<Image>, [Vec3; 9]) {
    static TERMS: std::sync::LazyLock<[Vec3; 9]> = std::sync::LazyLock::new(project_sky);
    (ACTOR_PROBE, *TERMS)
}

fn project_sky() -> [Vec3; 9] {
    // Project the same sky onto the model shader's nine irradiance terms.
    // Cube texels near corners subtend less solid angle than centre texels.
    // The cosine convolution weights for bands 0, 1, 2 are 1, 2/3, 1/4.
    let side = PROBE_SIDE as usize;
    let mut sum = [Vec3::ZERO; 9];
    let mut weight = 0.;
    for (face, data) in CUBE.chunks_exact(mip_chain_bytes(PROBE_SIDE)).enumerate() {
        for (i, pixel) in data.chunks_exact(4).take(side * side).enumerate() {
            let uv = |j: usize| (j as f32 + 0.5) * 2. / side as f32 - 1.;
            let (u, v) = (uv(i % side), uv(i / side));
            let ray = match face {
                0 => Vec3::new(1., u, -v),
                1 => Vec3::new(-1., -u, -v),
                2 => Vec3::new(u, -v, 1.),
                3 => Vec3::new(u, v, -1.),
                4 => Vec3::new(u, -1., -v),
                _ => Vec3::new(-u, 1., -v),
            };
            let inv = ray.length_recip();
            let area = inv * inv * inv;
            let Vec3 { x, y, z } = ray * inv;
            let rgb = Vec3::new(pixel[0] as f32, pixel[1] as f32, pixel[2] as f32)
                * (area / pixel[3] as f32);
            let basis = [
                1.,
                2. * x,
                2. * y,
                2. * z,
                3.75 * z * x,
                3.75 * z * y,
                3.75 * x * y,
                0.3125 * (3. * z * z - 1.),
                0.9375 * (x * x - y * y),
            ];
            for (channel, value) in sum.iter_mut().zip(basis) {
                *channel += rgb * value;
            }
            weight += area;
        }
    }
    sum.map(|c| c / weight)
}

#[test]
fn native_sky_preserves_all_mips_and_has_a_brighter_upper_hemisphere() {
    let cube = native_cube();
    assert_eq!(cube.len(), CUBE.len());
    let stride = mip_chain_bytes(PROBE_SIDE);
    assert_eq!(&cube[4 * stride..5 * stride], &CUBE[2 * stride..3 * stride]);
    let (_, coefficients) = actor_sky();
    let sh = crate::rendering::lighting::pack_irradiance(&coefficients);
    assert!(sh.iter().all(|c| c.is_finite()));
    assert!(sh[1].z > 0. && sh[1].w > 0.);
}

#[test]
fn gradients_converge_to_flat_at_distance() {
    for slice in SURFACES.chunks_exact(SLICE_BYTES).skip(1).take(7) {
        let pixel = &slice[SLICE_BYTES - 4..];
        assert!(pixel[..2].iter().all(|x| x.abs_diff(128) <= 1));
        assert!(slice.chunks_exact(4).any(|p| p[0].abs_diff(128) > 10));
        assert!(slice.chunks_exact(4).any(|p| p[1].abs_diff(128) > 10));
    }
}

#[test]
fn native_probe_has_valid_divisors_and_highlights() {
    assert!(CUBE.chunks_exact(4).all(|p| p[3] > 0));
    assert!(CUBE.chunks_exact(4).any(|p| p[0] > p[3]));
}
