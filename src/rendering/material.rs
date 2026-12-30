mod bindings;
mod effect;
mod layers;
mod model;
mod state;
mod world;
pub(crate) use bindings::{
    ConstantBinding, ConstantDefinition, MaterialTexture, Slot, TextureDefinition,
};

use std::path::{Path, PathBuf};

use bevy::{
    asset::{AssetPath, RenderAssetUsages},
    image::ImageLoaderSettings,
    prelude::*,
    render::render_resource::{AddressMode, FilterMode, MipmapFilterMode, SamplerDescriptor},
};
use serde::Deserialize;

use super::native::NativeWorldState;

/// Report all unsupported materials together so an export can be fixed in one pass.
pub(super) fn check_bindings(
    kind: &str,
    missing: std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    if missing.is_empty() {
        return Ok(());
    }
    let details = missing
        .into_iter()
        .map(|(path, error)| format!("{path}: {error}"))
        .collect::<Vec<_>>()
        .join("\n");
    Err(format!(
        "Original full-map {kind} rendering is incomplete:\n{details}"
    ))
}

#[derive(Deserialize, TypePath)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MaterialDefinition {
    #[serde(rename = "_game")]
    game: String,
    #[serde(rename = "_type")]
    kind: String,
    #[serde(rename = "_version")]
    version: u32,
    technique_set: String,
    thermal_material: Option<String>,
    camera_region: String,
    game_flags: Vec<String>,
    pub(crate) surface_type_bits: u32,
    pub(crate) sort_key: u8,
    state_bits_entry: Vec<i8>,
    state_bits: Vec<StateDefinition>,
    textures: Vec<TextureDefinition>,
    constants: Vec<ConstantDefinition>,
    source_program: Option<Box<super::native_map::Program>>,
    #[serde(skip)]
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StateDefinition {
    src_blend_rgb: String,
    dst_blend_rgb: String,
    src_blend_alpha: String,
    dst_blend_alpha: String,
    blend_op_rgb: String,
    blend_op_alpha: String,
    alpha_test: String,
    cull_face: String,
    color_write_rgb: bool,
    color_write_alpha: bool,
    polymode_line: bool,
    depth_write: bool,
    depth_test: String,
    polygon_offset: String,
    stencil_front: Option<serde_json::Value>,
    stencil_back: Option<serde_json::Value>,
}

