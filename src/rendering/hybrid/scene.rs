use std::{ops::Range, sync::Arc};

use bevy::{
    core_pipeline::schedule::camera_driver,
    ecs::entity::EntityHashMap,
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
    materials::{MaterialKey, RECORD_SIZE},
};
use crate::rendering::{
    native::{NativeWorldGeometry, PreparedNativeGeometry},
    native_model::NativeModelMaterial,
    world::{EditedPlacement, NativeCopy, source_frame},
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

// Geometry identity includes the slice: splitting a BSP mesh can leave the
// same first index in a shorter BLAS after an edit.
type MeshId = (AssetId<NativeWorldGeometry>, u32, usize, usize);

#[derive(Component, Clone, Copy)]
pub(in crate::rendering) struct BspRaySurface {
    owner: Entity,
    slot: usize,
}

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
        alpha_cutoff: u8,
        technique: &str,
    ) {
        if index_count > 0 {
            let uvs = packed_model_uvs(
                &source.primary,
                &source.indices,
                vertex_offset,
                first_index,
                index_count,
                technique,
            );
            self.surfaces.push(Surface {
                first_vertex: (vertex_offset / 32) as u32,
                vertex_count,
                first_index,
                index_count,
                material: Some(MaterialKey::Model(material, alpha_cutoff)),
                alpha_test: alpha_cutoff != 0,
                uvs,
            });
        }
    }

    pub(in crate::rendering) fn next_bsp_surface(&self, owner: Entity) -> BspRaySurface {
        BspRaySurface {
            owner,
            slot: self.surfaces.len(),
        }
    }

    pub(in crate::rendering) fn world_surface(
        &mut self,
        primary: &[u8],
        indices: &[u8],
        vertex_offset: u64,
        first_index: u32,
        index_count: u32,
        material: Option<(MaterialKey, u8)>,
    ) {
        if index_count == 0 {
            return;
        }
        // BSP padding breaks wgpu's stride alignment for first_vertex.
        let first_vertex = self.world_positions.len() as u32 / 12;
        let first = first_index as usize * 2;
        let end = first + index_count as usize * 2;
        let textured = material.is_some_and(|(key, _)| !matches!(key, MaterialKey::Water(_)));
        let mut uvs = if textured {
            Vec::with_capacity(index_count as usize / 3 * 4)
        } else {
            Vec::new()
        };
        let mut alpha = [0u8; 4];
        for index in indices[first..end].chunks_exact(2) {
            let vertex = u16::from_le_bytes([index[0], index[1]]) as usize;
            let offset = vertex_offset as usize + vertex * 36;
            self.world_positions
                .extend_from_slice(&primary[offset..offset + 12]);
            if !textured {
                continue;
            }
            let corner = uvs.len() % 4;
            alpha[corner] = primary[offset + 19];
            uvs.push(packed_uv(primary, offset));
            if corner == 2 {
                uvs.push(u32::from_le_bytes(alpha));
            }
        }
        self.surfaces.push(Surface {
            first_vertex,
            vertex_count: index_count,
            first_index,
            index_count,
            material: material.map(|(key, _)| key),
            alpha_test: material.is_some_and(|(_, cutoff)| cutoff != 0),
            uvs,
        });
    }

    pub(in crate::rendering) fn finish(self) -> Option<RayGeometry> {
        (!self.surfaces.is_empty()).then(|| RayGeometry(Arc::new(self)))
    }

    fn id(&self, range: &Range<usize>) -> MeshId {
        (
            self.source,
            self.surfaces[0].first_index,
            range.start,
            range.end,
        )
    }
}

/// A contiguous span of source surfaces sharing a transform. In the unedited
/// case this is the entire mesh. Splitting does not copy positions or UVs.
struct MeshBatch {
    mesh: Arc<Mesh>,
    range: Range<usize>,
}

impl MeshBatch {
    fn surfaces(&self) -> &[Surface] {
        &self.mesh.surfaces[self.range.clone()]
    }

