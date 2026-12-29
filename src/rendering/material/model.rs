//! Material family selection and original T6 inputs for model surfaces.
use super::{MaterialDefinition, NativeWorldState, Slot, reflection};
use crate::rendering::native_model::*;
use bevy::prelude::*;

type ModelResult = Result<(NativeModelMaterial, NativeWorldState), String>;

impl MaterialDefinition {
    pub(crate) fn model(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        self.bind_model(server, probe)
            .map_err(|error| format!("Material {}: {error}", self.path.display()))
    }

    fn bind_model(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        use NativeModelUnlitProgram::*;
        let family = self.technique_set();
        if let Some(program) = self.source_program.as_deref() {
            let (material, state) = self.map_material(program, server, None, probe, true)?;
            return Ok((NativeModelMaterial::Map(material), state));
        }
        if let Some(program) = NativeEffectModelProgram::from_family(family) {
            return self.effect_model(server, probe, program);
        }
        match family {
            "mc_sw4_3d_viewmodel_unlit_60466j88" => self.unlit_model(server, ViewmodelAdd),
            "mc_sw4_3d_viewmodel_unlit_8216051u" => self.unlit_model(server, ViewmodelSqrtAlpha),
            "mc_sw4_3d_viewmodel_unlit_alpha_85z6j5w5" => self.unlit_model(server, ViewmodelAlpha),
            "mc_sw4_3d_viewmodel_unlit_j299w86e" => self.unlit_model(server, ViewmodelOpaque),
            "mc_unlit_replace_3j970129" => self.unlit_model(server, Replace),
            "mc_unlit_multiply_97923qz1" => self.unlit_model(server, Multiply),
            "mc_unlit_blend_588ewzff" => self.unlit_model(server, Blend),
            "mc_unlit_add_ww82zw88" => self.unlit_model(server, Add),
            "mc_sw4_3d_sonar_attachment_lens2_78904485" => self.sonar_lens(server),
            "mc_sw4_3d_reticle_ui3d_q49ew30e" => {
                let glow = self.constant("Glow_Color")?;
                Ok((
                    NativeModelMaterial::Ui3dReticle {
                        noise: self.hashed_texture(server, "Detail_Map", "colorMap")?,
                        constants: NativeReticleConstants {
                            source: [
                                Vec4::new(
                                    glow.x,
                                    glow.y,
                                    glow.z,
                                    self.hashed_constant("Emissive_Amount")?.x,
                                ),
                                Vec4::new(
                                    self.constant("Noise_Scale")?.x,
                                    self.hashed_constant("Glow_Falloff")?.x,
                                    self.hashed_constant("Color_Map_Noise")?.x,
                                    0.,
                                ),
                                self.hashed_constant("Reticle_Color")?,
                                self.hashed_constant("Reticle_Alt_Color")?,
                                self.hashed_constant("Glow_Alt_Color")?,
                            ],
                        },
                    },
                    self.state_bits_for(3, "disabled")?,
                ))
            }
            "mc_sw4_3d_reticle_dynamic_9820jqfj"
            | "mc_sw4_3d_reticle_dynamic_2colors_5f888f0w"
            | "mc_sw4_3d_reticle_static_35866wj0" => self.reticle(server),
            "mc_sw4_3d_optic_lens_4w47028j" => Ok((
                NativeModelMaterial::OpticLens {
                    textures: [
                        self.hashed_texture(server, "Normal_Map", "normalMap")?,
                        self.hashed_texture(server, "Color_Map", "colorMap")?,
                        self.hashed_texture(server, "Specular_Color_Map", "specularMap")?,
                        self.hashed_texture(server, "Specular_Gloss_Map", "colorMap")?,
                    ],
                    probe: reflection(probe),
                    controls: Vec4::new(
                        self.hashed_constant("Specular_Amount")?.x,
                        self.hashed_constant("Reflection_Amount")?.x,
                        self.hashed_constant("Specular_Decay_Threshold")?.x,
                        0.,
                    ),
                },
                self.world_state("gt0")?,
            )),
            "mc_sw4_3d_unlit_1layer_nofog_91f00f80" => {
                let scale = self.constant("Layer1Scale")?;
                let offset = self.constant("Layer1Offset")?;
                let scroll = self.constant("Layer1Scroll")?;
                let origin = self.constant("Layer1Origin")?;
                let rotation = self.constant("Layer1Rotation")?;
                Ok((
                    NativeModelMaterial::SingleLayer {
                        layer: self.texture(server, "Layer1Map", "colorMap")?,
                        probe: reflection(probe),
                        constants: NativeModelSingleLayerConstants {
                            source: [
                                Vec4::new(scale.x, scale.y, offset.x, offset.y),
                                Vec4::new(
                                    scroll.x,
                                    scroll.y,
                                    self.constant("Layer1Alpha")?.x,
                                    self.constant("hdrAmount")?.x,
                                ),
                                Vec4::new(rotation.x, rotation.y, origin.x, origin.y),
                                Vec4::new(
                                    self.constant("Layer1Depth")?.x,
                                    self.hashed_constant("Gloss_Amount")?.x,
                                    self.hashed_constant("Reflection_Amount")?.x,
                                    0.,
                                ),
                            ],
                        },
                    },
                    self.world_state("gt0")?,
                ))
            }
            "mc_sw4_3d_player_icon_jef08712" => {
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let normal_map = self.texture(server, "NormalDetailMap", "normalMap")?;
                let specular_map = self.hashed_texture(server, "Specular_Map", "specularMap")?;
                Ok((
                    NativeModelMaterial::TransparentPhong {
                        player_icon: true,
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        specular_map,
                        controls: Vec4::new(
                            self.constant("ReflectionAmount")?.x,
                            self.hashed_constant("Specular_Amount")?.x,
                            self.hashed_constant("Detail_Normal_Tile")?.x,
                            0.,
                        ),
                    },
                    self.world_state("gt0")?,
                ))
            }
            "mc_sw4_3d_phong_simple_emissive_flicker_9j5f25q3" => {
                let color_map = self.hashed_texture(server, "DiffuseAndGloss", "colorMap")?;
                let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
                let flicker_map = self.hashed_texture(server, "FlickerMap", "colorMap")?;
                let emissive_map = self.hashed_texture(server, "EmissiveMap", "colorMap")?;
                Ok((
                    NativeModelMaterial::Flicker {
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        flicker_map,
                        emissive_map,
                        constants: NativeFlickerConstants {
                            controls: Vec4::new(
                                self.constant("hdrAmount")?.x,
                                self.constant("FlickerSpeed")?.x,
                                self.constant("FlickerMin")?.x,
                                self.constant("FlickerMax")?.x,
                            ),
                            map_column: Vec4::new(
                                self.hashed_constant("FlickerMapCol")?.x,
                                0.,
                                0.,
                                0.,
                            ),
                        },
                    },
                    self.lit_state()?,
                ))
            }
            "mc_sw4_3d_clan_tag_fq631zzu" => {
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let normal_map = self.texture(server, "normalMap", "normalMap")?;
                let detail_map = self.texture(server, "NormalDetailMap", "normalMap")?;
                let size = self.constant("Char_Size")?;
                let constants = NativeClanTagConstants {
                    controls: Vec4::new(
                        self.constant("ReflectionAmount")?.x,
                        self.hashed_constant("Detail_Normal_Tile")?.x,
                        self.hashed_constant("Specular_Amount")?.x,
                        self.constant("Row_Chars_")?.x,
                    ),
                    atlas: Vec4::new(
                        size.x,
                        size.y,
                        self.constant("DDXScale")?.x,
                        self.constant("DDYScale")?.x,
                    ),
                    characters: Vec4::ZERO,
                };
                Ok((
                    NativeModelMaterial::ClanTag {
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        detail_map,
                        constants,
                    },
                    self.world_state("gt0")?,
                ))
            }
            "mc_sw4_3d_model_unlit_cheap_zombie_eyes_jq3e7eqw" => {
                if self.camera_region != "emissiveOpaque" {
                    return Err(format!(
                        "Zombie eyes require original emissiveOpaque, got {}",
                        self.camera_region
                    ));
                }
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                Ok((
                    NativeModelMaterial::ZombieEyes(color_map),
                    self.state_bits_for(3, "disabled")?,
                ))
            }
            "mc_sw4_3d_cod7_tile_blend_spec_8w40z341"
            | "mlv_sw4_3d_cod7_tile_blend_spec_w8wezqe6"
            | "mc_sw4_3d_cod7_tile_blend_q2q2zej6"
            | "mlv_sw4_3d_cod7_tile_blend_26zq1w22" => self.tile_blend(server, probe),
            "mc_sw4_3d_weapon_camo_7q56e02q" => self.metal_camo(server, probe),
            "mc_sw4_3d_unlit_3layer_normal_script_q0zez5ju"
            | "mc_sw4_3d_wpn_zmb_staff_3layer_94jz2ff5"
            | "mc_sw4_3d_weapon_camo_3layer_w1w78372"
            | "mlv_sw4_3d_unlit_3layer_normal_script_766fz50u"
            | "mc_sw4_3d_unlit_3layer_nofog_falloff_5z943qe4"
            | "mc_sw4_3d_unlit_3layer_nofog_falloff_w840w777"
            | "mc_sw4_3d_unlit_3layer_nofog_falloff_5z909874"
            | "mc_sw4_3d_unlit_3layer_nofog_qw71w785"
            | "mlv_sw4_3d_unlit_3layer_nofog_falloff_fjz6ze0u"
            | "mc_sw4_3d_unlit_3layer_nofog_falloff_zfeather_wq4jwzz6"
            | "mlv_sw4_3d_unlit_3layer_nofog_falloff_zfeather_z0zw1090" => {
                self.three_layer_model(server, probe)
            }
            "mc_unlitdecalblend_multiply_34w7q3jw" | "mc_unlitdecalblend_add_fzw1z66f" => {
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let base = color_map;
                Ok((
                    if family == "mc_unlitdecalblend_add_fzw1z66f" {
                        NativeModelMaterial::DecalAdd(base)
                    } else {
                        NativeModelMaterial::DecalMultiply(base)
                    },
                    self.state_bits_for(3, "disabled")?,
                ))
            }
            "mc_lit_sm_r0c0d0n0_33ffej1u" | "mlv_lit_sm_r0c0d0n0_w65788j0" => {
                let state = self.lit_state()?;
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let normal_map = self.texture(server, "normalMap", "normalMap")?;
                let detail_map = self.texture(server, "detailMap", "normalMap")?;
                Ok((
                    NativeModelMaterial::DetailDiffuse {
                        base: NativeModelDiffuseTextures {
                            color_map,
                            normal_map,
                        },
                        detail_map,
                        detail_scale: self.constant("detailScale")?,
                        vertex_lit: family.starts_with("mlv_"),
                    },
                    state,
                ))
            }
            "mc_sw4_3d_unlit_4layer_nofog_eee768jw"
            | "mlv_sw4_3d_unlit_4layer_nofog_2j0ezz67"
            | "mc_sw4_3d_unlit_4layer_jw0z1973" => self.four_layer_model(server, probe),
            "mc_sw4_3d_viewmodel_transparent_z9z0z75f" => {
                let color_map = self.hashed_texture(server, "Color_Map", "colorMap")?;
                let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
                let specular_map = self.texture(server, "SpecularAndGloss", "specularMap")?;
                Ok((
                    NativeModelMaterial::TransparentPhong {
                        player_icon: false,
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        specular_map,
                        controls: Vec4::new(
                            self.hashed_constant("Reflection_Amount")?.x,
                            self.hashed_constant("Specular_Amount")?.x,
                            1.,
                            0.,
                        ),
                    },
                    self.world_state("gt0")?,
                ))
            }
            "mc_sw4_3d_char_cloth_reveal2_9z738w66" | "mc_sw4_3d_char_cloth_reveal2_727ej010" => {
                self.cloth_reveal(server, probe)
            }
            "mc_objective_z4q1qe94" => {
                if self.camera_region != "emissiveOpaque" {
                    return Err("Objective requires original emissiveOpaque region".into());
                }
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let mut source = [Vec4::ZERO; 5];
                source[0] = self.constant("colorObjMin")?;
                source[1] = self.constant("colorObjMax")?;
                source[2] = Vec4::new(
                    self.constant("colorObjMinBaseBlend")?.x,
                    self.constant("colorObjMaxBaseBlend")?.x,
                    0.,
                    0.,
                );
                Ok((
                    NativeModelMaterial::Objective {
                        base: color_map,
                        constants: NativeSourceCharacterConstants { source },
                    },
                    self.state_bits_for(2, "disabled")?,
                ))
            }
            "mc_projecteddecal_27zq5445" => {
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                Ok((
                    NativeModelMaterial::ProjectedDecal(color_map),
                    self.world_state("gt0")?,
                ))
            }
            "mc_sw4_3d_char_eye_cornea_2eww29wu" => {
                let mut source = [Vec4::ZERO; 5];
                source[0] = self
                    .hashed_constant("Fill_Direction")?
                    .truncate()
                    .extend(self.hashed_constant("Hightlight_1_Size")?.x);
                source[1] = Vec4::new(
                    self.hashed_constant("Highlight_1_Sharpness")?.x,
                    self.hashed_constant("Highlight_1_Brightness")?.x,
                    0.,
                    0.,
                );
                source[2] = self
                    .hashed_constant("Fill_Direction2")?
                    .truncate()
                    .extend(self.hashed_constant("Highlight_2_Size")?.x);
                source[3] = Vec4::new(
                    self.hashed_constant("Highlight_2_Sharpness")?.x,
                    self.hashed_constant("Highlight_2_Brightness")?.x,
                    self.constant("OverallBrightness")?.x,
                    0.,
                );
                Ok((
                    NativeModelMaterial::Cornea {
                        normal: self.hashed_texture(server, "Surface_Normal_Map", "normalMap")?,
                        mask: self.texture(server, "Mask", "colorMap")?,
                        constants: NativeSourceCharacterConstants { source },
                    },
                    self.world_state("gt0")?,
                ))
            }
            "mc_sw4_3d_phong_emissive_fritz_61728967"
            | "mc_sw4_3d_phong_emissive_fritz_76q5wqjw" => self.character_emission(server, probe),
            "mc_sw4_3d_char_skin_emberglow_7q60f126" | "mc_sw4_3d_glass_emissive_jf185j5e" => {
                self.skin(server, probe)
            }
            "mc_sw4_3d_char_hair_287j114q"
            | "mc_sw4_3d_char_skin_j92387z3"
            | "mc_sw4_3d_char_skin_3e77jj31"
            | "mc_sw4_3d_char_cloth_emissive_5ef7226z"
            | "mc_sw4_3d_char_skin_emissive_189j7w84"
            | "mc_sw4_3d_char_cloth_reveal2_emissive_5644z720"
            | "mc_sw4_3d_char_cloth_reveal2_emissive_f88qewf4" => self.character(server, probe),
            "mc_sw4_3d_char_cloth_4z8fq5wu" => {
                let color_map = self.hashed_texture(server, "Diffuse_Map", "colorMap")?;
                let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
                let specular_map = self.texture(server, "SpecularAndGloss", "specularMap")?;
                Ok((
                    NativeModelMaterial::Cloth {
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        specular_map,
                    },
                    self.lit_state()?,
                ))
            }
            "mc_sw4_3d_phong_emissive_alcatraz_90892wq5"
            | "mc_sw4_3d_phong_emissive_q0751958"
            | "mlv_sw4_3d_phong_emissive_alcatraz_w1q1w09e"
            | "mc_sw4_3d_phong_emissive_alcatraz_8q551153"
            | "mc_sw4_3d_emissive_tomb_qww536q2"
            | "mc_sw4_3d_phong_emissive_script_multi_j05zz52w"
            | "mc_sw4_3d_phong_emissive_script_multi_72q2fj2u" => {
                self.phong_emission(server, probe)
            }
            "mc_sw4_3d_zmb_smoke_pillar_cheap_w6w7e738" => self.smoke_pillar(server),
            "mc_lit_sm_flag_t0c0d0n0s0_w75eqzzj" | "mc_lit_sm_flag_b0c0s0_6406ez95" => {
                let detailed = family == "mc_lit_sm_flag_t0c0d0n0s0_w75eqzzj";
                let state = if detailed {
                    self.lit_state_with_alpha("ge128")?
                } else {
                    self.world_state("gt0")?
                };
                let detail = if detailed {
                    let normal_map = self.texture(server, "normalMap", "normalMap")?;
                    let detail_map = self.texture(server, "detailMap", "normalMap")?;
                    Some(NativeModelFlagDetail {
                        normal_map,
                        detail_map,
                        scale: self.constant("detailScale")?,
                    })
                } else {
                    None
                };
                Ok((
                    NativeModelMaterial::Flag {
                        textures: [
                            self.texture(server, "colorMap", "colorMap")?,
                            self.texture(server, "specularMap", "specularMap")?,
                            reflection(probe),
                        ],
                        detail,
                        occlusion_amount: self.constant("occlusionAmount")?,
                        params: self.constant("flagParams")?,
                    },
                    state,
                ))
            }
            "mc_treecanopy_3z378q8f"
            | "mc_treecanopy_sm_68zw237j"
            | "mc_treecanopy_sm_j9ff996z" => {
                let quasi = family == "mc_treecanopy_sm_j9ff996z";
                let state = if quasi {
                    if self.camera_region != "litQuasiOpaque" {
                        return Err("Source blended canopy requires litQuasiOpaque".into());
                    }
                    self.state_bits_for(4, "gt0")?
                } else {
                    self.lit_state_with_alpha("ge128")?
                };
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                Ok((
                    NativeModelMaterial::Canopy {
                        quasi,
                        base: color_map,
                        constants: NativeModelCanopyConstants {
                            lighting: self.constant("treeCanopyLightingParms")?,
                            tint: self.constant("colorTint")?,
                        },
                    },
                    state,
                ))
            }
            "mc_lit_sm_r0c0n0s0o0_3z86zq2z" | "mc_lit_sm_r0c0n0s0o0_909j993q" => {
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let normal_map = self.texture(server, "normalMap", "normalMap")?;
                let specular_map = self.texture(server, "specularMap", "specularMap")?;
                let occlusion_map = self.texture(server, "occlusionMap", "occlusionMap")?;
                let map = self.texture(server, "colorDetailMap", "color10Map")?;
                Ok((
                    NativeModelMaterial::MappedOcclusion {
                        detail: Some(NativeWeaponDetail {
                            map,
                            parameters: Vec4::ZERO,
                            hero_lighting: family == "mc_lit_sm_r0c0n0s0o0_909j993q",
                        }),
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        specular_map,
                        occlusion_map,
                    },
                    self.lit_state()?,
                ))
            }
            "mc_lit_sm_b0c0n0s0o0_jf00fe4q" | "mc_lit_sm_b0c0n0v0_3559e8jj" => {
                let state = self.world_state("gt0")?;
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let normal_map = self.texture(server, "normalMap", "normalMap")?;
                let material = if family == "mc_lit_sm_b0c0n0v0_3559e8jj" {
                    NativeModelMaterial::RevealDiffuse {
                        base: NativeModelDiffuseTextures {
                            color_map,
                            normal_map,
                        },
                        reveal: self.constant("alphaRevealParms")?,
                    }
                } else {
                    let specular_map = self.texture(server, "specularMap", "specularMap")?;
                    let occlusion_map = self.texture(server, "occlusionMap", "occlusionMap")?;
                    NativeModelMaterial::MappedOcclusion {
                        detail: None,
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        specular_map,
                        occlusion_map,
                    }
                };
                Ok((material, state))
            }
            "mc_lit_sm_b0c0n0s0_68f25z0u"
            | "mc_lit_sm_b0c0s0_q94f27qw"
            | "mc_lit_sm_r0c0n0s0_ze50j7jz"
            | "mc_lit_sm_t0c0n0s0_f933q84u"
            | "mc_lit_sm_r0c0n0s0_7j414q0z"
            | "mc_lit_sm_r0c0d0n0s0_qwq4q449"
            | "mc_lit_sm_t0c0d0n0s0_68eww765" => self.source_lit(server, probe),
            "mc_lit_sm_b0c0_fw0jf955"
            | "mlv_lit_sm_b0c0_50077370"
            | "mc_lit_sm_b0c0n0_67fqj7jf"
            | "mlv_lit_sm_b0c0n0_322zqw73" => {
                let state = self.world_state("gt0")?;
                let vertex_lit = family.starts_with("mlv_");
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let material = if matches!(
                    family,
                    "mc_lit_sm_b0c0_fw0jf955" | "mlv_lit_sm_b0c0_50077370"
                ) {
                    NativeModelMaterial::GeometricDiffuse {
                        base: color_map,
                        program: GeometricProgram::Blended(vertex_lit),
                    }
                } else {
                    let normal_map = self.texture(server, "normalMap", "normalMap")?;
                    NativeModelMaterial::BlendedDiffuse(
                        NativeModelDiffuseTextures {
                            color_map,
                            normal_map,
                        },
                        vertex_lit,
                    )
                };
                Ok((material, state))
            }
            "mc_lit_sm_r0c0s0_986ezzjq"
            | "mc_lit_sm_b0c0s0_805w75j2"
            | "mlv_lit_sm_b0c0s0_41731e52" => {
                let transparent = family != "mc_lit_sm_r0c0s0_986ezzjq";
                let state = if transparent {
                    self.world_state("gt0")?
                } else {
                    self.lit_state()?
                };
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let specular_map = self.texture(server, "specularMap", "specularMap")?;
                Ok((
                    NativeModelMaterial::GeometricSpecular {
                        base: color_map,
                        specular_map,
                        reflection_probe: reflection(probe),
                        occlusion_amount: self.constant("occlusionAmount")?,
                        vertex_lit: family.starts_with("mlv_"),
                        transparent,
                    },
                    state,
                ))
            }
            "mc_lit_sm_b0c0n0s0_91j5z9q9" | "mc_lit_sm_b0c0n0s0_21fz2e61" => {
                let state = self.world_state("gt0")?;
                let color_map = self.texture(server, "colorMap", "colorMap")?;
                let normal_map = self.texture(server, "normalMap", "normalMap")?;
                let specular_map = self.texture(server, "specularMap", "specularMap")?;
                Ok((
                    NativeModelMaterial::NormalSpecular {
                        program: NormalSpecularProgram::Blended {
                            unattenuated_reflection: family == "mc_lit_sm_b0c0n0s0_21fz2e61",
                        },
                        base: NativeModelTextures {
                            color_map,
                            normal_map,
                            reflection_probe: reflection(probe),
                        },
                        specular_map,
                        occlusion_amount: self.constant("occlusionAmount")?,
                    },
                    state,
                ))
            }
            _ => self.basic_lit_model(server, probe),
        }
    }

