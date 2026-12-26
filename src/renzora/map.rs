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
        world::{EditedPlacement, source_frame},
    },
};
use bevy::{
    camera::primitives::{Aabb, MeshAabb},
    picking::mesh_picking::ray_cast::{RayCastBackfaces, SimplifiedMesh},
    platform::collections::{HashMap, HashSet},
    prelude::*,
    transform::TransformSystems,
};
use renzora_scene_api::Persistent;
use serde::{Deserialize, Serialize};

/// Export indices are stable across sessions, unlike Bevy entity ids.
#[derive(Component, Reflect, Serialize, Deserialize, Debug, Clone, Copy, Hash, Eq, PartialEq)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
pub enum SourceMesh {
    Model(u32),
    Surface(u32),
}

#[derive(Component, Reflect, Serialize, Deserialize, Clone, Copy, Hash, Eq, PartialEq)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
pub struct MapGroup {
    models: bool,
    block: Option<u32>,
}

/// A missing generated item is different from one that was never edited.
#[derive(Component, Reflect, Serialize, Deserialize, Clone, Default)]
#[reflect(Component, Serialize, Deserialize)]
#[type_path = "origins"]
struct DeletedMeshes(Vec<SourceMesh>);

#[derive(Component, Reflect, Serialize, Deserialize, Clone, Default)]
#[reflect(Component, Default, Serialize, Deserialize)]
#[type_path = "origins"]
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
    );
}

