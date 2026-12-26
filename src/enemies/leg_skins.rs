//! Bind a cut's upper and lower meshes to the existing animated skeleton.
//! Loading separate animation players here leaves the lower mesh without
//! movement clips and loses its pose if the actor already became a ragdoll.
use super::{ActorRig, Zombie};
use crate::{
    GameState,
    assets::GameDefinition,
    combat_effects::{BodyGib, Wounds},
    rendering::animated_models::NativeSkinPalette,
};
use bevy::{mesh::skinning::SkinnedMesh, prelude::*, world_serialization::WorldInstanceReady};

#[derive(Component)]
pub(crate) struct ActorSkin {
    rig: Entity,
    owner: Entity,
}

impl ActorSkin {
    fn new(root: Entity, body: &ActorRig) -> Self {
        Self {
            rig: root,
            owner: body.owner,
        }
    }
}

// A replacement uses its own palette, but burn, freeze and thaw are driven
// by the same actor as the original mesh, even after that mesh is retired.
pub(crate) fn model_owner(rig: Option<&ActorRig>, skin: Option<&ActorSkin>) -> Option<Entity> {
    rig.map(ActorRig::owner).or_else(|| skin.map(|s| s.owner))
}

#[derive(Component)]
struct Pending {
    original: Vec<Entity>,
    skins: [Entity; 2],
}

#[derive(Component)]
pub(super) struct Applied;

pub(super) fn plugin(app: &mut App) {
    app.add_observer(bind_skin).add_systems(
        Update,
        (request, show)
            .chain()
            .after(super::wounds_visibility)
            .run_if(in_state(GameState::Playing)),
    );
}

fn models(body: &str, cut: BodyGib) -> Option<[String; 2]> {
    let lower = match cut {
        BodyGib::LeftLeg => "lleg",
        BodyGib::RightLeg => "rleg",
        BodyGib::NoLegs => "legsoff",
        _ => return None,
    };
    // Select by the actual model. For example German character 2b wears body 1b.
    let body = body.strip_prefix("actor.c_zom_tomb_")?;
    let (family, variant) = body.split_once("_body_")?;
    if !matches!(family, "crusader" | "german") {
        return None;
    }
    let variant = variant.strip_suffix("_nohat").unwrap_or(variant);
    Some(
        ["upclean", lower].map(|part| format!("actor.c_zom_tomb_{family}_body_g_{part}_{variant}")),
    )
}

fn request(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    bodies: Query<(Entity, &ActorRig), (Without<Pending>, Without<Applied>)>,
    actors: Query<(&Zombie, &Wounds)>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
) {
    for (root, rig) in &bodies {
        if !rig.primary || !rig.ready || rig.replacement {
            continue;
        }
        let Ok((zombie, wounds)) = actors.get(rig.owner) else {
            continue;
        };
        let Some(cut) = wounds.body_gib else {
            continue;
        };
        if !wounds.crawler
            || game
                .content
                .enemies
                .iter()
                .any(|enemy| enemy.id == zombie.definition && enemy.gibs.is_some())
        {
            continue;
        }
        let Some(pair) = models(&rig.presentation.0, cut) else {
            continue;
        };
        let scenes = pair.map(|name| {
            game.content
                .presentations
                .iter()
                .find(|p| p.id.0 == name)
                .and_then(|p| p.scene.as_ref())
        });
        let [Some(upper), Some(lower)] = scenes else {
            continue;
        };
        let original = children
            .iter_descendants(root)
            .filter(|&entity| meshes.contains(entity))
            .collect();
        let skins = [upper, lower].map(|scene| {
            commands
                .spawn((
                    ChildOf(root),
                    ActorSkin::new(root, rig),
                    WorldAssetRoot(
                        server
                            .load_builder()
                            .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                                settings.load_animations = false;
                                settings.load_materials =
                                    bevy::asset::RenderAssetUsages::RENDER_WORLD;
                            })
                            .load(scene.to_owned()),
                    ),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .id()
        });
        commands.entity(root).insert(Pending { original, skins });
    }
}

fn bind_skin(
    event: On<WorldInstanceReady>,
    sources: Query<&ActorSkin>,
    bodies: Query<&ActorRig>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut meshes: Query<&mut SkinnedMesh>,
) {
    let Ok(source) = sources.get(event.entity) else {
        return;
    };
    let Ok(body) = bodies.get(source.rig) else {
        return;
    };
    for entity in children.iter_descendants(event.entity) {
        let Ok(mut skin) = meshes.get_mut(entity) else {
            continue;
        };
        remap_joints(&mut skin.joints, body, &names);
    }
}

fn remap_joints(joints: &mut [Entity], body: &ActorRig, names: &Query<&Name>) {
    // Keep the replacement's inverse bind matrices and joint order. Its joints
    // are a named subset of the original skeleton, including the knee stumps.
    for joint in joints {
        let name = names.get(*joint).expect("named Origins skin joint");
        *joint = *body
            .sockets
            .get(name.as_str())
            .unwrap_or_else(|| panic!("Missing cut joint {name} on {}", body.presentation.0));
    }
}

