use crate::{
    GameState,
    gameplay::{Session, SessionEntity},
    presentation::{Rig, camo},
    rendering::animated_models::{AnimatedModelInstance, NativeSkinPalette},
};
use bevy::{
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use std::{hash::BuildHasher, time::Duration};
#[derive(Default, Resource, Debug, Clone, Copy, Eq, PartialEq, serde::Serialize)]
pub(crate) struct SessionId(pub u64);
#[derive(Hash, PartialEq, Eq, Debug, Clone, Copy, SystemSet)]
pub(crate) enum SessionSetup {
    Initialize,
    Prepare,
    World,
    Player,
}

#[derive(Default, Resource)]
pub(crate) struct SessionClock(Duration);
impl SessionClock {
    pub(crate) fn elapsed(&self, time: &Time<Virtual>) -> Duration {
        time.elapsed().saturating_sub(self.0)
    }
    pub(crate) fn milliseconds(&self, time: &Time<Virtual>) -> i32 {
        self.elapsed(time)
            .as_millis()
            .try_into()
            .expect("Session elapsed time exceeds the source clock range")
    }
    pub(crate) fn source_milliseconds(&self, time: &Time<Virtual>) -> i32 {
        let ms = self.milliseconds(time);
        ms - ms % 50
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, bevy::ecs::schedule::ScheduleLabel)]
pub(crate) struct SessionTeardown;
pub(crate) fn clear<M: Message>(mut queue: ResMut<Messages<M>>) {
    queue.clear()
}

pub(crate) fn reset<R: Default + Resource<Mutability = bevy::ecs::component::Mutable>>(
    mut data: ResMut<R>,
) {
    *data = default()
}

pub(crate) fn teardown(world: &mut World) {
    let mut roots = world.query_filtered::<Entity, With<SessionEntity>>();
    let ids = roots.iter(world).collect::<Vec<_>>();
    for id in ids {
        if world.get_entity(id).is_ok() {
            world.despawn(id);
        }
    }
    world.run_schedule(SessionTeardown);
}

fn begin(world: &mut World) {
    teardown(world);
    let mut clock = world.resource_mut::<Time<Virtual>>();
    clock.unpause();
    let start = clock.elapsed();
    world.insert_resource(SessionClock(start));
    let id = world
        .resource::<SessionId>()
        .0
        .checked_add(1)
        .expect("Session identity exhausted");
    world.insert_resource(SessionId(id));
    let game = world.resource::<crate::assets::GameDefinition>();
    let mut run = Session {
        seed: std::hash::RandomState::new().hash_one(std::process::id()),
        character: game.audio.character,
        difficulty: *world.resource::<crate::frontend::Difficulty>(),
        spawn_timer: Timer::from_seconds(game.rounds.initial_spawn_seconds, TimerMode::Once),
        pending: game.rounds.population(1),
        ..default()
    };

    #[cfg(feature = "dev-tools")]
    crate::validation::initialize(world, &mut run);
    run.character = (run.seed % 4) as usize;
    world.insert_resource(run);
}

fn ready(
    mut movie: ResMut<crate::cinematics::LoadingPlayback>,
    mut state: ResMut<NextState<GameState>>,
    mut view: Query<&mut Camera, With<crate::rendering::GameCamera>>,
    players: Query<(), With<crate::player::Player>>,
    rigs: Query<&Rig>,
    models: Query<(&AnimatedModelInstance, Option<&NativeSkinPalette>)>,
    scenes: Query<(&WorldAssetRoot, Option<&WorldInstance>)>,
    pool: Res<WorldInstanceSpawner>,
    assets: Res<AssetServer>,
    pack: Res<camo::PackMaterials>,
) {
    movie.skippable = false;
    if players.is_empty() || rigs.is_empty() || !camo::assets_ready(&assets, &pack) {
        return;
    }
    for rig in &rigs {
        if !(rig.ready && (rig.arms || rig.attached)) {
            return;
        }
    }
    for (model, skin) in &models {
        if skin.is_none() || !assets.is_loaded_with_dependencies(model.model.id()) {
            return;
        }
    }
    for (root, instance) in &scenes {
        let Some(i) = instance else { return };
        if !pool.instance_is_ready(**i) || !assets.is_loaded_with_dependencies(root.0.id()) {
            return;
        }
    }
    if let Ok(mut camera) = view.single_mut() {
        camera.is_active = true;
        if !movie
            .first_frame
            .get_or_insert_with(Default::default)
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return;
        }
    }
    movie.skippable = true;
    if movie.done {
        state.set(GameState::Playing)
    }
}

pub(crate) struct SessionPlugin;
impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        use GameState::{Paused, StartingSession};
        use SessionSetup as Stage;
        let setup = (
            Stage::Initialize,
            Stage::Prepare,
            Stage::World,
            Stage::Player,
        );
        app.init_resource::<SessionClock>()
            .init_resource::<SessionId>()
            .init_schedule(SessionTeardown)
            .configure_sets(OnEnter(StartingSession), setup.chain())
            .add_systems(OnEnter(StartingSession), begin.in_set(Stage::Initialize))
            .add_systems(Update, ready.run_if(in_state(StartingSession)))
            .add_systems(OnEnter(Paused), |mut t: ResMut<Time<Virtual>>| t.pause())
            .add_systems(OnExit(Paused), |mut t: ResMut<Time<Virtual>>| t.unpause());
    }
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
