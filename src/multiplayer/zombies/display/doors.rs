use crate::{
    access::{self, DoorProp, ZoneAccess},
    assets::GameDefinition,
    environment::brushes::MapBrush,
    maps::{self, MapId},
    multiplayer::{LevelReady, zombies::SurvivalStep},
    origins::content::ContentId,
};
use bevy::prelude::*;
use std::collections::BTreeSet;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        Update,
        (
            clear,
            origins,
            maps::doors::assemble,
            maps::dead_air::bulkheads::build.run_if(is_dead_air),
            mark,
        )
            .chain()
            .run_if(rebuild),
    )
    .add_systems(
        FixedUpdate,
        access::opening
            .after(SurvivalStep::Simulate)
            .run_if(resource_exists::<LevelReady>),
    );
}

fn is_dead_air(game: Res<GameDefinition>) -> bool {
    game.map == MapId::DeadAir
}

// Keep the marker after the opening animation removes DoorProp. The next
// game restores brush transforms and respawns script models, including debris.
#[derive(Component)]
struct DoorModel;

fn clear(mut commands: Commands, models: Query<(Entity, Has<MapBrush>), With<DoorModel>>) {
    for (entity, brush) in &models {
        if brush {
            commands.entity(entity).remove::<(DoorModel, DoorProp)>();
        } else {
            commands.entity(entity).despawn();
        }
    }
}

fn origins(mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>) {
    if game.map != MapId::Origins {
        return;
    }
    for door in &game.access.doors {
        if door.debris {
            continue;
        }
        for model in door.models(&game, &server) {
            commands.spawn(model);
        }
    }
}

fn mark(mut commands: Commands, props: Query<Entity, With<DoorProp>>) {
    for entity in &props {
        commands.entity(entity).insert(DoorModel);
    }
}

#[derive(Default)]
struct DoorHistory(Option<BTreeSet<ContentId>>);

impl DoorHistory {
    fn update(&mut self, open: &BTreeSet<ContentId>) -> bool {
        let Some(previous) = &mut self.0 else {
            self.0 = Some(open.clone());
            return true;
        };
        if previous == open {
            return false;
        }
        let closed = !previous.is_subset(open);
        previous.clone_from(open);
        closed
    }
}

fn rebuild(
    ready: Option<Res<LevelReady>>,
    access: Res<ZoneAccess>,
    mut history: Local<DoorHistory>,
) -> bool {
    ready.is_some() && (history.0.is_none() || access.is_changed()) && history.update(&access.open)
}

#[test]
fn joins_and_resets_rebuild_the_scene_but_purchases_only_animate() {
    let mut history = DoorHistory::default();
    let first = ContentId("door.one".into());
    let mut connections = BTreeSet::from([first.clone()]);
    assert!(history.update(&connections));
    assert!(!history.update(&connections));
    connections.insert(ContentId("door.two".into()));
    assert!(!history.update(&connections));
    connections.remove(&first);
    assert!(history.update(&connections));
    assert!(!history.update(&connections));
    connections.insert(first);
    assert!(!history.update(&connections));
}
