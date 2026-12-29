mod bindings;
mod family;
use family::NativeModelFamily;
mod layout;
use super::uniform_group::{Bindings, Group};

use super::animated_models::{AnimatedModel, DynamicLightingOrigin};
use super::material::MaterialTexture;
use super::native_effect::{
    ExtractedEffectView, NativeFxFrame, PreparedEffectView, effect_scene_layout,
};
use super::native_weapon_view::{
    NativeModelDrawMatrices, NativeWeaponOwners, draw_constants, viewmodel_projection,
};
use super::skinning::{PreparedAnimatedModel, PreparedSkin};
use super::{
    lighting::lighting_lookup_scale,
    model_lighting::ModelLightingAtlas,
    native::{
        NativeOrderedDraw, NativeOrderedDraws, NativeWorldGeometry, NativeWorldObject,
        NativeWorldPass, NativeWorldScene, NativeWorldState, OpaqueBins, PreparedNativeGeometry,
    },
};
use bevy::render::uniform::DynamicUniformIndex;
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::{self, RenderLayers, VisibilityClass},
    core_pipeline::core_3d::Opaque3d,
    diagnostic::FrameCount,
    ecs::{
        query::ROQueryItem,
        system::{
            SystemParam, SystemParamItem,
            lifetimeless::{SQuery, SRes},
        },
    },
    mesh::VertexBufferLayout,
    platform::collections::{HashMap, hash_map::Entry},
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_asset::{
            AssetExtractionError, PrepareAssetError, RenderAsset, RenderAssetPlugin, RenderAssets,
        },
        render_phase::{
            AddRenderCommand, DrawFunctions, PhaseItem, RenderCommand, RenderCommandResult,
            SetItemPipeline, TrackedRenderPass, ViewBinnedRenderPhases,
        },
        render_resource::{
            binding_types::{sampler, texture_2d, texture_3d, uniform_buffer},
            *,
        },
        renderer::{RenderDevice, RenderQueue},
        sync_component::{SyncComponent, SyncComponentPlugin},
        sync_world::{MainEntity, MainEntityHashMap, RenderEntity},
        texture::GpuImage,
        view::{ExtractedView, RenderVisibleEntities, RetainedViewEntity, ViewTarget},
    },
    shader::load_shader_library,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GeometricProgram {
    Blended(bool),
    VertexLit,
    Diffuse,
    AlphaTest,
    VertexOcclusion(bool),
}

#[derive(Clone)]
pub(crate) struct NativeModelTextures {
    pub color_map: MaterialTexture,
    pub normal_map: MaterialTexture,
    pub reflection_probe: MaterialTexture,
}

#[derive(Clone)]
pub(crate) struct NativeModelDiffuseTextures {
    pub color_map: MaterialTexture,
    pub normal_map: MaterialTexture,
}

