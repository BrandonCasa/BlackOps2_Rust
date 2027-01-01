use super::material::MaterialDefinition;
use bevy::{
    asset::{AsAssetId, AssetLoader, LoadContext, asset_changed::AssetChanged, io::Reader},
    camera::{
        primitives::Aabb,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    ecs::query::QueryFilter,
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    prelude::*,
    render::{RenderApp, extract_component::ExtractComponent, sync_world::RenderEntity},
    world_serialization::WorldInstanceReady,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{Error, ErrorKind},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Asset, TypePath)]
pub(crate) struct AnimatedModel {
    pub definition: ModelDefinition,
    pub vertices: Vec<u8>,
    pub indices: Vec<u8>,
    pub blends: Vec<u8>,
    pub bind: Vec<u8>,
    pub materials: Arc<BTreeMap<String, MaterialDefinition>>,
}

#[derive(Clone, Deserialize, TypePath)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelDefinition {
    pub bounds: [[f32; 3]; 2],
    pub bone_names: Vec<String>,
    pub root_bone_count: usize,
    pub lod_ramp_type: usize,
    pub lods: Vec<ModelLod>,
    vertices_file: String,
    indices_file: String,
    blends_file: String,
    bind_file: String,
}

#[derive(Clone, Deserialize, TypePath)]
pub(crate) struct ModelLod {
    pub dist: f32,
    pub surfaces: Vec<ModelSurface>,
}

#[derive(Clone, Deserialize, TypePath)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelSurface {
    pub vertex_byte_offset: u64,
    pub first_index: u32,
    pub vertex_count: u32,
    pub tri_count: u32,
    pub material: String,
    pub material_file: String,
    pub material_draw_surf: u64,
    pub rigid_lists: Vec<RigidList>,
    pub blend_vertex_counts: [u32; 4],
    pub blend_byte_offset: u64,
    pub blend_byte_length: u64,
    pub tension_byte_length: u64,
}

#[derive(Clone, Deserialize, TypePath)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RigidList {
    pub bone_offset: u32,
    pub vert_count: u32,
}

#[derive(Default, TypePath)]
struct AnimatedModelLoader;
impl AssetLoader for AnimatedModelLoader {
    type Asset = AnimatedModel;
    type Settings = ();
    type Error = Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        context: &mut LoadContext<'_>,
    ) -> Result<AnimatedModel, Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let definition: ModelDefinition =
            serde_json::from_slice(&bytes).map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
        let mut read = async |path: &str| {
            #[cfg(feature = "renzora")]
            {
                let path = bevy::asset::AssetPath::parse(path);
                let mut reader = context.read_asset(path).await.map_err(Error::other)?;
                let mut bytes = Vec::new();
                reader.as_mut().read_to_end(&mut bytes).await?;
                Ok::<_, Error>(bytes)
            }
            #[cfg(not(feature = "renzora"))]
            context
                .read_asset_bytes(path.to_owned())
                .await
                .map_err(Error::other)
        };
        let vertices = read(&definition.vertices_file).await?;
        let indices = read(&definition.indices_file).await?;
        let blends = read(&definition.blends_file).await?;
        let bind = read(&definition.bind_file).await?;
        let mut materials = BTreeMap::new();
        for surface in definition.lods.iter().flat_map(|lod| &lod.surfaces) {
            if !materials.contains_key(&surface.material_file) {
                let bytes = read(&surface.material_file).await?;
                let material =
                    MaterialDefinition::from_bytes(Path::new(&surface.material_file), &bytes)
                        .map_err(Error::other)?;
                materials.insert(surface.material_file.clone(), material);
            }
        }
        let model = AnimatedModel {
            definition,
            vertices,
            indices,
            blends,
            bind,
            materials: Arc::new(materials),
        };
        model.validate()?;
        Ok(model)
    }

    fn extensions(&self) -> &[&str] {
        &["native_model"]
    }
}

