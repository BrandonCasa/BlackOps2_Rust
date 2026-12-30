use super::material::MaterialTexture;
use super::native_effect::{ExtractedEffectView, effect_scene_layout};
use super::uniform_group::{Bindings, Group};
use bevy::{
    asset::{RenderAssetUsages, UntypedAssetId},
    camera::visibility::{self, VisibilityClass},
    core_pipeline::core_3d::{Opaque3d, Opaque3dBatchSetKey, Opaque3dBinKey},
    ecs::{
        query::{QueryItem, ROQueryItem},
        system::{SystemParamItem, lifetimeless::SRes},
    },
    mesh::VertexBufferLayout,
    platform::collections::HashMap,
    prelude::*,
    render::{
        GpuResourceAppExt, Render, RenderApp, RenderSystems,
        batching::{
            gpu_preprocessing::{GpuPreprocessingMode, GpuPreprocessingSupport},
            sort_binned_render_phase,
        },
        camera::ExtractedCamera,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        mesh::allocator::MeshSlabs,
        render_asset::{
            AssetExtractionError, PrepareAssetError, RenderAsset, RenderAssetPlugin, RenderAssets,
        },
        render_phase::{
            AddRenderCommand, BinnedRenderPhase, BinnedRenderPhaseType, DrawFunctionId,
            DrawFunctions, InputUniformIndex, PhaseItem, RenderCommand, RenderCommandResult,
            SetItemPipeline, TrackedRenderPass, ViewBinnedRenderPhases,
        },
        render_resource::{binding_types::uniform_buffer, *},
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        sync_component::SyncComponent,
        sync_world::{MainEntity, MainEntityHashMap, RenderEntity},
        texture::GpuImage,
        uniform::{ComponentUniforms, DynamicUniformIndex, UniformComponentPlugin},
        view::{
            ExtractedView, RenderVisibleEntities, RetainedViewEntity, ViewDepthStencilTexture,
            ViewTarget,
        },
    },
    shader::load_shader_library,
};

#[derive(Asset, TypePath, Clone)]
pub struct NativeWorldGeometry {
    pub primary: std::sync::Arc<[u8]>,
    pub auxiliary: Vec<u8>,
    pub indices: std::sync::Arc<[u8]>,
    pub vertex_stride: u64,
}

pub(crate) struct PreparedNativeGeometry {
    pub(crate) primary: Buffer,
    auxiliary: Option<Buffer>,
    pub(crate) indices: Buffer,
    vertex_stride: u64,
}

impl RenderAsset for PreparedNativeGeometry {
    type SourceAsset = NativeWorldGeometry;
    type Param = SRes<RenderDevice>;

    fn asset_usage(_: &Self::SourceAsset) -> RenderAssetUsages {
        RenderAssetUsages::RENDER_WORLD
    }

    fn take_gpu_data(
        source: &mut Self::SourceAsset,
        _: Option<&Self>,
    ) -> Result<Self::SourceAsset, AssetExtractionError> {
        if source.primary.is_empty() {
            return Err(AssetExtractionError::AlreadyExtracted);
        }
        Ok(NativeWorldGeometry {
            primary: std::mem::take(&mut source.primary),
            auxiliary: std::mem::take(&mut source.auxiliary),
            indices: std::mem::take(&mut source.indices),
            vertex_stride: source.vertex_stride,
        })
    }

    fn byte_len(source: &Self::SourceAsset) -> Option<usize> {
        Some(source.primary.len() + source.auxiliary.len() + source.indices.len())
    }

    fn prepare_asset(
        source: Self::SourceAsset,
        _: AssetId<Self::SourceAsset>,
        device: &mut SystemParamItem<Self::Param>,
        _: Option<&Self>,
    ) -> Result<Self, PrepareAssetError<Self::SourceAsset>> {
        assert!(
            !source.primary.is_empty(),
            "native world primary stream is empty"
        );
        assert!(
            !source.indices.is_empty() && source.indices.len().is_multiple_of(2),
            "native world indices must contain complete Uint16 elements"
        );
        let upload = |label, contents, usage| {
            device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let ray_usage = if source.vertex_stride == 32 && super::hybrid::enabled() {
            BufferUsages::BLAS_INPUT
        } else {
            BufferUsages::empty()
        };
        Ok(Self {
            vertex_stride: source.vertex_stride,
            primary: upload(
                "native world primary vertices",
                &source.primary,
                BufferUsages::VERTEX | ray_usage,
            ),
            auxiliary: (!source.auxiliary.is_empty()).then(|| {
                upload(
                    "native world auxiliary vertices",
                    &source.auxiliary,
                    BufferUsages::VERTEX,
                )
            }),
            indices: upload(
                "native world Uint16 indices",
                &source.indices,
                BufferUsages::INDEX | ray_usage,
            ),
        })
    }
}

/// Positions use eye-relative inches. Falloffs are negative inverse radii.
#[derive(Clone, Copy, Default, ShaderType)]
pub struct NativeOmniLights {
    pub position_x: Vec4,
    pub position_y: Vec4,
    pub position_z: Vec4,
    pub falloffs: Vec4,
    pub reds: Vec4,
    pub greens: Vec4,
    pub blues: Vec4,
    pub enabled: Vec4,
}

/// Source camera matrices use rows.
#[derive(Component, Clone, Copy, Default, ShaderType, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct NativeWorldScene {
    pub view_projection_rows: [Vec4; 4],
    pub inverse_view_rows: [Vec4; 3],
    pub fog_color: Vec4,
    pub fog_consts: Vec4,
    pub fog_consts2: Vec4,
    pub sun_fog_dir: Vec4,
    pub sun_fog_color: Vec4,
    pub sun_fog: Vec4,
    pub hdr_control0: Vec4,
    pub game_time: Vec4,
    pub sun_position: Vec4,
    pub sun_diffuse: Vec4,
    pub omni_lights: NativeOmniLights,
    pub camera_origin: Vec3,
    pub texture_mip_scale: f32,
}

// Bevy retains extracted components until removal. A new render entity also
// needs the current value, even if the source itself hasn't changed.
pub(super) type ChangedForRender<T> = Or<(Changed<T>, Changed<RenderEntity>)>;

#[derive(Component, Clone, Copy, PartialEq, ShaderType, ExtractComponent)]
#[extract_app(RenderApp)]
#[extract_component_filter(ChangedForRender<Self>)]
pub struct NativeWorldObject {
    pub world_rows: [Vec4; 4],
    pub reflection_lighting_sh0: Vec4,
    pub reflection_lighting_sh1: Vec4,
    pub reflection_lighting_sh2: Vec4,
    pub color: Vec4,
    pub primary: [Vec4; 4],
}

#[derive(Clone)]
pub struct NativeWorldTextures {
    pub color_map: MaterialTexture,
    pub normal_map: MaterialTexture,
    pub lightmap_secondary: MaterialTexture,
    pub reflection_probe: MaterialTexture,
}

#[derive(Clone)]
pub struct NativeWorldLayerTextures {
    pub color_map: MaterialTexture,
    pub normal_map: MaterialTexture,
}

#[derive(Clone)]
pub struct NativeWorldSpecularLayerTextures {
    pub layer: NativeWorldLayerTextures,
    pub specular_map: MaterialTexture,
}

#[derive(Clone)]
pub struct NativeWorldSpecularTextures {
    pub base: NativeWorldTextures,
    pub specular_map: MaterialTexture,
}

#[derive(Clone)]
pub struct NativeWorldColorLayerTextures {
    pub base: NativeWorldTextures,
    pub color_map: MaterialTexture,
}

#[derive(Clone)]
pub struct NativeWorldDiffuseTextures {
    pub color_map: MaterialTexture,
    pub normal_map: MaterialTexture,
    pub lightmap_secondary: MaterialTexture,
}