impl MaterialDefinition {
    pub(super) fn cache<'a>(
        materials: &'a mut std::collections::BTreeMap<String, Self>,
        root: &Path,
        file: &str,
    ) -> Result<&'a Self, String> {
        use std::collections::btree_map::Entry;
        Ok(match materials.entry(file.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(Self::read(&root.join(file))?),
        })
    }

    pub(crate) fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|error| format!("Read original material {}: {error}", path.display()))?;
        Self::from_bytes(path, &bytes)
    }

    pub(crate) fn from_bytes(path: &Path, bytes: &[u8]) -> Result<Self, String> {
        let mut material: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("Parse original material {}: {error}", path.display()))?;
        if material.game != "t6" || material.kind != "material" || material.version != 1 {
            return Err(format!(
                "Material {} requires the original T6 material.v1 export",
                path.display()
            ));
        }
        material.path = path.to_owned();
        Ok(material)
    }

    pub(crate) fn thermal_material(&self) -> Option<&str> {
        self.thermal_material
            .as_deref()
            .filter(|name| !name.is_empty())
    }

    /// Only a missing override selects infrared_white.
    pub(crate) fn sonar_material(
        &self,
        server: &AssetServer,
    ) -> Result<super::native_sonar::SonarMaterial, String> {
        use super::native_sonar::{SonarMaterial, SonarProgram};
        let source = self;
        let program = match source.technique_set.as_str() {
            "mc_sw4_3d_thermal_w9wzw265" => SonarProgram::Thermal,
            "mc_sw4_3d_thermal_char_17f49w63" => SonarProgram::ThermalChar,
            other => {
                return Err(format!(
                    "Port original MMS thermal shader {other} before binding"
                ));
            }
        };
        let emissive = source.hashed_constant("Emissive_Amount")?;
        let detail = source.hashed_constant("Detail_Amount")?;
        Ok(SonarMaterial {
            program,
            constant: Vec4::new(emissive.x, detail.x, 0., 0.),
            textures: Some(Box::new([
                source.hashed_texture(server, "Thermal_Map", "colorMap")?,
                source.hashed_texture(server, "Normal_Map", "normalMap")?,
                source.hashed_texture(server, "Thermal_Gradient", "colorMap")?,
            ])),
            state: source.state_bits_for(3, "disabled")?,
        })
    }

    pub(crate) fn technique_set(&self) -> &str {
        &self.technique_set
    }

    pub(crate) fn has_camera_pass(&self) -> bool {
        self.camera_region != "none"
    }

    pub(crate) fn receives_marks(&self) -> bool {
        self.sort_key != 24 && !self.game_flags.iter().any(|flag| flag == "4")
    }

    pub(crate) fn mark_lighting(&self) -> (bool, bool) {
        (
            self.game_flags.iter().any(|flag| flag == "2"),
            self.game_flags.iter().any(|flag| flag == "10"),
        )
    }

    pub(crate) fn casts_shadow(&self) -> bool {
        self.game_flags.iter().any(|flag| flag == "CASTS_SHADOW")
    }

    pub(crate) fn world_shadow_only(&self) -> bool {
        if self.camera_region != "none" || !self.casts_shadow() {
            return false;
        }
        let Some(state) = self
            .state_bits_entry
            .get(1)
            .and_then(|&index| usize::try_from(index).ok())
            .and_then(|index| self.state_bits.get(index))
        else {
            return false;
        };
        matches!(
            (self.technique_set.as_str(), state.alpha_test.as_str()),
            ("wpc_shadowcaster_wj6w5j60", "disabled") | ("wpc_unlit_alphatest_77419488", "ge128")
        ) && state.cull_face == "back"
            && !state.color_write_rgb
            && !state.color_write_alpha
            && !state.polymode_line
            && state.depth_write
            && state.depth_test == "less_equal"
            && state.polygon_offset == "offsetShadowmap"
            && state.blend_op_rgb == "disabled"
            && state.blend_op_alpha == "disabled"
            && state.stencil_front.is_none()
            && state.stencil_back.is_none()
    }

    pub(crate) fn world_debug_only(&self) -> bool {
        self.technique_set == "wpc_default"
            && self.camera_region == "none"
            && self.state_bits_entry.len() == 36
            && self
                .state_bits_entry
                .iter()
                .enumerate()
                .all(|(slot, &state)| {
                    if matches!(slot, 2 | 32) {
                        state >= 0 && (state as usize) < self.state_bits.len()
                    } else {
                        state == -1
                    }
                })
    }

    fn map_material(
        &self,
        program: &super::native_map::Program,
        server: &AssetServer,
        lightmap: Option<Handle<Image>>,
        probe: Handle<Image>,
        model: bool,
    ) -> Result<(Box<super::native_map::MapMaterial>, NativeWorldState), String> {
        use super::native_map::{Constants, MapMaterial};
        let mut layout = program.layout;
        let family = self.technique_set();
        if program.textures.len() > if model { 8 } else { 10 }
            || layout.material_cube && (layout.probe || program.textures.is_empty())
            || program.constants.len() > 32
            || layout.uv > 3
            || layout.transforms > layout.uv.min(2)
            || layout.depth && layout.lighting
            || layout.script && layout.matrices
            || !family
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(format!("Invalid native shader layout for {family}"));
        }
        layout.bind_layers(family);
        let slot = if self.camera_region.starts_with("emissive") {
            3
        } else {
            4
        };
        let pass = StateDefinition::for_pass(&self.state_bits_entry, &self.state_bits, slot)?;
        let state = pass.world(&pass.alpha_test)?;
        let mut constants = Constants {
            alpha_test: Vec4::X * f32::from(state.alpha_cutoff),
            ..default()
        };
        for (register, bindings) in constants.values.iter_mut().zip(&program.constants) {
            for binding in bindings {
                let value = Slot::shader(&binding.name).constant(&self.constants)?;
                binding.write(std::slice::from_mut(register), value)?;
            }
        }
        let mut textures = Vec::with_capacity(program.textures.len() + usize::from(layout.probe));
        let mut resolved_slot = None;
        for name in &program.textures {
            if name == "resolvedPostSun" {
                if model
                    || !matches!(
                        self.bsp_pass(),
                        super::native::NativeWorldPass::Translucent
                            | super::native::NativeWorldPass::RefractiveOpaque
                    )
                    || resolved_slot.replace(textures.len()).is_some()
                {
                    return Err(format!("Invalid resolved scene binding for {family}"));
                }
                textures.push((Handle::default(), code_sampler(MipmapFilterMode::Nearest)));
                continue;
            }
            if name == "lightmapSamplerSecondary" {
                let image = lightmap
                    .clone()
                    .ok_or_else(|| format!("Missing {family} directional lightmap"))?;
                textures.push(directional(image));
                continue;
            }
            textures.push(Slot::shader(name).texture(&self.textures, server, None)?);
        }
        layout.textures = textures.len() as u8;
        if layout.probe {
            textures.push(reflection(probe));
        }
        let shader = server.load(format!("shaders/{family}.wesl"));
        Ok((
            Box::new(MapMaterial {
                emission: super::hybrid::emission::Material::mapped(
                    family, program, &textures, &constants,
                ),
                layout,
                shader,
                textures,
                constants,
                resolved_slot,
            }),
            state,
        ))
    }

    pub(crate) fn water(
        &self,
        server: &AssetServer,
        lightmap: Handle<Image>,
        probe: Handle<Image>,
    ) -> Result<(super::native_water::NativeWaterMaterial, NativeWorldState), String> {
        use super::native_water::{NativeWaterConstants, NativeWaterMaterial};
        let bind = || {
            if self.technique_set() != "wpc_cod7water_we876z2f" {
                return Err(format!(
                    "Port original water techniqueSet {}",
                    self.technique_set()
                ));
            }
            let state = self.lit_state()?;
            Ok((
                NativeWaterMaterial {
                    constants: NativeWaterConstants {
                        normal_position_scale: self.hashed_constant("waterNormalPositionScale")?,
                        lo_normal_scroll: self.hashed_constant("waterLoNormalScroll")?,
                        hi_normal_scroll: self.hashed_constant("waterHiNormalScroll")?,
                        normal_scroll_speed: self.hashed_constant("waterNormalScrollSpeed")?,
                        control0: self.hashed_constant("waterControlVar0")?,
                        control1: self.hashed_constant("waterControlVar1")?,
                        color_n: self.constant("waterColorN")?,
                        color_s: self.constant("waterColorS")?,
                        normal_scale: self.hashed_constant("waterNormalScale")?,
                    },
                    textures: [
                        self.hashed_texture(server, "normalMap00", "normalMap")?,
                        self.hashed_texture(server, "normalMap01", "normalMap")?,
                        directional(lightmap),
                        reflection(probe),
                    ],
                },
                state,
            ))
        };
        bind().map_err(|error| format!("Material {}: {error}", self.path.display()))
    }

    pub(super) fn bsp_pass(&self) -> super::native::NativeWorldPass {
        use super::native::NativeWorldPass;
        let pass = self.world_pass();
        // Depth-sampling water must follow the scene snapshot, even when
        // its material writes opaque color and depth.
        if pass != NativeWorldPass::Translucent
            && self.source_program.as_ref().is_some_and(|p| p.layout.depth)
        {
            NativeWorldPass::RefractiveOpaque
        } else {
            pass
        }
    }

    pub(crate) fn world_pass(&self) -> super::native::NativeWorldPass {
        use super::native::NativeWorldPass;
        match self.camera_region.as_str() {
            "emissiveOpaque" => NativeWorldPass::EmissiveOpaque,
            "litQuasiOpaque" => NativeWorldPass::QuasiOpaque,
            "litTrans"
                if super::hybrid::enabled()
                    && self
                        .state_bits_entry
                        .get(4)
                        .and_then(|&i| self.state_bits.get(i as usize))
                        .is_some_and(|s| {
                            s.depth_write
                                && s.color_write_rgb
                                && s.blend_op_rgb == "disabled"
                                && s.alpha_test != "disabled"
                        }) =>
            {
                NativeWorldPass::QuasiOpaque
            }
            "litTrans" | "emissiveTrans" => NativeWorldPass::Translucent,
            _ => NativeWorldPass::Opaque,
        }
    }

    fn world_state(&self, alpha_test: &str) -> Result<NativeWorldState, String> {
        if !matches!(
            self.camera_region.as_str(),
            "litOpaque" | "litQuasiOpaque" | "litTrans"
        ) {
            return Err(format!(
                "Unsupported world camera region {}",
                self.camera_region
            ));
        }
        self.lit_state_bits(alpha_test)
    }

    fn lit_state(&self) -> Result<NativeWorldState, String> {
        self.lit_state_with_alpha("disabled")
    }

    fn lit_state_with_alpha(&self, alpha_test: &str) -> Result<NativeWorldState, String> {
        if self.camera_region != "litOpaque" {
            return Err(format!(
                "Add the original {} camera-region pass before binding this material",
                self.camera_region
            ));
        }
        let state = self.lit_state_bits(alpha_test)?;
        if state.blend.is_some() {
            return Err(
                "This model/water pipeline does not implement the original blend state".to_owned(),
            );
        }
        Ok(state)
    }

    fn lit_state_bits(&self, alpha_test: &str) -> Result<NativeWorldState, String> {
        self.state_bits_for(4, alpha_test)
    }

    pub(crate) fn texture(
        &self,
        server: &AssetServer,
        name: &str,
        semantic: &str,
    ) -> Result<MaterialTexture, String> {
        Slot::Named(name).texture(&self.textures, server, Some(semantic))
    }

    fn hashed_texture(
        &self,
        server: &AssetServer,
        name: &str,
        semantic: &str,
    ) -> Result<MaterialTexture, String> {
        Slot::hashed(name).texture(&self.textures, server, Some(semantic))
    }

    fn constant(&self, name: &str) -> Result<Vec4, String> {
        Slot::Named(name).constant(&self.constants)
    }

    fn hashed_constant(&self, name: &str) -> Result<Vec4, String> {
        Slot::hashed(name).constant(&self.constants)
    }
}

