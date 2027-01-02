//! Match placed lanterns to primary lights, then bin them with transient FX.
use super::{Light, enabled, storage_limit};
use crate::{
    assets::SOURCE_UNIT_METERS,
    environment::weather::{Weather, WeatherKind},
    rendering::native_light::{self, FxOmniLight},
};
use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule,
        render_resource::{ShaderType, StorageBuffer},
        renderer::{RenderDevice, RenderQueue},
    },
};

pub(super) fn install(render: &mut SubApp) {
    render.init_resource::<Lighting>().add_systems(
        ExtractSchedule,
        extract_lights
            .after(super::emission::ExtractEmission)
            .run_if(enabled),
    );
}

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
    pub(in crate::rendering) fn for_model(
        name: &str,
        pose: Transform,
        primary_light_index: u8,
    ) -> Option<Self> {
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
        let offset = crate::rendering::world::source_frame().transform_point3(offset);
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

// Keep the bounds and row stride in sync with lamps_at in trace.wgsl.
const GRID_SIDE: usize = 64;
const GRID_COUNT: usize = GRID_SIDE * GRID_SIDE;

#[derive(ShaderType)]
pub(super) struct LightGrid {
    offsets: [u32; GRID_COUNT + 1],
    #[shader(size(runtime))]
    data: Vec<UVec4>,
}

impl Default for LightGrid {
    fn default() -> Self {
        Self {
            offsets: [0; GRID_COUNT + 1],
            data: Vec::new(),
        }
    }
}

impl Light {
    // Keep the grid in one storage binding. Its prefix contains four light
    // indices per vector, followed by one lossless five-vector record per light.
    fn grid_record(&self) -> [UVec4; 5] {
        [
            self.position_radius,
            self.rgb_inner,
            self.direction_outer,
            self.projector,
            Vec4::new(
                self.shell,
                self.inv_falloff_sq,
                self.beam_length,
                self.emitter_radius,
            ),
        ]
        .map(|v| UVec4::from_array(v.to_array().map(f32::to_bits)))
    }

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
        self.offsets.fill(0);
        self.data.clear();
        let lights = fixed.iter().chain(fx);
        // The runtime array starts at a 16-byte boundary. Reject oversized
        // grids before allocating, including a projector covering every cell.
        let header = Self::min_size().get() - UVec4::min_size().get();
        let records = (fixed.len() + fx.len()) as u64 * Light::min_size().get();
        let capacity = limit.saturating_sub(header + records) / 16 * 4;
        let mut count = 0usize;
        for light in lights.clone() {
            for row in light.grid_rows() {
                count += row.len();
                if count as u64 > capacity.min(u32::MAX as u64) {
                    self.offsets.fill(0);
                    self.data.push(UVec4::ZERO);
                    return false;
                }
                for cell in &mut self.offsets[1..][row] {
                    *cell += 1;
                }
            }
        }

        // Advance each start cursor to its end, leaving the preceding word
        // as the start. Maintain source order for equal-power shadow ties.
        let mut offset = 0;
        for cell in &mut self.offsets[1..] {
            offset += std::mem::replace(cell, offset);
        }
        self.data.resize(count.div_ceil(4).max(1), UVec4::ZERO);
        for (id, light) in lights.enumerate() {
            for row in light.grid_rows() {
                for cursor in &mut self.offsets[1..][row] {
                    let i = *cursor as usize;
                    self.data[i / 4][i % 4] = id as u32;
                    *cursor += 1;
                }
            }
            self.data.extend(light.grid_record());
        }
        true
    }
}

#[derive(Resource, Default)]
pub(in crate::rendering) struct Lighting {
    pub(super) grid: StorageBuffer<LightGrid>,
    previous_fx: Vec<Light>,
    pub(super) beams: Vec<Light>,
    pub(super) rain: f32,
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
                            native_light::projector_slot(index, l)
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
    emission: Res<super::emission::Sources>,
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
    current.extend_from_slice(&emission.lights);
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
        let limit = 4100 * 4 + 2 * 16 + 3 * 80;
        let i = 32 * GRID_SIDE + 32;
        for _ in 0..2 {
            assert!(grid.rebuild(&fixed, &fx, limit));
            assert_eq!(grid.size().get(), limit);
            assert_eq!(grid.offsets[i..=i + 2], [0, 3, 5]);
            assert_eq!(grid.offsets[GRID_COUNT], 5);
            assert_eq!(grid.data[0], UVec4::new(0, 1, 2, 0));
            assert_eq!(grid.data[1].x, 2);
            for (id, light) in fixed.iter().chain(&fx).enumerate() {
                let start = 2 + id * 5;
                assert_eq!(grid.data[start..start + 5], light.grid_record());
            }
            assert!(!grid.rebuild(&fixed, &fx, limit - 1));
            assert!(grid.offsets.iter().all(|&v| v == 0));
            assert_eq!(grid.data, [UVec4::ZERO]);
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
        for (cell, id) in [(33 * GRID_SIDE + 34, 0), (GRID_COUNT - 1, 1)] {
            let start = grid.offsets[cell] as usize;
            assert_eq!(grid.offsets[cell + 1] as usize, start + 1);
            assert_eq!(grid.data[start / 4][start % 4], id);
        }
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