    fn unlit_model(&self, server: &AssetServer, program: NativeModelUnlitProgram) -> ModelResult {
        use NativeModelUnlitProgram::*;
        let alpha = match program {
            ViewmodelSqrtAlpha | ViewmodelAlpha | Blend => "gt0",
            _ => "disabled",
        };
        let (base, scale_rgb) = match program {
            ViewmodelAdd | ViewmodelSqrtAlpha | ViewmodelAlpha | ViewmodelOpaque => (
                self.hashed_texture(server, "Color_Map", "colorMap")?,
                self.hashed_constant("Emissive_Amount")?,
            ),
            Replace | Multiply | Blend | Add => (
                self.texture(server, "colorMap", "colorMap")?,
                if program == Multiply {
                    Vec4::ZERO
                } else {
                    self.constant("scaleRGB")?
                },
            ),
        };
        Ok((
            NativeModelMaterial::Unlit {
                base,
                program,
                scale_rgb,
            },
            self.state_bits_for(3, alpha)?,
        ))
    }

    fn basic_lit_model(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        use NativeModelMaterial::*;
        let family = self.technique_set();
        let vertex_lit = family.starts_with("mlv_");
        let color = || self.texture(server, "colorMap", "colorMap");
        let diffuse = || -> Result<_, String> {
            Ok(NativeModelDiffuseTextures {
                color_map: color()?,
                normal_map: self.texture(server, "normalMap", "normalMap")?,
            })
        };
        let base = || -> Result<_, String> {
            let NativeModelDiffuseTextures {
                color_map,
                normal_map,
            } = diffuse()?;
            Ok(NativeModelTextures {
                color_map,
                normal_map,
                reflection_probe: reflection(probe),
            })
        };
        let geometric = |program| -> Result<_, String> {
            Ok(GeometricDiffuse {
                base: color()?,
                program,
            })
        };
        let material = match family {
            "mc_lit_sm_r0c0_77e21qq8" => geometric(GeometricProgram::Diffuse)?,
            "mlv_lit_sm_r0c0_j60qqj0e" => geometric(GeometricProgram::VertexLit)?,
            "mc_lit_sm_t0c0_90wz6fe2" => geometric(GeometricProgram::AlphaTest)?,
            "mc_lit_sm_r0c0_5137qq99" | "mlv_lit_sm_r0c0_475q06w3" => {
                geometric(GeometricProgram::VertexOcclusion(vertex_lit))?
            }
            "mc_lit_sm_r0c0n0_2z223015" | "mlv_lit_sm_r0c0n0_3qf192ew" => {
                Diffuse(diffuse()?, vertex_lit)
            }
            "mc_lit_sm_t0c0n0_9qf6e4qj" => AlphaDiffuse(diffuse()?),
            "mc_lit_sm_r0c0n0x0_q361191u" => ImplicitSpecular(base()?),
            "mlv_lit_sm_r0c0n0x0_619829wj" => VertexLitSpecular(base()?),
            "mc_lit_sm_r0c0n0x0_53144qq1" | "mlv_lit_sm_r0c0n0x0_8f47740f" => {
                VertexOcclusion(base()?, vertex_lit)
            }
            "mc_lit_sm_t0c0n0s0_47jq982j" | "mlv_lit_sm_t0c0n0s0_9jfj95q5" => AlphaSpecular {
                vertex_lit,
                base: base()?,
                specular_map: self.texture(server, "specularMap", "specularMap")?,
                occlusion_amount: self.constant("occlusionAmount")?,
            },
            "mc_lit_sm_r0c0n0s0_zqq1fze7"
            | "mc_lit_sm_r0c0n0s0_4w3wqfe5"
            | "mlv_lit_sm_r0c0n0s0_wqqj839w" => NormalSpecular {
                program: if family == "mc_lit_sm_r0c0n0s0_4w3wqfe5" {
                    NormalSpecularProgram::Scrolling
                } else if vertex_lit {
                    NormalSpecularProgram::VertexLit
                } else {
                    NormalSpecularProgram::Grid
                },
                base: base()?,
                specular_map: self.texture(server, "specularMap", "specularMap")?,
                occlusion_amount: self.constant("occlusionAmount")?,
            },
            _ => return Err(format!("Port original model LIT techniqueSet {family}")),
        };
        // Cutouts can use a later camera region with the opaque pass's depth writes.
        let alpha_test = match material {
            GeometricDiffuse {
                program: GeometricProgram::AlphaTest,
                ..
            }
            | AlphaDiffuse(_)
            | AlphaSpecular { .. } => "ge128",
            _ => "disabled",
        };
        Ok((material, self.world_state(alpha_test)?))
    }