fn reflection(probe: Handle<Image>) -> MaterialTexture {
    (probe, code_sampler(MipmapFilterMode::Linear))
}

fn directional(lightmap: Handle<Image>) -> MaterialTexture {
    (lightmap, code_sampler(MipmapFilterMode::Nearest))
}

pub(crate) fn code_sampler(mipmap_filter: MipmapFilterMode) -> SamplerDescriptor<'static> {
    SamplerDescriptor {
        address_mode_u: AddressMode::ClampToEdge,
        address_mode_v: AddressMode::ClampToEdge,
        address_mode_w: AddressMode::Repeat,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter,
        lod_min_clamp: 0.0,
        lod_max_clamp: f32::MAX,
        compare: None,
        anisotropy_clamp: 1,
        ..default()
    }
}

pub(crate) fn image(server: &AssetServer, name: &str) -> Handle<Image> {
    // Asset labels would misinterpret literal '#' and '?' in image names.
    let path = AssetPath::from(PathBuf::from(format!(
        "images/{}.ktx2",
        name.replace('*', "_")
    )));
    server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.is_srgb = false;
            settings.asset_usage = RenderAssetUsages::RENDER_WORLD;
        })
        .load(path)
}

#[cfg(test)]
mod shadow_tests {
    use super::*;

