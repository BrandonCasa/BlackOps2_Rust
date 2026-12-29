//! Build immutable world and model bind groups once all their images are resident.
use super::material::MaterialTexture;
use bevy::render::{
    render_asset::RenderAssets,
    render_resource::{encase::internal::WriteInto, *},
    renderer::RenderDevice,
    texture::GpuImage,
};

/// Each filtered texture owns the next binding for its sampler, matching
/// `create`. A probe can occupy a gap between planar texture pairs.
pub(super) fn sampled_layout(
    label: &'static str,
    stages: ShaderStages,
    planar: impl IntoIterator<Item = u32>,
    cube: Option<u32>,
    buffers: impl IntoIterator<Item = BindGroupLayoutEntry>,
) -> BindGroupLayoutDescriptor {
    use binding_types::{sampler, texture_2d, texture_cube};
    let sample = TextureSampleType::Float { filterable: true };
    let planar = planar.into_iter();
    let buffers = buffers.into_iter();
    let pairs = planar.size_hint().0 + usize::from(cube.is_some());
    let mut entries = Vec::with_capacity(2 * pairs + buffers.size_hint().0);
    for (binding, texture) in planar
        .map(|slot| (slot, texture_2d(sample)))
        .chain(cube.map(|slot| (slot, texture_cube(sample))))
    {
        entries.push(texture.build(binding, stages));
        entries.push(sampler(SamplerBindingType::Filtering).build(binding + 1, stages));
    }
    entries.extend(buffers);
    BindGroupLayoutDescriptor {
        label: label.into(),
        entries,
    }
}

pub(super) fn material_layout(
    label: &'static str,
    planar: impl IntoIterator<Item = u32>,
    cube: Option<u32>,
    buffers: impl IntoIterator<Item = BindGroupLayoutEntry>,
) -> BindGroupLayoutDescriptor {
    sampled_layout(label, ShaderStages::FRAGMENT, planar, cube, buffers)
}

pub(super) fn uniform<T: ShaderType>(binding: u32, stages: ShaderStages) -> BindGroupLayoutEntry {
    binding_types::uniform_buffer::<T>(false).build(binding, stages)
}

/// Separate packing from device allocation so layout tests can inspect the same bytes.
pub(super) struct UniformWriter<'a>(pub(super) &'a mut dyn FnMut(u32, &[u8]));

impl UniformWriter<'_> {
    pub fn bind<T: ShaderType + WriteInto>(&mut self, binding: u32, value: &T) {
        let mut bytes = encase::UniformBuffer::new(Vec::new());
        bytes.write(value).expect("native material uniform layout");
        (self.0)(binding, bytes.as_ref());
    }
}

pub(super) fn create<'a>(
    label: &'static str,
    device: &RenderDevice,
    layout: &BindGroupLayout,
    images: &RenderAssets<GpuImage>,
    textures: impl Iterator<Item = (u32, &'a MaterialTexture)>,
    write_uniforms: impl FnOnce(&mut UniformWriter),
) -> Option<BindGroup> {
    // Avoid creating any GPU resources if a dependency still needs to load.
    let views = textures
        .map(|(binding, (handle, sampler))| {
            let image = images.get(handle.id())?;
            assert!(
                !super::is_srgb(image.texture_descriptor.format),
                "{label} binding {binding} image {:?} must preserve original UNORM reads",
                handle.path()
            );
            assert!(
                sampler.compare.is_none(),
                "{label} binding {binding} requires a color sampler"
            );
            Some((binding, &image.texture_view, sampler))
        })
        .collect::<Option<Vec<_>>>()?;
    let mut buffers = Vec::new();
    write_uniforms(&mut UniformWriter(&mut |binding, contents| {
        let buffer = device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some(label),
            usage: BufferUsages::UNIFORM,
            contents,
        });
        buffers.push((binding, buffer));
    }));
    let samplers: Vec<_> = views
        .iter()
        .map(|(_, _, sampler)| device.create_sampler(sampler))
        .collect();
    let mut entries = Vec::with_capacity(views.len() * 2 + buffers.len());
    for ((binding, view, _), sampler) in views.into_iter().zip(&samplers) {
        entries.push(BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        });
        entries.push(BindGroupEntry {
            binding: binding + 1,
            resource: BindingResource::Sampler(sampler),
        });
    }
    for (binding, buffer) in &buffers {
        entries.push(BindGroupEntry {
            binding: *binding,
            resource: BindingResource::Buffer(buffer.as_entire_buffer_binding()),
        });
    }
    Some(device.create_bind_group(label, layout, &entries))
}
