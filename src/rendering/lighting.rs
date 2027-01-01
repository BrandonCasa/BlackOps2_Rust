use bevy::prelude::{Vec3, Vec4};
use std::sync::LazyLock;

static LIGHTING_DIRECTIONS: LazyLock<[(usize, Vec3); 56]> = LazyLock::new(|| {
    let mut directions = [(0, Vec3::ZERO); 56];
    let mut at = 0;
    for z in 0..4 {
        for y in 0..4 {
            for x in 0..4 {
                if (1..3).contains(&x) && (1..3).contains(&y) && (1..3).contains(&z) {
                    continue;
                }
                let direction = Vec3::new(x as f32, y as f32, z as f32) * 0.6666667 - Vec3::ONE;
                directions[at] = (z * 16 + y * 4 + x, direction.normalize());
                at += 1;
            }
        }
    }
    directions
});

pub(crate) struct LightingCoefficients {
    coefficients: Vec<[u16; 27]>,
}

pub(crate) struct StaticLighting {
    /// RGBA8 blocks are 4x4x4 with X varying fastest.
    pub texels: [u8; 256],
    pub sh: [Vec4; 3],
}

impl LightingCoefficients {
    pub(super) fn sky(terms: &[Vec3; 9]) -> Self {
        Self {
            coefficients: vec![std::array::from_fn(|i| encode_sh(terms[i / 3][i % 3]))],
        }
    }

    fn weighted(&self, index: u16, weight: f32) -> [Vec3; 9] {
        let packed = &self.coefficients[usize::from(index)];
        std::array::from_fn(|i| {
            Vec3::new(
                decode(packed[i * 3]),
                decode(packed[i * 3 + 1]),
                decode(packed[i * 3 + 2]),
            ) * weight
        })
    }

    // Forward-rendered equipment has no atlas slot. Keep the three channels
    // of each spherical harmonic so normal maps can pick up colored bounce.
    pub(crate) fn harmonics(&self, samples: &[(u16, f32)]) -> [Vec3; 9] {
        let mut rgb = [Vec3::ZERO; 9];
        for &(index, weight) in samples {
            for (sum, value) in rgb.iter_mut().zip(self.weighted(index, weight)) {
                *sum += value;
            }
        }
        rgb
    }

    pub(crate) fn particle_ambient(&self, samples: &[(u16, f32)]) -> Vec3 {
        let mut directions = [Vec3::ZERO; 56];
        for &(index, weight) in samples {
            let coefficients = self.weighted(index, weight);
            for (rgb, &(_, direction)) in directions.iter_mut().zip(LIGHTING_DIRECTIONS.iter()) {
                *rgb += evaluate(&coefficients, direction);
            }
        }
        directions
            .into_iter()
            .fold(Vec3::ZERO, |sum, rgb| sum + rgb)
            * 0.017857144
    }

    pub(super) fn from_bytes(bytes: &[[u8; 54]]) -> Self {
        let coefficients = bytes
            .iter()
            .map(|record| {
                std::array::from_fn(|i| u16::from_le_bytes([record[i * 2], record[i * 2 + 1]]))
            })
            .collect();
        Self { coefficients }
    }

    pub(crate) fn static_lighting(&self, colors_index: usize) -> StaticLighting {
        let mut lighting =
            self.grid_lighting(&[(u16::try_from(colors_index).expect("source colorsIndex"), 1.)]);
        // Static placements quantize SH to u16. Dynamic placements keep floats.
        lighting.sh = lighting
            .sh
            .map(|row| Vec4::from_array(row.to_array().map(quantize_sh)));
        lighting
    }

    pub(crate) fn grid_lighting(&self, samples: &[(u16, f32)]) -> StaticLighting {
        assert!(!samples.is_empty() && samples.len() <= 8);
        let mut decoded = [[Vec3::ZERO; 9]; 8];
        for (output, &(index, weight)) in decoded.iter_mut().zip(samples) {
            assert!(weight.is_finite() && weight >= 0.);
            *output = self.weighted(index, weight);
        }
        let mut coefficients = decoded[0];
        for record in &decoded[1..samples.len()] {
            for (sum, value) in coefficients.iter_mut().zip(record) {
                *sum += *value;
            }
        }

        let mut texels = [0; 256];
        for &(index, direction) in LIGHTING_DIRECTIONS.iter() {
            let mut rgb = evaluate(&decoded[0], direction);
            for record in &decoded[1..samples.len()] {
                rgb += evaluate(record, direction);
            }
            let offset = index * 4;
            texels[offset] = encode_texel(rgb.x);
            texels[offset + 1] = encode_texel(rgb.y);
            texels[offset + 2] = encode_texel(rgb.z);
            texels[offset + 3] = 255;
        }

        StaticLighting {
            texels,
            sh: pack_irradiance(&coefficients),
        }
    }
}

/// Native model shaders compare local illumination and probe irradiance in
/// the same compressed spherical-harmonic basis.
pub(crate) fn pack_irradiance(coefficients: &[Vec3; 9]) -> [Vec4; 3] {
    let ambient = luminance(coefficients[0]) + 0.0001;
    let chromaticity = coefficients[0] * ambient.recip();
    let quadratic_z = luminance(coefficients[7]);
    [
        Vec4::new(
            chromaticity.x,
            chromaticity.y,
            chromaticity.z,
            quadratic_z * 3.0,
        ),
        Vec4::new(
            luminance(coefficients[1]),
            luminance(coefficients[2]),
            luminance(coefficients[3]),
            ambient - quadratic_z,
        ),
        Vec4::new(
            luminance(coefficients[4]),
            luminance(coefficients[5]),
            luminance(coefficients[6]),
            luminance(coefficients[8]),
        ),
    ]
}

fn decode(value: u16) -> f32 {
    // The original SSE conversion depends on f32 operation order.
    value as f32 * 1.5259022e-5 * 32.0 - 16.0
}

fn luminance(rgb: Vec3) -> f32 {
    rgb.x * 0.25 + rgb.y * 0.5 + rgb.z * 0.25
}

fn evaluate(c: &[Vec3; 9], n: Vec3) -> Vec3 {
    (c[1] * n.x
        + c[0]
        + c[2] * n.y
        + c[3] * n.z
        + c[4] * (n.z * n.x)
        + c[5] * (n.z * n.y)
        + c[6] * (n.y * n.x)
        + c[7] * (n.z * n.z * 3.0 - 1.0)
        + c[8] * (n.x * n.x - n.y * n.y))
        .max(Vec3::ZERO)
}

fn encode_texel(value: f32) -> u8 {
    // RGB8 conversion truncates without the SH rounding bias.
    ((value.min(32.0) * 0.03125).sqrt() * 255.0) as u8
}

fn encode_sh(value: f32) -> u16 {
    ((value.clamp(-16.0, 16.0) + 16.0) * 2047.9688 + 0.5) as u16
}

fn quantize_sh(value: f32) -> f32 {
    decode(encode_sh(value))
}

pub(crate) fn grid_coordinates(slot: u16, visibility: u8) -> Vec4 {
    assert!(
        slot < 8192,
        "Original model-lighting atlas slot is out of range"
    );
    Vec4::new(
        ((slot & 127) * 4 + 2) as f32 * 0.001953125,
        ((slot >> 7) * 4 + 2) as f32 * 0.00390625,
        0.5,
        visibility as f32 * 0.003921569,
    )
}

pub(crate) fn lighting_lookup_scale() -> Vec4 {
    Vec4::new(0.0029296875, 0.005859375, 0.375, 0.0)
}