#[derive(Clone)]
pub struct NativeWorldGeometricSpecularTextures {
    pub color_map: MaterialTexture,
    pub specular_map: MaterialTexture,
    pub lightmap_secondary: MaterialTexture,
    pub reflection_probe: MaterialTexture,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum NativeWorldPass {
    Opaque,
    EmissiveOpaque,
    Translucent,
    QuasiOpaque,
    RefractiveOpaque,
}

#[derive(Clone, Copy)]
pub enum NativeUnlitProgram {
    Replace,
    Add,
    DecalAdd,
    DecalMultiply,
}

#[derive(Clone, Copy, ShaderType)]
pub struct NativeWorldParallaxLayer {
    pub scale_offset: Vec4,
    pub scroll_alpha_hdr: Vec4,
    pub rotation_origin: Vec4,
    pub depth: Vec4,
}

#[derive(Clone, Copy, ShaderType)]
pub struct NativeLavaConstants {
    pub layers: [NativeWorldParallaxLayer; 3],
}

#[derive(Clone, Copy, ShaderType)]
pub struct NativeEmberConstants {
    pub scale_direction_max: Vec4,
    pub min_seed: Vec4,
}

#[derive(Asset, TypePath, Clone)]
pub enum NativeWorldMaterial {
    Map(Box<super::native_map::MapMaterial>),
    Ember {
        base: NativeWorldTextures,
        super_map: MaterialTexture,
        ember_map: MaterialTexture,
        constants: NativeEmberConstants,
    },
    Lava {
        layers: [MaterialTexture; 3],
        constants: NativeLavaConstants,
    },
    Wallbuy {
        color_map: MaterialTexture,
        constants: NativeWorldParallaxLayer,
    },
    Unlit {
        program: NativeUnlitProgram,
        color_map: MaterialTexture,
        scale_rgb: Option<Vec4>,
    },
    GeometricGloss {
        color_map: MaterialTexture,
        lightmap_secondary: MaterialTexture,
        reflection_probe: MaterialTexture,
    },
    GeometricDiffuse {
        color_map: MaterialTexture,
        lightmap_secondary: MaterialTexture,
    },
    Lightmapped(NativeWorldTextures),
    Diffuse(NativeWorldDiffuseTextures),
    RevealDiffuse {
        base: NativeWorldDiffuseTextures,
        alpha_reveal_parms: Vec4,
    },
    NormalSpecular {
        base: NativeWorldTextures,
        specular_map: MaterialTexture,
    },
    RevealNormalSpecular {
        base: NativeWorldTextures,
        specular_map: MaterialTexture,
        alpha_reveal_parms: Vec4,
    },
    GeometricSpecular(NativeWorldGeometricSpecularTextures),
    DiffuseColorMultiply {
        base: NativeWorldDiffuseTextures,
        color_map: MaterialTexture,
        second_layer: Option<MaterialTexture>,
    },
    ColorMultiply(NativeWorldColorLayerTextures),
    ColorBlend(NativeWorldColorLayerTextures),
    ColorAdd(NativeWorldColorLayerTextures),
    Layered {
        hard_select: bool,
        base: NativeWorldTextures,
        layer: NativeWorldLayerTextures,
    },
    RevealLayered {
        base: NativeWorldTextures,
        layer: NativeWorldLayerTextures,
        alpha_reveal_parms1: Vec4,
    },
    SpecularLayered {
        base: NativeWorldTextures,
        layer: NativeWorldLayerTextures,
        layer_specular_map: MaterialTexture,
    },
    RevealSpecularLayered {
        base: NativeWorldTextures,
        layer: NativeWorldLayerTextures,
        layer_specular_map: MaterialTexture,
        alpha_reveal_parms1: Vec4,
    },
    DiffuseLayerMultiply {
        base: NativeWorldDiffuseTextures,
        layer1: NativeWorldLayerTextures,
        color_map2: MaterialTexture,
        alpha_reveal_parms1: Option<Vec4>,
    },
    LayerAdd {
        base: NativeWorldTextures,
        layer1: NativeWorldLayerTextures,
        color_map2: MaterialTexture,
    },
    RevealOverlay {
        additive: bool,
        multiply3: Option<MaterialTexture>,
        base: NativeWorldTextures,
        layer1: NativeWorldSpecularLayerTextures,
        color_map2: MaterialTexture,
        alpha_reveal_parms1: Vec4,
    },
    ColorOverlays {
        base: NativeWorldTextures,
        color_map1: MaterialTexture,
        color_map2: MaterialTexture,
        add_multiply: bool,
    },
    ColorThreeLayer {
        base: NativeWorldTextures,
        color_map1: MaterialTexture,
        layer2: NativeWorldLayerTextures,
        specular2: Option<MaterialTexture>,
        alpha_reveal_parms2: Option<Vec4>,
    },
    ThreeLayerNormals {
        base: NativeWorldTextures,
        layer1: NativeWorldLayerTextures,
        layer2: NativeWorldLayerTextures,
    },
    ThreeLayerReveal {
        base: NativeWorldTextures,
        layer1: NativeWorldLayerTextures,
        layer2: NativeWorldSpecularLayerTextures,
        alpha_reveal_parms2: Vec4,
    },
    ThreeLayerRetainedSpecular {
        base: NativeWorldTextures,
        layer1: NativeWorldSpecularLayerTextures,
        layer2: NativeWorldLayerTextures,
        alpha_reveal_parms1: Vec4,
        alpha_reveal_parms2: Vec4,
    },
    ThreeLayerDoubleReveal {
        base: NativeWorldTextures,
        layer1: NativeWorldSpecularLayerTextures,
        layer2: NativeWorldSpecularLayerTextures,
        alpha_reveal_parms1: Vec4,
        alpha_reveal_parms2: Vec4,
    },
    BaseSpecularLayered {
        base: NativeWorldSpecularTextures,
        layer: NativeWorldLayerTextures,
    },
    BaseSpecularRevealLayered {
        base: NativeWorldSpecularTextures,
        layer: NativeWorldSpecularLayerTextures,
        alpha_reveal_parms1: Vec4,
    },
    BaseSpecularThreeLayerReveal {
        base: NativeWorldSpecularTextures,
        layer1: NativeWorldLayerTextures,
        layer2: NativeWorldSpecularLayerTextures,
        alpha_reveal_parms2: Vec4,
    },
    BaseSpecularThreeLayerDoubleReveal {
        base: NativeWorldSpecularTextures,
        layer1: NativeWorldSpecularLayerTextures,
        layer2: NativeWorldSpecularLayerTextures,
        alpha_reveal_parms1: Vec4,
        alpha_reveal_parms2: Vec4,
    },
    DiffuseLayered {
        base: NativeWorldDiffuseTextures,
        layer: NativeWorldLayerTextures,
    },
    DiffuseRevealLayered {
        base: NativeWorldDiffuseTextures,
        layer: NativeWorldLayerTextures,
        alpha_reveal_parms1: Vec4,
    },
    NoBaseGlossRevealLayered {
        base: NativeWorldTextures,
        layer: NativeWorldSpecularLayerTextures,
        alpha_reveal_parms1: Vec4,
    },
    GeometricLayered {
        base: NativeWorldGeometricSpecularTextures,
        color_map: MaterialTexture,
    },
}

impl NativeWorldMaterial {
    pub(crate) fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.textures().map(|(_, (image, _))| image)
    }

    pub(crate) fn auxiliary_stride(&self) -> Option<u64> {
        self.family().auxiliary_stride()
    }