impl AnimatedModel {
    fn validate(&self) -> Result<(), Error> {
        let invalid = |message| Error::new(ErrorKind::InvalidData, message);
        let bones = self.definition.bone_names.len();
        if self.definition.lod_ramp_type > 1
            || self.definition.lods.is_empty()
            || self
                .definition
                .lods
                .iter()
                .any(|lod| !lod.dist.is_finite() || lod.dist <= 0.)
        {
            return Err(invalid("invalid native model LOD ramp or distances"));
        }
        if bones == 0 || self.bind.len() != bones * 32 || self.definition.root_bone_count > bones {
            return Err(invalid("incomplete native animated model skeleton"));
        }
        if self.vertices.is_empty()
            || !self.vertices.len().is_multiple_of(32)
            || !self.indices.len().is_multiple_of(2)
        {
            return Err(invalid("incomplete native PACKED32 geometry"));
        }
        for lod in &self.definition.lods {
            for surface in &lod.surfaces {
                if !super::geometry::packed_surface(
                    &self.vertices,
                    &self.indices,
                    surface.vertex_byte_offset,
                    surface.vertex_count,
                    surface.first_index,
                    surface.tri_count,
                ) || surface
                    .blend_byte_offset
                    .saturating_add(surface.blend_byte_length)
                    > self.blends.len() as u64
                {
                    return Err(invalid(
                        "invalid native animated surface or non-local indices",
                    ));
                }
                if surface.tension_byte_length != 0 {
                    return Err(invalid(
                        "native tension deformation must be implemented for this model",
                    ));
                }
                let rigid: u64 = surface
                    .rigid_lists
                    .iter()
                    .map(|r| u64::from(r.vert_count))
                    .sum();
                let blended: u64 = surface
                    .blend_vertex_counts
                    .iter()
                    .map(|&n| u64::from(n))
                    .sum();
                if rigid + blended != u64::from(surface.vertex_count) {
                    return Err(invalid("native skin ranges do not cover the surface"));
                }
                if surface
                    .rigid_lists
                    .iter()
                    .any(|r| r.bone_offset % 64 != 0 || r.bone_offset as usize / 64 >= bones)
                {
                    return Err(invalid("native rigid range references a missing bone"));
                }
                let expected: u64 = surface
                    .blend_vertex_counts
                    .iter()
                    .enumerate()
                    .map(|(i, &n)| u64::from(n) * (2 * i as u64 + 1) * 2)
                    .sum();
                if expected != surface.blend_byte_length
                    || !surface.blend_byte_offset.is_multiple_of(2)
                {
                    return Err(invalid(
                        "native blend buckets do not match the blend stream",
                    ));
                }
                let mut cursor = surface.blend_byte_offset as usize;
                for (i, &count) in surface.blend_vertex_counts.iter().enumerate() {
                    for _ in 0..count {
                        for word in std::iter::once(0).chain((1..=i).map(|j| j * 2 - 1)) {
                            let at = cursor + word * 2;
                            let bone =
                                u16::from_le_bytes(self.blends[at..at + 2].try_into().unwrap());
                            if bone % 64 != 0 || usize::from(bone) / 64 >= bones {
                                return Err(invalid("native blend references a missing bone"));
                            }
                        }
                        cursor += (2 * i + 1) * 2;
                    }
                }
            }
        }
        Ok(())
    }
}

/// A placed model can use its own transform without an intermediate GLTF rig.
#[derive(Component)]
pub(crate) struct NativePlacement;

#[derive(Component)]
pub(crate) struct AnimatedModelInstance {
    pub model: Handle<AnimatedModel>,
    pub lod: Option<usize>,
}

impl AsAssetId for AnimatedModelInstance {
    type Asset = AnimatedModel;

    fn as_asset_id(&self) -> AssetId<AnimatedModel> {
        self.model.id()
    }
}

#[derive(Component)]
struct NativeMeshOwner(Entity);

#[derive(Component)]
struct NativeBoneBinding {
    mesh: Entity,
    joints: Vec<Entity>,
    inverse_bindposes: Handle<SkinnedMeshInverseBindposes>,
    bounds_meshes: Vec<Entity>,
    bounds: Aabb,
}

#[derive(Component, Default)]
pub(crate) struct NativeSkinPalette(pub Vec<Mat4>);

// Equipping a different weapon can retire the old scene between selecting
// its bones and applying deferred commands. Commit both halves of the binding
// together, only while the same model and mesh are still alive.
fn bind_if_current(
    commands: &mut Commands,
    owner: Entity,
    model: AssetId<AnimatedModel>,
    binding: NativeBoneBinding,
    palette: NativeSkinPalette,
) {
    commands.queue(move |world: &mut World| {
        let mesh = binding.mesh;
        if world
            .get::<AnimatedModelInstance>(owner)
            .is_none_or(|current| current.model.id() != model)
            || world.get_entity(mesh).is_err()
            || binding
                .joints
                .iter()
                .any(|joint| !world.entities().contains(*joint))
        {
            return;
        }
        world.entity_mut(owner).insert((binding, palette));
        world.entity_mut(mesh).insert(NativeMeshOwner(owner));
    });
}

