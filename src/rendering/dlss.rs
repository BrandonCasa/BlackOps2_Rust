use super::{
    frame::NativeRenderView, hybrid::HybridOutput, native::NativeWorldScene,
    native_effect::NativeFxFrame,
};
use crate::upscale::{
    Dlss, DlssBiasCurrentColor, DlssPerfQualityMode, DlssRayReconstructionFeature,
    ViewDlssRayReconstructionTextures,
};
mod motion;
use bevy::{
    asset::{embedded_asset, load_embedded_asset},
    camera::MainPassResolutionOverride,
    core_pipeline::{
        FullscreenShader,
        prepass::ViewPrepassTextures,
        schedule::{Core3d, Core3dSystems},
    },
    platform::collections::HashMap,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::{MipBias, TemporalJitter},
        render_asset::RenderAssets,
        render_resource::{binding_types::*, *},
        renderer::{RenderAdapterInfo, RenderContext, RenderDevice, RenderQueue, ViewQuery},
        texture::{CachedTexture, GpuImage, TextureCache},
        view::{ExtractedView, ViewDepthStencilTexture, ViewTarget},
    },
    shader::ShaderDefVal,
};
pub(super) use motion::NativeMotion;

pub(super) type RayReconstruction = Dlss<DlssRayReconstructionFeature>;
pub(super) type HasDlss = (Has<Dlss>, Has<RayReconstruction>);
pub(super) type WithDlss = Or<(With<Dlss>, With<RayReconstruction>)>;

// Bevy checks Vulkan extensions only. NGX also checks driver support.
fn supports_rr_driver(vendor: u32, version: &str) -> bool {
    vendor == 0x10de
        && version
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            .is_some_and(|major| major >= 580)
}

#[derive(Resource, Clone, Copy, Default)]
pub(crate) struct GraphicsSupport {
    pub dlss: bool,
    pub reconstruction: bool,
}

pub(super) fn configure(
    camera: &mut EntityCommands,
    graphics: crate::input::GraphicsSettings,
    sr_supported: bool,
    rr_supported: bool,
    adapter: Option<&RenderAdapterInfo>,
    device: &RenderDevice,
) -> GraphicsSupport {
    use crate::input::DlssMode;
    let support = GraphicsSupport {
        dlss: sr_supported,
        reconstruction: sr_supported
            && rr_supported
            && device.limits().max_color_attachments >= 6
            && device.limits().max_color_attachment_bytes_per_sample >= 32
            && std::env::current_exe()
                .is_ok_and(|exe| exe.with_file_name("nvngx_dlssd.dll").is_file())
            && adapter.is_some_and(|info| supports_rr_driver(info.vendor, &info.driver_info))
            && std::env::var("ORIGINS_DLSS_RR").as_deref() != Ok("0"),
    };
    if !sr_supported || graphics.dlss == DlssMode::Off {
        info!("Rendering at native resolution without DLSS");
        return support;
    }
    let hybrid = super::hybrid::enabled();
    let perf_quality_mode = match graphics.dlss {
        DlssMode::Default if hybrid => DlssPerfQualityMode::Quality,
        DlssMode::Default | DlssMode::UltraPerformance => DlssPerfQualityMode::UltraPerformance,
        DlssMode::Quality => DlssPerfQualityMode::Quality,
        DlssMode::Dlaa => DlssPerfQualityMode::Dlaa,
        DlssMode::Balanced => DlssPerfQualityMode::Balanced,
        DlssMode::Performance => DlssPerfQualityMode::Performance,
        DlssMode::Off => unreachable!(),
    };
    // Reconstruction already includes upscaling.
    if hybrid && graphics.ray_reconstruction && support.reconstruction {
        camera.insert(RayReconstruction {
            perf_quality_mode,
            reset: true,
            ..default()
        });
        info!("DLSS Ray Reconstruction: {perf_quality_mode:?}");
    } else {
        camera.insert(Dlss::<crate::upscale::DlssSuperResolutionFeature> {
            perf_quality_mode,
            reset: true,
            ..default()
        });
        info!("DLSS Super Resolution: {perf_quality_mode:?}");
    }
    support
}

pub(super) fn history_reset((sr, rr): (Option<&Dlss>, Option<&RayReconstruction>)) -> bool {
    sr.is_some_and(|sr| sr.reset) || rr.is_some_and(|rr| rr.reset)
}

