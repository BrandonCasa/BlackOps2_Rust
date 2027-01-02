//! The host owns survival rounds. Clients submit controls and display snapshots.
mod collision;
mod display;
mod encounters;
mod ordnance;
mod replication;
mod salvage;
mod survivors;
#[cfg(test)]
mod tests;

use super::{
    LevelReady, MatchConfig,
    combat::Control,
    network::{Client, Server},
};
use crate::{
    GameState,
    assets::{GameDefinition, LaunchOptions},
    gameplay::Session,
    life::{PlayerLethalPolicy, Vitality},
    maps::MapId,
    movement::{Mobility, SprintState},
    navigation::Navigation,
    player::{Player, player_bounds, starting_weapons},
    player_health::Recovery,
    weapons::WeaponInventory,
};
use avian3d::prelude::*;
use bevy::prelude::*;

const REVIVE_SECONDS: f32 = 3.;
const DOWNED_SECONDS: f32 = 30.;

#[derive(Component)]
pub(super) struct Survivor {
    pub(super) id: u8,
    name: String,
    prompt: String,
    pub(super) player: Player,
    inventory: WeaponInventory,
    kills: u32,
    points: u32,
    downed: f32,
    revive: f32,
    goo_contact: bool,
    previous: Control,
}

impl Survivor {
    fn new(id: u8, name: String, game: &GameDefinition) -> Self {
        Self {
            id,
            name,
            prompt: String::new(),
            player: Player::standing(&game.tuning, game.yaw),
            inventory: starting_weapons(game),
            points: 500,
            kills: 0,
            downed: 0.,
            revive: 0.,
            goo_contact: false,
            previous: default(),
        }
    }

    fn spawn(id: u8, name: String, game: &GameDefinition) -> impl Bundle {
        Self::new(id, name, game).into_bundle(game)
    }

    fn into_bundle(self, game: &GameDefinition) -> impl Bundle {
        let profile = &game.tuning;
        let health = game.player_health.maximum;
        let vitality = Vitality::human(
            health,
            health,
            1,
            PlayerLethalPolicy::DownWithEligibleTeammate,
        )
        .expect("Invalid player health");
        let spawn = match game.map {
            MapId::DeadAir => game
                .spawn_points
                .get(self.id as usize)
                .copied()
                .unwrap_or(game.spawn),
            _ => game.spawn,
        };
        let position = Vec3::from_array(spawn) + Vec3::Y * (profile.standing_height * 0.5);
        (
            self,
            Input(Control::looking(game.yaw, 0.)),
            Transform::from_translation(position),
            Visibility::Inherited,
            RigidBody::Kinematic,
            CustomPositionIntegration,
            player_bounds(profile.radius, profile.standing_height),
            CollisionLayers::NONE,
            SprintState::new(profile.sprint_seconds),
            Mobility::default(),
            Recovery::default(),
            vitality,
        )
    }
}

#[derive(Component)]
pub(super) struct Input(pub(super) Control);

#[derive(Component)]
struct Walker {
    id: u32,
    attack: f32,
    goal: Option<Vec3>,
    rethink: f32,
    vertical: f32,
    stuck: f32,
    speed: f32,
    slide: Option<ordnance::Slide>,
}

