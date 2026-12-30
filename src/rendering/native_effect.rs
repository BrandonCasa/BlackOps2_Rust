use super::native::NativeWorldScene;
use super::uniform_group::{Bindings, Group};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::{self, VisibilityClass},
    core_pipeline::core_3d::{Transparent3d, TransparentSortingInfo3d},
    ecs::{
        query::{QueryItem, ROQueryItem},
        system::{SystemParamItem, lifetimeless::SRes},
    },
    mesh::VertexBufferLayout,
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::{
            AssetExtractionError, PrepareAssetError, RenderAsset, RenderAssetPlugin, RenderAssets,
        },
        render_phase::{
            AddRenderCommand, DrawFunctions, PhaseItem, PhaseItemExtraIndex, RenderCommand,
            RenderCommandResult, SetItemPipeline, TrackedRenderPass, ViewSortedRenderPhases,
        },
        render_resource::{
            binding_types::{sampler, texture_2d, uniform_buffer},
            *,
        },
        renderer::{RenderDevice, RenderQueue},
        sync_component::SyncComponent,
        texture::GpuImage,
        uniform::{ComponentUniforms, DynamicUniformIndex, UniformComponentPlugin},
        view::{ExtractedView, RenderVisibleEntities, ViewTarget},
    },
    shader::{ShaderDefVal, load_shader_library},
};

/// float_z stores zNear / viewDepth.
#[derive(Component, Clone)]
pub struct NativeEffectView {
    pub float_z: Handle<Image>,
    pub float_z_sampler: SamplerDescriptor<'static>,
    pub z_near: Vec4,
    pub render_target_size: Vec4,
}

#[derive(Component, Clone, Copy, ShaderType)]
pub struct NativeFxFrame {
    pub(crate) scene: NativeWorldScene,
    pub(crate) z_near: Vec4,
    render_target_size: Vec4,
    pub(crate) viewport_size: UVec2,
}

#[derive(Component)]
pub struct ExtractedEffectView {
    pub(crate) float_z: AssetId<Image>,
    pub(crate) sampler: SamplerDescriptor<'static>,
    pub(crate) filtering: bool,
    resolved_scene: Option<AssetId<Image>>,
}

fn filtering(descriptor: &SamplerDescriptor<'_>) -> bool {
    descriptor.mag_filter == FilterMode::Linear
        || descriptor.min_filter == FilterMode::Linear
        || descriptor.mipmap_filter == MipmapFilterMode::Linear
}

impl SyncComponent<RenderApp> for NativeEffectView {
    type Target = (
        NativeFxFrame,
        ExtractedEffectView,
        PreparedEffectView,
        PreparedCloudView,
    );
}

impl ExtractComponent<RenderApp> for NativeEffectView {
    type QueryData = (
        &'static Self,
        &'static NativeWorldScene,
        Option<&'static super::frame::NativeSceneImage>,
    );
    type QueryFilter = ();
    type Out = (NativeFxFrame, ExtractedEffectView);

    fn extract_component(
        (view, scene, resolved): QueryItem<'_, '_, Self::QueryData>,
    ) -> Option<Self::Out> {
        assert!(
            view.z_near.x.is_finite() && view.z_near.x > 0.0,
            "native zfeather requires the original positive zNear.x"
        );
        assert!(
            view.render_target_size.is_finite()
                && view.render_target_size.z > 0.0
                && view.render_target_size.w > 0.0,
            "native zfeather requires the original reciprocal render-target size"
        );
        assert!(
            view.float_z_sampler.compare.is_none(),
            "native floatZ requires an ordinary source sampler, not a comparison sampler"
        );
        Some((
            NativeFxFrame {
                scene: *scene,
                z_near: view.z_near,
                render_target_size: view.render_target_size,
                viewport_size: view.render_target_size.xy().as_uvec2(),
            },
            ExtractedEffectView {
                float_z: view.float_z.id(),
                sampler: view.float_z_sampler.clone(),
                filtering: filtering(&view.float_z_sampler),
                resolved_scene: resolved.map(|image| image.0.id()),
            },
        ))
    }
}

#[derive(Component, Clone, Copy, ShaderType, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct NativeEffectTransform {
    pub world_rows: [Vec4; 4],
    pub outdoor_rows: [Vec4; 3],
}

#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub(crate) struct NativeOutdoorMap {
    pub image: Handle<Image>,
    pub lookup_rows: [Vec4; 4],
    pub sampler: SamplerDescriptor<'static>,
}

#[derive(Component, Clone, Copy, ShaderType, ExtractComponent)]
#[extract_app(RenderApp)]
pub(crate) struct NativeCloudObject {
    pub world_rows: [Vec4; 4],
    pub outdoor_rows: [Vec4; 3],
    pub view_right: Vec4,
    pub view_up: Vec4,
    pub cloud_matrix: Vec4,
    pub velocity_world: Vec4,
    pub color: Vec4,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, TypePath)]
pub enum NativeEffectProgram {
    Zfeather,
    ZfeatherDissolve,
    SimpleFog,
    SimpleFogDissolve,
    Additive,
    AdditiveFeather,
    LocalAdditiveFeather,
    SimpleFeather,
    EyeFeather,
    SimpleAdditive,
    EyeAdditive,
    EyeLocalAdditive,
    EyeLocalFeather,
    FogLocalFeather,
    EyeFogFeather,
    OutdoorFeather,
    OutdoorFogFeather,
    CloudRain,
    CloudSnow,
    CloudSimple,
    CloudAdditive,
    CloudVertical,
    CloudOutdoorAdditive,
    Source {
        index: u8,
        distortion: bool,
        superflare: bool,
    },
}

