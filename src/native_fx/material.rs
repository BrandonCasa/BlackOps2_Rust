use std::{collections::BTreeMap, path::Path};

use bevy::{asset::uuid_handle, prelude::*, render::render_resource::*};
use serde::Deserialize;

use crate::{
    maps::MapId,
    rendering::{material::image, native_effect::*},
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
    state_bits: Vec<serde_json::Value>,
    textures: Vec<Texture>,
    constants: Vec<Constant>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Texture {
    name: Option<String>,
    image: String,
    sampler_state: SourceSampler,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceSampler {
    clamp_u: bool,
    clamp_v: bool,
    clamp_w: bool,
    filter: String,
    mip_map: String,
}

#[derive(Deserialize)]
struct Constant {
    name: Option<String>,
    literal: [f32; 4],
}

#[derive(Deserialize)]
struct SourceProgram {
    family: String,
    textures: Vec<String>,
    constants: Vec<SourceConstant>,
    distortion: bool,
    superflare: bool,
}
#[derive(Deserialize)]
struct SourceConstant {
    offset: usize,
    width: usize,
    name: String,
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
            MapId::Origins => {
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
                    let definition: Definition = crate::origins::read(&path);
                    let result = definition
                        .bind(server, &programs)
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
        let program = match self.technique_set.as_str() {
            "effect_w77q49e8" => NativeEffectProgram::Zfeather,
            "effect_wj9j7075" => NativeEffectProgram::ZfeatherDissolve,
            "effect_842ee834" => NativeEffectProgram::SimpleFog,
            "effect_32z8zqf9" => NativeEffectProgram::SimpleFogDissolve,
            "effect_jqj65q53" => NativeEffectProgram::Additive,
            "effect_5e098749" | "effect_ze9wj511" => NativeEffectProgram::AdditiveFeather,
            "effect_737e1je4" | "effect_e3ej38qz" => NativeEffectProgram::LocalAdditiveFeather,
            "effect_z096f2e2" => NativeEffectProgram::OutdoorFeather,
            "effect_1519efqw" => NativeEffectProgram::OutdoorFogFeather,
            "effect_50567j38" | "effect_z0z25860" | "effect_8wjj7fj0" | "effect_1w3e5wf8" => {
                NativeEffectProgram::SimpleFeather
            }
            "effect_ezz8jfwj" | "effect_775wj8ww" => NativeEffectProgram::EyeFeather,
            "effect_910219f6" | "effect_f4225412" | "effect_60e2624u" => {
                NativeEffectProgram::EyeAdditive
            }
            "effect_8e1qf0qq" | "effect_eq3qqw5f" => NativeEffectProgram::SimpleAdditive,
            "effect_8f63534j" => NativeEffectProgram::SimpleAdditive,
            "effect_zeqqz943" => NativeEffectProgram::EyeLocalAdditive,
            "effect_j2z83wz5" | "effect_325z1f9w" | "effect_f63zfq8f" => {
                NativeEffectProgram::EyeLocalFeather
            }
            "effect_3z0w0424" => NativeEffectProgram::FogLocalFeather,
            "effect_jz61190f" => NativeEffectProgram::EyeFogFeather,
            "particlecloud_ew972295" => NativeEffectProgram::CloudRain,
            "particlecloud_j32z635q" => NativeEffectProgram::CloudSnow,
            "particlecloud_9337w7f6" => NativeEffectProgram::CloudSimple,
            "particlecloud_w7046j83" => NativeEffectProgram::CloudAdditive,
            "particlecloud_zwwzq468" => NativeEffectProgram::CloudVertical,
            "particlecloud_zqe90390" => NativeEffectProgram::CloudOutdoorAdditive,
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
                NativeEffectProgram::Source {
                    index: index as u8,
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
        let state_index = self
            .state_bits_entry
            .get(3)
            .copied()
            .filter(|index| *index >= 0)
            .ok_or("required EMISSIVE state is absent")?;
        let state = self
            .state_bits
            .get(state_index as usize)
            .ok_or("required EMISSIVE state is missing")?;
        // Materials sharing a shader can use different blend factors.
        let factor = |field: &str| -> Result<BlendFactor, String> {
            match state.get(field).and_then(|v| v.as_str()) {
                Some("zero") => Ok(BlendFactor::Zero),
                Some("one") => Ok(BlendFactor::One),
                Some("srcalpha") => Ok(BlendFactor::SrcAlpha),
                Some("invsrcalpha") => Ok(BlendFactor::OneMinusSrcAlpha),
                Some("invdestalpha") => Ok(BlendFactor::OneMinusDstAlpha),
                Some("invdestcolor") => Ok(BlendFactor::OneMinusDst),
                other => Err(format!("port source {field}={other:?}")),
            }
        };
        let blend = BlendState {
            color: BlendComponent {
                src_factor: factor("srcBlendRgb")?,
                dst_factor: factor("dstBlendRgb")?,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: factor("srcBlendAlpha")?,
                dst_factor: factor("dstBlendAlpha")?,
                operation: BlendOperation::Add,
            },
        };
        let depth_compare = match state.get("depthTest").and_then(|v| v.as_str()) {
            Some("less_equal") => CompareFunction::GreaterEqual,
            Some("disabled") => CompareFunction::Always,
            other => return Err(format!("port source depthTest={other:?}")),
        };
        for (field, expected) in [
            ("blendOpRgb", "add"),
            ("blendOpAlpha", "add"),
            ("polygonOffset", "offset0"),
        ] {
            if state.get(field).and_then(|v| v.as_str()) != Some(expected) {
                return Err(format!(
                    "port source {field}={:?} before submitting this effect",
                    state.get(field)
                ));
            }
        }
        let alpha_test = match state.get("alphaTest").and_then(|value| value.as_str()) {
            Some("disabled") => Vec4::ZERO,
            Some("gt0") => Vec4::X,
            Some("ge128") => Vec4::new(2., 0., 0., 0.),
            other => {
                return Err(format!(
                    "Unsupported original particle alpha test {other:?}"
                ));
            }
        };
        for (field, expected) in [
            ("colorWriteRgb", true),
            ("colorWriteAlpha", true),
            ("polymodeLine", false),
            ("depthWrite", false),
        ] {
            if state.get(field).and_then(|v| v.as_bool()) != Some(expected) {
                return Err(format!(
                    "port source {field}={:?} before submitting this effect",
                    state.get(field)
                ));
            }
        }
        let cull_mode = match state.get("cullFace").and_then(|v| v.as_str()) {
            Some("back") => Some(Face::Back),
            Some("front") => Some(Face::Front),
            Some("none") => None,
            other => return Err(format!("port source cullFace={other:?}")),
        };
        let stencil_face = |value: &serde_json::Value| -> Result<StencilFaceState, String> {
            for field in ["pass", "fail", "zfail"] {
                if value.get(field).and_then(|v| v.as_str()) != Some("keep") {
                    return Err(format!("port original stencil operation {field}"));
                }
            }
            if value.get("func").and_then(|v| v.as_str()) != Some("equal") {
                return Err("port original stencil comparison".into());
            }
            Ok(StencilFaceState {
                compare: CompareFunction::Equal,
                fail_op: StencilOperation::Keep,
                depth_fail_op: StencilOperation::Keep,
                pass_op: StencilOperation::Keep,
            })
        };
        let stencil = match (state.get("stencilFront"), state.get("stencilBack")) {
            (None, None) => None,
            (Some(front), back) => {
                let front = stencil_face(front)?;
                let back = back.map(stencil_face).transpose()?.unwrap_or(front);
                Some(NativeEffectStencil {
                    front,
                    back,
                    read_mask: 0xff,
                    write_mask: 0xff,
                    reference: 0,
                })
            }
            (None, Some(_)) => return Err("original back stencil has no front state".into()),
        };
        let source = if let NativeEffectProgram::Source { index, .. } = program {
            Some(&programs.contracts[usize::from(index)])
        } else {
            None
        };
        let texture_name = source.map_or("colorMap", |source| source.textures[0].as_str());
        let mut textures = self
            .textures
            .iter()
            .filter(|v| v.name.as_deref() == Some(texture_name));
        let texture = textures
            .next()
            .ok_or_else(|| format!("Required source texture {texture_name} is absent"))?;
        if textures.next().is_some() || texture.image.is_empty() {
            return Err(format!(
                "Required source texture {texture_name} must have one image"
            ));
        }
        let secondary = source
            .and_then(|source| source.textures.get(1))
            .map(|name| {
                let texture = self
                    .textures
                    .iter()
                    .find(|texture| texture.name.as_ref() == Some(name))
                    .ok_or_else(|| {
                        format!("Required original particle texture {name} is absent")
                    })?;
                Ok::<_, String>((
                    image(server, &texture.image),
                    texture.sampler_state.descriptor()?,
                ))
            })
            .transpose()?;
        let mut source_constants = [Vec4::ZERO; 16];
        if let Some(source) = source {
            for binding in &source.constants {
                let value = self
                    .constants
                    .iter()
                    .find(|constant| constant.name.as_ref() == Some(&binding.name))
                    .ok_or_else(|| {
                        format!(
                            "Required original particle constant {} is absent",
                            binding.name
                        )
                    })?;
                for component in 0..binding.width {
                    assert!(value.literal[component].is_finite());
                    let scale = match binding.name.as_str() {
                        "FlareIntensity" if program.superflare() => 0.3,
                        _ => 1.,
                    };
                    source_constants[(binding.offset + component) / 4]
                        [(binding.offset + component) % 4] = value.literal[component] * scale;
                }
            }
        }
        let feather_parms = if matches!(
            program,
            NativeEffectProgram::Zfeather
                | NativeEffectProgram::ZfeatherDissolve
                | NativeEffectProgram::AdditiveFeather
                | NativeEffectProgram::LocalAdditiveFeather
                | NativeEffectProgram::OutdoorFeather
                | NativeEffectProgram::OutdoorFogFeather
                | NativeEffectProgram::SimpleFeather
                | NativeEffectProgram::EyeFeather
                | NativeEffectProgram::EyeLocalFeather
                | NativeEffectProgram::FogLocalFeather
                | NativeEffectProgram::EyeFogFeather
        ) {
            let mut constants = self
                .constants
                .iter()
                .filter(|v| v.name.as_deref() == Some("featherParms"));
            let constant = constants.next().ok_or("required featherParms is absent")?;
            if constants.next().is_some() || !constant.literal.iter().all(|v| v.is_finite()) {
                return Err("required featherParms must be one finite source float4".into());
            }
            Vec4::from_array(constant.literal)
        } else {
            Vec4::ZERO
        };
        let mut additive_parms = [Vec4::ZERO; 4];
        if matches!(
            program,
            NativeEffectProgram::Additive
                | NativeEffectProgram::AdditiveFeather
                | NativeEffectProgram::LocalAdditiveFeather
                | NativeEffectProgram::EyeFeather
                | NativeEffectProgram::EyeAdditive
                | NativeEffectProgram::EyeLocalAdditive
                | NativeEffectProgram::EyeLocalFeather
                | NativeEffectProgram::FogLocalFeather
                | NativeEffectProgram::EyeFogFeather
        ) {
            for (output, name) in additive_parms.iter_mut().zip([
                "falloffParms",
                "falloffBeginColor",
                "falloffEndColor",
                "eyeOffsetParms",
            ]) {
                if matches!(
                    program,
                    NativeEffectProgram::EyeFeather
                        | NativeEffectProgram::EyeAdditive
                        | NativeEffectProgram::EyeFogFeather
                ) && name != "eyeOffsetParms"
                {
                    continue;
                }
                if name == "eyeOffsetParms"
                    && matches!(
                        program,
                        NativeEffectProgram::AdditiveFeather
                            | NativeEffectProgram::LocalAdditiveFeather
                            | NativeEffectProgram::FogLocalFeather
                    )
                {
                    continue;
                }
                let mut values = self
                    .constants
                    .iter()
                    .filter(|v| v.name.as_deref() == Some(name));
                let value = values
                    .next()
                    .ok_or_else(|| format!("required {name} is absent"))?;
                if values.next().is_some() || !value.literal.iter().all(|v| v.is_finite()) {
                    return Err(format!("required {name} must be one finite source float4"));
                }
                *output = Vec4::from_array(value.literal);
            }
        }
        let alpha_dissolve_parms = if matches!(
            program,
            NativeEffectProgram::ZfeatherDissolve | NativeEffectProgram::SimpleFogDissolve
        ) {
            let mut values = self
                .constants
                .iter()
                .filter(|v| v.name.as_deref() == Some("alphaDissolveParms"));
            let value = values
                .next()
                .ok_or("required alphaDissolveParms is absent")?;
            if values.next().is_some() || !value.literal.iter().all(|v| v.is_finite()) {
                return Err("required alphaDissolveParms must be one finite source float4".into());
            }
            Vec4::from_array(value.literal)
        } else {
            Vec4::ZERO
        };
        Ok(NativeEffectMaterial {
            program,
            source_shader: source.and(programs.shader.clone()),
            color_map: image(server, &texture.image),
            color_sampler: texture.sampler_state.descriptor()?,
            feather_parms,
            additive_parms,
            alpha_dissolve_parms,
            source_constants,
            alpha_test,
            secondary,
            state: NativeEffectState {
                blend,
                depth_compare,
                cull_mode,
                front_face: FrontFace::Cw,
                stencil,
            },
        })
    }
}

impl SourceSampler {
    fn descriptor(&self) -> Result<SamplerDescriptor<'static>, String> {
        let (filter, anisotropy_clamp) = match self.filter.as_str() {
            "disabled" | "nearest" => (FilterMode::Nearest, 1),
            "linear" => (FilterMode::Linear, 1),
            "aniso2x" | "aniso4x" => (FilterMode::Linear, 2),
            other => return Err(format!("unknown source sampler filter {other}")),
        };
        let mipmap_filter = match self.mip_map.as_str() {
            "disabled" | "nearest" => MipmapFilterMode::Nearest,
            "linear" => MipmapFilterMode::Linear,
            other => return Err(format!("unknown source sampler mipMap {other}")),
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
            mipmap_filter: if anisotropy_clamp > 1 {
                MipmapFilterMode::Linear
            } else {
                mipmap_filter
            },
            lod_min_clamp: 0.,
            lod_max_clamp: f32::MAX,
            compare: None,
            anisotropy_clamp,
            ..default()
        })
    }
}
