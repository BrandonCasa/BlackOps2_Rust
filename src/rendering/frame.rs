use super::contact::{self, ContactPass, PreparedContacts};
use super::native::{NativeOrderedDraws, NativeWorldPass};
use super::native_effect::NativeEffectView;
use super::native_water::{PreparedWaterView, render_water};
use bevy::{
    asset::RenderAssetUsages,
    camera::{CameraOutputMode, CameraUpdateSystems},
    core_pipeline::{
        Core3dSystems, FullscreenShader,
        core_3d::{AlphaMask3d, Opaque3d, Transparent3d, prepare_core_3d_depth_textures},
        schedule::Core3d,
        tonemapping::Tonemapping,
        upscaling::upscaling,
    },
    ecs::query::QueryItem,
    image::ToExtents,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        camera::{CameraMainPassTextureFormats, ExtractedCamera, extract_cameras},
        diagnostic::RecordDiagnostics,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_asset::RenderAssets,
        render_phase::{ViewBinnedRenderPhases, ViewSortedRenderPhases},
        render_resource::*,
        renderer::{RenderContext, RenderDevice, ViewQuery},
        sync_component::SyncComponent,
        sync_world::RenderEntity,
        texture::{CachedTexture, DepthStencilAttachment, GpuImage, TextureCache},
        view::{
            ExtractedView, ViewDepthStencilTexture, ViewTarget, prepare_view_attachments,
            prepare_view_targets,
        },
    },
    shader::ShaderDefVal,
};

pub const NATIVE_DEPTH_FORMAT: TextureFormat = TextureFormat::Depth32FloatStencil8;
pub(crate) const NATIVE_COLOR_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct NativeMainPass;

/// Native blending quantizes to UNORM8 even with DLSS.
#[derive(Component)]
pub(crate) struct NativeSceneColor {
    pub image: CachedTexture,
    pub gbuffer: Option<super::hybrid::gbuffer::GBuffer>,
    pub size: UVec2,
}

impl NativeSceneColor {
    pub(crate) fn attachment(&self) -> RenderPassColorAttachment<'_> {
        RenderPassColorAttachment {
            view: &self.image.default_view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Load,
                store: StoreOp::Store,
            },
        }
    }
}

#[derive(Resource)]
pub(crate) struct NativeEncodedScene {
    pub ready: bool,
    pub image: CachedTexture,
    pub size: UVec2,
}

#[derive(Component, Clone, Copy)]
pub(crate) struct NativeRenderView;

#[derive(Component)]
pub struct NativeDepthImage {
    pub(super) float_z: AssetId<Image>,
    pub(super) resolved_scene: AssetId<Image>,
    refractive: bool,
}

#[derive(Component)]
pub(crate) struct RefractiveCamera;

#[derive(Component)]
pub struct NativeSceneImage(pub(crate) Handle<Image>);

impl SyncComponent<RenderApp> for NativeRenderView {
    type Target = (
        Self,
        NativeDepthImage,
        NativeDepthAttachment,
        NativeSceneColor,
        PreparedNativeFrame,
        super::native_sky::PreparedSky,
        super::native_sonar::PreparedSonarView,
        super::hybrid::HybridOutput,
        super::dlss::DlssInputs,
        crate::upscale::DlssBiasCurrentColor,
        crate::upscale::ViewDlssRayReconstructionTextures,
    );
}

impl ExtractComponent<RenderApp> for NativeRenderView {
    type QueryData = (
        Option<&'static NativeEffectView>,
        Option<&'static NativeSceneImage>,
        Has<RefractiveCamera>,
    );
    type QueryFilter = With<NativeRenderView>;
    type Out = (Self, NativeDepthImage);

    fn extract_component(
        (depth, scene, refractive): QueryItem<'_, '_, Self::QueryData>,
    ) -> Option<Self::Out> {
        Some((
            Self,
            NativeDepthImage {
                float_z: depth?.float_z.id(),
                resolved_scene: scene?.0.id(),
                refractive,
            },
        ))
    }
}

pub struct NativeFramePlugin;

