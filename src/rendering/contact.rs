//! Short, depth-tested contacts on the opaque scene and first-person meshes.
use super::{
    frame::{NATIVE_COLOR_FORMAT, NativeDepthImage, NativeRenderView, NativeSceneColor},
    native::NativeWorldScene,
};
use bevy::{
    camera::{MainPassResolutionOverride, Viewport},
    core_pipeline::FullscreenShader,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        render_asset::RenderAssets,
        render_resource::{binding_types::*, *},
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        texture::{CachedTexture, GpuImage, TextureCache},
        view::{ExtractedView, ViewDepthStencilTexture},
    },
};

#[derive(Clone, Copy)]
pub(super) enum ContactPass {
    Opaque,
    Late,
    Weapon,
}

#[cfg(feature = "dev-tools")]
mod diagnostics {
    use super::ContactPass;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    static DRAWS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

    pub(super) fn completed(pass: ContactPass) {
        DRAWS[pass as usize].fetch_add(1, Relaxed);
    }

    pub(crate) fn inspect() -> serde_json::Value {
        serde_json::json!({
            "enabled": super::enabled(),
            "completed_frames": DRAWS[ContactPass::Opaque as usize].load(Relaxed),
            "late_frames": DRAWS[ContactPass::Late as usize].load(Relaxed),
            "weapon_resolves": DRAWS[ContactPass::Weapon as usize].load(Relaxed),
        })
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) use diagnostics::inspect;

fn enabled() -> bool {
    super::live_graphics().contact_shadows
        && crate::rendering::RenderFeature::ContactShadows.enabled()
}

#[derive(Resource)]
struct ContactShader(Handle<Shader>);

pub(super) fn install(app: &mut App) {
    let shader = standalone_pass!(app, "contact.wesl");
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .insert_resource(ContactShader(shader))
            .add_systems(Render, prepare.in_set(RenderSystems::PrepareBindGroups));
    }
}

#[derive(ShaderType, PartialEq)]
struct ContactView {
    projection: Vec4,
    light: Vec4,
}

impl ContactView {
    fn new(view: &ExtractedView, scene: &NativeWorldScene) -> Self {
        let projection = view.clip_from_view;
        let sun = scene.sun_position;
        let direction = view.world_from_view.rotation().inverse()
            * Vec3::new(sun.x, sun.z, -sun.y).normalize_or_zero();
        Self {
            // Match the native inverse projection in metres. Traced world
            // receivers already have visibility rays, camera-only rigs don't.
            projection: Vec4::new(
                projection.x_axis.x.recip(),
                projection.y_axis.y.recip(),
                projection.w_axis.z,
                f32::from(!super::hybrid::enabled()),
            ),
            light: Vec4::new(
                direction.x,
                -direction.y,
                -direction.z,
                f32::from(scene.sun_diffuse.truncate().max_element() > 0.),
            ),
        }
    }
}

struct Pipelines {
    layout: BindGroupLayoutDescriptor,
    resolve_layout: BindGroupLayoutDescriptor,
    draws: [CachedRenderPipelineId; 2],
    resolve: CachedRenderPipelineId,
}

impl Pipelines {
    fn new(shader: &ContactShader, fullscreen: &FullscreenShader, cache: &PipelineCache) -> Self {
        let layout = BindGroupLayoutDescriptor::new(
            "contact shadow depths",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_depth_2d(),
                    texture_2d(TextureSampleType::Float { filterable: false }),
                    uniform_buffer::<ContactView>(false),
                ),
            ),
        );
        let resolve_layout = BindGroupLayoutDescriptor::new(
            "contact shadow field",
            &BindGroupLayoutEntries::with_indices(
                ShaderStages::FRAGMENT,
                ((
                    3,
                    texture_2d(TextureSampleType::Float { filterable: false }),
                ),),
            ),
        );
        let queue = |entry: &'static str, layout: &BindGroupLayoutDescriptor, target| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("local contact shadows".into()),
                layout: vec![layout.clone()],
                vertex: fullscreen.to_vertex_state(),
                fragment: Some(FragmentState {
                    shader: shader.0.clone(),
                    entry_point: Some(entry.into()),
                    targets: vec![Some(target)],
                    ..default()
                }),
                ..default()
            })
        };
        let draws = ["opaque", "late"].map(|entry| {
            queue(
                entry,
                &layout,
                ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                },
            )
        });
        let resolve = queue(
            "resolve",
            &resolve_layout,
            ColorTargetState {
                format: NATIVE_COLOR_FORMAT,
                blend: Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::Src,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent::REPLACE,
                }),
                write_mask: ColorWrites::RED | ColorWrites::GREEN | ColorWrites::BLUE,
            },
        );
        Self {
            layout,
            resolve_layout,
            draws,
            resolve,
        }
    }
}