    fn sonar_lens(&self, server: &AssetServer) -> ModelResult {
        let scatter = self.constant("ScatterSize")?;
        let enemies = self.constant("EnemiesColor")?;
        let background = self.constant("BackgroundColor")?;
        let edge = self.constant("EdgeColor")?;
        Ok((
            NativeModelMaterial::Sonar {
                textures: [
                    Slot::Hashed("StaticNoiseMap", 1231620122).texture(
                        &self.textures,
                        server,
                        Some("colorMap"),
                    )?,
                    self.texture(server, "Lookup", "colorMap")?,
                ],
                constants: NativeSonarConstants {
                    source: [
                        Vec4::new(
                            self.constant("ScatterAmount")?.x,
                            scatter.x,
                            scatter.y,
                            self.constant("MinDepth")?.x,
                        ),
                        Vec4::new(
                            self.constant("MaxDepth")?.x,
                            enemies.x,
                            enemies.y,
                            enemies.z,
                        ),
                        Vec4::new(
                            self.constant("MaxPulseDepth")?.x,
                            self.constant("SceneNoise")?.x,
                            self.constant("LineNoise")?.x,
                            self.constant("hdrAmount")?.x,
                        ),
                        Vec4::new(
                            background.x,
                            background.y,
                            background.z,
                            self.constant("BackgroundNoise")?.x,
                        ),
                        Vec4::new(
                            self.constant("PulseInterval")?.x,
                            self.constant("PulseTime")?.x,
                            self.constant("EdgeSize")?.x,
                            self.constant("EdgeIntensity")?.x,
                        ),
                        Vec4::new(
                            self.constant("EdgeMinDist")?.x,
                            self.constant("EdgeMaxDist")?.x,
                            self.hashed_constant("Player_Color_Multiplier")?.x,
                            self.hashed_constant("Pulse_Lookup_Scale")?.x,
                        ),
                        Vec4::new(
                            self.hashed_constant("Player_Lookup_Scale")?.x,
                            self.hashed_constant("Outline_Lookup_Scale")?.x,
                            self.hashed_constant("Min_Player_Intensity")?.x,
                            0.,
                        ),
                        self.constant("PulseColor")?,
                        Vec4::new(
                            edge.x,
                            edge.y,
                            edge.z,
                            self.hashed_constant("Edge_Color_Multiplier")?.x,
                        ),
                        Vec4::new(
                            self.hashed_constant("Pulse_Color_Multiplier")?.x,
                            0.,
                            0.,
                            0.,
                        ),
                    ],
                },
            },
            self.state_bits_for(3, "disabled")?,
        ))
    }