impl Plugin for NativeFramePlugin {
    fn build(&self, app: &mut App) {
        contact::install(app);
        super::gel::install(app);
        app.add_plugins(ExtractComponentPlugin::<NativeRenderView>::default())
            .add_systems(PostUpdate, maintain_float_z.after(CameraUpdateSystems));
        let depth_shader = shader_entry!(app, "depth_resolve.wesl");
        let output_shader = shader_entry!(app, "scene_output.wesl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(
                ExtractSchedule,
                extract_native_target_format
                    .after(extract_cameras)
                    .before(bevy::ui_render::extract_ui_camera_view),
            )
            .insert_resource(NativeFramePipeline::new(depth_shader, output_shader))
            .init_resource::<SpecializedRenderPipelines<NativeFramePipeline>>()
            .add_systems(
                Render,
                (
                    prepare_native_blit
                        .after(prepare_view_attachments)
                        .before(prepare_view_targets)
                        .in_set(RenderSystems::PrepareViews),
                    prepare_source_depth
                        .after(prepare_core_3d_depth_textures)
                        .in_set(RenderSystems::PrepareResources),
                    prepare_source_color.in_set(RenderSystems::PrepareResources),
                    prepare_frame_groups.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            .configure_sets(
                Core3d,
                NativeMainPass
                    .after(Core3dSystems::MainPass)
                    .before(Core3dSystems::EarlyPostProcess),
            )
            .add_systems(
                Core3d,
                (
                    (
                        render_native_opaque,
                        super::native::render_ordered::<
                            { super::native::NativeWorldPass::QuasiOpaque as u8 },
                        >,
                        super::native_sky::render_sky,
                        super::native::render_ordered::<
                            { super::native::NativeWorldPass::EmissiveOpaque as u8 },
                        >,
                        resolve_float_z,
                        contact::render,
                        snapshot_scene,
                        render_water,
                        super::native::render_ordered::<{ NativeWorldPass::RefractiveOpaque as u8 }>,
                        resolve_water_float_z,
                        super::hybrid::trace.run_if(super::hybrid::enabled),
                        super::gel::render,
                        super::native::render_ordered::<
                            { super::native::NativeWorldPass::Translucent as u8 },
                        >,
                        render_native_transparent,
                        render_native_distortion,
                    )
                        .chain()
                        .in_set(NativeMainPass),
                    encode_scene
                        .after(Core3dSystems::PostProcess)
                        .after(upscaling),
                ),
            );
    }
}

fn source_float_z_sampler() -> SamplerDescriptor<'static> {
    SamplerDescriptor {
        label: Some("T6 floatZ code sampler 0x61"),
        address_mode_u: AddressMode::ClampToEdge,
        address_mode_v: AddressMode::ClampToEdge,
        address_mode_w: AddressMode::Repeat,
        mag_filter: FilterMode::Nearest,
        min_filter: FilterMode::Nearest,
        mipmap_filter: MipmapFilterMode::Nearest,
        lod_min_clamp: 0.0,
        lod_max_clamp: 0.0,
        compare: None,
        anisotropy_clamp: 1,
        border_color: None,
    }
}

pub(crate) fn maintain_float_z(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<
        (
            Entity,
            &mut Camera,
            &Projection,
            &mut Tonemapping,
            Option<&mut NativeEffectView>,
            Option<&NativeSceneImage>,
        ),
        With<NativeRenderView>,
    >,
) {
    for (entity, mut camera, projection, mut tone, input, scene) in &mut cameras {
        if matches!(camera.output_mode, CameraOutputMode::Skip) {
            camera.output_mode = CameraOutputMode::default();
        }
        if *tone != Tonemapping::None {
            *tone = Tonemapping::None;
        }
        let Some(size) = camera
            .physical_target_size()
            .filter(|size| size.x > 0 && size.y > 0)
        else {
            continue;
        };
        let Projection::Perspective(projection) = projection else {
            panic!("native Origins scene requires the recovered perspective projection");
        };
        let near = projection.near / crate::assets::SOURCE_UNIT_METERS;
        let z_near = Vec4::new(near, 0.0, 0.0, 0.0);
        let render_target_size = Vec4::new(
            size.x as f32,
            size.y as f32,
            1.0 / size.x as f32,
            1.0 / size.y as f32,
        );
        let extent = Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        };
        if let Some(scene) = scene {
            let image = images
                .get(scene.0.id())
                .expect("owned native resolved scene Image");
            if image.texture_descriptor.size != extent {
                images
                    .get_mut(scene.0.id())
                    .expect("owned native resolved scene Image")
                    .resize(extent);
            }
        } else {
            let mut image = Image::new_uninit(
                extent,
                TextureDimension::D2,
                NATIVE_COLOR_FORMAT,
                RenderAssetUsages::default(),
            );
            image.texture_descriptor.label = Some("T6 resolved scene / resolvedPostSun alias");
            image.texture_descriptor.usage =
                TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING;
            commands
                .entity(entity)
                .insert(NativeSceneImage(images.add(image)));
        }
        if let Some(mut input) = input {
            let image = images
                .get(input.float_z.id())
                .expect("owned native floatZ Image");
            assert!(
                image.texture_descriptor.format == TextureFormat::R32Float
                    && image.texture_descriptor.mip_level_count == 1
                    && image.texture_descriptor.sample_count == 1,
                "native floatZ requires a one-level single-sample R32_FLOAT Image"
            );
            if image.texture_descriptor.size != extent {
                images
                    .get_mut(input.float_z.id())
                    .expect("owned native floatZ Image")
                    .resize(extent);
            }
            if input.z_near != z_near || input.render_target_size != render_target_size {
                input.z_near = z_near;
                input.render_target_size = render_target_size;
            }
        } else {
            let mut image = Image::new_uninit(
                extent,
                TextureDimension::D2,
                TextureFormat::R32Float,
                RenderAssetUsages::default(),
            );
            image.texture_descriptor.label = Some("native resolved floatZ");
            image.texture_descriptor.usage =
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
            #[cfg(feature = "dev-tools")]
            if std::env::var_os("ORIGINS_VALIDATOR_CAPTURE_DEPTH").is_some() {
                image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            }
            let float_z = images.add(image);
            commands.entity(entity).insert(NativeEffectView {
                float_z,
                float_z_sampler: source_float_z_sampler(),
                z_near,
                render_target_size,
            });
        }
    }
}

