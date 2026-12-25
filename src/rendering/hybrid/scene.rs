//! Offscreen ray geometry follows the gameplay owner, independent of the
//! camera's BSP visibility, draw slots, and raster LOD selection.
use std::sync::Arc;

use bevy::{
    core_pipeline::schedule::camera_driver,
    platform::collections::HashMap,
    prelude::*,
    render::{
        Extract, ExtractSchedule,
        render_asset::RenderAssets,
        render_resource::*,
        renderer::{RenderContext, RenderDevice, RenderGraph, RenderQueue},
    },
};

use super::{
    animation::{self, AnimatedBlas},
    materials::MaterialKey,
};
use crate::rendering::{
    native::{NativeWorldGeometry, PreparedNativeGeometry},
    native_model::NativeModelMaterial,
    world::source_frame,
};

pub(super) fn install(render: &mut SubApp) {
    render
        .init_resource::<RigidScene>()
        .init_resource::<RayScene>()
        .add_systems(ExtractSchedule, extract.run_if(super::enabled))
        .add_systems(
            RenderGraph,
            build
                .after(animation::build)
                .before(camera_driver)
                .run_if(super::enabled),
        );
}

/// A static model has a single mesh shared across all its placements and
/// reflection probes. Each separately moving brush owns a disjoint subset
/// of the world's index stream, identified by its first index.
type MeshId = (AssetId<NativeWorldGeometry>, u32);

#[derive(Component, Clone)]
pub(in crate::rendering) struct RayGeometry(Arc<Mesh>);

pub(in crate::rendering) struct Mesh {
    source: AssetId<NativeWorldGeometry>,
    surfaces: Vec<Surface>,
    world_positions: Vec<u8>,
}

struct Surface {
    first_vertex: u32,
    vertex_count: u32,
    first_index: u32,
    index_count: u32,
    material: Option<MaterialKey>,
    alpha_test: bool,
    uvs: Vec<u32>,
}

impl Mesh {
    pub(in crate::rendering) fn new(source: AssetId<NativeWorldGeometry>) -> Self {
        Self {
            source,
            surfaces: Vec::new(),
            world_positions: Vec::new(),
        }
    }

    pub(in crate::rendering) fn model_surface(
        &mut self,
        source: &NativeWorldGeometry,
        vertex_offset: u64,
        vertex_count: u32,
        first_index: u32,
        index_count: u32,
        material: AssetId<NativeModelMaterial>,
        alpha_test: bool,
    ) {
        if index_count > 0 {
            let uvs = packed_model_uvs(
                &source.primary,
                &source.indices,
                vertex_offset,
                first_index,
                index_count,
            );
            self.surfaces.push(Surface {
                first_vertex: (vertex_offset / 32) as u32,
                vertex_count,
                first_index,
                index_count,
                material: Some(MaterialKey::Model(material)),
                alpha_test,
                uvs,
            });
        }
    }

    pub(in crate::rendering) fn world_surface(
        &mut self,
        primary: &[u8],
        indices: &[u8],
        vertex_offset: u64,
        first_index: u32,
        index_count: u32,
        material: Option<(MaterialKey, bool)>,
    ) {
        if index_count == 0 {
            return;
        }
        // World surfaces share large vertex ranges with byte padding between
        // blocks. first_vertex in wgpu is a multiple of stride, so copy only
        // referenced XYZs once, in native triangle order, without quantizing.
        let first_vertex = self.world_positions.len() as u32 / 12;
        let first = first_index as usize * 2;
        let end = first + index_count as usize * 2;
        let mut uvs = Vec::with_capacity(index_count as usize);
        for index in indices[first..end].chunks_exact(2) {
            let vertex = u16::from_le_bytes([index[0], index[1]]) as usize;
            let offset = vertex_offset as usize + vertex * 36;
            self.world_positions
                .extend_from_slice(&primary[offset..offset + 12]);
            uvs.push(packed_uv(primary, offset));
        }
        self.surfaces.push(Surface {
            first_vertex,
            vertex_count: index_count,
            first_index,
            index_count,
            material: material.map(|(key, _)| key),
            alpha_test: material.is_some_and(|(_, alpha_test)| alpha_test),
            uvs,
        });
    }