    fn textures(&self) -> impl Iterator<Item = (u32, &MaterialTexture)> {
        type Binding<'a> = (u32, &'a MaterialTexture);
        type Bindings<'a> = [Option<Binding<'a>>; 11];
        fn base_bindings(base: &NativeWorldTextures) -> Bindings<'_> {
            let mut out = [None; 11];
            out[0] = Some((0, &base.color_map));
            out[1] = Some((2, &base.normal_map));
            out[2] = Some((4, &base.lightmap_secondary));
            out[3] = Some((6, &base.reflection_probe));
            out
        }
        fn diffuse_bindings(base: &NativeWorldDiffuseTextures) -> Bindings<'_> {
            let mut out = [None; 11];
            out[0] = Some((0, &base.color_map));
            out[1] = Some((2, &base.normal_map));
            out[2] = Some((4, &base.lightmap_secondary));
            out
        }
        fn specular_bindings(base: &NativeWorldSpecularTextures) -> Bindings<'_> {
            let mut out = base_bindings(&base.base);
            out[10] = Some((22, &base.specular_map));
            out
        }
        fn layer_bindings<'a>(
            out: &mut Bindings<'a>,
            slot: usize,
            binding: u32,
            layer: &'a NativeWorldLayerTextures,
        ) {
            out[slot] = Some((binding, &layer.color_map));
            out[slot + 1] = Some((binding + 2, &layer.normal_map));
        }
        fn specular_layer_bindings<'a>(
            out: &mut Bindings<'a>,
            slot: usize,
            binding: u32,
            layer: &'a NativeWorldSpecularLayerTextures,
        ) {
            layer_bindings(out, slot, binding, &layer.layer);
            out[slot + 2] = Some((binding + 4, &layer.specular_map));
        }
        let mut out = match self {
            Self::Map(material) => material.bindings(),
            Self::Ember { base, .. } => base_bindings(base),
            Self::Lava { layers, .. } => {
                let mut out = [None; 11];
                for (slot, binding) in [0, 8, 10].into_iter().enumerate() {
                    out[slot] = Some((binding, &layers[slot]));
                }
                out
            }
            Self::Wallbuy { color_map, .. } | Self::Unlit { color_map, .. } => {
                let mut out = [None; 11];
                out[0] = Some((0, color_map));
                out
            }
            Self::GeometricGloss {
                color_map,
                lightmap_secondary,
                reflection_probe,
            } => {
                let mut out = [None; 11];
                out[0] = Some((0, color_map));
                out[2] = Some((4, lightmap_secondary));
                out[3] = Some((6, reflection_probe));
                out
            }
            Self::GeometricDiffuse {
                color_map,
                lightmap_secondary,
            } => {
                let mut out = [None; 11];
                out[0] = Some((0, color_map));
                out[2] = Some((4, lightmap_secondary));
                out
            }
            Self::Diffuse(base)
            | Self::RevealDiffuse { base, .. }
            | Self::DiffuseColorMultiply { base, .. }
            | Self::DiffuseLayerMultiply { base, .. }
            | Self::DiffuseLayered { base, .. }
            | Self::DiffuseRevealLayered { base, .. } => diffuse_bindings(base),
            Self::BaseSpecularLayered { base, .. }
            | Self::BaseSpecularRevealLayered { base, .. }
            | Self::BaseSpecularThreeLayerReveal { base, .. }
            | Self::BaseSpecularThreeLayerDoubleReveal { base, .. } => specular_bindings(base),
            Self::GeometricSpecular(base) | Self::GeometricLayered { base, .. } => {
                let mut out = [None; 11];
                out[0] = Some((0, &base.color_map));
                out[2] = Some((4, &base.lightmap_secondary));
                out[3] = Some((6, &base.reflection_probe));
                if matches!(self, Self::GeometricSpecular(_)) {
                    out[4] = Some((8, &base.specular_map));
                } else {
                    out[10] = Some((22, &base.specular_map));
                }
                out
            }
            Self::ColorMultiply(layer) | Self::ColorBlend(layer) | Self::ColorAdd(layer) => {
                base_bindings(&layer.base)
            }
            Self::Lightmapped(base)
            | Self::NormalSpecular { base, .. }
            | Self::RevealNormalSpecular { base, .. }
            | Self::Layered { base, .. }
            | Self::RevealLayered { base, .. }
            | Self::SpecularLayered { base, .. }
            | Self::RevealSpecularLayered { base, .. }
            | Self::LayerAdd { base, .. }
            | Self::RevealOverlay { base, .. }
            | Self::ColorOverlays { base, .. }
            | Self::ColorThreeLayer { base, .. }
            | Self::ThreeLayerNormals { base, .. }
            | Self::ThreeLayerReveal { base, .. }
            | Self::ThreeLayerRetainedSpecular { base, .. }
            | Self::ThreeLayerDoubleReveal { base, .. }
            | Self::NoBaseGlossRevealLayered { base, .. } => base_bindings(base),
        };
        match self {
            Self::Ember {
                super_map,
                ember_map,
                ..
            } => {
                out[4] = Some((8, super_map));
                out[5] = Some((10, ember_map));
            }
            Self::NormalSpecular { specular_map, .. }
            | Self::RevealNormalSpecular { specular_map, .. } => out[4] = Some((8, specular_map)),
            Self::ColorMultiply(layer) | Self::ColorBlend(layer) | Self::ColorAdd(layer) => {
                out[4] = Some((8, &layer.color_map))
            }
            Self::DiffuseColorMultiply {
                color_map,
                second_layer,
                ..
            } => {
                out[4] = Some((8, color_map));
                out[7] = second_layer.as_ref().map(|t| (14, t));
            }
            Self::GeometricLayered { color_map, .. } => out[4] = Some((8, color_map)),
            Self::Layered { layer, .. }
            | Self::RevealLayered { layer, .. }
            | Self::BaseSpecularLayered { layer, .. }
            | Self::DiffuseLayered { layer, .. }
            | Self::DiffuseRevealLayered { layer, .. } => layer_bindings(&mut out, 4, 8, layer),
            Self::SpecularLayered {
                layer,
                layer_specular_map,
                ..
            }
            | Self::RevealSpecularLayered {
                layer,
                layer_specular_map,
                ..
            } => {
                layer_bindings(&mut out, 4, 8, layer);
                out[6] = Some((12, layer_specular_map));
            }
            Self::BaseSpecularRevealLayered { layer, .. }
            | Self::NoBaseGlossRevealLayered { layer, .. } => {
                specular_layer_bindings(&mut out, 4, 8, layer)
            }
            Self::LayerAdd {
                layer1, color_map2, ..
            }
            | Self::DiffuseLayerMultiply {
                layer1, color_map2, ..
            } => {
                layer_bindings(&mut out, 4, 8, layer1);
                out[7] = Some((14, color_map2));
            }
            Self::RevealOverlay {
                multiply3,
                layer1,
                color_map2,
                ..
            } => {
                specular_layer_bindings(&mut out, 4, 8, layer1);
                out[7] = Some((14, color_map2));
                out[8] = multiply3.as_ref().map(|t| (26, t));
            }
            Self::ColorOverlays {
                color_map1,
                color_map2,
                ..
            } => {
                out[4] = Some((8, color_map1));
                out[7] = Some((14, color_map2));
            }
            Self::ColorThreeLayer {
                color_map1,
                layer2,
                specular2,
                ..
            } => {
                out[4] = Some((8, color_map1));
                layer_bindings(&mut out, 7, 14, layer2);
                out[9] = specular2.as_ref().map(|t| (18, t));
            }
            Self::ThreeLayerNormals { layer1, layer2, .. } => {
                layer_bindings(&mut out, 4, 8, layer1);
                layer_bindings(&mut out, 7, 14, layer2);
            }
            Self::ThreeLayerReveal { layer1, layer2, .. }
            | Self::BaseSpecularThreeLayerReveal { layer1, layer2, .. } => {
                layer_bindings(&mut out, 4, 8, layer1);
                specular_layer_bindings(&mut out, 7, 14, layer2);
            }
            Self::ThreeLayerRetainedSpecular { layer1, layer2, .. } => {
                specular_layer_bindings(&mut out, 4, 8, layer1);
                layer_bindings(&mut out, 7, 14, layer2);
            }
            Self::ThreeLayerDoubleReveal { layer1, layer2, .. }
            | Self::BaseSpecularThreeLayerDoubleReveal { layer1, layer2, .. } => {
                specular_layer_bindings(&mut out, 4, 8, layer1);
                specular_layer_bindings(&mut out, 7, 14, layer2);
            }
            Self::Map(_)
            | Self::Lava { .. }
            | Self::Wallbuy { .. }
            | Self::Unlit { .. }
            | Self::GeometricGloss { .. }
            | Self::GeometricDiffuse { .. }
            | Self::Lightmapped(_)
            | Self::Diffuse(_)
            | Self::RevealDiffuse { .. }
            | Self::GeometricSpecular(_) => {}
        }
        out.into_iter().flatten()
    }

    fn uniforms(&self, out: &mut super::material_group::UniformWriter) {
        use NativeWorldMaterial::*;
        match self {
            Map(material) => out.bind(24, &material.constants),
            Ember { constants, .. } => out.bind(12, constants),
            Lava { constants, .. } => out.bind(12, constants),
            Wallbuy { constants, .. } => out.bind(3, constants),
            Unlit {
                scale_rgb: Some(scale),
                ..
            } => out.bind(2, scale),
            RevealDiffuse {
                alpha_reveal_parms: reveal,
                ..
            }
            | RevealNormalSpecular {
                alpha_reveal_parms: reveal,
                ..
            }
            | DiffuseLayerMultiply {
                alpha_reveal_parms1: Some(reveal),
                ..
            }
            | RevealOverlay {
                alpha_reveal_parms1: reveal,
                ..
            }
            | RevealLayered {
                alpha_reveal_parms1: reveal,
                ..
            }
            | RevealSpecularLayered {
                alpha_reveal_parms1: reveal,
                ..
            }
            | BaseSpecularRevealLayered {
                alpha_reveal_parms1: reveal,
                ..
            }
            | DiffuseRevealLayered {
                alpha_reveal_parms1: reveal,
                ..
            }
            | NoBaseGlossRevealLayered {
                alpha_reveal_parms1: reveal,
                ..
            } => {
                out.bind(
                    self.family()
                        .reveal1_binding()
                        .expect("source layer1 reveal binding"),
                    reveal,
                );
            }
            ThreeLayerReveal {
                alpha_reveal_parms2,
                ..
            }
            | ColorThreeLayer {
                alpha_reveal_parms2: Some(alpha_reveal_parms2),
                ..
            }
            | BaseSpecularThreeLayerReveal {
                alpha_reveal_parms2,
                ..
            } => out.bind(20, alpha_reveal_parms2),
            ThreeLayerRetainedSpecular {
                alpha_reveal_parms1,
                alpha_reveal_parms2,
                ..
            }
            | ThreeLayerDoubleReveal {
                alpha_reveal_parms1,
                alpha_reveal_parms2,
                ..
            }
            | BaseSpecularThreeLayerDoubleReveal {
                alpha_reveal_parms1,
                alpha_reveal_parms2,
                ..
            } => {
                out.bind(21, &[*alpha_reveal_parms1, *alpha_reveal_parms2]);
            }
            Unlit {
                scale_rgb: None, ..
            }
            | GeometricGloss { .. }
            | GeometricDiffuse { .. }
            | Lightmapped(_)
            | Diffuse(_)
            | NormalSpecular { .. }
            | GeometricSpecular(_)
            | DiffuseColorMultiply { .. }
            | ColorMultiply(_)
            | ColorBlend(_)
            | ColorAdd(_)
            | Layered { .. }
            | SpecularLayered { .. }
            | LayerAdd { .. }
            | DiffuseLayerMultiply {
                alpha_reveal_parms1: None,
                ..
            }
            | ColorThreeLayer {
                alpha_reveal_parms2: None,
                ..
            }
            | ColorOverlays { .. }
            | ThreeLayerNormals { .. }
            | BaseSpecularLayered { .. }
            | DiffuseLayered { .. }
            | GeometricLayered { .. } => {}
        }
    }

    fn map_shader(&self) -> Option<Handle<Shader>> {
        match self {
            Self::Map(material) => Some(material.shader.clone()),
            _ => None,
        }
    }

    pub(super) fn pipeline_key(
        &self,
        state: NativeWorldState,
        pass: NativeWorldPass,
        vertex_stride: u64,
    ) -> NativePipelineKey {
        NativePipelineKey {
            map_shader: self.map_shader(),
            family: self.family(),
            state,
            hybrid: super::hybrid::enabled() && pass != NativeWorldPass::Translucent,
            vertex_stride,
        }
    }

    fn family(&self) -> NativeWorldFamily {
        match self {
            Self::Map(material) => NativeWorldFamily::Map(material.layout),
            Self::Ember { .. } => NativeWorldFamily::Ember,
            Self::Lava { .. } => NativeWorldFamily::Lava,
            Self::Wallbuy { .. } => NativeWorldFamily::Wallbuy,
            Self::Unlit { program, .. } => match program {
                NativeUnlitProgram::Replace => NativeWorldFamily::UnlitReplace,
                NativeUnlitProgram::Add => NativeWorldFamily::UnlitAdd,
                NativeUnlitProgram::DecalAdd => NativeWorldFamily::UnlitDecalAdd,
                NativeUnlitProgram::DecalMultiply => NativeWorldFamily::UnlitDecalMultiply,
            },
            Self::GeometricGloss { .. } => NativeWorldFamily::GeometricGloss,
            Self::GeometricDiffuse { .. } => NativeWorldFamily::GeometricDiffuse,
            Self::Lightmapped(_) => NativeWorldFamily::Lightmapped,
            Self::Diffuse(_) => NativeWorldFamily::Diffuse,
            Self::RevealDiffuse { .. } => NativeWorldFamily::RevealDiffuse,
            Self::NormalSpecular { .. } => NativeWorldFamily::NormalSpecular,
            Self::RevealNormalSpecular { .. } => NativeWorldFamily::RevealNormalSpecular,
            Self::GeometricSpecular(_) => NativeWorldFamily::GeometricSpecular,
            Self::DiffuseColorMultiply { second_layer, .. } => {
                if second_layer.is_some() {
                    NativeWorldFamily::DiffuseDoubleMultiply
                } else {
                    NativeWorldFamily::DiffuseColorMultiply
                }
            }
            Self::ColorMultiply(_) => NativeWorldFamily::ColorMultiply,
            Self::ColorBlend(_) => NativeWorldFamily::ColorBlend,
            Self::ColorAdd(_) => NativeWorldFamily::ColorAdd,
            Self::Layered { hard_select, .. } => {
                if *hard_select {
                    NativeWorldFamily::LayerSelected
                } else {
                    NativeWorldFamily::Layered
                }
            }
            Self::RevealLayered { .. } => NativeWorldFamily::RevealLayered,
            Self::SpecularLayered { .. } => NativeWorldFamily::SpecularLayered,
            Self::RevealSpecularLayered { .. } => NativeWorldFamily::RevealSpecularLayered,
            Self::DiffuseLayerMultiply {
                alpha_reveal_parms1,
                ..
            } => {
                if alpha_reveal_parms1.is_some() {
                    NativeWorldFamily::DiffuseRevealMultiply
                } else {
                    NativeWorldFamily::DiffuseLayerMultiply
                }
            }
            Self::LayerAdd { .. } => NativeWorldFamily::LayerAdd,
            Self::RevealOverlay {
                additive,
                multiply3,
                ..
            } => {
                if multiply3.is_some() {
                    NativeWorldFamily::FourLayerRevealAddMultiply
                } else if *additive {
                    NativeWorldFamily::RevealAdd
                } else {
                    NativeWorldFamily::RevealMultiply
                }
            }
            Self::ColorOverlays { add_multiply, .. } => {
                if *add_multiply {
                    NativeWorldFamily::ColorAddMultiply
                } else {
                    NativeWorldFamily::ColorDoubleBlend
                }
            }
            Self::ColorThreeLayer {
                alpha_reveal_parms2,
                specular2,
                ..
            } => {
                if alpha_reveal_parms2.is_some() {
                    NativeWorldFamily::ColorThreeLayerReveal
                } else if specular2.is_some() {
                    NativeWorldFamily::ColorThreeLayerSpecular
                } else {
                    NativeWorldFamily::ColorThreeLayerNormal
                }
            }
            Self::ThreeLayerNormals { .. } => NativeWorldFamily::ThreeLayerNormals,
            Self::ThreeLayerReveal { .. } => NativeWorldFamily::ThreeLayerReveal,
            Self::ThreeLayerRetainedSpecular { .. } => {
                NativeWorldFamily::ThreeLayerRetainedSpecular
            }
            Self::ThreeLayerDoubleReveal { .. } => NativeWorldFamily::ThreeLayerDoubleReveal,
            Self::BaseSpecularLayered { .. } => NativeWorldFamily::BaseSpecularLayered,
            Self::BaseSpecularRevealLayered { .. } => NativeWorldFamily::BaseSpecularRevealLayered,
            Self::BaseSpecularThreeLayerReveal { .. } => {
                NativeWorldFamily::BaseSpecularThreeLayerReveal
            }
            Self::BaseSpecularThreeLayerDoubleReveal { .. } => {
                NativeWorldFamily::BaseSpecularThreeLayerDoubleReveal
            }
            Self::DiffuseLayered { .. } => NativeWorldFamily::DiffuseLayered,
            Self::DiffuseRevealLayered { .. } => NativeWorldFamily::DiffuseRevealLayered,
            Self::NoBaseGlossRevealLayered { .. } => NativeWorldFamily::NoBaseGlossRevealLayered,
            Self::GeometricLayered { .. } => NativeWorldFamily::GeometricLayered,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum NativeWorldFamily {
    Map(super::native_map::Layout),
    Ember,
    Lava,
    Wallbuy,
    UnlitReplace,
    UnlitAdd,
    UnlitDecalAdd,
    UnlitDecalMultiply,
    GeometricDiffuse,
    GeometricGloss,
    Lightmapped,
    Diffuse,
    RevealDiffuse,
    NormalSpecular,
    RevealNormalSpecular,
    GeometricSpecular,
    DiffuseColorMultiply,
    DiffuseDoubleMultiply,
    ColorMultiply,
    ColorBlend,
    ColorAdd,
    Layered,
    LayerSelected,
    RevealLayered,
    SpecularLayered,
    RevealSpecularLayered,
    DiffuseLayerMultiply,
    DiffuseRevealMultiply,
    LayerAdd,
    FourLayerRevealAddMultiply,
    RevealMultiply,
    RevealAdd,
    ColorDoubleBlend,
    ColorAddMultiply,
    ColorThreeLayerReveal,
    ColorThreeLayerSpecular,
    ColorThreeLayerNormal,
    ThreeLayerNormals,
    ThreeLayerReveal,
    ThreeLayerRetainedSpecular,
    ThreeLayerDoubleReveal,
    BaseSpecularLayered,
    BaseSpecularRevealLayered,
    BaseSpecularThreeLayerReveal,
    BaseSpecularThreeLayerDoubleReveal,
    DiffuseLayered,
    DiffuseRevealLayered,
    NoBaseGlossRevealLayered,
    GeometricLayered,
}

impl NativeWorldFamily {
    fn samples_depth(self) -> bool {
        matches!(self, Self::Map(layout) if layout.depth)
    }

    /// Binding 6 is always a cube probe when present. These descriptors
    /// contain no device handles and can be shared across render worlds.
    fn material_layout(self) -> &'static BindGroupLayoutDescriptor {
        use super::material_group::material_layout;
        use NativeWorldFamily::*;
        use std::sync::OnceLock;
        const VARIANT: &str = "native world variant material";
        const PROBE: Option<u32> = Some(6);
        // One static per distinct layout. Unused variants never allocate.
        macro_rules! layout {
            ($label:expr,$textures:expr,$cube:expr) => {{
                static LAYOUT: OnceLock<BindGroupLayoutDescriptor> = OnceLock::new();
                LAYOUT.get_or_init(|| {
                    material_layout($label, $textures, $cube, self.material_uniform())
                })
            }};
        }
        match self {
            Map(layout) => layout.descriptor(),
            Lightmapped => layout!("native world textures", [0, 2, 4], PROBE),
            Diffuse => layout!("native diffuse world textures", [0, 2, 4], None),
            NormalSpecular | ColorMultiply | ColorBlend | ColorAdd => {
                layout!("native world with extra texture", [0, 2, 4, 8], PROBE)
            }
            GeometricSpecular => {
                layout!("native geometric specular world textures", [0, 4, 8], PROBE)
            }
            LayerSelected | Layered => {
                layout!("native layered world textures", [0, 2, 4, 8, 10], PROBE)
            }
            RevealLayered => layout!("native reveal world material", [0, 2, 4, 8, 10], PROBE),
            RevealSpecularLayered => layout!(
                "native reveal specular world material",
                [0, 2, 4, 8, 10, 12],
                PROBE
            ),
            ThreeLayerReveal => layout!(
                "native three-layer reveal material",
                [0, 2, 4, 8, 10, 14, 16, 18],
                PROBE
            ),
            ThreeLayerDoubleReveal => layout!(
                "native three-layer double reveal material",
                [0, 2, 4, 8, 10, 12, 14, 16, 18],
                PROBE
            ),
            Ember => layout!(VARIANT, [0, 2, 4, 8, 10], PROBE),
            Lava => layout!(VARIANT, [0, 8, 10], None),
            Wallbuy => layout!(VARIANT, [0], None),
            UnlitReplace | UnlitAdd => layout!(VARIANT, [0], None),
            UnlitDecalAdd | UnlitDecalMultiply => layout!(VARIANT, [0], None),
            GeometricDiffuse => layout!(VARIANT, [0, 4], None),
            GeometricGloss => layout!(VARIANT, [0, 4], PROBE),
            GeometricLayered => layout!(VARIANT, [0, 4, 8, 22], PROBE),
            RevealDiffuse => layout!(VARIANT, [0, 2, 4], None),
            RevealNormalSpecular => layout!(VARIANT, [0, 2, 4, 8], PROBE),
            DiffuseColorMultiply => layout!(VARIANT, [0, 2, 4, 8], None),
            DiffuseDoubleMultiply => layout!(VARIANT, [0, 2, 4, 8, 14], None),
            SpecularLayered => layout!(VARIANT, [0, 2, 4, 8, 10, 12], PROBE),
            DiffuseLayered => layout!(VARIANT, [0, 2, 4, 8, 10], None),
            DiffuseRevealLayered => layout!(VARIANT, [0, 2, 4, 8, 10], None),
            NoBaseGlossRevealLayered => layout!(VARIANT, [0, 2, 4, 8, 10, 12], PROBE),
            DiffuseLayerMultiply => layout!(VARIANT, [0, 2, 4, 8, 10, 14], None),
            DiffuseRevealMultiply => layout!(VARIANT, [0, 2, 4, 8, 10, 14], None),
            LayerAdd => layout!(VARIANT, [0, 2, 4, 8, 10, 14], PROBE),
            FourLayerRevealAddMultiply => layout!(VARIANT, [0, 2, 4, 8, 10, 12, 14, 26], PROBE),
            RevealMultiply | RevealAdd => layout!(VARIANT, [0, 2, 4, 8, 10, 12, 14], PROBE),
            ColorDoubleBlend | ColorAddMultiply => layout!(VARIANT, [0, 2, 4, 8, 14], PROBE),
            ColorThreeLayerReveal => layout!(VARIANT, [0, 2, 4, 8, 14, 16, 18], PROBE),
            ColorThreeLayerSpecular => layout!(VARIANT, [0, 2, 4, 8, 14, 16, 18], PROBE),
            ColorThreeLayerNormal => layout!(VARIANT, [0, 2, 4, 8, 14, 16], PROBE),
            ThreeLayerNormals => layout!(VARIANT, [0, 2, 4, 8, 10, 14, 16], PROBE),
            ThreeLayerRetainedSpecular => layout!(VARIANT, [0, 2, 4, 8, 10, 12, 14, 16], PROBE),
            BaseSpecularLayered => layout!(VARIANT, [0, 2, 4, 8, 10, 22], PROBE),
            BaseSpecularRevealLayered => layout!(VARIANT, [0, 2, 4, 8, 10, 12, 22], PROBE),
            BaseSpecularThreeLayerReveal => {
                layout!(VARIANT, [0, 2, 4, 8, 10, 14, 16, 18, 22], PROBE)
            }
            BaseSpecularThreeLayerDoubleReveal => {
                layout!(VARIANT, [0, 2, 4, 8, 10, 12, 14, 16, 18, 22], PROBE)
            }
        }
    }

    fn material_uniform(self) -> Option<BindGroupLayoutEntry> {
        use super::material_group::uniform;
        use NativeWorldFamily::*;
        let fragment = ShaderStages::FRAGMENT;
        let shared = ShaderStages::VERTEX_FRAGMENT;
        Some(match self {
            Ember => uniform::<NativeEmberConstants>(12, shared),
            Lava => uniform::<NativeLavaConstants>(12, fragment),
            Wallbuy => uniform::<NativeWorldParallaxLayer>(3, shared),
            UnlitAdd | UnlitReplace => uniform::<Vec4>(2, fragment),
            ThreeLayerReveal | ColorThreeLayerReveal | BaseSpecularThreeLayerReveal => {
                uniform::<Vec4>(20, fragment)
            }
            ThreeLayerRetainedSpecular
            | ThreeLayerDoubleReveal
            | BaseSpecularThreeLayerDoubleReveal => uniform::<[Vec4; 2]>(21, fragment),
            _ => uniform::<Vec4>(self.reveal1_binding()?, fragment),
        })
    }

    fn vertex_buffers(self, stride: u64) -> Vec<VertexBufferLayout> {
        use super::vertex::*;
        use NativeWorldFamily::*;
        use VertexFormat::*;
        let (uv, normal, tangent, lightmap) = match stride {
            36 => (UV, NORMAL, TANGENT, attribute(5, 32, Unorm16x2)),
            44 => (
                attribute(2, 20, Float32x2),
                attribute(3, 28, Unorm10_10_10_2),
                attribute(4, 32, Unorm10_10_10_2),
                attribute(5, 36, Float32x2),
            ),
            _ => panic!("Invalid original world vertex stride {stride}"),
        };
        let attributes = match self {
            GeometricGloss | GeometricDiffuse | GeometricSpecular | GeometricLayered => {
                vec![POSITION3, COLOR, uv, normal, lightmap]
            }
            UnlitReplace | UnlitAdd | UnlitDecalAdd | UnlitDecalMultiply => {
                vec![POSITION3, COLOR, uv]
            }
            _ => vec![POSITION, COLOR, uv, normal, tangent, lightmap],
        };
        let mut buffers = vec![buffer(stride, attributes)];
        if let Map(layout) = self {
            buffers.extend(layout.auxiliary());
        } else if let Some((bytes, attributes)) = self.auxiliary_stream() {
            buffers.push(buffer(bytes, attributes.to_vec()));
        }
        buffers
    }

    fn auxiliary_stride(self) -> Option<u64> {
        match self {
            Self::Map(layout) => layout.stride(),
            _ => self.auxiliary_stream().map(|(bytes, _)| bytes),
        }
    }

    // Authored streams are tightly packed. Use the same layout when checking
    // the exported stride and when specializing the GPU pipeline.
    fn auxiliary_stream(self) -> Option<(u64, &'static [VertexAttribute])> {
        use super::vertex::attribute;
        use NativeWorldFamily::*;
        use VertexFormat::*;
        const UV: VertexAttribute = attribute(6, 0, Float16x2);
        const UV_PAIR: VertexAttribute = attribute(6, 0, Float16x4);
        const THIRD_UV: VertexAttribute = attribute(7, 8, Float16x2);
        const COLOR4: VertexAttribute = attribute(7, 4, Unorm8x4);
        const COLOR8: VertexAttribute = attribute(7, 8, Unorm8x4);
        const COLOR12: VertexAttribute = attribute(8, 12, Unorm8x4);
        Some(match self {
            DiffuseColorMultiply | ColorMultiply | ColorBlend | ColorAdd | GeometricLayered => {
                (4, &[UV])
            }
            ColorDoubleBlend | ColorAddMultiply | DiffuseDoubleMultiply => (8, &[UV_PAIR]),
            LayerSelected
            | Layered
            | RevealLayered
            | SpecularLayered
            | RevealSpecularLayered
            | BaseSpecularLayered
            | BaseSpecularRevealLayered
            | DiffuseLayered
            | DiffuseRevealLayered
            | NoBaseGlossRevealLayered => (8, &[UV, COLOR4]),
            LayerAdd
            | DiffuseLayerMultiply
            | DiffuseRevealMultiply
            | RevealAdd
            | RevealMultiply
            | ColorThreeLayerNormal
            | ColorThreeLayerReveal
            | ColorThreeLayerSpecular => (12, &[UV_PAIR, COLOR8]),
            FourLayerRevealAddMultiply => (16, &[UV_PAIR, THIRD_UV, COLOR12]),
            ThreeLayerNormals
            | ThreeLayerReveal
            | ThreeLayerRetainedSpecular
            | ThreeLayerDoubleReveal
            | BaseSpecularThreeLayerReveal
            | BaseSpecularThreeLayerDoubleReveal => (16, &[UV_PAIR, COLOR8, COLOR12]),
            _ => return None,
        })
    }

    fn reveal1_binding(self) -> Option<u32> {
        match self {
            Self::RevealLayered | Self::RevealSpecularLayered => Some(14),
            Self::FourLayerRevealAddMultiply
            | Self::DiffuseRevealMultiply
            | Self::RevealAdd
            | Self::RevealMultiply
            | Self::BaseSpecularRevealLayered
            | Self::RevealNormalSpecular
            | Self::RevealDiffuse
            | Self::DiffuseRevealLayered
            | Self::NoBaseGlossRevealLayered => Some(24),
            _ => None,
        }
    }
}

#[test]
fn equally_sized_world_streams_keep_different_uv_and_color_inputs() {
    use NativeWorldFamily::*;
    use VertexFormat::*;
    for (family, formats) in [
        (ColorDoubleBlend, &[Float16x4][..]),
        (Layered, &[Float16x2, Unorm8x4]),
        (ThreeLayerReveal, &[Float16x4, Unorm8x4, Unorm8x4]),
        (
            FourLayerRevealAddMultiply,
            &[Float16x4, Float16x2, Unorm8x4],
        ),
    ] {
        for stride in [36, 44] {
            let buffers = family.vertex_buffers(stride);
            let stream = &buffers[1];
            assert_eq!(buffers[0].array_stride, stride);
            assert_eq!(Some(stream.array_stride), family.auxiliary_stride());
            assert!(
                stream
                    .attributes
                    .iter()
                    .map(|a| a.format)
                    .eq(formats.iter().copied())
            );
            let end = stream.attributes.last().unwrap();
            assert_eq!(end.offset + end.format.size(), stream.array_stride);
        }
    }
}

#[cfg(test)]
#[test]
fn layered_materials_keep_their_sparse_probe_and_reveal_slots() {
    use NativeWorldFamily::*;
    let bindings = |family: NativeWorldFamily| &family.material_layout().entries;
    let probe = |family| bindings(family).iter().find(|e| e.binding == 6);
    assert!(matches!(
        probe(RevealLayered).unwrap().ty,
        BindingType::Texture {
            view_dimension: TextureViewDimension::Cube,
            ..
        }
    ));
    assert!(probe(DiffuseRevealLayered).is_none());
    for (family, slot) in [(RevealLayered, 14), (DiffuseRevealLayered, 24)] {
        let buffer = super::material_group::uniform::<Vec4>(slot, ShaderStages::FRAGMENT);
        assert!(bindings(family).contains(&buffer));
        assert!(!bindings(DiffuseLayered).contains(&buffer));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeWorldState {
    pub blend: Option<BlendState>,
    pub alpha_cutoff: u8,
    pub depth_compare: CompareFunction,
    pub depth_write: bool,
    pub polygon_offset: u8,
    pub cull_mode: Option<Face>,
    pub front_face: FrontFace,
    pub color_write: ColorWrites,
}

impl NativeWorldState {
    /// Original render-state bits apply to water and MMS as well as BSP and model draws.
    pub(super) fn raster_pipeline(self, samples: u32) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                front_face: self.front_face,
                cull_mode: self.cull_mode,
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: super::frame::NATIVE_DEPTH_FORMAT,
                depth_write_enabled: Some(self.depth_write),
                depth_compare: Some(self.depth_compare),
                stencil: default(),
                bias: DepthBiasState {
                    constant: i32::from(self.polygon_offset) * 256,
                    slope_scale: f32::from(self.polygon_offset),
                    clamp: 0.0,
                },
            }),
            multisample: MultisampleState {
                count: samples,
                ..default()
            },
            ..default()
        }
    }
}

