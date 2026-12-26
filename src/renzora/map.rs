//! Editable, source-indexed map geometry. A placement is one object, not one
//! object per material pass or LOD. The renderer owns the packed buffers.
//! The editor owns transforms, names, hierarchy, selection and undo.
use super::LevelPreview;
use crate::{
    GameState,
    assets::GameDefinition,
    rendering::{
        culling::BspSurface,
        models::StaticModelInstance,
        native::NativeWorldSurface,
        native_water::NativeWaterSurface,
        picking::{self, PickingGeometry},
        world::{EditedPlacement, NativeCopy, duplicate_draw, source_frame},
    },
};
use bevy::{
    camera::primitives::{Aabb, MeshAabb},
    ecs::entity::{ComponentCloneCtx, SourceComponent},
    picking::mesh_picking::ray_cast::{RayCastBackfaces, SimplifiedMesh},
    platform::collections::{HashMap, HashSet},
    prelude::*,
    transform::TransformSystems,
};
use serde::{Deserialize, Serialize};

/// Export indices are stable across sessions, unlike Bevy entity ids.
#[derive(Component, Reflect, Serialize, Deserialize, Debug, Clone, Copy, Hash, Eq, PartialEq)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
#[component(clone_behavior = Custom(clone_placement))]
pub enum SourceMesh {
    Model(u32),
    Surface(u32),
    ModelCopy(u32),
    SurfaceCopy(u32),
}

impl SourceMesh {
    pub(super) fn source(self) -> Self {
        match self {
            Self::ModelCopy(i) => Self::Model(i),
            Self::SurfaceCopy(i) => Self::Surface(i),
            key => key,
        }
    }

    fn copy(self) -> Self {
        match self {
            Self::Model(i) | Self::ModelCopy(i) => Self::ModelCopy(i),
            Self::Surface(i) | Self::SurfaceCopy(i) => Self::SurfaceCopy(i),
        }
    }
}

// Renzora records the duplicate's undo snapshot immediately after Bevy
// clones it. Give the new object a distinct role before that snapshot.
// The regular SceneEntityId identifies individual copies across saves.
fn clone_placement(source: &SourceComponent, ctx: &mut ComponentCloneCtx) {
    if let Some(key) = source.read::<SourceMesh>() {
        ctx.write_target_component(key.copy());
    }
}

#[derive(Component, Reflect, Serialize, Deserialize, Clone, Copy, Hash, Eq, PartialEq)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
#[component(clone_behavior = Ignore)]
pub struct MapGroup {
    models: bool,
    block: Option<u32>,
}

/// A missing generated item is different from one that was never edited.
#[derive(Component, Reflect, Serialize, Deserialize, Clone, Default)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
#[component(clone_behavior = Ignore)]
struct DeletedMeshes(Vec<SourceMesh>);

#[derive(Component, Reflect, Serialize, Deserialize, Clone, Default)]
#[reflect(Component, Default, Serialize, Deserialize)]
#[type_path = "origins"]
#[component(clone_behavior = Ignore)]
pub struct PlayerStart;

pub(super) fn register(app: &mut App) {
    app.register_type::<SourceMesh>()
        .register_type::<MapGroup>()
        .register_type::<DeletedMeshes>()
        .register_type::<PlayerStart>();
}

pub(super) fn install_game(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        apply_scene.before(crate::session::SessionSetup::Initialize),
    )
    .add_systems(PostUpdate, update_draws.before(TransformSystems::Propagate));
}

pub(super) fn install_editor(app: &mut App) {
    app.add_observer(removed_placement)
        .add_observer(restored_placement)
        .add_systems(
            PostUpdate,
            (
                populate.after(picking::retain_geometry),
                bind_items,
                update_draws,
            )
                .chain()
                .before(TransformSystems::Propagate)
                .run_if(in_state(GameState::StartingSession)),
        );
}

#[derive(Clone, Copy)]
struct Draw {
    entity: Entity,
    original: Transform,
    pivot: Option<Vec3>,
}

impl Draw {
    fn model(entity: Entity, pose: Transform) -> Self {
        Self {
            entity,
            original: pose,
            pivot: None,
        }
    }

    fn surface(entity: Entity, bounds: &Aabb) -> Self {
        let center = source_frame().transform_point3(bounds.center.into());
        Self {
            entity,
            original: Transform::from_translation(center),
            pivot: Some(center),
        }
    }