impl NativeEffectProgram {
    // Attached sprites use the muzzle's world-space depth, including under
    // DLSS. The opaque pass already reserves the closest 1/64 of reverse Z
    // for the weapon. Offsetting a billboard towards the eye can move it all
    // the way to Z=1, in front of both the gun and a wall beside the barrel.
    fn draw_depth(self, viewmodel: bool, authored: CompareFunction) -> (CompareFunction, bool) {
        if !viewmodel {
            return (authored, false);
        }
        let eye_offset = matches!(
            self,
            Self::Additive
                | Self::EyeFeather
                | Self::EyeAdditive
                | Self::EyeLocalAdditive
                | Self::EyeLocalFeather
                | Self::EyeFogFeather
        );
        (CompareFunction::GreaterEqual, eye_offset)
    }

    pub(crate) fn distortion(self) -> bool {
        matches!(
            self,
            Self::Source {
                distortion: true,
                ..
            }
        )
    }
    pub(crate) fn superflare(self) -> bool {
        matches!(
            self,
            Self::Source {
                superflare: true,
                ..
            }
        )
    }
    pub(crate) fn outdoor(self) -> bool {
        matches!(self, Self::OutdoorFeather | Self::OutdoorFogFeather)
    }

    pub(crate) fn cloud(self) -> bool {
        matches!(
            self,
            Self::CloudRain
                | Self::CloudSnow
                | Self::CloudSimple
                | Self::CloudAdditive
                | Self::CloudVertical
                | Self::CloudOutdoorAdditive
        )
    }
    pub(crate) fn cloud_outdoor(self) -> bool {
        matches!(
            self,
            Self::CloudRain | Self::CloudSnow | Self::CloudOutdoorAdditive
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, TypePath)]
pub enum NativeEffectVertexLayout {
    Packed32,
    ParticleCloud8,
}

impl NativeEffectVertexLayout {
    fn stride(self) -> u64 {
        match self {
            Self::Packed32 => 32,
            Self::ParticleCloud8 => 8,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeEffectStencil {
    pub front: StencilFaceState,
    pub back: StencilFaceState,
    pub read_mask: u32,
    pub write_mask: u32,
    pub reference: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeEffectState {
    pub blend: BlendState,
    pub depth_compare: CompareFunction,
    pub cull_mode: Option<Face>,
    pub front_face: FrontFace,
    pub stencil: Option<NativeEffectStencil>,
}

#[derive(Asset, TypePath, Clone)]
pub struct NativeEffectMaterial {
    pub program: NativeEffectProgram,
    pub source_shader: Option<Handle<Shader>>,
    pub color_map: Handle<Image>,
    pub color_sampler: SamplerDescriptor<'static>,
    pub feather_parms: Vec4,
    pub additive_parms: [Vec4; 4],
    pub alpha_dissolve_parms: Vec4,
    pub source_constants: [Vec4; 16],
    pub alpha_test: Vec4,
    pub secondary: Option<(Handle<Image>, SamplerDescriptor<'static>)>,
    pub state: NativeEffectState,
}

#[derive(ShaderType)]
struct NativeEffectConstants {
    feather_parms: Vec4,
    additive_parms: [Vec4; 4],
    alpha_dissolve_parms: Vec4,
    source: [Vec4; 16],
    alpha_test: Vec4,
}

#[derive(Asset, TypePath, Clone)]
pub struct NativeEffectGeometry {
    pub layout: NativeEffectVertexLayout,
    pub vertices: Vec<u8>,
    pub indices: Vec<u8>,
}

pub type PackedSprite = [[u8; 32]; 4];

#[derive(Clone)]
pub enum EffectSource<M = Handle<NativeEffectGeometry>> {
    Sprite(PackedSprite),
    Mesh(M),
}

impl EffectSource {
    pub fn set_mesh(
        &mut self,
        meshes: &mut Assets<NativeEffectGeometry>,
        mesh: NativeEffectGeometry,
    ) {
        match self {
            // A trail starts as a billboard until the first pair of points.
            Self::Sprite(_) => *self = Self::Mesh(meshes.add(mesh)),
            Self::Mesh(handle) => {
                *meshes
                    .get_mut(handle.id())
                    .expect("particle owns its geometry") = mesh
            }
        }
    }
}

#[derive(Component, Clone)]
#[require(VisibilityClass)]
#[component(on_add = visibility::add_visibility_class::<NativeEffectDraw>)]
pub struct NativeEffectDraw {
    pub viewmodel: bool,
    pub geometry: EffectSource,
    pub material: Handle<NativeEffectMaterial>,
    pub first_index: u32,
    pub index_count: u32,
    pub sort_center: Vec3,
}

#[derive(Component)]
pub struct ExtractedEffectDraw {
    viewmodel: bool,
    geometry: EffectSource<AssetId<NativeEffectGeometry>>,
    material: AssetId<NativeEffectMaterial>,
    sprite_base: i32,
    first_index: u32,
    index_count: u32,
    sort_center: Vec3,
}

impl SyncComponent<RenderApp> for NativeEffectDraw {
    type Target = ExtractedEffectDraw;
}

impl ExtractComponent<RenderApp> for NativeEffectDraw {
    type QueryData = &'static Self;
    type QueryFilter = ();
    type Out = ExtractedEffectDraw;

    fn extract_component(draw: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        Some(ExtractedEffectDraw {
            viewmodel: draw.viewmodel,
            geometry: match &draw.geometry {
                EffectSource::Sprite(vertices) => EffectSource::Sprite(*vertices),
                EffectSource::Mesh(handle) => EffectSource::Mesh(handle.id()),
            },
            material: draw.material.id(),
            sprite_base: 0,
            first_index: draw.first_index,
            index_count: draw.index_count,
            sort_center: draw.sort_center,
        })
    }
}

pub struct NativeEffectPlugin;

/// Distortion needs resolvedPostSun after emissive FX.
#[derive(Resource, Default)]
pub(crate) struct DistortionPhases(pub ViewSortedRenderPhases<Transparent3d>);

impl Plugin for NativeEffectPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<NativeEffectGeometry>()
            .init_asset::<NativeEffectMaterial>()
            .add_plugins((
                ExtractComponentPlugin::<NativeEffectView>::default(),
                ExtractComponentPlugin::<NativeEffectTransform>::extract_visible(),
                ExtractComponentPlugin::<NativeEffectDraw>::extract_visible(),
                ExtractComponentPlugin::<NativeCloudObject>::extract_visible(),
                ExtractResourcePlugin::<NativeOutdoorMap>::default(),
                UniformComponentPlugin::<NativeFxFrame>::default(),
                UniformComponentPlugin::<NativeEffectTransform>::default(),
                UniformComponentPlugin::<NativeCloudObject>::default(),
                RenderAssetPlugin::<PreparedEffectGeometry>::default(),
                RenderAssetPlugin::<PreparedEffectMaterial, GpuImage>::default(),
            ));
        load_shader_library!(app, "native_fx.wesl");
        load_shader_library!(app, "native_cloud.wesl");
        let shader = shader_entry!(app, "native_fx_entry.wesl");
        let cloud_shader = shader_entry!(app, "native_cloud_entry.wesl");
        let source_shader = shader_entry!(app, "native_fx_source.wesl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(EffectPipeline::new(shader, cloud_shader, source_shader))
            .init_resource::<SpecializedRenderPipelines<EffectPipeline>>()
            .init_resource::<EffectObjectGroup>()
            .init_resource::<DistortionPhases>()
            .add_systems(RenderStartup, init_sprite_stream)
            .add_render_command::<Transparent3d, (SetItemPipeline, DrawNativeEffect)>()
            .add_systems(
                Render,
                (
                    queue_effects.in_set(RenderSystems::Queue),
                    prepare_effect_groups.in_set(RenderSystems::PrepareBindGroups),
                ),
            );
    }
}

// Four packed vertices per sprite. Stream the visible vertices once, keeping
// each draw's own material, transform, sort key and pass.
#[derive(Resource)]
struct SpriteStream {
    vertices: RawBufferVec<PackedSprite>,
    indices: Buffer,
}

fn init_sprite_stream(mut commands: Commands, device: Res<RenderDevice>) {
    let mut vertices = RawBufferVec::new(BufferUsages::VERTEX);
    vertices.set_label(Some("native sprite vertices"));
    commands.insert_resource(SpriteStream {
        vertices,
        indices: device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("native sprite indices"),
            contents: [0u16, 1, 2, 2, 3, 0].map(u16::to_le_bytes).as_flattened(),
            usage: BufferUsages::INDEX,
        }),
    });
}

struct PreparedEffectGeometry {
    layout: NativeEffectVertexLayout,
    vertices: Buffer,
    indices: Buffer,
    index_count: u32,
}

impl RenderAsset for PreparedEffectGeometry {
    type SourceAsset = NativeEffectGeometry;
    type Param = (SRes<RenderDevice>, SRes<RenderQueue>);

    fn asset_usage(_: &Self::SourceAsset) -> RenderAssetUsages {
        RenderAssetUsages::RENDER_WORLD
    }

    fn take_gpu_data(
        source: &mut Self::SourceAsset,
        _: Option<&Self>,
    ) -> Result<Self::SourceAsset, AssetExtractionError> {
        if source.vertices.is_empty() {
            return Err(AssetExtractionError::AlreadyExtracted);
        }
        Ok(NativeEffectGeometry {
            layout: source.layout,
            vertices: std::mem::take(&mut source.vertices),
            indices: std::mem::take(&mut source.indices),
        })
    }

    fn byte_len(source: &Self::SourceAsset) -> Option<usize> {
        Some(source.vertices.len() + source.indices.len().next_multiple_of(4))
    }

    fn prepare_asset(
        mut source: Self::SourceAsset,
        _: AssetId<Self::SourceAsset>,
        (device, queue): &mut SystemParamItem<Self::Param>,
        previous: Option<&Self>,
    ) -> Result<Self, PrepareAssetError<Self::SourceAsset>> {
        assert!(
            !source.vertices.is_empty()
                && source
                    .vertices
                    .len()
                    .is_multiple_of(source.layout.stride() as usize),
            "native effect vertices must preserve their complete source declaration"
        );
        assert!(
            !source.indices.is_empty() && source.indices.len().is_multiple_of(2),
            "native zfeather indices must contain complete Uint16 elements"
        );
        let index_count = u32::try_from(source.indices.len() / 2)
            .expect("native zfeather index count exceeds Uint32");
        // GPU queue writes require four-byte alignment.
        source
            .indices
            .resize(source.indices.len().next_multiple_of(4), 0);
        let upload = |label, bytes: &[u8], usage, previous: Option<&Buffer>| {
            if let Some(buffer) = previous.filter(|buffer| buffer.size() >= bytes.len() as u64) {
                queue.write_buffer(buffer, 0, bytes);
                buffer.clone()
            } else {
                device.create_buffer_with_data(&BufferInitDescriptor {
                    label: Some(label),
                    contents: bytes,
                    usage: usage | BufferUsages::COPY_DST,
                })
            }
        };
        Ok(Self {
            layout: source.layout,
            vertices: upload(
                "native effect vertices",
                &source.vertices,
                BufferUsages::VERTEX,
                previous.map(|previous| &previous.vertices),
            ),
            indices: upload(
                "native effect indices",
                &source.indices,
                BufferUsages::INDEX,
                previous.map(|previous| &previous.indices),
            ),
            index_count,
        })
    }
}

#[derive(Resource)]
struct EffectPipeline {
    shader: Handle<Shader>,
    cloud_shader: Handle<Shader>,
    source_shader: Handle<Shader>,
    resolved_layout: BindGroupLayoutDescriptor,
    scene_layouts: [BindGroupLayoutDescriptor; 2],
    object_layout: BindGroupLayoutDescriptor,
    cloud_object_layout: BindGroupLayoutDescriptor,
    material_layout: BindGroupLayoutDescriptor,
    cloud_material_layout: BindGroupLayoutDescriptor,
}

pub(crate) fn effect_scene_layout(filtering: bool) -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        "native effect scene",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::VERTEX_FRAGMENT,
            (
                uniform_buffer::<NativeFxFrame>(true),
                texture_2d(TextureSampleType::Float {
                    filterable: filtering,
                }),
                sampler(if filtering {
                    SamplerBindingType::Filtering
                } else {
                    SamplerBindingType::NonFiltering
                }),
            ),
        ),
    )
}

