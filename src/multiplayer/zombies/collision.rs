use crate::{
    access::{DoorBlocker, ZoneAccess},
    assets::{
        self, ATTRIBUTE_SURFACE, GameDefinition, WorldCollider, WorldContents, WorldTerrain,
        world_collision_layers,
    },
    movement::physics::SurfaceFlags,
};
use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages,
    gltf::gltf::{Gltf, Semantic, accessor::Iter},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::{fs, path::Path};

// Dedicated servers have no render device, asset server or scene spawner.
// Read the same triangle groups directly and share the gameplay collider builder.
pub(super) fn install(app: &mut App, root: &Path, game: &GameDefinition) -> Result<(), String> {
    let file = game.collision_scene.split('#').next().unwrap();
    let bytes = fs::read(root.join(file)).map_err(|err| format!("{file}: {err}"))?;
    let document = Gltf::from_slice(&bytes).map_err(|err| format!("{file}: {err}"))?;
    let blob = document
        .blob
        .as_deref()
        .ok_or("Missing embedded collision buffer")?;
    let buffer = |b: bevy::gltf::gltf::Buffer<'_>| (b.index() == 0).then_some(blob);
    let mut count = 0;
    for node in document.nodes() {
        let Some(source) = node.mesh() else { continue };
        let extras = node.extras().as_ref().ok_or("Missing collision metadata")?;
        let metadata: serde_json::Value =
            serde_json::from_str(extras.get()).map_err(|err| err.to_string())?;
        if metadata.get("part").is_some() {
            continue;
        }
        if Mat4::from_cols_array_2d(&node.transform().matrix()) != Mat4::IDENTITY {
            return Err("Expected world-space collision geometry".into());
        }
        let contents = assets::collision_contents(&metadata).ok_or("Missing collision contents")?;
        let flags = assets::collision_flags(&metadata).ok_or("Invalid collision flags")?;
        for part in source.primitives() {
            let reader = part.reader(buffer);
            let positions: Vec<_> = reader
                .read_positions()
                .ok_or("Missing collision positions")?
                .collect();
            let indices: Vec<_> = reader
                .read_indices()
                .ok_or("Missing collision indices")?
                .into_u32()
                .collect();
            let attribute = part
                .get(&Semantic::Extras("SURFACE".into()))
                .ok_or("Missing collision surfaces")?;
            let surfaces = Iter::<f32>::new(attribute, buffer).ok_or("Missing surface data")?;
            let mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::MAIN_WORLD,
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(ATTRIBUTE_SURFACE, surfaces.collect::<Vec<_>>())
            .with_inserted_indices(Indices::U32(indices));
            for ((surface, walk), collider) in
                assets::world_surface_colliders(&mesh, game, contents, &metadata)?
            {
                let surface = assets::native_surface_type(surface)?;
                let mut entity = app.world_mut().spawn((
                    Transform::IDENTITY,
                    RigidBody::Static,
                    collider,
                    WorldCollider,
                    WorldContents(contents),
                    world_collision_layers(contents),
                    SurfaceFlags(walk | (flags & !(0x3f << 20)) | (surface << 20)),
                ));
                if metadata["group"] == "soup" {
                    entity.insert(WorldTerrain);
                }
                count += 1;
            }
        }
    }
    if count == 0 {
        return Err("Empty collision world".into());
    }
    let access = initial_access(game);
    app.world_mut().spawn_batch(door_bodies(game, &access));
    app.insert_resource(access);
    Ok(())
}

pub(super) fn initial_access(game: &GameDefinition) -> ZoneAccess {
    let mut access = ZoneAccess::default();
    access.open.extend(
        game.content
            .zone_connections
            .iter()
            .filter(|c| c.initially_open)
            .map(|c| c.id.clone()),
    );
    access.refresh(&game.content);
    access.active.clone_from(&access.reachable);
    access
}

pub(super) fn door_bodies(
    game: &GameDefinition,
    access: &ZoneAccess,
) -> Vec<(DoorBlocker, RigidBody, Collider, Transform)> {
    let mut bodies = Vec::new();
    for door in &game.access.doors {
        if access.opened(&door.connection) {
            continue;
        }
        for volume in &door.blocks {
            let points: Vec<_> = volume
                .vertices
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect();
            if let Some(shape) = Collider::convex_hull(&points) {
                bodies.push((
                    DoorBlocker(door.connection.clone()),
                    RigidBody::Static,
                    shape,
                    Transform::from_translation(Vec3::from_array(volume.position)),
                ));
            }
        }
    }
    bodies
}