// Set the encoded format before the UI derives its subview.
fn extract_native_target_format(
    cameras: Extract<
        Query<
            (RenderEntity, super::dlss::HasDlss),
            Or<(With<NativeRenderView>, With<super::display::GameUiCamera>)>,
        >,
    >,
    mut commands: Commands,
    mut formats: ResMut<CameraMainPassTextureFormats>,
) {
    for (entity, (sr, rr)) in &cameras {
        let format = if sr || rr {
            TextureFormat::Rgba16Float
        } else {
            TextureFormat::Rgba8Unorm
        };
        if formats.0.contains_key(&entity) {
            formats.0.insert(entity, format);
            commands.queue(move |world: &mut World| {
                if let Some(mut view) = world.get_mut::<ExtractedView>(entity) {
                    view.target_format = format;
                }
            });
        }
    }
}

fn prepare_native_blit(mut views: Query<&mut ExtractedCamera, With<NativeRenderView>>) {
    for mut camera in &mut views {
        // Switching to Skip before attachment preparation prevents swapchain acquisition.
        camera.output_mode = CameraOutputMode::Skip;
    }
}

fn prepare_source_color(
    mut commands: Commands,
    device: Res<RenderDevice>,
    mut cache: ResMut<TextureCache>,
    encoded: Option<Res<NativeEncodedScene>>,
    views: Query<
        (
            Entity,
            &ExtractedCamera,
            &Msaa,
            Option<&NativeSceneColor>,
            super::dlss::HasDlss,
        ),
        With<NativeRenderView>,
    >,
) {
    let Ok((entity, camera, msaa, previous, (sr, rr))) = views.single() else {
        assert!(views.is_empty(), "Origins requires one native game view");
        commands.remove_resource::<NativeEncodedScene>();
        return;
    };
    assert_eq!(
        msaa.samples(),
        1,
        "Native source attachments require Msaa::Off"
    );
    let Some(size) = camera.physical_target_size else {
        return;
    };
    let dlss = sr || rr;
    let previous = previous.filter(|p| p.size == size);
    if let (Some(scene), Some(output)) = (previous, encoded.as_ref()) {
        let separate = output.image.default_view.id() != scene.image.default_view.id();
        if output.size == size && separate == dlss {
            return;
        }
    }
    let descriptor = TextureDescriptor {
        label: Some("T6 UNORM8 scene accumulation"),
        size: size.to_extents(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: NATIVE_COLOR_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        #[cfg(feature = "renzora")]
        texture_binding_view_dimension: None,
        view_formats: &[],
    };
    let image = if let Some(previous) = previous {
        previous.image.clone()
    } else {
        let image = cache.get(&device, descriptor.clone());
        commands.entity(entity).insert(NativeSceneColor {
            image: image.clone(),
            gbuffer: super::hybrid::enabled().then(|| {
                super::hybrid::gbuffer::GBuffer::new(&device, &mut cache, descriptor.size)
            }),
            size,
        });
        image
    };
    commands.insert_resource(NativeEncodedScene {
        ready: false,
        image: if dlss {
            cache.get(
                &device,
                TextureDescriptor {
                    label: Some("T6 encoded film input"),
                    ..descriptor
                },
            )
        } else {
            image
        },
        size,
    });
}

fn native_clear_color(camera: &ExtractedCamera, clear: &ClearColor) -> Color {
    match camera.clear_color {
        ClearColorConfig::Custom(color) => color,
        ClearColorConfig::None => Color::BLACK,
        ClearColorConfig::Default => clear.0,
    }
}

pub(crate) fn render_native_opaque(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &NativeSceneColor,
        &ViewDepthStencilTexture,
        Option<&bevy::camera::MainPassResolutionOverride>,
    )>,
    opaque: Res<ViewBinnedRenderPhases<Opaque3d>>,
    masked: Res<ViewBinnedRenderPhases<AlphaMask3d>>,
    clear: Res<ClearColor>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (camera, view, color, depth, resolution) = view.into_inner();
    let clear = native_clear_color(camera, &clear);
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.time_span(ctx.command_encoder(), "origins_opaque");
    let mut attachments = color.material_attachments(true);
    attachments[0].as_mut().unwrap().ops.load = LoadOp::Clear(clear.to_linear().into());
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("T6 UNORM8 opaque scene"),
        color_attachments: if color.gbuffer.is_some() {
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
    if let Some(phase) = opaque.get(&view.retained_view_entity) {
        phase
            .render(&mut pass, world, entity)
            .expect("native opaque phase");
    }
    if let Some(phase) = masked.get(&view.retained_view_entity) {
        phase
            .render(&mut pass, world, entity)
            .expect("native alpha-mask phase");
    }
    drop(pass);
    span.end(ctx.command_encoder());
}

fn render_native_transparent(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &NativeSceneColor,
        &ViewDepthStencilTexture,
        Option<&bevy::camera::MainPassResolutionOverride>,
        Option<&PreparedContacts>,
    )>,
    phases: Res<ViewSortedRenderPhases<Transparent3d>>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (camera, view, color, depth, resolution, contacts) = view.into_inner();
    let Some(phase) = phases
        .get(&view.retained_view_entity)
        .filter(|phase| !phase.items.is_empty())
    else {
        return;
    };
    let attachments = [Some(color.attachment())];
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("T6 UNORM8 transparent effects"),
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
    phase
        .render(&mut pass, world, entity)
        .expect("native transparent phase");
    drop(pass);
    // MP solid gear is queued with glass but still writes depth. Only shade
    // surfaces added since the opaque resolve, preserving existing contacts.
    if let Some(contacts) = contacts {
        contacts.draw(
            color,
            world.resource::<PipelineCache>(),
            &mut ctx,
            ContactPass::Late,
        );
    }
}