#[derive(Component, Clone)]
#[require(VisibilityClass)]
#[component(on_add = visibility::add_visibility_class::<NativeWorldSurface>)]
pub struct NativeWorldSurface {
    pub pass: NativeWorldPass,
    pub sort_key: u64,
    pub source_surface_index: u32,
    pub geometry: Handle<NativeWorldGeometry>,
    pub material: Handle<NativeWorldMaterial>,
    pub state: NativeWorldState,
    pub primary_byte_offset: u64,
    pub auxiliary_byte_offset: u64,
    pub first_index: u32,
    pub index_count: u32,
}

#[derive(Component)]
pub struct ExtractedNativeSurface {
    pub pass: NativeWorldPass,
    pub sort_key: u64,
    pub source_surface_index: u32,
    geometry: AssetId<NativeWorldGeometry>,
    material: AssetId<NativeWorldMaterial>,
    state: NativeWorldState,
    primary_byte_offset: u64,
    auxiliary_byte_offset: u64,
    first_index: u32,
    index_count: u32,
}

impl SyncComponent<RenderApp> for NativeWorldSurface {
    type Target = ExtractedNativeSurface;
}

impl ExtractComponent<RenderApp> for NativeWorldSurface {
    type QueryData = &'static Self;
    type QueryFilter = ChangedForRender<Self>;
    type Out = ExtractedNativeSurface;

