//! CPU triangles for editor picking and authored mesh colliders. Rendering
//! continues to use the native packed geometry and draw ranges.
use super::{
    models::{NativeModelsRoot, StaticModelInstance},
    native::{NativeWorldGeometry, NativeWorldSurface},
    native_water::NativeWaterSurface,
    world::{NativeWorldRoot, source_frame},
};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
};

#[derive(Resource, Default)]
pub(crate) struct PickingGeometry(HashMap<AssetId<NativeWorldGeometry>, NativeWorldGeometry>);

impl PickingGeometry {
    /// Share the packed streams until the requested meshes have been decoded.
    /// Neither the vertex bytes nor the indices are copied here.
    pub(crate) fn capture(&mut self, geometries: &Assets<NativeWorldGeometry>) {
        self.0.retain(|id, _| geometries.contains(*id));
        for (id, geometry) in geometries.iter() {
            if !geometry.primary.is_empty() {
                self.0.insert(
                    id,
                    NativeWorldGeometry {
                        primary: geometry.primary.clone(),
                        indices: geometry.indices.clone(),
                        vertex_stride: geometry.vertex_stride,
                        auxiliary: Vec::new(),
                    },
                );
            }
        }
    }

    /// Once every proxy has a CPU mesh, the catalog owns those handles
    /// through individual edits and undo. Drop our temporary stream references.
    pub(crate) fn release(&mut self) {
        self.0.clear();
    }
}

/// Native extraction takes the streams out of Assets after the first frame.
/// Retain shared references to the two streams needed by the editor only.
pub(crate) fn retain_geometry(
    worlds: Query<Ref<NativeWorldRoot>>,
    models: Query<Ref<NativeModelsRoot>>,
    geometries: Res<Assets<NativeWorldGeometry>>,
    mut cache: ResMut<PickingGeometry>,
) {
    if worlds.is_empty() && models.is_empty() {
        if !cache.0.is_empty() {
            cache.release();
        }
        return;
    }
    if !worlds.iter().any(|root| root.is_added()) && !models.iter().any(|root| root.is_added()) {
        return;
    }
    cache.capture(&geometries);
}

/// The caller can share this mesh between all placements of a model.
pub(crate) fn mesh_for_model(instance: &StaticModelInstance, geometry: &PickingGeometry) -> Mesh {
    let (id, surfaces) = instance.picking_surfaces();
    triangles(&geometry.0[&id], surfaces, Vec3::ZERO)
}

/// BSP vertices are absolute source positions. Recenter at the editor's pivot
/// before converting from source inches to metres.
pub(crate) fn mesh_for_world(
    surface: Option<&NativeWorldSurface>,
    water: Option<&NativeWaterSurface>,
    bounds: &Aabb,
    geometry: &PickingGeometry,
) -> Mesh {
    let (id, range) = match (surface, water) {
        (Some(s), None) => (
            s.geometry.id(),
            (s.primary_byte_offset, s.first_index, s.index_count),
        ),
        (None, Some(s)) => (
            s.geometry.id(),
            (s.primary_byte_offset, s.first_index, s.index_count),
        ),
        _ => unreachable!("Each BSP draw belongs to exactly one material pass"),
    };
    triangles(&geometry.0[&id], [range], bounds.center.into())
}

fn triangles(
    geometry: &NativeWorldGeometry,
    ranges: impl IntoIterator<Item = (u64, u32, u32)>,
    pivot: Vec3,
) -> Mesh {
    let frame = source_frame();
    let mut positions = Vec::<[f32; 3]>::new();
    let mut indices = Vec::new();
    let mut remap = HashMap::new();
    for (base, first, count) in ranges {
        let start = first as usize * 2;
        let end = start + count as usize * 2;
        for pair in geometry.indices[start..end].chunks_exact(2) {
            // Both vertex formats start with three floats. Indices are local
            // to each material surface and BSP vertices can follow padding.
            let index = u16::from_le_bytes([pair[0], pair[1]]) as usize;
            let offset = base as usize + index * geometry.vertex_stride as usize;
            let mapped = remap.entry(offset).or_insert_with(|| {
                let point = Vec3::from_array(std::array::from_fn(|axis| {
                    let byte = offset + axis * 4;
                    f32::from_le_bytes(geometry.primary[byte..byte + 4].try_into().unwrap())
                }));
                let id = positions.len() as u32;
                positions.push(frame.transform_vector3(point - pivot).to_array());
                id
            });
            indices.push(*mapped);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(stride: usize, padding: usize) -> NativeWorldGeometry {
        let mut vertices = vec![0; padding];
        for point in [
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
            Vec3::Z,
            Vec3::ONE,
            Vec3::NEG_X,
        ] {
            vertices.extend(point.to_array().into_iter().flat_map(f32::to_le_bytes));
            vertices.resize(vertices.len() + stride - 12, 0);
        }
        let indices = [0u16, 1, 2, 2, 1, 0, 0, 1, 2]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        NativeWorldGeometry {
            primary: vertices.into(),
            indices: indices.into(),
            auxiliary: Vec::new(),
            vertex_stride: stride as u64,
        }
    }

    #[test]
    fn model_draws_keep_surface_local_indices_and_never_upload_a_second_mesh() {
        let mesh = triangles(&geometry(32, 0), [(0, 0, 6), (96, 6, 3)], Vec3::ZERO);
        assert_eq!(mesh.asset_usage, RenderAssetUsages::MAIN_WORLD);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        assert_eq!(positions.len(), 6);
        assert_eq!(positions[3], [0., crate::assets::SOURCE_UNIT_METERS, 0.]);
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        assert_eq!(indices, [0, 1, 2, 2, 1, 0, 3, 4, 5]);
    }

    #[test]
    fn releasing_the_staging_cache_keeps_only_the_decoded_pick_mesh() {
        let id = AssetId::default();
        let source = geometry(32, 0);
        let weak = std::sync::Arc::downgrade(&source.primary);
        let mut staging = PickingGeometry::default();
        staging.0.insert(id, source);
        let mesh = triangles(&staging.0[&id], [(0, 0, 3)], Vec3::ZERO);
        staging.release();
        assert!(weak.upgrade().is_none());
        assert_eq!(mesh.count_vertices(), 3);
    }

    #[test]
    fn bsp_vertices_use_the_padded_byte_offset_and_editor_pivot() {
        let mesh = triangles(&geometry(36, 8), [(8, 3, 3)], Vec3::Y);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let inch = crate::assets::SOURCE_UNIT_METERS;
        assert_eq!(positions, &[[0., 0., 0.], [inch, 0., inch], [0., 0., inch]]);
    }
}
