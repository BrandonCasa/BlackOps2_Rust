use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{Session, SessionEntity},
    player::Player,
};
use bevy::{
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use std::hash::BuildHasher;

#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct SessionId(pub u64);

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SessionSetup {
    Initialize,
    World,
    Player,
}

#[derive(Resource, Default)]
pub(crate) struct SessionClock(std::time::Duration);
impl SessionClock {
    pub(crate) fn elapsed(&self, time: &Time<Virtual>) -> std::time::Duration {
        time.elapsed().saturating_sub(self.0)
    }
    pub(crate) fn milliseconds(&self, time: &Time<Virtual>) -> i32 {
        i32::try_from(self.elapsed(time).as_millis())
            .expect("Session elapsed time exceeds the source clock range")
    }
    pub(crate) fn source_milliseconds(&self, time: &Time<Virtual>) -> i32 {
        self.milliseconds(time) / 50 * 50
    }
}

pub(crate) struct SessionPlugin;
impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SessionId>()
            .init_resource::<SessionClock>()
            .add_systems(
                OnEnter(GameState::Paused),
                |mut time: ResMut<Time<Virtual>>| time.pause(),
            )
            .add_systems(
                OnExit(GameState::Paused),
                |mut time: ResMut<Time<Virtual>>| time.unpause(),
            )
            .configure_sets(
                OnEnter(GameState::StartingSession),
                (
                    SessionSetup::Initialize,
                    SessionSetup::World,
                    SessionSetup::Player,
                )
                    .chain(),
            )
            .add_systems(
                OnEnter(GameState::StartingSession),
                initialize.in_set(SessionSetup::Initialize),
            )
            .add_systems(
                Update,
                finish_starting_session.run_if(in_state(GameState::StartingSession)),
            );
    }
}

fn initialize(world: &mut World) {
    teardown(world);
    world.resource_mut::<Time<Virtual>>().unpause();
    world.insert_resource(SessionClock(world.resource::<Time<Virtual>>().elapsed()));
    let next = world
        .resource::<SessionId>()
        .0
        .checked_add(1)
        .expect("Session identity exhausted");
    world.insert_resource(SessionId(next));
    let definition = world.resource::<GameDefinition>();
    let mut session = Session {
        difficulty: *world.resource::<crate::frontend::Difficulty>(),
        character: definition.audio.character,
        pending: definition.rounds.population(1),
        spawn_timer: Timer::from_seconds(definition.rounds.initial_spawn_seconds, TimerMode::Once),
        ..default()
    };
    session.seed = std::collections::hash_map::RandomState::new().hash_one(std::process::id());
    #[cfg(feature = "dev-tools")]
    crate::validation::initialize(world, &mut session);
    session.character = (session.seed % 4) as usize;
    world.insert_resource(session);
    world.insert_resource(crate::quests::MainQuest::reset(
        *world.resource::<crate::frontend::Difficulty>(),
    ));
    world.insert_resource(crate::powerups::PowerupEffects::default());
    world.insert_resource(crate::powerups::Drops::default());
    world.insert_resource(crate::rounds::Population::default());
    crate::environment::weather::reset(world);
    world.insert_resource(crate::environment::parts::Parts::default());
    world.insert_resource(crate::environment::digging::Digging::default());
    world.insert_resource(crate::environment::support::EnvironmentEvidence::default());
    world.insert_resource(crate::equipment::EquipmentEvidence::default());
}

