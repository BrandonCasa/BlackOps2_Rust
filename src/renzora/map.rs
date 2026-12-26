//! Editable, source-indexed map geometry. A placement is one object, not one
//! object per material pass or LOD. The renderer owns the packed buffers.
//! The editor owns transforms, names, hierarchy, selection and undo.
mod groups;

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
        world::{EditedPlacement, NativeCopy, ScaledParent, duplicate_draw, source_frame},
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
#[component(clone_behavior = Custom(super::no_component_copy))]
pub struct MapGroup {
    models: bool,
    block: Option<u32>,
}

impl MapGroup {
    fn block(models: bool, index: u32) -> Self {
        Self {
            models,
            block: Some(index / 128 * 128),
        }
    }

    /// A top-level collection spans the whole export. The smaller numbered
    /// groups can be duplicated without copying thousands of hidden draws.
    pub fn is_collection_root(&self) -> bool {
        self.block.is_none()
    }
}

/// A missing generated item is different from one that was never edited.
#[derive(Component, Reflect, Serialize, Deserialize, Clone, Default)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
#[component(clone_behavior = Custom(super::no_component_copy))]
struct DeletedMeshes(Vec<SourceMesh>);

#[derive(Component, Reflect, Serialize, Deserialize, Clone, Default)]
#[reflect(Component, Default, Serialize, Deserialize)]
#[type_path = "origins"]
#[component(clone_behavior = Custom(super::no_component_copy))]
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
        (groups::expand, apply_scene, super::spawn::apply)
            .chain()
            .before(crate::session::SessionSetup::Initialize),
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
        self.apply_with_parent(commands, pose, hidden, copy, None);
    }

    fn apply_with_parent(
        self,
        commands: &mut Commands,
        pose: Transform,
        hidden: bool,
        copy: bool,
        parent: Option<GlobalTransform>,
    ) {
        let mut entity = commands.entity(self.entity);
        entity.try_insert((
            self.native_pose(pose),
            if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
        if let Some(parent) = parent {
            entity.try_insert(ScaledParent(parent));
        } else {
            entity.try_remove::<ScaledParent>();
        }
        if copy || hidden || pose != self.original || parent.is_some() {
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
    deleted: Query<&DeletedMeshes, With<LevelPreview>>,
    edits: Query<(Entity, &SourceMesh, Option<&Bound>)>,
    models: Query<(Entity, &StaticModelInstance), Without<NativeCopy>>,
    surfaces: Query<(Entity, &BspSurface, &Aabb), Without<NativeCopy>>,
) {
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
        let BspSurface::World(index) = *surface else {
            continue;
        };
        let key = SourceMesh::Surface(index);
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
#[component(summary_tick)]
pub(super) struct Bound {
    source: Entity,
    draw: Draw,
}

impl Bound {
    pub(super) fn original(&self) -> Transform {
        self.draw.original
    }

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
    pose: Transform,
}

impl Generated {
    fn under(parent: Entity, name: Name) -> impl Bundle {
        Self::at(parent, name, Transform::IDENTITY)
    }

    fn at(parent: Entity, name: Name, pose: Transform) -> impl Bundle {
        (ChildOf(parent), name.clone(), Self { parent, name, pose })
    }
}

/// A placement can be reparented outside the level. It then survives a
/// level deletion and can be saved or rebound after Undo. Its GPU draw and
/// CPU picking mesh belong to the old export, even if the scene ID survives.
pub(super) fn release_bindings(commands: &mut Commands) {
    commands.queue(|world: &mut World| {
        let roots = world
            .query_filtered::<Entity, Or<(With<Catalog>, With<super::viewport::PreviewOwner>)>>()
            .iter(world)
            .collect::<Vec<_>>();
        for root in roots {
            world
                .entity_mut(root)
                .remove::<(Catalog, super::viewport::PreviewOwner)>();
        }
        let surviving: Vec<_> = world
            .query::<(Entity, &Bound)>()
            .iter(world)
            .map(|(entity, binding)| (entity, binding.is_copy().then_some(binding.draw.entity)))
            .collect();
        for (entity, copy) in surviving {
            if let Some(copy) = copy
                && let Ok(draw) = world.get_entity_mut(copy)
            {
                draw.despawn();
            }
            if let Ok(mut item) = world.get_entity_mut(entity) {
                item.remove::<(Bound, SimplifiedMesh, RayCastBackfaces, Aabb)>();
            }
        }
    });
}

/// Renzora asks the editor bundle to filter the final entity list for both
/// file and in-memory saves. No per-frame scene diff, out-of-scene lifetime
/// flags or one-frame race between editing and saving.
pub fn retain_authored(world: &World, entities: &mut Vec<Entity>) {
    use std::any::TypeId;
    let registry = world.resource::<AppTypeRegistry>().read();
    let raw = world.get_resource::<renzora_bsn::RawComponentRegistry>();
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
                    match world
                        .components()
                        .get_info(id)
                        .and_then(|info| info.type_id())
                    {
                        Some(ty) => {
                            !standard.contains(&ty)
                                && registry
                                    .get(ty)
                                    .is_some_and(|r| r.data::<ReflectComponent>().is_some())
                        }
                        // Alpha8 also writes layout-only plugin components.
                        None => raw
                            .and_then(|registry| {
                                let path = registry.0.by_component.get(&id)?;
                                registry.0.by_path.get(path)
                            })
                            .is_some_and(|info| !info.is_resource && !info.transient),
                    }
                })
            });
            if !has_extra
                && world
                    .get::<renzora_bsn::OrphanedRawComponents>(entity)
                    .is_none_or(|blobs| blobs.0.is_empty())
                && world.get::<Name>(entity) == Some(&generated.name)
                && world.get::<ChildOf>(entity).map(ChildOf::parent) == Some(generated.parent)
                && world.get::<Transform>(entity) == Some(&generated.pose)
                && world.get::<Visibility>(entity) == Some(&Visibility::Inherited)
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
    let mut parent = root;
    for group in [
        MapGroup {
            models,
            block: None,
        },
        MapGroup::block(models, index),
    ] {
        parent = *folders.entry(group).or_insert_with(|| {
            let name = match group.block {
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
        world.get::<Bound>(entity).map(Bound::original)
    }

    pub fn deleted(world: &World, level: Entity) -> &[Self] {
        world
            .get::<DeletedMeshes>(level)
            .map_or(&[], |d| d.0.as_slice())
    }

    /// Invalidate a local inspector search after Undo, Redo or a new
    /// export binding, without rebuilding the result on every UI frame.
    pub fn deleted_revision(world: &World, level: Entity) -> (Option<u32>, Option<u32>) {
        let Ok(entity) = world.get_entity(level) else {
            return (None, None);
        };
        (
            entity
                .get_ref::<DeletedMeshes>()
                .map(|r| r.last_changed().get()),
            entity.get_ref::<Catalog>().map(|r| r.last_changed().get()),
        )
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
            .insert(Generated {
                parent,
                name,
                pose: draw.original,
            })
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
            Generated::at(parent, name, draw.original),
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
        let BspSurface::World(index) = *surface else {
            continue;
        };
        let mesh = picking::mesh_for_world(material, water, bounds, &geometry);
        let local = mesh.get_aabb().unwrap_or_default();
        add(
            SourceMesh::Surface(index),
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

/// The eye is independent of Visibility. Alpha8 enforces it on the authored
/// hierarchy after propagation, but native draws have a different parent.
#[derive(bevy::ecs::system::SystemParam)]
struct HierarchyEyes<'w, 's> {
    session: Option<Res<'w, renzora_project_api::EditorSession>>,
    project: Option<Res<'w, renzora_project_api::CurrentProject>>,
    active: Local<'s, bool>,
    marked: Query<'w, 's, (Entity, Ref<'static, renzora_scene_api::EditorHidden>)>,
    unmarked: RemovedComponents<'w, 's, renzora_scene_api::EditorHidden>,
}

// Both hosts follow the authored transform. This includes ordinary parents,
// physics-driven movement, and changing visibility after a match starts.
fn update_draws(
    mut commands: Commands,
    items: Query<(&Bound, &Transform, &Visibility, Option<&ChildOf>)>,
    direct: Query<
        Entity,
        (
            With<Bound>,
            Or<(Added<Bound>, Changed<Transform>, Changed<ChildOf>)>,
        ),
    >,
    // Visibility has no table summary tick in alpha8. Keep its change scan
    // separate so the transform query can skip untouched tables altogether.
    visibility_changes: Query<Entity, (With<Bound>, Changed<Visibility>)>,
    parents: Query<(Option<&Transform>, Option<&Visibility>, Option<&ChildOf>)>,
    changed: Query<(), Or<(Changed<Transform>, Changed<Visibility>, Changed<ChildOf>)>>,
    children: Query<&Children>,
    mut detached: RemovedComponents<ChildOf>,
    mut removed_pose: RemovedComponents<Transform>,
    mut removed_visibility: RemovedComponents<Visibility>,
    mut ancestors: Local<HashSet<Entity>>,
    mut indirect: Local<HashSet<Entity>>,
    native: Query<(&Visibility, Has<EditedPlacement>)>,
    mut eyes: HierarchyEyes,
) {
    // GlobalTransform and InheritedVisibility still describe the previous
    // frame here. Watch the small set of actual ancestors instead. Look up
    // their current children on demand, so an undo or reparent cannot reuse
    // a stale list of placements.
    let hide = eyes.session.as_ref().is_some_and(|s| s.is_editor())
        || eyes
            .project
            .as_ref()
            .is_some_and(|p| p.config.editor_hidden_in_game);
    let mode_changed = hide != *eyes.active;
    *eyes.active = hide;
    let marked = eyes.marked.iter().filter_map(|(entity, marker)| {
        (mode_changed || (hide && marker.is_added())).then_some(entity)
    });
    let mut affected_parents = HashSet::<Entity>::default();
    for entity in detached
        .read()
        .chain(removed_pose.read())
        .chain(removed_visibility.read())
        .chain(eyes.unmarked.read().filter(|_| hide || mode_changed))
        .chain(marked)
    {
        if items.contains(entity) {
            indirect.insert(entity);
        }
        if ancestors.contains(&entity) {
            affected_parents.insert(entity);
        }
    }
    ancestors.retain(|&ancestor| {
        if !children.contains(ancestor) {
            return false;
        }
        if !changed.contains(ancestor) && !affected_parents.contains(&ancestor) {
            return true;
        }
        let mut live = false;
        for child in children.iter_descendants(ancestor) {
            if items.contains(child) {
                indirect.insert(child);
                live = true;
            }
        }
        live
    });
    let toggles = visibility_changes.iter().filter(|&e| !direct.contains(e));
    let affected = indirect
        .drain()
        .filter(|&e| !direct.contains(e) && !visibility_changes.contains(e));
    for entity in direct.iter().chain(toggles).chain(affected) {
        let Ok((binding, transform, visibility, parent)) = items.get(entity) else {
            continue;
        };
        // Follow all parents before transform propagation, so native draws
        // and picking meshes share a pose in the same frame. Preserve the
        // exact source transform when there are no transformed ancestors.
        let mut world = GlobalTransform::IDENTITY;
        let mut nonuniform = false;
        let invalid = |t: &Transform| !t.is_finite() || t.scale.abs().min_element() == 0.;
        let mut singular = invalid(transform);
        let mut inherited = *visibility;
        let mut eye_hidden = hide && eyes.marked.contains(entity);
        let mut next = parent.map(ChildOf::parent);
        while let Some(cursor) = next {
            let Ok((local, vis, ancestor)) = parents.get(cursor) else {
                break;
            };
            ancestors.insert(cursor);
            eye_hidden |= hide && eyes.marked.contains(cursor);
            if let Some(local) = local.filter(|t| **t != Transform::IDENTITY) {
                if invalid(local) {
                    singular = true;
                    break;
                }
                let scale = local.scale;
                nonuniform |= scale.x != scale.y || scale.y != scale.z;
                world = GlobalTransform::from(*local) * world;
            }
            if inherited == Visibility::Inherited {
                inherited = vis.copied().unwrap_or_default();
            }
            next = ancestor.map(ChildOf::parent);
        }
        let draw = binding.draw;
        // A collapsed axis has no usable inverse for normal transforms or RT.
        // Keep a finite hidden draw until the author restores the scale.
        if singular {
            draw.apply(&mut commands, draw.original, true, binding.is_copy());
            continue;
        }
        let hidden = eye_hidden || inherited == Visibility::Hidden;
        let pose = if world == GlobalTransform::IDENTITY {
            *transform
        } else if nonuniform {
            // Keep the original local pivot conversion for BSP and water.
            // Decomposing the whole matrix here would discard shear.
            draw.apply_with_parent(
                &mut commands,
                *transform,
                hidden,
                binding.is_copy(),
                Some(world),
            );
            continue;
        } else {
            (world * *transform).compute_transform()
        };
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
    fn scaled_groups_keep_model_and_bsp_draws_aligned_with_picking() {
        use crate::rendering::world::{WorldSurfaceLighting, apply_scaled_parents};

        let mut app = App::new();
        app.add_plugins(TransformPlugin).add_systems(
            PostUpdate,
            (
                update_draws.before(TransformSystems::Propagate),
                apply_scaled_parents.after(TransformSystems::Propagate),
            ),
        );
        let world = app.world_mut();
        let parent = world
            .spawn(Transform::from_xyz(2., 3., 4.).with_scale(Vec3::new(2., 1., 0.5)))
            .id();
        let pose = Transform::from_xyz(3., 1., -2.).with_rotation(Quat::from_rotation_y(0.7));
        let frame = Transform::from_matrix(source_frame());
        let model = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let material = world
            .spawn((ChildOf(model), frame, WorldSurfaceLighting(default())))
            .id();
        let bsp = world.spawn((frame, Visibility::Inherited)).id();
        let center = Vec3::new(200., 800., 10.);
        let bounds = Aabb::from_min_max(center - Vec3::ONE, center + Vec3::ONE);
        let mut proxy = |draw: Draw| {
            world
                .spawn((
                    ChildOf(parent),
                    pose,
                    Visibility::Inherited,
                    Bound {
                        source: draw.entity,
                        draw,
                    },
                ))
                .id()
        };
        let prop = proxy(Draw::model(model, Transform::IDENTITY));
        let brush = proxy(Draw::surface(bsp, &bounds));
        app.update();
        let global = |entity| *app.world().get::<GlobalTransform>(entity).unwrap();
        for delta in [Vec3::ZERO, Vec3::X * 8., Vec3::Y * 3., Vec3::Z * 2.] {
            let point = source_frame().transform_vector3(delta);
            for (draw, picked) in [
                (
                    global(material).transform_point(delta),
                    global(prop).transform_point(point),
                ),
                (
                    global(bsp).transform_point(center + delta),
                    global(brush).transform_point(point),
                ),
            ] {
                assert!(draw.abs_diff_eq(picked, 0.0001), "{draw:?} != {picked:?}");
            }
        }
        app.world_mut()
            .entity_mut(prop)
            .insert(pose.with_scale(Vec3::new(1., 0., 1.)));
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(model),
            Some(&Visibility::Hidden)
        );
        assert!(app.world().get::<ScaledParent>(model).is_none());
        assert!(
            app.world()
                .get::<GlobalTransform>(material)
                .unwrap()
                .to_matrix()
                .is_finite()
        );
        app.world_mut()
            .entity_mut(prop)
            .remove::<ChildOf>()
            .insert(Transform::IDENTITY);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(model),
            Some(&Visibility::Inherited)
        );
        assert!(app.world().get::<EditedPlacement>(model).is_none());
        assert_eq!(
            app.world().get::<GlobalTransform>(material),
            Some(&GlobalTransform::from(frame))
        );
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
        // Saving with a disabled plugin must preserve its opaque fields
        // even if the mesh it decorated is otherwise untouched.
        let blob = renzora_bsn::RawComponent {
            type_path: "example::LightSwitch".into(),
            bytes: vec![17, 5],
        };
        world
            .entity_mut(mesh)
            .insert(renzora_bsn::OrphanedRawComponents(vec![blob]));
        assert_eq!(save(world), vec![root, mesh]);
        let snapshot = DynamicSceneBuilder::from_world(world)
            .extract_entity(mesh)
            .build();
        assert_eq!(snapshot.entities[0].raw[0].bytes, vec![17, 5]);
        world
            .entity_mut(mesh)
            .remove::<renzora_bsn::OrphanedRawComponents>();
        assert_eq!(save(world), vec![root]);
        let child = world.spawn((ChildOf(mesh), Name::new("tool"))).id();
        let mut ids = vec![child, root, mesh];
        retain_authored(world, &mut ids);
        assert_eq!(ids, vec![child, root, mesh]);
    }

    #[test]
    fn reparented_mesh_rebinds_after_the_old_level_is_removed_and_restored() {
        let mut app = App::new();
        app.add_systems(Update, (bind_items, update_draws).chain());
        let key = SourceMesh::Model(4);
        let catalog = |source| {
            let mut catalog = Catalog::default();
            catalog.items.insert(
                key,
                Item {
                    draw: Draw::model(source, Transform::IDENTITY),
                    picking: default(),
                    bounds: default(),
                },
            );
            catalog
        };
        let world = app.world_mut();
        let old = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let level = world
            .spawn((LevelPreview, catalog(old), DeletedMeshes::default()))
            .id();
        let custom = world.spawn(Name::new("custom")).id();
        let place = Transform::from_xyz(3., 4., 2.);
        let object = world
            .spawn((ChildOf(custom), key, place, Visibility::Inherited))
            .id();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.get::<Bound>(object).unwrap().source, old);
        assert!(world.get::<SimplifiedMesh>(object).is_some());
        world.despawn(level);
        world.despawn(old);
        release_bindings(&mut world.commands());
        world.flush();
        assert!(world.get::<Bound>(object).is_none());
        assert!(world.get::<SimplifiedMesh>(object).is_none());
        assert!(world.get::<Aabb>(object).is_none());
        assert_eq!(world.get::<SourceMesh>(object), Some(&key));
        assert_eq!(world.get::<ChildOf>(object).unwrap().parent(), custom);
        let replacement = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let restored = world
            .spawn((LevelPreview, catalog(replacement), DeletedMeshes::default()))
            .id();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.get::<Bound>(object).unwrap().source, replacement);
        assert_eq!(world.get::<Transform>(replacement), Some(&place));
        release_bindings(&mut world.commands());
        world.flush();
        assert!(world.get::<Catalog>(restored).is_none());
        assert!(world.get::<DeletedMeshes>(restored).is_some());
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
    fn hierarchy_eyes_follow_editor_and_game_policy_without_changing_authored_visibility() {
        use renzora_project_api::{CurrentProject, EditorSession};
        use renzora_scene_api::EditorHidden;

        let mut app = App::new();
        app.insert_resource(EditorSession(true))
            .insert_resource(CurrentProject {
                path: default(),
                config: default(),
            })
            .add_systems(Update, update_draws);
        let world = app.world_mut();
        let folder = world.spawn(Transform::IDENTITY).id();
        let target = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let item = world
            .spawn((
                ChildOf(folder),
                Transform::IDENTITY,
                Visibility::Visible,
                Bound {
                    source: target,
                    draw: Draw::model(target, Transform::IDENTITY),
                },
            ))
            .id();
        let check = |app: &mut App, expected| {
            app.update();
            assert_eq!(app.world().get::<Visibility>(target), Some(&expected));
            assert_eq!(
                app.world().get::<Visibility>(item),
                Some(&Visibility::Visible)
            );
        };
        check(&mut app, Visibility::Inherited);
        app.world_mut().entity_mut(folder).insert(EditorHidden);
        check(&mut app, Visibility::Hidden);
        app.world_mut().entity_mut(folder).remove::<EditorHidden>();
        check(&mut app, Visibility::Inherited);
        app.world_mut().entity_mut(item).insert(EditorHidden);
        check(&mut app, Visibility::Hidden);
        app.world_mut().entity_mut(item).remove::<EditorHidden>();
        check(&mut app, Visibility::Inherited);

        app.insert_resource(EditorSession(false));
        app.world_mut().entity_mut(folder).insert(EditorHidden);
        check(&mut app, Visibility::Inherited);
        app.world_mut()
            .resource_mut::<CurrentProject>()
            .config
            .editor_hidden_in_game = true;
        check(&mut app, Visibility::Hidden);
        app.world_mut()
            .resource_mut::<CurrentProject>()
            .config
            .editor_hidden_in_game = false;
        check(&mut app, Visibility::Inherited);
    }

    #[test]
    fn ordinary_ancestor_edits_reach_draws_on_the_first_frame_after_idle() {
        let mut app = App::new();
        app.add_plugins(TransformPlugin)
            .add_systems(PostUpdate, update_draws.before(TransformSystems::Propagate));
        let world = app.world_mut();
        let first = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        let second = world.spawn(Transform::from_xyz(12., 0., 0.)).id();
        let folder = world.spawn((ChildOf(first), Transform::IDENTITY)).id();
        // Leave a sibling behind when the edited branch moves away.
        world.spawn((ChildOf(first), Transform::IDENTITY));
        let target = world
            .spawn((Transform::IDENTITY, Visibility::Inherited))
            .id();
        // Game-side holders need only a binding, not an editor SourceMesh.
        world.spawn((
            ChildOf(folder),
            Transform::from_xyz(1., 0., 0.),
            Visibility::Inherited,
            Bound {
                source: target,
                draw: Draw::model(target, Transform::IDENTITY),
            },
        ));
        let position = |app: &App| {
            app.world()
                .get::<GlobalTransform>(target)
                .unwrap()
                .translation()
        };
        let last_write = |app: &App| {
            app.world()
                .entity(target)
                .get_ref::<Transform>()
                .unwrap()
                .last_changed()
        };
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .entity_mut(first)
            .insert(Transform::from_xyz(5., 0., 0.));
        app.update();
        assert_eq!(position(&app), Vec3::X * 6.);
        let written = last_write(&app);
        app.update();
        app.update();
        assert_eq!(last_write(&app), written);
        app.world_mut().entity_mut(first).insert(Visibility::Hidden);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(target),
            Some(&Visibility::Hidden)
        );
        app.update();
        app.world_mut().entity_mut(folder).insert(ChildOf(second));
        app.update();
        assert_eq!(position(&app), Vec3::X * 13.);
        assert_eq!(
            app.world().get::<Visibility>(target),
            Some(&Visibility::Inherited)
        );
        let written = last_write(&app);
        app.update();
        app.world_mut()
            .entity_mut(first)
            .insert(Transform::IDENTITY);
        app.update();
        assert_eq!(last_write(&app), written);
        app.world_mut().entity_mut(folder).remove::<ChildOf>();
        app.update();
        assert_eq!(position(&app), Vec3::X);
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
