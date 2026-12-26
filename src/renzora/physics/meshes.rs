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
use renzora_physics_api::physics::{CollisionShapeData, CollisionShapeType, PhysicsSet};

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
            &SimplifiedMesh,
            &mut CollisionShapeData,
            Option<&Mesh3d>,
        ),
        With<SourceMesh>,
    >,
    borrowed: Query<(Entity, &BorrowedMesh, Option<&Mesh3d>)>,
) {
    // Removing a shape, changing back to a primitive or unbinding the proxy
    // must not remove an independently authored Mesh3d.
    for (entity, previous, mesh) in &borrowed {
        if mesh.is_none_or(|mesh| mesh.id() != previous.0) {
            commands.entity(entity).try_remove::<BorrowedMesh>();
        } else if !sources
            .get(entity)
            .is_ok_and(|(_, _, shape, _)| shape.shape_type == CollisionShapeType::Mesh)
        {
            commands
                .entity(entity)
                .try_remove::<(Mesh3d, BorrowedMesh)>();
        }
    }
    for (entity, source, mut shape, mesh) in &mut sources {
        if shape.shape_type != CollisionShapeType::Mesh {
            continue;
        }
        if let Some(mesh) = mesh {
            if mesh.id() == source.0.id()
                || !borrowed
                    .get(entity)
                    .is_ok_and(|(_, old, _)| old.0 == mesh.id())
            {
                continue;
            }
            // Rebinding after an undo or reload can change the source mesh
            // without editing the shape. Ask alpha8 to resolve it again.
            shape.set_changed();
        }
        commands
            .entity(entity)
            .try_insert((Mesh3d(source.0.clone()), BorrowedMesh(source.0.id())));
    }
}

fn game_meshes(
    mut commands: Commands,
    authored: Query<(Entity, &SourceMesh, &CollisionShapeData), Without<Mesh3d>>,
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
    for (entity, key, shape) in &authored {
        if shape.shape_type == CollisionShapeType::Mesh {
            requests.entry(key.source()).or_default().push(entity);
        }
    }
    if requests.is_empty() {
        return;
    }
    let mut geometry = PickingGeometry::default();
    geometry.capture(&geometries);
    let mut shared = HashMap::<&str, Handle<Mesh>>::default();
    for (model, name) in &models {
        let Some(entities) = requests.remove(&SourceMesh::Model(model.source_index)) else {
            continue;
        };
        let handle = shared
            .entry(name.as_str())
            .or_insert_with(|| meshes.add(picking::mesh_for_model(model, &geometry)));
        for entity in entities {
            commands.entity(entity).try_insert(Mesh3d(handle.clone()));
        }
    }
    for (surface, bounds, material, water) in &surfaces {
        let Some(entities) = requests.remove(&SourceMesh::Surface(surface.0 as u32)) else {
            continue;
        };
        let handle = meshes.add(picking::mesh_for_world(material, water, bounds, &geometry));
        for entity in entities {
            commands.entity(entity).try_insert(Mesh3d(handle.clone()));
        }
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
        let draw = world
            .spawn((
                BspSurface(7),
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
            .spawn((SourceMesh::Surface(7), CollisionShapeData::mesh()))
            .id();
        let copy = world
            .spawn((SourceMesh::SurfaceCopy(7), CollisionShapeData::mesh()))
            .id();
        let primitive = world
            .spawn((SourceMesh::SurfaceCopy(7), CollisionShapeData::default()))
            .id();
        app.update();
        let world = app.world();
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
