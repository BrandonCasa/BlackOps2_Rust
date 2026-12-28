use crate::{
    access::{DoorBlocker, ZoneAccess},
    assets::{self, GameDefinition, WorldTerrain},
};
use avian3d::prelude::*;
use bevy::{
    gltf::gltf::{
        Document, Glb, Semantic,
        accessor::{DataType, Dimensions, Iter},
        mesh::Mode,
    },
    prelude::*,
};
use std::{fs, path::Path};

// Dedicated servers have no render device or scene spawner.
// Read the same triangle groups directly and share the gameplay collider builder.
pub(super) fn install(app: &mut App, root: &Path, game: &GameDefinition) -> Result<(), String> {
    let file = game.collision_scene.split('#').next().unwrap();
    let bytes = fs::read(root.join(file)).map_err(|err| format!("{file}: {err}"))?;
    spawn_geometry(app.world_mut(), &bytes, game).map_err(|err| format!("{file}: {err}"))?;
    let access = initial_access(game);
    app.world_mut().spawn_batch(door_bodies(game, &access));
    app.insert_resource(access);
    Ok(())
}

fn spawn_geometry(world: &mut World, bytes: &[u8], game: &GameDefinition) -> Result<(), String> {
    // Gltf::from_slice owns a second copy of the entire binary chunk. Keep
    // the geometry borrowed from the file while validating the JSON as usual.
    let glb = Glb::from_slice(bytes).map_err(|err| err.to_string())?;
    let json = serde_json::from_slice(&glb.json).map_err(|err| err.to_string())?;
    let document = Document::from_json(json).map_err(|err| err.to_string())?;
    let blob = glb
        .bin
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
        for part in source.primitives() {
            if part.mode() != Mode::Triangles {
                return Err("Required collision mesh is not a triangle list".into());
            }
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
            if attribute.data_type() != DataType::F32
                || attribute.dimensions() != Dimensions::Scalar
            {
                return Err("Expected one Float32 surface ID per collision vertex".into());
            }
            let surfaces: Vec<_> = Iter::<f32>::new(attribute, buffer)
                .ok_or("Missing surface data")?
                .collect();
            for (_, collider) in assets::world_surface_colliders(
                &positions, &surfaces, &indices, game, contents, &metadata,
            )? {
                let mut entity = world.spawn((Transform::IDENTITY, collider));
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

#[test]
fn dedicated_collision_uses_the_static_surfaces_of_the_embedded_glb() {
    use crate::{assets::WorldContents, movement::physics::SurfaceFlags};
    use bevy::gltf::gltf::binary::Header;

    let json = serde_json::json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 60}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 12},
            {"buffer": 0, "byteOffset": 48, "byteLength": 12}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
             "min": [0, 0, 0], "max": [1, 0, 1]},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"},
            {"bufferView": 2, "componentType": 5125, "count": 3, "type": "SCALAR"}
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "_SURFACE": 1}, "indices": 2}]}],
        "nodes": [
            {"mesh": 0, "extras": {"group": "soup", "surface_flags": "0x4000"}},
            {"mesh": 0, "extras": {"part": 1}}
        ]
    });
    let bin = [0., 0., 0., 0., 0., 1., 1., 0., 0., 31., 31., 31.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .chain([0, 1, 2].into_iter().flat_map(u32::to_le_bytes))
        .collect::<Vec<_>>();
    let bytes = Glb {
        header: Header {
            magic: *b"glTF",
            version: 2,
            length: 0,
        },
        json: serde_json::to_vec(&json).unwrap().into(),
        bin: Some(bin.into()),
    }
    .to_vec()
    .unwrap();
    let game = crate::origins::read(Path::new("gameplay/origins/game.json"));
    let mut world = World::new();
    spawn_geometry(&mut world, &bytes, &game).unwrap();
    let mut surfaces = world.query::<(&WorldContents, &SurfaceFlags, &WorldTerrain, &Collider)>();
    let (contents, flags, _, collider) = surfaces.single(&world).unwrap();
    assert_eq!(contents.0, 1);
    assert_eq!(flags.0, (29 << 20) | 0x4000);
    assert_eq!(
        collider.shape().as_trimesh().unwrap().indices(),
        &[[0, 1, 2]]
    );
}
