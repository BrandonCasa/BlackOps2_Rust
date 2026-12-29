//! Translate material inputs into the ordered image slots, uniforms and
//! pipeline keys shared by the static and skinned model paths.
use super::*;

impl NativeModelMaterial {
    pub(crate) fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.textures().map(|(_, (image, _))| image)
    }

    /// Bindings are sparse and several programs put the normal map first.
    /// Preserve source order for the raster pass and the ray tracing atlas.
    pub(super) fn textures<'a>(&'a self) -> impl Iterator<Item = (u32, &'a MaterialTexture)> {
        use NativeModelMaterial::*;
        // Up to eight image/sampler pairs and one reflection probe.
        let mut bindings = [None; 9];
        let mut free = bindings.iter_mut();
        let mut bind = |index: u32, texture: &'a MaterialTexture| {
            *free.next().expect("model texture binding limit") = Some((index, texture));
        };
        match self {
            Map(material) => bindings = material.bindings(),
            Objective { base, .. }
            | ProjectedDecal(base)
            | Canopy { base, .. }
            | GeometricDiffuse { base, .. }
            | Unlit { base, .. }
            | DecalMultiply(base)
            | DecalAdd(base)
            | ZombieEyes(base)
            | Ui3dReticle { noise: base, .. } => bind(0, base),
            Cornea { normal, mask, .. } => {
                bind(0, normal);
                bind(2, mask);
            }
            Effect {
                textures, probe, ..
            } => {
                for (i, texture) in textures.iter().enumerate() {
                    bind(i as u32 * 2, texture);
                }
                if let Some(probe) = probe {
                    bind(28, probe);
                }
            }
            SourceCharacter {
                base,
                specular,
                emission,
                mask,
                reveal,
                ..
            } => {
                bind(0, &base.normal_map);
                bind(2, &base.color_map);
                bind(4, specular);
                // The first available extra map always occupies slot 6.
                let mut layers = [emission, mask, reveal].into_iter().flatten();
                if let Some(first) = layers.next() {
                    bind(6, first);
                }
                bind(8, &base.reflection_probe);
                for (index, layer) in [10, 27].into_iter().zip(layers) {
                    bind(index, layer);
                }
            }
            SourceLit {
                color,
                normal,
                specular,
                probe,
                detail,
                ..
            } => {
                bind(0, color);
                if let Some(normal) = normal {
                    bind(2, normal);
                }
                bind(4, probe);
                bind(6, specular);
                if let Some(detail) = detail {
                    bind(10, detail);
                }
            }
            SmokePillar { textures, .. } | TileBlend { textures, .. } => {
                for (i, texture) in textures.iter().enumerate() {
                    bind(i as u32 * 2, texture);
                }
                if let TileBlend {
                    specular: Some(specular),
                    ..
                } = self
                {
                    bind(12, &specular.layers[0]);
                    bind(14, &specular.layers[1]);
                    bind(16, &specular.probe);
                }
            }
            Flag {
                textures, detail, ..
            } => {
                bind(0, &textures[0]);
                bind(6, &textures[1]);
                bind(4, &textures[2]);
                if let Some(detail) = detail {
                    bind(2, &detail.normal_map);
                    bind(10, &detail.detail_map);
                }
            }
            MappedOcclusion {
                base, specular_map, ..
            }
            | NormalSpecular {
                base, specular_map, ..
            }
            | AlphaSpecular {
                base, specular_map, ..
            } => {
                bind(0, &base.color_map);
                bind(2, &base.normal_map);
                bind(4, &base.reflection_probe);
                bind(6, specular_map);
                if let MappedOcclusion {
                    occlusion_map,
                    detail,
                    ..
                } = self
                {
                    bind(14, occlusion_map);
                    if let Some(detail) = detail {
                        bind(10, &detail.map);
                    }
                }
            }
            Feather3Layer { layers, .. } | Unlit3Layer { layers, .. } => {
                for (i, layer) in layers.iter().enumerate() {
                    bind(i as u32 * 2, layer);
                }
                if let Unlit3Layer { probe, .. } = self {
                    bind(8, probe);
                }
            }
            FourLayers { layers, probe, .. }
            | OpticLens {
                textures: layers,
                probe,
                ..
            } => {
                for (i, layer) in layers.iter().enumerate() {
                    bind(i as u32 * 2, layer);
                }
                bind(8, probe);
            }
            DetailDiffuse { base, .. }
            | RevealDiffuse { base, .. }
            | Diffuse(base, _)
            | BlendedDiffuse(base, _)
            | AlphaDiffuse(base) => {
                bind(0, &base.color_map);
                bind(2, &base.normal_map);
                if let DetailDiffuse { detail_map, .. } = self {
                    bind(10, detail_map);
                }
            }
            ImplicitSpecular(base) | VertexLitSpecular(base) | VertexOcclusion(base, _) => {
                bind(0, &base.color_map);
                bind(2, &base.normal_map);
                bind(4, &base.reflection_probe);
            }
            GeometricSpecular {
                base,
                specular_map,
                reflection_probe,
                ..
            } => {
                bind(0, base);
                bind(4, reflection_probe);
                bind(6, specular_map);
            }
            Sonar { textures, .. } | Reticle { textures, .. } => {
                bind(0, &textures[0]);
                bind(2, &textures[1]);
            }
            SingleLayer { layer, probe, .. } => {
                bind(0, layer);
                bind(8, probe);
            }
            Staff3Layer { textures, .. }
            | Crystal3Layer { textures, .. }
            | Camo3Layer { textures, .. } => {
                bind(0, &textures.normal_map);
                for (index, layer) in textures.layers.iter().enumerate() {
                    bind(2 + index as u32 * 2, layer);
                }
                bind(8, &textures.reflection_probe);
                match self {
                    Staff3Layer { off, .. } => bind(10, off),
                    Camo3Layer {
                        weapon_normal_map, ..
                    } => bind(10, weapon_normal_map),
                    _ => {}
                }
            }
            PhongEmissive {
                base, specular_map, ..
            }
            | ClothReveal {
                base, specular_map, ..
            }
            | Flicker {
                base,
                flicker_map: specular_map,
                ..
            }
            | Cloth { base, specular_map }
            | TransparentPhong {
                base, specular_map, ..
            } => {
                bind(0, &base.normal_map);
                bind(2, &base.color_map);
                bind(4, specular_map);
                match self {
                    PhongEmissive { glow_map, .. } => bind(6, glow_map),
                    Flicker { emissive_map, .. } => bind(6, emissive_map),
                    ClothReveal { temporal_map, .. } => bind(6, temporal_map),
                    _ => {}
                }
                bind(8, &base.reflection_probe);
            }
            ClanTag {
                base, detail_map, ..
            } => {
                bind(0, &base.normal_map);
                bind(2, detail_map);
                bind(4, &base.color_map);
                bind(8, &base.reflection_probe);
            }
        }
        bindings.into_iter().flatten()
    }

    pub(super) fn uniforms(&self, out: &mut crate::rendering::material_group::UniformWriter) {
        use NativeModelMaterial::*;
        match self {
            Map(material) => out.bind(24, &material.constants),
            Effect { constants, .. } => out.bind(31, constants),
            Unlit {
                program, scale_rgb, ..
            } => {
                if *program != NativeModelUnlitProgram::Multiply {
                    out.bind(2, scale_rgb);
                }
            }
            Canopy { constants, .. } => out.bind(16, constants),
            RevealDiffuse { reveal, .. } => out.bind(13, reveal),
            Flag {
                params,
                detail,
                occlusion_amount,
                ..
            } => {
                out.bind(8, occlusion_amount);
                if let Some(detail) = detail {
                    out.bind(12, &detail.scale);
                }
                out.bind(17, params);
            }
            DetailDiffuse { detail_scale, .. } => out.bind(12, detail_scale),
            FourLayers { constants, .. } => out.bind(15, constants),
            TileBlend { constants, .. } => out.bind(18, constants),
            SmokePillar { constants, .. } => out.bind(13, constants),
            SourceLit {
                occlusion,
                detail,
                detail_parameters,
                ..
            } => {
                out.bind(8, occlusion);
                if detail.is_some() {
                    out.bind(18, detail_parameters);
                }
            }
            MappedOcclusion { detail, .. } => {
                if let Some(detail) = detail {
                    out.bind(18, &detail.parameters);
                }
            }
            GeometricSpecular {
                occlusion_amount, ..
            }
            | NormalSpecular {
                occlusion_amount, ..
            }
            | AlphaSpecular {
                occlusion_amount, ..
            } => out.bind(8, occlusion_amount),
            Feather3Layer { constants, .. }
            | Unlit3Layer { constants, .. }
            | Crystal3Layer { constants, .. } => out.bind(12, constants),
            Staff3Layer {
                constants,
                emission_on,
                ..
            } => {
                out.bind(12, constants);
                out.bind(23, emission_on);
            }
            Camo3Layer {
                constants,
                weapon_param6,
                metal,
                ..
            } => {
                assert!(
                    weapon_param6.is_finite() && weapon_param6.x != 0. && weapon_param6.y != 0.,
                    "selected original camo requires its actual delivered weaponParam6"
                );
                out.bind(12, constants);
                out.bind(
                    14,
                    &NativeModelCamoParameters {
                        weapon_param6: *weapon_param6,
                        metal: u32::from(*metal),
                    },
                );
            }
            SourceCharacter { constants, .. }
            | Objective { constants, .. }
            | Cornea { constants, .. } => out.bind(26, constants),
            ClothReveal { constants, .. } => out.bind(22, constants),
            TransparentPhong { controls, .. } => out.bind(21, controls),
            Flicker { constants, .. } => out.bind(20, constants),
            ClanTag { constants, .. } => out.bind(19, constants),
            PhongEmissive { constants, .. } => out.bind(13, constants),
            Sonar { constants, .. } => out.bind(26, constants),
            Reticle { constants, .. } | Ui3dReticle { constants, .. } => out.bind(26, constants),
            OpticLens { controls, .. } => out.bind(24, controls),
            SingleLayer { constants, .. } => out.bind(25, constants),
            ProjectedDecal(_)
            | DecalMultiply(_)
            | DecalAdd(_)
            | ImplicitSpecular(_)
            | VertexLitSpecular(_)
            | VertexOcclusion(..)
            | Diffuse(..)
            | BlendedDiffuse(..)
            | AlphaDiffuse(_)
            | GeometricDiffuse { .. }
            | Cloth { .. }
            | ZombieEyes(_) => {}
        }
    }

    pub(super) fn family(&self) -> NativeModelFamily {
        use NativeModelFamily::*;
        match self {
            Self::Map(material) => Map(material.layout),
            Self::Objective { .. } => Objective,
            Self::ProjectedDecal(_) => ProjectedDecal,
            Self::Cornea { .. } => Cornea,
            Self::Effect { program, .. } => Effect(*program),
            Self::SourceCharacter { program, .. } => SourceCharacter(*program),
            Self::SourceLit { program, .. } => SourceLit(*program),
            Self::SmokePillar { .. } => SmokePillar,
            Self::Flag { detail, .. } => Flag(detail.is_some()),
            Self::Canopy { quasi, .. } => Canopy(*quasi),
            Self::RevealDiffuse { .. } => RevealDiffuse,
            Self::MappedOcclusion { detail, .. } => MappedOcclusion {
                detail: detail.is_some(),
                hero_lighting: detail.as_ref().is_some_and(|detail| detail.hero_lighting),
            },
            Self::Feather3Layer { .. } => Feather3Layer,
            Self::Unlit3Layer {
                vertex_lit,
                program,
                ..
            } => Unlit3Layer {
                vertex_lit: *vertex_lit,
                program: *program,
            },
            Self::FourLayers {
                vertex_lit, fog, ..
            } => FourLayers {
                vertex_lit: *vertex_lit,
                fog: *fog,
            },
            Self::DetailDiffuse { vertex_lit, .. } => DetailDiffuse(*vertex_lit),
            Self::Unlit { program, .. } => Unlit(*program),
            Self::DecalMultiply(_) => DecalMultiply,
            Self::DecalAdd(_) => DecalAdd,
            Self::TileBlend {
                specular,
                vertex_lit,
                ..
            } => TileBlend {
                specular: specular.is_some(),
                vertex_lit: *vertex_lit,
            },
            Self::ImplicitSpecular(_) => ImplicitSpecular,
            Self::VertexLitSpecular(_) => VertexLitSpecular,
            Self::VertexOcclusion(_, vertex_lit) => VertexOcclusion(*vertex_lit),
            Self::Diffuse(_, vertex_lit) => Diffuse(*vertex_lit),
            Self::BlendedDiffuse(_, vertex_lit) => BlendedDiffuse(*vertex_lit),
            Self::AlphaDiffuse(_) => AlphaDiffuse,
            Self::GeometricDiffuse { program, .. } => GeometricDiffuse(*program),
            Self::GeometricSpecular {
                vertex_lit,
                transparent,
                ..
            } => GeometricSpecular {
                vertex_lit: *vertex_lit,
                transparent: *transparent,
            },
            Self::NormalSpecular { program, .. } => NormalSpecular(*program),
            Self::AlphaSpecular { vertex_lit, .. } => AlphaSpecular(*vertex_lit),
            Self::Crystal3Layer { vertex_lit, .. } => Crystal3Layer(*vertex_lit),
            Self::Ui3dReticle { .. } => Reticle(NativeReticleProgram::Ui3d),
            Self::Sonar { .. } => Sonar,
            Self::Reticle { program, .. } => Reticle(*program),
            Self::OpticLens { .. } => OpticLens,
            Self::SingleLayer { .. } => SingleLayer,
            Self::Staff3Layer { .. } => Staff3Layer,
            Self::Camo3Layer { .. } => Camo3Layer,
            Self::PhongEmissive {
                program,
                vertex_lit,
                ..
            } => PhongEmissive {
                program: *program,
                vertex_lit: *vertex_lit,
            },
            Self::Flicker { .. } => Flicker,
            Self::ClanTag { .. } => ClanTag,
            Self::Cloth { .. } => Cloth,
            Self::TransparentPhong { player_icon, .. } => TransparentPhong {
                player_icon: *player_icon,
            },
            Self::ClothReveal { alpha_test, .. } => ClothReveal(*alpha_test),
            Self::ZombieEyes(_) => ZombieEyes,
        }
    }
}
