//! Model effects use the exported constant-buffer register order.
use super::{MaterialDefinition, NativeWorldState, Slot, Slot::Named, reflection};
use crate::rendering::native_model::{
    NativeEffectModelConstants, NativeEffectModelProgram, NativeModelMaterial,
};
use bevy::prelude::*;

impl NativeEffectModelProgram {
    pub(super) fn from_family(family: &str) -> Option<Self> {
        Some(match family {
            "mc_sw4_3d_scrolling_alpha2_distort_z58wq263" => Self::DistortOpaque,
            "mc_sw4_3d_scrolling_alpha2_distort_qwj8139f" => Self::DistortAlpha,
            "mc_sw4_3d_scrolling_falloff_zfeather_69456263" => Self::ScrollingFeather,
            "mc_sw4_3d_scrolling_falloff_2ff9qe6w" => Self::ScrollingFalloff,
            "mc_sw4_3d_zm_elec_disc_w323fq8j" => Self::ElectricDisc,
            "mc_sw4_3d_light_sphere_46j58w7u" => Self::LightSphere,
            "mc_sw4_3d_portal_e96z3z92" => Self::Portal,
            "mc_sw4_3d_zmb_sky_pillar_on_6821fw2w" => Self::SkyPillar,
            "mc_sw4_3d_zm_sphere_elec_9j108eq6" => Self::ElectricSphere,
            "mc_sw4_3d_zm_sphere_elec_535e0f02" => Self::ElectricSphereAlpha,
            "mc_sw4_3d_zm_ice_script_static_blizzard_45q67691" => Self::IceBlizzard,
            "mc_sw4_3d_zm_ice_script_static_877zz4j0" => Self::IceStatic,
            "mc_sw4_3d_zmb_sphere_tendril_j0598qze" => Self::Tendril,
            "mc_sw4_3d_water_on_surface_reveal_77320z68" => Self::WaterReveal,
            "mc_sw4_3d_unlit_scroll_jq69qew7" => Self::OrbScroll,
            _ => return None,
        })
    }

    fn pass(self) -> (usize, &'static str) {
        use NativeEffectModelProgram::*;
        match self {
            DistortOpaque | ElectricDisc | LightSphere | Portal | SkyPillar | Tendril => {
                (3, "disabled")
            }
            DistortAlpha | ScrollingFeather | ScrollingFalloff => (3, "gt0"),
            ElectricSphere | IceBlizzard | IceStatic | WaterReveal => (4, "disabled"),
            ElectricSphereAlpha | OrbScroll => (4, "gt0"),
        }
    }
}