pub(super) fn install_editor(app: &mut App) {
    app.add_systems(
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

    fn apply(self, commands: &mut Commands, pose: Transform, hidden: bool) {
        let mut entity = commands.entity(self.entity);
        entity.insert((
            self.native_pose(pose),
            if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
        ));
        if hidden || pose != self.original {
            entity.insert(EditedPlacement);
        } else {
            entity.remove::<EditedPlacement>();
        }
    }
}

/// Only authored overrides exist in the game. No editor mesh, indexing or
/// picking work is needed at runtime on an unchanged map.
fn apply_scene(
    mut commands: Commands,
    mut definition: ResMut<GameDefinition>,
    starts: Query<&GlobalTransform, With<PlayerStart>>,
    deleted: Query<&DeletedMeshes, With<LevelPreview>>,
    edits: Query<(&SourceMesh, &GlobalTransform, &InheritedVisibility)>,
    models: Query<(Entity, &StaticModelInstance)>,
    surfaces: Query<(Entity, &BspSurface, &Aabb)>,
) {
    if let Ok(start) = starts.single() {
        definition.spawn = start.translation().to_array();
        definition.yaw = start.rotation().to_euler(EulerRot::YXZ).0;
    }
    let mut overrides: HashMap<_, _> = edits
        .iter()
        .map(|(key, pose, visible)| (*key, Some((pose.compute_transform(), !visible.get()))))
        .collect();
    for removed in &deleted {
        for &key in &removed.0 {
            overrides.insert(key, None);
        }
    }
    if overrides.is_empty() {
        return;
    }
    let count = overrides.len();
    let mut apply = |key, draw: Draw| {
        if let Some(edit) = overrides.remove(&key) {
            let (pose, hidden) = edit.unwrap_or((draw.original, true));
            draw.apply(&mut commands, pose, hidden);
        }
    };
    for (entity, model) in &models {
        apply(
            SourceMesh::Model(model.source_index),
            Draw::model(entity, model.source_pose),
        );
    }
    for (entity, surface, bounds) in &surfaces {
        apply(
            SourceMesh::Surface(surface.0 as u32),
            Draw::surface(entity, bounds),
        );
    }
    info!("Applied {} authored mesh edits", count - overrides.len());
    if !overrides.is_empty() {
        warn!(
            "{} authored meshes missing from this export",
            overrides.len()
        );
    }
}

struct Item {
    draw: Draw,
    picking: Handle<Mesh>,
    bounds: Aabb,
}

#[derive(Component, Default)]
struct Catalog {
    items: HashMap<SourceMesh, Item>,
    bindings: HashMap<Entity, SourceMesh>,
}

impl Catalog {
    // Deleted items have no authoring entity, so the binding pass will never
    // see them. Restore their native visibility before the first render.
    fn hide_deleted(&self, commands: &mut Commands, deleted: &DeletedMeshes) {
        for key in &deleted.0 {
            if let Some(item) = self.items.get(key) {
                item.draw.apply(commands, item.draw.original, true);
            }
        }
    }
}

#[derive(Component)]
struct Bound;

fn populate(
    mut commands: Commands,
    level: Query<(Entity, Option<&DeletedMeshes>), (With<LevelPreview>, Without<Catalog>)>,
    definition: Option<Res<GameDefinition>>,
    starts: Query<(), With<PlayerStart>>,
    models: Query<(Entity, &StaticModelInstance, &Name)>,
    surfaces: Query<(
        Entity,
        &BspSurface,
        &Name,
        &Aabb,
        Option<&NativeWorldSurface>,
        Option<&NativeWaterSurface>,
    )>,
    authored: Query<&SourceMesh>,
    groups: Query<(Entity, &MapGroup)>,
    geometry: Res<PickingGeometry>,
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
        let (models, index, label) = match key {
            SourceMesh::Model(i) => (true, i, "static_models"),
            SourceMesh::Surface(i) => (false, i, "world_surfaces"),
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
                        name,
                        Transform::IDENTITY,
                        Visibility::Inherited,
                        ChildOf(parent),
                        Persistent,
                    ))
                    .id()
            });
        }
        // Generated children are owned by the level and removed with it.
        // Like other out-of-scene objects they are omitted from BSN until edited.
        commands.spawn((
            Name::new(renzora_scene_api::sanitize_id(&format!(
                "{}_{index:05}",
                name.as_str()
            ))),
            key,
            draw.original,
            Visibility::Inherited,
            ChildOf(parent),
            Persistent,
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
    mut level: Query<(&mut Catalog, &mut DeletedMeshes)>,
    items: Query<(Entity, &SourceMesh), Without<Bound>>,
    mut removed: RemovedComponents<SourceMesh>,
) {
    let Ok((mut catalog, mut deleted)) = level.single_mut() else {
        return;
    };
    for entity in removed.read() {
        let Some(key) = catalog.bindings.remove(&entity) else {
            continue;
        };
        let draw = catalog.items[&key].draw;
        draw.apply(&mut commands, draw.original, true);
        deleted.0.push(key);
    }
    for (entity, &key) in &items {
        let Some(item) = catalog.items.get(&key) else {
            continue;
        };
        commands.entity(entity).insert((
            Bound,
            SimplifiedMesh(item.picking.clone()),
            RayCastBackfaces,
            item.bounds,
        ));
        catalog.bindings.insert(entity, key);
        if let Some(index) = deleted.0.iter().position(|deleted| *deleted == key) {
            deleted.0.swap_remove(index);
        }
    }
}

// User edits promote the object and its branch to regular scene entities.
// This keeps alpha8's own transform, undo stack and scene serializer in charge.
fn update_draws(
    mut commands: Commands,
    level: Query<(&Catalog, &Visibility), With<LevelPreview>>,
    items: Query<
        (
            Entity,
            &SourceMesh,
            Ref<Transform>,
            Ref<Visibility>,
            Ref<Name>,
            Option<Ref<ChildOf>>,
            Has<Persistent>,
        ),
        (
            With<Bound>,
            Or<(
                Added<Bound>,
                Changed<Transform>,
                Changed<Name>,
                Changed<Visibility>,
                Changed<ChildOf>,
                Changed<GlobalTransform>,
                Changed<InheritedVisibility>,
            )>,
        ),
    >,
    parents: Query<(
        Option<&Transform>,
        Option<&Visibility>,
        Option<&ChildOf>,
        Has<MapGroup>,
        Has<Persistent>,
    )>,
) {
    let Ok((catalog, visible)) = level.single() else {
        return;
    };
    if *visible == Visibility::Hidden {
        return;
    }
    for (entity, key, transform, visibility, name, parent, generated) in &items {
        // Follow all parents before transform propagation, so native draws
        // and picking meshes share a pose in the same frame. Preserve the
        // exact source transform when there are no transformed ancestors.
        let mut world = None;
        let mut inherited = *visibility;
        let mut next = parent.as_ref().map(|p| p.parent());
        while let Some(cursor) = next {
            let Ok((local, vis, ancestor, _, _)) = parents.get(cursor) else {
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
        let draw = catalog.items[key].draw;
        let reparented = parent
            .as_ref()
            .is_none_or(|p| p.is_changed() && !p.is_added());
        if generated
            && pose == draw.original
            && !hidden
            && !reparented
            && !(name.is_changed() && !name.is_added())
        {
            continue;
        }
        if generated {
            commands.entity(entity).remove::<Persistent>();
        }
        next = parent.map(|p| p.parent());
        while let Some(cursor) = next {
            let Ok((_, _, ancestor, group, transient)) = parents.get(cursor) else {
                break;
            };
            if group && transient {
                commands.entity(cursor).remove::<Persistent>();
            }
            next = ancestor.map(ChildOf::parent);
        }
        draw.apply(&mut commands, pose, hidden);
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
        app.add_systems(Update, (bind_items, update_draws).chain());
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
                ChildOf(root),
                Persistent,
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        let item = w
            .spawn((
                key,
                ChildOf(folder),
                Persistent,
                Name::new("bench"),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        app.update();
        assert!(app.world().get::<Persistent>(item).is_some());
        let moved = Transform::from_xyz(2., 3., -4.);
        app.world_mut().entity_mut(item).insert(moved);
        app.update();
        assert!(app.world().get::<Persistent>(item).is_none());
        assert!(app.world().get::<Persistent>(folder).is_none());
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
        app.world_mut().despawn(item);
        app.update();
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
