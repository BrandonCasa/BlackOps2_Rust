use crate::upscale::Dlss;
pub(super) mod animation;
pub(super) mod gbuffer;
pub(super) mod materials;
pub(crate) mod scene;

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
    completed_frames: u64,
    spatial_denoise: bool,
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
        && limits.max_bindings_per_bind_group >= 19
        && limits.max_uniform_buffers_per_shader_stage >= 2
        && limits.max_samplers_per_shader_stage >= 1
        && limits.max_storage_buffers_per_shader_stage >= 6
        && limits.max_sampled_textures_per_shader_stage >= 6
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

#[derive(Component)]
pub(crate) struct Fixture {
    offset: Vec3,
    source_lens: Vec3,
    source_axis: Vec3,
    radius: f32,
    emitter_radius: f32,
    spotlight: bool,
    portable_primary: Option<u8>,
}

impl Fixture {
    pub(super) fn for_model(name: &str, pose: Transform, primary_light_index: u8) -> Option<Self> {
        // Glass radii follow the model dimensions in inches. The authored light
        // range controls attenuation independently of its emitting area.
        let (offset, radius, glass) = match name {
            "p6_zm_tm_portable_lantern_on" => (Vec3::Z * 7.2, 2.6, 2.35),
            "p6_zm_tm_lantern_01_on" => (Vec3::NEG_Y * 7.2, 4.0, 4.3),
            "p6_zm_tm_gas_lamp_straight_on" => (Vec3::NEG_Z * 0.6, 3.0, 2.43),
            "p_rus_desklamp_wmd_on" => (Vec3::new(0.6, -10.6, 11.4), 1.6, 2.52),
            "p6_zm_tm_hanging_light_fixture_on" => (Vec3::NEG_Z * 10.8, 3.5, 1.5),
            _ => return None,
        };
        let offset = super::world::source_frame().transform_point3(offset);
        Some(Self {
            offset,
            source_lens: pose.transform_point(offset),
            source_axis: pose.rotation * Vec3::Z,
            radius,
            emitter_radius: glass * SOURCE_UNIT_METERS,
            spotlight: name == "p6_zm_tm_lantern_01_on",
            portable_primary: (name == "p6_zm_tm_portable_lantern_on")
                .then_some(primary_light_index),
        })
    }

    pub(crate) fn matches_beam(&self, pose: &GlobalTransform, origin: Vec3) -> bool {
        self.spotlight
            && (self.source_lens.distance_squared(origin) < 0.15 * 0.15
                || pose.transform_point(self.offset).distance_squared(origin) < 0.15 * 0.15)
    }
}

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

// Keep the bounds and row stride in sync with lamps_at in trace.wgsl.
const GRID_SIDE: usize = 64;
const GRID_COUNT: usize = GRID_SIDE * GRID_SIDE;

#[derive(ShaderType)]
struct LightGrid {
    cells: [UVec2; GRID_COUNT],
    #[shader(size(runtime))]
    lights: Vec<Light>,
}

impl Default for LightGrid {
    fn default() -> Self {
        Self {
            cells: [UVec2::ZERO; GRID_COUNT],
            lights: Vec::new(),
        }
    }
}

impl Light {
    fn grid_rows(&self) -> impl Iterator<Item = std::ops::Range<usize>> {
        let pos = self.position_radius.xz();
        let radius = self.position_radius.w;
        let cell = |p: Vec2| {
            (p / 8. + Vec2::splat(32.))
                .clamp(Vec2::ZERO, Vec2::splat((GRID_SIDE - 1) as f32))
                .as_uvec2()
        };
        let (lo, hi) = if self.projector.y > 0. {
            // The source far plane is axial. Bound the apex and projected
            // base, including corners outside a sphere of the same radius.
            let outer = self.direction_outer.w;
            let tangent = (1. - outer * outer).max(0.).sqrt() / outer.max(1e-6);
            let aperture = self.projector.yw();
            let extent = if self.rgb_inner.w.round() == 100. {
                aperture.max_element()
            } else {
                aperture.length()
            };
            let axis = self.direction_outer.xz();
            let base = pos + axis * radius;
            let width = (Vec2::ONE - axis * axis).max(Vec2::ZERO).map(f32::sqrt)
                * (radius * tangent * extent);
            (cell(pos.min(base - width)), cell(pos.max(base + width)))
        } else {
            (cell(pos - radius), cell(pos + radius))
        };
        (lo.y..=hi.y).map(move |y| {
            let base = y as usize * GRID_SIDE;
            base + lo.x as usize..base + hi.x as usize + 1
        })
    }
}

