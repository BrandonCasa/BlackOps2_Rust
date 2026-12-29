use std::path::Path;

use super::native::{NativeWorldGeometry, NativeWorldScene, PreparedNativeGeometry};
use bevy::{
    mesh::VertexBufferLayout,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{sampler, texture_cube, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        texture::GpuImage,
        view::{ViewDepthStencilTexture, ViewTarget},
    },
    shader::load_shader_library,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct SkyDefinition {
    model: String,
}

pub(crate) struct LoadedSky {
    geometry: NativeWorldGeometry,
    image: String,
    rotation_size: Vec4,
    color_parms: Vec4,
    vertex_byte_offset: u64,
    first_index: u32,
    index_count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    bone_names: Vec<String>,
    vertices_file: String,
    indices_file: String,
    bind_file: String,
    lods: Vec<Lod>,
}

#[derive(Deserialize)]
struct Lod {
    surfaces: Vec<Surface>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Surface {
    material_file: String,
    vertex_byte_offset: u64,
    first_index: u32,
    vertex_count: u32,
    tri_count: u32,
    blend_vertex_counts: [u32; 4],
}

impl SkyDefinition {
    pub(crate) fn load(&self, root: &Path) -> Result<LoadedSky, String> {
        let model: Model = crate::origins::try_read(
            &root.join(format!("model_export/{}.native_model", self.model)),
        )?;
        let [lod] = model.lods.as_slice() else {
            return Err("Expected one sky LOD".into());
        };
        let [surface] = lod.surfaces.as_slice() else {
            return Err("Expected one sky surface".into());
        };
        require_export!(
            model.bone_names == ["t6_skybox"] && surface.blend_vertex_counts == [0; 4],
            "Expected a rigid sky model"
        );
        let bind = crate::origins::read_bytes(&root.join(&model.bind_file))?;
        let identity = [0., 0., 0., 1., 0., 0., 0., 2.];
        require_export!(
            bind.len() == 32
                && bind
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&v| f32::from_le_bytes(v))
                    .eq(identity),
            "Original sky bind pose must be identity"
        );
        let material: serde_json::Value =
            crate::origins::try_read(&root.join(&surface.material_file))?;
        require_export!(
            material["techniqueSet"] == "mc_skycubemaphdr_1f117w7u"
                && material["cameraRegion"] == "emissiveOpaque"
                && material["sortKey"] == 4
                && material["stateBitsEntry"][2] == 0
                && material["stateBitsEntry"][3] == 0,
            "Unsupported sky material in {}",
            surface.material_file
        );
        let state = &material["stateBits"][0];
        for (field, value) in [
            ("srcBlendRgb", "one"),
            ("dstBlendRgb", "zero"),
            ("blendOpRgb", "disabled"),
            ("srcBlendAlpha", "one"),
            ("dstBlendAlpha", "zero"),
            ("blendOpAlpha", "disabled"),
            ("alphaTest", "disabled"),
            ("cullFace", "back"),
            ("depthTest", "less_equal"),
            ("polygonOffset", "offset0"),
        ] {
            require_export!(state[field] == value, "Original sky {field}");
        }
        require_export!(
            state["depthWrite"] == true
                && state["colorWriteRgb"] == true
                && state["colorWriteAlpha"] == true
                && state["polymodeLine"] == false,
            "Invalid sky render state"
        );
        let constants = material["constants"]
            .as_array()
            .ok_or("Missing sky constants")?;
        let constant = |name: &str| -> Result<Vec4, String> {
            let mut matches = constants.iter().filter(|constant| constant["name"] == name);
            let value = matches
                .next()
                .ok_or_else(|| format!("Missing sky constant {name}"))?;
            let literal: [f32; 4] = serde_json::from_value(value["literal"].clone())
                .map_err(|e| format!("Invalid sky constant {name}: {e}"))?;
            let vector = Vec4::from_array(literal);
            require_export!(
                matches.next().is_none() && vector.is_finite(),
                "Invalid or duplicate sky constant {name}"
            );
            Ok(vector)
        };
        let Some([texture]) = material["textures"].as_array().map(Vec::as_slice) else {
            return Err("Expected one sky cube binding".into());
        };
        let sampler = &texture["samplerState"];
        require_export!(
            texture["name"] == "colorMap"
                && ["clampU", "clampV", "clampW"]
                    .iter()
                    .all(|&field| sampler[field] == true)
                && sampler["filter"] == "linear"
                && sampler["mipMap"] == "disabled",
            "Invalid sky cube binding"
        );
        let geometry =
            NativeWorldGeometry::packed(root, &model.vertices_file, &model.indices_file)?;
        require_export!(
            super::geometry::packed_surface(
                &geometry.primary,
                &geometry.indices,
                surface.vertex_byte_offset,
                surface.vertex_count,
                surface.first_index,
                surface.tri_count,
            ),
            "Original sky surface range or non-local indices"
        );
        Ok(LoadedSky {
            geometry,
            image: texture["image"]
                .as_str()
                .ok_or("Original sky cube name")?
                .to_owned(),
            rotation_size: constant("skyBoxRotationSize")?,
            color_parms: constant("skyColorParms")?,
            vertex_byte_offset: surface.vertex_byte_offset,
            first_index: surface.first_index,
            index_count: surface.tri_count * 3,
        })
    }
}

impl LoadedSky {
    pub(crate) fn install(
        self,
        commands: &mut Commands,
        server: &AssetServer,
        geometries: &mut Assets<NativeWorldGeometry>,
    ) -> Handle<Image> {
        let image = super::material::image(server, &self.image);
        commands.insert_resource(NativeSky {
            geometry: geometries.add(self.geometry),
            image: image.clone(),
            rotation_size: self.rotation_size,
            color_parms: self.color_parms,
            vertex_byte_offset: self.vertex_byte_offset,
            first_index: self.first_index,
            index_count: self.index_count,
            session: None,
            rotation_tick: 0,
            rotation_degrees: 0.,
        });
        image
    }
}

#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub(crate) struct NativeSky {
    geometry: Handle<NativeWorldGeometry>,
    image: Handle<Image>,
    rotation_size: Vec4,
    color_parms: Vec4,
    vertex_byte_offset: u64,
    first_index: u32,
    index_count: u32,
    session: Option<crate::session::SessionId>,
    rotation_tick: u32,
    rotation_degrees: f32,
}