fn select_lods(
    cameras: Query<(&Camera, &GlobalTransform), With<super::GameCamera>>,
    models: Res<Assets<AnimatedModel>>,
    mut instances: Query<(
        &mut AnimatedModelInstance,
        &NativeBoneBinding,
        Option<&super::native_sonar::NativeSonarActor>,
    )>,
    meshes: Query<(&GlobalTransform, Has<NoFrustumCulling>)>,
    world: Option<Res<super::culling::VisibilityWorld>>,
    visible: Res<super::culling::SourceVisibility>,
    mut history: Local<[Option<f32>; 2]>,
) {
    let Ok((camera, transform)) = cameras.single() else {
        return;
    };
    let frame_inverse = super::world::source_frame().inverse();
    let eye = frame_inverse.transform_point3(transform.translation());
    let requested = super::models::lod_fov_scale(camera);
    assert!(requested.is_finite() && requested > 0.);
    for (ramp, limit) in [1.25, 0.4].into_iter().enumerate() {
        let previous = history[ramp].unwrap_or(requested);
        history[ramp] = Some(if previous <= requested || previous / requested > limit {
            requested
        } else {
            previous
        });
    }
    let axes = Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    // Offscreen cells can still cast shadows or appear in reflections.
    let trace_offscreen = super::hybrid::enabled();
    for (mut instance, binding, sonar) in &mut instances {
        let (Some(model), Ok((mesh, no_culling))) =
            (models.get(&instance.model), meshes.get(binding.mesh))
        else {
            continue;
        };
        if no_culling {
            continue;
        }
        let pose = frame_inverse * mesh.to_matrix() * axes;
        let basis = Mat3::from_mat4(pose);
        let scale = basis
            .x_axis
            .length_squared()
            .max(basis.y_axis.length_squared())
            .max(basis.z_axis.length_squared())
            .sqrt();
        let center = pose.transform_point3(binding.bounds.center.into());
        let extents = basis.abs() * Vec3::from(binding.bounds.half_extents);
        let bounds = [(center - extents).to_array(), (center + extents).to_array()];
        let selected = if scale <= 0.
            || (!trace_offscreen
                && sonar.is_none_or(|actor| !actor.active)
                && world
                    .as_ref()
                    .is_some_and(|world| !visible.dynamic_visible(world, &bounds)))
        {
            None
        } else {
            assert!(scale.is_finite(), "Original scene model scale");
            let raw = eye.distance(pose.transform_point3(Vec3::ZERO)) / scale;
            let adjusted = raw * history[model.definition.lod_ramp_type].unwrap();
            super::models::source_lod(
                model.definition.lods.iter().map(|lod| lod.dist),
                adjusted,
                raw,
            )
        };
        if instance.lod != selected {
            instance.lod = selected;
        }
    }
}

// An attachment (e.g. a bottle on a dispenser) owns its own model, palette
// and lifetime. Never bind its skin or keep its meshes in the parent's bounds.
fn scene_members(
    root: Entity,
    children: &Query<&Children>,
    roots: &Query<&WorldAssetRoot>,
) -> Vec<Entity> {
    let mut members = Vec::new();
    let mut current = root;
    let mut next = 0;
    loop {
        if let Ok(kids) = children.get(current) {
            members.extend(kids.iter().filter(|&e| !roots.contains(e)));
        }
        let Some(&child) = members.get(next) else {
            return members;
        };
        current = child;
        next += 1;
    }
}

