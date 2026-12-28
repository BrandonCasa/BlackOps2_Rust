use crate::{
    access::{self, DoorEvidence, DoorProp, ZoneAccess},
    assets::GameDefinition,
    environment::brushes::MapBrush,
    maps::{self, MapId},
    multiplayer::{LevelReady, zombies::SurvivalStep},
    origins::content::ContentId,
};
use bevy::prelude::*;
use std::collections::BTreeSet;

pub(super) fn install(app: &mut App) {
    app.init_resource::<DoorEvidence>()
        .add_systems(
            Update,
            (clear, origins, maps::doors::assemble, mark)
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

// Keep the marker after the opening animation removes DoorProp. The next
// game restores brush transforms and respawns script models, including debris.
#[derive(Component)]
struct DoorModel;

fn clear(
    mut commands: Commands,
    models: Query<(Entity, Has<MapBrush>), With<DoorModel>>,
    mut evidence: ResMut<DoorEvidence>,
) {
    *evidence = default();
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
        let sound = door
            .sound
            .as_ref()
            .and_then(|id| game.audio.bindings.get(&id.0));
        for part in &door.props {
            let Some(scene) = game
                .content
                .presentations
                .iter()
                .find(|item| item.id == part.presentation)
                .and_then(|item| item.scene.as_ref())
            else {
                continue;
            };
            let start = Transform::from_translation(Vec3::from_array(part.position))
                .with_rotation(Quat::from_rotation_y(part.yaw));
            let mut end = start;
            end.translation += Vec3::from_array(part.offset);
            commands.spawn((
                DoorProp::new(door, start, end, 0., sound.cloned()),
                WorldAssetRoot(server.load(scene.clone())),
                start,
                Visibility::Inherited,
            ));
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
