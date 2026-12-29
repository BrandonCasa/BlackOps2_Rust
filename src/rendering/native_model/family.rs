//! Pipeline selection and per-draw requirements for each model family.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum NativeModelFamily {
    Map(crate::rendering::native_map::Layout),
    Objective,
    ProjectedDecal,
    Cornea,
    Effect(NativeEffectModelProgram),
    SourceCharacter(SourceCharacterProgram),
    SourceLit(SourceLitProgram),
    SmokePillar,
    Flag(bool),
    Canopy(bool),
    RevealDiffuse,
    MappedOcclusion {
        detail: bool,
        hero_lighting: bool,
    },
    Feather3Layer,
    Unlit3Layer {
        vertex_lit: bool,
        program: Unlit3LayerProgram,
    },
    FourLayers {
        vertex_lit: bool,
        fog: bool,
    },
    DetailDiffuse(bool),
    Unlit(NativeModelUnlitProgram),
    DecalMultiply,
    DecalAdd,
    TileBlend {
        specular: bool,
        vertex_lit: bool,
    },
    GeometricSpecular {
        vertex_lit: bool,
        transparent: bool,
    },
    ImplicitSpecular,
    VertexLitSpecular,
    VertexOcclusion(bool),
    Diffuse(bool),
    BlendedDiffuse(bool),
    AlphaDiffuse,
    GeometricDiffuse(GeometricProgram),
    NormalSpecular(NormalSpecularProgram),
    AlphaSpecular(bool),
    Reticle(NativeReticleProgram),
    Sonar,
    OpticLens,
    SingleLayer,
    Staff3Layer,
    Crystal3Layer(bool),
    Camo3Layer,
    PhongEmissive {
        program: EmissiveProgram,
        vertex_lit: bool,
    },
    Flicker,
    ClanTag,
    Cloth,
    TransparentPhong {
        player_icon: bool,
    },
    ClothReveal(bool),
    ZombieEyes,
}

impl NativeModelFamily {
    pub(super) fn vertex_buffers(self) -> Vec<VertexBufferLayout> {
        use crate::rendering::vertex::*;
        use NativeModelFamily::*;
        let attributes = match self {
            ProjectedDecal => vec![POSITION3],
            Objective => vec![POSITION3, UV, NORMAL],
            Unlit(_) | DecalMultiply | DecalAdd | SmokePillar => vec![POSITION3, COLOR, UV],
            ZombieEyes => vec![POSITION3, UV],
            family if family.geometric() => vec![POSITION3, COLOR, UV, NORMAL],
            _ => vec![POSITION, COLOR, UV, NORMAL, TANGENT],
        };
        let mut buffers = vec![buffer(32, attributes)];
        if self.vertex_lit() {
            buffers.push(buffer(4, vec![attribute(5, 0, VertexFormat::Unorm8x4)]));
        }
        buffers
    }

