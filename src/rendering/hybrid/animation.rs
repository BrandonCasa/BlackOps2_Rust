//! Native character and script-model geometry for secondary rays. Raster and
//! ray tracing consume the same compact PACKED32 output of the skinning pass.
use super::materials::MaterialKey;
use crate::rendering::{
    animated_models::{AnimatedDraws, AnimatedModel, ModelLod, ModelSurface},
    native::NativeWorldPass,
    native_model::NativeModelMaterial,
    skinning::{self, PreparedAnimatedModel, PreparedSkin, SkinLod},
};
use bevy::{
    core_pipeline::schedule::camera_driver,
    platform::collections::HashMap,
    prelude::*,
    render::{
        Extract, ExtractSchedule, RenderApp,
        render_asset::RenderAssets,
        render_resource::*,
        renderer::{RenderContext, RenderGraph},
        sync_world::RenderEntity,
    },
};
use std::sync::Arc;

pub(super) struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<AnimatedBlas>()
            .add_systems(ExtractSchedule, extract.run_if(super::enabled))
            .add_systems(
                RenderGraph,
                build
                    .after(skinning::skin)
                    .before(camera_driver)
                    .run_if(super::enabled),
            );
    }
}

struct Part {
    surface: usize,
    first_index: u32,
    size: BlasTriangleGeometrySizeDescriptor,
}

impl Part {
    fn first_vertex(&self, lod: &SkinLod) -> u32 {
        // The skin pass compacts one LOD, including its non-opaque surfaces.
        // The source asset byte offset is therefore wrong for this buffer.
        (lod.surface_offsets[self.surface] / 32) as u32
    }
}

fn participates(model: &AnimatedModel, file: &str) -> bool {
    let definition = &model.materials[file];
    definition.has_camera_pass() && definition.world_pass() != NativeWorldPass::Translucent
}

/// UVs remain unchanged by skinning. Expand just the PACKED32 half2 field in
/// triangle order while the source bytes are available, once per shared LOD.
pub(in crate::rendering) fn lod_uvs(model: &AnimatedModel, lod: &ModelLod) -> Arc<[Vec<u32>]> {
    lod.surfaces
        .iter()
        .filter(|surface| {
            surface.tri_count != 0
                && surface.vertex_count != 0
                && participates(model, &surface.material_file)
        })
        .map(|surface| triangle_uvs(&model.vertices, &model.indices, surface))
        .collect()
}

fn triangle_uvs(vertices: &[u8], indices: &[u8], surface: &ModelSurface) -> Vec<u32> {
    super::scene::packed_model_uvs(
        vertices,
        indices,
        surface.vertex_byte_offset,
        surface.first_index,
        surface.tri_count * 3,
    )
}

/// Owned by the native draws, so a model/LOD/probe replacement also replaces
/// the geometry-to-material mapping. Geometry indices are dense even when some
/// source surfaces (e.g. additive effects) do not intersect opaque rays.
pub(in crate::rendering) struct SkinGeometry {
    rigid: bool,
    parts: Vec<Part>,
    materials: Arc<[MaterialKey]>,
}

impl SkinGeometry {
    pub(in crate::rendering) fn new(
        model: &AnimatedModel,
        lod: usize,
        rigid: bool,
        material: impl Fn(&str) -> (AssetId<NativeModelMaterial>, bool),
    ) -> Option<Arc<Self>> {
        if !super::enabled() {
            return None;
        }
        Self::from_lod(&model.definition.lods[lod], rigid, |file| {
            participates(model, file).then(|| material(file))
        })
    }

    fn from_lod(
        lod: &ModelLod,
        rigid: bool,
        material: impl Fn(&str) -> Option<(AssetId<NativeModelMaterial>, bool)>,
    ) -> Option<Arc<Self>> {
        let mut parts = Vec::new();
        let mut materials = Vec::new();
        for (surface, source) in lod.surfaces.iter().enumerate() {
            if source.tri_count == 0 || source.vertex_count == 0 {
                continue;
            }
            let Some((material, alpha_test)) = material(&source.material_file) else {
                continue;
            };
            parts.push(Part {
                surface,
                first_index: source.first_index,
                size: BlasTriangleGeometrySizeDescriptor {
                    vertex_format: VertexFormat::Float32x3,
                    vertex_count: source.vertex_count,
                    index_format: Some(IndexFormat::Uint16),
                    index_count: Some(source.tri_count * 3),
                    flags: if alpha_test {
                        AccelerationStructureGeometryFlags::empty()
                    } else {
                        AccelerationStructureGeometryFlags::OPAQUE
                    },
                },
            });
            materials.push(MaterialKey::Model(material));
        }
        (!parts.is_empty()).then(|| {
            Arc::new(Self {
                rigid,
                parts,
                materials: materials.into(),
            })
        })
    }
}

