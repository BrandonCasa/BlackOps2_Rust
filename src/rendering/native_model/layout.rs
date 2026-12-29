//! Group 2 of each model shader. Only immutable descriptors are shared.
//! The renderer creates device-specific layouts in the pipeline cache.
use super::*;
use crate::rendering::material_group::{material_layout as material, sampled_layout, uniform};
use std::sync::{LazyLock, OnceLock};

const FRAGMENT: ShaderStages = ShaderStages::FRAGMENT;
const SHARED: ShaderStages = ShaderStages::VERTEX_FRAGMENT;
const LAYERS: [u32; 4] = [0, 2, 4, 6];
const CLOTH: [u32; 3] = [0, 2, 4];

fn parallax() -> BindGroupLayoutEntry {
    uniform::<NativeModelParallaxConstants>(12, FRAGMENT)
}

fn occlusion() -> BindGroupLayoutEntry {
    uniform::<Vec4>(8, FRAGMENT)
}

fn detail() -> BindGroupLayoutEntry {
    uniform::<Vec4>(18, FRAGMENT)
}

fn wind() -> BindGroupLayoutEntry {
    uniform::<Vec4>(17, ShaderStages::VERTEX)
}

impl NativeEffectModelProgram {
    fn material_layout(self) -> &'static BindGroupLayoutDescriptor {
        use NativeEffectModelProgram::*;
        // native_effect_model.wesl has seven planar slots and an optional cube.
        // Programs with the same inputs share one descriptor.
        let count = match self {
            LightSphere => 0,
            DistortOpaque | ScrollingFeather | ScrollingFalloff => 1,
            DistortAlpha | OrbScroll => 2,
            ElectricSphere | ElectricSphereAlpha | IceStatic | Tendril => 3,
            SkyPillar | IceBlizzard => 4,
            Portal | WaterReveal => 6,
            ElectricDisc => 7,
        };
        static LAYOUTS: [[OnceLock<BindGroupLayoutDescriptor>; 2]; 8] =
            [const { [const { OnceLock::new() }; 2] }; 8];
        let probe = self.probe();
        LAYOUTS[count][usize::from(probe)].get_or_init(|| {
            material(
                "original source effect-model inputs",
                (0..count as u32).map(|i| i * 2),
                probe.then_some(28),
                [uniform::<NativeEffectModelConstants>(31, SHARED)],
            )
        })
    }
}

impl SourceCharacterProgram {
    fn material_layout(self) -> &'static BindGroupLayoutDescriptor {
        static LAYOUTS: [OnceLock<BindGroupLayoutDescriptor>; 4] = [const { OnceLock::new() }; 4];
        let extras = self.extra_textures();
        LAYOUTS[extras].get_or_init(|| {
            material(
                "native source character material",
                CLOTH
                    .into_iter()
                    .chain([6, 10, 27].into_iter().take(extras)),
                Some(8),
                [uniform::<NativeSourceCharacterConstants>(26, SHARED)],
            )
        })
    }
}