#[derive(ShaderType)]
struct SkyUniform {
    scene: NativeWorldScene,
    world_rows: [Vec4; 4],
    rotation_size: Vec4,
    color_parms: Vec4,
}

/// The source quaternion uses the full angle.
fn rotation_rows(degrees: f32) -> [Vec4; 4] {
    let angle = degrees * 0.017453292;
    let (sin, cos) = angle.sin_cos();
    let matrix = Mat4::from_quat(Quat::from_xyzw(0., 0., sin, cos));
    [matrix.row(0), matrix.row(1), matrix.row(2), matrix.row(3)]
}

fn advance_rotation(degrees: &mut f32, ticks: u32) {
    for _ in 0..ticks {
        *degrees -= 0.025;
        if *degrees < 0. {
            *degrees += 360.;
        }
    }
}

fn update_rotation(
    sky: Option<ResMut<NativeSky>>,
    map: Option<Res<crate::maps::MapId>>,
    session: Res<crate::session::SessionId>,
    clock: Res<crate::session::SessionClock>,
    time: Res<Time<Virtual>>,
) {
    let Some(mut sky) = sky else {
        return;
    };
    if map.as_deref() != Some(&crate::maps::MapId::Origins) {
        return;
    }
    let tick = clock.milliseconds(&time) as u32 / 100 + 1;
    if sky.session == Some(*session) && sky.rotation_tick == tick {
        return;
    }
    if sky.session != Some(*session) || sky.rotation_tick > tick {
        sky.session = Some(*session);
        sky.rotation_tick = 0;
        sky.rotation_degrees = 360.;
    }
    let elapsed = tick - sky.rotation_tick;
    advance_rotation(&mut sky.rotation_degrees, elapsed);
    sky.rotation_tick = tick;
}

pub(crate) struct NativeSkyPlugin;
impl Plugin for NativeSkyPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractResourcePlugin::<NativeSky>::default())
            .add_systems(PostUpdate, update_rotation);
        load_shader_library!(app, "native_sky.wesl");
        let shader = shader_entry!(app, "native_sky_entry.wesl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(SkyPipeline {
                shader,
                layout: BindGroupLayoutDescriptor::new(
                    "T6 sky constants and cube",
                    &BindGroupLayoutEntries::sequential(
                        ShaderStages::VERTEX_FRAGMENT,
                        (
                            uniform_buffer::<SkyUniform>(false),
                            texture_cube(TextureSampleType::Float { filterable: true }),
                            sampler(SamplerBindingType::Filtering),
                        ),
                    ),
                ),
            })
            .init_resource::<SpecializedRenderPipelines<SkyPipeline>>()
            .add_systems(Render, prepare_sky.in_set(RenderSystems::PrepareBindGroups));
    }
}

