use crate::upscale::Dlss;
pub(super) mod animation;
pub(super) mod emission;
pub(super) mod gbuffer;
mod lights;
pub(crate) use lights::Fixture;
use lights::Lighting;
pub(super) mod materials;
pub(crate) mod scene;
mod temporal;

use super::{
    dlss::{RayReconstruction, history_reset},
    frame::{NATIVE_COLOR_FORMAT, NativeSceneColor},
    native::NativeWorldScene,
};
use crate::assets::SOURCE_UNIT_METERS;
use bevy::{
    camera::MainPassResolutionOverride,
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        camera::TemporalJitter,
        diagnostic::RecordDiagnostics,
        render_resource::*,
        renderer::{RenderAdapterInfo, RenderContext, RenderDevice, RenderQueue, ViewQuery},
        texture::{CachedTexture, TextureCache},
        view::{ExtractedView, ViewDepthStencilTexture},
    },
};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    #[default]
    Original,
    Balanced,
    Quality,
    Ultra,
}

impl Mode {
    fn parse(setting: &str) -> Option<Self> {
        Some(match setting {
            "original" => Self::Original,
            "balanced" => Self::Balanced,
            "quality" => Self::Quality,
            "ultra" => Self::Ultra,
            _ => return None,
        })
    }
}

static MODE: OnceLock<Mode> = OnceLock::new();

pub(crate) fn active_mode() -> Mode {
    MODE.get().copied().unwrap_or_default()
}

pub(crate) fn enabled() -> bool {
    active_mode() != Mode::Original
}

#[cfg(feature = "dev-tools")]
#[derive(Clone, Copy, Default, serde::Serialize)]
struct SceneStats {
    tlas_instances: usize,
    unique_blas: usize,
    rigid_instances: usize,
    model_instances: usize,
    skinned_instances: usize,
    camera_only_models: usize,
    hidden_models: usize,
    pending_models: usize,
    edited_surfaces: usize,
    materials: usize,
    builds: u64,
}

#[cfg(feature = "dev-tools")]
#[derive(Default, serde::Serialize)]
struct TraceStats {
    emissive_lights: emission::Stats,
    completed_frames: u64,
    spatial_denoise: bool,
    temporal_lighting: temporal::Stats,
    weapon_resolves: u64,
    size: [u32; 2],
    #[serde(flatten)]
    scene: SceneStats,
}

#[cfg(feature = "dev-tools")]
static TRACES: std::sync::LazyLock<std::sync::Mutex<TraceStats>> =
    std::sync::LazyLock::new(Default::default);

