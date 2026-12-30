use crate::rendering::{model_lighting::ModelLightingSource, native_water::PrimaryLightDefinition};
use bevy::prelude::*;

#[derive(Resource)]
pub(crate) struct Source {
    pub primary: Vec<PrimaryLightDefinition>,
    pub sun: Vec3,
    pub sun_index: u32,
}

impl Source {
    pub(super) fn sample(
        &self,
        grid: &ModelLightingSource,
        weather: Option<&crate::environment::weather::Weather>,
        position: Vec3,
    ) -> Vec3 {
        let origin = Vec3::new(position.x, -position.z, position.y) / 0.0254 + Vec3::Z * 64.;
        let sample = grid.grid.sample_particle(origin);
        let ambient = grid
            .coefficients
            .particle_ambient(&sample.coefficients[..sample.count]);
        let sun = weather.map_or(self.sun, |weather| weather.sun_diffuse().truncate());
        let (_, direct) = self.direct(origin, sample.primary_light, Vec3::Z, sun);
        ambient + direct * sample.visibility
    }

    /// Return a native-space direction toward the light and the unshadowed
    /// irradiance at the sample point. Grid visibility is applied by the caller.
    pub(crate) fn direct(
        &self,
        origin: Vec3,
        primary: u8,
        sun_direction: Vec3,
        sun: Vec3,
    ) -> (Vec3, Vec3) {
        match primary {
            0 => (Vec3::Z, Vec3::ZERO),
            index if index == 255 || u32::from(index) == self.sun_index => (sun_direction, sun),
            index => {
                let light = &self.primary[usize::from(index)];
                let delta = light.origin - origin;
                let distance = delta.length();
                let mut attenuation = (1. - (distance / light.radius).min(1.)).powi(2);
                if light.kind == 2 {
                    let cosine = light
                        .dir
                        .dot(delta / if distance > 0. { distance } else { 1. })
                        .max(0.);
                    attenuation *= ((cosine - light.cos_half_fov_outer)
                        / (light.cos_half_fov_inner - light.cos_half_fov_outer))
                        .clamp(0., 1.);
                }
                (
                    delta.try_normalize().unwrap_or(Vec3::Z),
                    light.diffuse_color.truncate() * attenuation,
                )
            }
        }
    }
}

pub(super) fn pack(color: [f32; 4], fraction: u8, lighting: Vec3, exposure: f32) -> [u8; 4] {
    let bytes = color.map(|v| v.clamp(0., 255.) as u8);
    if fraction == 0 {
        return [bytes[0] >> 1, bytes[1] >> 1, bytes[2] >> 1, bytes[3]];
    }
    let fraction = f32::from(fraction) * 0.003921569;
    let rgb = lighting.to_array();
    let mut packed = bytes;
    for i in 0..3 {
        let original = f32::from(bytes[i]) * 0.003921569;
        let linear = original * original * rgb[i] * exposure;
        // The source NaN from 0 * rsqrt(0) packs to zero.
        let lit = linear * linear.sqrt().recip();
        let blended = original + fraction * (lit - original);
        packed[i] = ((blended * 0.5).clamp(0., 1.) * 255. + 0.5) as u8;
    }
    packed
}