    fn reticle(&self, server: &AssetServer) -> ModelResult {
        let family = self.technique_set();

        let two = family == "mc_sw4_3d_reticle_dynamic_2colors_5f888f0w";
        let glow = self.constant("Glow_Color")?;
        let reticle = self.hashed_constant("Reticle_Color")?;
        Ok((
            NativeModelMaterial::Reticle {
                program: if two {
                    NativeReticleProgram::DynamicTwoColor
                } else if family == "mc_sw4_3d_reticle_static_35866wj0" {
                    NativeReticleProgram::Static
                } else {
                    NativeReticleProgram::Dynamic
                },
                textures: [
                    self.hashed_texture(server, "Detail_Map", "colorMap")?,
                    self.hashed_texture(server, "Color_Map", "colorMap")?,
                ],
                constants: NativeReticleConstants {
                    source: [
                        Vec4::new(
                            glow.x,
                            glow.y,
                            glow.z,
                            self.hashed_constant("Emissive_Amount")?.x,
                        ),
                        Vec4::new(
                            self.constant("Noise_Scale")?.x,
                            self.hashed_constant("Color_Map_Scale")?.x,
                            self.hashed_constant("Glow_Falloff")?.x,
                            self.hashed_constant("Color_Map_Noise")?.x,
                        ),
                        Vec4::new(
                            self.constant("Background")?.x,
                            reticle.x,
                            reticle.y,
                            reticle.z,
                        ),
                        if two {
                            self.hashed_constant("Reticle_Alt_Color")?
                        } else {
                            Vec4::ZERO
                        },
                        if two {
                            self.hashed_constant("Glow_Alt_Color")?
                        } else {
                            Vec4::ZERO
                        },
                    ],
                },
            },
            self.state_bits_for(3, "disabled")?,
        ))
    }