#[cfg(feature = "dev-tools")]
pub(super) fn weapon_resolved() {
    TRACES.lock().unwrap().weapon_resolves += 1;
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect() -> serde_json::Value {
    let mut data = serde_json::to_value(&*TRACES.lock().unwrap()).unwrap();
    data["mode"] = serde_json::json!(active_mode());
    data["contact_shadows"] = super::contact::inspect();
    data["film_bloom"] = super::native_film::inspect_bloom();
    data["gel"] = super::gel::diagnostics::inspect();
    data
}

pub(super) struct HybridPlugin;

impl Plugin for HybridPlugin {
    fn build(&self, app: &mut App) {
        if app.get_sub_app(RenderApp).is_none() {
            return;
        };

        let mode = match std::env::var("ORIGINS_RENDERER") {
            Ok(setting) => Mode::parse(&setting).unwrap_or_else(|| {
                warn!("Unknown ORIGINS_RENDERER={setting:?}. Using the original renderer.");
                Mode::Original
            }),
            Err(_) => {
                let game = app
                    .world()
                    .resource::<crate::input::ControlSettings>()
                    .graphics
                    .renderer;
                #[cfg(feature = "renzora")]
                let game = crate::renzora::preview::requested(app.world().get_resource(), game);
                game
            }
        };
        if mode == Mode::Original {
            return;
        }
        app.add_plugins(animation::AnimationPlugin);
        emission::install(app);
        let render = app.sub_app_mut(RenderApp);
        scene::install(render);
        materials::install(render);
        lights::install(render);
        render
            .insert_resource(RequestedMode(mode))
            .add_systems(RenderStartup, create_pipelines.run_if(enabled))
            .add_systems(
                Render,
                prepare
                    .in_set(RenderSystems::PrepareResources)
                    .run_if(enabled),
            );
    }

    fn finish(&self, app: &mut App) {
        let Some(render) = app.get_sub_app(RenderApp) else {
            return;
        };
        let world = render.world();
        let Some(requested) = world.get_resource::<RequestedMode>() else {
            return;
        };
        let device = world.resource::<RenderDevice>();
        let adapter = world.resource::<RenderAdapterInfo>();
        if !supported(device, adapter) {
            warn!(
                "Required Vulkan ray features or resource limits unavailable on {}. Using original rendering.",
                adapter.name
            );
            return;
        }
        let mode = *MODE.get_or_init(|| requested.0);
        info!(
            "Origins hybrid {mode:?} on {} with Vulkan ray queries, max TLAS instances {}",
            adapter.name,
            device.limits().max_tlas_instance_count
        );
    }
}

/// The inspector reports the same hardware constraints that gate the renderer.
pub(crate) fn supported(device: &RenderDevice, adapter: &RenderAdapterInfo) -> bool {
    let required =
        WgpuFeatures::EXPERIMENTAL_RAY_QUERY | WgpuFeatures::EXPERIMENTAL_RAY_HIT_VERTEX_RETURN;
    let limits = device.limits();
    adapter.backend == wgpu::Backend::Vulkan
        && device.features().contains(required)
        && limits.max_acceleration_structures_per_shader_stage > 0
        && limits.max_blas_geometry_count > 0
        && limits.max_blas_primitive_count > 0
        && limits.max_tlas_instance_count > 0
        && limits.max_bindings_per_bind_group >= 20
        && limits.max_uniform_buffers_per_shader_stage >= 2
        && limits.max_samplers_per_shader_stage >= 1
        && limits.max_storage_buffers_per_shader_stage >= 6
        && limits.max_sampled_textures_per_shader_stage >= 9
        && limits.max_storage_textures_per_shader_stage >= 1
        && limits.max_color_attachments >= 3
        && limits.max_color_attachment_bytes_per_sample >= 24
        && limits.max_texture_dimension_2d >= 4096
        && storage_limit(&limits) >= CACHE_BYTES
}

const CACHE_BYTES: u64 = 8 * 1024 * 1024;

fn storage_limit(limits: &WgpuLimits) -> u64 {
    limits
        .max_buffer_size
        .min(limits.max_storage_buffer_binding_size)
}

#[derive(Resource)]
struct RequestedMode(Mode);

#[derive(Clone, Copy, Default, ShaderType, PartialEq)]
struct Light {
    position_radius: Vec4,
    rgb_inner: Vec4,
    direction_outer: Vec4,
    projector: Vec4,
    shell: f32,
    inv_falloff_sq: f32,
    beam_length: f32,
    emitter_radius: f32,
}

#[derive(ShaderType, Default)]
struct TraceView {
    world_from_clip: Mat4,
    previous_clip_from_world: Mat4,
    eye_frame: Vec4,
    sun_direction: Vec4,
    sun_rgb: Vec4,
    fog_color: Vec4,
    options: Vec4,
    fog_consts: Vec4,
    fog_sun: Vec4,
    fog_fade: Vec4,
    render_size: UVec2,
    beam_tiles: [UVec4; 32],
    beams: [Light; 32],
}

impl TraceView {
    fn bin_beams(&mut self, clip: Mat4, lights: &[Light]) {
        let mut count = 0;
        let row_length = Vec4::from_array(std::array::from_fn(|i| clip.row(i).truncate().length()));
        for light in lights {
            let lens = light.position_radius.truncate();
            let axis = light.direction_outer.truncate();
            let radius = light.beam_length / (2. * light.direction_outer.w.max(0.5));
            let center = if light.direction_outer.w > 0.5 {
                lens + axis * radius
            } else {
                lens
            };
            let p = clip * center.extend(1.);
            let extent = row_length * radius;
            let far = p.w + extent.w;
            if far <= 0. {
                continue;
            }
            let near = (p.w - extent.w).max(0.0001);
            let left = p.xy() - extent.xy();
            let right = p.xy() + extent.xy();
            let min = (left / near).min(left / far).max(Vec2::NEG_ONE);
            let max = (right / near).max(right / far).min(Vec2::ONE);
            if min.cmpgt(max).any() {
                continue;
            }
            if count == self.beams.len() {
                warn_once!("Hybrid lantern tile mask is full");
                break;
            }
            self.beams[count] = *light;
            let tile = |p: Vec2| {
                ((p + 1.) * Vec2::new(8., 4.))
                    .as_uvec2()
                    .min(UVec2::new(15, 7))
            };
            let lo = tile(min);
            let hi = tile(max);
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let i = (y * 16 + x) as usize;
                    self.beam_tiles[i / 4][i % 4] |= 1 << count;
                }
            }
            count += 1;
        }
    }
}