pub(super) struct NativeDlssPlugin;
impl Plugin for NativeDlssPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(crate::GameState::StartingSession), reset_history);
        embedded_asset!(app, "dlss_inputs.wesl");
        embedded_asset!(app, "dlss_motion.wesl");
        let shader = load_embedded_asset!(app, "dlss_inputs.wesl");
        let motion_shader = load_embedded_asset!(app, "dlss_motion.wesl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(NativeMotion::new(motion_shader))
            .insert_resource(DlssInputPipeline {
                shader,
                variants: default(),
            })
            .add_systems(
                Render,
                (
                    jitter_native_scene
                        .after(RenderSystems::PrepareViews)
                        .before(RenderSystems::Queue),
                    prepare_inputs.in_set(RenderSystems::PrepareBindGroups),
                    motion::prepare.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            .configure_sets(
                Core3d,
                (
                    Core3dSystems::Prepass.run_if(stock_prepass),
                    Core3dSystems::MainPass.run_if(stock_prepass),
                ),
            )
            .add_systems(
                Core3d,
                (write_inputs, motion::render)
                    .chain()
                    .after(super::frame::NativeMainPass)
                    .before(Core3dSystems::EarlyPostProcess),
            );
    }
}

pub(crate) fn reset_history(world: &mut World) {
    let mut cameras = world.query_filtered::<&mut Dlss, With<super::GameCamera>>();
    for mut dlss in cameras.iter_mut(world) {
        dlss.reset = true;
    }
    let mut cameras = world.query_filtered::<&mut RayReconstruction, With<super::GameCamera>>();
    for mut rr in cameras.iter_mut(world) {
        rr.reset = true;
    }
    let mut cameras = world.query_filtered::<&mut crate::upscale::neural_rendering::DlssNeuralRendering, With<super::GameCamera>>();
    for mut nr in cameras.iter_mut(world) {
        nr.reset = true;
    }
}

pub(super) fn toggle_neural_rendering(
    keys: Res<ButtonInput<KeyCode>>,
    mut cameras: Query<
        &mut crate::upscale::neural_rendering::DlssNeuralRendering,
        With<super::GameCamera>,
    >,
) {
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    for mut nr in &mut cameras {
        nr.intensity = if nr.intensity == 0.0 { 1.0 } else { 0.0 };
        nr.reset = true;
        info!(
            "DLSS Neural Rendering {}",
            if nr.intensity == 0.0 {
                "disabled"
            } else {
                "enabled"
            }
        );
    }
}

// Bevy's D32 prepass cannot copy the native D32S8 attachment.
fn stock_prepass(view: ViewQuery<Has<NativeRenderView>>) -> bool {
    !view.into_inner()
}

fn jitter_native_scene(
    mut motion: ResMut<NativeMotion>,
    frame: Res<bevy::diagnostic::FrameCount>,
    mut views: Query<
        (
            &TemporalJitter,
            &MainPassResolutionOverride,
            &ExtractedView,
            (Option<&Dlss>, Option<&RayReconstruction>),
            &MipBias,
            &mut NativeWorldScene,
            Option<&mut NativeFxFrame>,
            Option<&mut super::native_water::WaterScene>,
        ),
        WithDlss,
    >,
) {
    if views.is_empty() {
        motion.deactivate();
        return;
    }
    for (jitter, size, view, dlss, mip_bias, mut scene, effects, water) in &mut views {
        scene.texture_mip_scale = mip_bias.0.exp2();
        let unjittered = *scene;
        let offset = jitter.offset * Vec2::new(2., -2.) / size.0.as_vec2();
        let w = scene.view_projection_rows[3];
        scene.view_projection_rows[0] -= w * offset.x;
        scene.view_projection_rows[1] -= w * offset.y;
        motion.begin(
            view,
            &unjittered,
            &scene,
            frame.0,
            history_reset(dlss),
            dlss.1.is_some(),
        );
        if let Some(mut effects) = effects {
            effects.scene = *scene;
            effects.viewport_size = size.0;
        }
        if let Some(mut water) = water {
            water.world = *scene;
            water.render_target_size.x = size.0.x as f32;
            water.render_target_size.y = size.0.y as f32;
        }
    }
}

#[derive(Resource)]
struct DlssInputPipeline {
    shader: Handle<Shader>,
    variants: HashMap<(bool, bool), (CachedRenderPipelineId, BindGroupLayoutDescriptor)>,
}

impl DlssInputPipeline {
    fn variant(
        &mut self,
        cache: &PipelineCache,
        fullscreen: &FullscreenShader,
        hybrid: bool,
        rr: bool,
    ) -> &(CachedRenderPipelineId, BindGroupLayoutDescriptor) {
        self.variants.entry((hybrid, rr)).or_insert_with(|| {
            let sampled = || texture_2d(TextureSampleType::Float { filterable: false });
            let mut entries = DynamicBindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    sampled(),
                    texture_depth_2d(),
                    uniform_buffer::<Reprojection>(false),
                    sampled(),
                ),
            );
            let mut formats = vec![TextureFormat::Rgba16Float, TextureFormat::Rg16Float];
            if !rr {
                entries = entries.extend_sequential((sampled(),));
                formats.extend([TextureFormat::R8Unorm, TextureFormat::R8Unorm]);
            }
            if hybrid {
                entries = entries.extend_with_indices(((5, sampled()),));
            }
            if rr {
                entries = entries.extend_with_indices(((6, sampled()),));
                if hybrid {
                    entries = entries.extend_sequential((
                        storage_buffer_read_only::<u32>(false),
                        texture_storage_2d(
                            TextureFormat::Rgba16Float,
                            StorageTextureAccess::WriteOnly,
                        ),
                    ));
                }
                formats.extend([TextureFormat::Rgba16Float, TextureFormat::Rg16Float]);
            }
            let layout = BindGroupLayoutDescriptor::new("Origins DLSS inputs", &entries);
            let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("Origins DLSS color, depth and motion guides".into()),
                layout: vec![layout.clone()],
                vertex: fullscreen.to_vertex_state(),
                fragment: Some(FragmentState {
                    shader: self.shader.clone(),
                    entry_point: Some("fragment".into()),
                    shader_defs: vec![
                        ShaderDefVal::Bool("HYBRID".into(), hybrid),
                        ShaderDefVal::Bool("RR".into(), rr),
                    ],
                    targets: formats
                        .into_iter()
                        .map(|format| {
                            Some(ColorTargetState {
                                format,
                                blend: None,
                                write_mask: ColorWrites::ALL,
                            })
                        })
                        .collect(),
                    ..default()
                }),
                depth_stencil: Some(DepthStencilState {
                    format: TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(CompareFunction::Always),
                    stencil: default(),
                    bias: default(),
                }),
                ..default()
            });
            (id, layout)
        })
    }
}