fn render_native_distortion(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &NativeSceneColor,
        &ViewDepthStencilTexture,
        Option<&bevy::camera::MainPassResolutionOverride>,
    )>,
    phases: Res<super::native_effect::DistortionPhases>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (camera, view, color, depth, resolution) = view.into_inner();
    let Some(phase) = phases
        .0
        .get(&view.retained_view_entity)
        .filter(|phase| !phase.items.is_empty())
    else {
        return;
    };
    let attachments = [Some(color.attachment())];
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("T6 source particle distortion"),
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
    phase
        .render(&mut pass, world, entity)
        .expect("Original distortion phase");
}

#[derive(Component)]
pub struct NativeDepthAttachment {
    size: Extent3d,
    samples: u32,
    attachment: DepthStencilAttachment,
}

fn prepare_source_depth(
    mut commands: Commands,
    device: Res<RenderDevice>,
    mut cache: ResMut<TextureCache>,
    views: Query<
        (
            Entity,
            &ExtractedCamera,
            &Msaa,
            Option<&NativeDepthAttachment>,
        ),
        With<NativeRenderView>,
    >,
) {
    assert!(
        device
            .features()
            .contains(WgpuFeatures::DEPTH32FLOAT_STENCIL8),
        "native scene rendering requires DEPTH32FLOAT_STENCIL8"
    );
    for (entity, camera, msaa, previous) in &views {
        let Some(size) = camera.physical_target_size else {
            continue;
        };
        let size = Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        };
        if let Some(previous) =
            previous.filter(|previous| previous.size == size && previous.samples == msaa.samples())
        {
            previous.attachment.prepare_for_new_frame();
            commands.entity(entity).insert(ViewDepthStencilTexture {
                attachment: previous.attachment.clone(),
            });
            continue;
        }
        let texture = cache.get(
            &device,
            TextureDescriptor {
                label: Some("native reverse-Z depth and stencil"),
                size,
                mip_level_count: 1,
                sample_count: msaa.samples(),
                dimension: TextureDimension::D2,
                format: NATIVE_DEPTH_FORMAT,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                #[cfg(feature = "renzora")]
                texture_binding_view_dimension: None,
                view_formats: &[],
            },
        );
        let depth = ViewDepthStencilTexture::new(texture, Some(0.0), Some(0));
        let attachment = depth.attachment.clone();
        commands.entity(entity).insert((
            depth,
            NativeDepthAttachment {
                size,
                samples: msaa.samples(),
                attachment,
            },
        ));
    }
}

