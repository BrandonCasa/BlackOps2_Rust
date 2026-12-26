use super::super::frame::NativeSceneColor;
use bevy::{
    prelude::*,
    render::{
        render_resource::*,
        renderer::RenderDevice,
        texture::{CachedTexture, TextureCache},
    },
    shader::ShaderDefVal,
};

const NORMAL: TextureFormat = TextureFormat::Rgba16Float;
const ALBEDO: TextureFormat = TextureFormat::Rgba8Unorm;

pub(crate) struct GBuffer {
    pub normal: CachedTexture,
    pub albedo: CachedTexture,
}

impl GBuffer {
    pub fn new(device: &RenderDevice, cache: &mut TextureCache, size: Extent3d) -> Self {
        let mut attachment = |label, format| {
            cache.get(
                device,
                TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    #[cfg(feature = "renzora")]
                    texture_binding_view_dimension: None,
                    view_formats: &[],
                },
            )
        };
        Self {
            normal: attachment("Origins world normal + roughness", NORMAL),
            albedo: attachment("Origins linear diffuse + emission", ALBEDO),
        }
    }
}

impl NativeSceneColor {
    pub(crate) fn material_attachments(
        &self,
        clear: bool,
    ) -> [Option<RenderPassColorAttachment<'_>>; 3] {
        let Some(gbuffer) = &self.gbuffer else {
            return [Some(self.attachment()), None, None];
        };
        let attachment = |view, value: LinearRgba| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: if clear {
                        LoadOp::Clear(value.into())
                    } else {
                        LoadOp::Load
                    },
                    store: StoreOp::Store,
                },
            })
        };
        [
            Some(self.attachment()),
            attachment(&gbuffer.normal.default_view, LinearRgba::NONE),
            attachment(
                &gbuffer.albedo.default_view,
                LinearRgba::new(0.5, 0.5, 0.5, 0.0),
            ),
        ]
    }
}

pub(crate) fn fragment(
    shader: &Handle<Shader>,
    entry: &'static str,
    color: ColorTargetState,
    hybrid: bool,
    write_guides: bool,
) -> FragmentState {
    let mut targets = vec![Some(color)];
    if hybrid {
        targets.extend([NORMAL, ALBEDO].map(|format| {
            Some(ColorTargetState {
                format,
                blend: None,
                write_mask: if write_guides {
                    ColorWrites::ALL
                } else {
                    ColorWrites::empty()
                },
            })
        }));
    }
    FragmentState {
        shader: shader.clone(),
        entry_point: Some(entry.into()),
        targets,
        shader_defs: if hybrid && write_guides {
            vec![ShaderDefVal::Bool("HYBRID".into(), true)]
        } else {
            vec![ShaderDefVal::Bool("PROJECTORS".into(), true)]
        },
        ..default()
    }
}