    pub(in crate::rendering) fn finish(self) -> Option<RayGeometry> {
        (!self.surfaces.is_empty()).then(|| RayGeometry(Arc::new(self)))
    }

    fn id(&self) -> MeshId {
        (self.source, self.surfaces[0].first_index)
    }

    fn mask(&self) -> u8 {
        // Invisible BSP shadow helpers block light but cannot appear in
        // reflections. The query's mask selects the relevant instances.
        if self.surfaces[0].material.is_none() {
            2
        } else {
            1
        }
    }

    fn prepare(
        &self,
        device: &RenderDevice,
        assets: &RenderAssets<PreparedNativeGeometry>,
    ) -> Option<BuildInput> {
        let (vertices, indices) = if self.world_positions.is_empty() {
            let native = assets.get(self.source)?;
            (native.primary.clone(), Some(native.indices.clone()))
        } else {
            let positions = device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("Origins BSP triangle positions"),
                contents: &self.world_positions,
                usage: BufferUsages::BLAS_INPUT,
            });
            (positions, None)
        };
        let descriptors: Vec<_> = self
            .surfaces
            .iter()
            .map(|surface| BlasTriangleGeometrySizeDescriptor {
                vertex_format: VertexFormat::Float32x3,
                vertex_count: surface.vertex_count,
                index_format: indices.as_ref().map(|_| IndexFormat::Uint16),
                index_count: indices.as_ref().map(|_| surface.index_count),
                flags: if surface.alpha_test {
                    AccelerationStructureGeometryFlags::empty()
                } else {
                    AccelerationStructureGeometryFlags::OPAQUE
                },
            })
            .collect();
        let blas = device.wgpu_device().create_blas(
            &CreateBlasDescriptor {
                label: Some("Origins rigid geometry"),
                flags: AccelerationStructureFlags::PREFER_FAST_TRACE
                    | AccelerationStructureFlags::ALLOW_RAY_HIT_VERTEX_RETURN,
                update_mode: AccelerationStructureUpdateMode::Build,
            },
            BlasGeometrySizeDescriptors::Triangles {
                descriptors: descriptors.clone(),
            },
        );
        Some(BuildInput {
            blas,
            vertices,
            indices,
            descriptors,
        })
    }
}

fn packed_uv(primary: &[u8], offset: usize) -> u32 {
    // Both native vertex layouts store Float16x2 at byte 20.
    u32::from_le_bytes(primary[offset + 20..offset + 24].try_into().unwrap())
}

pub(super) fn packed_model_uvs(
    vertices: &[u8],
    indices: &[u8],
    vertex_offset: u64,
    first_index: u32,
    index_count: u32,
) -> Vec<u32> {
    let first = first_index as usize * 2;
    let end = first + index_count as usize * 2;
    indices[first..end]
        .chunks_exact(2)
        .map(|pair| {
            let vertex = u16::from_le_bytes([pair[0], pair[1]]) as usize;
            packed_uv(vertices, vertex_offset as usize + vertex * 32)
        })
        .collect()
}

struct BuildInput {
    blas: Blas,
    vertices: Buffer,
    indices: Option<Buffer>,
    descriptors: Vec<BlasTriangleGeometrySizeDescriptor>,
}

