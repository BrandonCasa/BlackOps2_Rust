//! A single world-space coat for overlapping Sliquifier impacts. Resolve it
//! after opaque lighting and before particles, using the visible floor depth.
use super::{
    frame::{NATIVE_COLOR_FORMAT, NativeRenderView, NativeSceneColor},
    material,
    native::NativeWorldScene,
    reflection::ReflectionWorld,
};
use crate::maps::dierise::{Goo, GooPool, POOL_LIMIT};
use bevy::{
    camera::{MainPassResolutionOverride, Viewport},
    core_pipeline::FullscreenShader,
    image::ToExtents,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        camera::{ExtractedCamera, TemporalJitter},
        render_asset::RenderAssets,
        render_resource::{binding_types::*, *},
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        texture::{CachedTexture, FallbackImage, GpuImage, TextureCache},
        view::{ExtractedView, ViewDepthStencilTexture},
    },
};

const _: () = assert!(POOL_LIMIT == 64);

#[derive(Copy, Clone, Default, ShaderType)]
struct Pool {
    center_radius: Vec4,
    normal_age: Vec4,
}

impl From<GooPool> for Pool {
    fn from(pool: GooPool) -> Self {
        Self {
            center_radius: pool.origin.extend(pool.radius),
            normal_age: pool.normal.extend(pool.age),
        }
    }
}

#[derive(Resource, Default)]
struct Field {
    pools: Vec<Pool>,
    probe: Option<Handle<Image>>,
}

#[derive(ShaderType)]
struct GelView {
    world_from_clip: Mat4,
    clip_from_world: Mat4,
    eye_time: Vec4,
    sun_exposure: Vec4,
    radiance_count: Vec4,
    viewport: Vec4,
    pools: [Pool; POOL_LIMIT],
}

#[derive(Resource)]
struct GelShader(Handle<Shader>);

pub(super) fn install(app: &mut App) {
    let shader = standalone_pass!(app, "gel.wesl");
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .init_resource::<Field>()
            .insert_resource(GelShader(shader))
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, prepare.in_set(RenderSystems::PrepareBindGroups));
    }
}

fn extract(
    goo: Extract<Option<Res<Goo>>>,
    probes: Extract<Option<Res<ReflectionWorld>>>,
    scene: Extract<Query<&NativeWorldScene>>,
    server: Extract<Res<AssetServer>>,
    mut field: ResMut<Field>,
) {
    field.pools.clear();
    if let Some(goo) = goo.as_deref() {
        field.pools.extend(goo.pools().map(Pool::from));
    }
    field.probe = if !field.pools.is_empty()
        && let (Some(probes), Ok(scene)) = (probes.as_deref(), scene.single())
    {
        let probe = &probes.probes[probes.select(scene.camera_origin)];
        Some(material::image(&server, &probe.reflection_image))
    } else {
        None
    };
}

struct Pipeline {
    layout: BindGroupLayoutDescriptor,
    id: CachedRenderPipelineId,
    sampler: Sampler,
}

impl Pipeline {
    fn new(
        shader: &GelShader,
        fullscreen: &FullscreenShader,
        cache: &PipelineCache,
        device: &RenderDevice,
    ) -> Self {
        let layout = BindGroupLayoutDescriptor::new(
            "Sliquifier surface",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_depth_2d(),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    texture_cube(TextureSampleType::Float { filterable: true }),
                    sampler(SamplerBindingType::Filtering),
                    uniform_buffer::<GelView>(false),
                ),
            ),
        );
        let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("Sliquifier film".into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.0.clone(),
                targets: vec![Some(ColorTargetState {
                    format: NATIVE_COLOR_FORMAT,
                    blend: None,
                    write_mask: ColorWrites::RED | ColorWrites::GREEN | ColorWrites::BLUE,
                })],
                ..default()
            }),
            ..default()
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..default()
        });
        Self {
            layout,
            id,
            sampler,
        }
    }
}

#[derive(Component)]
pub(super) struct PreparedGel {
    images: [TextureViewId; 2],
    viewport: Viewport,
    background: CachedTexture,
    data: UniformBuffer<GelView>,
    group: BindGroup,
    pipeline: CachedRenderPipelineId,
}

