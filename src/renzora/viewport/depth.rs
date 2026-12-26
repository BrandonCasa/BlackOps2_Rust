//! Renzora's viewport uses a different depth format and may have a different
//! resolution from the native pass. Transfer reverse Z before the editor
//! draws authored meshes and its grid, so they can be occluded by the map.
use super::SavedOutput;
use crate::rendering::frame::NativeRenderView;
use bevy::{
    asset::{embedded_asset, load_embedded_asset},
    camera::MainPassResolutionOverride,
    core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d},
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        camera::ExtractedCamera,
        extract_component::ExtractComponentPlugin,
        render_resource::{
            binding_types::{texture_depth_2d, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        view::{ExtractedView, ViewDepthStencilTexture},
    },
};

pub(super) fn install(app: &mut App) {
    embedded_asset!(app, "depth.wesl");
    let shader = load_embedded_asset!(app, "depth.wesl");
    app.add_plugins(ExtractComponentPlugin::<SavedOutput>::default())
        .sub_app_mut(RenderApp)
        .init_resource::<Inputs>()
        .add_systems(Render, release_depth.in_set(RenderSystems::PrepareViews))
        .add_systems(
            RenderStartup,
            move |mut commands: Commands,
                  cache: Res<PipelineCache>,
                  fullscreen: Res<FullscreenShader>| {
                let layout = BindGroupLayoutDescriptor::new(
                    "Origins viewport depth",
                    &BindGroupLayoutEntries::sequential(
                        ShaderStages::FRAGMENT,
                        (texture_depth_2d(), uniform_buffer::<Vec4>(false)),
                    ),
                );
                let pipeline = cache.queue_render_pipeline(RenderPipelineDescriptor {
                    label: Some("Origins viewport depth".into()),
                    layout: vec![layout.clone()],
                    vertex: fullscreen.to_vertex_state(),
                    fragment: Some(FragmentState {
                        shader: shader.clone(),
                        entry_point: Some("fragment".into()),
                        ..default()
                    }),
                    depth_stencil: Some(DepthStencilState {
                        format: TextureFormat::Depth32Float,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(CompareFunction::Greater),
                        stencil: default(),
                        bias: default(),
                    }),
                    ..default()
                });
                commands.insert_resource(DepthPipeline { layout, pipeline });
            },
        )
        .add_systems(
            Core3d,
            transfer
                .after(Core3dSystems::Prepass)
                .before(Core3dSystems::MainPass),
        );
}

#[derive(Resource)]
struct DepthPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedRenderPipelineId,
}

#[derive(Resource, Default)]
struct Inputs {
    mapping: UniformBuffer<Vec4>,
    group: Option<(TextureViewId, BindGroup)>,
}

// A bind group owns its texture even after the native camera has gone idle.
// The per-view transfer pass is skipped in that case, so clean up separately.
fn release_depth(
    level: Query<(), (With<NativeRenderView>, With<ExtractedCamera>)>,
    mut inputs: ResMut<Inputs>,
) {
    if inputs.group.is_some() && level.is_empty() {
        inputs.group = None;
    }
}

fn transfer(
    editor: ViewQuery<(&ViewDepthStencilTexture, &ExtractedView, &Msaa), With<SavedOutput>>,
    level: Query<
        (
            &ViewDepthStencilTexture,
            &ExtractedView,
            Option<&MainPassResolutionOverride>,
        ),
        (With<NativeRenderView>, With<ExtractedCamera>),
    >,
    pipeline: Res<DepthPipeline>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut inputs: ResMut<Inputs>,
    mut context: RenderContext,
) {
    let (destination, dst_view, msaa) = editor.into_inner();
    let Ok((source, src_view, resolution)) = level.single() else {
        return;
    };
    let Some(render_pipeline) = cache.get_render_pipeline(pipeline.pipeline) else {
        return;
    };
    if msaa.samples() != 1 || destination.texture().format() != TextureFormat::Depth32Float {
        return;
    }
    let Some(view) = source.attachment.depth_stencil_views().depth_only_view() else {
        return;
    };
    let size = resolution.map_or(src_view.viewport.zw(), |r| r.0);
    // Both projections are infinite reverse-Z perspective: depth = near / distance.
    let ratio = dst_view.clip_from_view.w_axis.z / src_view.clip_from_view.w_axis.z;
    let mapping = Vec4::new(size.x as f32, size.y as f32, ratio, 0.);
    if inputs.mapping.buffer().is_none() || *inputs.mapping.get() != mapping {
        inputs.mapping.set(mapping);
        inputs.mapping.write_buffer(&device, &queue);
    }
    if inputs.group.as_ref().is_none_or(|(id, _)| *id != view.id()) {
        inputs.group = Some((
            view.id(),
            device.create_bind_group(
                "Origins viewport depth",
                &cache.get_bind_group_layout(&pipeline.layout),
                &BindGroupEntries::sequential((view, &inputs.mapping)),
            ),
        ));
    }
    let mut pass = context
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("Origins viewport occlusion"),
            color_attachments: &[],
            depth_stencil_attachment: Some(destination.get_attachment(StoreOp::Store)),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(render_pipeline);
    pass.set_bind_group(0, &inputs.group.as_ref().unwrap().1, &[]);
    pass.draw(0..3, 0..1);
}
