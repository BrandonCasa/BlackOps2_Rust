//! Material family selection and original T6 inputs for BSP world surfaces.
use super::{MaterialDefinition, NativeWorldState, directional, reflection};
use crate::rendering::native::*;
use bevy::prelude::*;

impl MaterialDefinition {
    pub(crate) fn world(
        &self,
        server: &AssetServer,
        lightmap: Option<Handle<Image>>,
        probe: Handle<Image>,
    ) -> Result<(NativeWorldMaterial, NativeWorldState), String> {
        self.bind_world(server, lightmap, probe)
            .map_err(|error| format!("Material {}: {error}", self.path.display()))
    }

    fn bind_world(
        &self,
        server: &AssetServer,
        lightmap: Option<Handle<Image>>,
        probe: Handle<Image>,
    ) -> Result<(NativeWorldMaterial, NativeWorldState), String> {
        let family = self.technique_set();
        if let Some(program) = self.source_program.as_deref() {
            let (material, state) = self.map_material(program, server, lightmap, probe, false)?;
            return Ok((NativeWorldMaterial::Map(material), state));
        }
        let unlit = match family {
            "wpc_unlit_replace_4688792e" => Some(NativeUnlitProgram::Replace),
            "wpc_unlit_add_8ez3wzw3" => Some(NativeUnlitProgram::Add),
            "wpc_unlitdecalblend_add_j26wq580" => Some(NativeUnlitProgram::DecalAdd),
            "wpc_unlitdecalblend_multiply_35079164" => Some(NativeUnlitProgram::DecalMultiply),
            _ => None,
        };
        if family == "wpc_sw4_3d_unlit_1layer_8691j77q" {
            let state = self.world_state("gt0")?;
            let color_map = self.texture(server, "Layer1Map", "colorMap")?;
            return Ok((
                NativeWorldMaterial::Wallbuy {
                    color_map,
                    constants: self.parallax_layer(1, self.constant("hdrAmount")?.x)?,
                },
                state,
            ));
        }
        if family == "wpc_sw4_3d_unlit_3layer_normal_script_q1z1f6w1" {
            let state = self.world_state("disabled")?;
            return Ok((
                NativeWorldMaterial::Lava {
                    layers: [
                        self.texture(server, "Layer1Map", "colorMap")?,
                        self.texture(server, "Layer2Map", "colorMap")?,
                        self.texture(server, "Layer3Map", "colorMap")?,
                    ],
                    constants: NativeLavaConstants {
                        layers: [
                            self.parallax_layer(1, self.constant("hdrAmount")?.x)?,
                            self.parallax_layer(2, 0.0)?,
                            self.parallax_layer(3, 0.0)?,
                        ],
                    },
                },
                state,
            ));
        }
        if let Some(program) = unlit {
            let region = if matches!(program, NativeUnlitProgram::Replace) {
                "emissiveOpaque"
            } else {
                "emissiveTrans"
            };
            if self.camera_region != region {
                return Err(format!("Expected {region} for {family}"));
            }
            let state = self.state_bits_for(3, "disabled")?;
            let color_map = self.texture(server, "colorMap", "colorMap")?;
            let scale_rgb = match program {
                NativeUnlitProgram::Replace | NativeUnlitProgram::Add => {
                    Some(self.constant("scaleRGB")?)
                }
                _ => None,
            };
            return Ok((
                NativeWorldMaterial::Unlit {
                    program,
                    color_map,
                    scale_rgb,
                },
                state,
            ));
        }
        let lightmap = lightmap.ok_or_else(|| {
            format!("Port the original {family} lighting path; surface has no directional lightmap")
        })?;
        if family == "wpc_sw4_3d_burning_embers_nuketown_74j6971w" {
            let state = self.world_state("gt0")?;
            let color_map = self.hashed_texture(server, "Diffuse_Map", "colorMap")?;
            let normal_map = self.hashed_texture(server, "Normal_Map", "normalMap")?;
            let super_map = self.hashed_texture(server, "Embers_Super_Map", "colorMap")?;
            let ember_map = self.hashed_texture(server, "Ember_Map", "colorMap")?;
            let direction = self.hashed_constant("Ember_Direction")?;
            return Ok((
                NativeWorldMaterial::Ember {
                    base: NativeWorldTextures {
                        color_map,
                        normal_map,
                        lightmap_secondary: directional(lightmap),
                        reflection_probe: reflection(probe),
                    },
                    super_map,
                    ember_map,
                    constants: NativeEmberConstants {
                        scale_direction_max: Vec4::new(
                            self.constant("Ember_Scale")?.x,
                            direction.x,
                            direction.y,
                            self.constant("Flicker_Max")?.x,
                        ),
                        min_seed: Vec4::new(
                            self.constant("Flicker_Min")?.x,
                            self.constant("Seed_Value")?.x,
                            0.0,
                            0.0,
                        ),
                    },
                },
                state,
            ));
        }
        if family == "wpc_lit_sm_r0c0x0_5j63fj97" {
            let state = self.world_state("disabled")?;
            let color_map = self.texture(server, "colorMap", "colorMap")?;
            return Ok((
                NativeWorldMaterial::GeometricGloss {
                    color_map,
                    lightmap_secondary: directional(lightmap),
                    reflection_probe: reflection(probe),
                },
                state,
            ));
        }
        if matches!(
            family,
            "wpc_lit_sm_t0c0_2w3887e6" | "wpc_lit_sm_b0c0_6j30z67q" | "wc_lit_sm_b0c0_jj25624z"
        ) {
            let state = self.world_state(if family == "wpc_lit_sm_t0c0_2w3887e6" {
                "ge128"
            } else {
                "gt0"
            })?;
            let color_map = self.texture(server, "colorMap", "colorMap")?;
            return Ok((
                NativeWorldMaterial::GeometricDiffuse {
                    color_map,
                    lightmap_secondary: directional(lightmap),
                },
                state,
            ));
        }
        let material = self.lit_world(server, lightmap, probe)?;
        let state = self.world_state(match family {
            "wpc_lit_sm_t0c0n0_9ew0jz24" | "wpc_lit_sm_t0c0n0s0_weef63f3" => "ge128",
            "wpc_lit_sm_b0c0n0_19f3588f"
            | "wpc_lit_sm_b0c0n0v0_ew347fe3"
            | "wpc_lit_sm_b0c0s0_3f3q946z"
            | "wpc_lit_sm_b0c0n0s0v0_efz5w56f"
            | "wc_lit_sm_b0c0n0_73wq744q"
            | "wc_lit_sm_b0c0s0_12947e33"
            | "wc_lit_sm_b0c0n0s0_w16w6e35" => "gt0",
            _ => "disabled",
        })?;
        Ok((material, state))
    }