    fn world_positions(&self) -> &[u8] {
        if self.mesh.world_positions.is_empty() {
            return &[];
        }
        let surfaces = self.surfaces();
        let first = surfaces[0].first_vertex;
        let last = &surfaces[surfaces.len() - 1];
        let end = last.first_vertex + last.vertex_count;
        &self.mesh.world_positions[first as usize * 12..end as usize * 12]
    }

    fn mask(&self) -> u8 {
        // Invisible shadow helpers must stay out of reflections.
        if self.surfaces()[0].material.is_none() {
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
        let (vertices, indices) = if self.mesh.world_positions.is_empty() {
            let native = assets.get(self.mesh.source)?;
            (native.primary.clone(), Some(native.indices.clone()))
        } else {
            let positions = device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("Origins BSP triangle positions"),
                contents: self.world_positions(),
                usage: BufferUsages::BLAS_INPUT,
            });
            (positions, None)
        };
        let descriptors: Vec<_> = self
            .surfaces()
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
    // Both layouts store Float16x2 at byte 20.
    u32::from_le_bytes(primary[offset + 20..offset + 24].try_into().unwrap())
}

pub(super) fn packed_model_uvs(
    vertices: &[u8],
    indices: &[u8],
    vertex_offset: u64,
    first_index: u32,
    index_count: u32,
    technique: &str,
) -> Vec<u32> {
    // Flag vertex shaders use alpha for wind displacement, then test only
    // texture opacity. Pinned edges should cast the same shadow as loose ones.
    let wind =
        technique.starts_with("mc_lit_sm_flag_") || technique.starts_with("mlv_lit_sm_flag_");
    let first = first_index as usize * 2;
    let end = first + index_count as usize * 2;
    let mut words = Vec::with_capacity(index_count as usize / 3 * 4);
    for tri in indices[first..end].chunks_exact(6) {
        let mut alpha = [0u8; 4];
        for (i, pair) in tri.chunks_exact(2).enumerate() {
            let vertex = u16::from_le_bytes([pair[0], pair[1]]) as usize;
            let offset = vertex_offset as usize + vertex * 32;
            words.push(packed_uv(vertices, offset));
            alpha[i] = if wind { 255 } else { vertices[offset + 19] };
        }
        words.push(u32::from_le_bytes(alpha));
    }
    words
}

struct BuildInput {
    blas: Blas,
    vertices: Buffer,
    indices: Option<Buffer>,
    descriptors: Vec<BlasTriangleGeometrySizeDescriptor>,
}

