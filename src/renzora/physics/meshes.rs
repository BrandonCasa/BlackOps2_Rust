//! Alpha8 resolves a mesh collider from an indexed Mesh3d on the authored
//! entity. These meshes stay CPU-only and have no material. The original
//! packed draws still provide all rendering.

use super::super::map::SourceMesh;
use crate::rendering::{
    culling::BspSurface,
    models::StaticModelInstance,
    native::{NativeWorldGeometry, NativeWorldSurface},
    native_water::NativeWaterSurface,
    picking::{self, PickingGeometry},
    world::{NativeCopy, NativeWorldRoot},
};
use bevy::{
    camera::primitives::Aabb, picking::mesh_picking::ray_cast::SimplifiedMesh,
    platform::collections::HashMap, prelude::*,
};
use renzora_physics_api::physics::{
    CollisionShapeData, CollisionShapeType, PhysicsSet, ResolvedCollider,
};

pub(super) fn install_editor(app: &mut App) {
    app.add_systems(Update, editor_meshes.before(PhysicsSet::Prepare));
}

pub(super) fn install_game(app: &mut App) {
    // poll_definition spawns the native world and model roots in the same
    // Update. Decode before extraction consumes their streams this frame.
    app.add_systems(
        PostUpdate,
        game_meshes.run_if(any_match_filter::<Added<NativeWorldRoot>>),
    );
}

#[derive(Component, Clone, Copy)]
struct BorrowedMesh(AssetId<Mesh>);

fn editor_meshes(
    mut commands: Commands,
    mut sources: Query<
        (
            Entity,
            Has<SourceMesh>,
            Option<&SimplifiedMesh>,
            Option<&mut CollisionShapeData>,
            Option<&Mesh3d>,
            Option<&BorrowedMesh>,
        ),
        Or<(
            With<BorrowedMesh>,
            (With<SourceMesh>, With<CollisionShapeData>),
        )>,
    >,
) {
    for (entity, proxy, source, shape, mesh, borrowed) in &mut sources {
        let needs_mesh = shape
            .as_ref()
            .is_some_and(|s| s.shape_type == CollisionShapeType::Mesh);
        let owned = borrowed.is_some_and(|b| mesh.is_some_and(|m| m.id() == b.0));
        // Do not overwrite a separate Mesh3d attached by the author.
        if mesh.is_some() && !owned {
            if borrowed.is_none() {
                continue;
            }
            commands.entity(entity).try_remove::<BorrowedMesh>();
        } else if let Some(source) = source.filter(|_| proxy && needs_mesh) {
            if mesh.is_some_and(|mesh| mesh.id() == source.0.id()) {
                continue;
            }
            commands
                .entity(entity)
                .try_insert((Mesh3d(source.0.clone()), BorrowedMesh(source.0.id())));
        } else if borrowed.is_some() {
            commands
                .entity(entity)
                .try_remove::<(Mesh3d, BorrowedMesh)>();
        } else {
            continue;
        }
        // Alpha8 re-resolves on shape changes, not Mesh3d changes. This
        // drops the old collider while unbound and rebuilds it on reattach.
        if let Some(mut shape) = shape.filter(|_| needs_mesh) {
            shape.set_changed();
        }
    }
}