    fn native_pose(&self, pose: Transform) -> Transform {
        match self.pivot {
            None => pose,
            Some(center) => {
                // BSP vertices have absolute coordinates. Scale and rotate
                // around this surface's pivot before restoring the source axes.
                let frame = Transform::from_matrix(source_frame());
                Transform {
                    translation: pose.translation - pose.rotation * (pose.scale * center),
                    rotation: pose.rotation * frame.rotation,
                    scale: frame.scale * pose.scale.xzy(),
                }
            }
        }
    }

    fn bind(mut self, commands: &mut Commands, key: SourceMesh) -> Bound {
        let source = self.entity;
        if key != key.source() {
            self.entity = duplicate_draw(commands, source);
        }
        Bound { draw: self, source }
    }

    fn apply(self, commands: &mut Commands, pose: Transform, hidden: bool, copy: bool) {
        let mut entity = commands.entity(self.entity);
        entity.try_insert((
            self.native_pose(pose),
            if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
        if copy || hidden || pose != self.original {
            entity.try_insert(EditedPlacement);
        } else {
            entity.try_remove::<EditedPlacement>();
        }
    }
}

/// Bind only the saved overrides. A copied placement shares source data
/// while owning its own transform, lifetime, physics and render object.
fn apply_scene(
    mut commands: Commands,
    mut definition: ResMut<GameDefinition>,
    starts: Query<&GlobalTransform, With<PlayerStart>>,
    deleted: Query<&DeletedMeshes, With<LevelPreview>>,
    edits: Query<(Entity, &SourceMesh, Option<&Bound>)>,
    models: Query<(Entity, &StaticModelInstance), Without<NativeCopy>>,
    surfaces: Query<(Entity, &BspSurface, &Aabb), Without<NativeCopy>>,
) {
    if let Ok(start) = starts.single() {
        definition.spawn = start.translation().to_array();
        definition.yaw = start.rotation().to_euler(EulerRot::YXZ).0;
    }
    let mut wanted: HashSet<_> = edits.iter().map(|(_, key, _)| key.source()).collect();
    for list in &deleted {
        wanted.extend(list.0.iter().copied());
    }
    if wanted.is_empty() {
        return;
    }
    let mut sources = HashMap::<_, _>::default();
    for (entity, model) in &models {
        let key = SourceMesh::Model(model.source_index);
        if wanted.remove(&key) {
            sources.insert(key, Draw::model(entity, model.source_pose));
        }
    }
    for (entity, surface, bounds) in &surfaces {
        let key = SourceMesh::Surface(surface.0 as u32);
        if wanted.remove(&key) {
            sources.insert(key, Draw::surface(entity, bounds));
        }
    }
    if !wanted.is_empty() {
        warn!("{} authored meshes missing from this export", wanted.len());
    }
    let mut applied = 0;
    for (entity, &key, bound) in &edits {
        if let Some(&draw) = sources.get(&key.source()) {
            // Session restarts retain the native world. Keep existing copies
            // while their source is still the same live entity.
            if bound.is_none_or(|b| b.source != draw.entity) {
                let binding = draw.bind(&mut commands, key);
                commands.entity(entity).insert(binding);
            }
            applied += 1;
        }
    }
    for list in &deleted {
        for key in &list.0 {
            if let Some(draw) = sources.get(key) {
                draw.apply(&mut commands, draw.original, true, false);
                applied += 1;
            }
        }
    }
    info!("Applied {applied} authored mesh edits");
}

struct Item {
    draw: Draw,
    picking: Handle<Mesh>,
    bounds: Aabb,
}

#[derive(Component, Default)]
struct Catalog {
    items: HashMap<SourceMesh, Item>,
}

impl Catalog {
    // Deleted items have no authoring entity, so the binding pass will never
    // see them. Restore their native visibility before the first render.
    fn hide_deleted(&self, commands: &mut Commands, deleted: &DeletedMeshes) {
        for key in &deleted.0 {
            if let Some(item) = self.items.get(key) {
                item.draw.apply(commands, item.draw.original, true, false);
            }
        }
    }
}

#[derive(Component)]
struct Bound {
    source: Entity,
    draw: Draw,
}

impl Bound {
    fn is_copy(&self) -> bool {
        self.draw.entity != self.source
    }
}

/// Baseline for regenerated objects only. This never enters the scene or
/// duplicate snapshots. Authored entities are always saved.
#[derive(Component)]
struct Generated {
    name: Name,
    parent: Entity,
}

impl Generated {
    fn under(parent: Entity, name: Name) -> impl Bundle {
        (ChildOf(parent), name.clone(), Self { parent, name })
    }
}

/// Renzora asks the editor bundle to filter the final entity list for both
/// file and in-memory saves. No per-frame scene diff, out-of-scene lifetime
/// flags or one-frame race between editing and saving.
pub fn retain_authored(world: &World, entities: &mut Vec<Entity>) {
    use std::any::TypeId;
    let registry = world.resource::<AppTypeRegistry>().read();
    let mut extra = HashMap::<_, _>::default();
    let mut keep = HashSet::<_>::default();
    // Alpha8's scene ids, render state and picking helpers are infrastructure.
    // Any added authored component (body, collider, script, etc.) is an edit.
    let standard = [
        TypeId::of::<Name>(),
        TypeId::of::<ChildOf>(),
        TypeId::of::<Children>(),
        TypeId::of::<Transform>(),
        TypeId::of::<GlobalTransform>(),
        TypeId::of::<Visibility>(),
        TypeId::of::<InheritedVisibility>(),
        TypeId::of::<ViewVisibility>(),
        TypeId::of::<SourceMesh>(),
        TypeId::of::<MapGroup>(),
        TypeId::of::<renzora_scene_api::SceneEntityId>(),
        TypeId::of::<renzora_scene_api::SiblingIndex>(),
        TypeId::of::<Aabb>(),
        TypeId::of::<SimplifiedMesh>(),
        TypeId::of::<RayCastBackfaces>(),
    ];
    for &entity in entities.iter() {
        if let Some(generated) = world.get::<Generated>(entity) {
            let entity_ref = world.entity(entity);
            let archetype = entity_ref.archetype();
            let has_extra = *extra.entry(archetype.id()).or_insert_with(|| {
                archetype.components().iter().any(|&id| {
                    world
                        .components()
                        .get_info(id)
                        .and_then(|info| info.type_id())
                        .is_some_and(|ty| {
                            !standard.contains(&ty)
                                && registry
                                    .get(ty)
                                    .is_some_and(|r| r.data::<ReflectComponent>().is_some())
                        })
                })
            });
            let source = world
                .get::<Bound>(entity)
                .map_or(Transform::IDENTITY, |b| b.draw.original);
            if !has_extra
                && world.get::<Name>(entity) == Some(&generated.name)
                && world.get::<ChildOf>(entity).map(ChildOf::parent) == Some(generated.parent)
                && world.get::<Transform>(entity) == Some(&source)
                && world.get::<Visibility>(entity) == Some(&Visibility::Inherited)
                && !transformed_parent(world, generated.parent)
            {
                continue;
            }
        }
        let mut cursor = entity;
        while keep.insert(cursor) {
            let Some(parent) = world.get::<ChildOf>(cursor) else {
                break;
            };
            cursor = parent.parent();
        }
    }
    entities.retain(|e| keep.contains(e));
}

// A moved or hidden branch also affects the original meshes in Play. Include
// its descendants so they follow the same hierarchy in the game.
fn transformed_parent(world: &World, mut entity: Entity) -> bool {
    loop {
        if world
            .get::<Transform>(entity)
            .is_some_and(|t| *t != Transform::IDENTITY)
            || world.get::<Visibility>(entity) == Some(&Visibility::Hidden)
        {
            return true;
        }
        let Some(parent) = world.get::<ChildOf>(entity) else {
            return false;
        };
        entity = parent.parent();
    }
}

/// Reuse the same hierarchy and sanitized names when bringing back a deleted
/// source. An entire group may have been deleted or omitted from a sparse save.
fn source_home(
    commands: &mut Commands,
    root: Entity,
    key: SourceMesh,
    source_name: &Name,
    folders: &mut HashMap<MapGroup, Entity>,
) -> (Entity, Name) {
    let (models, index, label) = match key.source() {
        SourceMesh::Model(i) => (true, i, "static_models"),
        SourceMesh::Surface(i) => (false, i, "world_surfaces"),
        _ => unreachable!("Only exported geometry is generated"),
    };
    let block = index / 128 * 128;
    let mut parent = root;
    for section in [None, Some(block)] {
        let group = MapGroup {
            models,
            block: section,
        };
        parent = *folders.entry(group).or_insert_with(|| {
            let name = match section {
                None => Name::new(label),
                Some(start) => Name::new(format!("{label}_{start:05}_{:05}", start + 127)),
            };
            commands
                .spawn((
                    group,
                    Generated::under(parent, name),
                    Transform::IDENTITY,
                    Visibility::Inherited,
                ))
                .id()
        });
    }
    let name = Name::new(renzora_scene_api::sanitize_id(&format!(
        "{}_{index:05}",
        source_name.as_str()
    )));
    (parent, name)
}

impl SourceMesh {
    /// Authored transforms are local to their current parent. Leave parent
    /// transforms, visibility and any custom components alone when resetting.
    pub fn original_pose(world: &World, entity: Entity) -> Option<Transform> {
        Some(world.get::<Bound>(entity)?.draw.original)
    }

    pub fn deleted(world: &World, level: Entity) -> &[Self] {
        world
            .get::<DeletedMeshes>(level)
            .map_or(&[], |d| d.0.as_slice())
    }

    pub fn source_name(self, world: &World, level: Entity) -> Option<&str> {
        let draw = world.get::<Catalog>(level)?.items.get(&self.source())?.draw;
        world.get::<Name>(draw.entity).map(Name::as_str)
    }

    /// Recreate only a deleted original, never another copy. Its draw has
    /// remained hidden and retains the immutable exported placement.
    pub fn restore(self, world: &mut World, level: Entity) -> Option<Entity> {
        if self != self.source() || !Self::deleted(world, level).contains(&self) {
            return None;
        }
        let draw = world.get::<Catalog>(level)?.items.get(&self)?.draw;
        let source_name = world.get::<Name>(draw.entity)?.clone();
        let mut folders = world
            .query::<(Entity, &MapGroup)>()
            .iter(world)
            .map(|(entity, group)| (*group, entity))
            .collect();
        let (parent, name) = source_home(
            &mut world.commands(),
            level,
            self,
            &source_name,
            &mut folders,
        );
        world.flush();
        // Add SourceMesh first so the same observer that handles native Undo
        // consumes the tombstone. Generated is an editor baseline, never saved.
        let id = world
            .spawn((
                ChildOf(parent),
                name.clone(),
                self,
                draw.original,
                Visibility::Inherited,
            ))
            .insert(Generated { parent, name })
            .id();
        Some(id)
    }
}

fn populate(
    mut commands: Commands,
    level: Query<
        (Entity, Option<&DeletedMeshes>),
        (With<super::viewport::PreviewOwner>, Without<Catalog>),
    >,
    definition: Option<Res<GameDefinition>>,
    starts: Query<(), With<PlayerStart>>,
    models: Query<(Entity, &StaticModelInstance, &Name), Without<NativeCopy>>,
    surfaces: Query<
        (
            Entity,
            &BspSurface,
            &Name,
            &Aabb,
            Option<&NativeWorldSurface>,
            Option<&NativeWaterSurface>,
        ),
        Without<NativeCopy>,
    >,
    authored: Query<&SourceMesh>,
    groups: Query<(Entity, &MapGroup)>,
    mut geometry: ResMut<PickingGeometry>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Ok((root, removed)), Some(definition)) = (level.single(), definition) else {
        return;
    };
    if models.is_empty() || surfaces.is_empty() {
        return;
    }
    if starts.is_empty() {
        commands.spawn((
            Name::new("player_start"),
            ChildOf(root),
            PlayerStart,
            Transform::from_translation(Vec3::from_array(definition.spawn))
                .with_rotation(Quat::from_rotation_y(definition.yaw)),
            Visibility::Inherited,
        ));
    }
    let mut catalog = Catalog::default();
    let mut skip: HashSet<_> = authored.iter().copied().collect();
    if let Some(removed) = removed {
        skip.extend(removed.0.iter().copied());
    }
    let mut folders: HashMap<_, _> = groups.iter().map(|(e, group)| (*group, e)).collect();
    // Build bounded subtrees so expanding one branch never instantiates
    // fourteen thousand rows. The top two groups are searchable by kind.
    let mut add = |key: SourceMesh, draw: Draw, name: &Name, picking: Handle<Mesh>, bounds| {
        catalog.items.insert(
            key,
            Item {
                draw,
                picking,
                bounds,
            },
        );
        if skip.contains(&key) {
            return;
        }
        let (parent, name) = source_home(&mut commands, root, key, name, &mut folders);
        commands.spawn((
            Generated::under(parent, name),
            key,
            draw.original,
            Visibility::Inherited,
        ));
    };
    let mut shared = HashMap::<&str, (Handle<Mesh>, Aabb)>::default();
    for (entity, model, name) in &models {
        let (mesh, bounds) = shared.entry(name.as_str()).or_insert_with(|| {
            let mesh = picking::mesh_for_model(model, &geometry);
            let bounds = mesh.get_aabb().unwrap_or_default();
            (meshes.add(mesh), bounds)
        });
        add(
            SourceMesh::Model(model.source_index),
            Draw::model(entity, model.source_pose),
            name,
            mesh.clone(),
            *bounds,
        );
    }
    for (entity, surface, name, bounds, material, water) in &surfaces {
        let mesh = picking::mesh_for_world(material, water, bounds, &geometry);
        let local = mesh.get_aabb().unwrap_or_default();
        add(
            SourceMesh::Surface(surface.0 as u32),
            Draw::surface(entity, bounds),
            name,
            meshes.add(mesh),
            local,
        );
    }
    // Catalog owns the compact CPU meshes used by picking and undo. The
    // packed streams need only survive until those meshes are built.
    geometry.release();
    info!(
        "Origins editable map: {} props, {} world surfaces, {} shared model meshes",
        models.iter().len(),
        surfaces.iter().len(),
        shared.len()
    );
    if let Some(removed) = removed {
        catalog.hide_deleted(&mut commands, removed);
    }
    commands
        .entity(root)
        .insert(catalog)
        .insert_if_new(DeletedMeshes::default());
}

/// Reattach non-serializable render handles on load and after an undo.
fn bind_items(
    mut commands: Commands,
    level: Query<&Catalog>,
    items: Query<(Entity, &SourceMesh), Without<Bound>>,
) {
    let Ok(catalog) = level.single() else { return };
    for (entity, &key) in &items {
        let Some(item) = catalog.items.get(&key.source()) else {
            continue;
        };
        let binding = item.draw.bind(&mut commands, key);
        commands.entity(entity).insert((
            binding,
            SimplifiedMesh(item.picking.clone()),
            RayCastBackfaces,
            item.bounds,
        ));
    }
}

// Observers run synchronously. A delete, undo or redo followed in the same
// frame by Play, Save or a tab switch must already have the right tombstone.
fn removed_placement(
    event: On<Remove<SourceMesh>>,
    mut commands: Commands,
    items: Query<(&SourceMesh, Option<&Bound>)>,
    mut level: Query<(&Catalog, &mut DeletedMeshes)>,
) {
    let Ok((key, binding)) = items.get(event.entity) else {
        return;
    };
    if *key != key.source() {
        if let Some(binding) = binding {
            commands.entity(binding.draw.entity).try_despawn();
        }
    } else if let Ok((catalog, mut deleted)) = level.single_mut()
        && let Some(item) = catalog.items.get(key)
        && binding.is_none_or(|b| b.source == item.draw.entity)
    {
        // Undo and redo may both run before bind_items has a chance to
        // restore the render handle. The catalog is authoritative here.
        item.draw
            .apply(&mut commands, item.draw.original, true, false);
        deleted.0.push(*key);
    }
}

fn restored_placement(
    event: On<Add<SourceMesh>>,
    items: Query<&SourceMesh, Without<Generated>>,
    mut level: Query<&mut DeletedMeshes, With<Catalog>>,
) {
    if let Ok(key) = items.get(event.entity)
        && let Ok(mut deleted) = level.single_mut()
        && let Some(index) = deleted.0.iter().position(|d| d == key)
    {
        deleted.0.swap_remove(index);
    }
}

// Both hosts follow the authored transform. This includes ordinary parents,
// physics-driven movement, and changing visibility after a match starts.
fn update_draws(
    mut commands: Commands,
    items: Query<
        (&Bound, &Transform, &Visibility, Option<&ChildOf>),
        Or<(
            Added<Bound>,
            Changed<Transform>,
            Changed<Visibility>,
            Changed<ChildOf>,
            Changed<GlobalTransform>,
            Changed<InheritedVisibility>,
        )>,
    >,
    parents: Query<(Option<&Transform>, Option<&Visibility>, Option<&ChildOf>)>,
    native: Query<(&Visibility, Has<EditedPlacement>)>,
) {
    for (binding, transform, visibility, parent) in &items {
        // Follow all parents before transform propagation, so native draws
        // and picking meshes share a pose in the same frame. Preserve the
        // exact source transform when there are no transformed ancestors.
        let mut world = None;
        let mut inherited = *visibility;
        let mut next = parent.map(ChildOf::parent);
        while let Some(cursor) = next {
            let Ok((local, vis, ancestor)) = parents.get(cursor) else {
                break;
            };
            if let Some(local) = local.filter(|t| **t != Transform::IDENTITY) {
                world = Some(
                    GlobalTransform::from(*local)
                        * world.unwrap_or(GlobalTransform::from(*transform)),
                );
            }
            if inherited == Visibility::Inherited {
                inherited = vis.copied().unwrap_or_default();
            }
            next = ancestor.map(ChildOf::parent);
        }
        let pose = world.map_or(*transform, |global| global.compute_transform());
        let hidden = inherited == Visibility::Hidden;
        let draw = binding.draw;
        if !binding.is_copy()
            && pose == draw.original
            && !hidden
            && matches!(native.get(draw.entity), Ok((Visibility::Inherited, false)))
        {
            continue;
        }
        draw.apply(&mut commands, pose, hidden, binding.is_copy());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renzora_bsn::{
        DynamicSceneBuilder,
        bsn::{BsnSerializer, SceneSerializer},
    };

    #[test]
    fn brush_scales_and_rotates_around_its_local_pivot() {
        let bounds = Aabb::from_min_max(Vec3::new(200., 800., 10.), Vec3::new(220., 820., 40.));
        let draw = Draw::surface(Entity::PLACEHOLDER, &bounds);
        let origin = Vec3::from(bounds.center);
        let pose = Transform::from_xyz(-7., 4., 86.)
            .with_rotation(Quat::from_rotation_y(1.5))
            .with_scale(Vec3::new(1., 2., 3.));
        let native = draw.native_pose(pose);
        for delta in [Vec3::ZERO, Vec3::X * 8., Vec3::Y * 3., Vec3::Z * 2.] {
            let expected = pose.transform_point(source_frame().transform_vector3(delta));
            assert!(
                native
                    .transform_point(origin + delta)
                    .abs_diff_eq(expected, 0.0001)
            );
        }
    }

    #[test]
    fn editing_a_generated_mesh_promotes_its_branch_and_undo_restores_its_draw() {
        let mut app = App::new();
        register(&mut app);
        app.add_observer(removed_placement)
            .add_observer(restored_placement)
            .add_systems(Update, (bind_items, update_draws).chain());
        let w = app.world_mut();
        let key = SourceMesh::Model(15);
        let target = w.spawn((Transform::IDENTITY, Visibility::Inherited)).id();
        let mut catalog = Catalog::default();
        catalog.items.insert(
            key,
            Item {
                draw: Draw::model(target, Transform::IDENTITY),
                bounds: default(),
                picking: default(),
            },
        );
        let root = w
            .spawn((
                LevelPreview,
                catalog,
                DeletedMeshes::default(),
                Visibility::Inherited,
            ))
            .id();
        let folder = w
            .spawn((
                MapGroup {
                    models: true,
                    block: None,
                },
                Generated::under(root, Name::new("props")),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        let item = w
            .spawn((
                key,
                Generated::under(folder, Name::new("bench")),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        app.update();
        let save = |app: &App| {
            let mut ids = vec![root, folder, item];
            retain_authored(app.world(), &mut ids);
            ids
        };
        assert_eq!(save(&app), vec![root]);
        let moved = Transform::from_xyz(2., 3., -4.);
        app.world_mut().entity_mut(item).insert(moved);
        assert_eq!(save(&app), vec![root, folder, item]);
        app.update();
        assert_eq!(app.world().get::<Transform>(target), Some(&moved));
        assert!(app.world().get::<EditedPlacement>(target).is_some());
        app.world_mut()
            .entity_mut(item)
            .insert((Transform::IDENTITY, Visibility::Hidden));
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(target),
            Some(&Visibility::Hidden)
        );
        app.world_mut()
            .entity_mut(item)
            .insert(Visibility::Inherited);
        assert_eq!(save(&app), vec![root]);
        app.world_mut()
            .entity_mut(folder)
            .insert(Name::new("props_renamed"));
        assert_eq!(save(&app), vec![root, folder]);
        app.world_mut().despawn(item);
        assert_eq!(app.world().get::<DeletedMeshes>(root).unwrap().0, vec![key]);
        app.world_mut().spawn((
            key,
            ChildOf(folder),
            Name::new("bench"),
            Transform::IDENTITY,
            Visibility::Inherited,
        ));
        app.update();
        assert!(app.world().get::<DeletedMeshes>(root).unwrap().0.is_empty());
        assert!(app.world().get::<EditedPlacement>(target).is_none());
        assert_eq!(
            app.world().get::<Visibility>(target),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn restore_deleted_source_recovers_the_original_and_survives_immediate_undo() {
        let mut app = App::new();
        register(&mut app);
        app.add_observer(removed_placement)
            .add_observer(restored_placement)
            .add_systems(Update, (bind_items, update_draws).chain());
        let source = Transform::from_xyz(2., -9., 8.);
        let key = SourceMesh::Model(152);
        let world = app.world_mut();
        let draw = world
            .spawn((
                Name::new("steel"),
                source,
                Visibility::Hidden,
                EditedPlacement,
            ))
            .id();
        let mut catalog = Catalog::default();
        catalog.items.insert(
            key,
            Item {
                draw: Draw::model(draw, source),
                picking: default(),
                bounds: default(),
            },
        );
        let root = world
            .spawn((LevelPreview, catalog, DeletedMeshes(vec![key])))
            .id();
        assert_eq!(key.source_name(world, root), Some("steel"));
        assert!(key.copy().restore(world, root).is_none());
        let first = key.restore(world, root).unwrap();
        assert!(key.restore(world, root).is_none());
        assert!(SourceMesh::deleted(world, root).is_empty());
        world.despawn(first); // Undo before the next bind_items.
        assert_eq!(SourceMesh::deleted(world, root), &[key]);
        let second = key.restore(world, root).unwrap();
        assert_eq!(world.get::<Name>(second).unwrap().as_str(), "steel_00152");
        let block = world.get::<ChildOf>(second).unwrap().parent();
        assert_eq!(world.get::<MapGroup>(block).unwrap().block, Some(128));
        assert_eq!(world.query::<&MapGroup>().iter(world).count(), 2);
        app.update();
        let world = app.world();
        assert_eq!(SourceMesh::original_pose(world, second), Some(source));
        assert_eq!(world.get::<Transform>(draw), Some(&source));
        assert_eq!(world.get::<Visibility>(draw), Some(&Visibility::Inherited));
        assert!(!world.entity(draw).contains::<EditedPlacement>());
        let mut ids = vec![root, block, second];
        retain_authored(world, &mut ids);
        assert_eq!(ids, vec![root]);
    }

    #[test]
    fn copies_keep_their_source_even_when_cloned_again() {
        let mut world = World::new();
        for (source, expected) in [
            (SourceMesh::Model(4), SourceMesh::ModelCopy(4)),
            (SourceMesh::Surface(13), SourceMesh::SurfaceCopy(13)),
        ] {
            let original = world.spawn(source).id();
            let copy = world.entity_mut(original).clone_and_spawn();
            let another = world.entity_mut(copy).clone_and_spawn();
            assert_eq!(world.get::<SourceMesh>(original), Some(&source));
            assert_eq!(world.get::<SourceMesh>(copy), Some(&expected));
            assert_eq!(world.get::<SourceMesh>(another), Some(&expected));
            assert_eq!(expected.source(), source);
        }
        let start = world.spawn(PlayerStart).id();
        let clone = world.entity_mut(start).clone_and_spawn();
        assert!(world.get::<PlayerStart>(clone).is_none());
    }

    #[test]
    fn physics_only_edits_and_authored_children_keep_the_branch_at_save_time() {
        use renzora_physics_api::physics::CollisionShapeData;
        let mut app = App::new();
        register(&mut app);
        app.register_type::<CollisionShapeData>();
        let world = app.world_mut();
        let root = world.spawn(LevelPreview).id();
        let mesh = world
            .spawn((
                Generated::under(root, Name::new("step")),
                Transform::IDENTITY,
                Visibility::Inherited,
                SourceMesh::Model(27),
            ))
            .id();
        let save = |world: &World| {
            let mut ids = vec![root, mesh];
            retain_authored(world, &mut ids);
            ids
        };
        assert_eq!(save(world), vec![root]);
        world.entity_mut(mesh).insert(CollisionShapeData::default());
        assert_eq!(save(world), vec![root, mesh]);
        world.entity_mut(mesh).remove::<CollisionShapeData>();
        assert_eq!(save(world), vec![root]);
        let child = world.spawn((ChildOf(mesh), Name::new("tool"))).id();
        let mut ids = vec![child, root, mesh];
        retain_authored(world, &mut ids);
        assert_eq!(ids, vec![child, root, mesh]);
    }

    #[test]
    fn saved_deletions_hide_draws_without_a_proxy() {
        let mut world = World::new();
        let target = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let key = SourceMesh::Surface(7);
        let mut catalog = Catalog::default();
        catalog.items.insert(
            key,
            Item {
                draw: Draw::surface(target, &Aabb::default()),
                bounds: default(),
                picking: default(),
            },
        );
        catalog.hide_deleted(&mut world.commands(), &DeletedMeshes(vec![key]));
        world.flush();
        assert_eq!(world.get::<Visibility>(target), Some(&Visibility::Hidden));
        assert!(world.get::<EditedPlacement>(target).is_some());
    }

    #[test]
    fn ordinary_parents_drive_placement_and_visibility_even_after_detaching() {
        let mut app = App::new();
        app.add_systems(Update, (bind_items, update_draws).chain());
        let world = app.world_mut();
        let key = SourceMesh::Model(4);
        let target = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let mut catalog = Catalog::default();
        catalog.items.insert(
            key,
            Item {
                draw: Draw::model(target, Transform::IDENTITY),
                bounds: default(),
                picking: default(),
            },
        );
        world.spawn((
            LevelPreview,
            catalog,
            DeletedMeshes::default(),
            Visibility::Inherited,
        ));
        let outer = world
            .spawn((Transform::from_xyz(4., 0., 1.), Visibility::Hidden))
            .id();
        let parent = world
            .spawn((
                Transform::from_scale(Vec3::splat(2.)),
                Visibility::Inherited,
                ChildOf(outer),
            ))
            .id();
        let local = Transform::from_xyz(1., 3., -2.);
        let item = world
            .spawn((
                key,
                Name::new("lamp"),
                local,
                Visibility::Inherited,
                ChildOf(parent),
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Transform>(target).unwrap().translation,
            Vec3::new(6., 6., -3.)
        );
        assert_eq!(
            app.world().get::<Visibility>(target),
            Some(&Visibility::Hidden)
        );
        app.world_mut()
            .entity_mut(item)
            .remove::<ChildOf>()
            .insert(local);
        app.update();
        assert_eq!(app.world().get::<Transform>(target), Some(&local));
        assert_eq!(
            app.world().get::<Visibility>(target),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn map_component_ids_round_trip_through_the_alpha8_scene_format() {
        let mut app = App::new();
        register(&mut app);
        let world = app.world_mut();
        let entity = world
            .spawn((
                SourceMesh::Surface(132),
                DeletedMeshes(vec![SourceMesh::Model(132)]),
                MapGroup {
                    models: false,
                    block: Some(128),
                },
                PlayerStart,
            ))
            .id();
        let registry = world.resource::<AppTypeRegistry>().clone();
        let scene = DynamicSceneBuilder::from_world(world)
            .extract_entity(entity)
            .build();
        let body = BsnSerializer.serialize(&scene, &registry.read()).unwrap();
        world.despawn(entity);
        let saved = BsnSerializer.deserialize(&body, &registry.read()).unwrap();
        saved
            .write_to_world(world, &mut Default::default())
            .unwrap();
        let (part, deleted, group) = world
            .query_filtered::<(&SourceMesh, &DeletedMeshes, &MapGroup), With<PlayerStart>>()
            .single(world)
            .unwrap();
        assert_eq!(*part, SourceMesh::Surface(132));
        assert_eq!(deleted.0, vec![SourceMesh::Model(132)]);
        assert_eq!(group.block, Some(128));
    }
}