    fn extract_component(surface: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        Some(ExtractedNativeSurface {
            pass: surface.pass,
            sort_key: surface.sort_key,
            source_surface_index: surface.source_surface_index,
            geometry: surface.geometry.id(),
            material: surface.material.id(),
            state: surface.state,
            primary_byte_offset: surface.primary_byte_offset,
            auxiliary_byte_offset: surface.auxiliary_byte_offset,
            first_index: surface.first_index,
            index_count: surface.index_count,
        })
    }
}

pub struct NativeWorldPlugin;

impl Plugin for NativeWorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<NativeWorldGeometry>()
            .init_asset::<NativeWorldMaterial>()
            .add_plugins((
                ExtractComponentPlugin::<NativeWorldScene>::default(),
                ExtractComponentPlugin::<NativeWorldObject>::default(),
                ExtractComponentPlugin::<NativeWorldSurface>::default(),
                ExtractComponentPlugin::<WorldPipelines>::default(),
                UniformComponentPlugin::<NativeWorldScene>::default(),
                RenderAssetPlugin::<PreparedNativeMaterial, GpuImage>::default(),
                RenderAssetPlugin::<PreparedNativeGeometry>::default(),
            ));
        load_shader_library!(app, "native_brdf.wesl");
        load_shader_library!(app, "native_projector.wesl");
        load_shader_library!(app, "native_gbuffer.wesl");
        load_shader_library!(app, "native_world.wesl");
        load_shader_library!(app, "native_world_wallbuy.wesl");
        load_shader_library!(app, "native_world_lava.wesl");
        load_shader_library!(app, "native_world_ember.wesl");
        load_shader_library!(app, "native_world_layers.wesl");
        load_shader_library!(app, "native_world_plain.wesl");
        load_shader_library!(app, "native_world_color_layers.wesl");
        load_shader_library!(app, "native_world_three_layers.wesl");
        load_shader_library!(app, "native_world_variants.wesl");
        let pipeline = NativePipeline::new(app);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .world_mut()
            .register_required_components::<NativeWorldObject, NativeObjectOffset>();
        render_app
            .insert_resource(pipeline)
            .insert_resource(GpuPreprocessingSupport {
                max_supported_mode: GpuPreprocessingMode::None,
            })
            .init_resource::<SpecializedRenderPipelines<NativePipeline>>()
            .init_gpu_resource::<NativeObjectUniforms>()
            .init_resource::<NativeUniformGroups>()
            .init_resource::<super::native_light::FrameLights>()
            .add_systems(
                bevy::render::ExtractSchedule,
                super::native_light::extract_frame_lights,
            )
            .init_resource::<NativeOrderedDraws>()
            .add_render_command::<Opaque3d, (SetItemPipeline, DrawNativeWorld)>()
            .add_systems(
                Render,
                (
                    (warm_world_pipelines, queue_native_world).in_set(RenderSystems::Queue),
                    prepare_object_uniforms.in_set(RenderSystems::PrepareResources),
                    prepare_uniform_groups.in_set(RenderSystems::PrepareBindGroups),
                    sort_binned_render_phase::<Opaque3d>.in_set(RenderSystems::PhaseSort),
                ),
            );
    }
}

