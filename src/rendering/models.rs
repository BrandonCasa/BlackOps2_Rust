use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

use bevy::{camera::primitives::Aabb, prelude::*};
use serde::Deserialize;

use super::{
    material::MaterialDefinition,
    native::{NativeWorldGeometry, NativeWorldPass, NativeWorldState},
    native_model::{ModelVertexLighting, NativeModelMaterial, NativeModelSurface},
    world::{EditedPlacement, WorldSurfaceLighting, source_frame},
};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReflectionProbe {
    pub origin: [f32; 3],
    pub probe_volumes: Vec<[[f32; 4]; 6]>,
    pub reflection_image: String,
    #[serde(rename = "lightingSH")]
    pub lighting_sh: [f32; 12],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StaticModelDefinition {
    model_vertex_lighting_file: String,
    static_models: Vec<Placement>,
    model_geometry: BTreeMap<String, ModelDefinition>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Placement {
    origin: SourcePosition,
    axis: [[f32; 3]; 3],
    scale: f32,
    model: String,
    colors_index: u16,
    visibility: u8,
    reflection_probe_index: u8,
    primary_light_index: u8,
    cull_dist: f32,
    vertex_lighting: [VertexLightingRange; 4],
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VertexLightingRange {
    byte_offset: u64,
    vertex_count: u32,
}

#[derive(Deserialize)]
struct SourcePosition {
    x: f32,
    y: f32,
    z: f32,
}

impl SourcePosition {
    fn vector(&self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

impl Placement {
    fn transform(&self) -> Transform {
        let frame = Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y);
        let rotation = frame * Mat3::from_cols_array_2d(&self.axis) * frame.transpose();
        Transform {
            translation: source_frame().transform_point3(self.origin.vector()),
            rotation: Quat::from_mat3(&rotation),
            scale: Vec3::splat(self.scale),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelDefinition {
    bounds: [[f32; 3]; 2],
    vertex_file: String,
    index_file: String,
    lods: Vec<LodDefinition>,
}

#[derive(Deserialize)]
struct LodDefinition {
    dist: f32,
    surfaces: Vec<SurfaceDefinition>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SurfaceDefinition {
    material_draw_surf: u64,
    base_vert_index: u32,
    vertex_byte_offset: u64,
    first_index: u32,
    vertex_count: u32,
    tri_count: u32,
    flags: u32,
    material: String,
    material_file: String,
}

pub(crate) struct LoadedModels {
    vertex_lighting: ModelVertexLighting,
    definition: StaticModelDefinition,
    geometry: BTreeMap<String, NativeWorldGeometry>,
    materials: BTreeMap<String, MaterialDefinition>,
    probes: Vec<ReflectionProbe>,
    unsupported: BTreeMap<String, String>,
}

impl StaticModelDefinition {
    pub(crate) fn load(self, root: &Path, probes: &[ReflectionProbe]) -> LoadedModels {
        let vertex_lighting = std::fs::read(root.join(&self.model_vertex_lighting_file))
            .expect("Read original per-placement model vertex lighting");
        assert!(vertex_lighting.len().is_multiple_of(4));
        let mut geometry = BTreeMap::new();
        let mut materials = BTreeMap::new();
        let mut unsupported = BTreeMap::new();
        for (name, model) in &self.model_geometry {
            assert!(
                !model.lods.is_empty()
                    && model.lods.len() <= 4
                    && model
                        .lods
                        .iter()
                        .all(|lod| lod.dist.is_finite() && lod.dist > 0.0)
                    && model
                        .lods
                        .windows(2)
                        .all(|pair| pair[0].dist <= pair[1].dist),
                "Original model {name} requires its ordered source LOD distances"
            );
            assert!(
                model.bounds.iter().flatten().all(|value| value.is_finite())
                    && (0..3).all(|axis| model.bounds[0][axis] <= model.bounds[1][axis]),
                "Original model {name} bounds"
            );
            let read = |path: &str| {
                std::fs::read(root.join(path)).unwrap_or_else(|error| {
                    panic!("Read original model {name} stream {path}: {error}")
                })
            };
            let packed = NativeWorldGeometry {
                primary: read(&model.vertex_file).into(),
                auxiliary: Vec::new(),
                indices: read(&model.index_file).into(),
                vertex_stride: 32,
            };
            assert!(
                !packed.primary.is_empty()
                    && packed.primary.len().is_multiple_of(32)
                    && !packed.indices.is_empty()
                    && packed.indices.len().is_multiple_of(2),
                "Original model {name} requires complete PACKED32 vertices and Uint16 indices"
            );
            for (lod_index, lod) in model.lods.iter().enumerate() {
                assert!(
                    !lod.surfaces.is_empty(),
                    "Original model {name} LOD {lod_index} has no surfaces"
                );
                for surface in &lod.surfaces {
                    let first = surface.first_index as usize * 2;
                    let end = first + surface.tri_count as usize * 6;
                    assert!(
                        surface.vertex_byte_offset.is_multiple_of(32)
                            && surface.vertex_byte_offset + u64::from(surface.vertex_count) * 32
                                <= packed.primary.len() as u64
                            && end <= packed.indices.len(),
                        "Original model {name} LOD {lod_index} surface stream range"
                    );
                    assert!(
                        packed.indices[first..end].chunks_exact(2).all(|bytes| {
                            u32::from(u16::from_le_bytes([bytes[0], bytes[1]]))
                                < surface.vertex_count
                        }),
                        "Original model {name} LOD {lod_index} requires surface-local Uint16 indices"
                    );
                    if !matches!(surface.flags, 0 | 0x82) {
                        unsupported.insert(
                            format!("{name} LOD {lod_index} {}", surface.material),
                            format!(
                                "Unsupported original static surface vertex encoding (flags {:#x})",
                                surface.flags
                            ),
                        );
                    }
                    materials
                        .entry(surface.material_file.clone())
                        .or_insert_with(|| {
                            MaterialDefinition::read(&root.join(&surface.material_file))
                                .unwrap_or_else(|error| panic!("Original model {name}: {error}"))
                        });
                }
            }
            geometry.insert(name.clone(), packed);
        }
        assert!(
            !self.static_models.is_empty(),
            "Origins requires its original static model placements"
        );
        for placement in &self.static_models {
            assert!(
                self.model_geometry.contains_key(&placement.model),
                "Missing original model {}",
                placement.model
            );
            assert!(
                placement.origin.vector().is_finite()
                    && placement
                        .axis
                        .iter()
                        .flatten()
                        .all(|value| value.is_finite())
                    && placement.scale.is_finite()
                    && placement.scale > 0.0
                    && placement.cull_dist.is_finite()
                    && placement.cull_dist > 0.0,
                "Original static placement {} requires its finite source pose and cullDist",
                placement.model
            );
            assert!(
                usize::from(placement.reflection_probe_index) < probes.len(),
                "Original static placement {} reflectionProbeIndex",
                placement.model
            );
        }
        for placement in &self.static_models {
            let model = &self.model_geometry[&placement.model];
            for (lod_index, range) in placement.vertex_lighting.iter().enumerate() {
                assert!(
                    range.byte_offset.is_multiple_of(4)
                        && range.byte_offset + u64::from(range.vertex_count) * 4
                            <= vertex_lighting.len() as u64,
                    "Original model {} vertex lighting range",
                    placement.model
                );
                if range.vertex_count > 0 {
                    assert!(
                        lod_index < model.lods.len(),
                        "Lighting references missing LOD"
                    );
                }
                if let Some(lod) = model.lods.get(lod_index) {
                    for surface in &lod.surfaces {
                        if materials[&surface.material_file]
                            .technique_set()
                            .starts_with("mlv_")
                        {
                            assert!(
                                u64::from(surface.base_vert_index)
                                    + u64::from(surface.vertex_count)
                                    <= u64::from(range.vertex_count),
                                "Original model {} LOD {lod_index} lacks authored vertex lighting",
                                placement.model
                            );
                        }
                    }
                }
            }
        }
        for probe in probes {
            assert!(
                probe.lighting_sh.iter().all(|value| value.is_finite()),
                "Original reflection probe SH"
            );
        }
        LoadedModels {
            vertex_lighting: ModelVertexLighting(vertex_lighting),
            definition: self,
            geometry,
            materials,
            probes: probes.to_vec(),
            unsupported,
        }
    }
}

#[derive(Component)]
pub(crate) struct NativeModelsRoot {
    images: Vec<Handle<Image>>,
    placements: Vec<Entity>,
}

impl NativeModelsRoot {
    pub(crate) fn images_ready(&self, server: &AssetServer) -> bool {
        self.images
            .iter()
            .all(|image| server.is_loaded_with_dependencies(image.id()))
    }
}

struct BoundSurface {
    pass: NativeWorldPass,
    material_draw_surf: u64,
    base_vert_index: u32,
    material: Handle<NativeModelMaterial>,
    state: NativeWorldState,
    vertex_byte_offset: u64,
    first_index: u32,
    index_count: u32,
}

struct BoundLod {
    draw_type: u64,
    distance: f32,
    surfaces: Vec<BoundSurface>,
}

struct ModelDraws {
    geometry: Handle<NativeWorldGeometry>,
    bounds: Aabb,
    lods: Vec<BoundLod>,
}

#[derive(Component)]
#[cfg_attr(feature = "renzora", derive(Clone))]
pub(crate) struct StaticModelInstance {
    pub(crate) source_index: u32,
    #[cfg(feature = "renzora")]
    pub(crate) source_pose: Transform,
    primary_light_index: u8,
    vertex_lighting: Option<Handle<ModelVertexLighting>>,
    lighting_ranges: [VertexLightingRange; 4],
    model: Arc<ModelDraws>,
    origin: Vec3,
    scale: f32,
    cull_distance: f32,
    colors_index: usize,
    visibility: u8,
    surfaces: Vec<Entity>,
    selected: Option<usize>,
}

impl StaticModelInstance {
    /// The model, geometry, materials and vertex lighting are immutable. Only
    /// the draw entities and their current LOD belong to the new placement.
    #[cfg(feature = "renzora")]
    pub(super) fn duplicate_surfaces(&mut self, world: &mut World, owner: Entity) {
        let frame = Transform::from_matrix(source_frame());
        for entity in &mut self.surfaces {
            let mut draw = world
                .get::<NativeModelSurface>(*entity)
                .expect("model draw")
                .clone();
            draw.placement = owner;
            let lighting = *world
                .get::<WorldSurfaceLighting>(*entity)
                .expect("model lighting");
            let copy = world
                .spawn((
                    ChildOf(owner),
                    frame,
                    Visibility::Inherited,
                    self.model.bounds,
                    lighting,
                    draw,
                ))
                .id();
            super::world::copy_draw_layers(world, *entity, copy);
            *entity = copy;
        }
    }

    /// In the same local source coordinates as the child draw surfaces.
    pub(crate) fn bounds(&self) -> Aabb {
        self.model.bounds
    }

    /// Pick the same source material passes as the highest detail render LOD,
    /// independently of the camera's current LOD and visibility.
    #[cfg(feature = "renzora")]
    pub(super) fn picking_surfaces(
        &self,
    ) -> (
        AssetId<NativeWorldGeometry>,
        impl Iterator<Item = (u64, u32, u32)> + '_,
    ) {
        let ranges = self.model.lods[0].surfaces.iter().map(|surface| {
            (
                surface.vertex_byte_offset,
                surface.first_index,
                surface.index_count,
            )
        });
        (self.model.geometry.id(), ranges)
    }

    fn surface(&self, placement: Entity, lod: usize, source: &BoundSurface) -> NativeModelSurface {
        let lighting = self.lighting_ranges[lod];
        NativeModelSurface {
            pass: source.pass,
            sort_key: (
                (source.material_draw_surf & 0xff00_0fff_3fff_0000)
                    | (u64::from(self.primary_light_index) << 44)
                    | (self.model.lods[lod].draw_type << 52),
                self.source_index,
            ),
            vertex_lighting: (lighting.vertex_count > 0).then(|| {
                (
                    self.vertex_lighting
                        .clone()
                        .expect("Validated model vertex lighting range"),
                    lighting.byte_offset + u64::from(source.base_vert_index) * 4,
                )
            }),
            geometry: super::native_model::ModelGeometry::Static(self.model.geometry.clone()),
            material: source.material.clone(),
            state: source.state,
            primary_byte_offset: source.vertex_byte_offset,
            first_index: source.first_index,
            index_count: source.index_count,
            placement,
            colors_index: self.colors_index,
            visibility: self.visibility,
        }
    }

    fn select(&self, eye: Vec3, fov_scale: f32, edited: Option<&GlobalTransform>) -> Option<usize> {
        let (origin, scale) = edited.map_or((self.origin, self.scale), source_placement);
        let distance = eye.distance(origin);
        let adjusted = distance * fov_scale;
        if adjusted >= self.cull_distance {
            return None;
        }
        let inverse_scale = scale.max(1.0).recip();
        let adjusted = inverse_scale * adjusted;
        let distance = inverse_scale * distance;
        source_lod(
            self.model.lods.iter().map(|lod| lod.distance),
            adjusted,
            distance,
        )
    }
}

fn source_placement(transform: &GlobalTransform) -> (Vec3, f32) {
    let axes = transform.affine().matrix3;
    let scale = axes
        .x_axis
        .length_squared()
        .max(axes.y_axis.length_squared())
        .max(axes.z_axis.length_squared())
        .sqrt();
    (
        source_frame()
            .inverse()
            .transform_point3(transform.translation()),
        scale,
    )
}

pub(crate) fn source_lod(
    mut distances: impl Iterator<Item = f32> + Clone,
    adjusted: f32,
    raw: f32,
) -> Option<usize> {
    let selected = distances.clone().position(|limit| adjusted < limit);
    if selected.is_some() || adjusted == raw {
        selected
    } else {
        distances.position(|limit| raw < limit)
    }
}

impl LoadedModels {
    pub(crate) fn spawn(
        self,
        commands: &mut Commands,
        server: &AssetServer,
        geometries: &mut Assets<NativeWorldGeometry>,
        materials: &mut Assets<NativeModelMaterial>,
        lighting: &mut Assets<ModelVertexLighting>,
    ) {
        let mut missing = self.unsupported;
        let probes: Vec<_> = self
            .probes
            .iter()
            .map(|probe| super::material::image(server, &probe.reflection_image))
            .collect();
        let mut bound = BTreeMap::new();
        let mut images = BTreeMap::new();
        let requested: BTreeSet<_> = self
            .definition
            .static_models
            .iter()
            .map(|placement| (placement.model.as_str(), placement.reflection_probe_index))
            .collect();
        for &(model, probe_index) in &requested {
            for lod in &self.definition.model_geometry[model].lods {
                for surface in &lod.surfaces {
                    let key = (surface.material_file.as_str(), probe_index);
                    if bound.contains_key(&key) || missing.contains_key(&surface.material_file) {
                        continue;
                    }
                    let source = &self.materials[&surface.material_file];
                    if !source.has_camera_pass() {
                        continue;
                    }
                    match source.model(server, probes[usize::from(probe_index)].clone()) {
                        Ok((material, state)) => {
                            for image in material.images() {
                                images.entry(image.id()).or_insert_with(|| image.clone());
                            }
                            bound.insert(key, (materials.add(material), state));
                        }
                        Err(error) => {
                            missing.insert(
                                surface.material_file.clone(),
                                format!(
                                    "{} ({}): {error}",
                                    surface.material,
                                    source.technique_set()
                                ),
                            );
                        }
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "Original full-map static model rendering is incomplete:\n{}",
            missing
                .iter()
                .map(|(path, error)| format!("{path}: {error}"))
                .collect::<Vec<_>>()
                .join("\n")
        );

        let vertex_lighting =
            (!self.vertex_lighting.0.is_empty()).then(|| lighting.add(self.vertex_lighting));
        let geometry: BTreeMap<_, _> = self
            .geometry
            .into_iter()
            .map(|(name, geometry)| (name, geometries.add(geometry)))
            .collect();
        let mut models = BTreeMap::<String, BTreeMap<u8, Arc<ModelDraws>>>::new();
        let mut ray_meshes = BTreeMap::new();
        for &(model, probe_index) in &requested {
            let source = &self.definition.model_geometry[model];
            if super::hybrid::enabled() {
                let id = geometry[model].id();
                ray_meshes.entry(id).or_insert_with(|| {
                    let mut rays = super::hybrid::scene::Mesh::new(id);
                    let buffers = geometries.get(id).expect("loaded model streams");
                    for surface in &source.lods[0].surfaces {
                        let definition = &self.materials[&surface.material_file];
                        if !definition.has_camera_pass()
                            || definition.world_pass() == NativeWorldPass::Translucent
                        {
                            continue;
                        }
                        let (material, state) =
                            &bound[&(surface.material_file.as_str(), probe_index)];
                        rays.model_surface(
                            buffers,
                            surface.vertex_byte_offset,
                            surface.vertex_count,
                            surface.first_index,
                            surface.tri_count * 3,
                            material.id(),
                            state.alpha_cutoff,
                            definition.technique_set(),
                        );
                    }
                    rays.finish()
                });
            }
            models.entry(model.to_owned()).or_default().insert(
                probe_index,
                Arc::new(ModelDraws {
                    geometry: geometry[model].clone(),
                    bounds: Aabb::from_min_max(
                        Vec3::from_array(source.bounds[0]),
                        Vec3::from_array(source.bounds[1]),
                    ),
                    lods: source
                        .lods
                        .iter()
                        .map(|lod| BoundLod {
                            draw_type: if lod.surfaces.iter().any(|s| s.flags & 0x80 != 0) {
                                4
                            } else {
                                3
                            },
                            distance: lod.dist,
                            surfaces: lod
                                .surfaces
                                .iter()
                                .filter(|surface| {
                                    self.materials[&surface.material_file].has_camera_pass()
                                })
                                .map(|surface| {
                                    let (material, state) =
                                        &bound[&(surface.material_file.as_str(), probe_index)];
                                    BoundSurface {
                                        pass: self.materials[&surface.material_file].world_pass(),
                                        material_draw_surf: surface.material_draw_surf,
                                        base_vert_index: surface.base_vert_index,
                                        material: material.clone(),
                                        state: *state,
                                        vertex_byte_offset: surface.vertex_byte_offset,
                                        first_index: surface.first_index,
                                        index_count: surface.tri_count * 3,
                                    }
                                })
                                .collect(),
                        })
                        .collect(),
                }),
            );
        }
        drop(requested);
        let mut placements = Vec::with_capacity(self.definition.static_models.len());
        let root = commands
            .spawn((
                Transform::IDENTITY,
                Visibility::Hidden,
                Name::new("Origins original static models"),
            ))
            .id();
        let frame = Transform::from_matrix(source_frame());
        for (source_index, placement) in self.definition.static_models.into_iter().enumerate() {
            let model = models[placement.model.as_str()][&placement.reflection_probe_index].clone();
            let pose = placement.transform();
            let fixture = super::hybrid::enabled()
                .then(|| {
                    super::hybrid::Fixture::for_model(
                        &placement.model,
                        pose,
                        placement.primary_light_index,
                    )
                })
                .flatten();
            let owner = commands
                .spawn((
                    ChildOf(root),
                    crate::assets::StaticPropRoot,
                    // Only the child surfaces draw. This unbounded parent uses
                    // inherited visibility for fixture and ray extraction.
                    #[cfg(not(feature = "renzora"))]
                    bevy::camera::visibility::NoCpuCulling,
                    pose,
                    Visibility::Inherited,
                    Name::new(placement.model),
                ))
                .id();
            placements.push(owner);
            if let Some(fixture) = fixture {
                commands.entity(owner).insert(fixture);
            }
            if let Some(Some(mesh)) = ray_meshes.get(&model.geometry.id()) {
                commands.entity(owner).insert(mesh.clone());
            }
            let mut instance = StaticModelInstance {
                source_index: source_index as u32,
                #[cfg(feature = "renzora")]
                source_pose: pose,
                primary_light_index: placement.primary_light_index,
                vertex_lighting: vertex_lighting.clone(),
                lighting_ranges: placement.vertex_lighting,
                model,
                origin: placement.origin.vector(),
                scale: placement.scale,
                cull_distance: placement.cull_dist,
                colors_index: usize::from(placement.colors_index),
                visibility: placement.visibility,
                surfaces: Vec::new(),
                selected: Some(0),
            };
            let sh = &self.probes[usize::from(placement.reflection_probe_index)].lighting_sh;
            let lighting = std::array::from_fn(|i| Vec4::from_slice(&sh[i * 4..i * 4 + 4]));
            let largest = instance
                .model
                .lods
                .iter()
                .max_by_key(|lod| lod.surfaces.len())
                .expect("validated original model LODs");
            for (index, maximum) in largest.surfaces.iter().enumerate() {
                let source_surface = instance.model.lods[0].surfaces.get(index);
                let mut draw = instance.surface(owner, 0, source_surface.unwrap_or(maximum));
                if source_surface.is_none() {
                    draw.index_count = 0;
                }
                instance.surfaces.push(
                    commands
                        .spawn((
                            ChildOf(owner),
                            frame,
                            Visibility::Inherited,
                            super::culling::BspSurface::Model(instance.source_index),
                            instance.bounds(),
                            WorldSurfaceLighting(lighting),
                            draw,
                        ))
                        .id(),
                );
            }
            commands.entity(owner).insert(instance);
        }
        commands.entity(root).insert(NativeModelsRoot {
            images: images.into_values().collect(),
            placements,
        });
    }
}

#[derive(Default)]
pub(crate) struct LodView {
    eye: Option<Vec3>,
    fov_scale: Option<f32>,
}

pub(crate) fn lod_fov_scale(camera: &Camera) -> f32 {
    camera.clip_from_view().y_axis.y.recip() * 2.118673
}

pub(crate) fn select_lods(
    cameras: Query<(&Camera, &GlobalTransform), With<super::GameCamera>>,
    roots: Query<Ref<NativeModelsRoot>>,
    mut instances: Query<(Entity, &mut StaticModelInstance), Without<EditedPlacement>>,
    mut edits: Query<(
        Entity,
        &mut StaticModelInstance,
        Ref<GlobalTransform>,
        Ref<EditedPlacement>,
    )>,
    mut restored: RemovedComponents<EditedPlacement>,
    mut surfaces: Query<&mut NativeModelSurface>,
    mut previous: Local<LodView>,
    visibility: Res<super::culling::SourceVisibility>,
) {
    let Ok((camera, camera_transform)) = cameras.single() else {
        return;
    };
    if !camera.is_active || roots.is_empty() {
        // Edits can be made in a hidden or orthographic tab. Re-evaluate
        // their detail levels when the perspective viewport resumes.
        previous.eye = None;
        return;
    }
    let eye = source_frame()
        .inverse()
        .transform_point3(camera_transform.translation());
    let requested = lod_fov_scale(camera);
    assert!(
        requested.is_finite() && requested > 0.0,
        "Original rigid LOD requires a positive perspective FOV"
    );
    let mut fov_scale = previous.fov_scale.unwrap_or(requested);
    if fov_scale <= requested || fov_scale / requested > 1.25 {
        fov_scale = requested;
    }
    let changed = previous.eye != Some(eye)
        || previous.fov_scale != Some(fov_scale)
        || visibility.is_changed()
        || roots.iter().any(|root| root.is_added());
    previous.eye = Some(eye);
    previous.fov_scale = Some(fov_scale);
    let mut select = |owner: Entity,
                      mut instance: Mut<StaticModelInstance>,
                      edit: Option<&GlobalTransform>| {
        if edit.is_none() && visibility.models.get(instance.source_index as usize) == Some(&false) {
            return;
        }
        let selected = instance.select(eye, fov_scale, edit);
        if instance.selected == selected {
            return;
        }
        for (index, entity) in instance.surfaces.iter().enumerate() {
            let mut draw = surfaces
                .get_mut(*entity)
                .expect("original static model draw owner");
            if let Some(source) =
                selected.and_then(|lod| instance.model.lods[lod].surfaces.get(index))
            {
                *draw = instance.surface(owner, selected.expect("selected source LOD"), source);
            } else {
                draw.index_count = 0;
            }
        }
        instance.selected = selected;
    };
    // A stationary editor camera still needs LOD updates during a drag.
    // Only visit the affected placements in that case.
    if changed {
        restored.clear();
        // The DPVS mask and authored placement list have identical source order.
        // Avoid loading the large placement component for every offscreen prop.
        if let Ok(root) = roots.single()
            && root.placements.len() == visibility.models.len()
            && root.placements.len() == instances.iter().len()
        {
            for (&visible, &owner) in visibility.models.iter().zip(&root.placements) {
                if visible && let Ok((owner, instance)) = instances.get_mut(owner) {
                    select(owner, instance, None);
                }
            }
        } else {
            for (owner, instance) in &mut instances {
                select(owner, instance, None);
            }
        }
    } else {
        for entity in restored.read() {
            if let Ok((owner, instance)) = instances.get_mut(entity) {
                select(owner, instance, None);
            }
        }
    }
    for (owner, instance, pose, marker) in &mut edits {
        if changed || pose.is_changed() || marker.is_added() {
            select(owner, instance, Some(&pose));
        }
    }
}

#[cfg(all(test, feature = "renzora"))]
pub(crate) use tests::test_instance;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::{GameCamera, culling::SourceVisibility};

    pub(crate) fn test_instance() -> StaticModelInstance {
        StaticModelInstance {
            source_index: 0,
            #[cfg(feature = "renzora")]
            source_pose: Transform::IDENTITY,
            primary_light_index: 0,
            vertex_lighting: default(),
            lighting_ranges: [VertexLightingRange {
                byte_offset: 0,
                vertex_count: 0,
            }; 4],
            model: Arc::new(ModelDraws {
                geometry: default(),
                bounds: default(),
                lods: vec![BoundLod {
                    draw_type: 3,
                    distance: 50.,
                    surfaces: vec![],
                }],
            }),
            origin: Vec3::ZERO,
            scale: 1.,
            cull_distance: 500.,
            colors_index: 0,
            visibility: 0,
            surfaces: vec![],
            selected: None,
        }
    }

    #[cfg(feature = "renzora")]
    #[test]
    fn duplicate_uses_shared_geometry_but_owns_its_draw_and_lod() {
        use crate::rendering::world::{NativeCopy, duplicate_draw};
        let mut world = World::new();
        let root = world.spawn(Transform::IDENTITY).id();
        let source = world
            .spawn((
                ChildOf(root),
                Transform::IDENTITY,
                crate::assets::StaticPropRoot,
            ))
            .id();
        let mut instance = test_instance();
        instance.selected = Some(0);
        let surface = BoundSurface {
            pass: NativeWorldPass::Opaque,
            material_draw_surf: 0,
            base_vert_index: 0,
            material: default(),
            state: NativeWorldState {
                blend: None,
                alpha_cutoff: 0,
                depth_compare: wgpu::CompareFunction::Always,
                depth_write: true,
                polygon_offset: 0,
                cull_mode: None,
                front_face: wgpu::FrontFace::Ccw,
                color_write: wgpu::ColorWrites::ALL,
            },
            vertex_byte_offset: 0,
            first_index: 0,
            index_count: 3,
        };
        let draw = world
            .spawn((
                ChildOf(source),
                instance.surface(source, 0, &surface),
                WorldSurfaceLighting([Vec4::ONE; 3]),
            ))
            .id();
        instance.surfaces.push(draw);
        world.entity_mut(source).insert(instance);
        let copy = duplicate_draw(&mut world.commands(), source);
        let pose = Transform::from_xyz(2., 3., 4.);
        world.commands().entity(copy).insert(pose);
        world.flush();
        let original = world.get::<StaticModelInstance>(source).unwrap();
        let duplicate = world.get::<StaticModelInstance>(copy).unwrap();
        assert!(Arc::ptr_eq(&original.model, &duplicate.model));
        assert!(world.get::<NativeCopy>(copy).is_some());
        assert!(world.get::<EditedPlacement>(copy).is_some());
        assert!(world.get::<crate::assets::StaticPropRoot>(copy).is_none());
        assert_eq!(world.get::<ChildOf>(copy).unwrap().parent(), root);
        assert_eq!(world.get::<Transform>(copy), Some(&pose));
        let child = duplicate.surfaces[0];
        assert_ne!(child, draw);
        assert_eq!(world.get::<ChildOf>(child).unwrap().parent(), copy);
        assert_eq!(
            world.get::<NativeModelSurface>(child).unwrap().placement,
            copy
        );
        world.get_mut::<StaticModelInstance>(copy).unwrap().selected = None;
        assert_eq!(
            world.get::<StaticModelInstance>(source).unwrap().selected,
            Some(0)
        );
        world.entity_mut(copy).despawn();
        assert!(world.get_entity(child).is_err());
        assert_eq!(
            world.get::<NativeModelSurface>(draw).unwrap().placement,
            source
        );
    }

    #[test]
    fn newly_visible_placements_update_lod_with_a_stationary_camera() {
        let mut app = App::new();
        app.init_resource::<SourceVisibility>()
            .add_systems(Update, select_lods);
        let position = source_frame().transform_point3(Vec3::X * 100.);
        app.world_mut().spawn((
            GameCamera,
            Camera::default(),
            GlobalTransform::from_translation(position),
        ));
        let mut instance = test_instance();
        instance.selected = Some(0);
        let owner = app.world_mut().spawn(instance).id();
        app.world_mut().spawn(NativeModelsRoot {
            images: vec![],
            placements: vec![owner],
        });
        let selected = |app: &App| {
            app.world()
                .get::<StaticModelInstance>(owner)
                .unwrap()
                .selected
        };
        app.world_mut().resource_mut::<SourceVisibility>().models = vec![false];
        app.update();
        assert_eq!(selected(&app), Some(0));
        app.world_mut().resource_mut::<SourceVisibility>().models[0] = true;
        app.update();
        assert_eq!(selected(&app), None);
    }

    #[test]
    fn stationary_camera_updates_prop_lod_on_placement_drag_and_undo() {
        let mut app = App::new();
        app.init_resource::<SourceVisibility>()
            .add_systems(Update, select_lods);
        let camera = app
            .world_mut()
            .spawn((GameCamera, Camera::default(), GlobalTransform::IDENTITY))
            .id();
        app.world_mut().spawn(NativeModelsRoot {
            images: vec![],
            placements: vec![],
        });
        let instance = test_instance();
        let owner = app
            .world_mut()
            .spawn((instance, GlobalTransform::IDENTITY))
            .id();
        let selected = |app: &App| {
            app.world()
                .get::<StaticModelInstance>(owner)
                .unwrap()
                .selected
        };
        app.update();
        assert_eq!(selected(&app), Some(0));
        let position = source_frame().transform_point3(Vec3::X * 100.);
        let distant = GlobalTransform::from_translation(position);
        app.world_mut()
            .entity_mut(owner)
            .insert((EditedPlacement, distant));
        app.update();
        assert_eq!(selected(&app), None);
        app.world_mut()
            .entity_mut(owner)
            .insert(GlobalTransform::from(
                Transform::from_translation(position).with_scale(Vec3::new(1., 4., 1.)),
            ));
        app.update();
        assert_eq!(selected(&app), Some(0));
        app.world_mut().entity_mut(owner).insert(distant);
        app.update();
        assert_eq!(selected(&app), None);
        app.world_mut()
            .entity_mut(owner)
            .remove::<EditedPlacement>()
            .insert(GlobalTransform::IDENTITY);
        app.update();
        assert_eq!(selected(&app), Some(0));

        app.world_mut().get_mut::<Camera>(camera).unwrap().is_active = false;
        app.world_mut()
            .entity_mut(owner)
            .insert((EditedPlacement, distant));
        app.update();
        assert_eq!(selected(&app), Some(0));
        app.world_mut().get_mut::<Camera>(camera).unwrap().is_active = true;
        app.update();
        assert_eq!(selected(&app), None);
    }
}
