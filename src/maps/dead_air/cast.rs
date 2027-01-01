//! Station 09 survivors. The network slot is already authoritative, so no
//! appearance data has to be synced when a player joins or reconnects.
mod suits;

use super::stage::{Surface, surface, weapon_surface};
use crate::{assets::GameDefinition, gameplay::Session, presentation::Rig};
use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    mesh::skinning::SkinnedMesh,
    prelude::*,
    render::RenderApp,
    world_serialization::WorldInstanceReady,
};
#[cfg(feature = "renzora")]
use bevy::{light as bevy_light, pbr as bevy_pbr};
use bevy_pbr::MeshMaterial3d;

pub(crate) const NAMES: [&str; 4] = ["Mara Venn", "Ellis Pike", "Kit Beaumont", "Dr. June Park"];

pub(crate) fn name(slot: usize) -> &'static str {
    NAMES[slot]
}

pub(crate) fn configure(game: &mut GameDefinition) {
    let [x, y, z] = game.spawn;
    game.spawn_points = vec![
        game.spawn,
        [x - 1.75, y, z],
        [x + 1.75, y, z],
        [x, y, z + 2.],
    ];
}

pub(crate) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_some() {
        app.add_observer(dress);
    }
}

#[derive(Component)]
pub(crate) struct Outfit(pub(crate) u8);

#[derive(Component)]
#[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
struct Tailored {
    slot: usize,
    first_person: bool,
}

// Render-only meshes can drop CPU positions after upload. Cache the bounds
// while authoring the mesh so the next weapon or joining client can reuse it.
#[derive(Clone, Bundle)]
struct Piece {
    mesh: Mesh3d,
    bounds: Aabb,
}

impl Piece {
    fn cache(mesh: Mesh, meshes: &mut Assets<Mesh>) -> Self {
        let bounds = mesh.get_aabb().expect("suit geometry");
        Self {
            mesh: Mesh3d(meshes.add(mesh)),
            bounds,
        }
    }
}

#[derive(Default)]
struct Wardrobe {
    coats: [Option<Vec<(&'static str, Piece)>>; 4],
    cuffs: [Option<Piece>; 4],
    cloth: Option<MeshMaterial3d<Surface>>,
    enamel: Option<MeshMaterial3d<Surface>>,
}

fn dress(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    outfits: Query<&Outfit>,
    rigs: Query<&Rig>,
    session: Option<Res<Session>>,
    children: Query<&Children>,
    names: Query<&Name>,
    skins: Query<(), With<SkinnedMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut closet: Local<Wardrobe>,
) {
    let root = event.entity;
    let bone = |joint: &str| {
        children
            .iter_descendants(root)
            .find(|&e| names.get(e).is_ok_and(|n| n.as_str() == joint))
    };
    if let Ok(&Outfit(id)) = outfits.get(root) {
        let slot = usize::from(id);
        let mat = closet
            .cloth
            .get_or_insert_with(|| MeshMaterial3d(surfaces.add(surface(Color::WHITE))))
            .clone();
        let pieces = closet.coats[slot].get_or_insert_with(|| {
            suits::body(slot)
                .into_iter()
                .map(|(joint, mesh)| (joint, Piece::cache(mesh, &mut meshes)))
                .collect()
        });
        // Retain the skeleton, grip chains and clip player. Hide the source
        // skin (including its native LOD draws) only after a complete fit.
        let Some(joints) = pieces
            .iter()
            .map(|(joint, _)| bone(joint))
            .collect::<Option<Vec<_>>>()
        else {
            warn!("Missing joint on Station 09 cast rig for {}", name(slot));
            return;
        };
        for child in children
            .iter_descendants(root)
            .filter(|&e| skins.contains(e))
        {
            commands.entity(child).insert(Visibility::Hidden);
        }
        for (joint, (_, mesh)) in joints.into_iter().zip(pieces.iter()) {
            commands.spawn((
                ChildOf(joint),
                Tailored {
                    slot,
                    first_person: false,
                },
                mesh.clone(),
                mat.clone(),
                Transform::IDENTITY,
            ));
        }
    } else if rigs.get(root).is_ok_and(|r| r.arms)
        && let Some(session) = session
        && let Some(joint) = bone("j_wristtwist_le")
    {
        let slot = session.character;
        let mat = closet
            .enamel
            .get_or_insert_with(|| MeshMaterial3d(surfaces.add(weapon_surface(Color::WHITE))))
            .clone();
        let cuff =
            closet.cuffs[slot].get_or_insert_with(|| Piece::cache(suits::cuff(slot), &mut meshes));
        commands.spawn((
            ChildOf(joint),
            Tailored {
                slot,
                first_person: true,
            },
            cuff.clone(),
            mat,
            Transform::IDENTITY,
            RenderLayers::layer(1),
            NoFrustumCulling,
            bevy_light::NotShadowCaster,
        ));
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let mut bodies = [0; 4];
    let mut cuffs = [0; 4];
    let mut parts = world.query::<(&Tailored, &InheritedVisibility)>();
    for (piece, visible) in parts.iter(world) {
        if visible.get() {
            if piece.first_person {
                cuffs[piece.slot] += 1;
            } else {
                bodies[piece.slot] += 1;
            }
        }
    }
    let slot = world.get_resource::<Session>().map(|s| s.character);
    json!({"names": NAMES, "slot": slot, "character": slot.map(name),
        "body_parts": bodies, "view_cuffs": cuffs,
        "spawns": world.get_resource::<GameDefinition>().map(|g| &g.spawn_points)})
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::world_serialization::{WorldAsset, WorldInstanceSpawner};

    #[test]
    fn all_four_cast_members_fit_the_exported_player_rig_and_reuse_their_gear() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<Surface>>();
        world.add_observer(dress);
        let mut spawner = WorldInstanceSpawner::default();
        for slot in 0..4 {
            let cuff = suits::cuff(slot);
            let bounds = cuff.get_aabb().unwrap();
            assert!(bounds.half_extents.x < 1.5, "keep the wrist joint clear");
            for _ in 0..2 {
                let entity = world.spawn(Outfit(slot as u8)).id();
                for name in [
                    "j_head",
                    "j_spine4",
                    "pelvis",
                    "j_hip_le",
                    "j_hip_ri",
                    "j_knee_le",
                    "j_knee_ri",
                    "j_ankle_le",
                    "j_ankle_ri",
                    "j_shoulder_le",
                    "j_shoulder_ri",
                    "j_elbow_le",
                    "j_elbow_ri",
                    "j_wrist_le",
                    "j_wrist_ri",
                ] {
                    world.spawn((ChildOf(entity), Name::new(name)));
                }
                world.trigger(WorldInstanceReady {
                    entity,
                    instance_id: spawner.spawn(Handle::<WorldAsset>::default()),
                });
                world.flush();
                let mut pieces = world.query::<(&Tailored, &Aabb, &Mesh3d)>();
                assert_eq!(pieces.iter(&world).count(), 15);
                for (piece, bounds, mesh) in pieces.iter(&world) {
                    assert_eq!(piece.slot, slot);
                    assert!(!piece.first_person && bounds.center.is_finite());
                    let assets = world.resource::<Assets<Mesh>>();
                    let mesh = assets.get(&mesh.0).unwrap();
                    assert!(
                        mesh.indices()
                            .unwrap()
                            .iter()
                            .all(|i| i < mesh.count_vertices())
                    );
                }
                assert_eq!(world.resource::<Assets<Mesh>>().len(), (slot + 1) * 15);
                world.despawn(entity);
            }
        }
    }
}