#[derive(Resource)]
struct SkyPipeline {
    shader: Handle<Shader>,
    layout: BindGroupLayoutDescriptor,
}
impl SpecializedRenderPipeline for SkyPipeline {
    type Key = u32;
    fn specialize(&self, samples: Self::Key) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("T6 skycubemaphdr2306aa25".into()),
            layout: vec![self.layout.clone()],
            vertex: VertexState {
                shader: self.shader.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![VertexBufferLayout {
                    array_stride: 32,
                    step_mode: VertexStepMode::Vertex,
                    attributes: vec![VertexAttribute {
                        format: VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                }],
                ..default()
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("fragment".into()),
                targets: vec![Some(ColorTargetState {
                    format: super::frame::NATIVE_COLOR_FORMAT,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                front_face: FrontFace::Cw,
                cull_mode: Some(Face::Back),
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: super::frame::NATIVE_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: default(),
            }),
            multisample: MultisampleState {
                count: samples,
                ..default()
            },
            ..default()
        }
    }
}

#[derive(Component)]
pub(crate) struct PreparedSky {
    uniform: UniformBuffer<SkyUniform>,
    buffer_id: BufferId,
    image_view: TextureViewId,
    group: BindGroup,
    pipeline: CachedRenderPipelineId,
}

fn sky_sampler() -> SamplerDescriptor<'static> {
    SamplerDescriptor {
        address_mode_u: AddressMode::ClampToEdge,
        address_mode_v: AddressMode::ClampToEdge,
        address_mode_w: AddressMode::ClampToEdge,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Nearest,
        lod_min_clamp: 0.,
        lod_max_clamp: 0.,
        anisotropy_clamp: 1,
        ..default()
    }
}

fn prepare_sky(
    mut commands: Commands,
    sky: Option<Res<NativeSky>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    pipeline: Res<SkyPipeline>,
    mut variants: ResMut<SpecializedRenderPipelines<SkyPipeline>>,
    images: Res<RenderAssets<GpuImage>>,
    geometries: Res<RenderAssets<PreparedNativeGeometry>>,
    mut views: Query<(
        Entity,
        &NativeWorldScene,
        &ViewTarget,
        &Msaa,
        Option<&mut PreparedSky>,
    )>,
) {
    let Some((sky, image)) = sky.as_deref().and_then(|sky| {
        geometries.get(sky.geometry.id())?;
        Some((sky, images.get(sky.image.id())?))
    }) else {
        for (entity, _, _, _, prepared) in &mut views {
            if prepared.is_some() {
                commands.entity(entity).remove::<PreparedSky>();
            }
        }
        return;
    };
    let create_group = |uniform: &UniformBuffer<SkyUniform>| {
        let sampler = device.create_sampler(&sky_sampler());
        device.create_bind_group(
            "T6 sky cube",
            &cache.get_bind_group_layout(&pipeline.layout),
            &BindGroupEntries::sequential((
                uniform.binding().unwrap(),
                &image.texture_view,
                &sampler,
            )),
        )
    };
    for (entity, scene, _target, msaa, prepared) in &mut views {
        let constants = SkyUniform {
            scene: *scene,
            world_rows: rotation_rows(sky.rotation_degrees),
            rotation_size: sky.rotation_size,
            color_parms: sky.color_parms,
        };
        let id = variants.specialize(&cache, &pipeline, msaa.samples());
        let mut prepared = match prepared {
            Some(prepared) => prepared,
            None => {
                let mut uniform = UniformBuffer::from(constants);
                uniform.write_buffer(&device, &queue);
                let group = create_group(&uniform);
                commands.entity(entity).insert(PreparedSky {
                    buffer_id: uniform.buffer().unwrap().id(),
                    uniform,
                    image_view: image.texture_view.id(),
                    group,
                    pipeline: id,
                });
                continue;
            }
        };
        prepared.uniform.set(constants);
        prepared.uniform.write_buffer(&device, &queue);
        prepared.pipeline = id;
        let buffer_id = prepared.uniform.buffer().unwrap().id();
        if prepared.buffer_id != buffer_id || prepared.image_view != image.texture_view.id() {
            prepared.group = create_group(&prepared.uniform);
            prepared.buffer_id = buffer_id;
            prepared.image_view = image.texture_view.id();
        }
    }
}

pub(crate) fn render_sky(
    view: ViewQuery<(
        &super::frame::NativeSceneColor,
        &ViewDepthStencilTexture,
        &ExtractedCamera,
        &PreparedSky,
        Option<&bevy::camera::MainPassResolutionOverride>,
    )>,
    sky: Option<Res<NativeSky>>,
    cache: Res<PipelineCache>,
    geometries: Res<RenderAssets<PreparedNativeGeometry>>,
    mut ctx: RenderContext,
) {
    let Some(sky) = sky else {
        return;
    };
    let (target, depth, camera, prepared, resolution) = view.into_inner();
    let (Some(pipeline), Some(geometry)) = (
        cache.get_render_pipeline(prepared.pipeline),
        geometries.get(sky.geometry.id()),
    ) else {
        return;
    };
    let attachments = [Some(target.attachment())];
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("T6 sky emissiveOpaque sortKey4"),
        color_attachments: &attachments,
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
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, &prepared.group, &[]);
    pass.set_vertex_buffer(0, geometry.primary.slice(sky.vertex_byte_offset..));
    pass.set_index_buffer(geometry.indices.slice(..), IndexFormat::Uint16);
    pass.draw_indexed(sky.first_index..sky.first_index + sky.index_count, 0, 0..1);
}
