//! World and model programs read the same layer properties, but the T6
//! constant registers put alpha, HDR and rotation in different channels.
use super::{MaterialDefinition, MaterialTexture, Slot, model::ModelResult, reflection};
use crate::rendering::{native::NativeWorldParallaxLayer, native_model::*};
use bevy::prelude::*;

#[derive(Clone, Copy)]
pub(super) enum Layers {
    Crystal,
    Staff,
    Camo,
    Feather,
    Unlit(Unlit3LayerProgram),
    Four { fog: bool },
}

struct Layer {
    scale: Vec2,
    offset: Vec2,
    scroll: Vec2,
    rotation: Vec2,
    origin: Vec2,
    alpha: f32,
    depth: Vec4,
}

impl MaterialDefinition {
    fn layer(&self, number: usize, alpha: bool) -> Result<Layer, String> {
        // Only declared channels are required. Build the names at compile time.
        macro_rules! read {
            ($suffix:literal) => {
                self.constant(
                    [
                        concat!("Layer1", $suffix),
                        concat!("Layer2", $suffix),
                        concat!("Layer3", $suffix),
                        concat!("Layer4", $suffix),
                    ][number - 1],
                )?
            };
        }
        Ok(Layer {
            scale: read!("Scale").xy(),
            offset: read!("Offset").xy(),
            scroll: read!("Scroll").xy(),
            rotation: read!("Rotation").xy(),
            origin: read!("Origin").xy(),
            alpha: if alpha { read!("Alpha").x } else { 0. },
            depth: read!("Depth"),
        })
    }

    pub(super) fn parallax_layer(
        &self,
        number: usize,
        hdr: f32,
    ) -> Result<NativeWorldParallaxLayer, String> {
        let layer = self.layer(number, true)?;
        Ok(NativeWorldParallaxLayer {
            scale_offset: (layer.scale, layer.offset).into(),
            scroll_alpha_hdr: (layer.scroll, layer.alpha, hdr).into(),
            rotation_origin: (layer.rotation, layer.origin).into(),
            depth: layer.depth,
        })
    }

    pub(super) fn single_layer(&self, server: &AssetServer, probe: Handle<Image>) -> ModelResult {
        let layer = self.parallax_layer(1, self.constant("hdrAmount")?.x)?;
        let source = [
            layer.scale_offset,
            layer.scroll_alpha_hdr,
            layer.rotation_origin,
            Vec4::new(
                layer.depth.x,
                self.hashed_constant("Gloss_Amount")?.x,
                self.hashed_constant("Reflection_Amount")?.x,
                0.,
            ),
        ];
        Ok((
            NativeModelMaterial::SingleLayer {
                layer: self.texture(server, "Layer1Map", "colorMap")?,
                probe: reflection(probe),
                constants: NativeModelSingleLayerConstants { source },
            },
            self.world_state("gt0")?,
        ))
    }

    fn layer_registers(&self, program: Layers) -> Result<[Vec4; 10], String> {
        use Layers::*;
        let a = self.layer(1, true)?;
        let b = self.layer(2, true)?;
        let coverage = matches!(program, Feather | Four { .. } | Unlit(_))
            && !matches!(program, Unlit(Unlit3LayerProgram::Opaque));
        let c = self.layer(3, coverage)?;
        let hdr = match program {
            Staff | Camo => self.hashed_constant("Emissive_Amount_Off")?.x,
            _ => self.constant("hdrAmount")?.x,
        };
        let (rotation, lighting) = if matches!(program, Four { .. }) {
            (
                Vec4::new(c.alpha, hdr, a.rotation.x, a.rotation.y),
                Vec4::new(
                    c.depth.x,
                    self.hashed_constant("Gloss_Amount")?.x,
                    self.hashed_constant("Reflection_Amount")?.x,
                    0.,
                ),
            )
        } else {
            let lighting = if matches!(program, Feather) {
                Vec4::new(
                    c.depth.x,
                    hdr,
                    self.constant("FalloffPower")?.x,
                    self.constant("FalloffBoost")?.x,
                )
            } else {
                Vec4::new(
                    c.depth.x,
                    self.hashed_constant("Gloss_Amount")?.x,
                    hdr,
                    self.hashed_constant("Reflection_Amount")?.x,
                )
            };
            (Vec4::new(c.alpha, a.rotation.x, a.rotation.y, 0.), lighting)
        };
        Ok([
            (a.scale, a.offset).into(),
            (a.scroll, b.scale).into(),
            (b.scroll, b.offset).into(),
            (c.scale, c.offset).into(),
            (c.scroll, a.alpha, b.alpha).into(),
            rotation,
            (b.rotation, c.rotation).into(),
            (c.origin, b.origin).into(),
            (a.origin, a.depth.x, b.depth.x).into(),
            lighting,
        ])
    }

