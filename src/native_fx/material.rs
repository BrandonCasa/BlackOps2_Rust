use std::{collections::BTreeMap, path::Path};

use bevy::{asset::uuid_handle, prelude::*};
use serde::Deserialize;

use crate::{
    maps::MapId,
    rendering::{
        material::{ConstantBinding, ConstantDefinition, Slot, StateDefinition, TextureDefinition},
        native_effect::*,
    },
};

#[derive(Resource)]
pub(super) struct Materials(BTreeMap<String, Result<Handle<NativeEffectMaterial>, String>>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Definition {
    #[serde(rename = "_game")]
    game: String,
    #[serde(rename = "_type")]
    kind: String,
    #[serde(rename = "_version")]
    version: u32,
    technique_set: String,
    camera_region: String,
    state_bits_entry: Vec<i8>,
    state_bits: Vec<StateDefinition>,
    textures: Vec<TextureDefinition>,
    constants: Vec<ConstantDefinition>,
}

#[derive(Deserialize)]
struct SourceProgram {
    family: String,
    textures: Vec<String>,
    constants: Vec<ConstantBinding>,
    distortion: bool,
    superflare: bool,
}

struct Programs {
    contracts: Vec<SourceProgram>,
    shader: Option<Handle<Shader>>,
}

impl Programs {
    fn load(map: MapId, shaders: &mut Assets<Shader>) -> Self {
        // The pipeline cache outlives editor previews. Keep one module identity
        // per level because entry point indices are local to its contract.
        let (handle, contract, source): (Handle<Shader>, _, _) = match map {
            MapId::Origins | MapId::DeadAir => {
                return Self {
                    contracts: serde_json::from_str(include_str!(
                        "../../gameplay/origins/fx_shaders.json"
                    ))
                    .expect("Original particle shader contracts"),
                    shader: None,
                };
            }
            MapId::DieRise => (
                uuid_handle!("22d6abf2-4aab-41d5-9eb8-6f0adc686b22"),
                include_str!("../../gameplay/dierise/fx_shaders.json"),
                include_str!("../rendering/maps/dierise_fx.wesl"),
            ),
            MapId::TranZit => (
                uuid_handle!("8b366635-f5cf-4608-8081-32015cf3087d"),
                include_str!("../../gameplay/tranzit/fx_shaders.json"),
                include_str!("../rendering/maps/tranzit_fx.wesl"),
            ),
            MapId::Buried => (
                uuid_handle!("5c242de6-ca99-4304-9ca0-6b990dc82f99"),
                include_str!("../../gameplay/buried/fx_shaders.json"),
                include_str!("../rendering/maps/buried_fx.wesl"),
            ),
        };
        let contracts: Vec<SourceProgram> =
            serde_json::from_str(contract).expect("Map particle shader contracts");
        assert!(
            contracts.len() <= 256 && !contracts.is_empty(),
            "Invalid particle shader contract count"
        );
        let module = format!(
            "embedded://{}/rendering/{}_fx.wesl",
            env!("CARGO_CRATE_NAME"),
            map.zone()
        );
        shaders
            .insert(handle.id(), Shader::from_wesl(source, module))
            .expect("Map particle shader");
        Self {
            contracts,
            shader: Some(handle),
        }
    }
}

impl Materials {
    pub(super) fn load<'a>(
        root: &Path,
        map: MapId,
        names: impl Iterator<Item = &'a String>,
        server: &AssetServer,
        shaders: &mut Assets<Shader>,
        materials: &mut Assets<NativeEffectMaterial>,
    ) -> Self {
        let programs = Programs::load(map, shaders);
        Self(
            names
                .map(|name| {
                    let path = root
                        .join("materials")
                        .join(format!("{}.json", name.replace('*', "_")));
                    let result = std::fs::read(&path)
                        .map_err(|error| error.to_string())
                        .and_then(|bytes| {
                            serde_json::from_slice::<Definition>(&bytes)
                                .map_err(|error| error.to_string())
                        })
                        .and_then(|definition| definition.bind(server, &programs))
                        .map(|material| materials.add(material))
                        .map_err(|error| {
                            format!("Original FX material {name} ({}): {error}", path.display())
                        });
                    (name.clone(), result)
                })
                .collect(),
        )
    }

    pub(super) fn get(&self, name: &str) -> Result<Handle<NativeEffectMaterial>, String> {
        self.0
            .get(name.trim_start_matches(','))
            .ok_or_else(|| format!("Required original FX material is missing: {name}"))?
            .clone()
    }
}

