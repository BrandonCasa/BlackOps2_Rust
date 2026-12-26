//! A group transform belongs to the group. Expanding its descendants on
//! Save would turn one eye-toggle into thousands of permanent overrides.
//! Rebuild only the missing links to native draws, once at session setup.
use super::*;
use crate::rendering::native_model::NativeModelSurface;
use renzora_scene_api::{EditorHidden, HideInHierarchy};

type Hierarchy<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static Transform>,
        Option<&'static Visibility>,
        Option<&'static ChildOf>,
        Has<EditorHidden>,
    ),
>;

fn affected(hierarchy: &Hierarchy, parent: Entity) -> Option<Entity> {
    let mut next = Some(parent);
    while let Some(cursor) = next {
        let (pose, visibility, ancestor, eye_hidden) = hierarchy.get(cursor).ok()?;
        if pose.is_some_and(|local| *local != Transform::IDENTITY)
            || visibility == Some(&Visibility::Hidden)
            || eye_hidden
        {
            return Some(parent);
        }
        next = ancestor.map(ChildOf::parent);
    }
    None
}

/// A copy needs its source's draw data but doesn't replace the original.
/// Only an explicit placement or deletion suppresses group inheritance.
#[derive(Default)]
struct Request {
    owns_original: bool,
    draw: Option<Draw>,
}

