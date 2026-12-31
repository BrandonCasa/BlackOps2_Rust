//! Final display-space stabilization of the signed ray lighting contribution.
//! Native runs before transparency. Upscaling needs the original material and
//! the *reconstructed* light, so defer this pass until DLSS is finished.
use super::{HybridOutput, NATIVE_COLOR_FORMAT, Pipelines};
#[cfg(feature = "dev-tools")]
mod probe;
use bevy::{
    image::ToExtents,
    prelude::*,
    render::{
        render_resource::*,
        renderer::{RenderDevice, RenderQueue},
        texture::{CachedTexture, TextureCache},
        view::ExtractedView,
    },
};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    feature = "dev-tools",
    derive(serde::Serialize),
    serde(rename_all = "snake_case")
)]
pub(super) enum Stage {
    #[default]
    Native,
    SuperResolution,
    RayReconstruction,
}

impl Stage {
    pub(super) fn new(sr: bool, rr: bool) -> Self {
        if rr {
            Self::RayReconstruction
        } else if sr {
            Self::SuperResolution
        } else {
            Self::Native
        }
    }
}

#[cfg(feature = "dev-tools")]
#[derive(Default, serde::Serialize)]
pub(super) struct Stats {
    pub(super) enabled: bool,
    frames: u64,
    reprojected_frames: u64,
    pairs: u32,
    resets: u64,
    recent: std::collections::VecDeque<Completion>,
    stage: Stage,
    size: [u32; 2],
}

#[cfg(feature = "dev-tools")]
#[derive(serde::Serialize)]
struct Completion {
    frame: u32,
    sequence: u64,
    reused: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Camera {
    eye: Vec3,
    forward: Vec3,
    scale: Vec2,
}

impl Camera {
    pub(super) fn new(view: &ExtractedView) -> Self {
        let p = view.clip_from_view;
        Self {
            eye: view.world_from_view.translation(),
            forward: *view.world_from_view.forward(),
            scale: Vec2::new(p.x_axis.x, p.y_axis.y),
        }
    }

    fn continuous(self, previous: Self) -> bool {
        self.eye.distance_squared(previous.eye) < 9.
            && self.forward.dot(previous.forward) > 0.8
            && (self.scale - previous.scale)
                .abs()
                .cmplt(previous.scale.abs() * 0.12)
                .all()
    }
}

pub(super) struct Frame {
    #[cfg(feature = "dev-tools")]
    pub frame: u32,
    pub stage: Stage,
    pub lens: Camera,
    pub size: UVec2,
    pub display: UVec2,
    pub clip: Mat4,
    pub jitter: Vec2,
}

#[derive(ShaderType, Default)]
struct ResolveView {
    // History is stored in display pixels even when DLSS jitters its input.
    world_from_clip: Mat4,
    previous_clip_from_world: Mat4,
    input_size_jitter: Vec4,
    // Display resolution, positive history scale (zero invalidates), stage.
    output_size_valid_stage: Vec4,
}

pub(super) struct Pipeline {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
}

impl Pipeline {
    pub(super) fn new(device: &RenderDevice) -> Self {
        let source = crate::rendering::qa_shader_source("hybrid/temporal.wgsl")
            .map_or_else(|| include_str!("temporal.wgsl").into(), Into::into);
        let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
            label: Some("Hybrid temporal illumination"),
            source: ShaderSource::Wgsl(source),
        });
        let targets = [(); 3].map(|_| {
            Some(ColorTargetState {
                format: TextureFormat::Rgba16Float,
                blend: None,
                write_mask: ColorWrites::ALL,
            })
        });
        let pipeline = device.create_render_pipeline(&RawRenderPipelineDescriptor {
            label: Some("Hybrid temporal illumination"),
            layout: None,
            vertex: RawVertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: default(),
                buffers: &[],
            },
            fragment: Some(RawFragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: default(),
                targets: &targets,
            }),
            primitive: default(),
            depth_stencil: None,
            multisample: default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            layout: pipeline.get_bind_group_layout(0).into(),
            pipeline,
        }
    }
}

pub(super) struct History {
    last: Frame,
    written: bool,
    light: [CachedTexture; 2],
    guides: [CachedTexture; 2],
    reference: Option<CachedTexture>,
    pub(super) output: CachedTexture,
    pub(super) composite: BindGroup,
    uniforms: UniformBuffer<ResolveView>,
    #[cfg(feature = "dev-tools")]
    probe: Option<probe::Probe>,
}

