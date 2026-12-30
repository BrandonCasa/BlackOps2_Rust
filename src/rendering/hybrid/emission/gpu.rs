use super::Sources;
use bevy::{
    core_pipeline::schedule::camera_driver,
    platform::collections::HashMap,
    prelude::*,
    render::{
        RenderStartup,
        render_asset::RenderAssets,
        render_resource::{binding_types::*, *},
        renderer::{RenderContext, RenderDevice, RenderGraph, RenderQueue},
        texture::GpuImage,
    },
};

pub(super) fn install(render: &mut SubApp) {
    render
        .add_systems(RenderStartup, setup.run_if(super::super::enabled))
        .add_systems(
            RenderGraph,
            integrate
                .before(camera_driver)
                .run_if(super::super::enabled),
        );
}

#[derive(Resource)]
pub(in crate::rendering) struct Radiance {
    pub(in crate::rendering::hybrid) colors: TextureView,
    layout: BindGroupLayout,
    pipeline: ComputePipeline,
    sampler: Sampler,
}

#[derive(Clone, Copy, PartialEq, ShaderType)]
struct Params {
    source: [Vec4; 11],
    cues: [Vec4; 4],
    time: f32,
    program: u32,
    slot: u32,
    pad: u32,
}

fn setup(mut commands: Commands, device: Res<RenderDevice>) {
    let label = "Emissive surface radiance";
    let layout = device.create_bind_group_layout(
        label,
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<Params>(true),
                texture_storage_2d(TextureFormat::Rgba16Float, StorageTextureAccess::WriteOnly),
            ),
        ),
    );
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(include_str!("integrate.wgsl").into()),
    });
    let pipeline = device.create_compute_pipeline(&RawComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&device.create_pipeline_layout(&PipelineLayoutDescriptor {
            bind_group_layouts: &[Some(layout.value())],
            ..default()
        })),
        module: &module,
        entry_point: Some("integrate"),
        compilation_options: default(),
        cache: None,
    });
    let colors = device
        .create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING,
            #[cfg(feature = "renzora")]
            texture_binding_view_dimension: None,
            view_formats: &[],
        })
        .create_view(&default());
    let sampler = device.create_sampler(&SamplerDescriptor {
        address_mode_u: AddressMode::Repeat,
        address_mode_v: AddressMode::Repeat,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Linear,
        ..default()
    });
    commands.insert_resource(Radiance {
        colors,
        layout,
        pipeline,
        sampler,
    });
}

#[derive(Default)]
struct Cache {
    uniforms: DynamicUniformBuffer<Params>,
    groups: HashMap<[TextureViewId; 3], BindGroup>,
    previous: Vec<Option<([TextureViewId; 3], Params)>>,
    pending: Vec<([AssetId<Image>; 3], u32)>,
}

fn integrate(
    sources: Res<Sources>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    gpu: Res<Radiance>,
    mut cache: Local<Cache>,
    mut ctx: RenderContext,
) {
    let cache = &mut *cache;
    cache.uniforms.clear();
    cache.pending.clear();
    cache.previous.resize(sources.recipes.len(), None);
    if cache.groups.len() > sources.recipes.len() * 2 {
        cache.groups.clear();
    }
    for (slot, &(material, cues)) in sources.recipes.iter().enumerate() {
        let ids = material
            .layers
            .map(|id| images.get(id).map(|i| i.texture_view.id()));
        let [Some(a), Some(b), Some(c)] = ids else {
            cache.previous[slot] = None;
            continue;
        };
        let params = Params {
            source: material.source,
            cues,
            time: if material.program.animated() {
                sources.seconds
            } else {
                0.
            },
            program: material.program as u32,
            slot: slot as u32,
            pad: 0,
        };
        let state = Some(([a, b, c], params));
        if cache.previous[slot] == state {
            continue;
        }
        cache.previous[slot] = state;
        cache
            .pending
            .push((material.layers, cache.uniforms.push(&params)));
    }
    #[cfg(feature = "dev-tools")]
    super::record(&sources, cache.pending.len());
    if cache.pending.is_empty() {
        return;
    }
    let previous = cache.uniforms.buffer().map(Buffer::id);
    cache.uniforms.write_buffer(&device, &queue);
    if previous != cache.uniforms.buffer().map(Buffer::id) {
        cache.groups.clear();
    }
    let mut pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("Integrate animated emissive textures"),
            ..default()
        });
    pass.set_pipeline(&gpu.pipeline);
    for &(images_key, offset) in &cache.pending {
        let layers = images_key.map(|key| &images.get(key).unwrap().texture_view);
        let group = cache
            .groups
            .entry(layers.map(|v| v.id()))
            .or_insert_with(|| {
                device.create_bind_group(
                    "Emissive surface samples",
                    &gpu.layout,
                    &BindGroupEntries::sequential((
                        layers[0],
                        layers[1],
                        layers[2],
                        &gpu.sampler,
                        cache.uniforms.binding().unwrap(),
                        &gpu.colors,
                    )),
                )
            });
        pass.set_bind_group(0, &*group, &[offset]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}