impl LightGrid {
    fn rebuild(&mut self, fixed: &[Light], fx: &[Light], limit: u64) -> bool {
        self.cells.fill(UVec2::ZERO);
        let lights = fixed.iter().chain(fx);
        // Count before allocating. A large projector can cover every cell,
        // and a device may support much less storage than the host.
        let capacity = (limit.saturating_sub(self.cells.size().get()) / Light::min_size().get())
            .min(u32::MAX as u64);
        let mut count = 0;
        for light in lights.clone() {
            for row in light.grid_rows() {
                count += row.len();
                if count as u64 > capacity {
                    self.cells.fill(UVec2::ZERO);
                    self.lights.clear();
                    self.lights.push(default());
                    return false;
                }
                for cell in &mut self.cells[row] {
                    cell.y += 1;
                }
            }
        }

        // Each cell gets a contiguous slice in the final GPU buffer. Its
        // end cursor advances in source order to preserve shadow selection.
        let mut offset = 0;
        for cell in &mut self.cells {
            let len = cell.y;
            *cell = UVec2::splat(offset);
            offset += len;
        }
        self.lights.resize(count, default());
        if self.lights.is_empty() {
            self.lights.push(default());
        }
        for light in lights {
            for row in light.grid_rows() {
                for cell in &mut self.cells[row] {
                    self.lights[cell.y as usize] = *light;
                    cell.y += 1;
                }
            }
        }
        true
    }
}

#[derive(Resource, Default)]
pub(super) struct Lighting {
    grid: StorageBuffer<LightGrid>,
    previous_fx: Vec<Light>,
    beams: Vec<Light>,
    rain: f32,
}

#[derive(Default)]
struct FixedLights {
    lights: Vec<Light>,
    fixture_count: usize,
    has_source: bool,
    source_projection: bool,
}