    pub(super) fn layered_model(
        &self,
        server: &AssetServer,
        probe: Handle<Image>,
        program: Layers,
    ) -> ModelResult {
        use Layers::*;
        use NativeModelMaterial as Material;
        use Unlit3LayerProgram::{Alpha, AlphaNoFalloff};
        let state = match program {
            Feather => {
                if self.camera_region != "emissiveTrans" {
                    return Err(format!(
                        "Plinth glow requires source emissiveTrans, got {}",
                        self.camera_region
                    ));
                }
                self.state_bits_for(3, "disabled")?
            }
            Unlit(Alpha | AlphaNoFalloff) => self.world_state("gt0")?,
            _ => self.world_state("disabled")?,
        };
        let base = self.layer_registers(program)?;
        let vertex_lit = self.technique_set().starts_with("mlv_");
        let layer1_map = self.texture(server, "Layer1Map", "colorMap")?;
        let layer2_map = self.texture(server, "Layer2Map", "colorMap")?;
        let layer3_map = match program {
            Staff => self.hashed_texture(server, "Layer3MapOn", "colorMap")?,
            Camo => self.hashed_texture(server, "Layer3Map_Off", "colorMap")?,
            _ => self.texture(server, "Layer3Map", "colorMap")?,
        };
        let probe = reflection(probe);
        let layers = [layer1_map, layer2_map, layer3_map];
        let textures = |layers, reflection_probe| -> Result<_, String> {
            Ok(NativeModelThreeLayerTextures {
                normal_map: self.texture(server, "normalMap", "normalMap")?,
                layers,
                reflection_probe,
            })
        };
        let constants = |last| {
            let mut source = [Vec4::ZERO; 11];
            source[..10].copy_from_slice(&base);
            source[10] = last;
            NativeModelParallaxConstants { source }
        };
        let warp = |charge| -> Result<_, String> {
            Ok(constants(
                (
                    self.constant("WarpScale")?.xy(),
                    self.constant("NormalHeight")?.x,
                    charge,
                )
                    .into(),
            ))
        };
        let material = match program {
            Four { fog } => {
                let [a, b, c] = layers;
                let d = self.layer(4, !fog)?;
                let mut source = [Vec4::ZERO; 13];
                source[..10].copy_from_slice(&base);
                source[10] = (d.scale, d.offset).into();
                source[11] = (d.scroll, d.origin).into();
                source[12] = Vec4::new(d.alpha, d.depth.x, d.rotation.x, d.rotation.y);
                let fourth = self.texture(server, "Layer4Map", "colorMap")?;
                Material::FourLayers {
                    layers: [a, b, c, fourth],
                    probe,
                    constants: NativeModelFourLayerConstants { source },
                    vertex_lit,
                    fog,
                }
            }
            Feather => Material::Feather3Layer {
                layers,
                constants: constants(Vec4::new(self.constant("FadeFactor")?.x, 0., 0., 0.)),
            },
            Unlit(program) => Material::Unlit3Layer {
                layers,
                probe,
                constants: constants(match program {
                    AlphaNoFalloff => Vec4::ZERO,
                    _ => Vec4::new(
                        self.constant("FalloffPower")?.x,
                        self.constant("FalloffBoost")?.x,
                        0.,
                        0.,
                    ),
                }),
                vertex_lit,
                program,
            },
            Staff => Material::Staff3Layer {
                textures: textures(layers, probe)?,
                off: self.hashed_texture(server, "Layer3Map_Off", "colorMap")?,
                constants: warp(self.hashed_constant("Charge_Level")?.x)?,
                emission_on: self.hashed_constant("Emissive_Amount_On")?,
            },
            Camo => Material::Camo3Layer {
                textures: textures(layers, probe)?,
                constants: warp(0.)?,
                weapon_normal_map: self.weapon_normal(server)?,
                weapon_param6: Vec4::ZERO,
                metal: false,
            },
            Crystal => Material::Crystal3Layer {
                vertex_lit,
                constants: warp(0.)?,
                textures: textures(layers, probe)?,
            },
        };
        Ok((material, state))
    }

    pub(super) fn weapon_normal(&self, server: &AssetServer) -> Result<MaterialTexture, String> {
        // Both camo families use the original hashed slot and color1 semantic.
        Slot::Hashed("WeaponNormalMap", 1002983661).texture(
            &self.textures,
            server,
            Some("color1Map"),
        )
    }
}

#[test]
fn layer_programs_preserve_their_distinct_alpha_hdr_and_lighting_channels() {
    use serde_json::json;
    let mut material: MaterialDefinition = serde_json::from_value(json!({
        "_game":"t6", "_type":"material", "_version":1, "techniqueSet":"test",
        "cameraRegion":"litOpaque", "gameFlags":[], "surfaceTypeBits":0, "sortKey":0,
        "stateBitsEntry":[], "stateBits":[], "textures":[], "constants":[
            {"nameHash":3432544439u32, "literal":[41,0,0,0]},
            {"nameHash":211931156, "literal":[42,0,0,0]},
            {"nameHash":996647064, "literal":[43,0,0,0]},
            {"name":"hdrAmount", "literal":[44,0,0,0]}
        ]
    }))
    .unwrap();
    for layer in 1..=3 {
        for (index, name) in [
            "Scale", "Offset", "Scroll", "Rotation", "Origin", "Depth", "Alpha",
        ]
        .into_iter()
        .enumerate()
        {
            let x = layer * 10 + index;
            material.constants.push(
                serde_json::from_value(json!({
                   "name":format!("Layer{layer}{name}"), "literal":[x,x+100,0,0]
                }))
                .unwrap(),
            );
        }
    }
    let four = material
        .layer_registers(Layers::Four { fog: false })
        .unwrap();
    assert_eq!(four[4], Vec4::new(32., 132., 16., 26.));
    assert_eq!(four[5], Vec4::new(36., 44., 13., 113.));
    assert_eq!(four[7], Vec4::new(34., 134., 24., 124.));
    assert_eq!(four[9], Vec4::new(35., 41., 42., 0.));
    material.constants.pop(); // Layer3Alpha is absent on crystal, camo and plain opaque programs.
    assert!(
        material
            .layer_registers(Layers::Four { fog: false })
            .is_err()
    );
    let camo = material.layer_registers(Layers::Camo).unwrap();
    assert_eq!(camo[5], Vec4::new(0., 13., 113., 0.));
    assert_eq!(camo[9], Vec4::new(35., 41., 43., 42.));
    assert_eq!(
        material.layer_registers(Layers::Crystal).unwrap()[9],
        Vec4::new(35., 41., 44., 42.)
    );
}