    #[test]
    fn native_scene_sampler_clamps_in_both_screen_axes() {
        let sampler = code_sampler(MipmapFilterMode::Nearest);
        assert_eq!(sampler.address_mode_u, AddressMode::ClampToEdge);
        assert_eq!(sampler.address_mode_v, AddressMode::ClampToEdge);
        assert_eq!(sampler.min_filter, FilterMode::Linear);
        assert_eq!(sampler.mag_filter, FilterMode::Linear);
        assert_eq!(sampler.mipmap_filter, MipmapFilterMode::Nearest);
    }

    #[test]
    fn only_depth_sampling_opaque_world_draws_move_after_the_snapshot() {
        use crate::rendering::{native::NativeWorldPass, native_map::Program};

        let mut material: MaterialDefinition = serde_json::from_value(serde_json::json!({
            "_type": "material", "_game": "t6", "_version": 1,
            "techniqueSet": "wpc_test", "cameraRegion": "litOpaque", "gameFlags": [],
            "surfaceTypeBits": 0, "sortKey": 0, "stateBitsEntry": [],
            "textures": [], "constants": [], "stateBits": []
        }))
        .unwrap();
        assert!(material.bsp_pass() == NativeWorldPass::Opaque);
        let mut program = Program {
            textures: vec!["resolvedPostSun".into()],
            constants: Vec::new(),
            layout: default(),
        };
        program.layout.depth = true;
        material.source_program = Some(Box::new(program));
        assert!(material.bsp_pass() == NativeWorldPass::RefractiveOpaque);
        assert!(material.world_pass() == NativeWorldPass::Opaque);
        material.camera_region = "litTrans".into();
        assert!(material.bsp_pass() == NativeWorldPass::Translucent);
    }