impl NativeModelFamily {
    pub(super) fn material_layout(self) -> &'static BindGroupLayoutDescriptor {
        use NativeModelFamily::*;
        const LIT: &str = "native source-lit model inputs";
        const MAPPED: &str = "native model occlusion/detail inputs";
        const FLAG: &str = "native moving cloth";
        const TILE: &str = "original model tile blend";
        // LazyLock keeps each fixed layout local to its arm and prevents
        // accidentally capturing data from the first material that uses it.
        macro_rules! layout {
            ($init:expr) => {{
                static LAYOUT: LazyLock<BindGroupLayoutDescriptor> = LazyLock::new(|| $init);
                &*LAYOUT
            }};
        }
        match self {
            Map(layout) => layout.descriptor(),
            Effect(program) => program.material_layout(),
            SourceCharacter(program) => program.material_layout(),
            SourceLit(SourceLitProgram::GeometricHero) => {
                layout!(material(LIT, [0, 6], Some(4), [occlusion()]))
            }
            SourceLit(
                SourceLitProgram::ColorDetail
                | SourceLitProgram::NormalDetail
                | SourceLitProgram::CutoutNormalDetail,
            ) => layout!(material(
                LIT,
                [0, 2, 6, 10],
                Some(4),
                [occlusion(), detail()]
            )),
            SourceLit(_) => layout!(material(LIT, [0, 2, 6], Some(4), [occlusion()])),
            MappedOcclusion { detail: false, .. } => {
                layout!(material(MAPPED, [0, 2, 6, 14], Some(4), []))
            }
            MappedOcclusion { detail: true, .. } => {
                layout!(material(MAPPED, [0, 2, 6, 10, 14], Some(4), [detail()]))
            }
            Flag(false) => layout!(material(FLAG, [0, 6], Some(4), [occlusion(), wind()])),
            Flag(true) => layout!(material(
                FLAG,
                [0, 2, 6, 10],
                Some(4),
                [occlusion(), wind(), uniform::<Vec4>(12, FRAGMENT)]
            )),
            TileBlend {
                specular: false, ..
            } => layout!(material(
                TILE,
                (0..12).step_by(2),
                None,
                [uniform::<NativeModelTileConstants>(18, SHARED)]
            )),
            TileBlend { specular: true, .. } => layout!(material(
                TILE,
                (0..16).step_by(2),
                Some(16),
                [uniform::<NativeModelTileConstants>(18, SHARED)]
            )),
            Canopy(_) => layout!(sampled_layout(
                "native canopy",
                SHARED,
                [0],
                None,
                [uniform::<NativeModelCanopyConstants>(16, SHARED)],
            )),
            RevealDiffuse => layout!(material(
                "model alpha reveal",
                [0, 2],
                None,
                [uniform::<Vec4>(13, FRAGMENT)],
            )),
            FourLayers { .. } => layout!(material(
                "native four-layer model",
                LAYERS,
                Some(8),
                [uniform::<NativeModelFourLayerConstants>(15, SHARED)],
            )),
            DetailDiffuse(_) => layout!(material(
                "native model detail normal",
                [0, 2, 10],
                None,
                [uniform::<Vec4>(12, FRAGMENT)],
            )),
            Unlit(NativeModelUnlitProgram::Multiply)
            | DecalMultiply
            | DecalAdd
            | GeometricDiffuse(_)
            | ProjectedDecal
            | ZombieEyes => layout!(material(
                "native model geometric diffuse texture",
                [0],
                None,
                [],
            )),
            Unlit(_) => layout!(material(
                "native unlit model color and scale",
                [0],
                None,
                [uniform::<Vec4>(2, FRAGMENT)],
            )),
            ImplicitSpecular | VertexLitSpecular | VertexOcclusion(_) => {
                layout!(material("native model textures", [0, 2], Some(4), []))
            }
            Diffuse(_) | BlendedDiffuse(_) | AlphaDiffuse => {
                layout!(material("native model diffuse textures", [0, 2], None, []))
            }
            GeometricSpecular { .. } => layout!(material(
                "native geometric specular textures and occlusion",
                [0, 6],
                Some(4),
                [occlusion()],
            )),
            Objective => layout!(material(
                "native objective inputs",
                [0],
                None,
                [uniform::<NativeSourceCharacterConstants>(26, FRAGMENT)],
            )),
            Cornea => layout!(sampled_layout(
                "native cornea inputs",
                SHARED,
                [0, 2],
                None,
                [uniform::<NativeSourceCharacterConstants>(26, SHARED)],
            )),
            NormalSpecular(_) | AlphaSpecular(_) => layout!(material(
                "native model explicit specular textures and occlusion",
                [0, 2, 6],
                Some(4),
                [occlusion()],
            )),
            SmokePillar => layout!(material(
                "original smoke pillar inputs",
                [0, 2, 4, 6, 8, 10],
                None,
                [uniform::<NativeModelSmokeConstants>(13, FRAGMENT)],
            )),
            Feather3Layer => layout!(material("native plinth layers", CLOTH, None, [parallax()])),
            Unlit3Layer { .. } => layout!(material(
                "native three-layer falloff",
                CLOTH,
                Some(8),
                [parallax()],
            )),
            Crystal3Layer(_) => layout!(material(
                "native crystal original three layers",
                LAYERS,
                Some(8),
                [parallax()],
            )),
            Sonar => layout!(material(
                "native MMS authored noise and lookup",
                [0, 2],
                None,
                [uniform::<NativeSonarConstants>(26, FRAGMENT)],
            )),
            Reticle(NativeReticleProgram::Ui3d) => layout!(material(
                "native UI3D reticle authored noise",
                [0],
                None,
                [uniform::<NativeReticleConstants>(26, FRAGMENT)],
            )),
            Reticle(_) => layout!(sampled_layout(
                "native reticle material",
                SHARED,
                [0, 2],
                None,
                [uniform::<NativeReticleConstants>(26, SHARED)],
            )),
            OpticLens => layout!(material(
                "native optic lens",
                LAYERS,
                Some(8),
                [uniform::<Vec4>(24, FRAGMENT)],
            )),
            SingleLayer => layout!(material(
                "native single parallax layer",
                [0],
                Some(8),
                [uniform::<NativeModelSingleLayerConstants>(25, SHARED)],
            )),
            Staff3Layer => layout!(material(
                "native staff charge layers",
                [0, 2, 4, 6, 10],
                Some(8),
                [parallax(), uniform::<Vec4>(23, FRAGMENT)],
            )),
            Camo3Layer => layout!(material(
                "native selected weapon camo original three layers",
                [0, 2, 4, 6, 10],
                Some(8),
                [
                    parallax(),
                    uniform::<NativeModelCamoParameters>(14, FRAGMENT)
                ],
            )),
            PhongEmissive { .. } => layout!(material(
                "native crypt disc emissive tomb inputs",
                LAYERS,
                Some(8),
                [uniform::<NativeModelEmissiveConstants>(13, FRAGMENT)],
            )),
            ClanTag => layout!(material(
                "native clan tag atlas inputs",
                CLOTH,
                Some(8),
                [uniform::<NativeClanTagConstants>(19, FRAGMENT)],
            )),
            Flicker => layout!(material(
                "native emissive flicker inputs",
                LAYERS,
                Some(8),
                [uniform::<NativeFlickerConstants>(20, FRAGMENT)],
            )),
            ClothReveal(_) => layout!(material(
                "native cloth reveal inputs",
                LAYERS,
                Some(8),
                [uniform::<NativeClothRevealConstants>(22, FRAGMENT)],
            )),
            Cloth => layout!(material(
                "native character cloth inputs",
                CLOTH,
                Some(8),
                []
            )),
            TransparentPhong { .. } => layout!(material(
                "native Phong material controls",
                CLOTH,
                Some(8),
                [uniform::<Vec4>(21, FRAGMENT)],
            )),
        }
    }
}

#[test]
fn effect_inputs_distinguish_probes_from_plain_textures() {
    use NativeEffectModelProgram::*;
    let probe = |program: NativeEffectModelProgram| {
        program
            .material_layout()
            .entries
            .iter()
            .find(|e| e.binding == 28)
    };
    for (planar, lit) in [
        (DistortAlpha, OrbScroll),
        (Tendril, IceStatic),
        (SkyPillar, IceBlizzard),
        (Portal, WaterReveal),
    ] {
        assert!(probe(planar).is_none());
        assert!(matches!(
            probe(lit).unwrap().ty,
            BindingType::Texture {
                view_dimension: TextureViewDimension::Cube,
                ..
            }
        ));
    }
    assert_eq!(LightSphere.material_layout().entries.len(), 1);
    assert_eq!(ElectricDisc.material_layout().entries.len(), 15);
}