#[derive(Resource)]
pub(crate) struct NativePipeline {
    shader: Handle<Shader>,
    layer_shader: Handle<Shader>,
    plain_shader: Handle<Shader>,
    color_layer_shader: Handle<Shader>,
    three_layer_shader: Handle<Shader>,
    variants_shader: Handle<Shader>,
    unlit_shader: Handle<Shader>,
    ember_shader: Handle<Shader>,
    scene_layout: BindGroupLayoutDescriptor,
    object_layout: BindGroupLayoutDescriptor,
}

impl NativePipeline {
    fn new(app: &mut App) -> Self {
        Self {
            shader: shader_entry!(app, "native_entry.wesl"),
            layer_shader: shader_entry!(app, "native_layer_entry.wesl"),
            plain_shader: shader_entry!(app, "native_plain_entry.wesl"),
            color_layer_shader: shader_entry!(app, "native_color_layer_entry.wesl"),
            three_layer_shader: shader_entry!(app, "native_three_layer_entry.wesl"),
            variants_shader: shader_entry!(app, "native_variants_entry.wesl"),
            unlit_shader: shader_entry!(app, "native_unlit_entry.wesl"),
            ember_shader: shader_entry!(app, "native_ember_entry.wesl"),
            scene_layout: super::projectors::layout(
                "native world scene",
                &BindGroupLayoutEntries::single(
                    ShaderStages::VERTEX_FRAGMENT,
                    uniform_buffer::<NativeWorldScene>(true),
                ),
            ),
            object_layout: BindGroupLayoutDescriptor::new(
                "native world object",
                &BindGroupLayoutEntries::single(
                    ShaderStages::VERTEX_FRAGMENT,
                    uniform_buffer::<NativeWorldObject>(true),
                ),
            ),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct NativePipelineKey {
    map_shader: Option<Handle<Shader>>,
    hybrid: bool,
    state: NativeWorldState,
    family: NativeWorldFamily,
    vertex_stride: u64,
}

impl NativePipelineKey {
    fn for_view(self, msaa: &Msaa, depth: &ExtractedEffectView) -> (Self, u32, bool) {
        let filtering = self.family.samples_depth() && depth.filtering;
        (self, msaa.samples(), filtering)
    }
}

/// Prepare materials beyond the initial visibility set while images stream in.
#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
#[extract_component_filter(ChangedForRender<Self>)]
pub(super) struct WorldPipelines(pub std::sync::Arc<[NativePipelineKey]>);

#[derive(Component)]
pub(super) struct QueuedWorldPipelines(Vec<CachedRenderPipelineId>);

impl QueuedWorldPipelines {
    pub(super) fn settled(&self, cache: &PipelineCache) -> bool {
        use bevy::shader::ShaderCacheError;
        // Bevy logs terminal errors and never retries them. A broken material
        // outside the current view must not hold the loading screen forever.
        self.0.iter().all(|&id| {
            matches!(
                cache.get_render_pipeline_state(id),
                CachedPipelineState::Ok(_)
                    | CachedPipelineState::Err(
                        ShaderCacheError::ProcessShaderError(_)
                            | ShaderCacheError::CreateShaderModule(_)
                    )
            )
        })
    }
}

fn warm_world_pipelines(
    mut commands: Commands,
    worlds: Query<(Entity, &WorldPipelines), Without<QueuedWorldPipelines>>,
    views: Query<(&Msaa, &ExtractedEffectView), With<NativeWorldScene>>,
    cache: Res<PipelineCache>,
    pipeline: Res<NativePipeline>,
    mut variants: ResMut<SpecializedRenderPipelines<NativePipeline>>,
) {
    for (entity, keys) in &worlds {
        let Some((msaa, depth)) = views.iter().next() else {
            return;
        };
        let ids = keys
            .0
            .iter()
            .cloned()
            .map(|key| variants.specialize(&cache, &pipeline, key.for_view(msaa, depth)))
            .collect();
        commands.entity(entity).insert(QueuedWorldPipelines(ids));
    }
}

impl SpecializedRenderPipeline for NativePipeline {
    type Key = (NativePipelineKey, u32, bool);

    fn specialize(&self, (key, samples, depth_filtering): Self::Key) -> RenderPipelineDescriptor {
        use NativeWorldFamily::*;
        let buffers = key.family.vertex_buffers(key.vertex_stride);
        let (shader, vertex) = match key.family {
            Map(_) => (key.map_shader.as_ref().expect("BSP shader"), "vertex"),
            Ember => (&self.ember_shader, "vertex"),
            FourLayerRevealAddMultiply => (&self.variants_shader, "vertex_four_layer"),
            ColorDoubleBlend | ColorAddMultiply => (&self.variants_shader, "vertex_color_overlays"),
            DiffuseLayerMultiply | DiffuseRevealMultiply => {
                (&self.variants_shader, "vertex_diffuse_three")
            }
            Lava => (&self.unlit_shader, "vertex_lava"),
            Wallbuy => (&self.unlit_shader, "vertex_wallbuy"),
            UnlitDecalAdd => (&self.unlit_shader, "vertex_no_fog"),
            UnlitReplace | UnlitAdd | UnlitDecalMultiply => (&self.unlit_shader, "vertex_fog"),
            GeometricDiffuse => (&self.plain_shader, "vertex_geometric_diffuse"),
            Lightmapped => (&self.shader, "vertex"),
            Diffuse | RevealDiffuse => (&self.plain_shader, "vertex_diffuse"),
            NormalSpecular | RevealNormalSpecular => (&self.plain_shader, "vertex_specular"),
            GeometricGloss | GeometricSpecular => (&self.plain_shader, "vertex_geometric_specular"),
            ColorMultiply | ColorBlend | ColorAdd => (&self.color_layer_shader, "vertex"),
            LayerSelected | Layered | RevealLayered | SpecularLayered | RevealSpecularLayered => {
                (&self.layer_shader, "vertex")
            }
            ThreeLayerReveal | ThreeLayerDoubleReveal => (&self.three_layer_shader, "vertex"),
            BaseSpecularLayered | BaseSpecularRevealLayered | NoBaseGlossRevealLayered => {
                (&self.variants_shader, "vertex_layer")
            }
            LayerAdd
            | RevealAdd
            | RevealMultiply
            | ColorThreeLayerNormal
            | ColorThreeLayerSpecular
            | ColorThreeLayerReveal => (&self.variants_shader, "vertex_color_three"),
            ThreeLayerRetainedSpecular
            | ThreeLayerNormals
            | BaseSpecularThreeLayerReveal
            | BaseSpecularThreeLayerDoubleReveal => (&self.variants_shader, "vertex_three"),
            DiffuseLayered | DiffuseRevealLayered => {
                (&self.variants_shader, "vertex_diffuse_layer")
            }
            DiffuseDoubleMultiply => (&self.variants_shader, "vertex_diffuse_double_color"),
            DiffuseColorMultiply => (&self.variants_shader, "vertex_diffuse_color"),
            GeometricLayered => (&self.variants_shader, "vertex_geometric_layer"),
        };
        let blend = key.state.blend.is_some();
        let cutout = key.state.alpha_cutoff == 128;
        let fragment = match key.family {
            Diffuse if blend => "fragment_diffuse_blend",
            NormalSpecular if blend => "fragment_specular_blend",
            GeometricDiffuse if blend => "fragment_geometric_diffuse_blend",
            GeometricSpecular if blend => "fragment_geometric_specular_blend",
            Diffuse if cutout => "fragment_diffuse_cutout",
            NormalSpecular if cutout => "fragment_specular_cutout",
            Map(_) => "fragment",
            FourLayerRevealAddMultiply => "fragment_four_layer",
            LayerSelected => "fragment_selected",
            ColorDoubleBlend => "fragment_color_double_blend",
            ColorAddMultiply => "fragment_color_add_multiply",
            Ember => "fragment",
            Lava => "fragment_lava",
            Wallbuy => "fragment_wallbuy",
            UnlitReplace => "fragment_replace",
            UnlitAdd => "fragment_add",
            UnlitDecalAdd => "fragment_decal_add",
            UnlitDecalMultiply => "fragment_decal_multiply",
            GeometricGloss => "fragment_geometric_gloss",
            GeometricDiffuse => "fragment_geometric_diffuse",
            Lightmapped | Layered | ThreeLayerReveal => "fragment",
            Diffuse => "fragment_diffuse",
            RevealDiffuse => "fragment_diffuse_reveal",
            NormalSpecular => "fragment_specular",
            RevealNormalSpecular => "fragment_specular_reveal",
            GeometricSpecular => "fragment_geometric_specular",
            DiffuseDoubleMultiply => "fragment_diffuse_double_multiply",
            DiffuseColorMultiply => "fragment_diffuse_multiply",
            ColorMultiply => "fragment_multiply",
            ColorBlend => "fragment_blend",
            ColorAdd => "fragment_add",
            ThreeLayerDoubleReveal => "fragment_double_reveal",
            RevealLayered => "fragment_reveal",
            SpecularLayered => "fragment_specular",
            RevealSpecularLayered => "fragment_reveal_specular",
            BaseSpecularLayered => "fragment_base_specular_layer",
            BaseSpecularRevealLayered => "fragment_base_specular_reveal_layer",
            ColorThreeLayerReveal => "fragment_color_three_reveal",
            ColorThreeLayerSpecular => "fragment_color_three_specular",
            DiffuseLayerMultiply => "fragment_diffuse_layer_multiply",
            DiffuseRevealMultiply => "fragment_diffuse_reveal_multiply",
            ThreeLayerRetainedSpecular => "fragment_retained_specular",
            ThreeLayerNormals => "fragment_three_normals",
            LayerAdd => "fragment_layer_add",
            RevealAdd => "fragment_reveal_add",
            RevealMultiply => "fragment_reveal_multiply",
            ColorThreeLayerNormal => "fragment_color_three_normal",
            BaseSpecularThreeLayerReveal => "fragment_base_specular_three_layer_reveal",
            BaseSpecularThreeLayerDoubleReveal => {
                "fragment_base_specular_three_layer_double_reveal"
            }
            DiffuseLayered => "fragment_diffuse_layer",
            DiffuseRevealLayered => "fragment_diffuse_reveal_layer",
            NoBaseGlossRevealLayered => "fragment_no_base_gloss_reveal_layer",
            GeometricLayered => "fragment_geometric_layer",
        };
        let mut layout = vec![
            self.scene_layout.clone(),
            self.object_layout.clone(),
            key.family.material_layout().clone(),
        ];
        if key.family.samples_depth() {
            layout.push(effect_scene_layout(depth_filtering));
        }
        RenderPipelineDescriptor {
            label: Some("T6 lightmapped world".into()),
            layout,
            vertex: VertexState {
                shader: shader.clone(),
                entry_point: Some(vertex.into()),
                buffers,
                ..default()
            },
            fragment: Some(super::hybrid::gbuffer::fragment(
                shader,
                fragment,
                ColorTargetState {
                    format: super::frame::NATIVE_COLOR_FORMAT,
                    blend: key.state.blend,
                    write_mask: key.state.color_write,
                },
                key.hybrid,
                key.state.depth_write,
            )),
            ..key.state.raster_pipeline(samples)
        }
    }
}

pub(crate) struct PreparedNativeMaterial {
    map_shader: Option<Handle<Shader>>,
    bind_group: BindGroup,
    family: NativeWorldFamily,
    pub(crate) hit_texture: Option<super::hybrid::materials::HitTexture>,
}

impl RenderAsset for PreparedNativeMaterial {
    type SourceAsset = NativeWorldMaterial;
    type Param = (
        SRes<RenderDevice>,
        SRes<PipelineCache>,
        SRes<RenderAssets<GpuImage>>,
    );

    fn prepare_asset(
        source: Self::SourceAsset,
        _: AssetId<Self::SourceAsset>,
        (device, cache, images): &mut SystemParamItem<Self::Param>,
        _: Option<&Self>,
    ) -> Result<Self, PrepareAssetError<Self::SourceAsset>> {
        let family = source.family();
        let Some(bind_group) = super::material_group::create(
            "native world material",
            device,
            &cache.get_bind_group_layout(family.material_layout()),
            images,
            source.textures(),
            |out| source.uniforms(out),
        ) else {
            return Err(PrepareAssetError::RetryNextUpdate(source));
        };
        let map_shader = source.map_shader();
        let hit_texture = if super::hybrid::enabled() {
            super::hybrid::materials::HitTexture::world(&source)
        } else {
            None
        };
        Ok(Self {
            map_shader,
            bind_group,
            family,
            hit_texture,
        })
    }
}

#[derive(Component, Default)]
pub(super) struct NativeObjectOffset(pub u32);

#[derive(Resource, Default, Deref)]
pub(super) struct NativeObjectUniforms(DynamicUniformBuffer<NativeWorldObject>);

fn prepare_object_uniforms(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut uniforms: ResMut<NativeObjectUniforms>,
    views: Query<&RenderVisibleEntities, With<NativeWorldScene>>,
    mut objects: Query<(&NativeWorldObject, &mut NativeObjectOffset)>,
) {
    let buffer = &mut uniforms.0;
    let mut previous = None;
    buffer.clear();
    for visible in &views {
        for class in [
            visible.get::<NativeWorldSurface>(),
            visible.get::<super::native_water::NativeWaterSurface>(),
        ]
        .into_iter()
        .flatten()
        {
            for (&entity, _) in class.iter_visible() {
                if let Ok((object, mut offset)) = objects.get_mut(entity) {
                    offset.0 = match previous {
                        Some((ref last, index)) if last == object => index,
                        _ => {
                            let index = buffer.push(object);
                            previous = Some((*object, index));
                            index
                        }
                    };
                }
            }
        }
    }
    if !buffer.is_empty() {
        buffer.write_buffer(&device, &queue);
    }
}

#[derive(Resource, Default)]
pub(crate) struct NativeUniformGroups {
    scene: Group,
    object: Group,
}

fn prepare_uniform_groups(
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    pipeline: Res<NativePipeline>,
    scenes: Res<ComponentUniforms<NativeWorldScene>>,
    objects: Res<NativeObjectUniforms>,
    masks: Res<super::projectors::Prepared>,
    mut groups: ResMut<NativeUniformGroups>,
) {
    let bindings = Bindings(&device, &cache);
    bindings.scene(&mut groups.scene, &pipeline.scene_layout, &scenes, &masks);
    bindings.uniform(&mut groups.object, &pipeline.object_layout, &objects);
}

// Bevy retains non-mesh bins between frames. Only the draw identity lives
// here. Buffers, uniforms, visibility and motion still update every frame.
#[derive(Default)]
pub(crate) struct OpaqueBins(MainEntityHashMap<OpaqueDraw>);

struct OpaqueDraw {
    entity: Entity,
    pipeline: CachedRenderPipelineId,
    geometry: UntypedAssetId,
    visible: bool,
}

impl OpaqueBins {
    pub(super) fn queue(
        &mut self,
        phase: &mut BinnedRenderPhase<Opaque3d>,
        (entity, main): (Entity, MainEntity),
        pipeline: CachedRenderPipelineId,
        draw_function: DrawFunctionId,
        geometry: UntypedAssetId,
    ) {
        // Each queue system has its own cache and a single draw function.
        if let Some(draw) = self.0.get_mut(&main) {
            if draw.entity == entity && draw.pipeline == pipeline && draw.geometry == geometry {
                draw.visible = true;
                return;
            }
            phase.remove(main);
        }
        phase.add(
            Opaque3dBatchSetKey {
                pipeline,
                draw_function,
                material_bind_group_index: None,
                slabs: MeshSlabs::default(),
                lightmap_slab: None,
            },
            Opaque3dBinKey { asset_id: geometry },
            (entity, main),
            InputUniformIndex::default(),
            BinnedRenderPhaseType::NonMesh,
        );
        self.0.insert(
            main,
            OpaqueDraw {
                entity,
                pipeline,
                geometry,
                visible: true,
            },
        );
    }

    pub(super) fn sweep(
        views: &mut HashMap<RetainedViewEntity, Self>,
        phases: &mut ViewBinnedRenderPhases<Opaque3d>,
    ) {
        views.retain(|view, bins| {
            let Some(phase) = phases.get_mut(view) else {
                return false;
            };
            bins.0.retain(|&main, draw| {
                let visible = std::mem::take(&mut draw.visible);
                if !visible {
                    phase.remove(main);
                }
                visible
            });
            !bins.0.is_empty()
        });
    }
}

#[cfg(test)]
#[test]
fn opaque_bins_follow_visibility_and_draw_replacements() {
    let main = MainEntity::from(Entity::PLACEHOLDER);
    let view = RetainedViewEntity::new(main, None, 0);
    let mut phases = ViewBinnedRenderPhases::<Opaque3d>::default();
    let mut bins = HashMap::<_, OpaqueBins>::default();
    let world = AssetId::<NativeWorldGeometry>::default().untyped();
    let other = AssetId::<Image>::default().untyped();
    for (id, pipeline, geometry) in [
        (1, 0, world),
        (1, 0, world),
        (2, 0, world),
        (2, 1, world),
        (2, 1, other),
    ] {
        phases.prepare_for_new_frame(view, GpuPreprocessingMode::None);
        let entity = Entity::from_raw_u32(id).unwrap();
        bins.entry(view).or_default().queue(
            phases.get_mut(&view).unwrap(),
            (entity, main),
            CachedRenderPipelineId::new(pipeline),
            DrawFunctionId(0),
            geometry,
        );
        OpaqueBins::sweep(&mut bins, &mut phases);
        let draws = &phases.get(&view).unwrap().non_mesh_items;
        assert_eq!(draws.len(), 1);
        let ((batch, bin), draw) = draws.first().unwrap();
        assert_eq!(batch.pipeline.id(), pipeline);
        assert_eq!(bin.asset_id, geometry);
        assert_eq!(draw.entities.get(&main), Some(&entity));
    }
    phases.prepare_for_new_frame(view, GpuPreprocessingMode::None);
    OpaqueBins::sweep(&mut bins, &mut phases);
    assert!(phases.get(&view).unwrap().is_empty());
    assert!(bins.is_empty());
}

pub(crate) fn queue_native_world(
    mut motion: ResMut<super::dlss::NativeMotion>,
    pipeline: Res<NativePipeline>,
    cache: Res<PipelineCache>,
    mut variants: ResMut<SpecializedRenderPipelines<NativePipeline>>,
    mut phases: ResMut<ViewBinnedRenderPhases<Opaque3d>>,
    draw_functions: Res<DrawFunctions<Opaque3d>>,
    geometries: Res<RenderAssets<PreparedNativeGeometry>>,
    materials: Res<RenderAssets<PreparedNativeMaterial>>,
    views: Query<
        (
            &ExtractedView,
            &RenderVisibleEntities,
            &Msaa,
            Option<&ExtractedEffectView>,
        ),
        (With<NativeWorldScene>, With<ViewTarget>),
    >,
    surfaces: Query<(&ExtractedNativeSurface, &NativeWorldObject)>,
    mut queued: Local<HashMap<RetainedViewEntity, OpaqueBins>>,
    mut translucent: ResMut<NativeOrderedDraws>,
) {
    translucent.0.retain(|(view, _), draws| {
        draws.clear();
        views
            .iter()
            .any(|(candidate, ..)| candidate.retained_view_entity == *view)
    });
    let draw_function = draw_functions
        .read()
        .id::<(SetItemPipeline, DrawNativeWorld)>();
    for (view, visible, msaa, effect_view) in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let Some(visible) = visible.get::<NativeWorldSurface>() else {
            continue;
        };
        let mut motion = motion.for_view(view.retained_view_entity);
        let queued = queued.entry(view.retained_view_entity).or_default();
        for (&entity, &main_entity) in visible.iter_visible() {
            let Ok((surface, object)) = surfaces.get(entity) else {
                continue;
            };
            let Some(geometry) = geometries.get(surface.geometry) else {
                continue;
            };
            let Some(material) = materials.get(surface.material) else {
                continue;
            };
            let key = NativePipelineKey {
                map_shader: material.map_shader.clone(),
                hybrid: super::hybrid::enabled() && surface.pass != NativeWorldPass::Translucent,
                state: surface.state,
                family: material.family,
                vertex_stride: geometry.vertex_stride,
            };
            let key = match effect_view {
                Some(depth) => key.for_view(msaa, depth),
                None if key.family.samples_depth() => continue,
                None => (key, msaa.samples(), false),
            };
            let pipeline = variants.specialize(&cache, &pipeline, key);
            if let Some(motion) = motion.as_deref_mut() {
                motion.queue(
                &cache,
                entity,
                object,
                &geometry.primary,
                &geometry.indices,
                surface.primary_byte_offset,
                surface.first_index,
                surface.index_count,
                geometry.vertex_stride,
                None,
                false,
                surface.state,
                surface.pass == NativeWorldPass::EmissiveOpaque
                    || matches!(material.family, NativeWorldFamily::Map(layout) if layout.animated)
                    || matches!(
                        material.family,
                        NativeWorldFamily::Ember | NativeWorldFamily::Lava
                    ),
            );
            }
            if surface.pass != NativeWorldPass::Opaque {
                translucent
                    .0
                    .entry((view.retained_view_entity, surface.pass))
                    .or_default()
                    .push(NativeOrderedDraw {
                        entity,
                        model: false,
                        pipeline,
                        sort_key: (surface.sort_key, surface.source_surface_index),
                    });
                continue;
            }
            queued.queue(
                phase,
                (entity, main_entity),
                pipeline,
                draw_function,
                surface.geometry.untyped(),
            );
        }
    }
    OpaqueBins::sweep(&mut queued, &mut phases);
}

#[derive(Resource, Default)]
pub(crate) struct NativeOrderedDraws(
    pub(crate) HashMap<(RetainedViewEntity, NativeWorldPass), Vec<NativeOrderedDraw>>,
);

pub(crate) struct NativeOrderedDraw {
    pub(crate) entity: Entity,
    pub(crate) model: bool,
    pub(crate) pipeline: CachedRenderPipelineId,
    pub(crate) sort_key: (u64, u32),
}

struct DrawNativeWorld;

impl<P: PhaseItem> RenderCommand<P> for DrawNativeWorld {
    type Param = (
        SRes<NativeUniformGroups>,
        SRes<RenderAssets<PreparedNativeMaterial>>,
        SRes<RenderAssets<PreparedNativeGeometry>>,
    );
    type ViewQuery = &'static DynamicUniformIndex<NativeWorldScene>;
    type ItemQuery = (&'static ExtractedNativeSurface, &'static NativeObjectOffset);

    fn render<'w>(
        _: &P,
        scene: ROQueryItem<'w, '_, Self::ViewQuery>,
        item: Option<ROQueryItem<'w, '_, Self::ItemQuery>>,
        (groups, materials, geometries): SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some((surface, object)) = item else {
            return RenderCommandResult::Skip;
        };
        let groups = groups.into_inner();
        let materials = materials.into_inner();
        let geometries = geometries.into_inner();
        let (Some((_, scene_group)), Some((_, object_group)), Some(material), Some(geometry)) = (
            &groups.scene,
            &groups.object,
            materials.get(surface.material),
            geometries.get(surface.geometry),
        ) else {
            return RenderCommandResult::Skip;
        };
        draw_surface(
            pass,
            surface,
            material,
            geometry,
            scene_group,
            object_group,
            scene.index(),
            object.0,
        );
        RenderCommandResult::Success
    }
}

fn draw_surface<'w>(
    pass: &mut TrackedRenderPass<'w>,
    surface: &ExtractedNativeSurface,
    material: &'w PreparedNativeMaterial,
    geometry: &'w PreparedNativeGeometry,
    scene_group: &'w BindGroup,
    object_group: &'w BindGroup,
    scene_offset: u32,
    object_offset: u32,
) {
    pass.set_bind_group(0, scene_group, &[scene_offset]);
    pass.set_bind_group(1, object_group, &[object_offset]);
    pass.set_bind_group(2, &material.bind_group, &[]);
    pass.set_vertex_buffer(0, geometry.primary.slice(surface.primary_byte_offset..));
    if material.family.auxiliary_stride().is_some() {
        let auxiliary = geometry
            .auxiliary
            .as_ref()
            .expect("native layered world requires the original auxiliary vertex stream");
        pass.set_vertex_buffer(1, auxiliary.slice(surface.auxiliary_byte_offset..));
    }
    pass.set_index_buffer(geometry.indices.slice(..), IndexFormat::Uint16);
    pass.draw_indexed(
        surface.first_index..surface.first_index + surface.index_count,
        0,
        0..1,
    );
}