    pub(super) fn vertex_entry(self) -> &'static str {
        use NativeModelFamily::*;
        match self {
            Objective => "vertex_objective",
            ProjectedDecal => "vertex_projected",
            Cornea => "vertex_source_cornea",
            Effect(program) => program.entry_points().0,
            Map(_) | Feather3Layer => "vertex",
            Sonar => "vertex_sonar",
            Reticle(NativeReticleProgram::Static | NativeReticleProgram::Ui3d) => {
                "vertex_reticle_static"
            }
            Reticle(_) => "vertex_reticle_dynamic",
            SourceCharacter(SourceCharacterProgram::Ember) => "vertex_source_ember",
            SourceCharacter(SourceCharacterProgram::Glass) => "vertex_source_glass",
            SmokePillar => "vertex_smoke",
            Flag(_) => "vertex_flag",
            Canopy(_) => "vertex_canopy",
            Unlit3Layer {
                vertex_lit: true, ..
            } => "vertex_falloff_mlv",
            Unlit3Layer { .. } => "vertex_falloff",
            FourLayers { fog: true, .. } => "vertex_four_fog",
            FourLayers {
                vertex_lit: true, ..
            } => "vertex_four_mlv",
            FourLayers { .. } => "vertex_four_nofog",
            DecalAdd => "vertex_no_fog",
            Unlit(_) | DecalMultiply => "vertex_unlit",
            SingleLayer => "vertex_single",
            Crystal3Layer(true) => "vertex_crystal_mlv",
            family if family.geometric() && family.vertex_lit() => "vertex_geometric_mlv",
            family if family.vertex_lit() && family.scripted_vertex() => "vertex_scripted_mlv",
            family if family.vertex_lit() => "vertex_mlv",
            ZombieEyes => "vertex_eyes",
            Staff3Layer | Crystal3Layer(_) => "vertex_parallax",
            family if family.scripted_vertex() => "vertex_scripted",
            NormalSpecular(NormalSpecularProgram::Scrolling) => "vertex_scrolling",
            family if family.geometric() => "vertex_geometric",
            _ => "vertex",
        }
    }

    // Model draws always target the native UNORM scene. The display pass
    // handles conversion for sRGB editor and game-window destinations.
    pub(super) fn fragment_entry(self) -> &'static str {
        use NativeModelFamily::*;
        match self {
            Objective => "fragment_objective",
            ProjectedDecal => "fragment_projected",
            Cornea => "fragment_source_cornea",
            SourceCharacter(program) => {
                use SourceCharacterProgram::*;
                match program {
                    Fritz { cutout: false } => "fragment_source_fritz",
                    Fritz { cutout: true } => "fragment_source_fritz_cutout",
                    Ember => "fragment_source_ember",
                    Glass => "fragment_source_glass",
                    Hair => "fragment_source_hair",
                    Skin { cutout: false } => "fragment_skin",
                    Skin { cutout: true } => "fragment_source_skin_cutout",
                    ClothEmissive => "fragment_source_cloth_emission",
                    SkinEmissive => "fragment_source_skin_emission",
                    RevealEmissive { cutout: false } => "fragment_source_reveal_emission",
                    RevealEmissive { cutout: true } => "fragment_source_reveal_emission_cutout",
                }
            }
            Effect(program) => program.entry_points().1,
            Map(_) | Feather3Layer | ImplicitSpecular | VertexLitSpecular => "fragment",
            SourceLit(program) => {
                use SourceLitProgram::*;
                match program {
                    BlendedHero => "fragment_source_blended_hero",
                    GeometricHero => "fragment_source_geometric_hero",
                    NormalHero => "fragment_source_normal_hero",
                    CutoutHero => "fragment_source_cutout_hero",
                    ColorDetail => "fragment_source_color_detail",
                    CutoutNormalDetail => "fragment_source_normal_detail_cutout",
                    NormalDetail => "fragment_source_normal_detail",
                }
            }
            SmokePillar => "fragment_smoke",
            Flag(true) => "fragment_flag_detail",
            Flag(false) => "fragment_flag_web",
            Canopy(true) => "fragment_canopy_quasi",
            Canopy(false) => "fragment_canopy",
            RevealDiffuse => "fragment_reveal",
            MappedOcclusion {
                detail: true,
                hero_lighting: false,
            } => "fragment_weapon_detail",
            MappedOcclusion { detail: false, .. } => "fragment_mapped_occlusion",
            MappedOcclusion {
                detail: true,
                hero_lighting: true,
            } => "fragment_weapon_detail_hero",
            GeometricSpecular {
                transparent: false, ..
            } => "fragment_geometric_specular",
            GeometricSpecular {
                transparent: true, ..
            } => "fragment_geometric_specular_blended",
            VertexOcclusion(_) => "fragment_vertex_occlusion",
            BlendedDiffuse(_) => "fragment_blended_diffuse",
            GeometricDiffuse(program) => {
                use GeometricProgram::*;
                match program {
                    Blended(_) => "fragment_blended_geometric",
                    Diffuse | VertexLit => "fragment_geometric_diffuse",
                    AlphaTest => "fragment_geometric_alpha",
                    VertexOcclusion(_) => "fragment_geometric_occlusion",
                }
            }
            Diffuse(_)
            | TileBlend {
                specular: false, ..
            } => "fragment_diffuse",
            AlphaDiffuse => "fragment_alpha_diffuse",
            NormalSpecular(NormalSpecularProgram::Blended {
                unattenuated_reflection: false,
            }) => "fragment_specular_blended",
            NormalSpecular(NormalSpecularProgram::Blended {
                unattenuated_reflection: true,
            }) => "fragment_specular_blended_reflection",
            NormalSpecular(_) | TileBlend { specular: true, .. } => "fragment_specular",
            AlphaSpecular(_) => "fragment_alpha_specular",
            Unlit3Layer { program, .. } => {
                use Unlit3LayerProgram::*;
                match program {
                    Opaque => "fragment_falloff",
                    Coverage => "fragment_falloff_coverage",
                    Alpha => "fragment_falloff_alpha",
                    AlphaNoFalloff => "fragment_three_alpha",
                }
            }
            Crystal3Layer(_) => "fragment_crystal",
            Reticle(NativeReticleProgram::Dynamic) => "fragment_reticle_dynamic",
            Reticle(NativeReticleProgram::DynamicTwoColor) => "fragment_reticle_two_color",
            Reticle(NativeReticleProgram::Ui3d) => "fragment_reticle_ui3d",
            Reticle(NativeReticleProgram::Static) => "fragment_reticle_static",
            Sonar => "fragment_sonar",
            OpticLens => "fragment_optic",
            SingleLayer => "fragment_single",
            Staff3Layer => "fragment_staff",
            Camo3Layer => "fragment_camo",
            PhongEmissive { program, .. } => {
                use EmissiveProgram::*;
                match program {
                    ScriptedGlow => "fragment_disc",
                    Alcatraz => "fragment_emissive",
                    Transparent => "fragment_emissive_transparent",
                    ScriptMulti { alpha_test: true } => "fragment_emissive_multi",
                    ScriptMulti { alpha_test: false } => "fragment_emissive_multi_opaque",
                }
            }
            Unlit(program) => {
                use NativeModelUnlitProgram::*;
                match program {
                    Replace => "fragment_replace",
                    Multiply => "fragment_multiply",
                    Blend => "fragment_blend",
                    ViewmodelAdd => "fragment_viewmodel_add",
                    ViewmodelSqrtAlpha => "fragment_viewmodel_sqrt_alpha",
                    ViewmodelAlpha => "fragment_viewmodel_alpha",
                    ViewmodelOpaque => "fragment_viewmodel_opaque",
                    Add => "fragment_add",
                }
            }
            DecalMultiply => "fragment_decal_multiply",
            DecalAdd => "fragment_decal_add",
            DetailDiffuse(_) => "fragment_detail_diffuse",
            FourLayers { fog: false, .. } => "fragment_four_nofog",
            FourLayers { fog: true, .. } => "fragment_four_fog",
            ClanTag => "fragment_clan_tag",
            Flicker => "fragment_flicker",
            ClothReveal(false) => "fragment_cloth_reveal",
            ClothReveal(true) => "fragment_cloth_reveal_cutout",
            Cloth => "fragment_cloth",
            TransparentPhong { player_icon: false } => "fragment_viewmodel_transparent",
            TransparentPhong { player_icon: true } => "fragment_player_icon",
            ZombieEyes => "fragment_eyes",
        }
    }

    pub(super) fn draw_matrices(self) -> bool {
        if let Self::Map(layout) = self {
            return layout.matrices;
        }
        matches!(
            self,
            Self::Reticle(_) | Self::Sonar | Self::Objective | Self::ProjectedDecal
        )
    }

    fn geometric(self) -> bool {
        matches!(
            self,
            Self::Objective
                | Self::ProjectedDecal
                | Self::SourceLit(SourceLitProgram::GeometricHero)
                | Self::GeometricDiffuse(_)
                | Self::GeometricSpecular { .. }
                | Self::Unlit(_)
                | Self::DecalMultiply
                | Self::DecalAdd
                | Self::Canopy(_)
                | Self::SmokePillar
        )
    }

    pub(super) fn vertex_lit(self) -> bool {
        use NativeModelFamily::*;
        match self {
            Map(layout) => layout.vertex_lit,
            GeometricSpecular { vertex_lit, .. }
            | PhongEmissive { vertex_lit, .. }
            | TileBlend { vertex_lit, .. }
            | Unlit3Layer { vertex_lit, .. }
            | FourLayers { vertex_lit, .. } => vertex_lit,
            VertexLitSpecular
            | GeometricDiffuse(GeometricProgram::VertexLit)
            | NormalSpecular(NormalSpecularProgram::VertexLit) => true,
            GeometricDiffuse(
                GeometricProgram::VertexOcclusion(lit) | GeometricProgram::Blended(lit),
            )
            | Crystal3Layer(lit)
            | VertexOcclusion(lit)
            | DetailDiffuse(lit)
            | BlendedDiffuse(lit)
            | Diffuse(lit)
            | AlphaSpecular(lit) => lit,
            _ => false,
        }
    }

    pub(super) fn scripted_vertex(self) -> bool {
        matches!(
            self,
            Self::Cornea
                | Self::SourceCharacter(_)
                | Self::OpticLens
                | Self::SingleLayer
                | Self::Staff3Layer
                | Self::Crystal3Layer(_)
                | Self::Unlit3Layer { .. }
                | Self::Feather3Layer
                | Self::FourLayers { .. }
                | Self::Camo3Layer
                | Self::Cloth
                | Self::ClothReveal(_)
                | Self::ClanTag
                | Self::TransparentPhong { .. }
                | Self::Flicker
                | Self::PhongEmissive { .. }
                | Self::TileBlend { .. }
        )
    }

    pub(super) fn view_constants(self) -> bool {
        match self {
            Self::Effect(program) => program == NativeEffectModelProgram::WaterReveal,
            Self::MappedOcclusion { hero_lighting, .. } => hero_lighting,
            Self::SourceLit(_) => true,
            _ => self.scripted_vertex(),
        }
    }

    pub(super) fn script_inputs(self) -> bool {
        use NativeModelFamily::*;
        match self {
            Map(layout) => layout.script,
            Effect(program) => program.scripts(),
            SourceCharacter(program) => !matches!(
                program,
                SourceCharacterProgram::Glass | SourceCharacterProgram::Hair
            ),
            SingleLayer
            | Staff3Layer
            | Crystal3Layer(_)
            | Unlit3Layer { .. }
            | Feather3Layer
            | FourLayers { .. }
            | PhongEmissive {
                program: EmissiveProgram::ScriptedGlow | EmissiveProgram::ScriptMulti { .. },
                ..
            }
            | Cloth
            | ClothReveal(_)
            | ZombieEyes
            | Flicker => true,
            _ => false,
        }
    }

    pub(super) fn depth(self) -> bool {
        match self {
            Self::Map(layout) => layout.depth,
            Self::Effect(program) => program.depth(),
            Self::ProjectedDecal | Self::Feather3Layer | Self::SmokePillar => true,
            _ => false,
        }
    }

    pub(super) fn atlas(self) -> bool {
        if let Self::Map(layout) = self {
            return layout.grid || layout.lighting;
        }
        if let Self::Effect(program) = self {
            return program.probe();
        }
        !matches!(
            self,
            Self::Objective
                | Self::Reticle(_)
                | Self::Sonar
                | Self::ZombieEyes
                | Self::Unlit(_)
                | Self::DecalMultiply
                | Self::DecalAdd
                | Self::Feather3Layer
                | Self::SmokePillar
        )
    }

    // Several lit programs use only the spherical harmonics in the object
    // uniform. They still need an atlas slot, but no texture binding.
    pub(super) fn atlas_texture(self) -> bool {
        use NativeModelFamily::*;
        match self {
            Map(layout) => layout.lighting,
            Effect(program) => program.atlas_texture(),
            Canopy(_)
            | SingleLayer
            | Staff3Layer
            | Crystal3Layer(_)
            | Unlit3Layer { .. }
            | FourLayers { .. } => false,
            _ => self.atlas(),
        }
    }

    pub(super) fn reactive(self) -> bool {
        use NativeModelFamily::*;
        match self {
            Map(layout) => layout.animated,
            Effect(_)
            | Flicker
            | ClanTag
            | Flag(_)
            | Canopy(_)
            | SmokePillar
            | NormalSpecular(NormalSpecularProgram::Scrolling)
            | SourceCharacter(
                SourceCharacterProgram::Ember | SourceCharacterProgram::RevealEmissive { .. },
            )
            | Staff3Layer
            | Crystal3Layer(_)
            | Camo3Layer => true,
            _ => false,
        }
    }
}