    fn tile_blend(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let state = self.lit_state()?;
        let textures = [
            self.hashed_texture(server, "Macro_AO_Mix_Map", "colorMap")?,
            self.hashed_texture(server, "Macro_NormalMap", "normalMap")?,
            self.hashed_texture(server, "Micro_1_NormalMap", "normalMap")?,
            self.hashed_texture(server, "Micro_2_NormalMap", "normalMap")?,
            self.hashed_texture(server, "Micro_1_ColorMap", "colorMap")?,
            self.hashed_texture(server, "Micro_2_ColorMap", "colorMap")?,
        ];
        let specular = if family.contains("tile_blend_spec_") {
            Some(NativeModelTileSpecular {
                layers: [
                    self.hashed_texture(server, "Micro1SpecularAndGloss", "specularMap")?,
                    self.hashed_texture(server, "Micro2SpecularAndGloss", "specularMap")?,
                ],
                probe: reflection(probe),
            })
        } else {
            None
        };
        let scale1 = self.hashed_constant("Micro_1_Scale")?;
        let scale2 = self.hashed_constant("Micro_2_Scale")?;
        let constants = NativeModelTileConstants {
            scales: Vec4::new(scale1.x, scale1.y, scale2.x, scale2.y),
            heights_ao: Vec4::new(
                self.hashed_constant("Micro_1_Height")?.x,
                self.hashed_constant("Macro_Height")?.x,
                self.hashed_constant("AO_Diffuse_Adj")?.x,
                self.hashed_constant("Micro_2_Height")?.x,
            ),
            reflection: if specular.is_some() {
                self.hashed_constant("reflection_amount")?
            } else {
                Vec4::ZERO
            },
        };
        Ok((
            NativeModelMaterial::TileBlend {
                textures,
                specular,
                constants,
                vertex_lit: family.starts_with("mlv_"),
            },
            state,
        ))
    }

    fn metal_camo(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let normal_map = Slot::Hashed("CamoNormalMap", 132570893).texture(
            &self.textures,
            server,
            Some("normalMap"),
        )?;
        let layer1_map = self.texture(server, "colorMap", "colorMap")?;
        let layer2_map = self.texture(server, "SpecularAndGloss", "colorMap")?;
        let layer3_map = Slot::Hashed("WeaponSpecularMap", 199096721).texture(
            &self.textures,
            server,
            Some("color2Map"),
        )?;
        let weapon_normal_map = Slot::Hashed("WeaponNormalMap", 1002983661).texture(
            &self.textures,
            server,
            Some("color1Map"),
        )?;
        let mut source = [Vec4::ZERO; 11];
        source[0].x = self.constant("ReflectionAmount")?.x;
        source[0].y = self.constant("SpecularAmount")?.x;
        source[10] = Vec4::ONE;
        Ok((
            NativeModelMaterial::Camo3Layer {
                textures: NativeModelThreeLayerTextures {
                    normal_map,
                    layer1_map,
                    layer2_map,
                    layer3_map,
                    reflection_probe: reflection(probe),
                },
                constants: NativeModelParallaxConstants { source },
                weapon_normal_map,
                weapon_param6: Vec4::ZERO,
                metal: true,
            },
            self.lit_state()?,
        ))
    }

    fn three_layer_model(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let staff = family == "mc_sw4_3d_wpn_zmb_staff_3layer_94jz2ff5";
        let camo = family == "mc_sw4_3d_weapon_camo_3layer_w1w78372";
        let no_falloff = family == "mc_sw4_3d_unlit_3layer_nofog_qw71w785";
        let falloff = family.contains("_nofog_falloff_");
        let feather = family.contains("_zfeather_");
        let alpha_falloff = family == "mc_sw4_3d_unlit_3layer_nofog_falloff_5z909874";
        let coverage =
            (falloff || no_falloff) && family != "mc_sw4_3d_unlit_3layer_nofog_falloff_5z943qe4";
        let state = if feather {
            if self.camera_region != "emissiveTrans" {
                return Err(format!(
                    "Plinth glow requires source emissiveTrans, got {}",
                    self.camera_region
                ));
            }
            self.state_bits_for(3, "disabled")?
        } else if alpha_falloff || no_falloff {
            self.world_state("gt0")?
        } else {
            self.world_state("disabled")?
        };
        let layer3_alpha = if coverage {
            self.constant("Layer3Alpha")?
        } else {
            Vec4::ZERO
        };
        let layer1_scale = self.constant("Layer1Scale")?;
        let layer1_offset = self.constant("Layer1Offset")?;
        let layer1_scroll = self.constant("Layer1Scroll")?;
        let layer2_scale = self.constant("Layer2Scale")?;
        let layer2_scroll = self.constant("Layer2Scroll")?;
        let layer2_offset = self.constant("Layer2Offset")?;
        let layer3_scale = self.constant("Layer3Scale")?;
        let layer3_offset = self.constant("Layer3Offset")?;
        let layer3_scroll = self.constant("Layer3Scroll")?;
        let layer1_alpha = self.constant("Layer1Alpha")?;
        let layer2_alpha = self.constant("Layer2Alpha")?;
        let layer1_rotation = self.constant("Layer1Rotation")?;
        let layer2_rotation = self.constant("Layer2Rotation")?;
        let layer3_rotation = self.constant("Layer3Rotation")?;
        let layer3_origin = self.constant("Layer3Origin")?;
        let layer2_origin = self.constant("Layer2Origin")?;
        let layer1_origin = self.constant("Layer1Origin")?;
        let layer1_depth = self.constant("Layer1Depth")?;
        let layer2_depth = self.constant("Layer2Depth")?;
        let layer3_depth = self.constant("Layer3Depth")?;
        let gloss_amount = if feather {
            Vec4::ZERO
        } else {
            self.hashed_constant("Gloss_Amount")?
        };
        let hdr_amount = if staff || camo {
            self.hashed_constant("Emissive_Amount_Off")?
        } else {
            self.constant("hdrAmount")?
        };
        let reflection_amount = if feather {
            Vec4::ZERO
        } else {
            self.hashed_constant("Reflection_Amount")?
        };
        let last = if feather {
            Vec4::new(self.constant("FadeFactor")?.x, 0., 0., 0.)
        } else if no_falloff {
            Vec4::ZERO
        } else if falloff {
            Vec4::new(
                self.constant("FalloffPower")?.x,
                self.constant("FalloffBoost")?.x,
                0.,
                0.,
            )
        } else {
            let warp = self.constant("WarpScale")?;
            Vec4::new(
                warp.x,
                warp.y,
                self.constant("NormalHeight")?.x,
                if staff {
                    self.hashed_constant("Charge_Level")?.x
                } else {
                    0.
                },
            )
        };
        let constants = NativeModelParallaxConstants {
            source: [
                Vec4::new(
                    layer1_scale.x,
                    layer1_scale.y,
                    layer1_offset.x,
                    layer1_offset.y,
                ),
                Vec4::new(
                    layer1_scroll.x,
                    layer1_scroll.y,
                    layer2_scale.x,
                    layer2_scale.y,
                ),
                Vec4::new(
                    layer2_scroll.x,
                    layer2_scroll.y,
                    layer2_offset.x,
                    layer2_offset.y,
                ),
                Vec4::new(
                    layer3_scale.x,
                    layer3_scale.y,
                    layer3_offset.x,
                    layer3_offset.y,
                ),
                Vec4::new(
                    layer3_scroll.x,
                    layer3_scroll.y,
                    layer1_alpha.x,
                    layer2_alpha.x,
                ),
                Vec4::new(layer3_alpha.x, layer1_rotation.x, layer1_rotation.y, 0.),
                Vec4::new(
                    layer2_rotation.x,
                    layer2_rotation.y,
                    layer3_rotation.x,
                    layer3_rotation.y,
                ),
                Vec4::new(
                    layer3_origin.x,
                    layer3_origin.y,
                    layer2_origin.x,
                    layer2_origin.y,
                ),
                Vec4::new(
                    layer1_origin.x,
                    layer1_origin.y,
                    layer1_depth.x,
                    layer2_depth.x,
                ),
                if feather {
                    Vec4::new(
                        layer3_depth.x,
                        hdr_amount.x,
                        self.constant("FalloffPower")?.x,
                        self.constant("FalloffBoost")?.x,
                    )
                } else {
                    Vec4::new(
                        layer3_depth.x,
                        gloss_amount.x,
                        hdr_amount.x,
                        reflection_amount.x,
                    )
                },
                last,
            ],
        };
        if feather {
            return Ok((
                NativeModelMaterial::Feather3Layer {
                    layers: [
                        self.texture(server, "Layer1Map", "colorMap")?,
                        self.texture(server, "Layer2Map", "colorMap")?,
                        self.texture(server, "Layer3Map", "colorMap")?,
                    ],
                    constants,
                },
                state,
            ));
        }
        if falloff || no_falloff {
            return Ok((
                NativeModelMaterial::Unlit3Layer {
                    layers: [
                        self.texture(server, "Layer1Map", "colorMap")?,
                        self.texture(server, "Layer2Map", "colorMap")?,
                        self.texture(server, "Layer3Map", "colorMap")?,
                    ],
                    probe: reflection(probe),
                    constants,
                    vertex_lit: family.starts_with("mlv_"),
                    program: if no_falloff {
                        Unlit3LayerProgram::AlphaNoFalloff
                    } else if alpha_falloff {
                        Unlit3LayerProgram::Alpha
                    } else if coverage {
                        Unlit3LayerProgram::Coverage
                    } else {
                        Unlit3LayerProgram::Opaque
                    },
                },
                state,
            ));
        }
        if staff {
            let normal_map = self.texture(server, "normalMap", "normalMap")?;
            let layer1_map = self.texture(server, "Layer1Map", "colorMap")?;
            let layer2_map = self.texture(server, "Layer2Map", "colorMap")?;
            let layer3_map = self.hashed_texture(server, "Layer3MapOn", "colorMap")?;
            let off = self.hashed_texture(server, "Layer3Map_Off", "colorMap")?;
            return Ok((
                NativeModelMaterial::Staff3Layer {
                    textures: NativeModelThreeLayerTextures {
                        normal_map,
                        layer1_map,
                        layer2_map,
                        layer3_map,
                        reflection_probe: reflection(probe),
                    },
                    off,
                    constants,
                    emission_on: self.hashed_constant("Emissive_Amount_On")?,
                },
                state,
            ));
        }
        let normal_map = self.texture(server, "normalMap", "normalMap")?;
        let layer1_map = self.texture(server, "Layer1Map", "colorMap")?;
        let layer2_map = self.texture(server, "Layer2Map", "colorMap")?;
        let layer3_map = if camo {
            self.hashed_texture(server, "Layer3Map_Off", "colorMap")?
        } else {
            self.texture(server, "Layer3Map", "colorMap")?
        };
        let textures = NativeModelThreeLayerTextures {
            normal_map,
            layer1_map,
            layer2_map,
            layer3_map,
            reflection_probe: reflection(probe),
        };
        let material = if camo {
            let weapon_normal_map = Slot::Hashed("WeaponNormalMap", 1002983661).texture(
                &self.textures,
                server,
                Some("color1Map"),
            )?;
            NativeModelMaterial::Camo3Layer {
                textures,
                constants,
                weapon_normal_map,
                weapon_param6: Vec4::ZERO,
                metal: false,
            }
        } else {
            NativeModelMaterial::Crystal3Layer {
                vertex_lit: family.starts_with("mlv_"),
                constants,
                textures,
            }
        };
        Ok((material, state))
    }