impl MaterialDefinition {
    pub(super) fn effect_model(
        &self,
        server: &AssetServer,
        probe: Handle<Image>,
        program: NativeEffectModelProgram,
    ) -> Result<(NativeModelMaterial, NativeWorldState), String> {
        use NativeEffectModelProgram::*;
        let (slot, alpha_test) = program.pass();
        let state = self.state_bits_for(slot, alpha_test)?;
        let pair = |first: Slot, second: Slot| -> Result<Vec4, String> {
            let xy = first.constant(&self.constants)?.xy();
            let zw = second.constant(&self.constants)?.xy();
            Ok((xy, zw).into())
        };
        let mut source = [Vec4::ZERO; 12];
        let textures = match program {
            DistortOpaque => {
                source[1] = pair(Named("ColorScale"), Named("ColorSpeed"))?;
                source[2].x = self.constant("hdrAmount")?.x;
                source[2].w = self.hashed_constant("DistortAmount")?.x;
                source[3] = pair(Named("distortionScale"), Slot::hashed("DistortionSpeed"))?;
                vec![self.texture(server, "colorMap", "colorMap")?]
            }
            DistortAlpha => {
                source[0] = pair(Named("AlphaScale"), Named("AlphaSpeed"))?;
                source[1] = pair(Named("ColorScale"), Named("ColorSpeed"))?;
                source[2] = Vec4::new(
                    self.constant("hdrAmount")?.x,
                    self.constant("FalloffPower")?.x,
                    self.constant("FalloffBoost")?.x,
                    self.hashed_constant("DistortAmount")?.x,
                );
                source[3] = pair(Named("distortionScale"), Slot::hashed("DistortionSpeed"))?;
                source[4].x = self.constant("FeatherKill")?.x;
                source[4].y = self.constant("FadeFactor")?.x;
                vec![
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap", "colorMap")?,
                ]
            }
            ScrollingFeather => {
                source[0] = pair(Named("ColorScale"), Named("ColorSpeed"))?;
                source[1] = Vec4::new(
                    self.constant("hdrAmount")?.x,
                    self.constant("FalloffPower")?.x,
                    self.constant("FalloffBoost")?.x,
                    self.constant("FeatherKill")?.x,
                );
                source[2].x = self.constant("FadeFactor")?.x;
                vec![self.texture(server, "colorMap", "colorMap")?]
            }
            ScrollingFalloff => {
                source[0] = pair(Named("ColorScale"), Named("ColorSpeed"))?;
                source[1].x = self.constant("hdrAmount")?.x;
                source[1].y = self.constant("FalloffPower")?.x;
                source[1].z = self.constant("FalloffBoost")?.x;
                vec![self.texture(server, "colorMap", "colorMap")?]
            }
            ElectricDisc => {
                source[0] = pair(Named("AlphaScale"), Named("AlphaSpeed"))?;
                source[1].x = self.constant("hdrAmount")?.x;
                source[1].y = self.hashed_constant("AlphaFalloffPower")?.x;
                source[1].z = self.hashed_constant("AlphaFalloffBoost")?.x;
                source[2] = pair(Named("ColorSpeed"), Named("ColorScale"))?;
                source[3].x = self.constant("FadeFactor")?.x;
                source[3] = source[3].with_yz(self.hashed_constant("DistortionSpeed")?.xy());
                source[4] = source[4].with_xy(self.constant("distortionScale")?.xy());
                source[4].z = self.hashed_constant("DistortionAmount")?.x;
                source[5] = source[5].with_xy(self.constant("ColorOffset")?.xy());
                source[6] = self.constant("Color")?;
                source[7] = pair(
                    Slot::hashed("Distortion2Speed"),
                    Slot::hashed("Distortion2Scale"),
                )?;
                source[8].x = self.hashed_constant("Distortion2Amount")?.x;
                source[8] = source[8].with_yz(self.constant("Color2Speed")?.xy());
                source[9] = source[9].with_xy(self.constant("Color2Scale")?.xy());
                source[9].z = self.constant("Color2Amount")?.x;
                source[9].w = self.constant("DepthFade")?.x;
                source[10].x = self.constant("FadeMin")?.x;
                source[10].y = self.constant("FadeMax")?.x;
                source[10] = source[10].with_zw(self.constant("ColorOffset2")?.xy());
                vec![
                    self.hashed_texture(server, "DistortionMap2", "colorMap")?,
                    self.texture(server, "colorMap2", "colorMap")?,
                    self.hashed_texture(server, "DistortionMap", "colorMap")?,
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap3", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap2", "colorMap")?,
                ]
            }
            LightSphere => {
                source[0].x = self.constant("FOV")?.x;
                source[0].y = self.constant("DepthScale")?.x;
                source[1] = source[1].with_xyz(self.constant("Tint")?.xyz());
                vec![]
            }
            Portal => {
                source[0] = pair(Named("Layer1Scale"), Named("Layer1Offset"))?;
                source[1] = pair(Named("Layer1Scroll"), Named("Layer2Scale"))?;
                source[2] = pair(Named("Layer2Scroll"), Named("Layer3Scale"))?;
                source[3] = pair(Named("Layer3Offset"), Named("Layer3Scroll"))?;
                source[4] = Vec4::new(
                    self.constant("Layer1Alpha")?.x,
                    self.constant("Layer2Alpha")?.x,
                    self.constant("Layer3Alpha")?.x,
                    self.constant("hdrAmount")?.x,
                );
                source[5].x = self.constant("Layer2Depth")?.x;
                source[5].y = self.constant("Layer3Depth")?.x;
                source[5] = source[5].with_zw(self.constant("Layer4Scale")?.xy());
                source[6] = source[6].with_xy(self.constant("Layer4Offset")?.xy());
                source[6].z = self.constant("Layer4Alpha")?.x;
                source[6].w = self.constant("Layer4Depth")?.x;
                source[7] = self.constant("Color")?;
                source[8] = pair(Slot::hashed("DistortionSpeed"), Named("distortionScale"))?;
                source[9] = Vec4::new(
                    self.hashed_constant("DistortionAmount")?.x,
                    self.constant("SinMax")?.x,
                    self.constant("SinMin")?.x,
                    self.constant("SinDiv")?.x,
                );
                source[10].x = self.constant("SinMult")?.x;
                source[10].y = self.hashed_constant("DistortionAmount3")?.x;
                source[10] = source[10].with_zw(self.hashed_constant("DistortionSpeed3")?.xy());
                source[11] = source[11].with_xy(self.hashed_constant("DistortionScale3")?.xy());
                source[11].z = self.constant("FlagSpeed")?.x;
                vec![
                    self.texture(server, "Layer4Map", "colorMap")?,
                    self.hashed_texture(server, "DistortionMap3", "colorMap")?,
                    self.texture(server, "Layer3Map", "colorMap")?,
                    self.texture(server, "Layer2Map", "colorMap")?,
                    self.hashed_texture(server, "DistortionMap", "colorMap")?,
                    self.texture(server, "Layer1Map", "colorMap")?,
                ]
            }
            SkyPillar => {
                source[0] = pair(Named("ColorScale"), Named("ColorSpeed"))?;
                source[1].x = self.constant("hdrAmount")?.x;
                source[1] = source[1].with_yz(self.constant("RevealScale")?.xy());
                source[2] = self.constant("Color")?;
                source[3] = Vec4::new(
                    self.hashed_constant("AlphaFalloffPower")?.x,
                    self.hashed_constant("AlphaFalloffBoost")?.x,
                    self.constant("FadeFactor")?.x,
                    self.hashed_constant("DistortionAmount")?.x,
                );
                source[4] = pair(Slot::hashed("DistortionSpeed"), Named("distortionScale"))?;
                source[5].x = self.constant("DepthFade")?.x;
                source[5].y = self.constant("FadeMin")?.x;
                source[5].z = self.constant("FadeMax")?.x;
                vec![
                    self.hashed_texture(server, "DistortionMap", "colorMap")?,
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap", "colorMap")?,
                    self.hashed_texture(server, "RevealMap", "colorMap")?,
                ]
            }
            ElectricSphere | ElectricSphereAlpha => {
                source[0] = Vec4::new(
                    self.constant("hdrAmount")?.x,
                    self.hashed_constant("AlphaFalloffPower")?.x,
                    self.hashed_constant("AlphaFalloffBoost")?.x,
                    self.constant("FadeFactor")?.x,
                );
                source[1] = self.constant("Color")?;
                source[2] = pair(
                    Slot::hashed("Distortion2Speed"),
                    Slot::hashed("Distortion2Scale"),
                )?;
                source[3].x = self.hashed_constant("Distortion2Amount")?.x;
                source[3] = source[3].with_yz(self.constant("Color2Speed")?.xy());
                source[4] = source[4].with_xy(self.constant("Color2Scale")?.xy());
                source[4].z = self.constant("Color2Amount")?.x;
                source[4].w = self.constant("ReflectionAmount")?.x;
                vec![
                    self.hashed_texture(server, "DistortionMap2", "colorMap")?,
                    self.texture(server, "colorMap2", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap2", "colorMap")?,
                ]
            }
            IceBlizzard => {
                source[0] = pair(Named("AlphaScale"), Named("AlphaSpeed"))?;
                source[1].x = self.constant("hdrAmount")?.x;
                source[1].y = self.hashed_constant("AlphaFalloffPower")?.x;
                source[1].z = self.hashed_constant("AlphaFalloffBoost")?.x;
                source[2] = pair(Named("ColorSpeed"), Named("ColorScale"))?;
                source[3].x = self.constant("FadeFactor")?.x;
                source[3].y = self.constant("ReflectionAmount")?.x;
                source[3] = source[3].with_zw(self.constant("NormalScale")?.xy());
                source[4] = pair(Named("NormalHeight"), Slot::hashed("DistortionSpeed"))?;
                source[5] = source[5].with_xy(self.constant("distortionScale")?.xy());
                source[5].z = self.hashed_constant("DistortionAmount")?.x;
                vec![
                    self.texture(server, "normalMap", "normalMap")?,
                    self.hashed_texture(server, "DistortionMap", "colorMap")?,
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap", "colorMap")?,
                ]
            }
            IceStatic => {
                source[0] = pair(Named("AlphaScale"), Named("AlphaSpeed"))?;
                source[1].x = self.constant("hdrAmount")?.x;
                source[1].y = self.hashed_constant("AlphaFalloffPower")?.x;
                source[1].z = self.hashed_constant("AlphaFalloffBoost")?.x;
                source[2] = pair(Named("ColorSpeed"), Named("ColorScale"))?;
                source[3].x = self.constant("ReflectionAmount")?.x;
                source[3] = source[3].with_yz(self.constant("NormalScale")?.xy());
                source[4] = source[4].with_xy(self.constant("NormalHeight")?.xy());
                vec![
                    self.texture(server, "normalMap", "normalMap")?,
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap", "colorMap")?,
                ]
            }
            Tendril => {
                source[0] = source[0].with_xy(self.constant("AlphaScale")?.xy());
                source[0].z = self.constant("hdrAmount")?.x;
                source[1] = pair(Named("ColorSpeed"), Named("ColorScale"))?;
                source[2] = source[2].with_xy(self.constant("AlphaOffset")?.xy());
                source[3] = self.constant("Color")?;
                source[4] = source[4].with_xy(self.constant("ColorOffset")?.xy());
                vec![
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap2", "colorMap")?,
                    self.hashed_texture(server, "AlphaMap", "colorMap")?,
                ]
            }
            WaterReveal => {
                source[0].x = self.constant("WaterSpeed")?.x;
                source[0].y = self.hashed_constant("Leading_Edge_Brightness")?.x;
                source[1] =
                    source[1].with_xyz(self.hashed_constant("State_2_Leading_Edge_Color")?.xyz());
                source[2] = source[2].with_xyz(self.hashed_constant("State_2_Alteration")?.xyz());
                source[2].w = self.hashed_constant("ReflectionMultiplier")?.x;
                source[3].x = self.hashed_constant("WaterMultiplier")?.x;
                source[3] = source[3].with_yz(self.constant("WaterScale")?.xy());
                vec![
                    self.hashed_texture(server, "Temporal_Map", "colorMap")?,
                    self.texture(server, "normalMap", "normalMap")?,
                    self.hashed_texture(server, "Warp_Map", "colorMap")?,
                    self.texture(server, "NormalDetailMap", "normalMap")?,
                    self.texture(server, "colorMap", "colorMap")?,
                    self.texture(server, "SpecularAndGloss", "specularMap")?,
                ]
            }
            OrbScroll => {
                source[0] = source[0].with_xy(self.hashed_constant("Cycle_Direction")?.xy());
                source[0].z = self.constant("Cycle_Scale")?.x;
                source[0].w = self.hashed_constant("Reflection_Amount")?.x;
                source[1].x = self.constant("hdrAmount")?.x;
                vec![
                    self.texture(server, "colorMap", "colorMap")?,
                    self.hashed_texture(server, "Cycle_Map", "colorMap")?,
                ]
            }
        };
        Ok((
            NativeModelMaterial::Effect {
                program,
                textures,
                constants: NativeEffectModelConstants { source },
                probe: program.probe().then(|| reflection(probe)),
            },
            state,
        ))
    }
}
