//! Resolve original material slots and pack their values for model, world, and FX programs.
use bevy::{
    prelude::*,
    render::render_resource::{AddressMode, FilterMode, MipmapFilterMode, SamplerDescriptor},
};
use serde::Deserialize;

pub(crate) type MaterialTexture = (Handle<Image>, SamplerDescriptor<'static>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TextureDefinition {
    name: Option<String>,
    name_hash: Option<u32>,
    // Particle inputs have no semantic constraint. Static world/model slots check it below.
    #[serde(default)]
    semantic: String,
    image: String,
    sampler_state: SamplerDefinition,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SamplerDefinition {
    clamp_u: bool,
    clamp_v: bool,
    clamp_w: bool,
    filter: String,
    mip_map: String,
}

#[derive(Deserialize)]
pub(crate) struct ConstantDefinition {
    name: Option<String>,
    #[serde(rename = "nameHash")]
    name_hash: Option<u32>,
    literal: [f32; 4],
}

#[derive(Deserialize)]
pub(crate) struct ConstantBinding {
    pub name: String,
    offset: usize,
    width: usize,
}

impl ConstantBinding {
    pub(crate) fn scalar(&self, value: Vec4) -> Option<f32> {
        (self.width == 1 && self.offset < 4).then(|| value[self.offset])
    }

    /// Map programs supply a single register. FX offsets span the whole buffer.
    pub(crate) fn write(&self, registers: &mut [Vec4], value: Vec4) -> Result<(), String> {
        let end = self.offset.checked_add(self.width);
        if !(1..=4).contains(&self.width) || end.is_none_or(|n| n > registers.len() * 4) {
            return Err(format!("Invalid shader constant range for {}", self.name));
        }
        for i in 0..self.width {
            let index = self.offset + i;
            registers[index / 4][index % 4] = value[i];
        }
        Ok(())
    }
}

/// Handwritten programs specify an exact name or hash. Translated programs
/// match either representation, just like the exporter's named() lookup.
#[derive(Clone, Copy)]
pub(crate) enum Slot<'a> {
    Named(&'a str),
    Hashed(&'a str, u32),
    Shader(&'a str, u32),
}

// T6's hash folds byte bit 5 (including for underscores), not just A-Z.
fn name_hash(name: &str) -> u32 {
    name.bytes()
        .fold(0u32, |h, c| h.wrapping_mul(33) ^ u32::from(c | 32))
}

impl<'a> Slot<'a> {
    pub(super) fn hashed(name: &'a str) -> Self {
        Self::Hashed(name, name_hash(name))
    }

    pub(super) fn shader(name: &'a str) -> Self {
        Self::Shader(name, name_hash(name))
    }

    fn name(self) -> &'a str {
        match self {
            Self::Named(name) | Self::Hashed(name, _) | Self::Shader(name, _) => name,
        }
    }

    fn matches(self, name: Option<&str>, hash: Option<u32>) -> bool {
        match self {
            Self::Named(key) => name == Some(key),
            Self::Hashed(_, key) => hash == Some(key),
            Self::Shader(key, id) => {
                hash == Some(id) || name.is_some_and(|n| n.eq_ignore_ascii_case(key))
            }
        }
    }

    pub(crate) fn constant(self, constants: &[ConstantDefinition]) -> Result<Vec4, String> {
        let name = self.name();
        let mut values = constants
            .iter()
            .filter(|c| self.matches(c.name.as_deref(), c.name_hash));
        let value = values
            .next()
            .ok_or_else(|| format!("Missing original constant {name}"))?;
        let value = Vec4::from_array(value.literal);
        if values.next().is_some() || !value.is_finite() {
            return Err(format!(
                "Original constant {name} must be one finite float4"
            ));
        }
        Ok(value)
    }

    pub(crate) fn texture(
        self,
        textures: &[TextureDefinition],
        server: &AssetServer,
        semantic: Option<&str>,
    ) -> Result<MaterialTexture, String> {
        let name = self.name();
        let mut values = textures
            .iter()
            .filter(|t| self.matches(t.name.as_deref(), t.name_hash));
        let texture = values
            .next()
            .ok_or_else(|| format!("Missing original texture slot {name}"))?;
        if values.next().is_some() || texture.image.is_empty() {
            return Err(format!("Original texture slot {name} must have one image"));
        }
        if let Some(expected) = semantic
            && texture.semantic != expected
        {
            return Err(format!(
                "Original texture slot {name} requires semantic {expected}"
            ));
        }
        let sampler = texture
            .sampler_state
            .descriptor()
            .map_err(|error| format!("Texture {name}: {error}"))?;
        Ok((super::image(server, &texture.image), sampler))
    }
}

impl SamplerDefinition {
    fn descriptor(&self) -> Result<SamplerDescriptor<'static>, String> {
        let (filter, anisotropy_clamp) = match self.filter.as_str() {
            "disabled" | "nearest" => (FilterMode::Nearest, 1),
            "linear" => (FilterMode::Linear, 1),
            "aniso2x" => (FilterMode::Linear, 2),
            "aniso4x" => (FilterMode::Linear, 4),
            other => return Err(format!("Unknown original sampler filter {other}")),
        };
        let (mipmap_filter, lod_max_clamp) = match self.mip_map.as_str() {
            "disabled" => (MipmapFilterMode::Nearest, 0.0),
            "nearest" => (MipmapFilterMode::Nearest, f32::MAX),
            "linear" => (MipmapFilterMode::Linear, f32::MAX),
            other => return Err(format!("Unknown original sampler mipMap {other}")),
        };
        let mipmap_filter = if anisotropy_clamp > 1 {
            MipmapFilterMode::Linear
        } else {
            mipmap_filter
        };
        let address = |clamp| {
            if clamp {
                AddressMode::ClampToEdge
            } else {
                AddressMode::Repeat
            }
        };
        Ok(SamplerDescriptor {
            address_mode_u: address(self.clamp_u),
            address_mode_v: address(self.clamp_v),
            address_mode_w: address(self.clamp_w),
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter,
            lod_min_clamp: 0.0,
            lod_max_clamp,
            compare: None,
            anisotropy_clamp,
            ..default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_filter_strength_survives_material_binding() {
        for (mode, strength) in [
            ("nearest", 1),
            ("linear", 1),
            ("aniso2x", 2),
            ("aniso4x", 4),
        ] {
            let sampler = SamplerDefinition {
                clamp_u: true,
                clamp_v: false,
                clamp_w: false,
                filter: mode.into(),
                mip_map: "linear".into(),
            }
            .descriptor()
            .unwrap();
            assert_eq!(sampler.anisotropy_clamp, strength);
            assert_eq!(sampler.address_mode_u, AddressMode::ClampToEdge);
            assert_eq!(sampler.address_mode_v, AddressMode::Repeat);
            assert_eq!(sampler.mipmap_filter, MipmapFilterMode::Linear);
        }
    }

    #[test]
    fn disabled_mips_keep_the_base_level_while_nearest_selects_a_level() {
        for filter in ["linear", "nearest"] {
            let mut source = SamplerDefinition {
                clamp_u: false,
                clamp_v: false,
                clamp_w: false,
                filter: filter.into(),
                mip_map: "disabled".into(),
            };
            let base = source.descriptor().unwrap();
            source.mip_map = "nearest".into();
            let chain = source.descriptor().unwrap();
            assert_eq!(base.lod_max_clamp, 0.);
            assert!(chain.lod_max_clamp > 1.);
            assert_eq!(base.min_filter, chain.min_filter);
            assert_eq!(base.mag_filter, chain.mag_filter);
            assert_eq!(chain.mipmap_filter, MipmapFilterMode::Nearest);
        }
    }

    #[test]
    fn program_slots_accept_one_unambiguous_exported_value() {
        let slot = Slot::shader("Emissive_Amount");
        let named = ConstantDefinition {
            name: Some("emissive_amount".into()),
            name_hash: None,
            literal: [1.; 4],
        };
        let hashed = ConstantDefinition {
            name: None,
            name_hash: Some(2875883048),
            literal: [2.; 4],
        };
        assert_eq!(slot.constant(std::slice::from_ref(&named)), Ok(Vec4::ONE));
        assert_eq!(
            slot.constant(std::slice::from_ref(&hashed)),
            Ok(Vec4::splat(2.))
        );
        assert!(
            Slot::Named("Emissive_Amount")
                .constant(std::slice::from_ref(&named))
                .is_err()
        );
        assert!(
            Slot::hashed("Emissive_Amount")
                .constant(std::slice::from_ref(&named))
                .is_err()
        );
        assert!(slot.constant(&[named, hashed]).is_err());
        assert!(slot.constant(&[]).is_err());
        assert!(
            slot.constant(&[ConstantDefinition {
                name: Some("Emissive_Amount".into()),
                name_hash: None,
                literal: [0., 1., f32::NAN, 0.],
            }])
            .is_err()
        );
    }

    #[test]
    fn scalar_offsets_pack_across_registers_without_partial_writes_on_error() {
        let binding = |offset, width| ConstantBinding {
            name: "level".into(),
            offset,
            width,
        };
        let mut registers = [Vec4::ZERO; 2];
        let value = Vec4::new(1., 2., 3., 4.);
        binding(3, 3).write(&mut registers, value).unwrap();
        binding(7, 1).write(&mut registers, value).unwrap();
        let expected = [Vec4::W, Vec4::new(2., 3., 0., 1.)];
        assert_eq!(registers, expected);
        for (offset, width) in [(0, 0), (1, 5), (7, 2), (8, 1), (usize::MAX, 4)] {
            assert!(binding(offset, width).write(&mut registers, value).is_err());
            assert_eq!(registers, expected);
        }
        assert!(binding(3, 2).write(&mut registers[..1], value).is_err());
        assert!(binding(0, 1).write(&mut [], value).is_err());
    }
}
