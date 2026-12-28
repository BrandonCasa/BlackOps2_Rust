//! The host owns survival rounds. Clients submit controls and display snapshots.
mod collision;
mod display;
mod encounters;
mod replication;
mod survivors;

use super::{
    LevelReady, MatchConfig,
    combat::Control,
    network::{Client, Event, InputBuffer, MAX_ZOMBIES_PLAYERS, Server},
};
use crate::{
    GameState,
    access::ZoneAccess,
    assets::{GameDefinition, LaunchOptions},
    gameplay::Session,
    life::{PlayerLethalPolicy, ReviveToken, Vitality},
    maps::MapId,
    movement::{Mobility, SprintState},
    navigation::Navigation,
    player::{Player, player_bounds, starting_weapons},
    player_health::{HealthEvidence, Recovery},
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
    attempt: Option<ReviveToken>,
    previous: Control,
}

impl Survivor {
    fn new(id: u8, name: String, game: &GameDefinition) -> Self {
        Self {
            id,
            name,
            prompt: String::new(),
            player: Player {
                yaw: game.yaw,
                pitch: 0.,
                velocity: Vec3::ZERO,
                height: game.tuning.standing_height,
                grounded: false,
                crouched: false,
                prone: false,
                eye_height: game.tuning.eye_height,
            },
            inventory: starting_weapons(game),
            points: 500,
            kills: 0,
            downed: 0.,
            revive: 0.,
            attempt: None,
            previous: default(),
        }
    }

    fn spawn(id: u8, name: String, game: &GameDefinition) -> impl Bundle {
        let profile = &game.tuning;
        let health = game.player_health.maximum;
        let vitality = Vitality::human(
            health,
            health,
            1,
            PlayerLethalPolicy::DownWithEligibleTeammate,
        )
        .expect("Invalid player health");
        let position = Vec3::from_array(game.spawn) + Vec3::Y * (profile.standing_height * 0.5);
        (
            Self::new(id, name, game),
            Input(Control {
                yaw: game.yaw,
                ..default()
            }),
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
    for path in ["game.json", "collision-bevy.glb", "source-weapons.json"] {
        if !root.join(path).is_file() {
            return Err(format!(
                "Export {} before starting a match. Missing {path}",
                map.title()
            ));
        }
    }
    let game = GameDefinition::load_from_root(&root);
    if game.map != map {
        return Err("Zombies export and map do not agree".into());
    }
    let client = app.world().contains_resource::<Client>();
    if !client {
        collision::install(app, &root, &game)?;
        if !headless {
            app.world_mut().resource_mut::<Server>().reserve_host();
            app.world_mut()
                .spawn(Survivor::spawn(0, config.name.clone(), &game));
        }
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
        app.insert_resource(access)
            .init_resource::<Session>()
            .init_resource::<Navigation>()
            .init_resource::<HealthEvidence>()
            .add_systems(Startup, crate::navigation::reset);
    }
    if headless {
        app.insert_resource(LevelReady);
    } else {
        super::scene::survival(app, &root, &game)?;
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
    replication::install(app);
    #[cfg(feature = "dev-tools")]
    app.add_systems(FixedUpdate, override_input.in_set(SurvivalStep::Override));
    if client {
        app.add_systems(
            FixedUpdate,
            (
                replication::receive_frame.in_set(SurvivalStep::Receive),
                replication::send_input.in_set(SurvivalStep::Publish),
            ),
        );
    } else {
        app.add_systems(
            FixedUpdate,
            (
                receive.in_set(SurvivalStep::Receive),
                (
                    encounters::rounds,
                    survivors::movement,
                    survivors::interact,
                    survivors::shoot,
                    encounters::chase,
                    crate::player_health::regenerate::<Survivor>,
                    survivors::revive,
                )
                    .chain()
                    .in_set(SurvivalStep::Simulate)
                    .run_if(resource_exists::<LevelReady>),
                replication::broadcast.in_set(SurvivalStep::Publish),
            ),
        );
    }
    Ok(())
}

fn receive(
    mut commands: Commands,
    mut server: ResMut<Server>,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut players: Query<(Entity, &Survivor, &mut Input)>,
    mut pending: Local<[Option<InputBuffer<Control>>; MAX_ZOMBIES_PLAYERS as usize]>,
) {
    let mut slots = [None; MAX_ZOMBIES_PLAYERS as usize];
    for (entity, player, _) in &players {
        slots[player.id as usize] = Some(entity);
    }
    for event in server.drain::<Control>() {
        match event {
            Event::Joined { slot, name } => {
                let entity = commands.spawn(Survivor::spawn(slot, name, &game)).id();
                slots[slot as usize] = Some(entity);
                pending[slot as usize] = Some(InputBuffer::default());
            }
            Event::Left { slot } => {
                pending[slot as usize] = None;
                if let Some(entity) = slots[slot as usize].take() {
                    commands.entity(entity).despawn();
                }
            }
            Event::Input { slot, value } => {
                if let Some(buffer) = &mut pending[slot as usize]
                    && let Some(control) = value.normalized()
                {
                    buffer.push(control);
                }
            }
        }
    }
    for (slot, buffer) in slots.into_iter().zip(pending.iter_mut()) {
        let (Some(entity), Some(buffer)) = (slot, buffer) else {
            continue;
        };
        let next = buffer.sample(time.delta_secs());
        if let Ok((_, _, mut input)) = players.get_mut(entity) {
            if let Some(control) = next {
                input.0 = control;
            } else if buffer.stale() {
                input.0 = Control {
                    yaw: input.0.yaw,
                    pitch: input.0.pitch,
                    ..default()
                };
            }
        } else if let Some(control) = next {
            commands.entity(entity).insert(Input(control));
        }
    }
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
