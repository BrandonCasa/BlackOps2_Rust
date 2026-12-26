//! Bindings shared by map-local BSP and model programs.
use bevy::{
    mesh::VertexBufferLayout,
    prelude::*,
    render::render_resource::{
        binding_types::{sampler, texture_2d, texture_cube, uniform_buffer},
        *,
    },
};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
pub(super) struct Program {
    pub layout: Layout,
    pub textures: Vec<String>,
    pub constants: Vec<Vec<Constant>>,
}

#[derive(Deserialize)]
pub(super) struct Constant {
    pub name: String,
    pub offset: usize,
    pub width: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub(super) struct Layout {
    pub uv: u8,
    pub transforms: u8,
    pub vertex_lit: bool,
    pub grid: bool,
    pub lighting: bool,
    pub depth: bool,
    pub script: bool,
    pub matrices: bool,
    pub animated: bool,
    pub probe: bool,
    #[serde(skip)]
    pub textures: u8,
}

impl Layout {
    pub fn stride(self) -> Option<u64> {
        (self.uv != 0).then_some((u64::from(self.uv) + u64::from(self.transforms)) * 4)
    }

    pub fn auxiliary(self) -> Option<VertexBufferLayout> {
        let stride = self.stride()?;
        let mut attributes = vec![VertexAttribute {
            format: if self.uv == 1 {
                VertexFormat::Float16x2
            } else {
                VertexFormat::Float16x4
            },
            offset: 0,
            shader_location: 6,
        }];
        if self.uv == 3 {
            attributes.push(VertexAttribute {
                format: VertexFormat::Float16x2,
                offset: 8,
                shader_location: 7,
            });
        }
        for index in 0..self.transforms {
            attributes.push(VertexAttribute {
                format: VertexFormat::Unorm8x4,
                offset: (u64::from(self.uv) + u64::from(index)) * 4,
                shader_location: 8 + u32::from(index),
            });
        }
        Some(VertexBufferLayout {
            array_stride: stride,
            step_mode: VertexStepMode::Vertex,
            attributes,
        })
    }

    pub fn descriptor(self) -> &'static BindGroupLayoutDescriptor {
        // Only the image count and optional final cube change group 2.
        static LAYOUTS: [OnceLock<BindGroupLayoutDescriptor>; 22] = [const { OnceLock::new() }; 22];
        let index = usize::from(self.textures) * 2 + usize::from(self.probe);
        LAYOUTS[index].get_or_init(|| {
            let mut entries = Vec::new();
            let filterable = TextureSampleType::Float { filterable: true };
            let textures = u32::from(self.textures);
            for i in 0..textures + u32::from(self.probe) {
                let image = if i == textures {
                    texture_cube(filterable)
                } else {
                    texture_2d(filterable)
                };
                entries.push(image.build(i * 2, ShaderStages::FRAGMENT));
                entries.push(
                    sampler(SamplerBindingType::Filtering).build(i * 2 + 1, ShaderStages::FRAGMENT),
                );
            }
            entries
                .push(uniform_buffer::<Constants>(false).build(24, ShaderStages::VERTEX_FRAGMENT));
            BindGroupLayoutDescriptor::new("map source material", &entries)
        })
    }
}

#[derive(Clone, Copy, Default, ShaderType)]
pub(super) struct Constants {
    pub values: [Vec4; 32],
    pub alpha_test: Vec4,
}

#[derive(Clone)]
pub struct MapMaterial {
    pub(super) layout: Layout,
    pub(super) shader: Handle<Shader>,
    pub(super) textures: Vec<(Handle<Image>, SamplerDescriptor<'static>)>,
    pub(super) constants: Constants,
}

impl MapMaterial {
    pub(super) fn bindings<const N: usize>(
        &self,
    ) -> [Option<(u32, &Handle<Image>, &SamplerDescriptor<'static>)>; N] {
        std::array::from_fn(|index| {
            self.textures
                .get(index)
                .map(|(image, sampler)| (index as u32 * 2, image, sampler))
        })
    }
}