fn game_meshes(
    mut commands: Commands,
    mut authored: Query<
        (
            Entity,
            &SourceMesh,
            &mut CollisionShapeData,
            Has<ResolvedCollider>,
        ),
        Without<Mesh3d>,
    >,
    models: Query<(&StaticModelInstance, &Name), Without<NativeCopy>>,
    surfaces: Query<
        (
            &BspSurface,
            &Aabb,
            Option<&NativeWorldSurface>,
            Option<&NativeWaterSurface>,
        ),
        Without<NativeCopy>,
    >,
    geometries: Res<Assets<NativeWorldGeometry>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mut requests = HashMap::<SourceMesh, Vec<Entity>>::default();
    for (entity, key, shape, _) in &authored {
        if shape.shape_type == CollisionShapeType::Mesh {
            requests.entry(key.source()).or_default().push(entity);
        }
    }
    if requests.is_empty() {
        return;
    }
    let mut geometry = PickingGeometry::default();
    geometry.capture(&geometries);
    let mut attach = |entities: Vec<Entity>, handle: &Handle<Mesh>| {
        for entity in entities {
            // While the map was loading, alpha8 may have built a mesh from
            // an authored child. Replace that fallback with the proxy's own
            // triangles. Already pending shapes retry automatically.
            if let Ok((_, _, mut shape, true)) = authored.get_mut(entity) {
                shape.set_changed();
            }
            commands.entity(entity).try_insert(Mesh3d(handle.clone()));
        }
    };
    let mut shared = HashMap::<&str, Handle<Mesh>>::default();
    for (model, name) in &models {
        let Some(entities) = requests.remove(&SourceMesh::Model(model.source_index)) else {
            continue;
        };
        let handle = shared
            .entry(name.as_str())
            .or_insert_with(|| meshes.add(picking::mesh_for_model(model, &geometry)));
        attach(entities, handle);
    }
    for (surface, bounds, material, water) in &surfaces {
        let BspSurface::World(index) = *surface else {
            continue;
        };
        let Some(entities) = requests.remove(&SourceMesh::Surface(index)) else {
            continue;
        };
        let handle = meshes.add(picking::mesh_for_world(material, water, bounds, &geometry));
        attach(entities, &handle);
    }
    for key in requests.keys() {
        warn!("Origins mesh collider refers to missing source {key:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::native::NativeWorldState;
    use bevy::asset::RenderAssetUsages;

    #[test]
    fn editor_lends_the_pick_handle_only_while_a_mesh_shape_needs_it() {
        let mut app = App::new();
        install_editor(&mut app);
        let meshes = Assets::<Mesh>::default();
        let pick = meshes.reserve_handle();
        let proxy = app
            .world_mut()
            .spawn((
                SourceMesh::Model(0),
                SimplifiedMesh(pick.clone()),
                CollisionShapeData::default(),
            ))
            .id();
        app.update();
        assert!(app.world().get::<Mesh3d>(proxy).is_none());
        app.world_mut()
            .entity_mut(proxy)
            .insert(CollisionShapeData::mesh());
        app.update();
        assert_eq!(app.world().get::<Mesh3d>(proxy).unwrap().id(), pick.id());
        let rebound = meshes.reserve_handle();
        app.world_mut()
            .entity_mut(proxy)
            .insert(SimplifiedMesh(rebound.clone()));
        app.update();
        assert_eq!(app.world().get::<Mesh3d>(proxy).unwrap().id(), rebound.id());
        app.world_mut()
            .entity_mut(proxy)
            .remove::<CollisionShapeData>();
        app.update();
        assert!(app.world().get::<Mesh3d>(proxy).is_none());
        assert_eq!(
            app.world().get::<SimplifiedMesh>(proxy).unwrap().id(),
            rebound.id()
        );
    }

    #[test]
    fn losing_and_rebinding_a_proxy_invalidates_the_resolved_mesh_only_once() {
        let mut app = App::new();
        install_editor(&mut app);
        let meshes = Assets::<Mesh>::default();
        let proxy = app
            .world_mut()
            .spawn((
                SourceMesh::ModelCopy(5),
                SimplifiedMesh(meshes.reserve_handle()),
                CollisionShapeData::mesh(),
            ))
            .id();
        let changed = |app: &App| {
            app.world()
                .entity(proxy)
                .get_ref::<CollisionShapeData>()
                .unwrap()
                .last_changed()
        };
        app.update();
        let bound = changed(&app);
        app.update();
        assert_eq!(changed(&app), bound);
        app.world_mut().entity_mut(proxy).remove::<SimplifiedMesh>();
        app.update();
        let unbound = changed(&app);
        assert_ne!(unbound, bound);
        assert!(app.world().get::<Mesh3d>(proxy).is_none());
        app.update();
        assert_eq!(changed(&app), unbound);
        let next = meshes.reserve_handle();
        app.world_mut()
            .entity_mut(proxy)
            .insert(SimplifiedMesh(next.clone()));
        app.update();
        assert_ne!(changed(&app), unbound);
        assert_eq!(app.world().get::<Mesh3d>(proxy).unwrap().id(), next.id());
    }

    #[test]
    fn editor_preserves_a_replacement_mesh_on_shape_removal() {
        let mut app = App::new();
        install_editor(&mut app);
        let meshes = Assets::<Mesh>::default();
        let authored = meshes.reserve_handle();
        let proxy = app
            .world_mut()
            .spawn((
                SourceMesh::Surface(1),
                SimplifiedMesh(meshes.reserve_handle()),
                CollisionShapeData::mesh(),
            ))
            .id();
        app.update();
        app.world_mut()
            .entity_mut(proxy)
            .insert(Mesh3d(authored.clone()))
            .remove::<CollisionShapeData>();
        app.update();
        assert_eq!(
            app.world().get::<Mesh3d>(proxy).unwrap().id(),
            authored.id()
        );
        assert!(app.world().get::<BorrowedMesh>(proxy).is_none());
    }

    #[test]
    fn game_decodes_one_cpu_mesh_for_an_authored_surface_and_its_copy() {
        let mut app = App::new();
        app.init_resource::<Assets<NativeWorldGeometry>>()
            .init_resource::<Assets<Mesh>>()
            .add_systems(PostUpdate, game_meshes);
        let world = app.world_mut();
        let geometry =
            world
                .resource_mut::<Assets<NativeWorldGeometry>>()
                .add(NativeWorldGeometry {
                    primary: [Vec3::ZERO, Vec3::X, Vec3::Y]
                        .into_iter()
                        .flat_map(|v| v.to_array())
                        .flat_map(f32::to_le_bytes)
                        .collect::<Vec<_>>()
                        .into(),
                    auxiliary: Vec::new(),
                    indices: vec![0, 0, 1, 0, 2, 0].into(),
                    vertex_stride: 12,
                });
        world.spawn((BspSurface::Model(7), Aabb::default()));
        let draw = world
            .spawn((
                BspSurface::World(7),
                Aabb::default(),
                NativeWaterSurface {
                    geometry,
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
                    primary_light_index: 0,
                    primary_byte_offset: 0,
                    first_index: 0,
                    index_count: 3,
                    sort_key: 0,
                },
            ))
            .id();
        let original = world
            .spawn((
                SourceMesh::Surface(7),
                CollisionShapeData::mesh(),
                ResolvedCollider::new(renzora_physics_api::physics::ResolvedShape::Sphere {
                    radius: 1.,
                }),
            ))
            .id();
        let copy = world
            .spawn((SourceMesh::SurfaceCopy(7), CollisionShapeData::mesh()))
            .id();
        let primitive = world
            .spawn((SourceMesh::SurfaceCopy(7), CollisionShapeData::default()))
            .id();
        let shape_tick = |world: &World, entity: Entity| {
            world
                .entity(entity)
                .get_ref::<CollisionShapeData>()
                .unwrap()
                .last_changed()
        };
        let stale = shape_tick(world, original);
        let pending = shape_tick(world, copy);
        app.update();
        let world = app.world();
        assert_ne!(shape_tick(world, original), stale);
        assert_eq!(shape_tick(world, copy), pending);
        assert!(world.get::<Mesh3d>(draw).is_none());
        assert!(world.get::<Mesh3d>(primitive).is_none());
        let id = world.get::<Mesh3d>(original).unwrap().id();
        assert_eq!(world.get::<Mesh3d>(copy).unwrap().id(), id);
        let meshes = world.resource::<Assets<Mesh>>();
        assert_eq!(meshes.len(), 1);
        let mesh = meshes.get(id).unwrap();
        assert_eq!(mesh.asset_usage, RenderAssetUsages::MAIN_WORLD);
        assert_eq!(
            mesh.indices().unwrap().iter().collect::<Vec<_>>(),
            [0, 1, 2]
        );
        assert_eq!(mesh.count_vertices(), 3);
    }
}