impl FixedLights {
    fn rebuild<'a>(
        &mut self,
        source: Option<&crate::native_fx::lighting::Source>,
        fixtures: impl ExactSizeIterator<
            Item = (&'a GlobalTransform, &'a Fixture, &'a InheritedVisibility),
        >,
    ) {
        self.lights.clear();
        self.fixture_count = fixtures.len();
        self.has_source = source.is_some();
        let axes = |v: Vec3| Vec3::new(v.x, v.z, -v.y);
        let mut spots = Vec::new();
        let mut cubes = Vec::new();
        if let Some(source) = source {
            for (index, l) in source.primary.iter().enumerate() {
                if !matches!(l.kind, 2 | 5) || l.radius <= 0. {
                    continue;
                }
                if l.kind == 2 && l.def_name.as_deref() == Some("white_light") {
                    spots.push(self.lights.len());
                } else if l.kind == 5 && l.def_name.as_deref() == Some("white_light_cube") {
                    cubes.push((index, self.lights.len()));
                }
                self.lights.push(Light {
                    position_radius: axes(l.origin).extend(l.radius) * SOURCE_UNIT_METERS,
                    // Primary lights without a matched fixture have no source dimensions.
                    emitter_radius: 0.04,
                    rgb_inner: l
                        .diffuse_color
                        .with_w(if self.source_projection && l.kind == 2 {
                            super::native_light::projector_slot(index, l)
                        } else {
                            l.cos_half_fov_inner
                        }),
                    projector: if self.source_projection && l.kind == 2 {
                        l.a_ab_b
                    } else {
                        Vec4::ZERO
                    },
                    direction_outer: if l.kind == 2 {
                        axes(-l.dir).extend(l.cos_half_fov_outer)
                    } else {
                        Vec4::ZERO
                    },
                    inv_falloff_sq: (l.d_attenuation * SOURCE_UNIT_METERS.powi(2))
                        .max(0.01)
                        .recip(),
                    ..default()
                });
            }
        }
        for (transform, fixture, visible) in fixtures {
            let active = visible.get() && transform.affine().matrix3.determinant() != 0.;
            let lens = transform.transform_point(fixture.offset);
            let mut light = Light {
                position_radius: lens.extend(fixture.radius),
                rgb_inner: Vec4::new(1.8, 1.05, 0.45, 0.),
                shell: 0.18,
                emitter_radius: fixture.emitter_radius * transform.affine().matrix3.x_axis.length(),
                ..default()
            };
            // Pair by the original placement so moving or hiding a lantern
            // still updates its own cube and leaves other area lights alone.
            if let Some(primary) = fixture.portable_primary
                && let Some(slot) = cubes.iter().position(|&(index, i)| {
                    index == usize::from(primary)
                        && self.lights[i]
                            .position_radius
                            .truncate()
                            .distance_squared(fixture.source_lens)
                            < 1.5 * 1.5
                })
            {
                let cube = &mut self.lights[cubes.swap_remove(slot).1];
                if !active {
                    cube.position_radius.w = 0.;
                    continue;
                }
                cube.position_radius = lens.extend(cube.position_radius.w);
                cube.shell = light.shell;
                cube.emitter_radius = light.emitter_radius;
                continue;
            }
            if fixture.spotlight {
                // Pair using the exported position, even after the editor moves
                // or hides a lantern. A moved light must not leave a second
                // light behind or take a neighbouring lantern's spot.
                let axis = (transform.affine().matrix3 * Vec3::Z).normalize_or_zero();
                let nearest = spots
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, &i)| {
                        let candidate = self.lights[i];
                        let d2 = candidate
                            .position_radius
                            .truncate()
                            .distance_squared(fixture.source_lens);
                        // Some lanterns put the baked light ahead of the lens (up to
                        // 1.32 m). Only pair a farther light if its cone faces the fixture's way.
                        let alignment = candidate
                            .direction_outer
                            .truncate()
                            .dot(fixture.source_axis);
                        let close = d2 < 1.0 && alignment > 0.7;
                        let aligned =
                            d2 < 1.5 * 1.5 && alignment > candidate.direction_outer.w.max(0.9);
                        (close || aligned).then_some((slot, d2))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((slot, _)) = nearest {
                    let spot = &mut self.lights[spots.swap_remove(slot)];
                    if !active {
                        // Spot indices stay valid until every fixture has matched.
                        spot.position_radius.w = 0.;
                        continue;
                    }
                    spot.position_radius = lens.extend(spot.position_radius.w);
                    spot.direction_outer = axis.extend(spot.direction_outer.w);
                    spot.shell = 0.01;
                    spot.emitter_radius = light.emitter_radius;
                    spot.beam_length = fixture.radius.min(spot.position_radius.w);
                    continue;
                }
                light.direction_outer = axis.extend(0.866);
                light.rgb_inner.w = 0.95;
                light.shell = 0.01;
                light.inv_falloff_sq = 1.;
                light.beam_length = fixture.radius;
            }
            if active {
                self.lights.push(light);
            }
        }
        self.lights.retain(|light| light.position_radius.w > 0.);
    }
}