fn bind_native_bones<F: QueryFilter>(
    mut commands: Commands,
    instances: Query<
        (Entity, &AnimatedModelInstance, Has<NativePlacement>),
        (Without<NativeBoneBinding>, F),
    >,
    models: Res<Assets<AnimatedModel>>,
    inverse_bindposes: Res<Assets<SkinnedMeshInverseBindposes>>,
    children: Query<&Children>,
    roots: Query<&WorldAssetRoot>,
    skins: Query<&SkinnedMesh, Without<crate::maps::dead_air::stage::exports::Garment>>,
    meshes: Query<(), With<Mesh3d>>,
    names: Query<&Name>,
) {
    for (entity, instance, placed) in &instances {
        let Some(model) = models.get(&instance.model) else {
            continue;
        };
        let lod = instance.lod.expect("initial native scene LOD");
        assert!(
            lod < model.definition.lods.len(),
            "native scene LOD is missing"
        );
        let members = scene_members(entity, &children, &roots);
        let skinned = members
            .iter()
            .copied()
            .find_map(|e| skins.get(e).ok().map(|skin| (e, skin)));
        let Some((mesh, skin)) = skinned else {
            assert!(
                placed
                    || model.definition.lods[lod]
                        .surfaces
                        .iter()
                        .all(|surface| surface.blend_vertex_counts == [0; 4]),
                "blended native model must retain its Bevy skin"
            );
            let mesh = if placed {
                entity
            } else {
                members
                    .into_iter()
                    .find(|&e| meshes.contains(e))
                    .expect("native model instance must retain its Bevy mesh")
            };
            bind_if_current(
                &mut commands,
                entity,
                instance.model.id(),
                NativeBoneBinding {
                    mesh,
                    joints: Vec::new(),
                    inverse_bindposes: Handle::default(),
                    bounds_meshes: Vec::new(),
                    bounds: Aabb::from_min_max(
                        model.definition.bounds[0].into(),
                        model.definition.bounds[1].into(),
                    ),
                },
                NativeSkinPalette(vec![Mat4::IDENTITY; model.definition.bone_names.len()]),
            );
            continue;
        };
        let Some(bind) = inverse_bindposes.get(&skin.inverse_bindposes) else {
            continue;
        };
        assert_eq!(
            skin.joints.len(),
            model.definition.bone_names.len(),
            "native bone count must match the scene skin"
        );
        assert_eq!(
            bind.len(),
            skin.joints.len(),
            "incomplete scene inverse bind poses"
        );
        for (&joint, source_name) in skin.joints.iter().zip(&model.definition.bone_names) {
            assert_eq!(
                names.get(joint).expect("native joint name").as_str(),
                source_name,
                "native blend indices must use the scene's bone order"
            );
        }
        bind_if_current(
            &mut commands,
            entity,
            instance.model.id(),
            NativeBoneBinding {
                mesh,
                joints: skin.joints.clone(),
                inverse_bindposes: skin.inverse_bindposes.clone(),
                bounds_meshes: members
                    .into_iter()
                    .filter(|&e| meshes.contains(e))
                    .collect(),
                bounds: Aabb::from_min_max(
                    model.definition.bounds[0].into(),
                    model.definition.bounds[1].into(),
                ),
            },
            NativeSkinPalette(vec![Mat4::IDENTITY; skin.joints.len()]),
        );
    }
}

fn update_native_bounds(
    mut instances: Query<&mut NativeBoneBinding>,
    meshes: Query<(Ref<GlobalTransform>, Ref<Aabb>), With<Mesh3d>>,
) {
    for mut binding in &mut instances {
        if binding.bounds_meshes.is_empty() {
            continue;
        }
        let (mesh, _) = meshes.get(binding.mesh).expect("bound native mesh bounds");
        if mesh.affine().matrix3.determinant() == 0. {
            continue;
        }
        if !binding.is_added()
            && !binding.bounds_meshes.iter().any(|&entity| {
                let (pose, bounds) = meshes.get(entity).expect("bound native primitive bounds");
                pose.is_changed() || bounds.is_changed()
            })
        {
            continue;
        }
        let to_native =
            Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * mesh.to_matrix().inverse();
        let mut minimum = Vec3::splat(f32::INFINITY);
        let mut maximum = Vec3::splat(f32::NEG_INFINITY);
        for &entity in &binding.bounds_meshes {
            let (pose, bounds) = meshes.get(entity).expect("bound native primitive bounds");
            let matrix = to_native * pose.to_matrix();
            let center = matrix.transform_point3(bounds.center.into());
            let extents = Mat3::from_mat4(matrix).abs() * Vec3::from(bounds.half_extents);
            minimum = minimum.min(center - extents);
            maximum = maximum.max(center + extents);
        }
        let bounds = Aabb::from_min_max(minimum, maximum);
        if binding.bounds != bounds {
            binding.bounds = bounds;
        }
    }
}

fn source_skin_matrix(mesh_inverse: Mat4, joint: Mat4, inverse_bind: Mat4) -> Mat4 {
    // Bevy skin matrices already remove instance scale. Only the axis basis changes here.
    let skin = mesh_inverse * joint * inverse_bind;
    let source = |v: Vec4| Vec4::new(v.x, -v.z, v.y, v.w);
    Mat4::from_cols(
        source(skin.x_axis),
        -source(skin.z_axis),
        source(skin.y_axis),
        source(skin.w_axis),
    )
}