#[derive(Resource)]
pub(super) struct Pipelines {
    indirect: ComputePipeline,
    indirect_layout: BindGroupLayout,
    trace: ComputePipeline,
    trace_layout: BindGroupLayout,
    denoise: ComputePipeline,
    denoise_layout: BindGroupLayout,
    composite: RenderPipeline,
    composite_layout: BindGroupLayout,
    temporal: temporal::Pipeline,
}

fn create_pipelines(mut commands: Commands, device: Res<RenderDevice>) {
    let mut source = super::qa_shader_source("hybrid/trace.wgsl")
        .unwrap_or_else(|| include_str!("hybrid/trace.wgsl").to_owned());
    source.push_str(concat!(
        "\n",
        include_str!("native_brdf.wesl"),
        "\n",
        include_str!("native_projector.wesl")
    ));
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some("Origins hybrid lighting"),
        source: ShaderSource::Wgsl(source.into()),
    });
    let compute = |name| {
        device.create_compute_pipeline(&RawComputePipelineDescriptor {
            label: Some(name),
            layout: None,
            module: &module,
            entry_point: Some(name),
            compilation_options: default(),
            cache: None,
        })
    };
    let indirect = compute("bounce");
    let trace = compute("trace");
    let denoise = compute("denoise");
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some("Origins native transparency input"),
        source: ShaderSource::Wgsl(include_str!("hybrid/composite.wgsl").into()),
    });
    let composite = device.create_render_pipeline(&RawRenderPipelineDescriptor {
        label: Some("Origins hybrid composite"),
        layout: None,
        vertex: RawVertexState {
            module: &module,
            entry_point: Some("vertex"),
            compilation_options: default(),
            buffers: &[],
        },
        fragment: Some(RawFragmentState {
            module: &module,
            entry_point: Some("fragment"),
            compilation_options: default(),
            targets: &[Some(ColorTargetState {
                format: NATIVE_COLOR_FORMAT,
                blend: None,
                write_mask: ColorWrites::COLOR,
            })],
        }),
        primitive: default(),
        depth_stencil: None,
        multisample: default(),
        multiview_mask: None,
        cache: None,
    });
    commands.insert_resource(Pipelines {
        temporal: temporal::Pipeline::new(&device),
        indirect_layout: indirect.get_bind_group_layout(0).into(),
        indirect,
        trace_layout: trace.get_bind_group_layout(0).into(),
        denoise_layout: denoise.get_bind_group_layout(0).into(),
        denoise,
        composite_layout: composite.get_bind_group_layout(0).into(),
        trace,
        composite,
    });
}

#[derive(Component)]
pub(crate) struct HybridOutput {
    pub hdr: CachedTexture,
    pub rendered: bool,
    size: UVec2,
    pub(super) history: [Buffer; 2],
    samples: Buffer,
    cache: Buffer,
    uniforms: UniformBuffer<TraceView>,
    composite: BindGroup,
    temporal: Option<temporal::History>,
    clip_from_world: Mat4,
    frame: Option<u32>,
    history_valid: bool,
    emissive_lights: bool,
    pub(super) index: usize,
}

impl HybridOutput {
    /// Resolve the lighting using the final SR/RR color. The full-size weapon
    /// material pass reuses the source depth and color immediately afterwards.
    pub(super) fn after_reconstruction(
        &mut self,
        pipelines: &Pipelines,
        device: &RenderDevice,
        ctx: &mut RenderContext,
        result: &TextureView,
        color: &NativeSceneColor,
        depth: &ViewDepthStencilTexture,
        velocity: &TextureView,
    ) -> Option<&TextureView> {
        if !self.rendered {
            return None;
        }
        let history = self
            .temporal
            .as_mut()
            .filter(|h| h.needs_reconstruction())?;
        history.resolve(
            device,
            ctx.command_encoder(),
            &pipelines.temporal,
            self.index,
            result,
            &self.hdr.default_view,
            &color.image.default_view,
            depth.attachment.depth_stencil_views().depth_only_view()?,
            &color.gbuffer.as_ref()?.normal.default_view,
            Some(velocity),
        );
        Some(&history.output.default_view)
    }
}

