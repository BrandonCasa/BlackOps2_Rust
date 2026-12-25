//! Adapt the source renderer's encoded color and native depth to Bevy's DLSS inputs.
use super::{
    frame::NativeRenderView, hybrid::HybridOutput, native::NativeWorldScene,
    native_effect::NativeFxFrame,
};
mod motion;
use bevy::{
    anti_alias::dlss::{
        Dlss, DlssBiasCurrentColor, DlssPerfQualityMode, DlssRayReconstructionFeature,
        ViewDlssRayReconstructionTextures,
    },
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

// The Bevy support marker checks Vulkan extensions. NGX also requires a
// sufficiently recent driver for the 310.9.1 Windows reconstruction model.
fn supports_rr_driver(vendor: u32, version: &str) -> bool {
    vendor == 0x10de
        && version
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            .is_some_and(|major| major >= 580)
}

pub(super) fn configure(
    camera: &mut EntityCommands,
    sr_supported: bool,
    rr_supported: bool,
    adapter: Option<&RenderAdapterInfo>,
) {
    if !sr_supported {
        warn!("DLSS unavailable; rendering at native resolution");
        return;
    }
    let hybrid = super::hybrid::enabled();
    let perf_quality_mode = if hybrid || std::env::var("ORIGINS_DLSS_QUALITY").as_deref() == Ok("1")
    {
        DlssPerfQualityMode::Quality
    } else {
        DlssPerfQualityMode::UltraPerformance
    };
    // RR performs its own upscaling. Never attach both NGX features to the same camera.
    if hybrid && std::env::var("ORIGINS_DLSS_RR").as_deref() != Ok("0") {
        let runtime_present = std::env::current_exe()
            .is_ok_and(|exe| exe.with_file_name("nvngx_dlssd.dll").is_file());
        let driver_supported =
            adapter.is_some_and(|info| supports_rr_driver(info.vendor, &info.driver_info));
        if rr_supported && runtime_present && driver_supported {
            camera.insert(RayReconstruction {
                perf_quality_mode,
                reset: true,
                ..default()
            });
            info!("DLSS Ray Reconstruction: {perf_quality_mode:?}");
            return;
        }
        warn!(
            "DLSS Ray Reconstruction unavailable (Vulkan support {rr_supported}, runtime {runtime_present}, compatible driver {driver_supported}), using Super Resolution"
        );
    }
    camera.insert(Dlss::<bevy::anti_alias::dlss::DlssSuperResolutionFeature> {
        perf_quality_mode,
        reset: true,
        ..default()
    });
    info!("DLSS Super Resolution: {perf_quality_mode:?}");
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
    let mut cameras = world.query_filtered::<&mut bevy::anti_alias::dlss::neural_rendering::DlssNeuralRendering, With<super::GameCamera>>();
    for mut nr in cameras.iter_mut(world) {
        nr.reset = true;
    }
}

pub(super) fn toggle_neural_rendering(
    keys: Res<ButtonInput<KeyCode>>,
    mut cameras: Query<
        &mut bevy::anti_alias::dlss::neural_rendering::DlssNeuralRendering,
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

// The native D32S8 main attachment cannot be copied by Bevy's D32 prepass.
// write_inputs supplies the DLSS prepass textures after the native main pass.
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
    for (jitter, size, view, dlss, mip_bias, mut scene, effects, water) in &mut views {
        scene.texture_mip_scale = mip_bias.0.exp2();
        let unjittered = *scene;
        let offset = jitter.offset * Vec2::new(2., -2.) / size.0.as_vec2();
        let w = scene.view_projection_rows[3];
        scene.view_projection_rows[0] -= w * offset.x;
        scene.view_projection_rows[1] -= w * offset.y;
        motion.begin(view, &unjittered, &scene, frame.0, history_reset(dlss));
        if let Some(mut effects) = effects {
            effects.scene = *scene;
        }
        if let Some(mut water) = water {
            water.world = *scene;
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
                    sampled(),
                ),
            );
            let mut formats = vec![
                TextureFormat::Rgba16Float,
                TextureFormat::Rg16Float,
                TextureFormat::R8Unorm,
                TextureFormat::R8Unorm,
            ];
            if hybrid {
                entries = entries.extend_sequential((sampled(),));
            }
            if rr {
                entries = entries.extend_with_indices(((6, sampled()),));
                if hybrid {
                    entries = entries.extend_sequential((
                        storage_buffer_read_only::<UVec4>(false),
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

#[derive(Component)]
struct DlssInputs {
    pipeline: CachedRenderPipelineId,
    source_ids: [Option<TextureViewId>; 7],
    group: [BindGroup; 2],
    uniforms: UniformBuffer<Reprojection>,
    previous_clip_from_world: Mat4,
    size: UVec2,
    bias: CachedTexture,
    reactive: [CachedTexture; 2],
    index: usize,
    frame: u32,
    rendered: bool,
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
        let history_valid = previous
            .as_ref()
            .is_some_and(|p| p.rendered && p.frame == frame.0.wrapping_sub(1) && p.size == size.0)
            && !history_reset(dlss);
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
                .extend(0.),
            jitter_delta: previous
                .as_ref()
                .filter(|_| history_valid)
                .map_or(Vec2::ZERO, |p| jitter.offset - p.jitter)
                .extend(0.)
                .extend(0.),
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
            guides.map(|(_, depth)| depth.default_view.id()),
        ];
        if let Some(mut previous) = previous.filter(|previous| previous.source_ids == ids) {
            previous.uniforms.set(data);
            previous.uniforms.write_buffer(&device, &queue);
            previous.previous_clip_from_world = clip_from_world;
            previous.size = size.0;
            previous.index = traced_guides.map_or(previous.index ^ 1, |out| out.index);
            previous.frame = frame.0;
            previous.rendered = false;
            previous.jitter = jitter.offset;
            continue;
        }
        // New source attachments allocate new mask history, even at the same resolution.
        // During loading or an unsupported resize the camera can still have
        // reconstruction active before a trace target is available.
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
            view_formats: &[],
        };
        let bias = textures.get(&device, descriptor.clone());
        let reactive = std::array::from_fn(|_| textures.get(&device, descriptor.clone()));
        // Ray visibility determines wetness, so the pre-lighting raster
        // roughness alone cannot describe the surface that RR will denoise.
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
            // Reuse the primary diffuse material and resolved motion depth.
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
                &reactive[index ^ 1].default_view,
            ));
            if let Some(hdr) = hdr {
                entries = entries.extend_sequential((hdr,));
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
        commands.entity(entity).insert((
            DlssBiasCurrentColor(bias.default_view.clone()),
            DlssInputs {
                pipeline: *pipeline_id,
                source_ids: ids,
                group,
                uniforms,
                previous_clip_from_world: clip_from_world,
                size: size.0,
                bias,
                reactive,
                index: traced_guides.map_or(0, |out| out.index),
                frame: frame.0,
                rendered: false,
                jitter: jitter.offset,
            },
        ));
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
    let output = target.post_process_write();
    let attachments = [
        Some(output.destination),
        Some(&motion.texture.default_view),
        Some(&inputs.bias.default_view),
        Some(&inputs.reactive[inputs.index].default_view),
        guides.map(|g| &g.specular_albedo.default_view),
        guides.map(|g| &g.specular_motion_vectors.default_view),
    ]
    .map(|attachment| {
        attachment.map(|view| RenderPassColorAttachment {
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
            color_attachments: &attachments[..if guides.is_some() { 6 } else { 4 }],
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
    inputs.rendered = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::GameCamera;

    #[test]
    fn reconstruction_requires_compatible_nvidia_driver() {
        assert!(supports_rr_driver(0x10de, "580.00"));
        assert!(supports_rr_driver(0x10de, "621.40.0.0"));
        assert!(!supports_rr_driver(0x10de, "579.99"));
        assert!(!supports_rr_driver(0x10de, "?"));
        assert!(!supports_rr_driver(0x1002, "621.40"));
    }

    #[test]
    fn camera_cut_resets_either_dlss_feature_on_game_cameras_only() {
        let mut world = World::new();
        let sr = world.spawn((GameCamera, <Dlss>::default())).id();
        let rr = world.spawn((GameCamera, RayReconstruction::default())).id();
        let unrelated = world.spawn(RayReconstruction::default()).id();
        reset_history(&mut world);
        assert!(history_reset((world.get::<Dlss>(sr), None)));
        assert!(history_reset((None, world.get::<RayReconstruction>(rr))));
        assert!(!history_reset((
            None,
            world.get::<RayReconstruction>(unrelated)
        )));
    }
}