#[derive(Clone, Copy, ShaderType)]
struct Reprojection {
    world_from_clip: Mat4,
    clip_from_world: Mat4,
    previous_clip_from_world: Mat4,
    render_size: Vec4,
    jitter_delta: Vec4,
    eye: Vec4,
}

pub(super) fn weapon_detail_layout() -> BindGroupLayoutDescriptor {
    let color = || texture_2d(TextureSampleType::Float { filterable: false });
    BindGroupLayoutDescriptor::new(
        "Native weapon resolve",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                uniform_buffer::<Reprojection>(false),
                color(),
                texture_depth_2d(),
                color(),
                texture_depth_2d(),
                color(),
            ),
        ),
    )
}

// Only Super Resolution consumes a current-color bias. Ray Reconstruction
// uses the same two attachment slots for specular albedo and motion.
struct ReactiveMasks {
    bias: CachedTexture,
    reactive: [CachedTexture; 2],
}

#[derive(Component)]
pub(crate) struct DlssInputs {
    pipeline: CachedRenderPipelineId,
    source_ids: [Option<TextureViewId>; 7],
    group: [BindGroup; 2],
    uniforms: UniformBuffer<Reprojection>,
    previous_clip_from_world: Mat4,
    size: UVec2,
    masks: Option<ReactiveMasks>,
    index: usize,
    frame: u32,
    pub(super) rendered_input: Option<TextureViewId>,
    pub(super) weapon_detail: Option<BindGroup>,
    jitter: Vec2,
}

