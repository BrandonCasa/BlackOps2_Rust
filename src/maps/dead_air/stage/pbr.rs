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
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    images
        .insert(MAPS.id(), image)
        .expect("fixed surface array UUID");
    images.insert(PROBE.id(), sky).expect("fixed probe UUID");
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