    fn lit_world(
        &self,
        server: &AssetServer,
        lightmap: Handle<Image>,
        probe: Handle<Image>,
    ) -> Result<NativeWorldMaterial, String> {
        use NativeWorldMaterial::*;
        let family = self.technique_set();
        let color = |name| self.texture(server, name, "colorMap");
        let normal = |name| self.texture(server, name, "normalMap");
        let specular = |name| self.texture(server, name, "specularMap");
        let layer1 = || -> Result<_, String> {
            Ok(NativeWorldLayerTextures {
                color_map: color("colorMap1")?,
                normal_map: normal("normalMap1")?,
            })
        };
        let layer2 = || -> Result<_, String> {
            Ok(NativeWorldLayerTextures {
                color_map: color("colorMap2")?,
                normal_map: normal("normalMap2")?,
            })
        };
        let specular1 = || -> Result<_, String> {
            Ok(NativeWorldSpecularLayerTextures {
                layer: layer1()?,
                specular_map: specular("specularMap1")?,
            })
        };
        let specular2 = || -> Result<_, String> {
            Ok(NativeWorldSpecularLayerTextures {
                layer: layer2()?,
                specular_map: specular("specularMap2")?,
            })
        };
        let reveal1 = || self.constant("alphaRevealParms1");
        let reveal2 = || self.constant("alphaRevealParms2");

        // Only request the maps present in this program. In particular,
        // geometric families have no normal map and diffuse ones have no probe.
        let diffuse = |lightmap| -> Result<_, String> {
            Ok(NativeWorldDiffuseTextures {
                color_map: color("colorMap")?,
                normal_map: normal("normalMap")?,
                lightmap_secondary: directional(lightmap),
            })
        };
        let lit = |lightmap, probe| -> Result<_, String> {
            Ok(NativeWorldTextures {
                color_map: color("colorMap")?,
                normal_map: normal("normalMap")?,
                lightmap_secondary: directional(lightmap),
                reflection_probe: reflection(probe),
            })
        };
        let gloss = |lightmap, probe| -> Result<_, String> {
            Ok(NativeWorldSpecularTextures {
                base: lit(lightmap, probe)?,
                specular_map: specular("specularMap")?,
            })
        };
        let color_layer = |lightmap, probe| -> Result<_, String> {
            Ok(NativeWorldColorLayerTextures {
                base: lit(lightmap, probe)?,
                color_map: color("colorMap1")?,
            })
        };

        Ok(match family {
            "wpc_lit_sm_r0c0s0_qfqz7850"
            | "wpc_lit_sm_b0c0s0_3f3q946z"
            | "wc_lit_sm_b0c0s0_12947e33"
            | "lit_sm_r0c0s0_b1c1" => {
                let base = NativeWorldGeometricSpecularTextures {
                    color_map: color("colorMap")?,
                    specular_map: specular("specularMap")?,
                    lightmap_secondary: directional(lightmap),
                    reflection_probe: reflection(probe),
                };
                if family == "lit_sm_r0c0s0_b1c1" {
                    GeometricLayered {
                        base,
                        color_map: color("colorMap1")?,
                    }
                } else {
                    GeometricSpecular(base)
                }
            }
            "wpc_lit_sm_r0c0n0_80fe30wz"
            | "wpc_lit_sm_t0c0n0_9ew0jz24"
            | "wpc_lit_sm_b0c0n0_19f3588f"
            | "wc_lit_sm_b0c0n0_73wq744q" => Diffuse(diffuse(lightmap)?),
            "wpc_lit_sm_b0c0n0v0_ew347fe3" => RevealDiffuse {
                base: diffuse(lightmap)?,
                alpha_reveal_parms: self.constant("alphaRevealParms")?,
            },
            "lit_sm_r0c0n0_m1c1" | "lit_sm_r0c0n0_m1c1_m2c2" => DiffuseColorMultiply {
                base: diffuse(lightmap)?,
                color_map: color("colorMap1")?,
                second_layer: family
                    .ends_with("m2c2")
                    .then(|| color("colorMap2"))
                    .transpose()?,
            },
            "lit_sm_r0c0n0_b1c1n1_m2c2" | "lit_sm_r0c0n0_b1c1n1v1_m2c2" => DiffuseLayerMultiply {
                base: diffuse(lightmap)?,
                layer1: layer1()?,
                color_map2: color("colorMap2")?,
                alpha_reveal_parms1: family.contains("v1").then(reveal1).transpose()?,
            },
            "lit_sm_r0c0n0_b1c1n1" => DiffuseLayered {
                base: diffuse(lightmap)?,
                layer: layer1()?,
            },
            "lit_sm_r0c0n0_b1c1n1v1" => DiffuseRevealLayered {
                base: diffuse(lightmap)?,
                layer: layer1()?,
                alpha_reveal_parms1: reveal1()?,
            },
            "wpc_lit_sm_r0c0n0x0_f488034e" => Lightmapped(lit(lightmap, probe)?),
            "wpc_lit_sm_r0c0n0s0_1zzj1138"
            | "wpc_lit_sm_t0c0n0s0_weef63f3"
            | "wc_lit_sm_b0c0n0s0_w16w6e35" => NormalSpecular {
                base: lit(lightmap, probe)?,
                specular_map: specular("specularMap")?,
            },
            "wpc_lit_sm_b0c0n0s0v0_efz5w56f" => RevealNormalSpecular {
                base: lit(lightmap, probe)?,
                specular_map: specular("specularMap")?,
                alpha_reveal_parms: self.constant("alphaRevealParms")?,
            },
            "lit_sm_r0c0n0x0_m1c1" => ColorMultiply(color_layer(lightmap, probe)?),
            "lit_sm_r0c0n0x0_b1c1" => ColorBlend(color_layer(lightmap, probe)?),
            "lit_sm_r0c0n0x0_a1c1" => ColorAdd(color_layer(lightmap, probe)?),
            "lit_sm_r0c0n0x0_b1c1_b2c2" | "lit_sm_r0c0n0x0_a1c1_m2c2" => ColorOverlays {
                base: lit(lightmap, probe)?,
                color_map1: color("colorMap1")?,
                color_map2: color("colorMap2")?,
                add_multiply: family.ends_with("m2c2"),
            },
            "lit_sm_r0c0n0x0_b1c1n1" | "lit_sm_r0c0n0x0_t1c1n1" => Layered {
                base: lit(lightmap, probe)?,
                layer: layer1()?,
                hard_select: family.ends_with("t1c1n1"),
            },
            "lit_sm_r0c0n0x0_b1c1n1v1" => RevealLayered {
                base: lit(lightmap, probe)?,
                layer: layer1()?,
                alpha_reveal_parms1: reveal1()?,
            },
            "lit_sm_r0c0n0x0_b1c1n1s1" => SpecularLayered {
                base: lit(lightmap, probe)?,
                layer: layer1()?,
                layer_specular_map: specular("specularMap1")?,
            },
            "lit_sm_r0c0n0x0_b1c1n1s1v1" => RevealSpecularLayered {
                base: lit(lightmap, probe)?,
                layer: layer1()?,
                layer_specular_map: specular("specularMap1")?,
                alpha_reveal_parms1: reveal1()?,
            },
            "lit_sm_r0c0n0s0_b1c1n1" => BaseSpecularLayered {
                base: gloss(lightmap, probe)?,
                layer: layer1()?,
            },
            "lit_sm_r0c0n0s0_b1c1n1s1v1" => BaseSpecularRevealLayered {
                base: gloss(lightmap, probe)?,
                layer: specular1()?,
                alpha_reveal_parms1: reveal1()?,
            },
            "lit_sm_r0c0n0_b1c1n1s1v1" => NoBaseGlossRevealLayered {
                base: lit(lightmap, probe)?,
                layer: specular1()?,
                alpha_reveal_parms1: reveal1()?,
            },
            "lit_sm_r0c0n0x0_b1c1n1_a2c2" => LayerAdd {
                base: lit(lightmap, probe)?,
                layer1: layer1()?,
                color_map2: color("colorMap2")?,
            },
            "lit_sm_r0c0n0x0_b1c1n1s1v1_m2c2"
            | "lit_sm_r0c0n0x0_b1c1n1s1v1_a2c2_m3c3"
            | "lit_sm_r0c0n0x0_b1c1n1s1v1_a2c2" => RevealOverlay {
                base: lit(lightmap, probe)?,
                layer1: specular1()?,
                color_map2: color("colorMap2")?,
                alpha_reveal_parms1: reveal1()?,
                additive: !family.ends_with("m2c2"),
                multiply3: family
                    .ends_with("m3c3")
                    .then(|| color("colorMap3"))
                    .transpose()?,
            },
            "lit_sm_r0c0n0x0_b1c1_b2c2n2"
            | "lit_sm_r0c0n0x0_b1c1_b2c2n2s2"
            | "lit_sm_r0c0n0x0_b1c1_b2c2n2s2v2" => ColorThreeLayer {
                base: lit(lightmap, probe)?,
                color_map1: color("colorMap1")?,
                layer2: layer2()?,
                specular2: (!family.ends_with("n2"))
                    .then(|| specular("specularMap2"))
                    .transpose()?,
                alpha_reveal_parms2: family.ends_with("v2").then(reveal2).transpose()?,
            },
            "lit_sm_r0c0n0x0_b1c1n1_b2c2n2" => ThreeLayerNormals {
                base: lit(lightmap, probe)?,
                layer1: layer1()?,
                layer2: layer2()?,
            },
            "lit_sm_r0c0n0x0_b1c1n1_b2c2n2s2v2" => ThreeLayerReveal {
                base: lit(lightmap, probe)?,
                layer1: layer1()?,
                layer2: specular2()?,
                alpha_reveal_parms2: reveal2()?,
            },
            "lit_sm_r0c0n0x0_b1c1n1s1v1_b2c2n2v2" => ThreeLayerRetainedSpecular {
                base: lit(lightmap, probe)?,
                layer1: specular1()?,
                layer2: layer2()?,
                alpha_reveal_parms1: reveal1()?,
                alpha_reveal_parms2: reveal2()?,
            },
            "lit_sm_r0c0n0x0_b1c1n1s1v1_b2c2n2s2v2" => ThreeLayerDoubleReveal {
                base: lit(lightmap, probe)?,
                layer1: specular1()?,
                layer2: specular2()?,
                alpha_reveal_parms1: reveal1()?,
                alpha_reveal_parms2: reveal2()?,
            },
            "lit_sm_r0c0n0s0_b1c1n1_b2c2n2s2v2" => BaseSpecularThreeLayerReveal {
                base: gloss(lightmap, probe)?,
                layer1: layer1()?,
                layer2: specular2()?,
                alpha_reveal_parms2: reveal2()?,
            },
            "lit_sm_r0c0n0s0_b1c1n1s1v1_b2c2n2s2v2" => BaseSpecularThreeLayerDoubleReveal {
                base: gloss(lightmap, probe)?,
                layer1: specular1()?,
                layer2: specular2()?,
                alpha_reveal_parms1: reveal1()?,
                alpha_reveal_parms2: reveal2()?,
            },
            _ => {
                return Err(format!(
                    "Port the original LIT technique for techniqueSet {family} before binding this world material"
                ));
            }
        })
    }
}