fn show(
    mut commands: Commands,
    pending: Query<(Entity, &Pending, &ActorRig)>,
    ready: Query<(), With<NativeSkinPalette>>,
    mut visibility: Query<&mut Visibility>,
    mut joints: Query<&mut Transform>,
) {
    for (root, pair, rig) in &pending {
        if !pair.skins.iter().all(|&skin| ready.contains(skin)) {
            continue;
        }
        // Retire the old draw surfaces and native skinning via NativeMeshOwner.
        // The glTF primitive leaves are separate from the skeleton and hitboxes.
        for &mesh in &pair.original {
            commands.entity(mesh).try_despawn();
        }
        for skin in pair.skins {
            if let Ok(mut visible) = visibility.get_mut(skin) {
                *visible = Visibility::Inherited;
            }
        }
        // Physics may already own the joints, in which case animation will
        // no longer restore the scales used by the waiting fallback.
        for name in ["j_hip_le", "j_hip_ri", "j_knee_le", "j_knee_ri"] {
            if let Some(&entity) = rig.sockets.get(name)
                && let Ok(mut joint) = joints.get_mut(entity)
                && joint.scale == Vec3::ZERO
            {
                joint.scale = Vec3::ONE;
            }
        }
        commands.entity(root).remove::<Pending>().insert(Applied);
    }
}

#[test]
fn origins_leg_skins_cover_every_catalog_body_and_side_except_panzer() {
    use std::path::Path;
    #[derive(serde::Deserialize)]
    struct Catalog {
        enemies: Vec<crate::origins::EnemyDefinition>,
    }
    let game: GameDefinition = crate::origins::read(Path::new("gameplay/origins/game.json"));
    let catalog: Catalog = crate::origins::read(Path::new("gameplay/origins/enemies.json"));
    for enemy in catalog.enemies {
        let body = enemy.presentation.unwrap();
        assert!(models(&body.0, BodyGib::RightArm).is_none());
        for (cut, side) in [
            (BodyGib::LeftLeg, "lleg"),
            (BodyGib::RightLeg, "rleg"),
            (BodyGib::NoLegs, "legsoff"),
        ] {
            if enemy.family == "panzer" {
                assert!(models(&body.0, cut).is_none());
                continue;
            }
            let pair = models(&body.0, cut).unwrap();
            assert!(pair[0].contains("_g_upclean_"));
            assert!(pair[1].contains(&format!("_g_{side}_")));
            for name in pair {
                assert!(
                    game.content
                        .presentations
                        .iter()
                        .any(|p| p.id.0 == name && p.scene.is_some()),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn leg_skins_wait_for_both_palettes_and_keep_the_existing_rig() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    app.add_systems(Update, show);
    let world = app.world_mut();
    let actor = world.spawn_empty().id();
    let original = world.spawn((Mesh3d::default(), Visibility::Inherited)).id();
    let surface = world.spawn(ChildOf(original)).id();
    let knee = world.spawn(Transform::from_scale(Vec3::ZERO)).id();
    let hip = world.spawn(Transform::IDENTITY).id();
    let new_knee = world.spawn(Name::new("j_knee_le")).id();
    let new_hip = world.spawn(Name::new("j_hip_ri")).id();
    let upper = world
        .spawn((NativeSkinPalette::default(), Visibility::Hidden))
        .id();
    let lower = world.spawn(Visibility::Hidden).id();
    let root = world
        .spawn((
            Visibility::Inherited,
            ActorRig {
                presentation: crate::origins::ContentId("actor.c_zom_tomb_german_body_1a".into()),
                owner: actor,
                primary: true,
                ready: true,
                attached: true,
                replacement: false,
                source: default(),
                socket: None,
                socket_entity: None,
                partial_root: None,
                sockets: std::collections::HashMap::from([
                    ("j_knee_le".into(), knee),
                    ("j_hip_ri".into(), hip),
                ]),
            },
            Pending {
                original: vec![original],
                skins: [upper, lower],
            },
        ))
        .id();
    for part in [upper, lower] {
        let source = ActorSkin::new(root, world.get::<ActorRig>(root).unwrap());
        world.entity_mut(part).insert(source);
    }
    world
        .entity_mut(root)
        .add_children(&[original, knee, hip, upper, lower]);
    world
        .run_system_once(move |actors: Query<&ActorRig>, names: Query<&Name>| {
            let mut joints = [new_hip, new_knee];
            remap_joints(&mut joints, actors.get(root).unwrap(), &names);
            assert_eq!(joints, [hip, knee]);
        })
        .unwrap();
    app.update();
    let visible = |app: &App, id| *app.world().get::<Visibility>(id).unwrap();
    assert_eq!(visible(&app, original), Visibility::Inherited);
    assert_eq!(visible(&app, upper), Visibility::Hidden);
    app.world_mut()
        .entity_mut(lower)
        .insert(NativeSkinPalette::default());
    app.update();
    assert!(app.world().get_entity(original).is_err());
    assert!(app.world().get_entity(surface).is_err());
    assert_eq!(
        app.world().get::<ActorRig>(root).unwrap().sockets["j_hip_ri"],
        hip
    );
    for id in [root, upper, lower] {
        assert_eq!(visible(&app, id), Visibility::Inherited);
    }
    for part in [root, upper, lower] {
        assert_eq!(
            model_owner(
                app.world().get::<ActorRig>(part),
                app.world().get::<ActorSkin>(part)
            ),
            Some(actor)
        );
    }
    assert_eq!(model_owner(None, None), None);
    assert_eq!(app.world().get::<Transform>(knee).unwrap().scale, Vec3::ONE);
    assert!(app.world().get::<Applied>(root).is_some());
    assert!(app.world().get::<Pending>(root).is_none());
}