fn update_native_palettes(
    mut instances: Query<(
        &NativeBoneBinding,
        &mut NativeSkinPalette,
        Ref<InheritedVisibility>,
        Ref<AnimatedModelInstance>,
    )>,
    transforms: Query<Ref<GlobalTransform>>,
    inverse_bindposes: Res<Assets<SkinnedMeshInverseBindposes>>,
) {
    for (binding, mut palette, visibility, instance) in &mut instances {
        if !visibility.get() || instance.lod.is_none() || binding.joints.is_empty() {
            continue;
        }
        let mesh = transforms.get(binding.mesh).expect("bound native mesh");
        if mesh.affine().matrix3.determinant() == 0. {
            continue;
        }
        let refresh_all = palette.is_added()
            || visibility.is_changed()
            || instance.is_changed()
            || inverse_bindposes.is_changed()
            || mesh.is_changed();
        let mut skin = None;
        for (index, &joint) in binding.joints.iter().enumerate() {
            let joint = transforms.get(joint).expect("bound native bone");
            if !refresh_all && !joint.is_changed() {
                continue;
            }
            let (inverse_mesh, bind) = skin.get_or_insert_with(|| {
                let bind = inverse_bindposes
                    .get(&binding.inverse_bindposes)
                    .expect("bound inverse poses");
                (mesh.to_matrix().inverse(), bind)
            });
            let matrix = source_skin_matrix(*inverse_mesh, joint.to_matrix(), bind[index]);
            assert!(
                matrix.is_finite(),
                "native skin transform must be invertible"
            );
            if palette.0[index] != matrix {
                palette.0[index] = matrix;
            }
        }
    }
}

pub(crate) struct AnimatedModelPlugin;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AnimatedModelSystems {
    SelectLods,
    BindDraws,
}
impl Plugin for AnimatedModelPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<AnimatedModel>()
            .init_asset_loader::<AnimatedModelLoader>()
            .add_observer(load_native_instance)
            .add_observer(invalidate_native_instance)
            .add_systems(Update, bind_native_bones::<()>)
            // Bind newly spawned rounds in their first frame. Their whole
            // flight can fit in the wait for another update and asset pass.
            .add_systems(
                SpawnScene,
                (
                    bind_native_bones::<With<crate::projectiles::WeaponProjectile>>,
                    bind_animated_draws::<true, PendingDraws>,
                )
                    .chain()
                    .after(bevy::app::SceneSpawnerSystems::WorldInstanceSpawn),
            )
            .add_systems(
                PostUpdate,
                update_native_bounds
                    .after(bevy::camera::visibility::VisibilitySystems::CalculateBounds)
                    .before(select_lods),
            )
            .add_systems(
                PostUpdate,
                select_lods
                    .in_set(AnimatedModelSystems::SelectLods)
                    .after(bevy::transform::TransformSystems::Propagate)
                    .after(bevy::camera::CameraUpdateSystems)
                    .after(super::culling::update_visibility)
                    .before(AnimatedModelSystems::BindDraws),
            )
            .add_systems(
                PostUpdate,
                bind_animated_draws::<false, ()>
                    .in_set(AnimatedModelSystems::BindDraws)
                    .after(bevy::asset::AssetEventSystems)
                    .after(bevy::transform::TransformSystems::Propagate)
                    .after(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                    .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
                    .before(super::world::object_constants),
            )
            .add_systems(
                PostUpdate,
                update_native_palettes
                    // A camera cut can expose a stale pose in the same frame.
                    .after(select_lods)
                    .after(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            );
    }
}

fn invalidate_native_instance(
    event: On<Despawn<NativeMeshOwner>>,
    owners: Query<&NativeMeshOwner>,
    instances: Query<&NativeBoneBinding>,
    mut commands: Commands,
) {
    let owner = owners.get(event.entity).unwrap().0;
    if instances
        .get(owner)
        .is_ok_and(|binding| binding.mesh == event.entity)
    {
        commands.entity(owner).try_remove::<(
            NativeBoneBinding,
            NativeSkinPalette,
            AnimatedModelInstance,
            AnimatedDraws,
            DynamicLightingOrigin,
        )>();
    }
}

fn load_native_instance(
    event: On<WorldInstanceReady>,
    roots: Query<&WorldAssetRoot>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    server: Res<AssetServer>,
    definition: Option<Res<crate::assets::GameDefinition>>,
    mut commands: Commands,
) {
    let Some(definition) = definition else {
        return;
    };
    let Ok(root) = roots.get(event.entity) else {
        return;
    };
    if !scene_members(event.entity, &children, &roots)
        .into_iter()
        .any(|e| meshes.contains(e))
    {
        return;
    }
    if let Some(instance) = native_model_for_scene(&root.0, &definition, &server) {
        commands
            .entity(event.entity)
            .remove::<(
                NativeBoneBinding,
                NativeSkinPalette,
                AnimatedModelInstance,
                AnimatedDraws,
                DynamicLightingOrigin,
            )>()
            .insert(instance);
    }
}