    fn four_layer_model(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let fog = family == "mc_sw4_3d_unlit_4layer_jw0z1973";
        let state = self.world_state("disabled")?;
        let layer1_scale = self.constant("Layer1Scale")?;
        let layer1_offset = self.constant("Layer1Offset")?;
        let layer1_scroll = self.constant("Layer1Scroll")?;
        let layer2_scale = self.constant("Layer2Scale")?;
        let layer2_scroll = self.constant("Layer2Scroll")?;
        let layer2_offset = self.constant("Layer2Offset")?;
        let layer3_scale = self.constant("Layer3Scale")?;
        let layer3_offset = self.constant("Layer3Offset")?;
        let layer3_scroll = self.constant("Layer3Scroll")?;
        let layer1_alpha = self.constant("Layer1Alpha")?;
        let layer2_alpha = self.constant("Layer2Alpha")?;
        let layer3_alpha = self.constant("Layer3Alpha")?;
        let hdr_amount = self.constant("hdrAmount")?;
        let layer1_rotation = self.constant("Layer1Rotation")?;
        let layer2_rotation = self.constant("Layer2Rotation")?;
        let layer3_rotation = self.constant("Layer3Rotation")?;
        let layer3_origin = self.constant("Layer3Origin")?;
        let layer2_origin = self.constant("Layer2Origin")?;
        let layer1_origin = self.constant("Layer1Origin")?;
        let layer1_depth = self.constant("Layer1Depth")?;
        let layer2_depth = self.constant("Layer2Depth")?;
        let layer3_depth = self.constant("Layer3Depth")?;
        let gloss_amount = self.hashed_constant("Gloss_Amount")?;
        let reflection_amount = self.hashed_constant("Reflection_Amount")?;
        let layer4_scale = self.constant("Layer4Scale")?;
        let layer4_offset = self.constant("Layer4Offset")?;
        let layer4_scroll = self.constant("Layer4Scroll")?;
        let layer4_origin = self.constant("Layer4Origin")?;
        let layer4_alpha = if fog {
            Vec4::ZERO
        } else {
            self.constant("Layer4Alpha")?
        };
        let layer4_depth = self.constant("Layer4Depth")?;
        let layer4_rotation = self.constant("Layer4Rotation")?;
        let constants = NativeModelFourLayerConstants {
            source: [
                Vec4::new(
                    layer1_scale.x,
                    layer1_scale.y,
                    layer1_offset.x,
                    layer1_offset.y,
                ),
                Vec4::new(
                    layer1_scroll.x,
                    layer1_scroll.y,
                    layer2_scale.x,
                    layer2_scale.y,
                ),
                Vec4::new(
                    layer2_scroll.x,
                    layer2_scroll.y,
                    layer2_offset.x,
                    layer2_offset.y,
                ),
                Vec4::new(
                    layer3_scale.x,
                    layer3_scale.y,
                    layer3_offset.x,
                    layer3_offset.y,
                ),
                Vec4::new(
                    layer3_scroll.x,
                    layer3_scroll.y,
                    layer1_alpha.x,
                    layer2_alpha.x,
                ),
                Vec4::new(
                    layer3_alpha.x,
                    hdr_amount.x,
                    layer1_rotation.x,
                    layer1_rotation.y,
                ),
                Vec4::new(
                    layer2_rotation.x,
                    layer2_rotation.y,
                    layer3_rotation.x,
                    layer3_rotation.y,
                ),
                Vec4::new(
                    layer3_origin.x,
                    layer3_origin.y,
                    layer2_origin.x,
                    layer2_origin.y,
                ),
                Vec4::new(
                    layer1_origin.x,
                    layer1_origin.y,
                    layer1_depth.x,
                    layer2_depth.x,
                ),
                Vec4::new(layer3_depth.x, gloss_amount.x, reflection_amount.x, 0.),
                Vec4::new(
                    layer4_scale.x,
                    layer4_scale.y,
                    layer4_offset.x,
                    layer4_offset.y,
                ),
                Vec4::new(
                    layer4_scroll.x,
                    layer4_scroll.y,
                    layer4_origin.x,
                    layer4_origin.y,
                ),
                Vec4::new(
                    layer4_alpha.x,
                    layer4_depth.x,
                    layer4_rotation.x,
                    layer4_rotation.y,
                ),
            ],
        };
        let layers = [
            self.texture(server, "Layer1Map", "colorMap")?,
            self.texture(server, "Layer2Map", "colorMap")?,
            self.texture(server, "Layer3Map", "colorMap")?,
            self.texture(server, "Layer4Map", "colorMap")?,
        ];
        Ok((
            NativeModelMaterial::FourLayers {
                layers,
                probe: reflection(probe),
                constants,
                vertex_lit: family.starts_with("mlv_"),
                fog,
            },
            state,
        ))
    }

