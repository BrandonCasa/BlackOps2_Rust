//! Hardware ray queries over the native map. The game owns a single Vulkan
//! device and one native camera. The rendering mode is fixed at device startup.
pub(super) mod animation;
pub(super) mod gbuffer;
pub(super) mod materials;
pub(crate) mod scene;
mod timing;

use super::{
    dlss::{RayReconstruction, history_reset},
    frame::{NATIVE_COLOR_FORMAT, NativeSceneColor},
    native::NativeWorldScene,
    native_light::FxOmniLight,
};
use crate::{
    assets::SOURCE_UNIT_METERS,
    environment::weather::{Weather, WeatherKind},
};
use bevy::{
    anti_alias::dlss::Dlss,
    camera::MainPassResolutionOverride,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems,
        camera::TemporalJitter,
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

pub(super) struct HybridPlugin;

impl Plugin for HybridPlugin {
    fn build(&self, app: &mut App) {
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        timing::install(render);
        let mode = match std::env::var("ORIGINS_RENDERER") {
            Ok(setting) => Mode::parse(&setting).unwrap_or_else(|| {
                warn!("Unknown ORIGINS_RENDERER={setting:?}. Using the original renderer.");
                Mode::Original
            }),
            Err(_) => {
                app.world()
                    .resource::<crate::input::ControlSettings>()
                    .renderer
            }
        };
        if mode == Mode::Original {
            return;
        }
        app.add_plugins(animation::AnimationPlugin);
        let render = app.sub_app_mut(RenderApp);
        scene::install(render);
        materials::install(render);
        render
            .insert_resource(RequestedMode(mode))
            .init_resource::<Lighting>()
            .add_systems(RenderStartup, create_pipelines.run_if(enabled))
            .add_systems(ExtractSchedule, extract_lights.run_if(enabled))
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
        // Bevy's Functionality priority already requests the available features
        // and limits. Requiring unsupported features at device creation would
        // prevent the original renderer from starting on non-RT hardware.
        let required =
            WgpuFeatures::EXPERIMENTAL_RAY_QUERY | WgpuFeatures::EXPERIMENTAL_RAY_HIT_VERTEX_RETURN;
        if adapter.backend != wgpu::Backend::Vulkan
            || !device.features().contains(required)
            || device.limits().max_acceleration_structures_per_shader_stage == 0
        {
            warn!(
                "Vulkan ray queries with vertex fetch unavailable on {}. Using original rendering.",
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

#[derive(Resource)]
struct RequestedMode(Mode);

#[derive(Clone, Copy, Default, ShaderType)]
struct Light {
    position_radius: Vec4,
    rgb: Vec4,
}

#[derive(Resource, Default)]
struct Lighting {
    lights: [Light; 32],
    count: usize,
    rain: f32,
}

// Keep lights behind the player for secondary rays. The native forward path
// separately frustum-culls and merges FX submissions down to four lights.
fn extract_lights(
    lights: Extract<Query<(&GlobalTransform, &FxOmniLight)>>,
    weather: Extract<Option<Res<Weather>>>,
    mut output: ResMut<Lighting>,
) {
    output.count = 0;
    for (transform, light) in &lights {
        if light.radius <= 0. || light.rgb.max_element() <= 0. {
            continue;
        }
        let index = output.count;
        if index == output.lights.len() {
            break;
        }
        output.lights[index] = Light {
            position_radius: transform
                .translation()
                .extend(light.radius * SOURCE_UNIT_METERS),
            rgb: light.rgb.extend(0.),
        };
        output.count += 1;
    }
    output.rain = if weather
        .as_ref()
        .is_some_and(|w| w.presented == WeatherKind::Rain)
    {
        1.
    } else {
        0.
    };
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
    lights: [Light; 32],
}

#[derive(Resource)]
pub(super) struct Pipelines {
    trace: ComputePipeline,
    trace_layout: BindGroupLayout,
    composite: RenderPipeline,
    composite_layout: BindGroupLayout,
}

fn create_pipelines(mut commands: Commands, device: Res<RenderDevice>) {
    // Use wgpu's validated WGSL path directly. Ray queries and vertex fetch
    // must reach Naga intact, without WESL's source-language transforms.
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some("Origins hybrid lighting"),
        source: ShaderSource::Wgsl(include_str!("hybrid/trace.wgsl").into()),
    });
    let trace = device.create_compute_pipeline(&RawComputePipelineDescriptor {
        label: Some("Origins hybrid lighting"),
        layout: None,
        module: &module,
        entry_point: Some("trace"),
        compilation_options: default(),
        cache: None,
    });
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
        trace_layout: trace.get_bind_group_layout(0).into(),
        composite_layout: composite.get_bind_group_layout(0).into(),
        trace,
        composite,
    });
}

#[derive(Component)]
pub(super) struct HybridOutput {
    pub hdr: CachedTexture,
    pub rendered: bool,
    size: UVec2,
    pub(super) history: [Buffer; 2],
    cache: Buffer,
    uniforms: UniformBuffer<TraceView>,
    composite: BindGroup,
    clip_from_world: Mat4,
    frame: Option<u32>,
    history_valid: bool,
    pub(super) index: usize,
}

fn allocate(
    size: UVec2,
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
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        },
    );
    let composite = device.create_bind_group(
        "Origins HDR to native",
        &pipelines.composite_layout,
        &BindGroupEntries::single(&hdr.default_view),
    );
    // Two packed 16-byte records per pixel (surface lighting and DI history).
    let history = std::array::from_fn(|_| {
        device.create_buffer(&BufferDescriptor {
            label: Some("Origins temporal radiance and reservoirs"),
            size: history_bytes(size),
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        })
    });
    let cache = device.create_buffer(&BufferDescriptor {
        label: Some("Origins world radiance cache"),
        size: 8 * 1024 * 1024,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    HybridOutput {
        hdr,
        rendered: false,
        size,
        history,
        cache,
        uniforms: default(),
        composite,
        clip_from_world: Mat4::IDENTITY,
        frame: None,
        history_valid: false,
        index: 0,
    }
}

fn history_bytes(size: UVec2) -> u64 {
    32 * u64::from(size.x) * u64::from(size.y)
}

fn prepare(
    mut commands: Commands,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipelines: Res<Pipelines>,
    lights: Res<Lighting>,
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
        if size.min_element() == 0
            || history_bytes(size) > u64::from(device.limits().max_storage_buffer_binding_size)
        {
            if previous.is_some() {
                commands.entity(entity).remove::<HybridOutput>();
            }
            warn_once!("Hybrid history exceeds this device's storage limit at {size:?}");
            continue;
        }
        let mut new = None;
        let out = match previous.filter(|out| out.size == size) {
            Some(out) => out.into_inner(),
            None => new.insert(allocate(size, &mut textures, &device, &pipelines)),
        };
        let mut projection = view.clip_from_view;
        if let Some(jitter) = jitter {
            jitter.jitter_projection(&mut projection, size.as_vec2());
        }
        let matrix = projection * view.world_from_view.to_matrix().inverse();
        let valid =
            out.rendered && out.frame == Some(frame.0.wrapping_sub(1)) && !history_reset((sr, rr));
        let sun = scene.sun_position;
        let fog_density =
            -scene.fog_consts.y * scene.fog_consts.x.min(0.).exp() * std::f32::consts::LN_2
                / SOURCE_UNIT_METERS;
        out.uniforms.set(TraceView {
            world_from_clip: matrix.inverse(),
            previous_clip_from_world: if valid { out.clip_from_world } else { matrix },
            eye_frame: view
                .world_from_view
                .translation()
                .extend((frame.0 & 0x00ff_ffff) as f32),
            sun_direction: Vec4::new(sun.x, sun.z, -sun.y, scene.hdr_control0.x),
            sun_rgb: scene.sun_diffuse.with_w(f32::from(valid)),
            fog_color: scene.fog_color.with_w(fog_density),
            options: Vec4::new(
                active_mode() as u8 as f32,
                lights.count as f32,
                lights.rain,
                f32::from(rr.is_some()),
            ),
            lights: lights.lights,
        });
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
                history_bytes(size) * 2 >> 20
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
    mut timing: Option<ResMut<timing::GpuTimings>>,
    mut ctx: RenderContext,
) {
    let (color, depth, Some(mut out)) = view.into_inner() else {
        return;
    };
    let encoder = ctx.command_encoder();
    let (Some(tlas), Some(materials), Some(gbuffer), Some(atlas), Some(triangles)) = (
        &scene.tlas,
        &materials.buffer,
        &color.gbuffer,
        &materials.atlas,
        &scene.triangles,
    ) else {
        // Signal missing geometry to DLSS even when the texture was reused.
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
    let group = device.create_bind_group(
        "Origins hybrid lighting",
        &pipelines.trace_layout,
        &BindGroupEntries::sequential((
            tlas.as_binding(),
            out.uniforms.binding().unwrap(),
            depth,
            &color.image.default_view,
            &gbuffer.normal.default_view,
            &gbuffer.albedo.default_view,
            &out.hdr.default_view,
            out.history[out.index ^ 1].as_entire_binding(),
            out.history[out.index].as_entire_binding(),
            out.cache.as_entire_binding(),
            materials.as_entire_binding(),
            atlas,
            triangles.as_entire_binding(),
        )),
    );
    if !out.history_valid {
        encoder.clear_buffer(&out.cache, 0, None);
    }
    if let Some(timer) = timing.as_deref_mut() {
        timer.begin_trace(encoder);
    }
    let size = out.size;
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("Origins hybrid path tracing"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.trace);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(size.x.div_ceil(8), size.y.div_ceil(8), 1);
    }
    if let Some(timer) = timing.as_deref_mut() {
        timer.end_trace(encoder);
    }
    // Only replace RGB, retaining native coverage for subsequent blend states.
    // DLSS still reads the unquantized HDR texture and reflection distance.
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("Origins hybrid to source transparency"),
        color_attachments: &[Some(color.attachment())],
        ..default()
    });
    pass.set_pipeline(&pipelines.composite);
    pass.set_bind_group(0, &out.composite, &[]);
    pass.set_viewport(0., 0., size.x as f32, size.y as f32, 0., 1.);
    pass.draw(0..3, 0..1);
    out.rendered = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_is_default_and_presets_match_shader() {
        assert_eq!(Mode::default(), Mode::Original);
        for (name, value) in [
            ("original", 0),
            ("balanced", 1),
            ("quality", 2),
            ("ultra", 3),
        ] {
            assert_eq!(Mode::parse(name).unwrap() as u8, value);
        }
        assert_eq!(Mode::parse("unknown"), None);
    }

    #[test]
    fn history_and_view_match_shader_layout() {
        assert_eq!(TraceView::min_size().get(), 2 * 64 + 5 * 16 + 32 * 32);
        assert_eq!(history_bytes(UVec2::new(1707, 960)), 52_439_040);
    }
}