fn prepare_inputs(
    mut commands: Commands,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    fullscreen: Res<FullscreenShader>,
    images: Res<RenderAssets<GpuImage>>,
    mut textures: ResMut<TextureCache>,
    frame: Res<bevy::diagnostic::FrameCount>,
    mut pipeline: ResMut<DlssInputPipeline>,
    mut views: Query<
        (
            Entity,
            &ExtractedView,
            &ViewPrepassTextures,
            &super::frame::NativeSceneColor,
            &super::frame::NativeDepthImage,
            &ViewDepthStencilTexture,
            &MainPassResolutionOverride,
            &TemporalJitter,
            (Option<&Dlss>, Option<&RayReconstruction>),
            Option<&HybridOutput>,
            Option<&mut DlssInputs>,
        ),
        (With<NativeRenderView>, WithDlss),
    >,
) {
    for (entity, view, prepass, color, native_depth, depth, size, jitter, dlss, hybrid, previous) in
        &mut views
    {
        let rr = dlss.1.is_some();
        let hdr = hybrid.map(|output| &output.hdr.default_view);
        let traced_guides = hybrid.filter(|_| rr);
        let guides = if rr {
            let (Some(gbuffer), Some(guide_depth)) = (&color.gbuffer, &prepass.depth) else {
                continue;
            };
            Some((gbuffer, &guide_depth.texture))
        } else {
            None
        };
        let Some(before) = images.get(native_depth.resolved_scene) else {
            continue;
        };
        let history_valid = previous.as_ref().is_some_and(|p| {
            p.rendered_input.is_some() && p.frame == frame.0.wrapping_sub(1) && p.size == size.0
        }) && !history_reset(dlss);
        let view_from_world = view.world_from_view.to_matrix().inverse();
        let clip_from_world = view.clip_from_view * view_from_world;
        let mut projection = view.clip_from_view;
        jitter.jitter_projection(&mut projection, size.0.as_vec2());
        let world_from_clip = (projection * view_from_world).inverse();
        let mut data = Reprojection {
            world_from_clip,
            clip_from_world,
            previous_clip_from_world: previous
                .as_ref()
                .filter(|_| history_valid)
                .map_or(clip_from_world, |previous| {
                    previous.previous_clip_from_world
                }),
            render_size: size
                .0
                .as_vec2()
                .extend(if history_valid { 1. } else { 0. })
                .extend(f32::from(hdr.is_some()) + f32::from(traced_guides.is_some())),
            jitter_delta: previous
                .as_ref()
                .filter(|_| history_valid)
                .map_or(Vec2::ZERO, |p| jitter.offset - p.jitter)
                .extend(jitter.offset.x)
                .extend(jitter.offset.y),
            eye: view.world_from_view.translation().extend(1.),
        };
        let depth = depth
            .attachment
            .depth_stencil_views()
            .depth_only_view()
            .expect("native depth aspect");
        let source = &color.image.default_view;
        let ids = [
            Some(source.id()),
            Some(depth.id()),
            Some(before.texture_view.id()),
            hdr.map(|view| view.id()),
            guides.map(|(gbuffer, _)| gbuffer.normal.default_view.id()),
            guides.map(|(gbuffer, _)| gbuffer.albedo.default_view.id()),
            prepass
                .depth
                .as_ref()
                .map(|depth| depth.texture.default_view.id()),
        ];
        if let Some(mut previous) = previous.filter(|previous| previous.source_ids == ids) {
            previous.uniforms.set(data);
            previous.uniforms.write_buffer(&device, &queue);
            previous.previous_clip_from_world = clip_from_world;
            previous.size = size.0;
            previous.index = traced_guides.map_or(previous.index ^ 1, |out| out.index);
            previous.frame = frame.0;
            previous.rendered_input = None;
            previous.jitter = jitter.offset;
            continue;
        }
        let (pipeline_id, layout) = pipeline.variant(&cache, &fullscreen, hdr.is_some(), rr);
        data.render_size.z = 0.;
        let mut uniforms = UniformBuffer::from(data);
        uniforms.write_buffer(&device, &queue);
        let descriptor = TextureDescriptor {
            label: Some("DLSS current-color bias"),
            size: Extent3d {
                width: color.size.x,
                height: color.size.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::R8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            #[cfg(feature = "renzora")]
            texture_binding_view_dimension: None,
            view_formats: &[],
        };
        let masks = (!rr).then(|| ReactiveMasks {
            bias: textures.get(&device, descriptor.clone()),
            reactive: std::array::from_fn(|_| textures.get(&device, descriptor.clone())),
        });
        let lit_normals = traced_guides.map(|out| {
            textures.get(
                &device,
                TextureDescriptor {
                    label: Some("RR shaded normal and roughness"),
                    size: out.hdr.texture.size(),
                    format: TextureFormat::Rgba16Float,
                    usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                    ..descriptor.clone()
                },
            )
        });
        if let Some((gbuffer, depth)) = guides {
            let mut guide = |label, format| {
                textures.get(
                    &device,
                    TextureDescriptor {
                        label: Some(label),
                        format,
                        ..descriptor.clone()
                    },
                )
            };
            commands
                .entity(entity)
                .insert(ViewDlssRayReconstructionTextures {
                    diffuse_albedo: gbuffer.albedo.clone(),
                    specular_albedo: guide("RR specular albedo", TextureFormat::Rgba16Float),
                    normal_roughness: lit_normals.as_ref().unwrap_or(&gbuffer.normal).clone(),
                    depth: depth.clone(),
                    specular_motion_vectors: guide("RR specular motion", TextureFormat::Rg16Float),
                });
        }
        let group = std::array::from_fn(|index| {
            let mut entries = DynamicBindGroupEntries::sequential((
                source,
                depth,
                uniforms.binding().unwrap(),
                &before.texture_view,
            ));
            if let Some(masks) = &masks {
                entries = entries.extend_sequential((&masks.reactive[index ^ 1].default_view,));
            }
            if let Some(hdr) = hdr {
                entries = entries.extend_with_indices(((5, hdr),));
            }
            if let Some((gbuffer, _)) = guides {
                entries = entries.extend_with_indices(((6, &gbuffer.normal.default_view),));
            }
            if let (Some(out), Some(normals)) = (traced_guides, &lit_normals) {
                entries = entries.extend_sequential((
                    out.history[index].as_entire_binding(),
                    &normals.default_view,
                ));
            }
            device.create_bind_group(
                "Origins DLSS source",
                &cache.get_bind_group_layout(layout),
                &entries,
            )
        });
        let weapon_detail = prepass.depth.as_ref().map(|guide| {
            device.create_bind_group(
                "Native weapon resolve",
                &cache.get_bind_group_layout(&weapon_detail_layout()),
                &BindGroupEntries::sequential((
                    uniforms.binding().unwrap(),
                    source,
                    depth,
                    &before.texture_view,
                    &guide.texture.default_view,
                    hdr.unwrap_or(&before.texture_view),
                )),
            )
        });
        let mut camera = commands.entity(entity);
        if let Some(masks) = &masks {
            camera.insert(DlssBiasCurrentColor(masks.bias.default_view.clone()));
        } else {
            camera.remove::<DlssBiasCurrentColor>();
        }
        camera.insert(DlssInputs {
            pipeline: *pipeline_id,
            source_ids: ids,
            group,
            uniforms,
            previous_clip_from_world: clip_from_world,
            size: size.0,
            masks,
            index: traced_guides.map_or(0, |out| out.index),
            frame: frame.0,
            rendered_input: None,
            weapon_detail,
            jitter: jitter.offset,
        });
    }
}

fn write_inputs(
    view: ViewQuery<
        (
            &ViewTarget,
            &ViewPrepassTextures,
            &mut DlssInputs,
            Option<&ViewDlssRayReconstructionTextures>,
        ),
        WithDlss,
    >,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (target, prepass, mut inputs, guides) = view.into_inner();
    let Some(pipeline) = cache.get_render_pipeline(inputs.pipeline) else {
        return;
    };
    let (Some(depth), Some(motion)) = (&prepass.depth, &prepass.motion_vectors) else {
        return;
    };
    let (first, second) = if let Some(masks) = &inputs.masks {
        (
            &masks.bias.default_view,
            &masks.reactive[inputs.index].default_view,
        )
    } else if let Some(guides) = guides {
        (
            &guides.specular_albedo.default_view,
            &guides.specular_motion_vectors.default_view,
        )
    } else {
        return;
    };
    let output = target.post_process_write();
    let attachments = [
        output.destination,
        &motion.texture.default_view,
        first,
        second,
    ]
    .map(|view| {
        Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(default()),
                store: StoreOp::Store,
            },
        })
    });
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("Origins native DLSS inputs"),
            color_attachments: &attachments,
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: depth.depth_stencil_views().depth_only_view().unwrap(),
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(0.),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_viewport(0., 0., inputs.size.x as f32, inputs.size.y as f32, 0., 1.);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &inputs.group[inputs.index], &[]);
    pass.draw(0..3, 0..1);
    drop(pass);
    inputs.rendered_input = Some(output.destination.id());
}