pub(super) fn render_ordered<const PASS: u8>(
    view: ViewQuery<(
        &ExtractedView,
        &super::frame::NativeSceneColor,
        &ViewDepthStencilTexture,
        &ExtractedCamera,
        Option<&bevy::camera::MainPassResolutionOverride>,
        &DynamicUniformIndex<NativeWorldScene>,
        Option<(
            &super::native_effect::PreparedEffectView,
            &DynamicUniformIndex<super::native_effect::NativeFxFrame>,
        )>,
    )>,
    draws: Res<NativeOrderedDraws>,
    cache: Res<PipelineCache>,
    groups: Res<NativeUniformGroups>,
    materials: Res<RenderAssets<PreparedNativeMaterial>>,
    geometries: Res<RenderAssets<PreparedNativeGeometry>>,
    surfaces: Query<(&ExtractedNativeSurface, &NativeObjectOffset)>,
    models: super::native_model::ModelOrderedRenderer,
    mut ctx: RenderContext,
) {
    let (stage, label) = match PASS {
        x if x == NativeWorldPass::QuasiOpaque as u8 => {
            (NativeWorldPass::QuasiOpaque, "T6 quasi-opaque")
        }
        x if x == NativeWorldPass::EmissiveOpaque as u8 => {
            (NativeWorldPass::EmissiveOpaque, "T6 emissiveOpaque")
        }
        x if x == NativeWorldPass::RefractiveOpaque as u8 => {
            (NativeWorldPass::RefractiveOpaque, "T6 refractive opaque")
        }
        x if x == NativeWorldPass::Translucent as u8 => {
            (NativeWorldPass::Translucent, "T6 translucent")
        }
        _ => unreachable!("ordered renderer requires an ordered source stage"),
    };
    let (view, target, depth, camera, resolution, scene, effect_depth) = view.into_inner();
    let Some(draws) = draws
        .0
        .get(&(view.retained_view_entity, stage))
        .filter(|draws| !draws.is_empty())
    else {
        return;
    };
    let attachments = target.material_attachments(false);
    let hybrid = target.gbuffer.is_some() && stage != NativeWorldPass::Translucent;
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(label),
        color_attachments: if hybrid {
            &attachments
        } else {
            &attachments[..1]
        },
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(viewport) =
        bevy::camera::Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution)
    {
        pass.set_camera_viewport(&viewport);
    }
    let world_groups = groups.scene.as_ref().zip(groups.object.as_ref());
    for draw in draws {
        if draw.model {
            if let Some(pipeline) = cache.get_render_pipeline(draw.pipeline) {
                pass.set_render_pipeline(pipeline);
                models.draw(draw.entity, view, effect_depth, &mut pass);
            }
            continue;
        }
        let Some(((_, scene_group), (_, object_group))) = world_groups else {
            continue;
        };
        let (Some(pipeline), Ok((surface, object))) = (
            cache.get_render_pipeline(draw.pipeline),
            surfaces.get(draw.entity),
        ) else {
            continue;
        };
        let (Some(material), Some(geometry)) = (
            materials.get(surface.material),
            geometries.get(surface.geometry),
        ) else {
            continue;
        };
        pass.set_render_pipeline(pipeline);
        if material.family.samples_depth() {
            let Some((depth, frame)) = effect_depth else {
                continue;
            };
            pass.set_bind_group(3, &depth.bind_group, &[frame.index()]);
        }
        draw_surface(
            &mut pass,
            surface,
            material,
            geometry,
            scene_group,
            object_group,
            scene.index(),
            object.0,
        );
    }
}