    fn cloth_reveal(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let color_map = self.hashed_texture(server, "Diffuse_Map", "colorMap")?;
        let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
        let specular_map = self.texture(server, "SpecularAndGloss", "specularMap")?;
        let temporal_map = self.hashed_texture(server, "Temporal_Map", "colorMap")?;
        let edge1 = self.hashed_constant("State_1_Leading_Edge_Color")?;
        let edge2 = self.hashed_constant("State_2_Leading_Edge_Color")?;
        let alter1 = self.hashed_constant("State_1_Alteration")?;
        let alter2 = self.hashed_constant("State_2_Alteration")?;
        let alpha_test = family == "mc_sw4_3d_char_cloth_reveal2_727ej010";
        Ok((
            NativeModelMaterial::ClothReveal {
                base: NativeModelTextures {
                    color_map,
                    normal_map,
                    reflection_probe: reflection(probe),
                },
                specular_map,
                temporal_map,
                alpha_test,
                constants: NativeClothRevealConstants {
                    source: [
                        Vec4::new(
                            self.hashed_constant("Leading_Edge_Brightness")?.x,
                            edge1.x,
                            edge1.y,
                            edge1.z,
                        ),
                        edge2,
                        alter1,
                        alter2
                            .truncate()
                            .extend(self.hashed_constant("Specular_Amount")?.x),
                    ],
                },
            },
            self.world_state(if alpha_test { "ge128" } else { "disabled" })?,
        ))
    }

    fn character_emission(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let cutout = family == "mc_sw4_3d_phong_emissive_fritz_76q5wqjw";
        let color_map = self.texture(server, "colorMap", "colorMap")?;
        let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
        let speed = self.constant("SparkleSpeed")?;
        let mut source = [Vec4::ZERO; 5];
        source[0] = Vec4::new(
            self.constant("ReflectionAmount")?.x,
            self.constant("SpecularAmount")?.x,
            self.constant("hdrAmount")?.x,
            0.,
        );
        source[1] = Vec4::new(
            speed.x,
            speed.y,
            self.constant("SparkleScale")?.x,
            self.constant("WarpAmount")?.x,
        );
        source[2] = Vec4::new(
            self.constant("WarpScale")?.x,
            self.constant("LumaBoost")?.x,
            0.,
            0.,
        );
        Ok((
            NativeModelMaterial::SourceCharacter {
                program: SourceCharacterProgram::Fritz { cutout },
                base: NativeModelTextures {
                    color_map,
                    normal_map,
                    reflection_probe: reflection(probe),
                },
                specular: self.texture(server, "SpecularAndGloss", "specularMap")?,
                emission: Some(self.hashed_texture(server, "Glow_Map", "colorMap")?),
                mask: Some(self.texture(server, "WarpMap", "colorMap")?),
                reveal: Some(self.texture(server, "SparkleMap", "colorMap")?),
                constants: NativeSourceCharacterConstants { source },
            },
            self.lit_state_with_alpha(if cutout { "ge128" } else { "disabled" })?,
        ))
    }

    fn skin(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let ember = family == "mc_sw4_3d_char_skin_emberglow_7q60f126";
        let program = if ember {
            SourceCharacterProgram::Ember
        } else {
            SourceCharacterProgram::Glass
        };
        let color_map = if ember {
            self.hashed_texture(server, "Diffuse_Map", "colorMap")?
        } else {
            self.texture(server, "colorMap", "colorMap")?
        };
        let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
        let mut source = [Vec4::ZERO; 5];
        let (emission, temporal, reveal) = if ember {
            source[0] = Vec4::new(
                self.hashed_constant("Reflection_Amount")?.x,
                self.hashed_constant("Specular_Amount")?.x,
                self.hashed_constant("Diffuse_Normal_Height_Facing")?.x,
                self.constant("Heat_Scale")?.x,
            );
            let heat = self.hashed_constant("Heat_Direction")?;
            let ember = self.hashed_constant("Ember_Direction")?;
            source[1] = Vec4::new(heat.x, heat.y, ember.x, ember.y);
            source[2] = Vec4::new(
                self.constant("Ember_Scale")?.x,
                self.constant("Flicker_Max")?.x,
                self.constant("Flicker_Min")?.x,
                self.constant("Seed_Value")?.x,
            );
            source[3].x = self.hashed_constant("Emissiver_Amount")?.x;
            (
                Some(self.hashed_texture(server, "Heat_Map", "colorMap")?),
                Some(self.hashed_texture(server, "Ember_Map", "colorMap")?),
                Some(self.hashed_texture(server, "EmberGlow_Reveal_Map", "colorMap")?),
            )
        } else {
            source[0] = Vec4::new(
                self.constant("ReflectionAmount")?.x,
                self.constant("SpecularAmount")?.x,
                self.hashed_constant("EmissiveDepth")?.x,
                self.constant("hdrAmount")?.x,
            );
            (None, None, None)
        };
        Ok((
            NativeModelMaterial::SourceCharacter {
                program,
                base: NativeModelTextures {
                    color_map,
                    normal_map,
                    reflection_probe: reflection(probe),
                },
                specular: self.texture(server, "SpecularAndGloss", "specularMap")?,
                emission,
                mask: temporal,
                reveal,
                constants: NativeSourceCharacterConstants { source },
            },
            if ember {
                self.lit_state()?
            } else {
                self.world_state("gt0")?
            },
        ))
    }

    fn character(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let program = match family {
            "mc_sw4_3d_char_hair_287j114q" => SourceCharacterProgram::Hair,
            "mc_sw4_3d_char_skin_j92387z3" => SourceCharacterProgram::Skin { cutout: false },
            "mc_sw4_3d_char_skin_3e77jj31" => SourceCharacterProgram::Skin { cutout: true },
            "mc_sw4_3d_char_cloth_emissive_5ef7226z" => SourceCharacterProgram::ClothEmissive,
            "mc_sw4_3d_char_skin_emissive_189j7w84" => SourceCharacterProgram::SkinEmissive,
            "mc_sw4_3d_char_cloth_reveal2_emissive_5644z720" => {
                SourceCharacterProgram::RevealEmissive { cutout: false }
            }
            _ => SourceCharacterProgram::RevealEmissive { cutout: true },
        };
        let state = match program {
            SourceCharacterProgram::Hair => self.world_state("gt0")?,
            SourceCharacterProgram::Skin { cutout: true }
            | SourceCharacterProgram::RevealEmissive { cutout: true } => {
                self.lit_state_with_alpha("ge128")?
            }
            _ => self.lit_state()?,
        };
        let color_map = if program == SourceCharacterProgram::Hair {
            self.texture(server, "colorMap", "colorMap")?
        } else {
            self.hashed_texture(server, "Diffuse_Map", "colorMap")?
        };
        let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
        let emission = if matches!(
            program,
            SourceCharacterProgram::Hair | SourceCharacterProgram::Skin { .. }
        ) {
            None
        } else {
            Some(self.hashed_texture(server, "Emissive_Map", "colorMap")?)
        };
        let mask = match program {
            SourceCharacterProgram::Skin { .. } | SourceCharacterProgram::SkinEmissive => {
                Some(Slot::Hashed("skin rim mask", 2247950716).texture(
                    &self.textures,
                    server,
                    Some("colorMap"),
                )?)
            }
            SourceCharacterProgram::RevealEmissive { .. } => {
                Some(self.hashed_texture(server, "Temporal_Map", "colorMap")?)
            }
            _ => None,
        };
        let mut source = [Vec4::ZERO; 5];
        match program {
            SourceCharacterProgram::Ember
            | SourceCharacterProgram::Glass
            | SourceCharacterProgram::Fritz { .. } => unreachable!(),
            SourceCharacterProgram::Hair => source[0].x = self.constant("ReflectionAmount")?.x,
            SourceCharacterProgram::Skin { .. } | SourceCharacterProgram::SkinEmissive => {
                source[0] = Vec4::new(
                    self.hashed_constant("Reflection_Amount")?.x,
                    self.hashed_constant("Specular_Amount")?.x,
                    self.hashed_constant("Diffuse_Normal_Height_Facing")?.x,
                    if program == SourceCharacterProgram::SkinEmissive {
                        self.hashed_constant("Emissive_Amount")?.x
                    } else {
                        0.
                    },
                );
            }
            SourceCharacterProgram::ClothEmissive => {
                source[0] = Vec4::new(1., 1., 1., self.hashed_constant("Emissive_Amount")?.x)
            }
            SourceCharacterProgram::RevealEmissive { .. } => {
                let edge1 = self.hashed_constant("State_1_Leading_Edge_Color")?;
                source[0] = Vec4::new(
                    self.hashed_constant("Leading_Edge_Brightness")?.x,
                    edge1.x,
                    edge1.y,
                    edge1.z,
                );
                source[1] = self.hashed_constant("State_2_Leading_Edge_Color")?;
                source[2] = self.hashed_constant("State_1_Alteration")?;
                source[3] = self
                    .hashed_constant("State_2_Alteration")?
                    .truncate()
                    .extend(self.hashed_constant("Diffuse_Emissive_Level")?.x);
                source[4] = Vec4::new(
                    self.hashed_constant("Diffuse_Emissive_Speed")?.x,
                    self.hashed_constant("Specular_Amount")?.x,
                    0.,
                    0.,
                );
            }
        }
        Ok((
            NativeModelMaterial::SourceCharacter {
                program,
                base: NativeModelTextures {
                    color_map,
                    normal_map,
                    reflection_probe: reflection(probe),
                },
                specular: self.texture(server, "SpecularAndGloss", "specularMap")?,
                emission,
                mask,
                reveal: None,
                constants: NativeSourceCharacterConstants { source },
            },
            state,
        ))
    }