#[derive(Component)]
pub(super) struct PreparedContacts {
    depths: [TextureViewId; 2],
    viewport: Option<Viewport>,
    params: UniformBuffer<ContactView>,
    group: BindGroup,
    draws: [CachedRenderPipelineId; 2],
    field: CachedTexture,
    resolve_group: BindGroup,
    resolve: CachedRenderPipelineId,
}

fn prepare(
    mut commands: Commands,
    shader: Res<ContactShader>,
    fullscreen: Res<FullscreenShader>,
    mut pipelines: Local<Option<Pipelines>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    mut textures: ResMut<TextureCache>,
    mut views: Query<
        (
            Entity,
            &ExtractedView,
            &NativeWorldScene,
            &ExtractedCamera,
            Option<&MainPassResolutionOverride>,
            &NativeDepthImage,
            &ViewDepthStencilTexture,
            Option<&mut PreparedContacts>,
        ),
        With<NativeRenderView>,
    >,
) {
    let pipelines = pipelines.get_or_insert_with(|| Pipelines::new(&shader, &fullscreen, &cache));
    for (entity, view, scene, camera, size, image, depth, previous) in &mut views {
        let Some(resolved) = images
            .get(image.float_z)
            .filter(|_| depth.texture().sample_count() == 1)
        else {
            if previous.is_some() {
                commands.entity(entity).remove::<PreparedContacts>();
            }
            continue;
        };
        let source = depth
            .attachment
            .depth_stencil_views()
            .depth_only_view()
            .unwrap();
        let depths = [source.id(), resolved.texture_view.id()];
        let viewport = Viewport::from_viewport_and_override(camera.viewport.as_ref(), size);
        let camera = ContactView::new(view, scene);
        if let Some(mut previous) = previous.filter(|p| p.depths == depths) {
            previous.viewport = viewport;
            if previous.params.get() != &camera {
                previous.params.set(camera);
                previous.params.write_buffer(&device, &queue);
            }
            continue;
        }
        let mut params = UniformBuffer::from(camera);
        params.write_buffer(&device, &queue);
        let group = device.create_bind_group(
            "contact shadow inputs",
            &cache.get_bind_group_layout(&pipelines.layout),
            &BindGroupEntries::sequential((
                source,
                &resolved.texture_view,
                params.binding().unwrap(),
            )),
        );
        let field = textures.get(
            &device,
            TextureDescriptor {
                label: Some("Contact visibility, signed depth and slope"),
                size: depth.texture().size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba16Float,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                #[cfg(feature = "renzora")]
                texture_binding_view_dimension: None,
                view_formats: &[],
            },
        );
        let resolve_group = device.create_bind_group(
            "contact shadow resolve",
            &cache.get_bind_group_layout(&pipelines.resolve_layout),
            &BindGroupEntries::with_indices(((3, &field.default_view),)),
        );
        commands.entity(entity).insert(PreparedContacts {
            depths,
            viewport,
            params,
            group,
            draws: pipelines.draws,
            field,
            resolve_group,
            resolve: pipelines.resolve,
        });
    }
}

pub(super) fn render(
    view: ViewQuery<(&NativeSceneColor, Option<&PreparedContacts>)>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (color, contacts) = view.into_inner();
    if let Some(contacts) = contacts {
        contacts.draw(color, &cache, &mut ctx, ContactPass::Opaque);
    }
}

impl PreparedContacts {
    pub(super) fn draw(
        &self,
        color: &NativeSceneColor,
        cache: &PipelineCache,
        ctx: &mut RenderContext,
        kind: ContactPass,
    ) {
        if !enabled() {
            return;
        }
        let index = usize::from(matches!(kind, ContactPass::Late));
        let (Some(pipeline), Some(resolve)) = (
            cache.get_render_pipeline(self.draws[index]),
            cache.get_render_pipeline(self.resolve),
        ) else {
            return;
        };
        let field = RenderPassColorAttachment {
            view: &self.field.default_view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(default()),
                store: StoreOp::Store,
            },
        };
        for (label, target, pipeline, group) in [
            ("contact shadow visibility", field, pipeline, &self.group),
            (
                "contact shadow resolve",
                color.attachment(),
                resolve,
                &self.resolve_group,
            ),
        ] {
            let mut pass = ctx
                .command_encoder()
                .begin_render_pass(&RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &[Some(target)],
                    ..default()
                });
            if !matches!(kind, ContactPass::Weapon)
                && let Some(viewport) = &self.viewport
            {
                let origin = viewport.physical_position;
                let size = viewport.physical_size;
                pass.set_viewport(
                    origin.x as f32,
                    origin.y as f32,
                    size.x as f32,
                    size.y as f32,
                    0.,
                    1.,
                );
            }
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
            #[cfg(feature = "dev-tools")]
            if std::ptr::eq(group, &self.resolve_group) {
                pass.on_submitted_work_done(move || diagnostics::completed(kind));
            }
        }
    }
}