struct Instance {
    entity: Entity,
    model: AssetId<AnimatedModel>,
    lod: usize,
    transform: Mat4,
    geometry: Arc<SkinGeometry>,
}

struct CachedPose {
    blas: Blas,
    revision: Option<u32>,
    used: bool,
}

#[derive(Resource, Default)]
pub(super) struct AnimatedBlas {
    inputs: Vec<Instance>,
    poses: HashMap<(BufferId, usize), CachedPose>,
    pub(super) instances: Vec<(Blas, Mat4, Arc<[MaterialKey]>, Arc<[Vec<u32>]>)>,
    pub(super) changed: bool,
}

fn extract(
    mut scene: ResMut<AnimatedBlas>,
    draws: Extract<Query<(RenderEntity, &AnimatedDraws, &InheritedVisibility)>>,
    surfaces: Extract<Query<(&GlobalTransform, &InheritedVisibility)>>,
) {
    scene.inputs.clear();
    for (entity, draw, visible) in &draws {
        if !visible.get() {
            continue;
        }
        // All surfaces are children of the same mesh with the same source-axis
        // transform. Read its absolute placement, independent of camera lists.
        let Some(geometry) = &draw.ray_geometry else {
            continue;
        };
        let Some((transform, visibility)) =
            draw.surfaces.first().and_then(|&e| surfaces.get(e).ok())
        else {
            continue;
        };
        // Attachments can be hidden with zero scale without hiding the rig.
        if !visibility.get() || transform.affine().matrix3.determinant() == 0.0 {
            continue;
        }
        scene.inputs.push(Instance {
            entity: entity.into(),
            model: draw.model,
            lod: draw.lod,
            transform: transform.to_matrix(),
            geometry: geometry.clone(),
        });
    }
}