fn allocate(
    size: UVec2,
    history_bytes: u64,
    textures: &mut TextureCache,
    device: &RenderDevice,
    pipelines: &Pipelines,
) -> HybridOutput {
    let hdr = textures.get(
        device,
        TextureDescriptor {
            label: Some("Origins hybrid radiance and specular distance"),
            size: Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::STORAGE_BINDING
                | TextureUsages::COPY_SRC
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::RENDER_ATTACHMENT,
            #[cfg(feature = "renzora")]
            texture_binding_view_dimension: None,
            view_formats: &[],
        },
    );
    let composite = device.create_bind_group(
        "Origins HDR to native",
        &pipelines.composite_layout,
        &BindGroupEntries::single(&hdr.default_view),
    );
    let history = std::array::from_fn(|_| {
        device.create_buffer(&BufferDescriptor {
            label: Some("Origins temporal radiance"),
            size: history_bytes,
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        })
    });
    let cache = device.create_buffer(&BufferDescriptor {
        label: Some("Origins world radiance cache"),
        size: CACHE_BYTES,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    HybridOutput {
        hdr,
        rendered: false,
        size,
        history,
        samples: device.create_buffer(&BufferDescriptor {
            label: Some("Origins incident radiance"),
            size: lighting_bytes((size + UVec2::ONE) / 2),
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        }),
        cache,
        uniforms: default(),
        composite,
        temporal: None,
        clip_from_world: Mat4::IDENTITY,
        frame: None,
        history_valid: false,
        emissive_lights: false,
        index: 0,
    }
}

// History and Incident each contain six 32-bit words per record.
fn lighting_bytes(size: UVec2) -> u64 {
    24 * u64::from(size.x) * u64::from(size.y)
}

fn prepare(
    mut commands: Commands,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipelines: Res<Pipelines>,
    lights: Res<Lighting>,
    emission: Res<emission::Sources>,
    frame: Res<bevy::diagnostic::FrameCount>,
    mut textures: ResMut<TextureCache>,
    mut views: Query<
        (
            Entity,
            &ExtractedView,
            &NativeWorldScene,
            &bevy::render::camera::ExtractedCamera,
            Option<&MainPassResolutionOverride>,
            Option<&TemporalJitter>,
            Option<&Dlss>,
            Option<&RayReconstruction>,
            Option<&mut HybridOutput>,
        ),
        With<super::frame::NativeRenderView>,
    >,
) {
    for (entity, view, scene, camera, internal, jitter, sr, rr, previous) in &mut views {
        let Some(size) = internal.map(|s| s.0).or(camera.physical_target_size) else {
            continue;
        };
        let limits = device.limits();
        // RR packs four roughness bytes per word, padding the last word of
        // each row. The unused previous binding must still fit one History.
        let history_bytes = if rr.is_some() {
            (4 * u64::from(size.x.div_ceil(4)) * u64::from(size.y)).max(24)
        } else {
            lighting_bytes(size)
        };
        if size.min_element() == 0
            || (size.max_element() + 7).div_ceil(8) > limits.max_compute_workgroups_per_dimension
            || history_bytes.max(lighting_bytes((size + UVec2::ONE) / 2)) > storage_limit(&limits)
        {
            if previous.is_some() {
                commands.entity(entity).remove::<HybridOutput>();
            }
            warn_once!("Hybrid history exceeds this device's storage limit at {size:?}");
            continue;
        }
        let mut new = None;
        let out = match previous
            .filter(|out| out.size == size && (out.uniforms.get().options.w > 0.) == rr.is_some())
        {
            Some(out) => out.into_inner(),
            None => new.insert(allocate(
                size,
                history_bytes,
                &mut textures,
                &device,
                &pipelines,
            )),
        };
        let mut projection = view.clip_from_view;
        if let Some(jitter) = jitter {
            jitter.jitter_projection(&mut projection, size.as_vec2());
        }
        let view_from_world = view.world_from_view.to_matrix().inverse();
        let matrix = projection * view_from_world;
        let stage = temporal::Stage::new(sr.is_some(), rr.is_some());
        let lens = temporal::Camera::new(view);
        let temporal = super::RenderFeature::TemporalLighting.enabled();
        let valid = out.rendered
            && out.emissive_lights == emission.enabled
            && out.frame == Some(frame.0.wrapping_sub(1))
            && out.temporal.is_some() == temporal
            && out
                .temporal
                .as_ref()
                .is_none_or(|h| h.continuous(stage, &lens))
            && !history_reset((sr, rr));
        if temporal {
            let display = camera.physical_target_size.unwrap_or(size);
            let settings = temporal::Frame {
                #[cfg(feature = "dev-tools")]
                frame: frame.0,
                stage,
                lens,
                size,
                display,
                clip: view.clip_from_view * view_from_world,
                jitter: jitter.map_or(Vec2::ZERO, |j| j.offset),
            };
            temporal::prepare(
                out,
                settings,
                valid,
                &device,
                &queue,
                &mut textures,
                &pipelines,
            );
        } else {
            out.temporal = None;
        }
        out.emissive_lights = emission.enabled;
        let sun = scene.sun_position;
        let mut uniforms = TraceView {
            world_from_clip: matrix.inverse(),
            previous_clip_from_world: if valid { out.clip_from_world } else { matrix },
            eye_frame: view
                .world_from_view
                .translation()
                .extend((frame.0 & 0x00ff_ffff) as f32),
            sun_direction: Vec4::new(sun.x, sun.z, -sun.y, scene.hdr_control0.x),
            sun_rgb: scene.sun_diffuse.with_w(f32::from(valid)),
            fog_color: scene.fog_color,
            options: Vec4::new(
                active_mode() as u8 as f32,
                scene.fog_consts2.x,
                lights.rain,
                f32::from(rr.is_some()),
            ),
            fog_consts: scene.fog_consts,
            fog_sun: Vec4::new(
                scene.sun_fog_dir.x,
                scene.sun_fog_dir.z,
                -scene.sun_fog_dir.y,
                scene.sun_fog_color.w,
            ),
            fog_fade: Vec4::new(
                scene.sun_fog.x,
                scene.sun_fog.y,
                SOURCE_UNIT_METERS.recip(),
                0.,
            ),
            render_size: size,
            ..default()
        };
        uniforms.bin_beams(matrix, &lights.beams);
        out.uniforms.set(uniforms);
        out.uniforms.write_buffer(&device, &queue);
        out.rendered = false;
        out.history_valid = valid;
        out.clip_from_world = matrix;
        out.frame = Some(frame.0);
        out.index ^= 1;
        if let Some(new) = new {
            info!(
                "Origins hybrid targets {}x{}, internal history {} MiB",
                size.x,
                size.y,
                (history_bytes * 2) >> 20
            );
            commands.entity(entity).insert(new);
        }
    }
}

pub(super) fn trace(
    view: ViewQuery<(
        &NativeSceneColor,
        &ViewDepthStencilTexture,
        Option<&mut HybridOutput>,
    )>,
    device: Res<RenderDevice>,
    pipelines: Res<Pipelines>,
    scene: Res<scene::RayScene>,
    materials: Res<materials::HitMaterials>,
    lights: Res<Lighting>,
    emission: Res<emission::Radiance>,
    masks: Res<super::projectors::Prepared>,
    mut ctx: RenderContext,
) {
    let (color, depth, Some(mut out)) = view.into_inner() else {
        return;
    };
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let encoder = ctx.command_encoder();
    let (Some(tlas), Some(materials), Some(gbuffer), Some(atlas), Some(triangles)) = (
        &scene.tlas,
        &materials.buffer,
        &color.gbuffer,
        &materials.atlas,
        &scene.triangles,
    ) else {
        let _clear = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Origins missing ray scene"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &out.hdr.default_view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(wgpu::Color {
                        r: 0.,
                        g: 0.,
                        b: 0.,
                        a: -1.,
                    }),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
        return;
    };
    let depth = depth
        .attachment
        .depth_stencil_views()
        .depth_only_view()
        .expect("native depth aspect");
    // Before trace populates the current history it can hold the quarter-rate
    // raw samples. RR consumes them directly and skips our spatial resolve.
    let spatial_denoise = out.uniforms.get().options.w == 0.;
    let raw = if spatial_denoise {
        &out.history[out.index]
    } else {
        &out.samples
    };
    let indirect = device.create_bind_group(
        "Origins indirect lighting",
        &pipelines.indirect_layout,
        &BindGroupEntries::with_indices((
            (0, tlas.as_binding()),
            (1, out.uniforms.binding().unwrap()),
            (2, depth),
            (3, &color.image.default_view),
            (4, &gbuffer.normal.default_view),
            (5, &gbuffer.albedo.default_view),
            (6, &out.hdr.default_view),
            (9, out.cache.as_entire_binding()),
            (10, materials.as_entire_binding()),
            (11, atlas),
            (12, triangles.as_entire_binding()),
            (13, lights.grid.binding().unwrap()),
            (14, raw.as_entire_binding()),
            (16, &masks.view),
            (17, &masks.sampler),
            (18, masks.table.binding().unwrap()),
            (19, &emission.colors),
        )),
    );
    let group = device.create_bind_group(
        "Origins hybrid lighting",
        &pipelines.trace_layout,
        &BindGroupEntries::with_indices((
            (0, tlas.as_binding()),
            (1, out.uniforms.binding().unwrap()),
            (2, depth),
            (3, &color.image.default_view),
            (4, &gbuffer.normal.default_view),
            (5, &gbuffer.albedo.default_view),
            (6, &out.hdr.default_view),
            (7, out.history[out.index ^ 1].as_entire_binding()),
            (8, out.history[out.index].as_entire_binding()),
            (10, materials.as_entire_binding()),
            (11, atlas),
            (12, triangles.as_entire_binding()),
            (13, lights.grid.binding().unwrap()),
            (14, out.samples.as_entire_binding()),
            (16, &masks.view),
            (17, &masks.sampler),
            (18, masks.table.binding().unwrap()),
            (19, &emission.colors),
        )),
    );
    if !out.history_valid {
        encoder.clear_buffer(&out.cache, 0, None);
    }
    let mut dispatch =
        |label, pipeline: &ComputePipeline, inputs: &BindGroup, size: UVec2, tile| {
            let span = diagnostics.time_span(encoder, label);
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some(label),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, inputs, &[]);
            pass.dispatch_workgroups(size.x.div_ceil(tile), size.y.div_ceil(tile), 1);
            drop(pass);
            span.end(encoder);
        };
    let size = out.size;
    dispatch(
        "Origins indirect lighting",
        &pipelines.indirect,
        &indirect,
        size,
        16,
    );
    if spatial_denoise {
        let inputs = device.create_bind_group(
            "Origins spatial indirect resolve",
            &pipelines.denoise_layout,
            &BindGroupEntries::with_indices((
                (1, out.uniforms.binding().unwrap()),
                (3, &color.image.default_view),
                (5, &gbuffer.albedo.default_view),
                (14, out.samples.as_entire_binding()),
                (15, raw.as_entire_binding()),
            )),
        );
        dispatch(
            "Origins spatial indirect resolve",
            &pipelines.denoise,
            &inputs,
            size,
            16,
        );
    }
    // Only the native shadow filter shifts workgroups over tile boundaries.
    let padded = if spatial_denoise {
        size + UVec2::splat(7)
    } else {
        size
    };
    dispatch(
        "Origins direct lighting and resolve",
        &pipelines.trace,
        &group,
        padded,
        8,
    );
    let index = out.index;
    let out = &mut *out;
    let mut composite = &out.composite;
    if let Some(history) = &mut out.temporal {
        if history.needs_reconstruction() {
            // Keep the exact untraced image, including refractive opaque surfaces.
            // The normal snapshot used for water predates those draws.
            history.save_reference(encoder, &color.image.texture);
        } else {
            history.resolve(
                &device,
                encoder,
                &pipelines.temporal,
                index,
                &out.hdr.default_view,
                &out.hdr.default_view,
                &color.image.default_view,
                depth,
                &gbuffer.normal.default_view,
                None,
            );
            composite = &history.composite;
        }
    }
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("Origins hybrid to source transparency"),
        color_attachments: &[Some(color.attachment())],
        ..default()
    });
    pass.set_pipeline(&pipelines.composite);
    pass.set_bind_group(0, composite, &[]);
    pass.set_viewport(0., 0., size.x as f32, size.y as f32, 0., 1.);
    pass.draw(0..3, 0..1);
    #[cfg(feature = "dev-tools")]
    {
        let stats = scene.stats;
        pass.on_submitted_work_done(move || {
            let mut state = TRACES.lock().unwrap();
            state.completed_frames += 1;
            state.spatial_denoise = spatial_denoise;
            state.temporal_lighting.enabled = super::RenderFeature::TemporalLighting.enabled();
            state.size = size.to_array();
            state.scene = stats;
        });
    }
    out.rendered = true;
}