#[derive(Resource)]
struct NativeFramePipeline {
    depth_shader: Handle<Shader>,
    output_shader: Handle<Shader>,
    depth_layouts: [BindGroupLayoutDescriptor; 2],
    output_layout: BindGroupLayoutDescriptor,
    fullscreen: Option<FullscreenShader>,
}

impl NativeFramePipeline {
    fn new(depth_shader: Handle<Shader>, output_shader: Handle<Shader>) -> Self {
        Self {
            depth_shader,
            output_shader,
            depth_layouts: [false, true].map(|multisampled| {
                BindGroupLayoutDescriptor::new(
                    "native depth resolve",
                    &[BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Depth,
                            view_dimension: TextureViewDimension::D2,
                            multisampled,
                        },
                        count: None,
                    }],
                )
            }),
            output_layout: BindGroupLayoutDescriptor::new(
                "native encoded scene output",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        binding_types::texture_2d(TextureSampleType::Float { filterable: false }),
                        binding_types::texture_2d(TextureSampleType::Float { filterable: false }),
                    ),
                ),
            ),
            fullscreen: None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum NativeFrameKey {
    Depth { multisampled: bool },
    Encode { weapon: bool },
}

impl SpecializedRenderPipeline for NativeFramePipeline {
    type Key = NativeFrameKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let (layout, shader, entry, format, shader_defs) = match key {
            NativeFrameKey::Depth { multisampled } => (
                &self.depth_layouts[usize::from(multisampled)],
                &self.depth_shader,
                "fragment",
                TextureFormat::R32Float,
                vec![ShaderDefVal::Bool("MULTISAMPLED".into(), multisampled)],
            ),
            NativeFrameKey::Encode { weapon } => (
                &self.output_layout,
                &self.output_shader,
                "fragment",
                NATIVE_COLOR_FORMAT,
                vec![ShaderDefVal::Bool("WEAPON".into(), weapon)],
            ),
        };
        let mut layout = vec![layout.clone()];
        if matches!(key, NativeFrameKey::Encode { weapon: true }) {
            layout.push(super::dlss::weapon_detail_layout());
        }
        RenderPipelineDescriptor {
            label: Some("native frame transfer".into()),
            layout,
            vertex: self
                .fullscreen
                .as_ref()
                .expect("native fullscreen pipeline initialized")
                .to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entry.into()),
                shader_defs,
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        }
    }
}

