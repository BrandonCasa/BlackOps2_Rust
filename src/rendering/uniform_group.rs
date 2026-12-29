//! Bindings for per-frame uniforms. A queue write reuses its group, but
//! growing a dynamic buffer replaces its GPU allocation and its BufferId.
use super::projectors;
use bevy::{
    prelude::{DetectChanges, Res},
    render::{render_resource::*, renderer::RenderDevice},
};

pub(super) type Group<K = BufferId> = Option<(K, BindGroup)>;

pub(super) struct Bindings<'a>(pub &'a RenderDevice, pub &'a PipelineCache);

impl Bindings<'_> {
    pub fn update<'a, K: PartialEq, const N: usize>(
        &self,
        group: &mut Group<K>,
        layout: &BindGroupLayoutDescriptor,
        key: Option<K>,
        entries: impl FnOnce() -> BindGroupEntries<'a, N>,
    ) {
        let Some(key) = key else {
            *group = None;
            return;
        };
        if group.as_ref().is_none_or(|(current, _)| *current != key) {
            let layout_handle = self.1.get_bind_group_layout(layout);
            *group = Some((
                key,
                self.0
                    .create_bind_group(layout.label.as_ref(), &layout_handle, &entries()),
            ));
        }
    }

    pub fn sampled(
        &self,
        group: &mut Group<TextureViewId>,
        layout: &BindGroupLayoutDescriptor,
        source: Option<(&TextureView, &Sampler)>,
    ) {
        if let Some((view, sampler)) = source {
            self.update(group, layout, Some(view.id()), || {
                BindGroupEntries::sequential((view, sampler))
            });
        } else {
            *group = None;
        }
    }

    pub fn uniform<T: ShaderType>(
        &self,
        group: &mut Group,
        layout: &BindGroupLayoutDescriptor,
        uniforms: &DynamicUniformBuffer<T>,
    ) {
        self.update(group, layout, uniforms.buffer().map(Buffer::id), || {
            BindGroupEntries::sequential((uniforms.binding().unwrap(),))
        });
    }

    pub fn scene<T: ShaderType>(
        &self,
        group: &mut Group,
        layout: &BindGroupLayoutDescriptor,
        scenes: &DynamicUniformBuffer<T>,
        masks: &Res<projectors::Prepared>,
    ) {
        if masks.is_changed() {
            *group = None;
        }
        self.update(group, layout, scenes.buffer().map(Buffer::id), || {
            BindGroupEntries::with_indices((
                (0, scenes.binding().unwrap()),
                (16, &masks.view),
                (17, &masks.sampler),
                (18, masks.table.binding().unwrap()),
            ))
        });
    }
}
