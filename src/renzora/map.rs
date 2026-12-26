//! Editable, source-indexed map geometry. A placement is one object, not one
//! object per material pass or LOD. The renderer owns the packed buffers.
//! The editor owns transforms, names, hierarchy, selection and undo.
mod draws;
mod groups;
#[cfg(test)]
mod tests;

use draws::update_draws;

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
    ecs::entity::{ComponentCloneCtx, EntityHashSet, SourceComponent},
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
    const BLOCK_SIZE: u32 = 128;

    fn block(models: bool, index: u32) -> Self {
        Self {
            models,
            block: Some(index - index % Self::BLOCK_SIZE),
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
        (groups::apply_scene, super::spawn::apply)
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
    surface: bool,
}

impl Draw {
    fn model(entity: Entity, pose: Transform) -> Self {
        Self {
            entity,
            original: pose,
            surface: false,
        }
    }

    fn surface(entity: Entity, bounds: &Aabb) -> Self {
        let center = source_frame().transform_point3(bounds.center.into());
        Self {
            entity,
            original: Transform::from_translation(center),
            surface: true,
        }
    }

    fn native_pose(&self, pose: Transform) -> Transform {
        if !self.surface {
            return pose;
        }
        // BSP vertices are absolute. Rotate and scale around the exported
        // surface center before restoring the source axes.
        let frame = Transform::from_matrix(source_frame());
        Transform {
            translation: pose.translation
                - pose.rotation * (pose.scale * self.original.translation),
            rotation: pose.rotation * frame.rotation,
            scale: frame.scale * pose.scale.xzy(),
        }
    }

    fn bind(mut self, commands: &mut Commands, key: SourceMesh) -> Bound {
        let source = self.entity;
        if key != key.source() {
            self.entity = duplicate_draw(commands, source);
        }
        Bound { draw: self, source }
    }
}

struct Item {
    draw: Draw,
    picking: Handle<Mesh>,
    bounds: Aabb,
}

impl Item {
    fn binding(
        &self,
        commands: &mut Commands,
        key: SourceMesh,
    ) -> (Bound, SimplifiedMesh, RayCastBackfaces, Aabb) {
        (
            self.draw.bind(commands, key),
            SimplifiedMesh(self.picking.clone()),
            RayCastBackfaces,
            self.bounds,
        )
    }
}

#[derive(Component, Default)]
struct Catalog {
    items: HashMap<SourceMesh, Item>,
}

impl Catalog {
    // Deleted items have no authoring entity, so the binding pass will never
    // see them. Hide their native draws before the first render.
    fn hide_deleted(&self, commands: &mut Commands, deleted: &DeletedMeshes) {
        for key in &deleted.0 {
            if let Some(item) = self.items.get(key) {
                item.draw.hide(commands);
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
    let mut keep = EntityHashSet::default();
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
        if let Ok(entity_ref) = world.get_entity(entity)
            && let Some(generated) = entity_ref.get::<Generated>()
        {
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
                && entity_ref
                    .get::<renzora_bsn::OrphanedRawComponents>()
                    .is_none_or(|blobs| blobs.0.is_empty())
                && entity_ref.get::<Name>() == Some(&generated.name)
                && entity_ref.get::<ChildOf>().map(ChildOf::parent) == Some(generated.parent)
                && entity_ref.get::<Transform>() == Some(&generated.pose)
                && entity_ref.get::<Visibility>() == Some(&Visibility::Inherited)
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
                Some(start) => Name::new(format!(
                    "{label}_{start:05}_{:05}",
                    start + MapGroup::BLOCK_SIZE - 1
                )),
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
    let model_count = models.iter().len();
    let surface_count = surfaces.iter().len();
    let mut catalog = Catalog {
        items: HashMap::with_capacity(model_count + surface_count),
    };
    let mut skip: HashSet<_> = authored.iter().copied().collect();
    if let Some(removed) = removed {
        skip.extend(removed.0.iter().copied());
    }
    let mut folders: HashMap<_, _> = groups.iter().map(|(e, group)| (*group, e)).collect();
    // Build bounded subtrees so expanding one branch never instantiates
    // fourteen thousand rows. The top two groups are searchable by kind.
    let mut add = |key: SourceMesh, draw: Draw, name: &Name, picking: Handle<Mesh>, bounds| {
        let item = Item {
            draw,
            picking,
            bounds,
        };
        if !skip.contains(&key) {
            let (parent, name) = source_home(&mut commands, root, key, name, &mut folders);
            // Spawn in the final archetype. Only authored overrides and undo
            // need a second pass to attach editor-only handles.
            let binding = item.binding(&mut commands, key);
            commands.spawn((
                Generated::at(parent, name, draw.original),
                key,
                draw.original,
                Visibility::Inherited,
                binding,
            ));
        }
        catalog.items.insert(key, item);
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
        "Origins editable map: {model_count} props, {surface_count} world surfaces, {} shared model meshes",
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
        let binding = item.binding(&mut commands, key);
        commands.entity(entity).insert(binding);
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
        item.draw.hide(&mut commands);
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