#[derive(Component)]
pub struct PreparedNativeFrame {
    depth_source: TextureViewId,
    depth_target: TextureViewId,
    depth_bind_group: BindGroup,
    depth_pipeline: CachedRenderPipelineId,
    encode: Option<SceneEncode>,
}

struct SceneEncode {
    pipelines: [CachedRenderPipelineId; 2],
    groups: [(TextureViewId, BindGroup); 2],
}

fn prepare_frame_groups(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    fullscreen: Res<FullscreenShader>,
    mut pipeline: ResMut<NativeFramePipeline>,
    mut variants: ResMut<SpecializedRenderPipelines<NativeFramePipeline>>,
    images: Res<RenderAssets<GpuImage>>,
    views: Query<
        (
            Entity,
            &NativeDepthImage,
            &ViewDepthStencilTexture,
            &ViewTarget,
            Option<&PreparedNativeFrame>,
            super::dlss::HasDlss,
        ),
        With<NativeRenderView>,
    >,
) {
    if pipeline.fullscreen.is_none() {
        pipeline.fullscreen = Some(fullscreen.clone());
    }
    for (entity, float_z, depth, target, previous, (sr, rr)) in &views {
        let dlss = sr || rr;
        let Some(image) = images.get(float_z.float_z) else {
            continue;
        };
        assert!(
            depth.texture().size() == image.texture_descriptor.size,
            "native floatZ must match the full-resolution source depth texture"
        );
        let depth_view = depth
            .attachment
            .depth_stencil_views()
            .depth_only_view()
            .expect("native scene depth aspect");
        let multisampled = depth.texture().sample_count() > 1;
        let depth_pipeline =
            variants.specialize(&cache, &pipeline, NativeFrameKey::Depth { multisampled });
        let views = [target.main_texture_view(), target.main_texture_other_view()];
        if previous.is_some_and(|previous| {
            previous.depth_source == depth_view.id()
                && previous.depth_target == image.texture_view.id()
                && previous.depth_pipeline == depth_pipeline
                && match &previous.encode {
                    Some(encode) => {
                        dlss && views
                            .iter()
                            .all(|view| encode.groups.iter().any(|(id, _)| *id == view.id()))
                    }
                    None => !dlss,
                }
        }) {
            continue;
        }
        let depth_bind_group = device.create_bind_group(
            "native floatZ resolve",
            &cache.get_bind_group_layout(&pipeline.depth_layouts[usize::from(multisampled)]),
            &BindGroupEntries::single(depth_view),
        );
        let encode = dlss.then(|| SceneEncode {
            pipelines: [false, true].map(|weapon| {
                variants.specialize(&cache, &pipeline, NativeFrameKey::Encode { weapon })
            }),
            // DLSS reads one side of the HDR pair and writes its result to the other.
            groups: [0, 1].map(|index| {
                (
                    views[index].id(),
                    device.create_bind_group(
                        "native encoded scene",
                        &cache.get_bind_group_layout(&pipeline.output_layout),
                        &BindGroupEntries::sequential((views[index], views[index ^ 1])),
                    ),
                )
            }),
        });
        commands.entity(entity).insert(PreparedNativeFrame {
            depth_source: depth_view.id(),
            depth_target: image.texture_view.id(),
            depth_bind_group,
            depth_pipeline,
            encode,
        });
    }
}

type DepthResolveView = (
    &'static NativeDepthImage,
    &'static PreparedNativeFrame,
    &'static ExtractedCamera,
    Option<&'static bevy::camera::MainPassResolutionOverride>,
);

fn resolve_float_z(
    view: ViewQuery<DepthResolveView, With<NativeRenderView>>,
    images: Res<RenderAssets<GpuImage>>,
    cache: Res<PipelineCache>,
    ctx: RenderContext,
) {
    resolve_depth(view.into_inner(), &images, &cache, ctx);
}

fn resolve_water_float_z(
    view: ViewQuery<(DepthResolveView, Option<&PreparedWaterView>, &ExtractedView)>,
    ordered: Res<NativeOrderedDraws>,
    images: Res<RenderAssets<GpuImage>>,
    cache: Res<PipelineCache>,
    ctx: RenderContext,
) {
    let (view, water, camera) = view.into_inner();
    if water.is_some_and(PreparedWaterView::has_draws)
        || ordered
            .0
            .get(&(
                camera.retained_view_entity,
                NativeWorldPass::RefractiveOpaque,
            ))
            .is_some_and(|draws| !draws.is_empty())
    {
        resolve_depth(view, &images, &cache, ctx);
    }
}

