use super::native::NativeOmniLights;
use bevy::{prelude::*, render::Extract};

/// Animated model draws select their primary through the live lighting grid,
/// after extraction. Cache just the packed rows needed by that draw pass.
#[derive(Resource, Default)]
pub(super) struct FrameLights(pub Vec<[Vec4; 4]>);

pub(super) fn extract_frame_lights(
    map: Extract<Option<Res<crate::maps::MapId>>>,
    source: Extract<Option<Res<crate::native_fx::lighting::Source>>>,
    cameras: Extract<Query<&GlobalTransform, With<super::GameCamera>>>,
    mut table: ResMut<FrameLights>,
) {
    table.0.clear();
    if map
        .as_deref()
        .is_none_or(|id| *id == crate::maps::MapId::Origins)
    {
        return;
    }
    let (Some(source), Ok(camera)) = (source.as_deref(), cameras.single()) else {
        return;
    };
    let eye = super::world::source_frame()
        .inverse()
        .transform_point3(camera.translation());
    table.0.extend(
        source
            .primary
            .iter()
            .enumerate()
            .map(|(i, light)| primary_rows(i, light, eye)),
    );
}

/// The Victis maps use integral degrees of signed roll (-120 through 520)
/// and integer percentages of roundness. Both retain exact authored precision
/// in one float, leaving four full floats for the asymmetric aperture axes.
pub(super) fn projector_control(light: &super::native_water::PrimaryLightDefinition) -> f32 {
    (100.0 * light.roundness).round() + light.angle.z.to_degrees() / 2048.0
}

pub(super) fn projector_slot(
    index: usize,
    light: &super::native_water::PrimaryLightDefinition,
) -> f32 {
    if light.use_cookie != 0 {
        -1.0 - index as f32
    } else {
        projector_control(light)
    }
}

/// Per-draw cb0[77..89] data for the Victis omnidirectional and spot
/// techniques. The shader takes camera-relative coordinates in source inches.
pub(super) fn primary_rows(
    index: usize,
    light: &super::native_water::PrimaryLightDefinition,
    eye: Vec3,
) -> [Vec4; 4] {
    if !matches!(light.kind, 2 | 5) || light.radius <= 0. {
        return [Vec4::ZERO; 4];
    }
    // Omnidirectional emitters also carry the editor's default spot FOV.
    // Zero both cone rows so the raster shader only projects true spots.
    let (cone, axes) = if light.kind == 2 {
        let cos = light.cos_half_fov_outer;
        let scale = cos / (1. - cos * cos).max(1e-12).sqrt();
        (
            (-light.dir * scale).extend(projector_slot(index, light)),
            light.a_ab_b,
        )
    } else {
        (Vec4::ZERO, Vec4::ZERO)
    };
    [
        (light.origin - eye).extend(light.radius),
        light.diffuse_color.with_w(light.d_attenuation),
        cone,
        axes,
    ]
}

#[derive(Component, Clone, Copy, Default)]
pub(crate) struct FxOmniLight {
    pub radius: f32,
    pub rgb: Vec3,
    pub ignore_far_plane: bool,
}

impl FxOmniLight {
    pub fn evaluate(radius: f32, rgba: [f32; 4], ignore_far_plane: bool) -> Self {
        let rgba = rgba.map(|v| v.clamp(0., 255.) as u8 as f32 / 255.);
        let linear = |c: f32| {
            if c <= 0.04045 {
                c * 0.07739938
            } else {
                ((c + 0.055) * 0.94786733).powf(2.4)
            }
        };
        Self {
            radius,
            rgb: Vec3::new(linear(rgba[0]), linear(rgba[1]), linear(rgba[2])) * (rgba[3] * 32.),
            ignore_far_plane,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Submitted {
    origin: Vec3,
    radius: f32,
    rgb: Vec3,
}

/// The native submission cap applies before merging nearby lights.
#[derive(Default)]
pub(crate) struct OmniSubmissions {
    lights: [Submitted; 32],
    count: usize,
}

impl OmniSubmissions {
    pub fn submit(&mut self, origin: Vec3, light: &FxOmniLight) {
        if light.radius > 0. && self.count < self.lights.len() {
            self.lights[self.count] = Submitted {
                origin,
                radius: light.radius.min(10000.),
                rgb: light.rgb,
            };
            self.count += 1;
        }
    }

    pub fn view(mut self, eye: Vec3) -> NativeOmniLights {
        let mut merged = 0;
        for i in 0..self.count {
            let next = self.lights[i];
            if let Some(prior) = self.lights[..merged].iter_mut().find(|prior| {
                (prior.radius - next.radius).abs() < 10.
                    && prior.origin.distance_squared(next.origin) < 100.
            }) {
                prior.origin = (prior.origin + next.origin) * 0.5;
                prior.radius = prior.radius.max(next.radius);
                prior.rgb += next.rgb;
            } else {
                self.lights[merged] = next;
                merged += 1;
            }
        }
        if merged > 4 {
            select(&mut self.lights[..merged], 4, eye);
        }
        let mut out = NativeOmniLights::default();
        for (i, light) in self.lights[..merged.min(4)].iter().enumerate() {
            let position = light.origin - eye;
            out.position_x[i] = position.x;
            out.position_y[i] = position.y;
            out.position_z[i] = position.z;
            out.falloffs[i] = -1. / light.radius;
            out.reds[i] = light.rgb.x;
            out.greens[i] = light.rgb.y;
            out.blues[i] = light.rgb.z;
        }
        out.enabled.x = if merged == 0 { 0. } else { 1. };
        out
    }
}

fn select(mut lights: &mut [Submitted], mut limit: usize, eye: Vec3) {
    let closer = |a: Submitted, b: Submitted| {
        a.origin.distance_squared(eye) * b.radius * b.radius
            <= b.origin.distance_squared(eye) * a.radius * a.radius
    };
    loop {
        let pivot = lights[0];
        let mut left = 0;
        let mut right = lights.len();
        loop {
            left += 1;
            while left < right && closer(lights[left], pivot) {
                left += 1;
            }
            if left <= right {
                loop {
                    right -= 1;
                    if right < left || !closer(pivot, lights[right]) {
                        break;
                    }
                }
            }
            if right < left {
                break;
            }
            lights.swap(left, right);
        }
        if left == lights.len() {
            lights.swap(0, right);
            left -= 1;
        }
        if left == limit {
            return;
        }
        if left < limit {
            limit -= left;
            lights = &mut lights[left..];
        } else {
            lights = &mut lights[..left];
        }
    }
}