pub(crate) fn teardown(world: &mut World) {
    let entities: Vec<_> = world
        .query_filtered::<Entity, With<SessionEntity>>()
        .iter(world)
        .collect();
    for entity in entities {
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
    crate::solo_revive::reset(world);
    crate::enemies::reset(world);
    crate::generators::reset(world);
    crate::robots::reset_session(world);
    world.insert_resource(crate::panzer::PanzerWaves::default());
    world.resource_mut::<crate::damage::DamageQueue>().0.clear();
    world
        .resource_mut::<crate::equipment::BlastQueue>()
        .0
        .clear();
    world.insert_resource(crate::interactions::InteractionFocus::default());
    crate::input::reset(world);
    world.insert_resource(crate::player::TickActions::default());
    world.insert_resource(crate::access::CurrentZone::default());
    world.insert_resource(crate::access::PlayerZoneContacts::default());
    world.insert_resource(crate::access::ZoneScan::default());
    clear::<crate::access::NewZoneActive>(world);
    clear::<crate::damage::DamageApplied>(world);
    clear::<crate::damage::EnemyDeath>(world);
    clear::<crate::player_health::PlayerDamage>(world);
    clear::<crate::player_health::PlayerDeath>(world);
    clear::<crate::solo_revive::PlayerDowned>(world);
    clear::<crate::perk_effects::ReloadEvent>(world);
    clear::<crate::movement::Landing>(world);
    clear::<crate::environment::Footstep>(world);
    clear::<crate::input::RestartGame>(world);
    clear::<crate::frontend::FrontendAction>(world);
    world.insert_resource(crate::lures::Attractions::default());
    clear::<crate::rounds::RoundStarted>(world);
    clear::<crate::rounds::RoundEnding>(world);
    clear::<crate::environment::support::EnvironmentalHit>(world);
    clear::<crate::environment::digging::DigWeaponShared>(world);
    clear::<crate::access::ZoneFlagSet>(world);
    crate::environment::triggers::reset(world);
    clear::<crate::quests::SoulCollected>(world);
    clear::<crate::projectiles::ProjectileImpact>(world);
    clear::<crate::robots::RobotStomp>(world);
    clear::<crate::panzer::PanzerDestroyed>(world);
    clear::<crate::panzer::PanzerClawReleased>(world);
    clear::<crate::tablets::BeaconStrike>(world);
}

fn clear<M: Message>(world: &mut World) {
    world.resource_mut::<Messages<M>>().clear();
}

fn finish_starting_session(
    player: Query<(), With<Player>>,
    scenes: Query<(&WorldAssetRoot, Option<&WorldInstance>)>,
    server: Res<AssetServer>,
    spawner: Res<WorldInstanceSpawner>,
    rigs: Query<&crate::presentation::Rig>,
    textures: Query<&crate::presentation::camo::CamoTexture>,
    native_models: Query<(
        &crate::rendering::animated_models::AnimatedModelInstance,
        Option<&crate::rendering::animated_models::NativeSkinPalette>,
    )>,
    mut cinematic: ResMut<crate::cinematics::LoadingPlayback>,
    mut cameras: Query<&mut Camera, With<crate::rendering::GameCamera>>,
    mut next: ResMut<NextState<GameState>>,
) {
    cinematic.skippable = false;
    let scenes_ready = scenes.iter().all(|(scene, instance)| {
        instance.is_some_and(|instance| spawner.instance_is_ready(**instance))
            && server.is_loaded_with_dependencies(scene.0.id())
    });
    let textures_ready = crate::presentation::camo::assets_ready(&server, &textures);
    if !scenes_ready
        || !textures_ready
        || native_models.iter().any(|(instance, palette)| {
            palette.is_none() || !server.is_loaded_with_dependencies(instance.model.id())
        })
        || player.is_empty()
        || rigs.is_empty()
        || rigs
            .iter()
            .any(|rig| !rig.ready || (!rig.arms && !rig.attached))
    {
        return;
    }
    // Warm the actual scene behind the intro. Asset readiness alone does not
    // mean the native draws, DLSS inputs and film pipelines have run.
    if let Ok(mut camera) = cameras.single_mut() {
        camera.is_active = true;
        let ready = cinematic.first_frame.get_or_insert_with(Default::default);
        if !ready.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
    }
    cinematic.skippable = true;
    if !cinematic.done {
        return;
    }
    next.set(GameState::Playing);
}