impl BuildInput {
    fn entry<'a>(&'a self, mesh: &'a MeshBatch) -> BlasBuildEntry<'a> {
        let start = if self.indices.is_some() {
            0
        } else {
            mesh.surfaces()[0].first_vertex
        };
        let triangles = mesh
            .surfaces()
            .iter()
            .zip(&self.descriptors)
            .map(|(surface, size)| BlasTriangleGeometry {
                size,
                vertex_buffer: &self.vertices,
                first_vertex: surface.first_vertex - start,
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
    edits: usize,
    meshes: HashMap<MeshId, MeshBatch>,
    instances: Vec<(MeshId, [f32; 12])>,
    slots: EntityHashMap<usize>,
    moved: Vec<usize>,
    dirty: bool,
}

fn rows(matrix: Mat4) -> [f32; 12] {
    let matrix = matrix.transpose().to_cols_array();
    std::array::from_fn(|i| matrix[i])
}

fn instance(blas: &Blas, pose: [f32; 12], material: u32, mask: u8) -> TlasInstance {
    // wgpu 31 adds a pipeline intersection group and per-instance flags.
    // Ray queries use the default group for both rigid and skinned geometry.
    TlasInstance::new(
        blas,
        pose,
        material,
        mask,
        #[cfg(feature = "renzora")]
        0,
        #[cfg(feature = "renzora")]
        wgpu::AccelerationStructureInstanceFlags::empty(),
    )
}

struct SurfaceEdit {
    slot: usize,
    pose: Option<[f32; 12]>,
    copy: bool,
}

impl RigidScene {
    // A visible, unedited owner contributes one instance. Any change in
    // membership requires the normal rebuild, including a zero scale.
    fn update_pose(&mut self, owner: Entity, pose: Option<[f32; 12]>) -> bool {
        match (self.slots.get(&owner), pose) {
            (Some(&slot), Some(pose)) => {
                if self.instances[slot].1 != pose {
                    self.instances[slot].1 = pose;
                    self.moved.push(slot);
                }
                true
            }
            (None, None) => true,
            _ => false,
        }
    }

    /// Split only where visible geometry changes. Every entry in meshes
    /// allocates a BLAS, so a hidden range must not create one merely to
    /// reserve its slot. The original streams stay available for unhide.
    fn append(
        &mut self,
        geometry: &RayGeometry,
        transform: Option<[f32; 12]>,
        edits: &mut [SurfaceEdit],
    ) {
        let mut batch = |range: Range<usize>, pose| {
            let Some(rows) = pose else { return };
            if range.is_empty() {
                return;
            }
            let key = geometry.0.id(&range);
            self.meshes.entry(key).or_insert_with(|| MeshBatch {
                mesh: geometry.0.clone(),
                range,
            });
            self.instances.push((key, rows));
        };
        edits.sort_unstable_by_key(|edit| edit.slot);
        let mut start = 0;
        for group in edits.chunk_by(|a, b| a.slot == b.slot) {
            // Hidden copies leave the source untouched and must not break a
            // contiguous source batch into multiple GPU allocations.
            if group.iter().all(|edit| edit.copy && edit.pose.is_none()) {
                continue;
            }
            let slot = group[0].slot;
            batch(start..slot, transform);
            // A copy adds a new instance of the same BLAS. Only an explicit
            // override of the source replaces the original ray instance.
            if group.iter().all(|edit| edit.copy) {
                batch(slot..slot + 1, transform);
            }
            for edit in group {
                batch(slot..slot + 1, edit.pose);
            }
            start = slot + 1;
        }
        batch(start..geometry.0.surfaces.len(), transform);
    }
}

fn extract(
    owners: Extract<Query<(Entity, &RayGeometry, &GlobalTransform, &InheritedVisibility)>>,
    edits: Extract<
        Query<(
            &BspRaySurface,
            Ref<GlobalTransform>,
            Ref<InheritedVisibility>,
            Ref<EditedPlacement>,
            Has<NativeCopy>,
        )>,
    >,
    changed: Extract<
        Query<
            (
                Entity,
                Ref<RayGeometry>,
                Ref<GlobalTransform>,
                Ref<InheritedVisibility>,
            ),
            Or<(
                Changed<RayGeometry>,
                Changed<GlobalTransform>,
                Changed<InheritedVisibility>,
            )>,
        >,
    >,
    mut rigid: ResMut<RigidScene>,
) {
    let frame = source_frame();
    let pose = |transform: &GlobalTransform, visibility: &InheritedVisibility| {
        (visibility.get() && transform.affine().matrix3.determinant() != 0.0)
            .then(|| rows(transform.to_matrix() * frame))
    };
    let owner_count = owners.iter().len();
    let edit_count = edits.iter().len();
    if rigid.owners == owner_count
        && rigid.edits == edit_count
        && !edits.iter().any(|(_, pose, visible, marker, _)| {
            pose.is_changed() || visible.is_changed() || marker.is_added()
        })
        && changed
            .iter()
            .all(|(entity, geometry, transform, visible)| {
                edit_count == 0
                    && !geometry.is_changed()
                    && !transform.is_added()
                    && !visible.is_added()
                    && rigid.update_pose(entity, pose(&transform, &visible))
            })
    {
        return;
    }
    rigid.owners = owner_count;
    rigid.edits = edit_count;
    rigid.slots.clear();
    rigid.moved.clear();
    rigid.meshes.clear();
    rigid.instances.clear();
    let mut overrides = HashMap::<Entity, Vec<SurfaceEdit>>::default();
    for (surface, transform, visibility, _, copy) in &edits {
        // Unlike the parent, a BSP surface's transform already includes the
        // source coordinate frame.
        let pose = (visibility.get() && transform.affine().matrix3.determinant() != 0.0)
            .then(|| rows(transform.to_matrix()));
        overrides
            .entry(surface.owner)
            .or_default()
            .push(SurfaceEdit {
                slot: surface.slot,
                pose,
                copy,
            });
    }
    for (entity, geometry, transform, visibility) in &owners {
        let pose = pose(transform, visibility);
        if edit_count == 0 && pose.is_some() {
            let slot = rigid.instances.len();
            rigid.slots.insert(entity, slot);
        }
        let edits = overrides
            .get_mut(&entity)
            .map(Vec::as_mut_slice)
            .unwrap_or_default();
        rigid.append(geometry, pose, edits);
    }
    rigid.dirty = true;
}

#[derive(Resource, Default)]
pub(in crate::rendering) struct RayScene {
    pub tlas: Option<Tlas>,
    pub materials: Vec<MaterialKey>,
    pub triangles: Option<Buffer>,
    uvs: TriangleUvs,
    meshes: HashMap<MeshId, (Blas, u32)>,
    pub(super) rigid_material_count: usize,
    pub(super) rigid_revision: u32,
    pub(super) animated_revision: Option<u64>,
    instance_count: usize,
    #[cfg(feature = "dev-tools")]
    pub(super) stats: super::SceneStats,
}

#[derive(Default)]
struct TriangleUvs {
    offsets: Vec<u32>,
    words: Vec<[u8; 4]>,
    rigid_words: usize,
    header_words: usize,
    animated_revision: u64,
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
        if self.triangles.is_some() && uvs.animated_revision == animated.uv_revision {
            return;
        }
        uvs.animated_revision = animated.uv_revision;
        uvs.pack_animated(
            animated.instances.iter().map(|instance| &instance.uvs),
            self.rigid_material_count,
        );
        debug_assert_eq!(self.materials.len(), uvs.offsets.len());
        let header = uvs.offsets.len().next_power_of_two();
        let size = ((header + uvs.words.len()) as u64) * 4;
        let recreate = self
            .triangles
            .as_ref()
            .is_none_or(|buffer| buffer.size() < size);
        let limit = super::storage_limit(&device.limits());
        if size > limit {
            warn_once!("Ray triangle data exceeds the GPU storage binding limit");
            self.triangles = None;
            return;
        }
        if recreate {
            self.triangles = Some(device.create_buffer(&BufferDescriptor {
                label: Some("Origins ray hit UVs"),
                size: size.next_power_of_two().min(limit & !3),
                usage: BufferUsages::COPY_DST | BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
        }
        let buffer = self.triangles.as_ref().expect("allocated triangle UVs");
        let (first, start) = if recreate || header != uvs.header_words {
            (0, 0)
        } else {
            (self.rigid_material_count, uvs.rigid_words)
        };
        if first < uvs.offsets.len() {
            let offsets: Vec<_> = uvs.offsets[first..]
                .iter()
                .map(|&word| (header as u32 + word).to_le_bytes())
                .collect();
            queue.write_buffer(buffer, first as u64 * 4, offsets.as_flattened());
        }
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
        let limits = context.render_device().limits();
        let previous_count = self.meshes.len();
        self.meshes.retain(|id, _| rigid.meshes.contains_key(id));
        let mut pending = Vec::new();
        for (id, mesh) in &rigid.meshes {
            if self.meshes.contains_key(id) {
                continue;
            }
            if mesh.world_positions().len() as u64 > limits.max_buffer_size
                || mesh.surfaces().len() > limits.max_blas_geometry_count as usize
                || mesh
                    .surfaces()
                    .iter()
                    .map(|s| u64::from(s.index_count / 3))
                    .sum::<u64>()
                    > u64::from(limits.max_blas_primitive_count)
            {
                warn_once!("Rigid geometry exceeds the GPU BLAS limits");
                self.tlas = None;
                return false;
            }
            if let Some(input) = mesh.prepare(context.render_device(), assets) {
                pending.push((*id, mesh, input));
            }
        }
        let topology_changed = self.meshes.len() != previous_count || !pending.is_empty();
        if !pending.is_empty() {
            let entries: Vec<_> = pending
                .iter()
                .map(|(_, mesh, input)| input.entry(mesh))
                .collect();
            context
                .command_encoder()
                .build_acceleration_structures(&entries, []);
            for (id, _, input) in pending {
                self.meshes.insert(id, (input.blas, 0));
            }
        }
        // Multi-frame uploads can leave the TLAS incomplete.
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
        self.animated_revision = None;
        for (id, (_, offset)) in &mut self.meshes {
            *offset = self.materials.len() as u32;
            for surface in rigid.meshes[id].surfaces() {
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
        rigid.moved.clear();
        return;
    }
    let scene = &mut *scene;
    let count = rigid.instances.len() + animated.instances.len();
    let limits = context.render_device().limits();
    if count > limits.max_tlas_instance_count as usize {
        warn_once!("Ray instance count exceeds the GPU TLAS limit");
        scene.tlas = None;
        rigid.moved.clear();
        return;
    }
    #[cfg(feature = "dev-tools")]
    {
        scene.stats.camera_only_models = animated.viewmodels;
        scene.stats.hidden_models = animated.hidden;
        scene.stats.pending_models = animated.pending();
    }
    if !rigid.dirty
        && rigid.moved.is_empty()
        && !animated.changed
        && count == scene.instance_count
        && scene.tlas.is_some()
    {
        return;
    }
    if count == 0 {
        scene.materials.truncate(scene.rigid_material_count);
        scene.animated_revision = None;
        scene.tlas = None;
        scene.instance_count = 0;
        rigid.dirty = false;
        return;
    }
    let refresh_materials = scene.animated_revision != Some(animated.material_revision);
    let material_count = if refresh_materials {
        scene.rigid_material_count
            + animated
                .instances
                .iter()
                .map(|i| i.materials.len())
                .sum::<usize>()
    } else {
        scene.materials.len()
    };
    if material_count >= 1 << 24
        || material_count as u64 * RECORD_SIZE > super::storage_limit(&limits)
    {
        warn_once!("Ray material table exceeds GPU addressing limits");
        scene.tlas = None;
        rigid.moved.clear();
        return;
    }
    let recreate = scene
        .tlas
        .as_ref()
        .is_none_or(|tlas| tlas.get().len() < count);
    if recreate {
        // wgpu visits every slot on each build, including unused capacity.
        // Leave room for spawning actors without padding whole maps to 16K.
        let capacity = count
            .next_power_of_two()
            .min(count.saturating_add(512))
            .min(limits.max_tlas_instance_count as usize) as u32;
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
            tlas[i] = Some(instance(
                blas,
                *transform,
                *material,
                rigid.meshes[id].mask(),
            ));
        }
        rigid.dirty = false;
    } else {
        for &slot in &rigid.moved {
            tlas[slot]
                .as_mut()
                .expect("visible rigid instance")
                .transform = rigid.instances[slot].1;
        }
    }
    rigid.moved.clear();
    let mut offset = scene.rigid_material_count as u32;
    if refresh_materials {
        scene.materials.truncate(scene.rigid_material_count);
        scene.animated_revision = Some(animated.material_revision);
    }
    for (i, model) in animated.instances.iter().enumerate() {
        if refresh_materials {
            scene.materials.extend_from_slice(&model.materials);
        }
        tlas[rigid.instances.len() + i] =
            Some(instance(&model.blas, rows(model.transform), offset, 1));
        offset += model.materials.len() as u32;
    }
    debug_assert_eq!(scene.materials.len(), offset as usize);
    if !recreate && scene.instance_count > count {
        tlas[count..scene.instance_count].fill(None);
    }
    scene.instance_count = count;
    #[cfg(feature = "dev-tools")]
    {
        scene.stats = super::SceneStats {
            tlas_instances: count,
            unique_blas: rigid.meshes.len() + animated.blas_count(),
            rigid_instances: rigid.instances.len(),
            model_instances: animated.instances.len(),
            skinned_instances: animated.skinned_count,
            edited_surfaces: rigid.edits,
            materials: scene.materials.len(),
            builds: scene.stats.builds + 1,
            ..scene.stats
        };
    }
    context
        .command_encoder()
        .build_acceleration_structures([], [&*tlas]);
    scene.upload_triangles(context.render_device(), &queue, &animated);
    if recreate && !rigid.instances.is_empty() {
        let mut unique = 0u64;
        let mut cutout = 0u64;
        let mut shadow_only = 0u64;
        for mesh in rigid.meshes.values() {
            for surface in mesh.surfaces() {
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
            .flat_map(|(id, _)| rigid.meshes[id].surfaces())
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
    fn shared_actor_lods_keep_one_uv_payload_and_distinct_material_addresses() {
        let mut uvs = TriangleUvs::default();
        uvs.append(&[1; 4]);
        uvs.rigid_words = uvs.words.len();
        let a: Arc<[Vec<u32>]> = Arc::from([vec![2; 8], vec![3; 4]]);
        let b: Arc<[Vec<u32>]> = Arc::from([vec![4; 4]]);
        uvs.pack_animated([&a, &b, &a].into_iter(), 1);
        assert_eq!(uvs.offsets, [0, 4, 12, 16, 4, 12]);
        assert_eq!(uvs.words.len(), 20);

        uvs.pack_animated([&b].into_iter(), 1);
        assert_eq!(uvs.offsets, [0, 4]);
        assert_eq!(uvs.words.len(), 8);
        assert_eq!(uvs.words[0], 1u32.to_le_bytes());
        assert_eq!(uvs.words[4], 4u32.to_le_bytes());
    }

    #[test]
    fn flag_wind_weights_do_not_punch_holes_in_ray_coverage() {
        let mut vertices = [0u8; 96];
        for (i, alpha) in [0, 127, 255].into_iter().enumerate() {
            vertices[i * 32 + 19] = alpha;
            vertices[i * 32 + 20] = i as u8;
        }
        let pack = |technique| packed_model_uvs(&vertices, &[2, 0, 0, 0, 1, 0], 0, 0, 3, technique);
        assert_eq!(pack("mc_lit_sm_t0c0n0s0_47jq982j"), [2, 0, 1, 0x007f00ff]);
        for family in [
            "mc_lit_sm_flag_t0c0n0s0_wee47w07",
            "mlv_lit_sm_flag_t0c0n0s0_3q9852e4",
        ] {
            assert_eq!(pack(family), [2, 0, 1, 0x00ffffff]);
        }
    }

    fn source(slot: usize, pose: Option<[f32; 12]>) -> SurfaceEdit {
        SurfaceEdit {
            slot,
            pose,
            copy: false,
        }
    }

    #[test]
    fn rigid_motion_retains_geometry_and_requires_a_rebuild_for_visibility_changes() {
        let mut scene = RigidScene::default();
        let mut mesh = Mesh::new(default());
        mesh.world_surface(&[0; 108], &[0, 0, 1, 0, 2, 0], 0, 0, 3, None);
        let geometry = mesh.finish().unwrap();
        let entity = Entity::PLACEHOLDER;
        let initial = rows(source_frame());
        let moved = rows(Mat4::from_translation(Vec3::Y) * source_frame());
        assert!(scene.update_pose(entity, None));
        assert!(!scene.update_pose(entity, Some(initial)));
        scene.append(&geometry, Some(initial), &mut []);
        scene.slots.insert(entity, 0);
        let id = scene.instances[0].0;
        assert!(scene.update_pose(entity, Some(initial)));
        assert!(scene.moved.is_empty());
        assert!(scene.update_pose(entity, Some(moved)));
        assert_eq!(scene.instances, [(id, moved)]);
        assert_eq!(scene.moved, [0]);
        assert!(!scene.update_pose(entity, None));
    }

    #[test]
    fn bsp_edits_split_only_the_selected_instances_and_reuse_their_geometry() {
        let mut mesh = Mesh::new(default());
        let mut primary = vec![0; 5 * 108];
        let indices = [0u8, 0, 1, 0, 2, 0].repeat(5);
        for i in 0..5 {
            primary[i * 108] = i as u8;
            mesh.world_surface(
                &primary,
                &indices,
                (i * 108) as u64,
                (i * 3) as u32,
                3,
                None,
            );
        }
        let geometry = mesh.finish().unwrap();
        let original = rows(source_frame());
        let moved = rows(Mat4::from_translation(Vec3::X) * source_frame());
        let mut clean = RigidScene::default();
        clean.append(&geometry, Some(original), &mut []);
        assert_eq!(clean.instances.len(), 1);
        let mut edited = RigidScene::default();
        edited.append(
            &geometry,
            Some(original),
            &mut [source(2, None), source(0, Some(moved))],
        );
        assert_eq!(edited.meshes.len(), 3);
        assert!(!edited.meshes.contains_key(&clean.instances[0].0));
        let spans: Vec<_> = edited
            .instances
            .iter()
            .map(|(id, pose)| (edited.meshes[id].range.clone(), *pose))
            .collect();
        assert_eq!(spans, [(0..1, moved), (1..2, original), (3..5, original)]);
        for batch in edited.meshes.values() {
            assert!(Arc::ptr_eq(&batch.mesh, &geometry.0));
            assert_eq!(batch.world_positions().len(), batch.range.len() * 36);
            assert_eq!(batch.world_positions()[0], batch.range.start as u8);
        }
        let mut revealed = RigidScene::default();
        revealed.append(
            &geometry,
            Some(original),
            &mut [source(0, Some(original)), source(2, Some(moved))],
        );
        assert_eq!(revealed.instances.len(), 4);
        assert_eq!(revealed.meshes.len(), 4);
        let hidden = geometry.0.id(&(2..3));
        assert!(!edited.meshes.contains_key(&hidden));
        assert!(revealed.meshes.contains_key(&hidden));
        assert!(
            edited
                .meshes
                .keys()
                .all(|key| revealed.meshes.contains_key(key))
        );
    }

    #[test]
    fn hidden_bsp_group_allocates_only_for_visible_copies_and_can_be_restored() {
        let mut mesh = Mesh::new(default());
        let mut hidden = Vec::new();
        for slot in 0..128 {
            mesh.world_surface(&[0; 108], &[0, 0, 1, 0, 2, 0], 0, 0, 3, None);
            hidden.push(source(slot, None));
        }
        let geometry = mesh.finish().unwrap();
        let original = rows(source_frame());
        let moved = rows(Mat4::from_translation(Vec3::Y) * source_frame());
        let mut scene = RigidScene::default();
        scene.append(&geometry, Some(original), &mut hidden);
        assert!(scene.meshes.is_empty());
        assert!(scene.instances.is_empty());

        hidden.push(SurfaceEdit {
            slot: 37,
            pose: Some(moved),
            copy: true,
        });
        scene.append(&geometry, Some(original), &mut hidden);
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(scene.instances, [(geometry.0.id(&(37..38)), moved)]);

        // Restore all sources and hide the copy. The original geometry
        // should again occupy one contiguous batch.
        let mut restored = RigidScene::default();
        restored.append(
            &geometry,
            Some(original),
            &mut [SurfaceEdit {
                slot: 37,
                pose: None,
                copy: true,
            }],
        );
        assert_eq!(restored.meshes.len(), 1);
        assert_eq!(restored.instances, [(geometry.0.id(&(0..128)), original)]);
    }

    #[test]
    fn bsp_copies_share_a_single_blas_and_hide_independently_of_the_source() {
        let mut mesh = Mesh::new(default());
        mesh.world_surface(&[0; 108], &[0, 0, 1, 0, 2, 0], 0, 0, 3, None);
        let geometry = mesh.finish().unwrap();
        let original = rows(source_frame());
        let moved = rows(Mat4::from_translation(Vec3::X) * source_frame());
        let copy = |pose| SurfaceEdit {
            slot: 0,
            pose,
            copy: true,
        };
        let mut scene = RigidScene::default();
        scene.append(
            &geometry,
            Some(original),
            &mut [copy(Some(moved)), copy(None)],
        );
        assert_eq!(scene.meshes.len(), 1);
        let key = scene.instances[0].0;
        assert_eq!(scene.instances, [(key, original), (key, moved)]);

        let mut scene = RigidScene::default();
        scene.append(
            &geometry,
            Some(original),
            &mut [copy(Some(moved)), source(0, None)],
        );
        assert_eq!(scene.instances, [(key, moved)]);
    }
}