#[derive(Clone)]
pub(crate) struct NativeModelThreeLayerTextures {
    pub normal_map: MaterialTexture,
    pub layers: [MaterialTexture; 3],
    pub reflection_probe: MaterialTexture,
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelTileConstants {
    pub scales: Vec4,
    pub heights_ao: Vec4,
    pub reflection: Vec4,
}

#[derive(Clone)]
pub(crate) struct NativeModelTileSpecular {
    pub layers: [MaterialTexture; 2],
    pub probe: MaterialTexture,
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelSingleLayerConstants {
    pub source: [Vec4; 4],
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelFourLayerConstants {
    pub source: [Vec4; 13],
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelParallaxConstants {
    pub source: [Vec4; 11],
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeClanTagConstants {
    pub controls: Vec4,
    pub atlas: Vec4,
    pub characters: Vec4,
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeClothRevealConstants {
    pub source: [Vec4; 4],
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeFlickerConstants {
    pub controls: Vec4,
    pub map_column: Vec4,
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelEmissiveConstants {
    pub controls: Vec4,
    pub gloss_push: Vec4,
}

#[derive(Clone, Copy, ShaderType)]
struct NativeModelCamoParameters {
    weapon_param6: Vec4,
    metal: u32,
}

#[derive(ShaderType)]
struct NativeModelScriptedScene {
    sun_position: Vec4,
    sun_diffuse: Vec4,
    game_time: Vec4,
    hero_lighting: [Vec4; 3],
}

#[derive(Default, Clone, Copy, ShaderType)]
struct NativeModelScriptInputs {
    vectors: [Vec4; 4],
    weapon3: Vec4,
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelSmokeConstants {
    pub source: [Vec4; 6],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Unlit3LayerProgram {
    Opaque,
    Coverage,
    Alpha,
    AlphaNoFalloff,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum EmissiveProgram {
    Alcatraz,
    Transparent,
    ScriptedGlow,
    ScriptMulti { alpha_test: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum NormalSpecularProgram {
    Grid,
    VertexLit,
    Scrolling,
    Blended { unattenuated_reflection: bool },
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeSourceCharacterConstants {
    pub source: [Vec4; 5],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum SourceCharacterProgram {
    Ember,
    Glass,
    Fritz { cutout: bool },
    Hair,
    Skin { cutout: bool },
    ClothEmissive,
    SkinEmissive,
    RevealEmissive { cutout: bool },
}

impl SourceCharacterProgram {
    fn extra_textures(self) -> usize {
        match self {
            Self::Ember | Self::Fritz { .. } => 3,
            Self::Glass | Self::Hair => 0,
            Self::ClothEmissive | Self::Skin { .. } => 1,
            Self::SkinEmissive | Self::RevealEmissive { .. } => 2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum SourceLitProgram {
    BlendedHero,
    GeometricHero,
    NormalHero,
    CutoutHero,
    ColorDetail,
    NormalDetail,
    CutoutNormalDetail,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum NativeModelUnlitProgram {
    Replace,
    Multiply,
    Blend,
    Add,
    ViewmodelAdd,
    ViewmodelSqrtAlpha,
    ViewmodelAlpha,
    ViewmodelOpaque,
}

#[derive(Clone)]
pub(crate) struct NativeWeaponDetail {
    pub map: MaterialTexture,
    pub parameters: Vec4,
    pub hero_lighting: bool,
}

#[derive(Clone)]
pub(crate) struct NativeModelFlagDetail {
    pub normal_map: MaterialTexture,
    pub detail_map: MaterialTexture,
    pub scale: Vec4,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum NativeReticleProgram {
    Dynamic,
    DynamicTwoColor,
    Static,
    Ui3d,
}
#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeReticleConstants {
    pub source: [Vec4; 5],
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeSonarConstants {
    pub source: [Vec4; 10],
}
#[derive(Clone, Copy, PartialEq, ShaderType)]
struct NativeSonarCodeView {
    z_near: Vec4,
    target_size: Vec4,
    viewport: Vec4,
}
struct ModelSonarGroup {
    key: [TextureViewId; 3],
    source: NativeSonarCodeView,
    frame: UniformBuffer<NativeSonarCodeView>,
    group: BindGroup,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum NativeEffectModelProgram {
    DistortOpaque,
    DistortAlpha,
    ScrollingFeather,
    ScrollingFalloff,
    ElectricDisc,
    LightSphere,
    Portal,
    SkyPillar,
    ElectricSphere,
    ElectricSphereAlpha,
    IceBlizzard,
    IceStatic,
    Tendril,
    WaterReveal,
    OrbScroll,
}
impl NativeEffectModelProgram {
    fn entry_points(self) -> (&'static str, &'static str) {
        match self {
            Self::DistortOpaque => ("vertex_unlit", "distort_opaque"),
            Self::DistortAlpha => ("vertex_unlit", "distort_alpha"),
            Self::ScrollingFeather => ("vertex_unlit", "scrolling_feather"),
            Self::ScrollingFalloff => ("vertex_unlit", "scrolling_falloff"),
            Self::ElectricDisc => ("vertex_unlit", "electric_disc"),
            Self::LightSphere => ("vertex_sphere", "light_sphere"),
            Self::Portal => ("vertex_portal", "portal"),
            Self::SkyPillar => ("vertex_unlit", "sky_pillar"),
            Self::ElectricSphere => ("vertex", "electric_sphere"),
            Self::ElectricSphereAlpha => ("vertex", "electric_sphere_alpha"),
            Self::IceBlizzard => ("vertex", "ice_blizzard"),
            Self::IceStatic => ("vertex", "ice_static"),
            Self::Tendril => ("vertex_unlit", "tendril"),
            Self::WaterReveal => ("vertex", "water_reveal"),
            Self::OrbScroll => ("vertex", "orb_scroll"),
        }
    }
    pub(crate) fn probe(self) -> bool {
        matches!(
            self,
            Self::ElectricSphere
                | Self::ElectricSphereAlpha
                | Self::IceBlizzard
                | Self::IceStatic
                | Self::WaterReveal
                | Self::OrbScroll
        )
    }
    fn depth(self) -> bool {
        matches!(
            self,
            Self::DistortAlpha
                | Self::ScrollingFeather
                | Self::ElectricDisc
                | Self::LightSphere
                | Self::SkyPillar
                | Self::ElectricSphere
                | Self::ElectricSphereAlpha
                | Self::IceBlizzard
        )
    }
    fn atlas_texture(self) -> bool {
        matches!(self, Self::WaterReveal)
    }
    fn scripts(self) -> bool {
        matches!(self, Self::SkyPillar | Self::WaterReveal)
    }
}
#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeEffectModelConstants {
    pub source: [Vec4; 12],
}

#[derive(Asset, TypePath, Clone)]
pub(crate) enum NativeModelMaterial {
    Map(Box<super::native_map::MapMaterial>),
    Objective {
        base: MaterialTexture,
        constants: NativeSourceCharacterConstants,
    },
    ProjectedDecal(MaterialTexture),
    Cornea {
        normal: MaterialTexture,
        mask: MaterialTexture,
        constants: NativeSourceCharacterConstants,
    },
    Effect {
        program: NativeEffectModelProgram,
        textures: Vec<MaterialTexture>,
        probe: Option<MaterialTexture>,
        constants: NativeEffectModelConstants,
    },
    SourceCharacter {
        program: SourceCharacterProgram,
        base: NativeModelTextures,
        specular: MaterialTexture,
        emission: Option<MaterialTexture>,
        mask: Option<MaterialTexture>,
        reveal: Option<MaterialTexture>,
        constants: NativeSourceCharacterConstants,
    },
    SourceLit {
        program: SourceLitProgram,
        color: MaterialTexture,
        normal: Option<MaterialTexture>,
        specular: MaterialTexture,
        probe: MaterialTexture,
        detail: Option<MaterialTexture>,
        occlusion: Vec4,
        detail_parameters: Vec4,
    },
    SmokePillar {
        textures: [MaterialTexture; 6],
        constants: NativeModelSmokeConstants,
    },
    Flag {
        textures: [MaterialTexture; 3],
        detail: Option<NativeModelFlagDetail>,
        occlusion_amount: Vec4,
        params: Vec4,
    },
    Canopy {
        quasi: bool,
        base: MaterialTexture,
        constants: NativeModelCanopyConstants,
    },
    RevealDiffuse {
        base: NativeModelDiffuseTextures,
        reveal: Vec4,
    },
    MappedOcclusion {
        detail: Option<NativeWeaponDetail>,
        base: NativeModelTextures,
        specular_map: MaterialTexture,
        occlusion_map: MaterialTexture,
    },
    Feather3Layer {
        layers: [MaterialTexture; 3],
        constants: NativeModelParallaxConstants,
    },
    Unlit3Layer {
        layers: [MaterialTexture; 3],
        probe: MaterialTexture,
        constants: NativeModelParallaxConstants,
        vertex_lit: bool,
        program: Unlit3LayerProgram,
    },
    FourLayers {
        layers: [MaterialTexture; 4],
        probe: MaterialTexture,
        constants: NativeModelFourLayerConstants,
        vertex_lit: bool,
        fog: bool,
    },
    DetailDiffuse {
        base: NativeModelDiffuseTextures,
        detail_map: MaterialTexture,
        detail_scale: Vec4,
        vertex_lit: bool,
    },
    Unlit {
        base: MaterialTexture,
        program: NativeModelUnlitProgram,
        scale_rgb: Vec4,
    },
    DecalMultiply(MaterialTexture),
    DecalAdd(MaterialTexture),
    TileBlend {
        textures: [MaterialTexture; 6],
        specular: Option<NativeModelTileSpecular>,
        constants: NativeModelTileConstants,
        vertex_lit: bool,
    },
    ImplicitSpecular(NativeModelTextures),
    VertexLitSpecular(NativeModelTextures),
    VertexOcclusion(NativeModelTextures, bool),
    Diffuse(NativeModelDiffuseTextures, bool),
    BlendedDiffuse(NativeModelDiffuseTextures, bool),
    AlphaDiffuse(NativeModelDiffuseTextures),
    GeometricDiffuse {
        base: MaterialTexture,
        program: GeometricProgram,
    },
    GeometricSpecular {
        base: MaterialTexture,
        specular_map: MaterialTexture,
        reflection_probe: MaterialTexture,
        occlusion_amount: Vec4,
        vertex_lit: bool,
        transparent: bool,
    },
    NormalSpecular {
        program: NormalSpecularProgram,
        base: NativeModelTextures,
        specular_map: MaterialTexture,
        occlusion_amount: Vec4,
    },
    AlphaSpecular {
        vertex_lit: bool,
        base: NativeModelTextures,
        specular_map: MaterialTexture,
        occlusion_amount: Vec4,
    },
    Ui3dReticle {
        noise: MaterialTexture,
        constants: NativeReticleConstants,
    },
    Sonar {
        textures: [MaterialTexture; 2],
        constants: NativeSonarConstants,
    },
    Reticle {
        program: NativeReticleProgram,
        textures: [MaterialTexture; 2],
        constants: NativeReticleConstants,
    },
    OpticLens {
        textures: [MaterialTexture; 4],
        probe: MaterialTexture,
        controls: Vec4,
    },
    SingleLayer {
        layer: MaterialTexture,
        probe: MaterialTexture,
        constants: NativeModelSingleLayerConstants,
    },
    Staff3Layer {
        textures: NativeModelThreeLayerTextures,
        off: MaterialTexture,
        constants: NativeModelParallaxConstants,
        emission_on: Vec4,
    },
    Crystal3Layer {
        vertex_lit: bool,
        textures: NativeModelThreeLayerTextures,
        constants: NativeModelParallaxConstants,
    },
    Camo3Layer {
        textures: NativeModelThreeLayerTextures,
        constants: NativeModelParallaxConstants,
        weapon_normal_map: MaterialTexture,
        weapon_param6: Vec4,
        metal: bool,
    },
    PhongEmissive {
        program: EmissiveProgram,
        vertex_lit: bool,
        base: NativeModelTextures,
        specular_map: MaterialTexture,
        glow_map: MaterialTexture,
        constants: NativeModelEmissiveConstants,
    },
    Flicker {
        base: NativeModelTextures,
        flicker_map: MaterialTexture,
        emissive_map: MaterialTexture,
        constants: NativeFlickerConstants,
    },
    ClanTag {
        base: NativeModelTextures,
        detail_map: MaterialTexture,
        constants: NativeClanTagConstants,
    },
    TransparentPhong {
        player_icon: bool,
        base: NativeModelTextures,
        specular_map: MaterialTexture,
        controls: Vec4,
    },
    Cloth {
        base: NativeModelTextures,
        specular_map: MaterialTexture,
    },
    ClothReveal {
        base: NativeModelTextures,
        specular_map: MaterialTexture,
        temporal_map: MaterialTexture,
        constants: NativeClothRevealConstants,
        alpha_test: bool,
    },
    ZombieEyes(MaterialTexture),
}

#[derive(Clone, Copy, ShaderType)]
pub(crate) struct NativeModelCanopyConstants {
    pub lighting: Vec4,
    pub tint: Vec4,
}

#[derive(Clone)]
pub(crate) enum ModelGeometry {
    Static(Handle<NativeWorldGeometry>),
    Animated {
        model: Handle<AnimatedModel>,
        instance: Entity,
        lod: usize,
        surface: usize,
    },
}

#[derive(Clone, Copy)]
enum ExtractedModelGeometry {
    Static(AssetId<NativeWorldGeometry>),
    Animated {
        model: AssetId<AnimatedModel>,
        instance: Entity,
        lod: usize,
        surface: usize,
    },
}

impl ExtractedModelGeometry {
    fn asset_id(self) -> bevy::asset::UntypedAssetId {
        match self {
            Self::Static(asset) => asset.untyped(),
            Self::Animated { model, .. } => model.untyped(),
        }
    }

    fn instance(self) -> Option<Entity> {
        match self {
            Self::Static(_) => None,
            Self::Animated { instance, .. } => Some(instance),
        }
    }

    fn buffers<'a>(
        self,
        static_models: &'a RenderAssets<PreparedNativeGeometry>,
        animated_models: &'a RenderAssets<PreparedAnimatedModel>,
        skin: Option<&'a PreparedSkin>,
        static_offset: u64,
    ) -> Option<(&'a Buffer, &'a Buffer, u64, bool)> {
        match self {
            Self::Static(id) => {
                let model = static_models.get(id)?;
                Some((&model.primary, &model.indices, static_offset, true))
            }
            Self::Animated {
                model,
                lod,
                surface,
                ..
            } => {
                let model = animated_models.get(model)?;
                let skin = skin?;
                if !skin.matches(model, lod) {
                    return None;
                }
                Some((
                    &skin.vertices,
                    &model.indices,
                    *model.lods.get(lod)?.surface_offsets.get(surface)?,
                    skin.ready,
                ))
            }
        }
    }
}

#[derive(Component, Clone)]
#[require(VisibilityClass)]
#[component(on_add = visibility::add_visibility_class::<NativeModelSurface>)]
pub(crate) struct NativeModelSurface {
    pub pass: NativeWorldPass,
    pub sort_key: (u64, u32),
    pub vertex_lighting: Option<(Handle<ModelVertexLighting>, u64)>,
    pub geometry: ModelGeometry,
    pub material: Handle<NativeModelMaterial>,
    pub state: NativeWorldState,
    pub primary_byte_offset: u64,
    pub first_index: u32,
    pub index_count: u32,
    pub placement: Entity,
    pub colors_index: usize,
    pub visibility: u8,
}

#[derive(Component)]
pub(crate) struct ExtractedNativeModelSurface {
    pass: NativeWorldPass,
    sort_key: (u64, u32),
    vertex_lighting: Option<(AssetId<ModelVertexLighting>, u64)>,
    geometry: ExtractedModelGeometry,
    material: AssetId<NativeModelMaterial>,
    state: NativeWorldState,
    primary_byte_offset: u64,
    first_index: u32,
    index_count: u32,
    placement: MainEntity,
    script_owner: MainEntity,
    colors_index: usize,
    visibility: u8,
    viewmodel: bool,
}

// Models read the same camera-relative data as world surfaces, but pack their
// own NativeModelObject per placement. Keep this input out of the world UBO.
#[derive(Component, Clone, Copy, PartialEq, ExtractComponent)]
#[extract_app(RenderApp)]
#[extract_component_filter(super::native::ChangedForRender<Self>)]
pub(crate) struct ModelSourceObject(pub NativeWorldObject);

impl SyncComponent<RenderApp> for NativeModelSurface {
    type Target = ExtractedNativeModelSurface;
}

fn extract_model_surfaces(
    mut commands: Commands,
    surfaces: Extract<
        Query<
            (RenderEntity, &NativeModelSurface, Option<&RenderLayers>),
            Or<(
                Changed<NativeModelSurface>,
                Changed<RenderEntity>,
                Changed<RenderLayers>,
            )>,
        >,
    >,
    instances: Extract<
        Query<(
            RenderEntity,
            Option<&crate::enemies::ActorRig>,
            Option<&crate::enemies::ActorSkin>,
        )>,
    >,
    mut previous_len: Local<usize>,
) {
    if surfaces.is_empty() {
        return;
    }
    let mut extracted = Vec::with_capacity(*previous_len);
    for (entity, surface, layers) in &surfaces {
        let mut script_owner = surface.placement;
        let geometry = match &surface.geometry {
            ModelGeometry::Static(handle) => ExtractedModelGeometry::Static(handle.id()),
            ModelGeometry::Animated {
                model,
                instance,
                lod,
                surface,
            } => {
                let Ok((instance, rig, skin)) = instances.get(*instance) else {
                    commands
                        .entity(entity)
                        .remove::<ExtractedNativeModelSurface>();
                    continue;
                };
                if let Some(owner) = crate::enemies::model_owner(rig, skin) {
                    script_owner = owner;
                }
                ExtractedModelGeometry::Animated {
                    model: model.id(),
                    instance: instance.into(),
                    lod: *lod,
                    surface: *surface,
                }
            }
        };
        extracted.push((
            entity,
            ExtractedNativeModelSurface {
                pass: surface.pass,
                sort_key: surface.sort_key,
                vertex_lighting: surface
                    .vertex_lighting
                    .as_ref()
                    .map(|(handle, offset)| (handle.id(), *offset)),
                geometry,
                material: surface.material.id(),
                state: surface.state,
                primary_byte_offset: surface.primary_byte_offset,
                first_index: surface.first_index,
                index_count: surface.index_count,
                placement: surface.placement.into(),
                script_owner: script_owner.into(),
                colors_index: surface.colors_index,
                visibility: surface.visibility,
                viewmodel: layers.is_some_and(|layers| layers.intersects(&RenderLayers::layer(1))),
            },
        ));
    }
    *previous_len = extracted.len();
    commands.try_insert_batch(extracted);
}

#[derive(ShaderType)]
struct NativeModelScene {
    world: NativeWorldScene,
    lighting_lookup_scale: Vec4,
    target_size: Vec4,
}

/// cb3 and the four primary-light rows still fit one 256-byte offset.
#[derive(ShaderType)]
struct NativeModelObject {
    world_rows: [Vec4; 4],
    grid_lighting_coords_and_vis: Vec4,
    grid_lighting_sh0: Vec4,
    grid_lighting_sh1: Vec4,
    grid_lighting_sh2: Vec4,
    reflection_lighting_sh0: Vec4,
    reflection_lighting_sh1: Vec4,
    reflection_lighting_sh2: Vec4,
    primary: [Vec4; 4],
}

pub(crate) struct NativeModelPlugin;

impl Plugin for NativeModelPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<ModelVertexLighting>()
            .init_asset::<NativeModelMaterial>()
            .add_plugins((
                RenderAssetPlugin::<PreparedModelVertexLighting>::default(),
                SyncComponentPlugin::<NativeModelSurface>::default(),
                ExtractComponentPlugin::<ModelSourceObject>::default(),
                ExtractComponentPlugin::<DynamicLightingOrigin>::default(),
                RenderAssetPlugin::<PreparedModelMaterial, GpuImage>::default(),
            ));
        load_shader_library!(app, "native_model.wesl");
        load_shader_library!(app, "native_model_variants.wesl");
        load_shader_library!(app, "native_source_lit_model.wesl");
        load_shader_library!(app, "native_scripted_model.wesl");
        load_shader_library!(app, "native_character_model.wesl");
        load_shader_library!(app, "native_weapon_model_staff.wesl");
        load_shader_library!(app, "native_weapon_model_optic.wesl");
        load_shader_library!(app, "native_camo.wesl");

        load_shader_library!(app, "native_weapon_model_code.wesl");
        load_shader_library!(app, "native_model_draw.wesl");
        let pipeline = ModelPipeline::new(app);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(pipeline)
            .init_resource::<SpecializedRenderPipelines<ModelPipeline>>()
            .init_resource::<ModelUniforms>()
            .init_resource::<ModelBindGroups>()
            .init_resource::<ModelScriptOwners>()
            .add_systems(
                ExtractSchedule,
                (extract_script_owners, extract_model_surfaces),
            )
            .add_render_command::<Opaque3d, (SetItemPipeline, DrawNativeModel)>()
            .add_systems(
                Render,
                (
                    queue_models
                        .after(super::native::queue_native_world)
                        .in_set(RenderSystems::Queue),
                    prepare_model_groups
                        .after(super::native_rangefinder_ui::RangefinderUiSystems::Prepare)
                        .after(super::native_sonar::PrepareSonarViews)
                        .in_set(RenderSystems::PrepareBindGroups),
                ),
            );
    }
}

#[derive(Resource)]
pub(crate) struct ModelPipeline {
    shader: Handle<Shader>,
    scripted_shader: Handle<Shader>,
    tile_shader: Handle<Shader>,
    unlit_shader: Handle<Shader>,
    plinth_shader: Handle<Shader>,
    reticle_shader: Handle<Shader>,
    sonar_shader: Handle<Shader>,
    objective_shader: Handle<Shader>,
    projected_shader: Handle<Shader>,
    effect_shader: Handle<Shader>,
    scene_layout: BindGroupLayoutDescriptor,
    scripted_scene_layout: BindGroupLayoutDescriptor,
    object_layout: BindGroupLayoutDescriptor,
    draw_matrix_object_layout: BindGroupLayoutDescriptor,
    ui3d_view_layout: BindGroupLayoutDescriptor,
    sonar_view_layout: BindGroupLayoutDescriptor,
    scripted_object_layout: BindGroupLayoutDescriptor,
    lighting_layout: BindGroupLayoutDescriptor,
}

impl ModelPipeline {
    fn new(app: &mut App) -> Self {
        Self {
            shader: shader_entry!(app, "native_model_entry.wesl"),
            scripted_shader: shader_entry!(app, "native_scripted_model_entry.wesl"),
            tile_shader: shader_entry!(app, "native_tile_model_entry.wesl"),
            unlit_shader: shader_entry!(app, "native_unlit_model_entry.wesl"),
            plinth_shader: shader_entry!(app, "native_plinth_model_entry.wesl"),
            effect_shader: shader_entry!(app, "native_effect_model.wesl"),
            objective_shader: shader_entry!(app, "native_objective_model_entry.wesl"),
            projected_shader: shader_entry!(app, "native_projected_model_entry.wesl"),
            reticle_shader: shader_entry!(app, "native_weapon_model_reticle_entry.wesl"),
            sonar_shader: shader_entry!(app, "native_weapon_model_sonar_entry.wesl"),
            scene_layout: super::projectors::layout(
                "native model scene",
                &BindGroupLayoutEntries::single(
                    ShaderStages::VERTEX_FRAGMENT,
                    uniform_buffer::<NativeModelScene>(true),
                ),
            ),
            scripted_scene_layout: super::projectors::layout(
                "native scripted model scene",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::VERTEX_FRAGMENT,
                    (
                        uniform_buffer::<NativeModelScene>(true),
                        uniform_buffer::<NativeModelScriptedScene>(true),
                    ),
                ),
            ),
            draw_matrix_object_layout: BindGroupLayoutDescriptor::new(
                "native weapon model source view",
                &BindGroupLayoutEntries::with_indices(
                    ShaderStages::VERTEX_FRAGMENT,
                    (
                        (0, uniform_buffer::<NativeModelObject>(true)),
                        (2, uniform_buffer::<NativeModelDrawMatrices>(true)),
                    ),
                ),
            ),
            sonar_view_layout: BindGroupLayoutDescriptor::new(
                "native MMS scene and generated sonar depth",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        texture_2d(TextureSampleType::Float { filterable: false }),
                        sampler(SamplerBindingType::NonFiltering),
                        texture_2d(TextureSampleType::Float { filterable: true }),
                        sampler(SamplerBindingType::Filtering),
                        bevy::render::render_resource::binding_types::texture_2d(
                            TextureSampleType::Depth,
                        ),
                        sampler(SamplerBindingType::Filtering),
                        uniform_buffer::<NativeSonarCodeView>(false),
                    ),
                ),
            ),
            ui3d_view_layout: super::material_group::material_layout(
                "native UI3D generated window5",
                [0],
                None,
                [],
            ),
            object_layout: BindGroupLayoutDescriptor::new(
                "native model object",
                &BindGroupLayoutEntries::single(
                    ShaderStages::VERTEX_FRAGMENT,
                    uniform_buffer::<NativeModelObject>(true),
                ),
            ),
            scripted_object_layout: BindGroupLayoutDescriptor::new(
                "native model object with source script vectors",
                &BindGroupLayoutEntries::with_indices(
                    ShaderStages::VERTEX_FRAGMENT,
                    (
                        (0, uniform_buffer::<NativeModelObject>(true)),
                        (1, uniform_buffer::<NativeModelScriptInputs>(true)),
                    ),
                ),
            ),
            lighting_layout: BindGroupLayoutDescriptor::new(
                "native model lighting atlas",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        texture_3d(TextureSampleType::Float { filterable: true }),
                        sampler(SamplerBindingType::Filtering),
                    ),
                ),
            ),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct ModelPipelineKey {
    map_shader: Option<Handle<Shader>>,
    animated: bool,
    hybrid: bool,
    traced_material: bool,
    samples: u32,
    state: NativeWorldState,
    family: NativeModelFamily,
    depth_filtering: bool,
}

impl SpecializedRenderPipeline for ModelPipeline {
    type Key = ModelPipelineKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        use NativeModelFamily::*;
        let shader = match key.family {
            Map(_) => key.map_shader.as_ref().expect("Model source shader"),
            Objective => &self.objective_shader,
            ProjectedDecal => &self.projected_shader,
            Sonar => &self.sonar_shader,
            Reticle(_) => &self.reticle_shader,
            Effect(_) => &self.effect_shader,
            family if family.depth() => &self.plinth_shader,
            Unlit(_) | DecalMultiply | DecalAdd => &self.unlit_shader,
            TileBlend { .. } => &self.tile_shader,
            ZombieEyes => &self.scripted_shader,
            family if family.scripted_vertex() => &self.scripted_shader,
            _ => &self.shader,
        };
        let mut layout = vec![
            if key.family == NativeModelFamily::ProjectedDecal {
                effect_scene_layout(key.depth_filtering)
            } else if key.family.view_constants() {
                self.scripted_scene_layout.clone()
            } else {
                self.scene_layout.clone()
            },
            if key.family.draw_matrices() {
                self.draw_matrix_object_layout.clone()
            } else if key.family.script_inputs() {
                self.scripted_object_layout.clone()
            } else {
                self.object_layout.clone()
            },
            key.family.material_layout().clone(),
        ];
        if key.family == NativeModelFamily::Sonar {
            layout.push(self.sonar_view_layout.clone());
        } else if key.family == NativeModelFamily::Reticle(NativeReticleProgram::Ui3d) {
            layout.push(self.ui3d_view_layout.clone());
        } else if key.family.atlas_texture() {
            layout.push(self.lighting_layout.clone());
        } else if key.family.depth() {
            layout.push(effect_scene_layout(key.depth_filtering));
        }
        let mut fragment = super::hybrid::gbuffer::fragment(
            shader,
            key.family.fragment_entry(),
            ColorTargetState {
                format: super::frame::NATIVE_COLOR_FORMAT,
                blend: key.state.blend,
                write_mask: key.state.color_write,
            },
            key.hybrid,
            key.state.depth_write && !matches!(key.family, NativeModelFamily::Effect(_)),
        );
        if key.animated && key.hybrid {
            fragment
                .shader_defs
                .push(bevy::shader::ShaderDefVal::Bool("ANIMATED".into(), true));
        }
        if key.traced_material {
            // The non-MRT display pass gets its direct light from the ray resolve.
            fragment.shader_defs.push(bevy::shader::ShaderDefVal::Bool(
                "TRACED_MATERIAL".into(),
                true,
            ));
        }
        RenderPipelineDescriptor {
            label: Some("T6 original light-probe static model".into()),
            layout,
            vertex: VertexState {
                shader: shader.clone(),
                entry_point: Some(key.family.vertex_entry().into()),
                buffers: key.family.vertex_buffers(),
                ..default()
            },
            fragment: Some(fragment),
            ..key.state.raster_pipeline(key.samples)
        }
    }
}

pub(crate) struct PreparedModelMaterial {
    map_shader: Option<Handle<Shader>>,
    bind_group: BindGroup,
    family: NativeModelFamily,
    pub(crate) hit_texture: Option<super::hybrid::materials::HitTexture>,
}

impl RenderAsset for PreparedModelMaterial {
    type SourceAsset = NativeModelMaterial;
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
            "native model material",
            device,
            &cache.get_bind_group_layout(family.material_layout()),
            images,
            source.textures(),
            |out| source.uniforms(out),
        ) else {
            return Err(PrepareAssetError::RetryNextUpdate(source));
        };
        let map_shader = match &source {
            NativeModelMaterial::Map(material) => Some(material.shader.clone()),
            _ => None,
        };
        let hit_texture = if super::hybrid::enabled() {
            super::hybrid::materials::HitTexture::model(&source)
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

#[derive(Clone, Copy)]
struct ModelSceneOffsets {
    normal: u32,
    without_sun: u32,
}

impl NativeModelScene {
    fn upload(mut self, scenes: &mut DynamicUniformBuffer<Self>) -> ModelSceneOffsets {
        let normal = scenes.push(&self);
        self.world.sun_diffuse = Vec4::ZERO;
        let without_sun = scenes.push(&self);
        ModelSceneOffsets {
            normal,
            without_sun,
        }
    }
}

struct ViewOffsets {
    scenes: [ModelSceneOffsets; 2],
    scripted: Option<u32>,
}

#[derive(Resource, Default)]
struct ModelUniforms {
    scenes: DynamicUniformBuffer<NativeModelScene>,
    weapon_scene: Option<ModelSceneOffsets>,
    weapon_draws: Vec<(Entity, CachedRenderPipelineId)>,
    scripted_scenes: DynamicUniformBuffer<NativeModelScriptedScene>,
    objects: DynamicUniformBuffer<NativeModelObject>,
    scripts: DynamicUniformBuffer<NativeModelScriptInputs>,
    draw_matrices: DynamicUniformBuffer<NativeModelDrawMatrices>,
    draw_matrix_offsets: HashMap<(RetainedViewEntity, MainEntity), u32>,
    scene_offsets: HashMap<RetainedViewEntity, ViewOffsets>,
    // A placement can have both grid-lit and unlit surfaces.
    object_offsets: [MainEntityHashMap<(u32, bool)>; 2],
    script_offsets: MainEntityHashMap<u32>,
}

#[derive(Resource, Default)]
struct ModelScriptOwners(MainEntityHashMap<NativeModelScriptInputs>);

fn extract_script_owners(
    mut owners: ResMut<ModelScriptOwners>,
    source: Extract<
        Query<
            (Entity, &crate::presentation::cues::CueParameters),
            Changed<crate::presentation::cues::CueParameters>,
        >,
    >,
    mut removed: Extract<RemovedComponents<crate::presentation::cues::CueParameters>>,
) {
    for entity in removed.read() {
        owners.0.remove(&MainEntity::from(entity));
    }
    for (entity, inputs) in &source {
        owners.0.insert(
            entity.into(),
            NativeModelScriptInputs {
                vectors: inputs.vectors,
                ..default()
            },
        );
    }
}

#[derive(Resource, Default)]
struct ModelBindGroups {
    scene: Group,
    scripted_scene: Group<(BufferId, BufferId)>,
    object: Group,
    draw_matrices: Group<(BufferId, BufferId)>,
    scripted_object: Group<(BufferId, BufferId)>,
    lighting: Group<TextureViewId>,
    ui3d: Group<TextureViewId>,
    sonar: HashMap<RetainedViewEntity, ModelSonarGroup>,
}

fn prepare_model_groups(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    pipeline: Res<ModelPipeline>,
    mut uniforms: ResMut<ModelUniforms>,
    atlas: Option<Res<ModelLightingAtlas>>,
    masks: Res<super::projectors::Prepared>,
    mut groups: ResMut<ModelBindGroups>,
    ui3d: Option<Res<super::native_rangefinder_ui::PreparedRangefinderUi>>,
    images: Res<RenderAssets<GpuImage>>,
    sonar_views: Query<(
        &ExtractedView,
        &ViewTarget,
        &NativeFxFrame,
        &ExtractedEffectView,
        Option<&super::native_sonar::PreparedSonarView>,
    )>,
) {
    groups.sonar.retain(|view, _| {
        sonar_views
            .iter()
            .any(|(source, _, _, _, sonar)| source.retained_view_entity == *view && sonar.is_some())
    });
    for (view, target, frame, depth, sonar) in &sonar_views {
        let (Some(sonar), Some(float_z)) = (sonar, images.get(depth.float_z)) else {
            continue;
        };
        assert!(
            !depth.filtering,
            "native MMS floatZ requires source point sampler0x61"
        );
        let size = target.main_texture().size();
        let source = NativeSonarCodeView {
            z_near: frame.z_near,
            target_size: Vec4::new(
                size.width as f32,
                size.height as f32,
                1. / size.width as f32,
                1. / size.height as f32,
            ),
            viewport: sonar.viewport,
        };
        let key = [
            float_z.texture_view.id(),
            sonar.color.id(),
            sonar.depth.id(),
        ];
        if let Some(prepared) = groups.sonar.get_mut(&view.retained_view_entity) {
            if prepared.key == key {
                if prepared.source != source {
                    prepared.source = source;
                    prepared.frame.set(source);
                    prepared.frame.write_buffer(&device, &queue);
                }
                continue;
            }
        }
        let mut frame = UniformBuffer::from(source);
        frame.write_buffer(&device, &queue);
        let float_sampler = device.create_sampler(&depth.sampler);
        let group = device.create_bind_group(
            "native MMS lens generated code inputs",
            &cache.get_bind_group_layout(&pipeline.sonar_view_layout),
            &BindGroupEntries::sequential((
                &float_z.texture_view,
                &float_sampler,
                &sonar.color,
                &sonar.sampler,
                &sonar.depth,
                &sonar.sampler,
                frame.binding().expect("MMS view upload"),
            )),
        );
        groups.sonar.insert(
            view.retained_view_entity,
            ModelSonarGroup {
                key,
                source,
                frame,
                group,
            },
        );
    }
    let bindings = Bindings(&device, &cache);
    bindings.sampled(
        &mut groups.ui3d,
        &pipeline.ui3d_view_layout,
        ui3d.as_ref().map(|image| (&image.view, &image.sampler)),
    );
    if uniforms.objects.is_empty() {
        groups.scene = None;
        groups.scripted_scene = None;
        groups.object = None;
        groups.scripted_object = None;
        groups.draw_matrices = None;
        groups.lighting = None;
        return;
    }
    uniforms.scenes.write_buffer(&device, &queue);
    uniforms.objects.write_buffer(&device, &queue);
    uniforms.scripted_scenes.write_buffer(&device, &queue);
    uniforms.scripts.write_buffer(&device, &queue);
    uniforms.draw_matrices.write_buffer(&device, &queue);
    bindings.scene(
        &mut groups.scene,
        &pipeline.scene_layout,
        &uniforms.scenes,
        &masks,
    );
    bindings.uniform(
        &mut groups.object,
        &pipeline.object_layout,
        &uniforms.objects,
    );
    bindings.sampled(
        &mut groups.lighting,
        &pipeline.lighting_layout,
        atlas.as_ref().map(|image| (&image.view, &image.sampler)),
    );
    // An empty DynamicUniformBuffer can still own the previous frame's allocation.
    let objects = uniforms.objects.buffer().unwrap().id();
    bindings.update(
        &mut groups.draw_matrices,
        &pipeline.draw_matrix_object_layout,
        (!uniforms.draw_matrices.is_empty())
            .then(|| (objects, uniforms.draw_matrices.buffer().unwrap().id())),
        || {
            BindGroupEntries::with_indices((
                (0, uniforms.objects.binding().unwrap()),
                (2, uniforms.draw_matrices.binding().unwrap()),
            ))
        },
    );
    bindings.update(
        &mut groups.scripted_object,
        &pipeline.scripted_object_layout,
        (!uniforms.scripts.is_empty()).then(|| (objects, uniforms.scripts.buffer().unwrap().id())),
        || {
            BindGroupEntries::sequential((
                uniforms.objects.binding().unwrap(),
                uniforms.scripts.binding().unwrap(),
            ))
        },
    );
    if masks.is_changed() {
        groups.scripted_scene = None;
    }
    bindings.update(
        &mut groups.scripted_scene,
        &pipeline.scripted_scene_layout,
        (!uniforms.scripted_scenes.is_empty()).then(|| {
            (
                uniforms.scenes.buffer().unwrap().id(),
                uniforms.scripted_scenes.buffer().unwrap().id(),
            )
        }),
        || {
            BindGroupEntries::with_indices((
                (0, uniforms.scenes.binding().unwrap()),
                (1, uniforms.scripted_scenes.binding().unwrap()),
                (16, &masks.view),
                (17, &masks.sampler),
                (18, masks.table.binding().unwrap()),
            ))
        },
    );
}

fn queue_models(
    pipeline: Res<ModelPipeline>,
    cache: Res<PipelineCache>,
    mut variants: ResMut<SpecializedRenderPipelines<ModelPipeline>>,
    mut phases: ResMut<ViewBinnedRenderPhases<Opaque3d>>,
    draw_functions: Res<DrawFunctions<Opaque3d>>,
    geometry_inputs: (
        ResMut<super::dlss::NativeMotion>,
        Res<RenderAssets<PreparedNativeGeometry>>,
        Res<RenderAssets<PreparedAnimatedModel>>,
        Query<&PreparedSkin>,
        Query<&DynamicLightingOrigin>,
        Res<super::native_light::FrameLights>,
    ),
    materials: Res<RenderAssets<PreparedModelMaterial>>,
    views: Query<(
        &ExtractedView,
        &RenderVisibleEntities,
        &ViewTarget,
        &Msaa,
        &NativeWorldScene,
        Option<&ExtractedEffectView>,
        Option<&bevy::camera::MainPassResolutionOverride>,
    )>,
    surfaces: Query<(&ExtractedNativeModelSurface, &ModelSourceObject)>,
    atlas: Option<ResMut<ModelLightingAtlas>>,
    frame: Res<FrameCount>,
    script_owners: Res<ModelScriptOwners>,
    weapon_owners: Res<NativeWeaponOwners>,
    uniforms: ResMut<ModelUniforms>,
    mut queued: Local<HashMap<RetainedViewEntity, OpaqueBins>>,
    mut ordered: ResMut<NativeOrderedDraws>,
) {
    let (mut motion, geometries, animated, skins, origins, lights) = geometry_inputs;
    let uniforms = uniforms.into_inner();
    uniforms.scenes.clear();
    uniforms.weapon_scene = None;
    uniforms.weapon_draws.clear();
    uniforms.scripted_scenes.clear();
    uniforms.objects.clear();
    uniforms.scripts.clear();
    uniforms.draw_matrices.clear();
    uniforms.draw_matrix_offsets.clear();
    uniforms.scene_offsets.clear();
    for offsets in &mut uniforms.object_offsets {
        offsets.clear();
    }
    uniforms.script_offsets.clear();
    let mut atlas = atlas;
    let draw_function = draw_functions
        .read()
        .id::<(SetItemPipeline, DrawNativeModel)>();
    for (view, visible, target, msaa, scene, effect_view, resolution) in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let Some(visible) = visible.get::<NativeModelSurface>() else {
            continue;
        };
        let scenes = [
            *scene,
            NativeWorldScene {
                view_projection_rows: viewmodel_projection(scene.view_projection_rows),
                ..*scene
            },
        ];
        let size = UVec2::new(
            target.main_texture().width(),
            target.main_texture().height(),
        );
        let target_size = size.as_vec2();
        let model_scene = |world| NativeModelScene {
            world,
            lighting_lookup_scale: lighting_lookup_scale(),
            target_size: Vec4::new(
                target_size.x,
                target_size.y,
                target_size.x.recip(),
                target_size.y.recip(),
            ),
        };
        let scene_offsets = scenes.map(|world| model_scene(world).upload(&mut uniforms.scenes));
        let upscale = resolution.is_some_and(|res| res.0.cmplt(size).any());
        let mut scripted = None;
        let mut motion = motion.for_view(view.retained_view_entity);
        let queued = queued.entry(view.retained_view_entity).or_default();
        for (&entity, &main_entity) in visible.iter_visible() {
            let Ok((surface, ModelSourceObject(source_object))) = surfaces.get(entity) else {
                continue;
            };
            let scene = &scenes[usize::from(surface.viewmodel)];
            if surface.index_count == 0 {
                continue;
            }
            let (Some((vertices, indices, offset, _)), Some(material)) = (
                surface.geometry.buffers(
                    &geometries,
                    &animated,
                    surface.geometry.instance().and_then(|e| skins.get(e).ok()),
                    surface.primary_byte_offset,
                ),
                materials.get(surface.material),
            ) else {
                continue;
            };
            assert!(
                offset.is_multiple_of(32) && offset < vertices.size(),
                "native static model requires its complete PACKED32 vertex range"
            );
            assert!(
                surface.index_count.is_multiple_of(3)
                    && surface
                        .first_index
                        .checked_add(surface.index_count)
                        .is_some_and(|end| u64::from(end) * 2 <= indices.size()),
                "native static model draw must reference complete source Uint16 triangles"
            );
            if scripted.is_none() && material.family.view_constants() {
                scripted = Some(uniforms.scripted_scenes.push(&NativeModelScriptedScene {
                    sun_position: scene.sun_position,
                    sun_diffuse: scene.sun_diffuse,
                    game_time: scene.game_time,
                    hero_lighting: [Vec4::X, Vec4::Y, Vec4::Z],
                }));
            }
            if material.family.script_inputs() {
                uniforms
                    .script_offsets
                    .entry(surface.script_owner)
                    .or_insert_with(|| {
                        let mut source = script_owners
                            .0
                            .get(&surface.script_owner)
                            .copied()
                            .unwrap_or_default();
                        if let Some(inputs) = weapon_owners.0.get(&surface.placement) {
                            source.weapon3.x = inputs.heat;
                        }
                        uniforms.scripts.push(&source)
                    });
            }
            let use_atlas = material.family.atlas();
            if let Entry::Vacant(entry) =
                uniforms.object_offsets[usize::from(use_atlas)].entry(surface.placement)
            {
                let mut primary = source_object.primary;
                let lighting = if use_atlas {
                    let Some(atlas) = atlas.as_deref_mut() else {
                        // A new view may be extracted before its lighting is ready.
                        continue;
                    };
                    let lighting = if let Some(instance) = surface.geometry.instance() {
                        let Ok(origin) = origins.get(instance) else {
                            continue;
                        };
                        atlas
                            .touch_dynamic_grid(surface.placement, origin.0, frame.0)
                            .map(|(lighting, index)| {
                                if let Some(rows) = lights.0.get(usize::from(index)) {
                                    primary = *rows;
                                }
                                lighting
                            })
                    } else {
                        atlas.touch(
                            surface.placement,
                            surface.colors_index,
                            surface.visibility,
                            frame.0,
                        )
                    };
                    let Some(lighting) = lighting else {
                        continue;
                    };
                    Some(lighting)
                } else {
                    None
                };
                let offset = uniforms.objects.push(&NativeModelObject {
                    world_rows: source_object.world_rows,
                    grid_lighting_coords_and_vis: lighting
                        .as_ref()
                        .map_or(Vec4::ZERO, |light| light.grid_coords_and_vis),
                    grid_lighting_sh0: lighting.as_ref().map_or(Vec4::ZERO, |light| light.sh[0]),
                    grid_lighting_sh1: lighting.as_ref().map_or(Vec4::ZERO, |light| light.sh[1]),
                    grid_lighting_sh2: lighting.as_ref().map_or(Vec4::ZERO, |light| light.sh[2]),
                    reflection_lighting_sh0: source_object.reflection_lighting_sh0,
                    reflection_lighting_sh1: source_object.reflection_lighting_sh1,
                    reflection_lighting_sh2: source_object.reflection_lighting_sh2,
                    primary,
                });
                entry.insert((offset, primary[0].w > 0.0));
            }
            if material.family.draw_matrices() {
                uniforms
                    .draw_matrix_offsets
                    .entry((view.retained_view_entity, surface.placement))
                    .or_insert_with(|| {
                        let inputs = weapon_owners
                            .0
                            .get(&surface.placement)
                            .copied()
                            .unwrap_or_default();
                        uniforms.draw_matrices.push(&draw_constants(
                            source_object,
                            scene,
                            size,
                            inputs,
                        ))
                    });
            }
            let depth_filtering = if material.family.depth() {
                let Some(view) = effect_view else {
                    continue;
                };
                view.filtering
            } else {
                false
            };
            let key = ModelPipelineKey {
                map_shader: material.map_shader.clone(),
                animated: super::hybrid::enabled() && surface.geometry.instance().is_some(),
                hybrid: super::hybrid::enabled() && surface.pass != NativeWorldPass::Translucent,
                traced_material: false,
                samples: msaa.samples(),
                state: surface.state,
                family: material.family,
                depth_filtering,
            };
            if let Some(active) = motion.as_ref()
                && upscale
                && surface.viewmodel
                && surface.pass != NativeWorldPass::Translucent
                && surface.state.blend.is_none()
                && surface.state.depth_write
                && !surface.state.color_write.is_empty()
                && !material.family.depth()
                && !material.family.draw_matrices()
            {
                if uniforms.weapon_scene.is_none() {
                    let world = NativeWorldScene {
                        view_projection_rows: viewmodel_projection(active.unjittered_projection()),
                        texture_mip_scale: 1.,
                        ..*scene
                    };
                    uniforms.weapon_scene = Some(model_scene(world).upload(&mut uniforms.scenes));
                }
                let material_pass = variants.specialize(
                    &cache,
                    &pipeline,
                    ModelPipelineKey {
                        hybrid: false,
                        animated: false,
                        traced_material: key.hybrid,
                        ..key.clone()
                    },
                );
                uniforms.weapon_draws.push((entity, material_pass));
            }
            let pipeline = variants.specialize(&cache, &pipeline, key);
            if let Some(motion) = motion.as_deref_mut() {
                motion.queue(
                    &cache,
                    entity,
                    source_object,
                    vertices,
                    indices,
                    offset,
                    surface.first_index,
                    surface.index_count,
                    32,
                    surface.geometry.instance(),
                    surface.viewmodel,
                    surface.state,
                    surface.pass == NativeWorldPass::EmissiveOpaque || material.family.reactive(),
                );
            }
            if surface.pass != NativeWorldPass::Opaque {
                ordered
                    .0
                    .entry((view.retained_view_entity, surface.pass))
                    .or_default()
                    .push(NativeOrderedDraw {
                        entity,
                        model: true,
                        pipeline,
                        sort_key: surface.sort_key,
                    });
                continue;
            }
            queued.queue(
                phase,
                (entity, main_entity),
                pipeline,
                draw_function,
                surface.geometry.asset_id(),
            );
        }
        uniforms.scene_offsets.insert(
            view.retained_view_entity,
            ViewOffsets {
                scenes: scene_offsets,
                scripted,
            },
        );
    }
    OpaqueBins::sweep(&mut queued, &mut phases);
    for draws in ordered.0.values_mut() {
        draws.sort_unstable_by_key(|draw| draw.sort_key);
    }
}

struct DrawNativeModel;

impl<P: PhaseItem> RenderCommand<P> for DrawNativeModel {
    type Param = (
        SRes<ModelUniforms>,
        SRes<ModelBindGroups>,
        SRes<RenderAssets<PreparedModelMaterial>>,
        SRes<RenderAssets<PreparedNativeGeometry>>,
        SRes<RenderAssets<PreparedAnimatedModel>>,
        SQuery<&'static PreparedSkin>,
        SRes<RenderAssets<PreparedModelVertexLighting>>,
    );
    type ViewQuery = (
        &'static ExtractedView,
        Option<(
            &'static PreparedEffectView,
            &'static DynamicUniformIndex<NativeFxFrame>,
        )>,
    );
    type ItemQuery = &'static ExtractedNativeModelSurface;

    fn render<'w>(
        _: &P,
        (view, depth): ROQueryItem<'w, '_, Self::ViewQuery>,
        surface: Option<ROQueryItem<'w, '_, Self::ItemQuery>>,
        (uniforms, groups, materials, geometries, animated, skins, lighting): SystemParamItem<
            'w,
            '_,
            Self::Param,
        >,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some(surface) = surface else {
            return RenderCommandResult::Skip;
        };
        let (uniforms, groups, materials, geometries) = (
            uniforms.into_inner(),
            groups.into_inner(),
            materials.into_inner(),
            geometries.into_inner(),
        );
        draw_model(
            surface,
            view,
            uniforms,
            groups,
            materials,
            geometries,
            animated.into_inner(),
            surface
                .geometry
                .instance()
                .and_then(|e| skins.get_inner(e).ok()),
            lighting.into_inner(),
            depth,
            None,
            pass,
        )
    }
}

#[derive(Asset, TypePath, Clone)]
pub(crate) struct ModelVertexLighting(pub Vec<u8>);

struct PreparedModelVertexLighting(Buffer);

impl RenderAsset for PreparedModelVertexLighting {
    type SourceAsset = ModelVertexLighting;
    type Param = SRes<RenderDevice>;

    fn asset_usage(_: &Self::SourceAsset) -> RenderAssetUsages {
        RenderAssetUsages::RENDER_WORLD
    }

    fn take_gpu_data(
        source: &mut Self::SourceAsset,
        _: Option<&Self>,
    ) -> Result<Self::SourceAsset, AssetExtractionError> {
        if source.0.is_empty() {
            return Err(AssetExtractionError::AlreadyExtracted);
        }
        Ok(ModelVertexLighting(std::mem::take(&mut source.0)))
    }

    fn byte_len(source: &Self::SourceAsset) -> Option<usize> {
        Some(source.0.len())
    }

    fn prepare_asset(
        source: Self::SourceAsset,
        _: AssetId<Self::SourceAsset>,
        device: &mut SystemParamItem<Self::Param>,
        _: Option<&Self>,
    ) -> Result<Self, PrepareAssetError<Self::SourceAsset>> {
        assert!(!source.0.is_empty() && source.0.len().is_multiple_of(4));
        Ok(Self(device.create_buffer_with_data(
            &BufferInitDescriptor {
                label: Some("Original static model vertex lighting"),
                contents: &source.0,
                usage: BufferUsages::VERTEX,
            },
        )))
    }
}

fn draw_model<'w>(
    surface: &ExtractedNativeModelSurface,
    view: &ExtractedView,
    uniforms: &'w ModelUniforms,
    groups: &'w ModelBindGroups,
    materials: &'w RenderAssets<PreparedModelMaterial>,
    geometries: &'w RenderAssets<PreparedNativeGeometry>,
    animated: &'w RenderAssets<PreparedAnimatedModel>,
    skin: Option<&'w PreparedSkin>,
    lighting: &'w RenderAssets<PreparedModelVertexLighting>,
    depth: Option<(
        &'w PreparedEffectView,
        &'w DynamicUniformIndex<NativeFxFrame>,
    )>,
    scene_override: Option<ModelSceneOffsets>,
    pass: &mut TrackedRenderPass<'w>,
) -> RenderCommandResult {
    let Some(material) = materials.get(surface.material) else {
        return RenderCommandResult::Skip;
    };
    let (
        Some((_, scene)),
        Some((_, object)),
        Some((vertices, indices, vertex_offset, true)),
        Some(scene_offsets),
        Some(&(object_offset, local_light)),
    ) = (
        &groups.scene,
        &groups.object,
        surface
            .geometry
            .buffers(geometries, animated, skin, surface.primary_byte_offset),
        uniforms.scene_offsets.get(&view.retained_view_entity),
        uniforms.object_offsets[usize::from(material.family.atlas())].get(&surface.placement),
    )
    else {
        return RenderCommandResult::Skip;
    };
    // Translated lit shaders inline the sun before applying the primary lamp.
    // The same visibility channel belongs to one light, including on old exports.
    let offsets = scene_override.unwrap_or(scene_offsets.scenes[usize::from(surface.viewmodel)]);
    let scene_offset = if matches!(material.family, NativeModelFamily::Map(layout) if layout.lighting)
        && (local_light
            || (super::hybrid::enabled() && surface.pass != NativeWorldPass::Translucent))
    {
        offsets.without_sun
    } else {
        offsets.normal
    };
    if material.family == NativeModelFamily::ProjectedDecal {
        let Some((depth, frame)) = depth else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(0, &depth.bind_group, &[frame.index()]);
    } else if material.family.view_constants() {
        let (Some((_, scripted_scene)), Some(offset)) =
            (&groups.scripted_scene, scene_offsets.scripted)
        else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(0, scripted_scene, &[scene_offset, offset]);
    } else {
        pass.set_bind_group(0, scene, &[scene_offset]);
    }
    if material.family.draw_matrices() {
        let (Some((_, matrices)), Some(&offset)) = (
            &groups.draw_matrices,
            uniforms
                .draw_matrix_offsets
                .get(&(view.retained_view_entity, surface.placement)),
        ) else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(1, matrices, &[object_offset, offset]);
    } else if material.family.script_inputs() {
        let (Some((_, scripted_object)), Some(&offset)) = (
            &groups.scripted_object,
            uniforms.script_offsets.get(&surface.script_owner),
        ) else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(1, scripted_object, &[object_offset, offset]);
    } else {
        pass.set_bind_group(1, object, &[object_offset]);
    }
    pass.set_bind_group(2, &material.bind_group, &[]);
    if material.family == NativeModelFamily::Sonar {
        let Some(sonar) = groups.sonar.get(&view.retained_view_entity) else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(3, &sonar.group, &[]);
    } else if material.family == NativeModelFamily::Reticle(NativeReticleProgram::Ui3d) {
        let Some((_, ui3d)) = &groups.ui3d else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(3, ui3d, &[]);
    } else if material.family.atlas_texture() {
        let Some((_, lighting)) = &groups.lighting else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(3, lighting, &[]);
    }
    if material.family.depth() && material.family != NativeModelFamily::ProjectedDecal {
        let Some((depth, frame)) = depth else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(3, &depth.bind_group, &[frame.index()]);
    }
    if material.family.vertex_lit() {
        let Some((handle, offset)) = surface.vertex_lighting else {
            return RenderCommandResult::Skip;
        };
        let Some(stream) = lighting.get(handle) else {
            return RenderCommandResult::Skip;
        };
        pass.set_vertex_buffer(1, stream.0.slice(offset..));
    }
    pass.set_vertex_buffer(0, vertices.slice(vertex_offset..));
    pass.set_index_buffer(indices.slice(..), IndexFormat::Uint16);
    pass.draw_indexed(
        surface.first_index..surface.first_index + surface.index_count,
        0,
        0..1,
    );
    RenderCommandResult::Success
}

#[derive(SystemParam)]
pub(crate) struct ModelOrderedRenderer<'w, 's> {
    surfaces: Query<'w, 's, &'static ExtractedNativeModelSurface>,
    uniforms: Res<'w, ModelUniforms>,
    groups: Res<'w, ModelBindGroups>,
    materials: Res<'w, RenderAssets<PreparedModelMaterial>>,
    geometries: Res<'w, RenderAssets<PreparedNativeGeometry>>,
    animated: Res<'w, RenderAssets<PreparedAnimatedModel>>,
    skins: Query<'w, 's, &'static PreparedSkin>,
    lighting: Res<'w, RenderAssets<PreparedModelVertexLighting>>,
}

impl ModelOrderedRenderer<'_, '_> {
    pub(super) fn weapon_ready(&self, cache: &PipelineCache) -> bool {
        self.uniforms.weapon_scene.is_some()
            && self
                .uniforms
                .weapon_draws
                .iter()
                .all(|&(_, id)| cache.get_render_pipeline(id).is_some())
    }

    pub(super) fn draw_weapon<'a>(
        &'a self,
        view: &ExtractedView,
        cache: &'a PipelineCache,
        pass: &mut TrackedRenderPass<'a>,
    ) {
        for &(entity, id) in &self.uniforms.weapon_draws {
            pass.set_render_pipeline(cache.get_render_pipeline(id).unwrap());
            self.draw_scene(entity, view, None, self.uniforms.weapon_scene, pass);
        }
    }

    pub(crate) fn draw<'a>(
        &'a self,
        entity: Entity,
        view: &ExtractedView,
        depth: Option<(
            &'a PreparedEffectView,
            &'a DynamicUniformIndex<NativeFxFrame>,
        )>,
        pass: &mut TrackedRenderPass<'a>,
    ) {
        self.draw_scene(entity, view, depth, None, pass);
    }

    fn draw_scene<'a>(
        &'a self,
        entity: Entity,
        view: &ExtractedView,
        depth: Option<(
            &'a PreparedEffectView,
            &'a DynamicUniformIndex<NativeFxFrame>,
        )>,
        scene_override: Option<ModelSceneOffsets>,
        pass: &mut TrackedRenderPass<'a>,
    ) {
        if let Ok(surface) = self.surfaces.get(entity) {
            draw_model(
                surface,
                view,
                &self.uniforms,
                &self.groups,
                &self.materials,
                &self.geometries,
                &self.animated,
                surface
                    .geometry
                    .instance()
                    .and_then(|e| self.skins.get(e).ok()),
                &self.lighting,
                depth,
                scene_override,
                pass,
            );
        }
    }
}

#[test]
fn weapon_camo_keeps_the_six_texture_slots_and_packed_material_flags() {
    let mut images = Assets::<Image>::default();
    let textures: [MaterialTexture; 6] =
        std::array::from_fn(|_| (images.add(Image::default()), default()));
    let ids = textures.each_ref().map(|(image, _)| image.id());
    let [
        normal_map,
        layer1_map,
        layer2_map,
        layer3_map,
        reflection_probe,
        weapon_normal_map,
    ] = textures;
    let params = Vec4::new(1.92, 1.67, 0.36, 10.55);
    let camo = NativeModelMaterial::Camo3Layer {
        textures: NativeModelThreeLayerTextures {
            normal_map,
            layers: [layer1_map, layer2_map, layer3_map],
            reflection_probe,
        },
        weapon_normal_map,
        weapon_param6: params,
        metal: true,
        constants: NativeModelParallaxConstants {
            source: [Vec4::ONE; 11],
        },
    };
    assert!(
        camo.textures()
            .map(|(binding, (image, _))| (binding, image.id()))
            .eq([0, 2, 4, 6, 8, 10].into_iter().zip(ids))
    );
    let mut bindings = Vec::new();
    camo.uniforms(&mut super::material_group::UniformWriter(
        &mut |slot, bytes| {
            bindings.push((slot, bytes.len()));
            if slot == 14 {
                assert_eq!(
                    bytes[..16],
                    params.to_array().map(f32::to_ne_bytes).as_flattened()[..]
                );
                assert_eq!(bytes[16..20], 1u32.to_ne_bytes());
            }
        },
    ));
    assert_eq!(bindings, [(12, 176), (14, 32)]);
}