pub(crate) fn shader_game_time(seconds: f32) -> Vec4 {
    let fraction = seconds - seconds.floor();
    let (sin, cos) = (fraction * std::f32::consts::TAU).sin_cos();
    Vec4::new(sin, cos, fraction, seconds)
}

#[cfg(test)]
#[test]
fn retained_draw_data_tracks_changes_and_removal() {
    use bevy::{ecs::schedule::ScheduleLabel, render::extract_plugin::ExtractPlugin};

    use super::native_model::ModelSourceObject;

    let mut app = App::new();
    app.add_plugins((
        ExtractPlugin::<RenderApp>::new(
            |_, _| {},
            Render::base_schedule,
            Render.intern(),
            RenderSystems::ExtractCommands.intern(),
            RenderSystems::PostCleanup.intern(),
        ),
        ExtractComponentPlugin::<NativeWorldObject>::default(),
        ExtractComponentPlugin::<ModelSourceObject>::default(),
    ));
    app.sub_app_mut(RenderApp).update_schedule = Some(Render.intern());
    let object = NativeWorldObject {
        world_rows: [Vec4::ZERO; 4],
        reflection_lighting_sh0: Vec4::X,
        reflection_lighting_sh1: Vec4::Y,
        reflection_lighting_sh2: Vec4::Z,
        color: Vec4::ONE,
        primary: [Vec4::ZERO; 4],
    };
    let model = app.world_mut().spawn(ModelSourceObject(object)).id();
    app.update();
    let model_render = app.world().get::<RenderEntity>(model).unwrap().id();
    let model_color = |app: &App| {
        let draw = app.sub_app(RenderApp).world().entity(model_render);
        assert!(!draw.contains::<NativeWorldObject>());
        draw.get::<ModelSourceObject>().map(|source| source.0.color)
    };
    assert_eq!(model_color(&app), Some(Vec4::ONE));
    app.world_mut()
        .get_mut::<ModelSourceObject>(model)
        .unwrap()
        .0
        .color = Vec4::Y;
    let entity = app.world_mut().spawn(object).id();
    app.update();
    let render = app.world().get::<RenderEntity>(entity).unwrap().id();
    let read = |app: &App| {
        let world = app.sub_app(RenderApp).world();
        let draw = world.entity(render).get_ref::<NativeWorldObject>()?;
        Some((draw.last_changed(), draw.color))
    };
    assert_eq!(model_color(&app), Some(Vec4::Y));
    let initial = read(&app).unwrap();
    assert_eq!(initial.1, Vec4::ONE);
    app.update();
    assert_eq!(read(&app), Some(initial));

    app.world_mut()
        .get_mut::<NativeWorldObject>(entity)
        .unwrap()
        .color = Vec4::X;
    app.update();
    let changed = read(&app).unwrap();
    assert_eq!(changed.1, Vec4::X);
    app.world_mut()
        .get_mut::<RenderEntity>(entity)
        .unwrap()
        .set_changed();
    app.update();
    let refreshed = read(&app).unwrap();
    assert_eq!(refreshed.1, Vec4::X);
    assert_ne!(refreshed.0, changed.0);

    app.world_mut()
        .entity_mut(entity)
        .remove::<NativeWorldObject>();
    app.update();
    assert_eq!(read(&app), None);
}
