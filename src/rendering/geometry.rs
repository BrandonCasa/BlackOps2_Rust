//! The map, sky and model exporters all use surface-local, little-endian
//! Uint16 triangle lists. Validate the same spans the GPU will draw.
use super::native::NativeWorldGeometry;
use crate::origins::read_bytes;
use std::path::Path;

impl NativeWorldGeometry {
    pub(super) fn packed(root: &Path, vertices: &str, indices: &str) -> Result<Self, String> {
        let primary = read_bytes(&root.join(vertices))?;
        let indices = read_bytes(&root.join(indices))?;
        if primary.is_empty()
            || !primary.len().is_multiple_of(32)
            || indices.is_empty()
            || !indices.len().is_multiple_of(2)
        {
            return Err(format!("Incomplete PACKED32 geometry for {vertices}"));
        }
        Ok(Self {
            primary: primary.into(),
            auxiliary: Vec::new(),
            indices: indices.into(),
            vertex_stride: 32,
        })
    }
}

/// Resolve surface-local indices to buffer byte offsets in a validated draw.
/// The base includes BSP padding or the start of a model slice.
pub(crate) fn triangle_offsets(
    indices: &[u8],
    first: usize,
    count: usize,
    base: usize,
    stride: usize,
) -> impl ExactSizeIterator<Item = [usize; 3]> + '_ {
    let entries = &indices.as_chunks::<2>().0[first..first + count];
    entries.as_chunks::<3>().0.iter().map(move |triangle| {
        triangle.map(|entry| base + usize::from(u16::from_le_bytes(entry)) * stride)
    })
}

/// One past the highest referenced vertex, or zero for an empty draw.
/// A maximum lets the compiler vectorize the scan on valid exports.
pub(super) fn vertex_reach(indices: &[u8], first: u32, count: u32) -> Option<u32> {
    let end = first.checked_add(count.checked_mul(3)?)?;
    let triangles = indices
        .as_chunks::<2>()
        .0
        .get(first as usize..end as usize)?;
    let max = triangles.iter().map(|&i| u16::from_le_bytes(i)).max();
    Some(max.map_or(0, |i| u32::from(i) + 1))
}

pub(super) fn packed_surface(
    vertices: &[u8],
    indices: &[u8],
    offset: u64,
    vertices_in_surface: u32,
    first: u32,
    count: u32,
) -> bool {
    offset.is_multiple_of(32)
        && offset.saturating_add(u64::from(vertices_in_surface) * 32) <= vertices.len() as u64
        && vertex_reach(indices, first, count).is_some_and(|reach| reach <= vertices_in_surface)
}

#[test]
fn packed_surfaces_cannot_address_another_surface_or_wrap_the_draw_range() {
    let vertices = [0; 6 * 32];
    let indices = [0, 0, 1, 0, 2, 0, 2, 0, 0, 0, 1, 0];
    assert_eq!(vertex_reach(&indices, 6, 0), Some(0));
    assert_eq!(vertex_reach(&[255; 6], 0, 1), Some(65536));
    assert_eq!(vertex_reach(&[255; 5], 0, 1), None);
    let valid = |offset, size, first, count| {
        packed_surface(&vertices, &indices, offset, size, first, count)
    };
    assert!(valid(0, 3, 0, 2));
    assert!(valid(96, 3, 3, 1));
    assert!(!valid(96, 2, 3, 1));
    assert!(!valid(96, 4, 3, 1));
    assert!(!valid(0, 3, 4, 1));
    assert!(!valid(1, 3, 0, 2));
    assert!(!valid(u64::MAX - 31, 3, 0, 2));
    assert!(!valid(0, 3, u32::MAX - 2, 1));
    assert!(!valid(0, 3, 0, u32::MAX / 3 + 1));
}

#[test]
fn triangle_offsets_start_at_the_surface_even_when_the_first_index_is_unaligned() {
    let indices = [255, 255, 0, 1, 0, 0, 1, 0, 2, 0, 0, 0, 5, 0];
    for (padding, stride) in [(8, 36), (32, 32)] {
        assert_eq!(
            triangle_offsets(&indices, 1, 6, padding, stride).collect::<Vec<_>>(),
            [
                [padding + 256 * stride, padding, padding + stride],
                [padding + 2 * stride, padding, padding + 5 * stride],
            ]
        );
    }
}