impl Walker {
    fn new(id: u32) -> Self {
        Self {
            id,
            attack: 0.,
            goal: None,
            rethink: 0.,
            vertical: 0.,
            stuck: 0.,
            speed: 0.,
            slide: None,
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct Survival {
    pub(super) round: u32,
    pub(super) remaining: u32,
    pub(super) intermission: f32,
    pub(super) over: bool,
    next_spawn: f32,
    serial: u32,
    ordnance: ordnance::Ordnance,
    workbench: ordnance::Workbench,
    salvage: Option<salvage::Team>,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SurvivalStep {
    Receive,
    Override,
    Simulate,
    Publish,
}

pub(super) fn install(app: &mut App, config: &MatchConfig, headless: bool) -> Result<(), String> {
    let map = MapId::parse(&config.map).ok_or("Unknown Zombies map")?;
    let root = map.root(&config.asset_root);
    if map != MapId::DeadAir && !root.join("collision-bevy.glb").is_file() {
        return Err(format!(
            "Export {} before starting a match. Missing collision-bevy.glb",
            map.title()
        ));
    }
    let client = app.world().contains_resource::<Client>();
    let game = if map == MapId::DeadAir {
        GameDefinition::load_dead_air(&root)
    } else if headless {
        GameDefinition::load_headless_survival(&root, !client)
    } else {
        GameDefinition::try_load_from_root(&root)
    }?;
    if game.map != map {
        return Err("Zombies export and map do not agree".into());
    }
    if !client {
        collision::install(app, &root, &game)?;
        if !headless {
            app.world_mut().resource_mut::<Server>().reserve_host();
            app.world_mut()
                .spawn(Survivor::spawn(0, config.name.clone(), &game));
        }
        app.init_resource::<Session>()
            .init_resource::<Navigation>()
            .add_systems(Startup, crate::navigation::reset);
    }
    if headless {
        app.insert_resource(LevelReady);
    } else {
        super::scene::survival(app, &root, &game)?;
        if map == MapId::DeadAir {
            crate::maps::dead_air::install_coop(app);
            crate::weapons::dead_air::install_models(app);
            salvage::install(app);
        }
        display::install(app);
    }
    app.insert_resource(LaunchOptions { asset_root: root })
        .insert_resource(game)
        .insert_resource(map)
        .insert_state(GameState::Playing)
        .init_resource::<Survival>()
        .configure_sets(
            FixedUpdate,
            (
                SurvivalStep::Receive,
                display::LocalInput,
                SurvivalStep::Override,
                SurvivalStep::Simulate,
                SurvivalStep::Publish,
            )
                .chain(),
        );
    ordnance::install(app, headless);
    replication::install(app);
    #[cfg(feature = "dev-tools")]
    app.add_systems(FixedUpdate, override_input.in_set(SurvivalStep::Override));
    if !client {
        app.add_systems(
            FixedUpdate,
            (
                encounters::rounds,
                survivors::movement,
                survivors::interact,
                salvage::tick.run_if(|game: Res<GameDefinition>| game.map == MapId::DeadAir),
                survivors::shoot,
                ordnance::advance,
                crate::navigation::refresh,
                encounters::chase,
                crate::player_health::regenerate::<Survivor>,
                survivors::revive,
            )
                .chain()
                .in_set(SurvivalStep::Simulate)
                .run_if(resource_exists::<LevelReady>),
        );
    }
    Ok(())
}

#[cfg(feature = "dev-tools")]
fn override_input(mut inputs: Query<(&super::combat::ScriptedControl, &mut Input)>) {
    for (scripted, mut input) in &mut inputs {
        input.0 = scripted.0;
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World) -> serde_json::Value {
    replication::inspect(world)
}

#[cfg(feature = "dev-tools")]
pub(super) fn grant(world: &mut World, slot: u8, weapon: &str) -> Result<(), String> {
    if world.contains_resource::<Client>() {
        return Err("The survival host owns weapon grants".into());
    }
    let id = weapon.strip_prefix("weapon.").unwrap_or(weapon);
    world.resource_scope(|world, game: Mut<GameDefinition>| {
        if id != "m1911_zm"
            && !(game.map == MapId::DieRise && matches!(id, "slipgun_zm" | "slipgun_upgraded_zm"))
        {
            return Err("Unsupported survival test weapon".into());
        }
        let gun = game
            .content
            .weapon_named(&format!("weapon.{id}"))
            .ok_or_else(|| format!("Weapon unavailable on this map: {id}"))?;
        let mut survivors = world.query::<&mut Survivor>();
        let mut player = survivors
            .iter_mut(world)
            .find(|s| s.id == slot)
            .ok_or_else(|| format!("No survivor in slot {slot}"))?;
        player.inventory.equip_from_menu(gun);
        if !player
            .inventory
            .active()
            .is_some_and(|w| w.definition == gun.id)
        {
            return Err("The requested weapon could not be equipped".into());
        }
        Ok(())
    })
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect_audio(world: &mut World) -> Option<serde_json::Value> {
    use crate::audio::{PlayingSound, SemanticPlayback, SoundRequest, SoundSource};
    use serde_json::json;

    // Sample the existing mixer only when a graphical client is inspected.
    let listener = world
        .query_filtered::<&GlobalTransform, With<crate::rendering::GameCamera>>()
        .single(world)
        .ok()?
        .translation();
    let local = world.get_resource::<Client>().map_or(Some(0), Client::slot);
    let pending = world.query::<&SoundRequest>().iter(world).count();
    let mut voices = world.query::<(Entity, &PlayingSound, &SemanticPlayback, &Transform)>();
    let levels = &world.resource::<crate::input::ControlSettings>().audio;
    let voices = voices
        .iter(world)
        .map(|(id, sound, playback, pose)| {
            let owner = match sound.source {
                SoundSource::Entity { entity, .. } => Some(entity),
                SoundSource::World(_) => None,
            };
            let player = owner.and_then(|entity| {
                world.get::<Survivor>(entity).map(|s| s.id).or_else(|| {
                    let view = world.get::<crate::presentation::Rig>(entity)
                        .map_or(entity, |rig| rig.owner);
                    world.get::<Player>(view).and(local)
                })
            });
            let walker = owner.and_then(|entity| world.get::<Walker>(entity).map(|w| w.id));
            json!({
                "id": id.to_bits(), "alias": sound.alias, "channel": format!("{:?}", sound.channel),
                "player": player, "walker": walker, "looping": sound.looping,
                "position": pose.translation.to_array(), "distance": listener.distance(pose.translation),
                "accepted": playback.accepted, "mix": playback.voice_snapshot(),
            })
        })
        .collect::<Vec<_>>();
    Some(json!({
        "listener": listener.to_array(), "pending": pending, "voices": voices,
        "master": levels.master, "effects": levels.effects, "dialogue": levels.dialogue, "music": levels.music,
    }))
}
