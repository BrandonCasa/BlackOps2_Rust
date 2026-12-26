//! A group transform belongs to the group. Expanding its descendants on
//! Save would turn one eye-toggle into thousands of permanent overrides.
//! Rebuild only the missing links to native draws, once at session setup.
use super::*;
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

pub(super) fn expand(
    mut commands: Commands,
    levels: Query<(Entity, Option<&DeletedMeshes>), With<LevelPreview>>,
    folders: Query<(Entity, &MapGroup)>,
    hierarchy: Hierarchy,
    items: Query<&SourceMesh>,
    models: Query<&StaticModelInstance, Without<NativeCopy>>,
    surfaces: Query<(&BspSurface, &Aabb), Without<NativeCopy>>,
) {
    let Ok((level, removed)) = levels.single() else {
        return;
    };
    let root = affected(&hierarchy, level);
    let parents: HashMap<_, _> = folders
        .iter()
        .map(|(entity, &key)| (key, affected(&hierarchy, entity)))
        .collect();
    if root.is_none() && !parents.values().any(Option::is_some) {
        return;
    }
    let mut occupied: HashSet<_> = items.iter().copied().collect();
    if let Some(removed) = removed {
        occupied.extend(removed.0.iter().copied());
    }
    let mut inherit = |key: SourceMesh, pose: Transform| {
        if occupied.contains(&key) {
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
            commands.spawn((
                key,
                ChildOf(parent),
                pose,
                Visibility::Inherited,
                HideInHierarchy,
            ));
        }
    };
    for model in &models {
        inherit(SourceMesh::Model(model.source_index), model.source_pose);
    }
    for (surface, bounds) in &surfaces {
        let BspSurface::World(index) = *surface else {
            continue;
        };
        inherit(
            SourceMesh::Surface(index),
            Draw::surface(Entity::PLACEHOLDER, bounds).original,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_group_edit_keeps_the_file_small_and_restores_only_implicit_children() {
        let mut app = App::new();
        register(&mut app);
        app.add_systems(Update, expand);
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
        for i in 0..=128 {
            world.spawn((BspSurface::World(i), Aabb::default()));
        }
        world.spawn((BspSurface::Model(129), Aabb::default()));
        world.spawn(SourceMesh::SurfaceCopy(2));
        world.spawn(SourceMesh::Surface(3));
        app.update();
        app.update(); // Restart does not create a second set.
        let world = app.world_mut();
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