pub(crate) fn native_model_for_scene(
    scene: &Handle<WorldAsset>,
    definition: &crate::assets::GameDefinition,
    server: &AssetServer,
) -> Option<AnimatedModelInstance> {
    let path = server.get_path(scene.id())?;
    let path = path.path().to_string_lossy();
    let name = path.strip_prefix("model_export/")?.strip_suffix(".glb")?;
    let (name, lod) = if let Some((model, lod)) = name.rsplit_once("_lod") {
        (model, lod.parse().expect("native model scene LOD number"))
    } else {
        (
            definition
                .scene_models
                .get(path.as_ref())
                .unwrap_or_else(|| panic!("Missing original model binding for {path}"))
                .model
                .as_str(),
            0,
        )
    };
    Some(AnimatedModelInstance {
        model: server.load(format!("model_export/{name}.native_model")),
        lod: Some(lod),
    })
}

#[derive(Component, Clone, Copy, ExtractComponent)]
#[extract_app(RenderApp)]
#[extract_component_filter(Or<(Changed<Self>, Changed<RenderEntity>)>)]
pub(crate) struct DynamicLightingOrigin(pub Vec3);

#[derive(Component)]
pub(super) struct AnimatedDraws {
    pub(super) model: AssetId<AnimatedModel>,
    pub(super) lod: usize,
    probe: usize,
    pub(super) surfaces: Vec<Entity>,
    pub(super) ray_geometry: Option<Arc<super::hybrid::animation::SkinGeometry>>,
    materials: BTreeMap<
        String,
        (
            Handle<super::native_model::NativeModelMaterial>,
            super::native::NativeWorldState,
        ),
    >,
}

/// Native camera-pass surfaces currently bound to this instance. Mesh3d alone
/// is only the source geometry and does not establish a native draw binding.
#[cfg(feature = "dev-tools")]
pub(crate) fn surface_counts(world: &World, instance: Entity) -> (usize, usize) {
    let Some(draws) = world.get::<AnimatedDraws>(instance) else {
        return (0, 0);
    };
    let mut count = 0;
    let mut visible = 0;
    for &entity in &draws.surfaces {
        if world
            .get::<super::native_model::NativeModelSurface>(entity)
            .is_some()
        {
            count += 1;
            visible += usize::from(
                world
                    .get::<InheritedVisibility>(entity)
                    .is_some_and(|v| v.get()),
            );
        }
    }
    (count, visible)
}

// Retry hidden rigs if reflection data arrived after their bone binding.
// World models still wait for culling and LOD selection.
type PendingDraws = (
    Without<AnimatedDraws>,
    Or<(
        With<crate::presentation::Rig>,
        With<super::native_weapon_view::NativeWeaponViewOwner>,
        With<crate::projectiles::WeaponProjectile>,
    )>,
);

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ViewmodelReadiness<'w, 's> {
    models: Query<'w, 's, Option<&'static AnimatedDraws>, With<AnimatedModelInstance>>,
    materials: Option<Res<'w, Assets<super::native_model::NativeModelMaterial>>>,
    probes: Option<Res<'w, super::reflection::ReflectionWorld>>,
    server: Res<'w, AssetServer>,
}

impl ViewmodelReadiness<'_, '_> {
    pub(crate) fn ready(&self, entity: Entity) -> bool {
        // Synthetic animation players and meshless rigs have no native draw.
        let (Some(materials), Some(_), Ok(draws)) =
            (&self.materials, &self.probes, self.models.get(entity))
        else {
            return true;
        };
        // Wait only for in-flight texture requests. Procedural textures and
        // fallback handles have no asset-server load to finish.
        draws.is_some_and(|draws| {
            draws.materials.values().all(|(handle, _)| {
                materials.get(handle).is_none_or(|m| {
                    m.images()
                        .all(|image| !self.server.load_state(image.id()).is_loading())
                })
            })
        })
    }
}