    #[test]
    fn only_the_shadow_pass_owns_a_camera_invisible_caster() {
        let mut material: MaterialDefinition = serde_json::from_value(serde_json::json!({
            "_type": "material", "_game": "t6", "_version": 1,
            "techniqueSet": "wpc_shadowcaster_wj6w5j60",
            "cameraRegion": "none", "gameFlags": ["CASTS_SHADOW"],
            "surfaceTypeBits": 0, "sortKey": 0, "stateBitsEntry": [-1, 0],
            "textures": [], "constants": [],
            "stateBits": [{
                "srcBlendRgb": "one", "dstBlendRgb": "zero", "blendOpRgb": "disabled",
                "alphaTest": "disabled", "cullFace": "back",
                "srcBlendAlpha": "one", "dstBlendAlpha": "zero", "blendOpAlpha": "disabled",
                "colorWriteRgb": false, "colorWriteAlpha": false, "polymodeLine": false,
                "depthWrite": true, "depthTest": "less_equal", "polygonOffset": "offsetShadowmap"
            }]
        }))
        .unwrap();
        assert!(material.world_shadow_only());
        material.state_bits[0].alpha_test = "ge128".into();
        assert!(!material.world_shadow_only());
        material.technique_set = "wpc_unlit_alphatest_77419488".into();
        assert!(material.world_shadow_only());
        material.state_bits[0].alpha_test = "disabled".into();
        assert!(!material.world_shadow_only());
        material.state_bits[0].alpha_test = "ge128".into();
        material.camera_region = "opaque".into();
        assert!(!material.world_shadow_only());
        material.camera_region = "none".into();
        material.state_bits_entry[1] = -1;
        assert!(!material.world_shadow_only());
    }
}