impl EffectPipeline {
    fn new(
        shader: Handle<Shader>,
        cloud_shader: Handle<Shader>,
        source_shader: Handle<Shader>,
    ) -> Self {
        use super::material_group::{material_layout, sampled_layout, uniform};
        let shared = ShaderStages::VERTEX_FRAGMENT;
        let scene_layouts = [false, true].map(effect_scene_layout);
        Self {
            shader,
            cloud_shader,
            source_shader,
            resolved_layout: material_layout("native resolved post-sun image", [0], None, []),
            scene_layouts,
            object_layout: BindGroupLayoutDescriptor::new(
                "native effect transform",
                &BindGroupLayoutEntries::single(
                    ShaderStages::VERTEX_FRAGMENT,
                    uniform_buffer::<NativeEffectTransform>(true),
                ),
            ),
            cloud_object_layout: BindGroupLayoutDescriptor::new(
                "native cloud constants",
                &BindGroupLayoutEntries::single(
                    ShaderStages::VERTEX_FRAGMENT,
                    uniform_buffer::<NativeCloudObject>(true),
                ),
            ),
            material_layout: sampled_layout(
                "native effect material",
                shared,
                [0, 3],
                None,
                [uniform::<NativeEffectConstants>(2, shared)],
            ),
            cloud_material_layout: material_layout("native cloud material", [0], None, []),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct EffectPipelineKey {
    program: NativeEffectProgram,
    suppress_eye_offset: bool,
    source_shader: Option<Handle<Shader>>,
    samples: u32,
    depth_filtering: bool,
    outdoor_filtering: bool,
    state: NativeEffectState,
}

impl SpecializedRenderPipeline for EffectPipeline {
    type Key = EffectPipelineKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let stencil = key
            .state
            .stencil
            .map(|stencil| StencilState {
                front: stencil.front,
                back: stencil.back,
                read_mask: stencil.read_mask,
                write_mask: stencil.write_mask,
            })
            .unwrap_or_default();
        let cloud = key.program.cloud();
        let shader = if matches!(key.program, NativeEffectProgram::Source { .. }) {
            key.source_shader.as_ref().unwrap_or(&self.source_shader)
        } else if cloud {
            &self.cloud_shader
        } else {
            &self.shader
        };
        let source_entry = if let NativeEffectProgram::Source { index, .. } = key.program {
            format!("source_vertex_{index}")
        } else {
            String::new()
        };
        let vertex_entry = match key.program {
            NativeEffectProgram::Source { .. } => source_entry.as_str(),
            NativeEffectProgram::Zfeather | NativeEffectProgram::ZfeatherDissolve => "vertex",
            NativeEffectProgram::SimpleFog | NativeEffectProgram::SimpleFogDissolve => {
                "vertex_simple_fog"
            }
            NativeEffectProgram::Additive => "vertex_additive",
            NativeEffectProgram::AdditiveFeather => "vertex_additive_feather",
            NativeEffectProgram::LocalAdditiveFeather => "vertex_local_additive_feather",
            NativeEffectProgram::SimpleFeather => "vertex_simple_feather",
            NativeEffectProgram::EyeFeather => "vertex_eye_feather",
            NativeEffectProgram::SimpleAdditive => "vertex_simple_additive",
            NativeEffectProgram::EyeAdditive => "vertex_eye_additive",
            NativeEffectProgram::EyeLocalAdditive => "vertex_eye_local_additive",
            NativeEffectProgram::EyeLocalFeather => "vertex_eye_local_feather",
            NativeEffectProgram::FogLocalFeather => "vertex_fog_local_feather",
            NativeEffectProgram::EyeFogFeather => "vertex_eye_fog_feather",
            NativeEffectProgram::OutdoorFeather => "vertex_outdoor_feather",
            NativeEffectProgram::OutdoorFogFeather => "vertex_outdoor_fog_feather",
            NativeEffectProgram::CloudRain => "vertex_rain",
            NativeEffectProgram::CloudSnow | NativeEffectProgram::CloudOutdoorAdditive => {
                "vertex_snow"
            }
            NativeEffectProgram::CloudVertical => "vertex_vertical",
            NativeEffectProgram::CloudSimple | NativeEffectProgram::CloudAdditive => {
                "vertex_simple"
            }
        };
        let vertex_layout = if cloud {
            VertexBufferLayout {
                array_stride: 8,
                step_mode: VertexStepMode::Vertex,
                attributes: vec![VertexAttribute {
                    format: VertexFormat::Snorm16x4,
                    offset: 0,
                    shader_location: 0,
                }],
            }
        } else {
            VertexBufferLayout {
                array_stride: 32,
                step_mode: VertexStepMode::Vertex,
                attributes: vec![
                    VertexAttribute {
                        format: VertexFormat::Float32x4,
                        offset: 0,
                        shader_location: 0,
                    },
                    VertexAttribute {
                        format: VertexFormat::Unorm8x4,
                        offset: 16,
                        shader_location: 1,
                    },
                    VertexAttribute {
                        format: VertexFormat::Float16x2,
                        offset: 20,
                        shader_location: 2,
                    },
                    VertexAttribute {
                        format: VertexFormat::Uint32,
                        offset: 24,
                        shader_location: 3,
                    },
                    VertexAttribute {
                        format: VertexFormat::Uint32,
                        offset: 28,
                        shader_location: 4,
                    },
                ],
            }
        };
        let mut layout = vec![
            self.scene_layouts[usize::from(key.depth_filtering)].clone(),
            if cloud {
                self.cloud_object_layout.clone()
            } else {
                self.object_layout.clone()
            },
            if cloud {
                self.cloud_material_layout.clone()
            } else {
                self.material_layout.clone()
            },
        ];
        if key.program.outdoor() {
            layout.push(self.scene_layouts[usize::from(key.outdoor_filtering)].clone());
        }
        if key.program.distortion() {
            layout.push(self.resolved_layout.clone());
        }
        RenderPipelineDescriptor {
            label: Some("T6 source particle effect".into()),
            layout,
            vertex: VertexState {
                shader: shader.clone(),
                entry_point: Some(vertex_entry.to_owned().into()),
                shader_defs: vec![ShaderDefVal::Bool(
                    "MUZZLE_DEPTH".into(),
                    key.suppress_eye_offset,
                )],
                buffers: vec![vertex_layout],
                ..default()
            },
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(
                    if let NativeEffectProgram::Source { index, .. } = key.program {
                        format!("source_fragment_{index}")
                    } else {
                        if key.program == NativeEffectProgram::CloudSimple {
                            "fragment_simple"
                        } else if key.program == NativeEffectProgram::CloudOutdoorAdditive {
                            "fragment_outdoor_additive"
                        } else if matches!(
                            key.program,
                            NativeEffectProgram::CloudAdditive | NativeEffectProgram::CloudVertical
                        ) {
                            "fragment_additive"
                        } else if key.program == NativeEffectProgram::ZfeatherDissolve {
                            "fragment_dissolve"
                        } else if key.program == NativeEffectProgram::SimpleFogDissolve {
                            "fragment_simple_fog_dissolve"
                        } else if key.program == NativeEffectProgram::SimpleFog {
                            "fragment_simple_fog"
                        } else if key.program == NativeEffectProgram::OutdoorFogFeather {
                            "fragment_outdoor_fog_feather"
                        } else if key.program.outdoor() {
                            "fragment_outdoor_feather"
                        } else if matches!(
                            key.program,
                            NativeEffectProgram::AdditiveFeather
                                | NativeEffectProgram::LocalAdditiveFeather
                                | NativeEffectProgram::SimpleFeather
                                | NativeEffectProgram::EyeFeather
                                | NativeEffectProgram::EyeLocalFeather
                        ) {
                            "fragment_additive_feather"
                        } else if matches!(
                            key.program,
                            NativeEffectProgram::Additive
                                | NativeEffectProgram::SimpleAdditive
                                | NativeEffectProgram::EyeAdditive
                                | NativeEffectProgram::EyeLocalAdditive
                        ) {
                            "fragment_additive"
                        } else {
                            "fragment"
                        }
                        .to_owned()
                    }
                    .into(),
                ),
                targets: vec![Some(ColorTargetState {
                    format: super::frame::NATIVE_COLOR_FORMAT,
                    blend: Some(key.state.blend),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                cull_mode: key.state.cull_mode,
                front_face: key.state.front_face,
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: super::frame::NATIVE_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(key.state.depth_compare),
                stencil,
                bias: default(),
            }),
            multisample: MultisampleState {
                count: key.samples,
                ..default()
            },
            ..default()
        }
    }
}

struct PreparedEffectMaterial {
    program: NativeEffectProgram,
    source_shader: Option<Handle<Shader>>,
    bind_group: BindGroup,
    state: NativeEffectState,
}

impl RenderAsset for PreparedEffectMaterial {
    type SourceAsset = NativeEffectMaterial;
    type Param = (
        SRes<RenderDevice>,
        SRes<RenderQueue>,
        SRes<PipelineCache>,
        SRes<EffectPipeline>,
        SRes<RenderAssets<GpuImage>>,
    );

    fn prepare_asset(
        source: Self::SourceAsset,
        _: AssetId<Self::SourceAsset>,
        (device, queue, cache, pipeline, images): &mut SystemParamItem<Self::Param>,
        _: Option<&Self>,
    ) -> Result<Self, PrepareAssetError<Self::SourceAsset>> {
        let Some(image) = images.get(source.color_map.id()) else {
            return Err(PrepareAssetError::RetryNextUpdate(source));
        };
        assert!(
            !super::is_srgb(image.texture_descriptor.format),
            "native zfeather color input must preserve original encoded texture reads"
        );
        assert!(
            source.color_sampler.compare.is_none(),
            "native zfeather colorMap requires an ordinary material sampler"
        );
        assert!(
            source.feather_parms.is_finite(),
            "native zfeather material constants must be finite"
        );
        let sampler = device.create_sampler(&source.color_sampler);
        let (secondary_image, secondary_sampler) =
            if let Some((handle, descriptor)) = &source.secondary {
                let Some(image) = images.get(handle.id()) else {
                    return Err(PrepareAssetError::RetryNextUpdate(source));
                };
                (image, device.create_sampler(descriptor))
            } else {
                (image, device.create_sampler(&source.color_sampler))
            };
        let bind_group = if source.program.cloud() {
            device.create_bind_group(
                "native cloud material",
                &cache.get_bind_group_layout(&pipeline.cloud_material_layout),
                &BindGroupEntries::sequential((&image.texture_view, &sampler)),
            )
        } else {
            let mut constants = UniformBuffer::from(NativeEffectConstants {
                feather_parms: source.feather_parms,
                additive_parms: source.additive_parms,
                alpha_dissolve_parms: source.alpha_dissolve_parms,
                source: source.source_constants,
                alpha_test: source.alpha_test,
            });
            constants.write_buffer(device, queue);
            device.create_bind_group(
                "native effect material",
                &cache.get_bind_group_layout(&pipeline.material_layout),
                &BindGroupEntries::sequential((
                    &image.texture_view,
                    &sampler,
                    constants
                        .binding()
                        .expect("uploaded native effect material constants"),
                    &secondary_image.texture_view,
                    &secondary_sampler,
                )),
            )
        };
        Ok(Self {
            program: source.program,
            source_shader: source.source_shader,
            bind_group,
            state: source.state,
        })
    }
}

#[derive(Resource, Default)]
struct EffectObjectGroup {
    packed: Group,
    cloud: Group,
}

#[derive(Component)]
pub struct PreparedEffectView {
    frame_buffer: BufferId,
    depth_view: TextureViewId,
    sampler: SamplerDescriptor<'static>,
    pub(crate) bind_group: BindGroup,
    resolved_scene: Group<TextureViewId>,
}

#[derive(Component)]
pub struct PreparedCloudView {
    frame_buffer: BufferId,
    outdoor_view: TextureViewId,
    sampler: SamplerDescriptor<'static>,
    bind_group: BindGroup,
}

fn prepare_effect_groups(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    pipeline: Res<EffectPipeline>,
    frames: Res<ComponentUniforms<NativeFxFrame>>,
    objects: Res<ComponentUniforms<NativeEffectTransform>>,
    clouds: Res<ComponentUniforms<NativeCloudObject>>,
    outdoor: Option<Res<NativeOutdoorMap>>,
    images: Res<RenderAssets<GpuImage>>,
    views: Query<(
        Entity,
        &ExtractedEffectView,
        Option<&PreparedEffectView>,
        Option<&PreparedCloudView>,
    )>,
    mut object_group: ResMut<EffectObjectGroup>,
) {
    let bindings = Bindings(&device, &cache);
    bindings.uniform(&mut object_group.packed, &pipeline.object_layout, &objects);
    bindings.uniform(
        &mut object_group.cloud,
        &pipeline.cloud_object_layout,
        &clouds,
    );
    let (Some(buffer), Some(binding)) = (frames.buffer(), frames.binding()) else {
        return;
    };
    for (entity, view, prepared, prepared_cloud) in &views {
        if let Some((outdoor, image)) = outdoor
            .as_ref()
            .and_then(|outdoor| images.get(outdoor.image.id()).map(|image| (outdoor, image)))
        {
            assert!(
                !super::is_srgb(image.texture_descriptor.format),
                "original outdoor height requires UNORM numeric reads"
            );
            if !prepared_cloud.is_some_and(|prepared| {
                prepared.frame_buffer == buffer.id()
                    && prepared.outdoor_view == image.texture_view.id()
                    && prepared.sampler == outdoor.sampler
            }) {
                let sampler = device.create_sampler(&outdoor.sampler);
                let bind_group = device.create_bind_group(
                    "native cloud scene and outdoor map",
                    &cache.get_bind_group_layout(
                        &pipeline.scene_layouts[usize::from(filtering(&outdoor.sampler))],
                    ),
                    &BindGroupEntries::sequential((binding.clone(), &image.texture_view, &sampler)),
                );
                commands.entity(entity).insert(PreparedCloudView {
                    frame_buffer: buffer.id(),
                    outdoor_view: image.texture_view.id(),
                    sampler: outdoor.sampler.clone(),
                    bind_group,
                });
            }
        } else {
            commands.entity(entity).remove::<PreparedCloudView>();
        }
        let Some(image) = images.get(view.float_z) else {
            commands.entity(entity).remove::<PreparedEffectView>();
            continue;
        };
        assert!(
            image.texture_descriptor.sample_count == 1,
            "native zfeather requires the resolved single-sample floatZ image"
        );
        assert!(
            !super::is_srgb(image.texture_descriptor.format),
            "native floatZ must preserve original numeric depth reads"
        );
        let sample_type = image
            .texture_descriptor
            .format
            .sample_type(Some(TextureAspect::All), Some(device.features()));
        assert!(
            matches!(sample_type, Some(TextureSampleType::Float { filterable })
            if filterable || !view.filtering),
            "native floatZ image format must support its original code sampler"
        );
        if prepared.is_some_and(|prepared| {
            prepared.frame_buffer == buffer.id()
                && prepared.depth_view == image.texture_view.id()
                && prepared.sampler == view.sampler
                && prepared.resolved_scene.as_ref().map(|(id, _)| *id)
                    == view
                        .resolved_scene
                        .and_then(|id| images.get(id))
                        .map(|image| image.texture_view.id())
        }) {
            continue;
        }
        let sampler = device.create_sampler(&view.sampler);
        let bind_group = device.create_bind_group(
            "native effect scene and floatZ",
            &cache.get_bind_group_layout(&pipeline.scene_layouts[usize::from(view.filtering)]),
            &BindGroupEntries::sequential((binding.clone(), &image.texture_view, &sampler)),
        );
        let resolved_scene = view
            .resolved_scene
            .and_then(|id| images.get(id))
            .map(|image| {
                let sampler = device.create_sampler(&SamplerDescriptor {
                    mag_filter: FilterMode::Linear,
                    min_filter: FilterMode::Linear,
                    address_mode_u: AddressMode::ClampToEdge,
                    address_mode_v: AddressMode::ClampToEdge,
                    ..default()
                });
                let group = device.create_bind_group(
                    "native distortion resolved post-sun",
                    &cache.get_bind_group_layout(&pipeline.resolved_layout),
                    &BindGroupEntries::sequential((&image.texture_view, &sampler)),
                );
                (image.texture_view.id(), group)
            });
        commands.entity(entity).insert(PreparedEffectView {
            frame_buffer: buffer.id(),
            depth_view: image.texture_view.id(),
            sampler: view.sampler.clone(),
            bind_group,
            resolved_scene,
        });
    }
}

fn queue_effects(
    pipeline: Res<EffectPipeline>,
    cache: Res<PipelineCache>,
    mut variants: ResMut<SpecializedRenderPipelines<EffectPipeline>>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    mut distortion: ResMut<DistortionPhases>,
    draw_functions: Res<DrawFunctions<Transparent3d>>,
    geometries: Res<RenderAssets<PreparedEffectGeometry>>,
    materials: Res<RenderAssets<PreparedEffectMaterial>>,
    images: Res<RenderAssets<GpuImage>>,
    views: Query<
        (
            &ExtractedView,
            &ExtractedEffectView,
            &RenderVisibleEntities,
            &ViewTarget,
            &Msaa,
            Option<&PreparedCloudView>,
        ),
        With<NativeWorldScene>,
    >,
    mut draws: Query<&mut ExtractedEffectDraw>,
    mut stream: ResMut<SpriteStream>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let vertices = &mut stream.vertices;
    vertices.clear();
    let draw_function = draw_functions
        .read()
        .id::<(SetItemPipeline, DrawNativeEffect)>();
    distortion.0.retain(|entity, _| {
        views
            .iter()
            .any(|(view, ..)| &view.retained_view_entity == entity)
    });
    for (view, effect_view, visible, _target, msaa, cloud_view) in &views {
        distortion
            .0
            .prepare_for_new_frame(view.retained_view_entity);
        let distortion_phase = distortion.0.get_mut(&view.retained_view_entity).unwrap();
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let Some(visible) = visible.get::<NativeEffectDraw>() else {
            continue;
        };
        let depth_ready = images.get(effect_view.float_z).is_some();
        let muzzle_effects = super::RenderFeature::MuzzleEffects.enabled();
        let cloud_filter = cloud_view.map(|view| filtering(&view.sampler));
        for (&entity, &main_entity) in visible.iter_visible() {
            let Ok(mut draw) = draws.get_mut(entity) else {
                continue;
            };
            if draw.index_count == 0 || (draw.viewmodel && !muzzle_effects) {
                continue;
            }
            let Some(material) = materials.get(draw.material) else {
                continue;
            };
            let cloud = material.program.cloud();
            let cloud_outdoor = material.program.cloud_outdoor();
            if !cloud_outdoor && !depth_ready {
                continue;
            }
            let outdoor_filter = if cloud_outdoor || material.program.outdoor() {
                let Some(filter) = cloud_filter else { continue };
                filter
            } else {
                false
            };
            let (layout, index_count) = match &draw.geometry {
                EffectSource::Sprite(bytes) => {
                    draw.sprite_base = i32::try_from(vertices.push(*bytes) * 4)
                        .expect("native sprite base vertex overflow");
                    (NativeEffectVertexLayout::Packed32, 6)
                }
                EffectSource::Mesh(id) => {
                    let Some(geometry) = geometries.get(*id) else {
                        continue;
                    };
                    (geometry.layout, geometry.index_count)
                }
            };
            assert!(
                layout
                    == if cloud {
                        NativeEffectVertexLayout::ParticleCloud8
                    } else {
                        NativeEffectVertexLayout::Packed32
                    },
                "original effect program requires its own original vertex declaration"
            );
            assert!(
                draw.index_count.is_multiple_of(3)
                    && draw
                        .first_index
                        .checked_add(draw.index_count)
                        .is_some_and(|end| end <= index_count),
                "native effect draw must reference complete triangles inside its index buffer"
            );
            let mut state = material.state;
            let (compare, suppress_eye_offset) = material
                .program
                .draw_depth(draw.viewmodel, state.depth_compare);
            state.depth_compare = compare;
            let pipeline = variants.specialize(
                &cache,
                &pipeline,
                EffectPipelineKey {
                    program: material.program,
                    suppress_eye_offset,
                    source_shader: material.source_shader.clone(),
                    samples: msaa.samples(),
                    depth_filtering: if cloud_outdoor {
                        outdoor_filter
                    } else {
                        effect_view.filtering
                    },
                    state,
                    outdoor_filtering: material.program.outdoor() && outdoor_filter,
                },
            );
            let item = Transparent3d {
                sorting_info: TransparentSortingInfo3d::Sorted {
                    mesh_center: draw.sort_center,
                    depth_bias: 0.0,
                },
                distance: 0.0,
                pipeline,
                entity: (entity, main_entity),
                draw_function,
                batch_range: 0..1,
                extra_index: PhaseItemExtraIndex::None,
                indexed: true,
            };
            if material.program.distortion() {
                distortion_phase.add_transient(item);
            } else {
                phase.add_transient(item);
            }
        }
        distortion_phase.recalculate_sort_keys(view);
        distortion_phase.sort();
    }
    if !vertices.is_empty() {
        vertices.reserve(vertices.len().next_power_of_two(), &device);
        vertices.write_buffer(&device, &queue);
    }
}

#[test]
fn muzzle_sprites_respect_gun_and_world_depth_without_changing_world_effects() {
    use NativeEffectProgram::*;
    for program in [
        Additive,
        EyeFeather,
        EyeAdditive,
        EyeLocalAdditive,
        EyeLocalFeather,
        EyeFogFeather,
    ] {
        assert_eq!(
            program.draw_depth(true, CompareFunction::Always),
            (CompareFunction::GreaterEqual, true)
        );
        assert_eq!(
            program.draw_depth(false, CompareFunction::Always),
            (CompareFunction::Always, false)
        );
        assert_eq!(
            program.draw_depth(false, CompareFunction::GreaterEqual),
            (CompareFunction::GreaterEqual, false)
        );
    }
    for program in [
        SimpleAdditive,
        SimpleFeather,
        CloudAdditive,
        Source {
            index: 1,
            distortion: false,
            superflare: false,
        },
    ] {
        assert_eq!(
            program.draw_depth(true, CompareFunction::Always),
            (CompareFunction::GreaterEqual, false)
        );
    }
}

struct DrawNativeEffect;

impl<P: PhaseItem> RenderCommand<P> for DrawNativeEffect {
    type Param = (
        SRes<EffectObjectGroup>,
        SRes<RenderAssets<PreparedEffectMaterial>>,
        SRes<RenderAssets<PreparedEffectGeometry>>,
        SRes<SpriteStream>,
    );
    type ViewQuery = (
        &'static DynamicUniformIndex<NativeFxFrame>,
        Option<&'static PreparedEffectView>,
        Option<&'static PreparedCloudView>,
    );
    type ItemQuery = (
        &'static ExtractedEffectDraw,
        Option<&'static DynamicUniformIndex<NativeEffectTransform>>,
        Option<&'static DynamicUniformIndex<NativeCloudObject>>,
    );

    fn render<'w>(
        _: &P,
        (frame, view, cloud_view): ROQueryItem<'w, '_, Self::ViewQuery>,
        item: Option<ROQueryItem<'w, '_, Self::ItemQuery>>,
        (objects, materials, geometries, stream): SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some((draw, object, cloud_object)) = item else {
            return RenderCommandResult::Skip;
        };
        let (objects, materials, geometries) = (
            objects.into_inner(),
            materials.into_inner(),
            geometries.into_inner(),
        );
        let Some(material) = materials.get(draw.material) else {
            return RenderCommandResult::Skip;
        };
        if material.program.cloud() {
            let scene = if material.program.cloud_outdoor() {
                cloud_view.map(|view| &view.bind_group)
            } else {
                view.map(|view| &view.bind_group)
            };
            let (Some(scene), Some((_, group)), Some(object)) =
                (scene, &objects.cloud, cloud_object)
            else {
                return RenderCommandResult::Skip;
            };
            pass.set_bind_group(0, scene, &[frame.index()]);
            pass.set_bind_group(1, group, &[object.index()]);
        } else {
            let (Some(view), Some((_, group)), Some(object)) = (view, &objects.packed, object)
            else {
                return RenderCommandResult::Skip;
            };
            pass.set_bind_group(0, &view.bind_group, &[frame.index()]);
            pass.set_bind_group(1, group, &[object.index()]);
        }
        pass.set_bind_group(2, &material.bind_group, &[]);
        if material.program.outdoor() {
            let Some(outdoor) = cloud_view else {
                return RenderCommandResult::Skip;
            };
            pass.set_bind_group(3, &outdoor.bind_group, &[frame.index()]);
        }
        if material.program.distortion() {
            let Some((_, resolved)) = view.and_then(|view| view.resolved_scene.as_ref()) else {
                return RenderCommandResult::Skip;
            };
            pass.set_bind_group(3, resolved, &[]);
        }
        if let Some(stencil) = material.state.stencil {
            pass.set_stencil_reference(stencil.reference);
        }
        let (vertices, indices, base) = match &draw.geometry {
            EffectSource::Sprite(_) => {
                let stream = stream.into_inner();
                let vertices = stream.vertices.buffer().expect("queued native sprite");
                (vertices, &stream.indices, draw.sprite_base)
            }
            EffectSource::Mesh(id) => {
                let Some(geometry) = geometries.get(*id) else {
                    return RenderCommandResult::Skip;
                };
                (&geometry.vertices, &geometry.indices, 0)
            }
        };
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), IndexFormat::Uint16);
        pass.draw_indexed(
            draw.first_index..draw.first_index + draw.index_count,
            base,
            0..1,
        );
        RenderCommandResult::Success
    }
}