fn bind_animated_draws<const EARLY: bool, F: QueryFilter>(
    mut commands: Commands,
    camo: Option<Res<crate::presentation::camo::PackMaterials>>,
    models: Res<Assets<AnimatedModel>>,
    changed_models: Query<(), AssetChanged<AnimatedModelInstance>>,
    probes: Option<Res<super::reflection::ReflectionWorld>>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<super::native_model::NativeModelMaterial>>,
    mut instances: Query<
        (
            Entity,
            &AnimatedModelInstance,
            Ref<NativeBoneBinding>,
            &GlobalTransform,
            Ref<InheritedVisibility>,
            Option<&mut AnimatedDraws>,
            Option<&mut DynamicLightingOrigin>,
            Has<crate::presentation::camo::PackCamo>,
        ),
        F,
    >,
    sonar_actors: Query<&super::native_sonar::NativeSonarActor>,
    meshes: Query<(
        &GlobalTransform,
        &InheritedVisibility,
        Option<&RenderLayers>,
        Has<NoFrustumCulling>,
    )>,
    mut draw_bounds: Query<&mut Aabb>,
) {
    let Some(probes) = probes else {
        return;
    };
    let source_frame = super::world::source_frame().inverse();
    let axes = Transform::from_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
    for (
        entity,
        instance,
        binding,
        root_transform,
        visibility,
        mut draws,
        lighting_origin,
        packed,
    ) in &mut instances
    {
        if !EARLY && !visibility.get() {
            continue;
        }
        let Some(lod) = instance.lod else {
            if let Some(draws) = draws.as_ref() {
                for &surface in &draws.surfaces {
                    commands.entity(surface).try_despawn();
                }
                commands.entity(entity).remove::<AnimatedDraws>();
            }
            continue;
        };
        let Some(model) = models.get(&instance.model) else {
            continue;
        };
        let Ok((mesh_transform, mesh_visibility, layers, no_culling)) = meshes.get(binding.mesh)
        else {
            continue;
        };
        let origin = source_frame.transform_point3(root_transform.translation());
        let origin_changed = lighting_origin
            .as_ref()
            .is_none_or(|current| current.0 != origin);
        if origin_changed {
            if let Some(mut current) = lighting_origin {
                current.0 = origin;
            } else {
                commands
                    .entity(entity)
                    .insert(DynamicLightingOrigin(origin));
            }
        }
        let probe = draws
            .as_ref()
            .filter(|_| !origin_changed && !probes.is_changed())
            .map_or_else(|| probes.select(origin), |draws| draws.probe);
        if (binding.is_changed() || visibility.is_changed())
            && let Some(draws) = draws.as_ref()
        {
            for &surface in &draws.surfaces {
                draw_bounds
                    .get_mut(surface)
                    .expect("native draw bounds")
                    .set_if_neq(binding.bounds);
            }
        }
        let reusable = draws.as_mut().filter(|d| {
            d.model == instance.model.id()
                && (d.is_added() || (!changed_models.contains(entity) && !probes.is_changed()))
        });
        let same_lod = reusable.as_ref().is_some_and(|d| d.lod == lod);
        let mut draw_materials = BTreeMap::new();
        let mut previous = BTreeMap::new();
        if let Some(current) = reusable {
            if current.probe == probe {
                if same_lod {
                    continue;
                }
                draw_materials = std::mem::take(&mut current.materials);
            } else {
                previous = std::mem::take(&mut current.materials);
            }
        }
        let pack = packed.then(|| {
            camo.as_deref()
                .expect("Pack-a-Punch materials for upgraded weapons")
        });
        let (probe_image, sh) = probes.actor_sky.clone().unwrap_or_else(|| {
            let source = &probes.probes[probe];
            (
                super::material::image(&server, &source.reflection_image),
                std::array::from_fn(|i| Vec4::from_slice(&source.lighting_sh[i * 4..i * 4 + 4])),
            )
        });
        let mut surfaces = Vec::new();
        for (index, surface) in model.definition.lods[lod].surfaces.iter().enumerate() {
            let source = &model.materials[&surface.material_file];
            if !source.has_camera_pass() {
                continue;
            }
            let (material, state) = draw_materials
                .entry(surface.material_file.clone())
                .or_insert_with(|| {
                    let (material, state) = if let Some(pack) = pack {
                        pack.bind(&surface.material, source, &server, probe_image.clone())
                    } else {
                        source.model(&server, probe_image.clone())
                    }
                    .unwrap_or_else(|e| {
                        panic!(
                            "Animated model {:?} surface {}: {e}",
                            instance.model.id(),
                            surface.material
                        )
                    });
                    // Each instance owns its handles. A new handle here, after
                    // asset events, would leave the surface unbound for one frame.
                    let handle = if let Some((handle, _)) = previous.remove(&surface.material_file)
                    {
                        *materials.get_mut(&handle).expect("bound model material") = material;
                        handle
                    } else {
                        materials.add(material)
                    };
                    (handle, state)
                });
            if same_lod {
                continue;
            }
            let mut draw = commands.spawn((
                ChildOf(binding.mesh),
                axes,
                mesh_transform.mul_transform(axes),
                Visibility::Inherited,
                *mesh_visibility,
                layers.cloned().unwrap_or_default(),
                binding.bounds,
                super::world::WorldSurfaceLighting(sh),
                super::native_model::NativeModelSurface {
                    pass: source.world_pass(),
                    sort_key: (surface.material_draw_surf, index as u32),
                    vertex_lighting: None,
                    geometry: super::native_model::ModelGeometry::Animated {
                        model: instance.model.clone(),
                        instance: entity,
                        lod,
                        surface: index,
                    },
                    material: material.clone(),
                    state: *state,
                    primary_byte_offset: 0,
                    first_index: surface.first_index,
                    index_count: surface.tri_count * 3,
                    placement: entity,
                    colors_index: 0,
                    visibility: 0,
                },
            ));
            if let Ok(actor) = sonar_actors.get(entity) {
                draw.insert(super::native_sonar::NativeSonarSurfaceOwner(actor.owner));
            }
            if no_culling {
                draw.insert(NoFrustumCulling);
            }
            surfaces.push(draw.id());
        }
        if let Some(mut current) = draws {
            if same_lod {
                for &surface in &current.surfaces {
                    commands
                        .entity(surface)
                        .insert(super::world::WorldSurfaceLighting(sh));
                }
                current.materials = draw_materials;
                current.probe = probe;
                continue;
            }
            for &surface in &current.surfaces {
                commands.entity(surface).try_despawn();
            }
        }
        let ray_geometry = super::hybrid::animation::SkinGeometry::new(
            model,
            lod,
            binding.joints.is_empty(),
            |file| {
                let (material, state) = &draw_materials[file];
                (material.id(), state.alpha_cutoff)
            },
        );
        commands.entity(entity).insert(AnimatedDraws {
            model: instance.model.id(),
            lod,
            probe,
            surfaces,
            ray_geometry,
            materials: draw_materials,
        });
    }
}

