//! Bind Blender-authored outfits to the same live joints as the base player.
//! Only the original render surfaces are hidden. Their bone palette and all
//! action, grip, damage and locomotion systems remain attached to the player.
use super::Outfit;
use crate::maps::dead_air::stage::{
    Surface, asset_surface,
    exports::{Garment, Models},
};
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::{
    camera::visibility::NoFrustumCulling,
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use bevy_pbr::MeshMaterial3d;
use std::collections::HashMap;

macro_rules! outfits {
    ($($slot:literal => $file:literal),* $(,)?) => {
        fn register(_app: &mut App) {
            $(bevy::asset::embedded_asset!(_app, $file);)*
        }
        fn source(slot:u8)->Option<&'static str> {
            match slot {
                $($slot => Some(concat!("embedded://",env!("CARGO_PKG_NAME"),
                    "/maps/dead_air/cast/",$file)),)*
                _ => None,
            }
        }
    }
}

outfits! {
    0 => "mara.glb",
    1 => "ellis.glb",
    2 => "kit.glb",
    3 => "june.glb",
}

pub(super) fn install(app: &mut App) {
    register(app);
    app.add_observer(fit).add_systems(Update, dress);
}

#[derive(Component)]
struct Fitting(Handle<Gltf>);

fn fit(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    outfits: Query<&Outfit>,
    server: Res<AssetServer>,
) {
    if let Ok(outfit) = outfits.get(event.entity)
        && let Some(path) = source(outfit.0)
    {
        commands
            .entity(event.entity)
            .insert(Fitting(server.load(path)));
    }
}

fn dress(
    mut commands: Commands,
    actors: Query<(Entity, &Fitting)>,
    children: Query<&Children>,
    originals: Query<(&SkinnedMesh, &ChildOf), Without<Garment>>,
    names: Query<&Name>,
    source: Models,
    server: Res<AssetServer>,
    mut inverse: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut finishes: Local<HashMap<AssetId<bevy::gltf::GltfMaterial>, Handle<Surface>>>,
) {
    for (root, fitting) in &actors {
        if !server.is_loaded_with_dependencies(fitting.0.id()) {
            continue;
        }
        let mut skins = children.iter_descendants(root).filter_map(|entity| {
            originals
                .get(entity)
                .ok()
                .map(|(skin, parent)| (entity, skin, parent.parent()))
        });
        let Some((first, skeleton, frame)) = skins.next() else {
            continue;
        };
        let Some(parts) = source.read(&fitting.0) else {
            continue;
        };
        let Some(palette) = parts[0].bind(skeleton, &names, &mut inverse) else {
            continue;
        };
        if !parts.iter().all(|part| part.skin == parts[0].skin) {
            warn!(
                "Station 09 outfit requires one armature: {:?}",
                fitting.0.path()
            );
            commands.entity(root).remove::<Fitting>();
            continue;
        }
        for entity in std::iter::once(first).chain(skins.map(|(e, _, _)| e)) {
            commands.entity(entity).insert(Visibility::Hidden);
        }
        for part in parts {
            let paint = finishes
                .entry(part.source.id())
                .or_insert_with(|| surfaces.add(asset_surface(part.material, false)));
            commands.spawn((
                ChildOf(frame),
                Name::new(part.name),
                Garment,
                palette.clone(),
                part.mesh,
                MeshMaterial3d(paint.clone()),
                part.bounds,
                NoFrustumCulling,
                part.transform,
            ));
        }
        commands.entity(root).remove::<Fitting>();
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World) -> serde_json::Value {
    let mut actors = world.query::<(Entity, &Outfit)>();
    let mut result = Vec::new();
    for (entity, slot) in actors.iter(world) {
        let mut pending = vec![entity];
        let mut posed = 0;
        let mut visible = 0;
        let mut joints = 0;
        while let Some(e) = pending.pop() {
            if let Some(children) = world.get::<Children>(e) {
                pending.extend(children.iter());
            }
            if world.get::<Garment>(e).is_some()
                && let Some(skin) = world.get::<SkinnedMesh>(e)
            {
                posed += 1;
                joints = skin.joints.len();
                visible +=
                    usize::from(world.get::<InheritedVisibility>(e).is_some_and(|v| v.get()));
            }
        }
        result.push(serde_json::json!({"slot":slot.0, "asset":source(slot.0),
            "surfaces":posed, "visible":visible, "joints":joints}));
    }
    serde_json::json!(result)
}