    fn phong_emission(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let transparent = family == "mc_sw4_3d_phong_emissive_alcatraz_8q551153";
        let scripted_glow = family == "mc_sw4_3d_emissive_tomb_qww536q2";
        let multi_alpha = family == "mc_sw4_3d_phong_emissive_script_multi_j05zz52w";
        let multi = multi_alpha || family == "mc_sw4_3d_phong_emissive_script_multi_72q2fj2u";
        let state = if multi_alpha {
            self.lit_state_with_alpha("ge128")?
        } else if transparent {
            self.world_state("gt0")?
        } else {
            self.lit_state()?
        };
        let color_map = self.texture(server, "colorMap", "colorMap")?;
        let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
        let specular_map = self.texture(server, "SpecularAndGloss", "specularMap")?;
        let glow_map = self.hashed_texture(server, "Glow_Map", "colorMap")?;
        let constants = NativeModelEmissiveConstants {
            controls: Vec4::new(
                self.constant("ReflectionAmount")?.x,
                self.constant("SpecularAmount")?.x,
                self.constant("hdrAmount")?.x,
                if multi {
                    self.constant("Threshold")?.x
                } else {
                    self.hashed_constant("Specular_Push")?.x
                },
            ),
            gloss_push: Vec4::new(
                if multi {
                    0.
                } else {
                    self.constant("Gloss_Push")?.x
                },
                if scripted_glow || multi {
                    0.
                } else {
                    self.hashed_constant("Emissive_Push")?.x
                },
                0.,
                0.,
            ),
        };
        Ok((
            NativeModelMaterial::PhongEmissive {
                program: if multi {
                    EmissiveProgram::ScriptMulti {
                        alpha_test: multi_alpha,
                    }
                } else if scripted_glow {
                    EmissiveProgram::ScriptedGlow
                } else if transparent {
                    EmissiveProgram::Transparent
                } else {
                    EmissiveProgram::Alcatraz
                },
                vertex_lit: family == "mlv_sw4_3d_phong_emissive_alcatraz_w1q1w09e",
                base: NativeModelTextures {
                    color_map,
                    normal_map,
                    reflection_probe: reflection(probe),
                },
                specular_map,
                glow_map,
                constants,
            },
            state,
        ))
    }

    fn smoke_pillar(&self, server: &AssetServer) -> ModelResult {
        if self.camera_region != "emissiveTrans" {
            return Err("Smoke pillar requires original emissiveTrans region".into());
        }
        let alpha_scale = self.constant("AlphaScale")?;
        let color_speed = self.constant("ColorSpeed")?;
        let color_scale = self.constant("ColorScale")?;
        let alpha_speed = self.constant("AlphaSpeed")?;
        let minus_scale = self.hashed_constant("ColorScaleMinus")?;
        let minus_speed = self.hashed_constant("ColorSpeedMinus")?;
        let mask_scale = self.hashed_constant("AlphaMaskScale")?;
        let mask_offset = self.hashed_constant("AlphaMaskOffset")?;
        Ok((
            NativeModelMaterial::SmokePillar {
                textures: [
                    self.hashed_texture(server, "AlphaMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap2", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap2Mask", "colorMap")?,
                    self.hashed_texture(server, "AlphaMapMinus", "colorMap")?,
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "ColorMapMinus", "colorMap")?,
                ],
                constants: NativeModelSmokeConstants {
                    source: [
                        Vec4::new(
                            alpha_scale.x,
                            alpha_scale.y,
                            self.constant("hdrAmount")?.x,
                            0.,
                        ),
                        Vec4::new(color_speed.x, color_speed.y, color_scale.x, color_scale.y),
                        Vec4::new(
                            self.constant("FadeFactor")?.x,
                            alpha_speed.x,
                            alpha_speed.y,
                            0.,
                        ),
                        self.constant("Color")?,
                        Vec4::new(minus_scale.x, minus_scale.y, minus_speed.x, minus_speed.y),
                        Vec4::new(mask_scale.x, mask_scale.y, mask_offset.x, mask_offset.y),
                    ],
                },
            },
            self.state_bits_for(3, "disabled")?,
        ))
    }

    fn source_lit(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let family = self.technique_set();

        let program = match family {
            "mc_lit_sm_b0c0n0s0_68f25z0u" => SourceLitProgram::BlendedHero,
            "mc_lit_sm_b0c0s0_q94f27qw" => SourceLitProgram::GeometricHero,
            "mc_lit_sm_r0c0n0s0_ze50j7jz" => SourceLitProgram::NormalHero,
            "mc_lit_sm_t0c0n0s0_f933q84u" => SourceLitProgram::CutoutHero,
            "mc_lit_sm_r0c0n0s0_7j414q0z" => SourceLitProgram::ColorDetail,
            "mc_lit_sm_t0c0d0n0s0_68eww765" => SourceLitProgram::CutoutNormalDetail,
            _ => SourceLitProgram::NormalDetail,
        };
        let state = match program {
            SourceLitProgram::BlendedHero | SourceLitProgram::GeometricHero => {
                self.world_state("gt0")?
            }
            SourceLitProgram::CutoutHero | SourceLitProgram::CutoutNormalDetail => {
                self.lit_state_with_alpha("ge128")?
            }
            _ => self.lit_state()?,
        };
        let color_map = self.texture(server, "colorMap", "colorMap")?;
        let normal = if program == SourceLitProgram::GeometricHero {
            None
        } else {
            Some(self.texture(server, "normalMap", "normalMap")?)
        };
        let detail = match program {
            SourceLitProgram::ColorDetail => {
                Some(self.texture(server, "colorDetailMap", "color10Map")?)
            }
            SourceLitProgram::NormalDetail | SourceLitProgram::CutoutNormalDetail => {
                Some(self.texture(server, "detailMap", "normalMap")?)
            }
            _ => None,
        };
        Ok((
            NativeModelMaterial::SourceLit {
                program,
                color: color_map,
                normal,
                specular: self.texture(server, "specularMap", "specularMap")?,
                probe: reflection(probe),
                detail,
                occlusion: self.constant("occlusionAmount")?,
                detail_parameters: if matches!(
                    program,
                    SourceLitProgram::NormalDetail | SourceLitProgram::CutoutNormalDetail
                ) {
                    self.constant("detailScale")?
                } else {
                    Vec4::ZERO
                },
            },
            state,
        ))
    }
}
