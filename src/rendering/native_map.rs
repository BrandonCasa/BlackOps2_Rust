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

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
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
    #[serde(default)]
    pub material_cube: bool,
    #[serde(skip)]
    pub textures: u8,
    #[serde(skip)]
    legacy_basis: bool,
}

impl Layout {
    pub fn bind_layers(&mut self, family: &str) {
        let Some(layers) = family.strip_prefix("lit_sm_") else {
            return;
        };
        // The first normal map uses the primary tangent frame, even when
        // it belongs to a blend layer. Only later normals store a transform.
        let normals = layers
            .split('_')
            .filter(|layer| layer.contains('n'))
            .count();
        self.legacy_basis = self.transforms > 0 && usize::from(self.transforms) == normals;
        if self.legacy_basis {
            self.transforms -= 1;
        }
    }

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
        if self.legacy_basis {
            // Older exported shaders declare an unused trailing input. Feed
            // it an alias so those exports work without reading the next vertex.
            attributes.push(VertexAttribute {
                format: VertexFormat::Unorm8x4,
                offset: 0,
                shader_location: 8 + u32::from(self.transforms),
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
        // A material cube already occupies the final texture slot. A probe is appended.
        let planar = self.textures - u8::from(self.material_cube);
        let cube = self.probe || self.material_cube;
        let index = usize::from(planar) * 2 + usize::from(cube);
        LAYOUTS[index].get_or_init(|| {
            let mut entries = Vec::new();
            let filterable = TextureSampleType::Float { filterable: true };
            let textures = u32::from(planar);
            for i in 0..textures + u32::from(cube) {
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
    pub(super) resolved_slot: Option<usize>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_material_cube_uses_the_probe_layout_without_an_extra_image() {
        let material = Layout {
            textures: 4,
            material_cube: true,
            ..default()
        };
        let probe = Layout {
            textures: 3,
            probe: true,
            ..default()
        };
        let planar = Layout {
            textures: 4,
            ..default()
        };
        let entries = &material.descriptor().entries;
        assert_eq!(entries, &probe.descriptor().entries);
        assert_eq!(entries.len(), 9);
        assert_eq!(entries[6].binding, 6);
        assert!(matches!(
            entries[6].ty,
            BindingType::Texture {
                view_dimension: TextureViewDimension::Cube,
                ..
            }
        ));
        assert!(matches!(
            planar.descriptor().entries[6].ty,
            BindingType::Texture {
                view_dimension: TextureViewDimension::D2,
                ..
            }
        ));
    }

    #[test]
    fn map_sampler_slots_remain_aligned_with_their_image() {
        let mut images = Assets::<Image>::default();
        let handles = [images.add(Image::default()), images.add(Image::default())];
        let map = MapMaterial {
            layout: default(),
            shader: default(),
            textures: handles.iter().map(|h| (h.clone(), default())).collect(),
            constants: default(),
            resolved_slot: None,
        };
        let slots = map.bindings::<3>();
        for (i, expected) in handles.iter().enumerate() {
            let (binding, image, _) = slots[i].unwrap();
            assert_eq!(binding, (2 * i) as u32);
            assert_eq!(image, expected);
        }
        assert!(slots[2].is_none());
    }

    #[test]
    fn first_normal_uses_the_primary_frame_even_on_a_blend_layer() {
        for (family, uv, exported, stride, legacy) in [
            ("lit_sm_r0c0_b1c1n1", 1, 1, 4, true),
            ("lit_sm_r0c0_b1c1n1", 1, 0, 4, false),
            ("lit_sm_r0c0x0_b1c1n1s1_b2c2n2s2", 2, 2, 12, true),
            ("lit_sm_r0c0x0_b1c1n1s1_b2c2n2s2", 2, 1, 12, false),
            ("lit_sm_r0c0n0x0_b1c1n1s1v1_a2c2_m3c3", 3, 1, 16, false),
        ] {
            let mut layout = Layout {
                uv,
                transforms: exported,
                ..default()
            };
            layout.bind_layers(family);
            let buffer = layout.auxiliary().unwrap();
            assert_eq!(buffer.array_stride, stride);
            assert_eq!(layout.legacy_basis, legacy);
            let mut bases = buffer.attributes.iter().filter(|a| a.shader_location >= 8);
            for i in 0..exported {
                let attribute = bases.next().unwrap();
                assert_eq!(attribute.shader_location, 8 + u32::from(i));
                let offset = if i < layout.transforms {
                    4 * u64::from(uv + i)
                } else {
                    0
                };
                assert_eq!(attribute.offset, offset);
                assert!(offset + attribute.format.size() <= stride);
            }
            assert!(bases.next().is_none());
        }
    }
}