impl Definition {
    fn bind(
        &self,
        server: &AssetServer,
        programs: &Programs,
    ) -> Result<NativeEffectMaterial, String> {
        if self.game != "t6" || self.kind != "material" || self.version != 1 {
            return Err("requires the original T6 material.v1 record".into());
        }
        use NativeEffectProgram::*;
        let program = match self.technique_set.as_str() {
            "effect_w77q49e8" => Zfeather,
            "effect_wj9j7075" => ZfeatherDissolve,
            "effect_842ee834" => SimpleFog,
            "effect_32z8zqf9" => SimpleFogDissolve,
            "effect_jqj65q53" => Additive,
            "effect_5e098749" | "effect_ze9wj511" => AdditiveFeather,
            "effect_737e1je4" | "effect_e3ej38qz" => LocalAdditiveFeather,
            "effect_z096f2e2" => OutdoorFeather,
            "effect_1519efqw" => OutdoorFogFeather,
            "effect_50567j38" | "effect_z0z25860" | "effect_8wjj7fj0" | "effect_1w3e5wf8" => {
                SimpleFeather
            }
            "effect_ezz8jfwj" | "effect_775wj8ww" => EyeFeather,
            "effect_910219f6" | "effect_f4225412" | "effect_60e2624u" => EyeAdditive,
            "effect_8e1qf0qq" | "effect_eq3qqw5f" | "effect_8f63534j" => SimpleAdditive,
            "effect_zeqqz943" => EyeLocalAdditive,
            "effect_j2z83wz5" | "effect_325z1f9w" | "effect_f63zfq8f" => EyeLocalFeather,
            "effect_3z0w0424" => FogLocalFeather,
            "effect_jz61190f" => EyeFogFeather,
            "particlecloud_ew972295" => CloudRain,
            "particlecloud_j32z635q" => CloudSnow,
            "particlecloud_9337w7f6" => CloudSimple,
            "particlecloud_w7046j83" => CloudAdditive,
            "particlecloud_zwwzq468" => CloudVertical,
            "particlecloud_zqe90390" => CloudOutdoorAdditive,
            _ => {
                let Some((index, source)) = programs
                    .contracts
                    .iter()
                    .enumerate()
                    .find(|(_, source)| source.family == self.technique_set)
                else {
                    return Err(format!(
                        "port the original {} UNLIT/EMISSIVE programs before submitting this effect",
                        self.technique_set
                    ));
                };
                Source {
                    index: u8::try_from(index).map_err(|_| "FX shader index exceeds 255")?,
                    distortion: source.distortion,
                    superflare: source.superflare,
                }
            }
        };
        if self.camera_region != "emissiveFx"
            && !(program.distortion() && self.camera_region == "distortion")
        {
            return Err(format!(
                "requires original camera region {}",
                self.camera_region
            ));
        }
        // UNLIT may select an editor shader. FX use EMISSIVE.
        let (state, alpha_test) =
            StateDefinition::for_pass(&self.state_bits_entry, &self.state_bits, 3)?.effect()?;
        let source = if let Source { index, .. } = program {
            Some(&programs.contracts[usize::from(index)])
        } else {
            None
        };
        let texture = |name| Slot::Named(name).texture(&self.textures, server, None);
        let constant = |name| Slot::Named(name).constant(&self.constants);
        let mut source_constants = [Vec4::ZERO; 16];
        let ((color_map, color_sampler), secondary) = if let Some(source) = source {
            for binding in &source.constants {
                let mut value = constant(&binding.name)?;
                if binding.name == "FlareIntensity" && program.superflare() {
                    value *= 0.3;
                }
                binding.write(&mut source_constants, value)?;
            }
            match source.textures.as_slice() {
                [primary] => (texture(primary)?, None),
                [primary, secondary] => (texture(primary)?, Some(texture(secondary)?)),
                _ => return Err(format!("{} requires one or two textures", source.family)),
            }
        } else {
            (texture("colorMap")?, None)
        };

        let feather_parms = if matches!(
            program,
            Zfeather
                | ZfeatherDissolve
                | AdditiveFeather
                | LocalAdditiveFeather
                | OutdoorFeather
                | OutdoorFogFeather
                | SimpleFeather
                | EyeFeather
                | EyeLocalFeather
                | FogLocalFeather
                | EyeFogFeather
        ) {
            constant("featherParms")?
        } else {
            Vec4::ZERO
        };
        let mut additive_parms = [Vec4::ZERO; 4];
        if matches!(
            program,
            Additive
                | AdditiveFeather
                | LocalAdditiveFeather
                | EyeLocalAdditive
                | EyeLocalFeather
                | FogLocalFeather
        ) {
            additive_parms[0] = constant("falloffParms")?;
            additive_parms[1] = constant("falloffBeginColor")?;
            additive_parms[2] = constant("falloffEndColor")?;
        }
        if matches!(
            program,
            Additive
                | EyeFeather
                | EyeAdditive
                | EyeLocalAdditive
                | EyeLocalFeather
                | EyeFogFeather
        ) {
            additive_parms[3] = constant("eyeOffsetParms")?;
        }
        let alpha_dissolve_parms = if matches!(program, ZfeatherDissolve | SimpleFogDissolve) {
            constant("alphaDissolveParms")?
        } else {
            Vec4::ZERO
        };
        Ok(NativeEffectMaterial {
            program,
            source_shader: source.and_then(|_| programs.shader.clone()),
            color_map,
            color_sampler,
            feather_parms,
            additive_parms,
            alpha_dissolve_parms,
            source_constants,
            alpha_test,
            secondary,
            state,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn every_embedded_particle_program_binds_its_exported_slots() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>();
        let mut shaders = Assets::default();
        for map in MapId::ALL {
            let programs = Programs::load(map, &mut shaders);
            assert!(!programs.contracts.is_empty());
            for (index, source) in programs.contracts.iter().enumerate() {
                let textures: Vec<_> = source.textures.iter().collect::<BTreeSet<_>>().into_iter()
                    .map(|name| json!({"name":name, "image":name, "samplerState":{
                        "clampU":false, "clampV":true, "clampW":false, "filter":"aniso2x", "mipMap":"nearest"
                    }})).collect();
                let constants: Vec<_> = source
                    .constants
                    .iter()
                    .map(|c| &c.name)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(|name| json!({"name":name,"literal":[1.,2.,3.,4.]}))
                    .collect();
                let definition: Definition = serde_json::from_value(json!({
                    "_game":"t6", "_type":"material", "_version":1, "techniqueSet":source.family,
                    "cameraRegion":if source.distortion {"distortion"} else {"emissiveFx"},
                    "textures":textures, "constants":constants, "stateBitsEntry":[-1,-1,-1,0],
                    "stateBits":[{
                        "srcBlendRgb":"srcalpha","dstBlendRgb":"invsrcalpha","blendOpRgb":"add",
                        "srcBlendAlpha":"one","dstBlendAlpha":"zero","blendOpAlpha":"add",
                        "alphaTest":"gt0","cullFace":"none","depthTest":"less_equal","polygonOffset":"offset0",
                        "depthWrite":false,"colorWriteRgb":true,"colorWriteAlpha":true,"polymodeLine":false
                    }]
                })).unwrap();
                let bound = definition
                    .bind(server, &programs)
                    .unwrap_or_else(|e| panic!("{}: {e}", source.family));
                assert!(
                    matches!(bound.program, NativeEffectProgram::Source {index:i,..} if usize::from(i)==index)
                );
                assert_eq!(bound.secondary.is_some(), source.textures.len() == 2);
                assert_eq!(bound.alpha_test, Vec4::X);
                assert_eq!(bound.color_sampler.anisotropy_clamp, 2);
                assert_eq!(bound.source_shader, programs.shader);
            }
        }
    }
}