#[test]
fn replacing_a_weapon_during_binding_never_leaves_an_orphaned_mesh_or_palette() {
    for removed in 0..4 {
        let mut world = World::new();
        let model = Handle::<AnimatedModel>::default();
        let id = model.id();
        let owner = world
            .spawn(AnimatedModelInstance {
                model,
                lod: Some(0),
            })
            .id();
        let mesh = world.spawn_empty().id();
        let joint = world.spawn_empty().id();
        let mut commands = world.commands();
        if removed < 3 {
            commands.entity([owner, mesh, joint][removed]).despawn();
        } else {
            commands.entity(owner).remove::<AnimatedModelInstance>();
        }
        bind_if_current(
            &mut commands,
            owner,
            id,
            NativeBoneBinding {
                mesh,
                joints: vec![joint],
                inverse_bindposes: default(),
                bounds_meshes: vec![mesh],
                bounds: Aabb::default(),
            },
            NativeSkinPalette(vec![Mat4::IDENTITY]),
        );
        world.flush();
        assert!(world.get::<NativeBoneBinding>(owner).is_none());
        assert!(world.get::<NativeSkinPalette>(owner).is_none());
        assert!(world.get::<NativeMeshOwner>(mesh).is_none());
    }
}

#[test]
fn rigid_scene_models_retain_their_authored_mesh_and_identity_palette() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    world.init_resource::<Assets<SkinnedMeshInverseBindposes>>();
    let mut assets = Assets::<AnimatedModel>::default();
    let model = assets.add(AnimatedModel {
        definition: ModelDefinition {
            bounds: [[-1.; 3], [1.; 3]],
            bone_names: vec!["root".into()],
            root_bone_count: 1,
            lod_ramp_type: 0,
            lods: vec![ModelLod {
                dist: 250.,
                surfaces: Vec::new(),
            }],
            vertices_file: String::new(),
            indices_file: String::new(),
            blends_file: String::new(),
            bind_file: String::new(),
        },
        vertices: default(),
        indices: default(),
        blends: default(),
        bind: default(),
        materials: default(),
    });
    world.insert_resource(assets);
    let root = world
        .spawn(AnimatedModelInstance {
            model,
            lod: Some(0),
        })
        .id();
    // A separately spawned skinned scene must not supply this rigid model's
    // bones, even if the attachment was loaded before the base scene.
    let attachment = world.spawn((ChildOf(root), WorldAssetRoot(default()))).id();
    world.spawn((
        ChildOf(attachment),
        Mesh3d::default(),
        SkinnedMesh {
            inverse_bindposes: default(),
            joints: vec![attachment; 3],
        },
    ));
    let mesh = world.spawn((ChildOf(root), Mesh3d::default())).id();
    world.run_system_once(bind_native_bones::<()>).unwrap();
    assert_eq!(world.get::<NativeBoneBinding>(root).unwrap().mesh, mesh);
    assert_eq!(world.get::<NativeMeshOwner>(mesh).unwrap().0, root);
    assert_eq!(
        world.get::<NativeSkinPalette>(root).unwrap().0,
        [Mat4::IDENTITY]
    );
}