pub(super) fn build(
    mut context: RenderContext,
    mut scene: ResMut<AnimatedBlas>,
    models: Res<RenderAssets<PreparedAnimatedModel>>,
    skins: Query<&PreparedSkin>,
) {
    let AnimatedBlas {
        inputs,
        poses,
        instances,
        changed,
    } = &mut *scene;
    *changed = false;
    let mut count = 0;
    let mut pending = Vec::new();
    for input in inputs.iter() {
        let (Some(model), Ok(skin)) = (models.get(input.model), skins.get(input.entity)) else {
            continue;
        };
        if !skin.ready || !skin.matches(model, input.lod) {
            continue;
        }
        let geometry = &input.geometry;
        // Rigid GLBs have identity palettes. Share a single BLAS across every
        // placement, even while the objects move or use different probes.
        let (key, revision, preference) = if geometry.rigid {
            (
                model.vertices.id(),
                0,
                AccelerationStructureFlags::PREFER_FAST_TRACE,
            )
        } else {
            (
                skin.vertices.id(),
                skin.pose_revision,
                AccelerationStructureFlags::PREFER_FAST_BUILD,
            )
        };
        let pose = poses.entry((key, input.lod)).or_insert_with(|| CachedPose {
            blas: context.render_device().wgpu_device().create_blas(
                &CreateBlasDescriptor {
                    label: Some("Origins native model BLAS"),
                    flags: preference | AccelerationStructureFlags::ALLOW_RAY_HIT_VERTEX_RETURN,
                    // wgpu 30 only supports full builds. Unchanged poses are
                    // reused without submitting another build.
                    update_mode: AccelerationStructureUpdateMode::Build,
                },
                BlasGeometrySizeDescriptors::Triangles {
                    descriptors: geometry.parts.iter().map(|p| p.size.clone()).collect(),
                },
            ),
            revision: None,
            used: false,
        });
        pose.used = true;
        if pose.revision != Some(revision) {
            pending.push((count, input, model, skin));
            pose.revision = Some(revision);
        }
        let uvs = &model.ray_uvs[input.lod];
        debug_assert_eq!(uvs.len(), geometry.materials.len());
        if let Some((blas, transform, materials, previous_uvs)) = instances.get_mut(count) {
            if *blas != pose.blas {
                *blas = pose.blas.clone();
                *changed = true;
            }
            if *transform != input.transform {
                *transform = input.transform;
                *changed = true;
            }
            if !Arc::ptr_eq(materials, &geometry.materials) {
                *materials = geometry.materials.clone();
                *changed = true;
            }
            if !Arc::ptr_eq(previous_uvs, uvs) {
                *previous_uvs = uvs.clone();
                *changed = true;
            }
        } else {
            instances.push((
                pose.blas.clone(),
                input.transform,
                geometry.materials.clone(),
                uvs.clone(),
            ));
            *changed = true;
        }
        count += 1;
    }
    *changed |= instances.len() != count || !pending.is_empty();
    instances.truncate(count);
    poses.retain(|_, pose| std::mem::take(&mut pose.used));
    if pending.is_empty() {
        return;
    }
    let builds: Vec<_> = pending
        .into_iter()
        .map(|(index, input, model, skin)| {
            let lod = &model.lods[input.lod];
            let triangles = input
                .geometry
                .parts
                .iter()
                .map(|part| BlasTriangleGeometry {
                    size: &part.size,
                    vertex_buffer: &skin.vertices,
                    first_vertex: part.first_vertex(lod),
                    vertex_stride: 32,
                    index_buffer: Some(&model.indices),
                    first_index: Some(part.first_index),
                    transform_buffer: None,
                    transform_buffer_offset: None,
                })
                .collect();
            BlasBuildEntry {
                blas: &instances[index].0,
                geometry: BlasGeometries::TriangleGeometries(triangles),
            }
        })
        .collect();
    context
        .command_encoder()
        .build_acceleration_structures(&builds, []);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::animated_models::RigidList;

    fn surface(file: &str, first: u32, vertices: u32, triangles: u32) -> ModelSurface {
        ModelSurface {
            // Deliberately not the compact pose offset.
            vertex_byte_offset: u64::from(100 + first) * 32,
            first_index: first,
            vertex_count: vertices,
            tri_count: triangles,
            material: file.into(),
            material_file: file.into(),
            material_draw_surf: 0,
            rigid_lists: vec![RigidList {
                bone_offset: 0,
                vert_count: vertices,
            }],
            blend_vertex_counts: [0; 4],
            blend_byte_offset: 0,
            blend_byte_length: 0,
            tension_byte_length: 0,
        }
    }

    #[test]
    fn omitted_draw_keeps_compact_pose_offsets_and_dense_hit_materials() {
        let source = ModelLod {
            dist: 600.,
            surfaces: vec![
                surface("body", 6, 3, 1),
                surface("glow", 9, 4, 2),
                surface("helmet", 15, 5, 3),
            ],
        };
        let pose = skinning::skin_lod(&source);
        let assets = Assets::<NativeModelMaterial>::default();
        let body = assets.reserve_handle();
        let helmet = assets.reserve_handle();
        let geometry = SkinGeometry::from_lod(&source, false, |file| match file {
            "body" => Some((body.id(), false)),
            "helmet" => Some((helmet.id(), true)),
            _ => None,
        })
        .unwrap();
        assert_eq!(geometry.parts.len(), 2);
        assert_eq!(
            &*geometry.materials,
            &[
                MaterialKey::Model(body.id()),
                MaterialKey::Model(helmet.id())
            ]
        );
        assert_eq!(
            geometry.parts[0].size.flags,
            AccelerationStructureGeometryFlags::OPAQUE
        );
        let part = &geometry.parts[1];
        assert!(part.size.flags.is_empty());
        assert_eq!(part.first_vertex(&pose), 7);
        assert_eq!(part.first_index, 15);
        assert_eq!(part.size.vertex_count, 5);
        assert_eq!(part.size.index_count, Some(9));
        assert_eq!(part.size.index_format, Some(IndexFormat::Uint16));
        assert_eq!(
            part.first_vertex(&pose) + part.size.vertex_count,
            pose.vertex_count
        );
    }

    #[test]
    fn empty_and_non_intersecting_draws_never_allocate_a_blas() {
        let source = ModelLod {
            dist: 100.,
            surfaces: vec![surface("empty", 0, 3, 0), surface("translucent", 0, 4, 2)],
        };
        let geometry = SkinGeometry::from_lod(&source, true, |file| {
            (file == "empty").then(|| (AssetId::default(), false))
        });
        assert!(geometry.is_none());
    }

    #[test]
    fn uvs_follow_local_triangle_indices_at_unaligned_source_index_offset() {
        let source = surface("body", 3, 4, 2);
        let base = source.vertex_byte_offset as usize;
        let mut vertices = vec![0_u8; base + 4 * 32];
        let uv = [0_u32, 0x3c00, 0x3c00_0000, 0x3c00_3c00];
        for (vertex, word) in uv.iter().enumerate() {
            let offset = base + vertex * 32 + 20;
            vertices[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
        }
        let indices: Vec<_> = [9_u16, 9, 9, 2, 0, 1, 3, 2, 1]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(
            triangle_uvs(&vertices, &indices, &source),
            [uv[2], uv[0], uv[1], uv[3], uv[2], uv[1]]
        );
    }
}
