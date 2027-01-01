//! Station 09's lost watch. Each role is a skeletal performance on the
//! ordinary zombie rig. The native body, face, hit regions and wounds stay
//! on their original animation hierarchy.
use bevy::prelude::*;

mod wardrobe;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Crew {
    Diver,
    Signalman,
    Rigger,
}

impl Crew {
    fn role(seed: u32) -> Self {
        match seed % 3 {
            0 => Self::Diver,
            1 => Self::Signalman,
            _ => Self::Rigger,
        }
    }

    pub(crate) fn for_owner(owner: Entity) -> Self {
        // Gait seeds change on clip transitions. Choose one performance for
        // the whole entity lifetime, including attacks and interrupted walks.
        let seed = owner.index_u32() ^ owner.generation().to_bits();
        Self::role(seed.wrapping_mul(0x9e37_79b9))
    }
}

// Remote walkers have a replicated ID and their own glTF skeletons.
#[derive(Component)]
pub(crate) struct Watch {
    pub(crate) crew: Crew,
    pub(crate) primary: bool,
    pub(crate) sockets: std::collections::HashMap<String, Entity>,
}

impl Watch {
    pub(crate) fn new(id: u32, primary: bool) -> Self {
        Self {
            crew: Crew::role(id),
            primary,
            sockets: default(),
        }
    }
}

pub(super) fn install(app: &mut App) {
    embed(app);
    // The title screen has no session or actor definitions yet.
    app.add_systems(
        Update,
        wardrobe::solo.run_if(in_state(crate::GameState::Playing)),
    );
}

pub(super) fn install_coop(app: &mut App) {
    embed(app);
    app.add_observer(bind_walker)
        .add_systems(Update, wardrobe::replicated);
}

fn embed(app: &mut App) {
    bevy::asset::embedded_asset!(app, "art/crew/diver.glb");
    bevy::asset::embedded_asset!(app, "art/crew/rigger.glb");
    bevy::asset::embedded_asset!(app, "art/crew/signalman.glb");
}

fn outfit(server: &AssetServer, role: Crew) -> Handle<Gltf> {
    match role {
        Crew::Diver => bevy::asset::load_embedded_asset!(server, "art/crew/diver.glb"),
        Crew::Rigger => bevy::asset::load_embedded_asset!(server, "art/crew/rigger.glb"),
        Crew::Signalman => bevy::asset::load_embedded_asset!(server, "art/crew/signalman.glb"),
    }
}

fn bind_walker(
    ready: On<bevy::world_serialization::WorldInstanceReady>,
    mut rigs: Query<&mut Watch>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Ok(mut rig) = rigs.get_mut(ready.entity) else {
        return;
    };
    // The detached face must track the same pose as the body's two neck joints.
    rig.sockets.clear();
    for entity in children.iter_descendants(ready.entity) {
        if let Ok(name) = names.get(entity)
            && crate::enemies::dead_air_motion::tracked(name.as_str())
        {
            rig.sockets.insert(name.as_str().to_owned(), entity);
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use crate::{
        assets::GameDefinition,
        enemies::{ActorRig, Zombie},
        hit_regions::SkeletalReady,
    };
    use serde_json::{Value, json};
    let mut actors = world.query_filtered::<(Entity, &Zombie, &Children), With<SkeletalReady>>();
    let game = world.resource::<GameDefinition>();
    let mut samples = Vec::new();
    for (owner, zombie, children) in actors.iter(world) {
        if !game
            .content
            .enemy(&zombie.definition)
            .is_some_and(|e| e.family == "german")
        {
            continue;
        }
        for child in children.iter() {
            let Some(rig) = world.get::<ActorRig>(child) else {
                continue;
            };
            // The duplicate head on the body is not the rendered face.
            let (name, joint) = if rig.joint(owner, "j_eyeball_ri").is_some() {
                ("j_head", rig.joint(owner, "j_head"))
            } else {
                ("j_spine4", rig.socket(owner, "j_spine4"))
            };
            let Some(pose) = joint.and_then(|entity| world.get::<GlobalTransform>(entity)) else {
                continue;
            };
            samples.push(json!({
                "owner": owner.to_bits(),
                "crew": format!("{:?}",Crew::for_owner(owner)),
                "socket": name,
                "position": pose.translation().to_array(),
                "rotation": pose.rotation().to_array(),
                "visible": world.get::<InheritedVisibility>(child).is_some_and(|v|v.get()),
                "attachment":name == "j_head" && wardrobe::visible(world, owner),
            }));
        }
    }
    Value::Array(samples)
}

#[test]
fn costume_system_waits_for_gameplay_before_reading_session_assets() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    install(&mut app);
    for phase in [crate::GameState::Loading, crate::GameState::MainMenu] {
        app.insert_resource(State::new(phase));
        app.update();
        assert!(
            !app.world()
                .contains_resource::<crate::assets::GameDefinition>()
        );
    }
}

#[test]
fn replicated_face_and_body_use_the_same_performance() {
    for (id, expected) in [Crew::Diver, Crew::Signalman, Crew::Rigger]
        .into_iter()
        .enumerate()
    {
        let body = Watch::new(id as u32, true);
        let face = Watch::new(id as u32, false);
        assert_eq!(body.crew, expected);
        assert_eq!(body.crew, face.crew);
        assert_ne!(body.primary, face.primary);
    }
}

#[cfg(all(test, feature = "dev-tools"))]
#[test]
fn inspection_reads_the_rendered_face_and_body_without_assuming_an_outfit() {
    use crate::{
        enemies::{ActorRig, Zombie},
        hit_regions::SkeletalReady,
        rounds::Gait,
        test_support::{ACTORS, GAME},
    };
    let mut game = GAME.clone();
    let actor = ACTORS
        .enemies
        .iter()
        .find(|e| e.id.0 == "enemy.zombie")
        .unwrap();
    game.content.enemies = vec![actor.clone()];
    let mut world = World::new();
    world.insert_resource(game);
    let owner = world
        .spawn((
            Zombie::new(Vec3::ZERO, actor.id.clone(), Gait::Walk),
            SkeletalReady,
        ))
        .id();
    let chest = world.spawn(GlobalTransform::from_xyz(0., 1.25, 0.)).id();
    let duplicate = world.spawn(GlobalTransform::IDENTITY).id();
    let face = world.spawn(GlobalTransform::from_xyz(0., 1.5, 0.)).id();
    world.spawn((
        ChildOf(owner),
        ActorRig::fixture(
            owner,
            actor.presentation.clone().unwrap(),
            [("j_spine4".into(), chest), ("j_head".into(), duplicate)].into(),
        ),
        InheritedVisibility::VISIBLE,
    ));
    let face_rig = world
        .spawn((
            ChildOf(owner),
            ActorRig::fixture(
                owner,
                actor.parts[0].presentation.clone(),
                [("j_head".into(), face), ("j_eyeball_ri".into(), face)].into(),
            ),
            InheritedVisibility::VISIBLE,
        ))
        .id();
    let state = inspect(&mut world);
    let samples = state.as_array().unwrap();
    assert_eq!(samples.len(), 2);
    assert!(
        samples
            .iter()
            .all(|s| s["attachment"] == false && s["visible"] == true)
    );
    let head = samples.iter().find(|s| s["socket"] == "j_head").unwrap();
    assert_eq!(head["position"][1], 1.5);
    world.despawn(face_rig);
    assert_eq!(inspect(&mut world).as_array().unwrap().len(), 1);
}