fn prepare(
    mut commands: Commands,
    field: Res<Field>,
    shader: Res<GelShader>,
    fullscreen: Res<FullscreenShader>,
    mut pipeline: Local<Option<Pipeline>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    mut textures: ResMut<TextureCache>,
    images: Res<RenderAssets<GpuImage>>,
    fallback: Res<FallbackImage>,
    mut views: Query<
        (
            Entity,
            &ExtractedView,
            &NativeWorldScene,
            &ExtractedCamera,
            Option<&MainPassResolutionOverride>,
            Option<&TemporalJitter>,
            &NativeSceneColor,
            &ViewDepthStencilTexture,
            Option<&mut PreparedGel>,
        ),
        With<NativeRenderView>,
    >,
) {
    let pipeline =
        pipeline.get_or_insert_with(|| Pipeline::new(&shader, &fullscreen, &cache, &device));
    for (entity, view, scene, camera, size, jitter, color, depth, previous) in &mut views {
        if field.pools.is_empty() {
            if previous.is_some() {
                commands.entity(entity).remove::<PreparedGel>();
            }
            #[cfg(feature = "dev-tools")]
            diagnostics::clear();
            continue;
        }
        let viewport = Viewport::from_viewport_and_override(camera.viewport.as_ref(), size)
            .unwrap_or_else(|| Viewport {
                physical_size: color.size,
                ..default()
            });
        let mut projection = view.clip_from_view;
        let extent = viewport.physical_size.as_vec2();
        if let Some(jitter) = jitter {
            jitter.jitter_projection(&mut projection, extent);
        }
        let matrix = projection * view.world_from_view.to_matrix().inverse();
        let sun = scene.sun_position;
        let mut data = GelView {
            world_from_clip: matrix.inverse(),
            clip_from_world: matrix,
            eye_time: view.world_from_view.translation().extend(scene.game_time.w),
            sun_exposure: Vec3::new(sun.x, sun.z, -sun.y)
                .normalize_or_zero()
                .extend(scene.hdr_control0.x),
            radiance_count: scene
                .sun_diffuse
                .truncate()
                .extend(field.pools.len() as f32),
            viewport: viewport
                .physical_position
                .as_vec2()
                .extend(extent.x)
                .extend(extent.y),
            pools: [Pool::default(); POOL_LIMIT],
        };
        data.pools[..field.pools.len()].copy_from_slice(&field.pools);
        let probe = field
            .probe
            .as_ref()
            .and_then(|h| images.get(h))
            .unwrap_or(&fallback.cube);
        let source = depth
            .attachment
            .depth_stencil_views()
            .depth_only_view()
            .unwrap();
        let ids = [source.id(), probe.texture_view.id()];
        if let Some(mut p) = previous
            .filter(|p| p.images == ids && p.background.texture.size() == color.size.to_extents())
        {
            p.viewport = viewport;
            p.data.set(data);
            p.data.write_buffer(&device, &queue);
            continue;
        }
        let background = textures.get(
            &device,
            TextureDescriptor {
                label: Some("Floor under Sliquifier".into()),
                size: color.size.to_extents(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: NATIVE_COLOR_FORMAT,
                usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
                #[cfg(feature = "renzora")]
                texture_binding_view_dimension: None,
                view_formats: &[],
            },
        );
        let mut data = UniformBuffer::from(data);
        data.write_buffer(&device, &queue);
        let group = device.create_bind_group(
            "Sliquifier field",
            &cache.get_bind_group_layout(&pipeline.layout),
            &BindGroupEntries::sequential((
                source,
                &background.default_view,
                &probe.texture_view,
                &pipeline.sampler,
                data.binding().unwrap(),
            )),
        );
        commands.entity(entity).insert(PreparedGel {
            images: ids,
            viewport,
            background,
            data,
            group,
            pipeline: pipeline.id,
        });
    }
}

pub(super) fn render(
    view: ViewQuery<(&NativeSceneColor, Option<&PreparedGel>)>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (color, Some(gel)) = view.into_inner() else {
        return;
    };
    let Some(pipeline) = cache.get_render_pipeline(gel.pipeline) else {
        return;
    };
    let encoder = ctx.command_encoder();
    encoder.copy_texture_to_texture(
        color.image.texture.as_image_copy(),
        gel.background.texture.as_image_copy(),
        color.size.to_extents(),
    );
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("Connected Sliquifier film"),
        color_attachments: &[Some(color.attachment())],
        ..default()
    });
    let origin = gel.viewport.physical_position;
    let size = gel.viewport.physical_size;
    pass.set_viewport(
        origin.x as f32,
        origin.y as f32,
        size.x as f32,
        size.y as f32,
        0.,
        1.,
    );
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &gel.group, &[]);
    pass.draw(0..3, 0..1);
    #[cfg(feature = "dev-tools")]
    {
        let pools = gel.data.get().radiance_count.w as u64;
        pass.on_submitted_work_done(move || diagnostics::drawn(pools));
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) mod diagnostics {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static POOLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);

    pub(super) fn clear() {
        POOLS.store(0, Relaxed);
    }

    pub(super) fn drawn(count: u64) {
        POOLS.store(count, Relaxed);
        FRAMES.fetch_add(1, Relaxed);
    }

    pub(crate) fn inspect() -> serde_json::Value {
        let pools = POOLS.load(Relaxed);
        serde_json::json!({
            "pools": pools, "draws_per_frame": u32::from(pools > 0),
            "completed_frames": FRAMES.load(Relaxed),
        })
    }
}