impl BuildInput {
    fn entry<'a>(&'a self, mesh: &'a Mesh) -> BlasBuildEntry<'a> {
        let triangles = mesh
            .surfaces
            .iter()
            .zip(&self.descriptors)
            .map(|(surface, size)| BlasTriangleGeometry {
                size,
                vertex_buffer: &self.vertices,
                first_vertex: surface.first_vertex,
                vertex_stride: if self.indices.is_some() { 32 } else { 12 },
                index_buffer: self.indices.as_deref(),
                first_index: self.indices.as_ref().map(|_| surface.first_index),
                transform_buffer: None,
                transform_buffer_offset: None,
            })
            .collect();
        BlasBuildEntry {
            blas: &self.blas,
            geometry: BlasGeometries::TriangleGeometries(triangles),
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct RigidScene {
    owners: usize,
    meshes: HashMap<MeshId, Arc<Mesh>>,
    instances: Vec<(MeshId, [f32; 12])>,
    dirty: bool,
}

fn rows(matrix: Mat4) -> [f32; 12] {
    let matrix = matrix.transpose().to_cols_array();
    std::array::from_fn(|i| matrix[i])
}

fn extract(
    owners: Extract<Query<(&RayGeometry, &GlobalTransform, &InheritedVisibility)>>,
    changed: Extract<
        Query<
            (),
            (
                With<RayGeometry>,
                Or<(
                    Changed<RayGeometry>,
                    Changed<GlobalTransform>,
                    Changed<InheritedVisibility>,
                )>,
            ),
        >,
    >,
    mut rigid: ResMut<RigidScene>,
) {
    if rigid.owners == owners.iter().len() && changed.is_empty() {
        return;
    }
    rigid.owners = owners.iter().len();
    rigid.meshes.clear();
    rigid.instances.clear();
    let frame = source_frame();
    for (geometry, transform, visibility) in &owners {
        let key = geometry.0.id();
        rigid
            .meshes
            .entry(key)
            .or_insert_with(|| geometry.0.clone());
        if visibility.get() && transform.affine().matrix3.determinant() != 0.0 {
            rigid
                .instances
                .push((key, rows(transform.to_matrix() * frame)));
        }
    }
    rigid.dirty = true;
}

#[derive(Resource, Default)]
pub(in crate::rendering) struct RayScene {
    pub tlas: Option<Tlas>,
    /// Indexed by instance_custom_data + geometry_index in the ray query.
    pub materials: Vec<MaterialKey>,
    pub triangles: Option<Buffer>,
    uvs: TriangleUvs,
    meshes: HashMap<MeshId, (Blas, u32)>,
    pub(super) rigid_material_count: usize,
    pub(super) rigid_revision: u32,
    instance_count: usize,
}

/// Geometry offsets form a small table at the start of the binding. Each
/// triangle contributes three native packed half2 UVs, in BLAS index order.
/// Poses do not affect UVs. Only upload the animated suffix on LOD changes.
#[derive(Default)]
struct TriangleUvs {
    offsets: Vec<u32>,
    words: Vec<[u8; 4]>,
    rigid_words: usize,
    header_words: usize,
    lods: Vec<Arc<[Vec<u32>]>>,
}

impl TriangleUvs {
    fn append(&mut self, uvs: &[u32]) {
        self.offsets.push(self.words.len() as u32);
        self.words.extend(uvs.iter().copied().map(u32::to_le_bytes));
    }

    fn pack_animated<'a>(
        &mut self,
        lods: impl Iterator<Item = &'a Arc<[Vec<u32>]>>,
        rigid_materials: usize,
    ) {
        self.words.truncate(self.rigid_words);
        self.offsets.truncate(rigid_materials);
        self.lods.clear();
        // Identical enemy models share their UV stream even with different
        // bone poses, materials, and model-to-world transforms.
        let mut ranges = HashMap::new();
        for lod in lods {
            let key = Arc::as_ptr(lod);
            if let Some(&start) = ranges.get(&key) {
                self.offsets.extend_from_within(start..start + lod.len());
            } else {
                ranges.insert(key, self.offsets.len());
                for surface in lod.iter() {
                    self.append(surface);
                }
            }
            self.lods.push(lod.clone());
        }
    }
}

impl RayScene {
    fn upload_triangles(
        &mut self,
        device: &RenderDevice,
        queue: &RenderQueue,
        animated: &AnimatedBlas,
    ) {
        let uvs = &mut self.uvs;
        if self.triangles.is_some()
            && uvs.lods.len() == animated.instances.len()
            && uvs
                .lods
                .iter()
                .zip(&animated.instances)
                .all(|(old, (_, _, _, lod))| Arc::ptr_eq(old, lod))
        {
            return;
        }
        uvs.pack_animated(
            animated.instances.iter().map(|(_, _, materials, lod)| {
                debug_assert_eq!(materials.len(), lod.len());
                lod
            }),
            self.rigid_material_count,
        );
        debug_assert_eq!(self.materials.len(), uvs.offsets.len());
        let header = uvs.offsets.len().next_power_of_two();
        let size = ((header + uvs.words.len()) as u64) * 4;
        let recreate = self
            .triangles
            .as_ref()
            .is_none_or(|buffer| buffer.size() < size);
        if recreate {
            self.triangles = Some(device.create_buffer(&BufferDescriptor {
                label: Some("Origins ray hit UVs"),
                size: size.next_power_of_two(),
                usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
        }
        let buffer = self.triangles.as_ref().expect("allocated triangle UVs");
        let offsets: Vec<_> = uvs
            .offsets
            .iter()
            .map(|&word| (header as u32 + word).to_le_bytes())
            .collect();
        queue.write_buffer(buffer, 0, offsets.as_flattened());
        let start = if recreate || header != uvs.header_words {
            0
        } else {
            uvs.rigid_words
        };
        uvs.header_words = header;
        if start < uvs.words.len() {
            queue.write_buffer(
                buffer,
                (header + start) as u64 * 4,
                uvs.words[start..].as_flattened(),
            );
        }
    }

    fn prepare_rigid(
        &mut self,
        context: &mut RenderContext,
        assets: &RenderAssets<PreparedNativeGeometry>,
        rigid: &RigidScene,
    ) -> bool {
        let previous_count = self.meshes.len();
        self.meshes.retain(|id, _| rigid.meshes.contains_key(id));
        let mut pending = Vec::new();
        for (id, mesh) in &rigid.meshes {
            if !self.meshes.contains_key(id)
                && let Some(input) = mesh.prepare(context.render_device(), assets)
            {
                pending.push((mesh, input));
            }
        }
        let topology_changed = self.meshes.len() != previous_count || !pending.is_empty();
        if !pending.is_empty() {
            let entries: Vec<_> = pending
                .iter()
                .map(|(mesh, input)| input.entry(mesh))
                .collect();
            context
                .command_encoder()
                .build_acceleration_structures(&entries, []);
            for (mesh, input) in pending {
                self.meshes.insert(mesh.id(), (input.blas, 0));
            }
        }
        // Render assets may be uploaded over multiple frames. Do not expose a
        // partial TLAS while waiting for the remaining native model buffers.
        if self.meshes.len() != rigid.meshes.len() {
            self.tlas = None;
            self.triangles = None;
            return false;
        }
        if !topology_changed && self.triangles.is_some() {
            return true;
        }
        self.triangles = None;
        self.uvs = TriangleUvs::default();
        self.materials.clear();
        for (id, (_, offset)) in &mut self.meshes {
            *offset = self.materials.len() as u32;
            for surface in &rigid.meshes[id].surfaces {
                if let Some(material) = surface.material {
                    self.materials.push(material);
                    self.uvs.append(&surface.uvs);
                }
            }
        }
        self.uvs.rigid_words = self.uvs.words.len();
        self.rigid_material_count = self.materials.len();
        self.rigid_revision = self.rigid_revision.wrapping_add(1);
        true
    }
}

pub(super) fn build(
    mut context: RenderContext,
    queue: Res<RenderQueue>,
    assets: Res<RenderAssets<PreparedNativeGeometry>>,
    mut rigid: ResMut<RigidScene>,
    animated: Res<AnimatedBlas>,
    mut scene: ResMut<RayScene>,
) {
    if rigid.dirty && !scene.prepare_rigid(&mut context, &assets, &rigid) {
        return;
    }
    let scene = &mut *scene;
    let count = rigid.instances.len() + animated.instances.len();
    if !rigid.dirty && !animated.changed && count == scene.instance_count {
        return;
    }
    scene.materials.truncate(scene.rigid_material_count);
    if count == 0 {
        scene.tlas = None;
        scene.instance_count = 0;
        rigid.dirty = false;
        return;
    }
    let recreate = scene
        .tlas
        .as_ref()
        .is_none_or(|tlas| tlas.get().len() < count);
    if recreate {
        let capacity = count.next_power_of_two() as u32;
        scene.tlas = Some(context.render_device().wgpu_device().create_tlas(
            &CreateTlasDescriptor {
                label: Some("Origins scene"),
                max_instances: capacity,
                flags: AccelerationStructureFlags::PREFER_FAST_TRACE
                    | AccelerationStructureFlags::ALLOW_RAY_HIT_VERTEX_RETURN,
                update_mode: AccelerationStructureUpdateMode::Build,
            },
        ));
    }
    let tlas = scene.tlas.as_mut().expect("allocated ray scene");
    if rigid.dirty || recreate {
        for (i, (id, transform)) in rigid.instances.iter().enumerate() {
            let (blas, material) = &scene.meshes[id];
            tlas[i] = Some(TlasInstance::new(
                blas,
                *transform,
                *material,
                rigid.meshes[id].mask(),
            ));
        }
        rigid.dirty = false;
    }
    for (i, (blas, transform, materials, _)) in animated.instances.iter().enumerate() {
        let offset = scene.materials.len() as u32;
        scene.materials.extend_from_slice(materials);
        tlas[rigid.instances.len() + i] =
            Some(TlasInstance::new(blas, rows(*transform), offset, 1));
    }
    if !recreate && scene.instance_count > count {
        tlas[count..scene.instance_count].fill(None);
    }
    scene.instance_count = count;
    context
        .command_encoder()
        .build_acceleration_structures([], [&*tlas]);
    scene.upload_triangles(context.render_device(), &queue, &animated);
    if recreate && !rigid.instances.is_empty() {
        let mut unique = 0u64;
        let mut cutout = 0u64;
        let mut shadow_only = 0u64;
        for mesh in rigid.meshes.values() {
            for surface in &mesh.surfaces {
                let triangles = u64::from(surface.index_count / 3);
                unique += triangles;
                if surface.alpha_test {
                    cutout += triangles;
                }
                if surface.material.is_none() {
                    shadow_only += triangles;
                }
            }
        }
        let instanced: u64 = rigid
            .instances
            .iter()
            .flat_map(|(id, _)| &rigid.meshes[id].surfaces)
            .map(|surface| u64::from(surface.index_count / 3))
            .sum();
        info!(
            static_blas = scene.meshes.len(),
            static_instances = rigid.instances.len(),
            unique_static_triangles = unique,
            instanced_static_triangles = instanced,
            unique_cutout_triangles = cutout,
            shadow_only_triangles = shadow_only,
            animated_instances = animated.instances.len(),
            uv_buffer_bytes = scene.triangles.as_ref().map_or(0, |buffer| buffer.size()),
            "Origins Vulkan ray scene"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_instance_even_offscreen_and_track_motion_hides_and_despawns() {
        use bevy::render::MainWorld;
        let mut mesh = Mesh::new(AssetId::default());
        mesh.world_surface(&[0; 108], &[0, 0, 1, 0, 2, 0], 0, 0, 3, None);
        assert_eq!(mesh.mask(), 2);
        let mesh = mesh.finish().unwrap();
        let mut main = MainWorld::default();
        // No camera or ViewVisibility: ray visibility belongs to the owner.
        let a = main
            .spawn((
                mesh.clone(),
                GlobalTransform::IDENTITY,
                InheritedVisibility::VISIBLE,
            ))
            .id();
        let b = main
            .spawn((
                mesh,
                GlobalTransform::IDENTITY,
                InheritedVisibility::VISIBLE,
            ))
            .id();
        let mut world = World::new();
        world.insert_resource(main);
        world.init_resource::<RigidScene>();
        let mut schedule = Schedule::default();
        schedule.add_systems(extract);
        schedule.run(&mut world);
        assert_eq!(world.resource::<RigidScene>().meshes.len(), 1);
        assert_eq!(world.resource::<RigidScene>().instances.len(), 2);
        world.resource_mut::<RigidScene>().dirty = false;
        schedule.run(&mut world);
        assert!(!world.resource::<RigidScene>().dirty);
        let translation = Vec3::new(11., -12., 3.);
        {
            let mut main = world.resource_mut::<MainWorld>();
            main.entity_mut(a).insert(InheritedVisibility::HIDDEN);
            main.entity_mut(b)
                .insert(GlobalTransform::from_translation(translation));
        }
        schedule.run(&mut world);
        let rigid = world.resource::<RigidScene>();
        assert!(rigid.dirty);
        assert_eq!(rigid.instances.len(), 1);
        assert_eq!(
            rigid.instances[0].1,
            rows(Mat4::from_translation(translation) * source_frame())
        );
        world.resource_mut::<MainWorld>().entity_mut(b).despawn();
        schedule.run(&mut world);
        assert!(world.resource::<RigidScene>().instances.is_empty());
    }

    #[test]
    fn animated_uvs_share_streams_and_replace_old_lods_after_static_prefix() {
        let mut packed = TriangleUvs::default();
        packed.append(&[1, 2, 3]);
        packed.rigid_words = packed.words.len();
        let a: Arc<[Vec<u32>]> = Arc::new([vec![4, 5, 6], vec![7, 8, 9]]);
        let b: Arc<[Vec<u32>]> = Arc::new([vec![10, 11, 12]]);
        packed.pack_animated([&a, &b, &a].into_iter(), 1);
        assert_eq!(packed.offsets, [0, 3, 6, 9, 3, 6]);
        assert_eq!(packed.words.len(), 12);
        packed.pack_animated([&b].into_iter(), 1);
        assert_eq!(packed.offsets, [0, 3]);
        assert_eq!(packed.words, [1u32, 2, 3, 10, 11, 12].map(u32::to_le_bytes));
    }

    #[test]
    fn tlas_rows_match_native_draw_children_after_owner_moves() {
        let source = Vec3::new(49.0, 62.0, -34.0);
        for owner in [
            Mat4::IDENTITY,
            Mat4::from_scale_rotation_translation(
                Vec3::splat(1.75),
                Quat::from_rotation_y(1.2),
                Vec3::new(-3., 11., 29.),
            ),
        ] {
            let packed = rows(owner * source_frame());
            let result = Vec3::from_array(std::array::from_fn(|i| {
                Vec4::from_slice(&packed[i * 4..i * 4 + 4]).dot(source.extend(1.))
            }));
            let expected = owner.transform_point3(
                Vec3::new(source.x, source.z, -source.y) * crate::assets::SOURCE_UNIT_METERS,
            );
            assert!(result.abs_diff_eq(expected, 1e-5));
        }
    }

    #[test]
    fn padded_bsp_ranges_keep_index_order_and_distinct_materials() {
        let mut mesh = Mesh::new(AssetId::default());
        let mut primary = vec![0; 16 + 36 * 4];
        for i in 0..4 {
            let offset = 16 + i * 36;
            primary[offset..offset + 4].copy_from_slice(&(i as f32).to_le_bytes());
        }
        let indices: Vec<u8> = [7u16, 3, 2, 0, 1, 2, 3]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        let solid = MaterialKey::World(AssetId::default());
        let water = MaterialKey::Water(AssetId::default());
        mesh.world_surface(&primary, &indices, 16, 1, 3, Some((solid, true)));
        mesh.world_surface(&primary, &indices, 16, 4, 3, Some((water, false)));
        let xs: Vec<f32> = mesh
            .world_positions
            .chunks_exact(12)
            .map(|p| f32::from_le_bytes(p[..4].try_into().unwrap()))
            .collect();
        assert_eq!(xs, [3., 2., 0., 1., 2., 3.]);
        assert_eq!(mesh.surfaces[1].first_vertex, 3);
        assert_eq!(mesh.surfaces[0].material, Some(solid));
        assert_eq!(mesh.surfaces[1].material, Some(water));
        assert!(mesh.surfaces[0].alpha_test);
        assert!(!mesh.surfaces[1].alpha_test);
        assert_eq!(mesh.mask(), 1);
    }
}