pub(super) fn apply_scene(
    mut commands: Commands,
    levels: Query<(Entity, Option<&DeletedMeshes>), With<LevelPreview>>,
    folders: Query<(Entity, &MapGroup)>,
    hierarchy: Hierarchy,
    items: Query<(Entity, &SourceMesh, Option<&Bound>)>,
    models: Query<(Entity, &StaticModelInstance), Without<NativeCopy>>,
    surfaces: Query<
        (Entity, &BspSurface, &Aabb),
        (Without<NativeCopy>, Without<NativeModelSurface>),
    >,
) {
    let Ok((level, removed)) = levels.single() else {
        return;
    };
    let root = affected(&hierarchy, level);
    let parents: HashMap<_, _> = folders
        .iter()
        .map(|(entity, &key)| (key, affected(&hierarchy, entity)))
        .collect();
    let inherit = root.is_some() || parents.values().any(Option::is_some);
    let mut requests = HashMap::<SourceMesh, Request>::default();
    for (_, &key, _) in &items {
        requests.entry(key.source()).or_default().owns_original |= key == key.source();
    }
    if let Some(removed) = removed {
        for &key in &removed.0 {
            requests.entry(key).or_default().owns_original = true;
        }
    }
    if !inherit && requests.is_empty() {
        return;
    }

    // Visit native draws once. Bind implicit descendants directly instead of
    // materializing the entire group, then indexing all of its draws again.
    let mut applied = 0;
    let mut resolve = |key: SourceMesh, draw: Draw| {
        if let Some(request) = requests.get_mut(&key) {
            request.draw = Some(draw);
            if request.owns_original {
                return;
            }
        }
        if !inherit {
            return;
        }
        let (models, index) = match key {
            SourceMesh::Model(i) => (true, i),
            SourceMesh::Surface(i) => (false, i),
            _ => return,
        };
        // A block explicitly reparented outside its collection must also
        // override the collection when its new parents have identity poses.
        let parent = parents
            .get(&MapGroup::block(models, index))
            .or_else(|| {
                parents.get(&MapGroup {
                    models,
                    block: None,
                })
            })
            .copied()
            .unwrap_or(root);
        if let Some(parent) = parent {
            let binding = draw.bind(&mut commands, key);
            commands.spawn((
                key,
                ChildOf(parent),
                draw.original,
                Visibility::Inherited,
                HideInHierarchy,
                binding,
            ));
            applied += 1;
        }
    };
    for (entity, model) in &models {
        resolve(
            SourceMesh::Model(model.source_index),
            Draw::model(entity, model.source_pose),
        );
    }
    for (entity, surface, bounds) in &surfaces {
        if let BspSurface::World(index) = *surface {
            resolve(SourceMesh::Surface(index), Draw::surface(entity, bounds));
        }
    }

    let missing = requests
        .values()
        .filter(|request| request.draw.is_none())
        .count();
    if missing != 0 {
        warn!("{missing} authored meshes missing from this export");
    }
    for (entity, &key, bound) in &items {
        let Some(draw) = requests[&key.source()].draw else {
            continue;
        };
        // The native world survives restarts. Reuse copies while their
        // original draw still exists.
        if bound.is_none_or(|b| b.source != draw.entity) {
            let binding = draw.bind(&mut commands, key);
            commands.entity(entity).insert(binding);
        }
        applied += 1;
    }
    if let Some(removed) = removed {
        for key in &removed.0 {
            if let Some(draw) = requests[key].draw {
                draw.hide(&mut commands);
                applied += 1;
            }
        }
    }
    info!("Applied {applied} authored mesh edits");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarting_a_match_keeps_the_exported_pose_and_the_same_copy() {
        let mut app = App::new();
        app.add_systems(Update, (apply_scene, update_draws).chain());
        let world = app.world_mut();
        let root = world.spawn(Transform::IDENTITY).id();
        world.spawn(LevelPreview);
        let mut model = crate::rendering::models::test_instance();
        let original = Transform::from_xyz(5., 0., 2.);
        model.source_pose = original;
        let native = world
            .spawn((ChildOf(root), model, original, Visibility::Inherited))
            .id();
        let moved = Transform::from_xyz(-15., 2., 3.);
        let item = world
            .spawn((SourceMesh::Model(0), moved, Visibility::Inherited))
            .id();
        let duplicate = world
            .spawn((SourceMesh::ModelCopy(0), original, Visibility::Inherited))
            .id();
        app.update();
        let copy = app.world().get::<Bound>(duplicate).unwrap().draw.entity;
        assert_ne!(copy, native);

        // Exercise both a retained binding and reattachment to a draw that
        // already contains the moved pose from the previous session.
        for rebind in [false, true] {
            if rebind {
                app.world_mut().entity_mut(item).remove::<Bound>();
            }
            app.update();
            let world = app.world();
            assert_eq!(SourceMesh::original_pose(world, item), Some(original));
            assert_eq!(world.get::<Transform>(native), Some(&moved));
            assert!(world.get::<EditedPlacement>(native).is_some());
            assert_eq!(world.get::<Bound>(duplicate).unwrap().draw.entity, copy);
            assert_eq!(world.get::<Transform>(copy), Some(&original));
        }
        app.world_mut().entity_mut(item).insert(original);
        app.update();
        assert!(app.world().get::<EditedPlacement>(native).is_none());
    }

    #[test]
    fn one_group_edit_keeps_the_file_small_and_restores_only_implicit_children() {
        let mut app = App::new();
        register(&mut app);
        app.add_systems(Update, apply_scene);
        let world = app.world_mut();
        let level = world
            .spawn((LevelPreview, DeletedMeshes(vec![SourceMesh::Surface(1)])))
            .id();
        let group = world
            .spawn((
                MapGroup {
                    models: false,
                    block: None,
                },
                Generated::under(level, Name::new("world_surfaces")),
                Transform::from_xyz(1., 0., 0.),
                Visibility::Inherited,
            ))
            .id();
        let detached = world
            .spawn((MapGroup::block(false, 128), Transform::IDENTITY))
            .id();
        let part = world
            .spawn((
                Generated::under(group, Name::new("world_surfaces_00000_00127")),
                MapGroup::block(false, 0),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        let mut save = vec![level, group, part];
        for i in 0..128 {
            save.push(
                world
                    .spawn((
                        Generated::under(part, Name::new(format!("wall_{i}"))),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                        SourceMesh::Surface(i),
                    ))
                    .id(),
            );
        }
        retain_authored(world, &mut save);
        assert_eq!(save, vec![level, group]);
        world.despawn(part);
        let deleted = world
            .spawn((BspSurface::World(1), Aabb::default(), Visibility::Inherited))
            .id();
        for i in (0..=128).filter(|&i| i != 1) {
            world.spawn((BspSurface::World(i), Aabb::default()));
        }
        world.spawn((BspSurface::Model(129), Aabb::default()));
        world.spawn(SourceMesh::SurfaceCopy(2));
        world.spawn(SourceMesh::Surface(3));
        app.update();
        app.update(); // Restart does not create a second set.
        let world = app.world_mut();
        assert_eq!(world.get::<Visibility>(deleted), Some(&Visibility::Hidden));
        assert!(world.get::<EditedPlacement>(deleted).is_some());
        let mut auto = world.query_filtered::<(&SourceMesh, &ChildOf), With<HideInHierarchy>>();
        let inherited: HashSet<_> = auto
            .iter(world)
            .map(|(&key, parent)| {
                assert_eq!(parent.parent(), group);
                key
            })
            .collect();
        assert_eq!(inherited.len(), 126);
        assert_eq!(auto.iter(world).count(), 126);
        assert!(inherited.contains(&SourceMesh::Surface(2)));
        for key in [1, 3, 128] {
            assert!(!inherited.contains(&SourceMesh::Surface(key)));
        }
        assert!(world.get::<MapGroup>(detached).is_some());
    }
}
