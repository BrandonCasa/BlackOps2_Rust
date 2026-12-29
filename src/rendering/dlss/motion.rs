use super::{DlssInputs, WithNativeDlss};
use crate::rendering::{
    native::{NativeWorldObject, NativeWorldScene, NativeWorldState},
    skinning::PreparedSkin,
};
use bevy::{
    core_pipeline::prepass::ViewPrepassTextures,
    ecs::entity::EntityHashMap,
    mesh::VertexBufferLayout,
    platform::collections::HashMap,
    prelude::*,
    render::{
        render_resource::{binding_types::*, *},
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        view::{ExtractedView, RetainedViewEntity},
    },
};

#[derive(Clone, Copy, ShaderType)]
struct MotionObject {
    clip: Mat4,
    current: Mat4,
    previous: Mat4,
    reactive: Vec4,
}

struct ObjectHistory {
    frame: u32,
    geometry: (BufferId, u64),
    local: Mat4,
    viewmodel: bool,
}

#[derive(Clone, Copy, Default)]
struct MotionView {
    eye: Vec3,
    projections: [Mat4; 2],
}

impl MotionView {
    fn absolute(&self, mut local: Mat4) -> Mat4 {
        // Native object transforms are affine. Undo the camera translation
        // without multiplying the three unchanged basis columns.
        let translation = self.eye.extend(0.) * local.w_axis.w;
        local.w_axis += translation;
        local
    }
}

struct MotionDraw {
    vertices: Buffer,
    indices: Buffer,
    offset: u64,
    first: u32,
    count: u32,
    skin: Option<Entity>,
    uniform: u32,
    pipeline: CachedRenderPipelineId,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct MotionKey {
    rr: bool,
    stride: u64,
    cull: Option<Face>,
    front: FrontFace,
}

#[derive(Resource)]
pub(crate) struct NativeMotion {
    shader: Handle<Shader>,
    layout: BindGroupLayoutDescriptor,
    pipelines: HashMap<MotionKey, CachedRenderPipelineId>,
    histories: EntityHashMap<ObjectHistory>,
    objects: DynamicUniformBuffer<MotionObject>,
    draws: Vec<MotionDraw>,
    group: crate::rendering::uniform_group::Group<(BufferId, TextureViewId)>,
    owner: Option<RetainedViewEntity>,
    rr: bool,
    reset: bool,
    frame: u32,
    view: MotionView,
    previous_view: MotionView,
    clip: [Mat4; 2],
}

fn matrix(rows: [Vec4; 4]) -> Mat4 {
    Mat4::from_cols(rows[0], rows[1], rows[2], rows[3]).transpose()
}

fn projections(rows: [Vec4; 4]) -> [Mat4; 2] {
    // Recoil can place the weapon inside the world near plane.
    [
        matrix(rows),
        matrix(crate::rendering::native_weapon_view::viewmodel_projection(
            rows,
        )),
    ]
}

impl NativeMotion {
    pub(crate) fn new(shader: Handle<Shader>) -> Self {
        Self {
            shader,
            layout: BindGroupLayoutDescriptor::new(
                "native object motion",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::VERTEX_FRAGMENT,
                    (uniform_buffer::<MotionObject>(true), texture_depth_2d()),
                ),
            ),
            pipelines: default(),
            histories: default(),
            objects: default(),
            draws: default(),
            group: None,
            owner: None,
            rr: false,
            reset: true,
            frame: 0,
            view: default(),
            previous_view: default(),
            clip: [Mat4::IDENTITY; 2],
        }
    }

    pub(super) fn deactivate(&mut self) {
        if self.owner.take().is_some() {
            self.draws.clear();
            self.objects.clear();
            self.histories.clear();
            self.group = None;
        }
    }

    pub(crate) fn for_view(&mut self, view: RetainedViewEntity) -> Option<&mut Self> {
        (self.owner == Some(view)).then_some(self)
    }