fn resolve_depth(
    (float_z, prepared, camera, resolution): QueryItem<'_, '_, DepthResolveView>,
    images: &RenderAssets<GpuImage>,
    cache: &PipelineCache,
    mut ctx: RenderContext,
) {
    let (Some(image), Some(pipeline)) = (
        images.get(float_z.float_z),
        cache.get_render_pipeline(prepared.depth_pipeline),
    ) else {
        return;
    };
    let attachments = [Some(RenderPassColorAttachment {
        view: &image.texture_view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(Default::default()),
            store: StoreOp::Store,
        },
    })];
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("T6 reciprocal-depth resolve"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    // Outside the main pass, the clear already represents infinite depth.
    if let Some(viewport) =
        bevy::camera::Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution)
    {
        let origin = viewport.physical_position;
        let size = viewport.physical_size;
        pass.set_scissor_rect(origin.x, origin.y, size.x, size.y);
    }
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &prepared.depth_bind_group, &[]);
    pass.draw(0..3, 0..1);
}

fn snapshot_scene(
    view: ViewQuery<(
        &ExtractedView,
        &NativeSceneColor,
        &NativeDepthImage,
        Option<&PreparedWaterView>,
        super::dlss::HasDlss,
        &ExtractedCamera,
        Option<&bevy::camera::MainPassResolutionOverride>,
    )>,
    images: Res<RenderAssets<GpuImage>>,
    distortion: Res<super::native_effect::DistortionPhases>,
    clear: Res<ClearColor>,
    mut previous: Local<Option<(TextureViewId, UVec2, Color)>>,
    mut ctx: RenderContext,
) {
    let (view, target, frame, water, (sr, rr), camera, resolution) = view.into_inner();
    if !sr
        && !rr
        && !frame.refractive
        && !water.is_some_and(PreparedWaterView::has_draws)
        && distortion
            .0
            .get(&view.retained_view_entity)
            .is_none_or(|phase| phase.items.is_empty())
    {
        return;
    }
    let Some(resolved) = images.get(frame.resolved_scene) else {
        return;
    };
    let source = &target.image.texture;
    assert!(
        source.sample_count() == 1 && source.size() == resolved.texture_descriptor.size,
        "Original resolved scene must match the resolved main attachment"
    );
    // All pre-water passes draw in the main viewport. Keep its cleared border
    // intact for refraction and distortion reads beyond the rendered image.
    let viewport = resolution
        .filter(|_| camera.viewport.is_none())
        .map_or(target.size, |size| size.0);
    let state = (
        resolved.texture_view.id(),
        viewport,
        native_clear_color(camera, &clear),
    );
    let extent = if previous.replace(state) == Some(state) {
        viewport.to_extents()
    } else {
        resolved.texture_descriptor.size
    };
    // resolvedPostSun and resolvedScene alias the same image.
    ctx.command_encoder().copy_texture_to_texture(
        TexelCopyTextureInfo {
            texture: source,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        TexelCopyTextureInfo {
            texture: &resolved.texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        extent,
    );
}

fn encode_scene(
    view: ViewQuery<
        (
            &ViewTarget,
            &PreparedNativeFrame,
            &ExtractedView,
            &NativeSceneColor,
            &ViewDepthStencilTexture,
            Option<&super::dlss::DlssInputs>,
            Option<&PreparedContacts>,
            Option<&mut super::hybrid::HybridOutput>,
            Option<&bevy::core_pipeline::prepass::ViewPrepassTextures>,
        ),
        With<NativeRenderView>,
    >,
    opaque: Res<ViewBinnedRenderPhases<Opaque3d>>,
    worlds: Query<
        Option<&super::native::QueuedWorldPipelines>,
        With<super::native::WorldPipelines>,
    >,
    models: super::native_model::ModelOrderedRenderer,
    encoded: Option<ResMut<NativeEncodedScene>>,
    device: Res<RenderDevice>,
    hybrid_pipelines: Option<Res<super::hybrid::Pipelines>>,
    native_pipeline: Res<NativeFramePipeline>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (target, prepared, view, color, depth, dlss, contacts, hybrid, prepass) = view.into_inner();
    let Some(mut encoded) = encoded else { return };
    let pass = if let Some(encode) = &prepared.encode {
        let Some(inputs) = dlss.filter(|inputs| inputs.rendered_input.is_some()) else {
            return;
        };
        // Neural Rendering can replace this texture after the upscale.
        let weapon = (inputs.rendered_input == Some(target.main_texture_other_view().id())
            && models.weapon_ready(&cache)
            && cache.get_render_pipeline(encode.pipelines[1]).is_some())
        .then_some(&inputs.weapon_detail);
        let Some(pipeline) =
            cache.get_render_pipeline(encode.pipelines[usize::from(weapon.is_some())])
        else {
            return;
        };
        let Some((_, group)) = encode
            .groups
            .iter()
            .find(|(id, _)| *id == target.main_texture_view().id())
        else {
            return;
        };
        Some((pipeline, group, weapon))
    } else {
        None
    };
    if !encoded.ready {
        encoded.ready = worlds
            .iter()
            .all(|world| world.is_some_and(|world| world.settled(&cache)))
            && opaque.get(&view.retained_view_entity).is_some_and(|phase| {
                !phase.non_mesh_items.is_empty()
                    && phase
                        .non_mesh_items
                        .keys()
                        .all(|(key, _)| cache.get_render_pipeline(key.pipeline).is_some())
            });
    }
    let Some((pipeline, bind_group, weapon)) = pass else {
        return;
    };
    let stabilized = (|| {
        let hybrid = hybrid?.into_inner();
        let velocity = &prepass?.motion_vectors.as_ref()?.texture.default_view;
        let lit = hybrid.after_reconstruction(
            hybrid_pipelines.as_deref()?,
            &device,
            &mut ctx,
            target.main_texture_view(),
            color,
            depth,
            velocity,
        )?;
        Some(device.create_bind_group(
            "Stabilized scene to native film",
            &cache.get_bind_group_layout(&native_pipeline.output_layout),
            &BindGroupEntries::sequential((lit, target.main_texture_other_view())),
        ))
    })();
    let bind_group = stabilized.as_ref().unwrap_or(bind_group);
    if weapon.is_some() {
        // DLSS consumed the source color and depth. Reuse both full-size
        // attachments to evaluate the visible weapon materials at display density.
        let mut material = color.attachment();
        material.ops.load = LoadOp::Clear(default());
        depth.attachment.prepare_for_new_frame();
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("Native weapon materials"),
            color_attachments: &[Some(material)],
            depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
            ..default()
        });
        models.draw_weapon(view, &cache, &mut pass);
        drop(pass);
        if let Some(contacts) = contacts {
            contacts.draw(color, &cache, &mut ctx, ContactPass::Weapon);
        }
    }
    let attachments = [Some(RenderPassColorAttachment {
        view: &encoded.image.default_view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(default()),
            store: StoreOp::Store,
        },
    })];
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("T6 encoded film input"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    if let Some(weapon) = weapon {
        pass.set_bind_group(1, weapon, &[]);
        #[cfg(feature = "dev-tools")]
        pass.on_submitted_work_done(super::hybrid::weapon_resolved);
    }
    pass.draw(0..3, 0..1);
}

#[test]
fn render_view_requires_both_depth_and_resolved_color() {
    let mut images = Assets::<Image>::default();
    let depth = NativeEffectView {
        float_z: images.add(Image::default()),
        float_z_sampler: default(),
        z_near: Vec4::X,
        render_target_size: Vec4::ONE,
    };
    let color = NativeSceneImage(images.add(Image::default()));
    assert!(NativeRenderView::extract_component((Some(&depth), None, false)).is_none());
    assert!(NativeRenderView::extract_component((None, Some(&color), false)).is_none());
    let (_, frame) =
        NativeRenderView::extract_component((Some(&depth), Some(&color), false)).unwrap();
    assert_eq!(frame.float_z, depth.float_z.id());
    assert_eq!(frame.resolved_scene, color.0.id());
    assert!(!frame.refractive);
    let (_, refractive) =
        NativeRenderView::extract_component((Some(&depth), Some(&color), true)).unwrap();
    assert!(refractive.refractive);
}
