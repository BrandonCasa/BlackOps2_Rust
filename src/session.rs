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
    Prepare,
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
        app.init_schedule(SessionTeardown)
            .init_resource::<SessionId>()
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
                    SessionSetup::Prepare,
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
    world.run_schedule(SessionTeardown);
}

/// Runs synchronously after session entities are removed, both on restart and return to menu.
/// Plugins register cleanup alongside the resources and messages they own.
#[derive(bevy::ecs::schedule::ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SessionTeardown;

pub(crate) fn clear<M: Message>(mut messages: ResMut<Messages<M>>) {
    messages.clear();
}

pub(crate) fn reset<R: Resource<Mutability = bevy::ecs::component::Mutable> + Default>(
    mut resource: ResMut<R>,
) {
    *resource = R::default();
}

fn finish_starting_session(
    player: Query<(), With<Player>>,
    scenes: Query<(&WorldAssetRoot, Option<&WorldInstance>)>,
    server: Res<AssetServer>,
    spawner: Res<WorldInstanceSpawner>,
    rigs: Query<(Entity, &crate::presentation::Rig)>,
    viewmodels: crate::rendering::animated_models::ViewmodelReadiness,
    textures: Res<crate::presentation::camo::PackMaterials>,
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
        || rigs.iter().any(|(entity, rig)| {
            !rig.ready || (!rig.arms && !rig.attached) || (!rig.knife && !viewmodels.ready(entity))
        })
    {
        return;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct MapState(u32);
    #[derive(Message)]
    struct MapEvent;

    #[test]
    fn teardown_only_runs_installed_owners_after_despawning() {
        let mut app = App::new();
        app.insert_resource(MapState(7))
            .add_message::<MapEvent>()
            .add_systems(
                SessionTeardown,
                (
                    reset::<MapState>,
                    clear::<MapEvent>,
                    |entities: Query<(), With<SessionEntity>>| assert!(entities.is_empty()),
                ),
            );
        let world = app.world_mut();
        let persistent = world.spawn_empty().id();
        world.spawn(SessionEntity);
        world.write_message(MapEvent);
        teardown(world);
        teardown(world);
        assert!(world.get_entity(persistent).is_ok());
        assert_eq!(world.resource::<MapState>().0, 0);
        assert!(world.resource::<Messages<MapEvent>>().is_empty());
    }
}