    pub(crate) fn unjittered_projection(&self) -> [Vec4; 4] {
        std::array::from_fn(|i| self.view.projections[0].row(i))
    }

    pub(crate) fn begin(
        &mut self,
        view: &ExtractedView,
        scene: &NativeWorldScene,
        jittered: &NativeWorldScene,
        frame: u32,
        reset: bool,
        rr: bool,
    ) {
        if self.owner != Some(view.retained_view_entity) || self.rr != rr {
            self.deactivate();
            self.owner = Some(view.retained_view_entity);
        }
        self.rr = rr;
        self.reset = reset;
        if self.frame != frame {
            self.previous_view = self.view;
        }
        self.frame = frame;
        self.view.eye = crate::rendering::world::source_frame()
            .inverse()
            .transform_point3(view.world_from_view.translation());
        self.clip = projections(jittered.view_projection_rows);
        self.view.projections = projections(scene.view_projection_rows);
        self.draws.clear();
        self.objects.clear();
        self.histories
            .retain(|_, history| history.frame == frame.wrapping_sub(1));
    }

    pub(crate) fn queue(
        &mut self,
        cache: &PipelineCache,
        entity: Entity,
        object: &NativeWorldObject,
        vertices: &Buffer,
        indices: &Buffer,
        offset: u64,
        first: u32,
        count: u32,
        stride: u64,
        skin: Option<Entity>,
        viewmodel: bool,
        state: NativeWorldState,
        reactive: bool,
    ) {
        if !state.depth_write || state.color_write.is_empty() {
            return;
        }
        let reactive = reactive && !self.rr;
        let local = matrix(object.world_rows);
        // Most world surfaces need no motion draw. Retain their local pose
        // and defer both projections until after the stationary check.
        let previous = self.histories.insert(
            entity,
            ObjectHistory {
                frame: self.frame,
                geometry: (vertices.id(), offset),
                local,
                viewmodel,
            },
        );
        let previous = previous.filter(|previous| {
            !self.reset
                && previous.frame == self.frame.wrapping_sub(1)
                && previous.geometry == (vertices.id(), offset)
        });
        if skin.is_none()
            && !reactive
            && (self.reset
                || previous.as_ref().is_some_and(|p| {
                    self.previous_view
                        .absolute(p.local)
                        .abs_diff_eq(self.view.absolute(local), 0.001)
                }))
        {
            return;
        }
        let fresh = previous.is_none();
        let camera = usize::from(viewmodel);
        let current = self.view.projections[camera] * local;
        let previous = previous.map_or(current, |p| {
            self.previous_view.projections[usize::from(p.viewmodel)] * p.local
        });
        let key = MotionKey {
            rr: self.rr,
            stride,
            cull: state.cull_mode,
            front: state.front_face,
        };
        let pipeline = *self.pipelines.entry(key).or_insert_with(|| {
            let mut targets = vec![Some(ColorTargetState {
                format: TextureFormat::Rg16Float,
                blend: None,
                write_mask: ColorWrites::ALL,
            })];
            if !key.rr {
                targets.extend([Some(mask_target()), Some(mask_target())]);
            }
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("native object motion and reactive coverage".into()),
                layout: vec![self.layout.clone()],
                vertex: VertexState {
                    shader: self.shader.clone(),
                    entry_point: Some("vertex".into()),
                    shader_defs: vec![super::ShaderDefVal::Bool("RR".into(), key.rr)],
                    buffers: vec![
                        VertexBufferLayout {
                            array_stride: stride,
                            step_mode: VertexStepMode::Vertex,
                            attributes: vec![VertexAttribute {
                                format: VertexFormat::Float32x3,
                                offset: 0,
                                shader_location: 0,
                            }],
                        },
                        VertexBufferLayout {
                            array_stride: stride,
                            step_mode: VertexStepMode::Vertex,
                            attributes: vec![VertexAttribute {
                                format: VertexFormat::Float32x3,
                                offset: 0,
                                shader_location: 1,
                            }],
                        },
                    ],
                    ..default()
                },
                fragment: Some(FragmentState {
                    shader: self.shader.clone(),
                    entry_point: Some("fragment".into()),
                    shader_defs: vec![super::ShaderDefVal::Bool("RR".into(), key.rr)],
                    targets,
                    ..default()
                }),
                primitive: PrimitiveState {
                    cull_mode: key.cull,
                    front_face: key.front,
                    ..default()
                },
                ..default()
            })
        });
        let uniform = self.objects.push(&MotionObject {
            clip: self.clip[camera] * local,
            current,
            previous,
            reactive: Vec4::new(if reactive || fresh { 1. } else { 0. }, 0., 0., 0.),
        });
        self.draws.push(MotionDraw {
            vertices: vertices.clone(),
            indices: indices.clone(),
            offset,
            first,
            count,
            skin,
            uniform,
            pipeline,
        });
    }
}