pub(super) fn prepare(
    out: &mut HybridOutput,
    frame: Frame,
    valid: bool,
    device: &RenderDevice,
    queue: &RenderQueue,
    textures: &mut TextureCache,
    pipelines: &Pipelines,
) {
    let mut valid = valid;
    if out.temporal.as_ref().is_none_or(|h| {
        h.last.display != frame.display || h.last.size != frame.size || h.last.stage != frame.stage
    }) {
        let descriptor = TextureDescriptor {
            label: None,
            size: frame.display.to_extents(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            #[cfg(feature = "renzora")]
            texture_binding_view_dimension: None,
            view_formats: &[],
        };
        let output = textures.get(
            device,
            TextureDescriptor {
                label: Some("Stabilized hybrid lighting"),
                usage: descriptor.usage | TextureUsages::COPY_SRC,
                ..descriptor.clone()
            },
        );
        let mut image = |label| {
            textures.get(
                device,
                TextureDescriptor {
                    label: Some(label),
                    ..descriptor.clone()
                },
            )
        };
        let composite = device.create_bind_group(
            "Stabilized hybrid to native",
            &pipelines.composite_layout,
            &BindGroupEntries::single(&output.default_view),
        );
        let light = std::array::from_fn(|_| image("Signed lighting and sample age"));
        let guides = std::array::from_fn(|_| image("Reprojected surface and depth"));
        let reference = (frame.stage != Stage::Native).then(|| {
            textures.get(
                device,
                TextureDescriptor {
                    label: Some("Opaque reference before ray lighting"),
                    size: frame.size.to_extents(),
                    format: NATIVE_COLOR_FORMAT,
                    usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                    ..descriptor
                },
            )
        });
        out.temporal = Some(History {
            last: Frame { ..frame },
            written: false,
            light,
            guides,
            reference,
            output,
            composite,
            uniforms: default(),
            #[cfg(feature = "dev-tools")]
            probe: probe::Probe::new(frame.display),
        });
        valid = false;
    }
    let h = out.temporal.as_mut().unwrap();
    valid &= h.written;
    h.uniforms.set(ResolveView {
        world_from_clip: frame.clip.inverse(),
        previous_clip_from_world: if valid { h.last.clip } else { frame.clip },
        input_size_jitter: Vec4::from((frame.size.as_vec2(), frame.jitter)),
        output_size_valid_stage: frame
            .display
            .as_vec2()
            .extend(if valid {
                crate::rendering::live_graphics().lighting_stability as f32 * 0.01
            } else {
                0.0
            })
            .extend(frame.stage as u8 as f32),
    });
    h.uniforms.write_buffer(device, queue);
    h.last = frame;
    h.written = false;
}

impl History {
    pub(super) fn continuous(&self, stage: Stage, lens: &Camera) -> bool {
        self.last.stage == stage && lens.continuous(self.last.lens)
    }

    pub(super) fn needs_reconstruction(&self) -> bool {
        self.reference.is_some()
    }

    pub(super) fn save_reference(&self, encoder: &mut CommandEncoder, scene: &Texture) {
        if let Some(reference) = &self.reference {
            encoder.copy_texture_to_texture(
                scene.as_image_copy(),
                reference.texture.as_image_copy(),
                self.last.size.to_extents(),
            );
        }
    }

    pub(super) fn resolve(
        &mut self,
        device: &RenderDevice,
        encoder: &mut CommandEncoder,
        pipeline: &Pipeline,
        index: usize,
        result: &TextureView,
        trace: &TextureView,
        opaque: &TextureView,
        depth: &TextureView,
        normals: &TextureView,
        velocity: Option<&TextureView>,
    ) {
        let base = self.reference.as_ref().map_or(opaque, |t| &t.default_view);
        let group = device.create_bind_group(
            "Hybrid lighting inputs",
            &pipeline.layout,
            &BindGroupEntries::sequential((
                self.uniforms.binding().unwrap(),
                result,
                trace,
                base,
                opaque,
                depth,
                normals,
                velocity.unwrap_or(normals),
                &self.light[index ^ 1].default_view,
                &self.guides[index ^ 1].default_view,
            )),
        );
        let targets = [&self.output, &self.light[index], &self.guides[index]].map(|t| {
            Some(RenderPassColorAttachment {
                view: &t.default_view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Hybrid lighting history resolve"),
            color_attachments: &targets,
            ..default()
        });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        self.written = true;
        #[cfg(feature = "dev-tools")]
        {
            let frame = self.last.frame;
            let stage = self.last.stage;
            let size = self.last.display.to_array();
            let reused = self.uniforms.get().output_size_valid_stage.z > 0.;
            pass.on_submitted_work_done(move || {
                let mut state = super::TRACES.lock().unwrap();
                let t = &mut state.temporal_lighting;
                t.frames += 1;
                t.reprojected_frames += u64::from(reused);
                t.resets += u64::from(!reused);
                // Match asynchronous screenshot completions to the actual
                // extracted frame, even if the simulation was paused.
                if t.recent.len() == 32 {
                    t.recent.pop_front();
                }
                t.recent.push_back(Completion {
                    frame,
                    sequence: t.frames,
                    reused,
                });
                t.stage = stage;
                t.size = size;
            });
            drop(pass);
            if let Some(probe) = &mut self.probe {
                probe.record(device, encoder, frame, result, &self.output.default_view);
            }
        }
    }
}

#[test]
fn camera_cuts_invalidate_display_history_but_ordinary_motion_does_not() {
    let lens = Camera {
        eye: Vec3::ZERO,
        forward: Vec3::NEG_Z,
        scale: Vec2::ONE,
    };
    assert!(
        Camera {
            eye: Vec3::X * 0.2,
            scale: Vec2::splat(1.02),
            ..lens
        }
        .continuous(lens)
    );
    assert!(
        !Camera {
            eye: Vec3::X * 5.,
            ..lens
        }
        .continuous(lens)
    );
    assert!(
        !Camera {
            forward: Vec3::X,
            ..lens
        }
        .continuous(lens)
    );
    assert!(
        !Camera {
            scale: Vec2::splat(2.),
            ..lens
        }
        .continuous(lens)
    );
}
