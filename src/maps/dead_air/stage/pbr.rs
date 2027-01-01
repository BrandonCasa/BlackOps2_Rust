//! One linear data array shared by the held models and the stage. The bake
//! includes every mip, so the driver never needs to generate or stream them.
use bevy::{
    asset::{RenderAssetUsages, uuid_handle},
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDataOrder, TextureDimension, TextureFormat},
};

pub(super) const MAPS: Handle<Image> = uuid_handle!("f90d7606-32a2-4ea5-b8ef-e4f429ac0db7");
const SIDE: u32 = 512;
const LAYERS: u32 = 8;
const SLICE_BYTES: usize = ((4 * SIDE * SIDE - 1) / 3 * 4) as usize;
const SURFACES: &[u8; SLICE_BYTES * LAYERS as usize] = include_bytes!("pbr/surfaces.rgba");

pub(super) fn install(app: &mut App) {
    let mut image = Image::new_uninit(
        Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: LAYERS,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.label = Some("Dead Air / finishes and reflection probe");
    image.texture_descriptor.mip_level_count = SIDE.ilog2() + 1;
    image.data_order = TextureDataOrder::LayerMajor;
    image.data = Some(SURFACES.to_vec());
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        anisotropy_clamp: 4,
        ..ImageSamplerDescriptor::linear()
    });
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(MAPS.id(), image)
        .expect("fixed surface array UUID");
}

#[test]
fn gradients_converge_to_flat_at_distance() {
    for slice in SURFACES.chunks_exact(SLICE_BYTES).skip(1).take(6) {
        let pixel = &slice[SLICE_BYTES - 4..];
        assert!(pixel[..2].iter().all(|x| x.abs_diff(128) <= 1));
        assert!(slice.chunks_exact(4).any(|p| p[0].abs_diff(128) > 20));
        assert!(slice.chunks_exact(4).any(|p| p[1].abs_diff(128) > 20));
    }
}