fn extract_lights(
    map: Extract<Option<Res<crate::maps::MapId>>>,
    source: Extract<Option<Res<crate::native_fx::lighting::Source>>>,
    fixtures: Extract<Query<(&GlobalTransform, &Fixture, &InheritedVisibility)>>,
    changed: Extract<
        Query<
            (),
            (
                With<Fixture>,
                Or<(
                    Changed<GlobalTransform>,
                    Changed<InheritedVisibility>,
                    Changed<Fixture>,
                )>,
            ),
        >,
    >,
    lights: Extract<Query<(&GlobalTransform, &FxOmniLight)>>,
    weather: Extract<Option<Res<Weather>>>,
    mut output: ResMut<Lighting>,
    mut fixed: Local<FixedLights>,
    mut current: Local<Vec<Light>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    output.rain = f32::from(
        weather
            .as_ref()
            .is_some_and(|w| w.presented == WeatherKind::Rain),
    );
    let projected = map
        .as_deref()
        .is_some_and(|m| *m != crate::maps::MapId::Origins);
    let rebuild = fixed.source_projection != projected
        || fixed.fixture_count != fixtures.iter().len()
        || fixed.has_source != source.is_some()
        || source.as_ref().is_some_and(|s| s.is_changed())
        || !changed.is_empty();
    if rebuild {
        fixed.source_projection = projected;
        fixed.rebuild(source.as_deref(), fixtures.iter());
        // Preserve the authored Origins fixture pass. The Victis primary
        // lights use the source attenuation distance, including cubemap lamps.
        if !projected {
            for light in &mut fixed.lights {
                if light.beam_length == 0. {
                    light.inv_falloff_sq = 0.;
                }
            }
        }
        output.beams.clear();
        output
            .beams
            .extend(fixed.lights.iter().copied().filter(|l| l.beam_length > 0.));
    }
    current.clear();
    for (transform, light) in &lights {
        if light.radius > 0. && light.rgb.max_element() > 0. {
            current.push(Light {
                position_radius: transform
                    .translation()
                    .extend(light.radius * SOURCE_UNIT_METERS),
                rgb_inner: light.rgb.extend(0.),
                emitter_radius: (light.radius * SOURCE_UNIT_METERS * 0.5).min(0.02),
                ..default()
            });
        }
    }
    if !rebuild && *current == output.previous_fx && output.grid.buffer().is_some() {
        return;
    }
    if !output
        .grid
        .get_mut()
        .rebuild(&fixed.lights, &current, storage_limit(&device.limits()))
    {
        warn_once!("Local light grid exceeds the GPU storage binding limit");
    }
    output.grid.write_buffer(&device, &queue);
    std::mem::swap(&mut *current, &mut output.previous_fx);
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
}

