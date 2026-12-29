//! The common packed vertex prefix used by the original surface streams.
//! The three-component position still occupies a padded 16-byte slot.
use VertexFormat::*;
use bevy::{
    mesh::VertexBufferLayout,
    render::render_resource::{VertexAttribute, VertexFormat, VertexStepMode},
};

pub(super) const POSITION: VertexAttribute = attribute(0, 0, Float32x4);
pub(super) const POSITION3: VertexAttribute = attribute(0, 0, Float32x3);
pub(super) const COLOR: VertexAttribute = attribute(1, 16, Unorm8x4);
pub(super) const UV: VertexAttribute = attribute(2, 20, Float16x2);
pub(super) const NORMAL: VertexAttribute = attribute(3, 24, Unorm10_10_10_2);
pub(super) const TANGENT: VertexAttribute = attribute(4, 28, Unorm10_10_10_2);

pub(super) const fn attribute(
    shader_location: u32,
    offset: u64,
    format: VertexFormat,
) -> VertexAttribute {
    VertexAttribute {
        shader_location,
        offset,
        format,
    }
}

pub(super) fn buffer(array_stride: u64, attributes: Vec<VertexAttribute>) -> VertexBufferLayout {
    VertexBufferLayout {
        array_stride,
        step_mode: VertexStepMode::Vertex,
        attributes,
    }
}