fn mask_target() -> ColorTargetState {
    let max = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Max,
    };
    ColorTargetState {
        format: TextureFormat::R8Unorm,
        blend: Some(BlendState {
            color: max,
            alpha: max,
        }),
        write_mask: ColorWrites::ALL,
    }
}

pub(super) fn prepare(
    mut motion: ResMut<NativeMotion>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    views: Query<&ViewPrepassTextures, WithNativeDlss>,
) {
    let Some(depth) = views
        .single()
        .ok()
        .and_then(|prepass| prepass.depth.as_ref())
    else {
        motion.group = None;
        return;
    };
    if motion.draws.is_empty() {
        return;
    }
    let NativeMotion {
        objects,
        group,
        layout,
        ..
    } = &mut *motion;
    objects.write_buffer(&device, &queue);
    let view = &depth.texture.default_view;
    let key = (objects.buffer().unwrap().id(), view.id());
    crate::rendering::uniform_group::Bindings(&device, &cache).update(
        group,
        layout,
        Some(key),
        || BindGroupEntries::sequential((objects.binding().unwrap(), view)),
    );
}

pub(super) fn render(
    view: ViewQuery<(&ViewPrepassTextures, &DlssInputs), WithNativeDlss>,
    motion: Res<NativeMotion>,
    skins: Query<&PreparedSkin>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (prepass, inputs) = view.into_inner();
    if inputs.rendered_input.is_none() {
        return;
    }
    let (Some(vectors), Some((_, group))) = (&prepass.motion_vectors, &motion.group) else {
        return;
    };
    if motion.draws.is_empty() {
        return;
    }
    let masks = inputs.masks.as_ref();
    let attachments = [
        Some(&vectors.texture.default_view),
        masks.map(|m| &m.bias.default_view),
        masks.map(|m| &m.reactive[inputs.index].default_view),
    ]
    .map(|attachment| {
        attachment.map(|view| RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Load,
                store: StoreOp::Store,
            },
        })
    });
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("native moving surface velocities"),
            color_attachments: &attachments[..if masks.is_some() { 3 } else { 1 }],
            ..default()
        });
    pass.set_viewport(0., 0., inputs.size.x as f32, inputs.size.y as f32, 0., 1.);
    for draw in &motion.draws {
        let Some(pipeline) = cache.get_render_pipeline(draw.pipeline) else {
            continue;
        };
        let previous = if let Some(entity) = draw.skin {
            let Ok(skin) = skins.get(entity) else {
                continue;
            };
            if !skin.ready {
                continue;
            }
            if skin.previous_pose_valid {
                skin.previous_vertices.as_ref().unwrap_or(&draw.vertices)
            } else {
                &draw.vertices
            }
        } else {
            &draw.vertices
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[draw.uniform]);
        pass.set_vertex_buffer(0, *draw.vertices.slice(draw.offset..));
        pass.set_vertex_buffer(1, *previous.slice(draw.offset..));
        pass.set_index_buffer(*draw.indices.slice(..), IndexFormat::Uint16);
        pass.draw_indexed(draw.first..draw.first + draw.count, 0, 0..1);
    }
}