fn create_pipelines(mut commands: Commands, device: Res<RenderDevice>) {
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some("Origins hybrid lighting"),
        source: ShaderSource::Wgsl(
            concat!(
                include_str!("hybrid/trace.wgsl"),
                "\n",
                include_str!("native_brdf.wesl"),
                "\n",
                include_str!("native_projector.wesl")
            )
            .into(),
        ),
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
    clip_from_world: Mat4,
    frame: Option<u32>,
    history_valid: bool,
    pub(super) index: usize,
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
        clip_from_world: Mat4::IDENTITY,
        frame: None,
        history_valid: false,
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
        // RR reads just one packed material per pixel. Keep a full record for
        // the previous-history binding even at tiny render sizes.
        let history_bytes = if rr.is_some() {
            (4 * u64::from(size.x) * u64::from(size.y)).max(24)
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
        let matrix = projection * view.world_from_view.to_matrix().inverse();
        let valid =
            out.rendered && out.frame == Some(frame.0.wrapping_sub(1)) && !history_reset((sr, rr));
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
                history_bytes * 2 >> 20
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
    masks: Res<super::projectors::Prepared>,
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
        )),
    );
    if !out.history_valid {
        encoder.clear_buffer(&out.cache, 0, None);
    }
    let mut dispatch =
        |label, pipeline: &ComputePipeline, inputs: &BindGroup, size: UVec2, tile| {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some(label),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, inputs, &[]);
            pass.dispatch_workgroups(size.x.div_ceil(tile), size.y.div_ceil(tile), 1);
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
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("Origins hybrid to source transparency"),
        color_attachments: &[Some(color.attachment())],
        ..default()
    });
    pass.set_pipeline(&pipelines.composite);
    pass.set_bind_group(0, &out.composite, &[]);
    pass.set_viewport(0., 0., size.x as f32, size.y as f32, 0., 1.);
    pass.draw(0..3, 0..1);
    #[cfg(feature = "dev-tools")]
    {
        let stats = scene.stats;
        pass.on_submitted_work_done(move || {
            let mut state = TRACES.lock().unwrap();
            state.completed_frames += 1;
            state.spatial_denoise = spatial_denoise;
            state.size = size.to_array();
            state.scene = stats;
        });
    }
    out.rendered = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_fx::lighting::Source;
    use crate::rendering::native_water::PrimaryLightDefinition;

    #[test]
    fn grid_keeps_source_then_fx_order_and_recovers_after_overflow() {
        let lamp = |id: f32, x: f32| Light {
            position_radius: Vec4::new(x, 0., 4., 1.),
            rgb_inner: Vec4::splat(id),
            ..default()
        };
        let fixed = [lamp(1., 8.), lamp(2., 4.)];
        let fx = [lamp(3., 7.5)];
        let mut grid = LightGrid::default();
        let limit = 4096 * 8 + 5 * 80;
        let i = 32 * GRID_SIDE + 32;
        for _ in 0..2 {
            assert!(grid.rebuild(&fixed, &fx, limit));
            assert_eq!(grid.size().get(), limit);
            assert_eq!(grid.cells[i], UVec2::new(0, 3));
            assert_eq!(grid.cells[i + 1], UVec2::new(3, 5));
            assert!(grid.lights == [fixed[0], fixed[1], fx[0], fixed[0], fx[0]]);
            assert!(!grid.rebuild(&fixed, &fx, limit - 1));
            assert!(grid.cells.iter().all(|v| *v == UVec2::ZERO));
            assert_eq!(grid.lights.len(), 1);
        }
        assert!(grid.rebuild(&[], &[], limit));
        assert_eq!(grid.size(), LightGrid::min_size());
    }

    #[test]
    fn grid_covers_wide_projector_corners_and_clamps_far_lamps() {
        let spot = Light {
            position_radius: Vec4::new(0., 0., 0., 8.),
            projector: Vec4::ONE,
            direction_outer: Vec3::Z.extend(0.5),
            ..default()
        };
        let far = Light {
            position_radius: Vec4::new(500., 0., 500., 1.),
            ..default()
        };
        let mut grid = LightGrid::default();
        assert!(grid.rebuild(&[spot, far], &[], 128 << 10));
        let corner = grid.cells[33 * GRID_SIDE + 34];
        assert_eq!(corner.y - corner.x, 1);
        assert!(grid.lights[corner.x as usize] == spot);
        let edge = grid.cells[GRID_COUNT - 1];
        assert_eq!(edge.y - edge.x, 1);
        assert!(grid.lights[edge.x as usize] == far);
    }

    #[test]
    fn offset_spot_is_used_once_and_tracks_the_lantern_glass() {
        let original = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))
            .with_scale(Vec3::splat(0.75));
        let fixture = Fixture::for_model("p6_zm_tm_lantern_01_on", original, 0).unwrap();
        let pose = GlobalTransform::from(original);
        let lens = pose.transform_point(fixture.offset);
        assert!(fixture.matches_beam(&pose, lens));
        let spot = PrimaryLightDefinition {
            kind: 2,
            def_name: Some("white_light".into()),
            // Source units, looking along +X at 21 degrees to the fixture.
            origin: Vec3::X * (1.32 / SOURCE_UNIT_METERS + 7.2 * 0.75),
            dir: Vec3::new(-0.934, -0.358, 0.),
            radius: 400.,
            diffuse_color: Vec4::new(8., 5., 2., 0.),
            cos_half_fov_outer: 0.64,
            cos_half_fov_inner: 0.78,
            d_attenuation: 640000.,
            use_cookie: 0,
            roundness: 1.,
            falloff: Vec4::ZERO,
            angle: Vec4::ZERO,
            a_ab_b: Vec4::ZERO,
            cookie_control0: Vec4::ZERO,
            cookie_control1: Vec4::ZERO,
            cookie_control2: Vec4::ZERO,
        };
        let mut fixed = FixedLights::default();
        let visible = InheritedVisibility::VISIBLE;
        let source = Source {
            sun: Vec3::ZERO,
            sun_index: 255,
            primary: vec![
                PrimaryLightDefinition {
                    dir: Vec3::X,
                    origin: Vec3::ZERO,
                    ..spot.clone()
                },
                PrimaryLightDefinition {
                    origin: Vec3::X * 80.,
                    ..spot.clone()
                },
                PrimaryLightDefinition {
                    cos_half_fov_outer: 0.97,
                    ..spot.clone()
                },
                spot,
            ],
        };
        fixed.rebuild(Some(&source), std::iter::once((&pose, &fixture, &visible)));
        assert_eq!(fixed.lights.len(), 4);
        assert!(fixed.lights[..3].iter().all(|v| v.beam_length == 0.));
        let beam = fixed.lights[3];
        assert_eq!(beam.position_radius, lens.extend(400. * SOURCE_UNIT_METERS));
        assert!(
            beam.direction_outer
                .abs_diff_eq(Vec3::X.extend(0.64), 0.00001)
        );
        assert_eq!(beam.rgb_inner, Vec4::new(8., 5., 2., 0.78));
        assert_eq!(beam.beam_length, fixture.radius);
        assert!((beam.emitter_radius - 4.3 * SOURCE_UNIT_METERS * 0.75).abs() < 1e-6);

        let moved = GlobalTransform::from_translation(Vec3::Z * 10.);
        assert!(fixture.matches_beam(&moved, lens));
        fixed.rebuild(Some(&source), std::iter::once((&moved, &fixture, &visible)));
        assert_eq!(fixed.lights.len(), 4);
        assert_eq!(
            fixed.lights[3].position_radius.truncate(),
            moved.transform_point(fixture.offset)
        );
        assert_eq!(fixed.lights[3].direction_outer.truncate(), Vec3::Z);
        fixed.rebuild(
            Some(&source),
            std::iter::once((&moved, &fixture, &InheritedVisibility::HIDDEN)),
        );
        assert_eq!(fixed.lights.len(), 3);
        assert!(fixed.lights.iter().all(|v| v.beam_length == 0.));
    }

    fn portable_cube(origin: Vec3) -> PrimaryLightDefinition {
        PrimaryLightDefinition {
            kind: 5,
            def_name: Some("white_light_cube".into()),
            origin,
            dir: Vec3::Z,
            radius: 145.,
            diffuse_color: Vec4::new(14., 9.8, 3.7, 0.),
            cos_half_fov_outer: 0.577,
            cos_half_fov_inner: 0.7,
            d_attenuation: 21025.,
            use_cookie: 0,
            roundness: 1.,
            falloff: Vec4::ZERO,
            angle: Vec4::ZERO,
            a_ab_b: Vec4::ZERO,
            cookie_control0: Vec4::ZERO,
            cookie_control1: Vec4::ZERO,
            cookie_control2: Vec4::ZERO,
        }
    }

    #[test]
    fn portable_lantern_lights_the_glass_once_using_its_own_cube() {
        let placement = Transform::from_scale(Vec3::splat(1.5));
        let fixture = Fixture::for_model("p6_zm_tm_portable_lantern_on", placement, 2).unwrap();
        let pose = GlobalTransform::from(placement);
        let visible = InheritedVisibility::VISIBLE;
        let lens = Vec3::Y * (7.2 * 1.5 * SOURCE_UNIT_METERS);
        let source = Source {
            sun: Vec3::ZERO,
            sun_index: 255,
            primary: vec![
                PrimaryLightDefinition {
                    kind: 1,
                    ..portable_cube(Vec3::ZERO)
                },
                // A closer, unrelated point light must stay in place.
                portable_cube(Vec3::ZERO),
                portable_cube(Vec3::new(54.8, 0., 10.8)),
            ],
        };
        let mut fixed = FixedLights::default();
        fixed.rebuild(Some(&source), std::iter::empty());
        let unrelated = fixed.lights[0];
        let original = fixed.lights[1];
        fixed.rebuild(Some(&source), std::iter::once((&pose, &fixture, &visible)));
        assert_eq!(fixed.lights.len(), 2);
        assert!(fixed.lights[0] == unrelated);
        let lamp = fixed.lights[1];
        assert!(
            lamp.position_radius
                .abs_diff_eq(lens.extend(original.position_radius.w), 0.00001)
        );
        assert_eq!(lamp.rgb_inner, original.rgb_inner);
        assert_eq!(lamp.inv_falloff_sq, original.inv_falloff_sq);
        assert_eq!(lamp.shell, 0.18);
        assert!((lamp.emitter_radius - 2.35 * SOURCE_UNIT_METERS * 1.5).abs() < 1e-6);
        assert_eq!(lamp.direction_outer, Vec4::ZERO);
        assert_eq!(lamp.beam_length, 0.);

        let moved = GlobalTransform::from(Transform::from_xyz(12., 3., -4.));
        fixed.rebuild(Some(&source), std::iter::once((&moved, &fixture, &visible)));
        assert_eq!(fixed.lights.len(), 2);
        assert!(fixed.lights[0] == unrelated);
        assert_eq!(
            fixed.lights[1].position_radius,
            moved
                .transform_point(fixture.offset)
                .extend(original.position_radius.w)
        );
        fixed.rebuild(
            Some(&source),
            std::iter::once((&moved, &fixture, &InheritedVisibility::HIDDEN)),
        );
        assert_eq!(fixed.lights.len(), 1);
        assert!(fixed.lights[0] == unrelated);
    }

    #[test]
    fn portable_lantern_keeps_fallback_for_distant_or_unrelated_lighting() {
        let pose = GlobalTransform::IDENTITY;
        let visible = InheritedVisibility::VISIBLE;
        for (binding, light) in [
            (0, portable_cube(Vec3::X * 64.)),
            (1, portable_cube(Vec3::ZERO)),
            (
                0,
                PrimaryLightDefinition {
                    kind: 2,
                    ..portable_cube(Vec3::ZERO)
                },
            ),
            (
                0,
                PrimaryLightDefinition {
                    def_name: None,
                    ..portable_cube(Vec3::ZERO)
                },
            ),
        ] {
            let fixture =
                Fixture::for_model("p6_zm_tm_portable_lantern_on", Transform::IDENTITY, binding)
                    .unwrap();
            let source = Source {
                sun: Vec3::ZERO,
                sun_index: 255,
                primary: vec![light],
            };
            let mut fixed = FixedLights::default();
            fixed.rebuild(Some(&source), std::iter::empty());
            let original = fixed.lights[0];
            fixed.rebuild(Some(&source), std::iter::once((&pose, &fixture, &visible)));
            assert_eq!(fixed.lights.len(), 2);
            assert!(fixed.lights[0] == original);
            assert_eq!(
                fixed.lights[1].position_radius,
                fixture.offset.extend(fixture.radius)
            );
        }
    }
}
