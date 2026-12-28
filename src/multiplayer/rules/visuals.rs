use super::{MatchRules, Mode};
use crate::{
    assets::SOURCE_UNIT_METERS,
    multiplayer::{
        Level, LevelReady,
        arsenal::Models,
        combat::{CombatSet, LocalPlayer, Soldier},
    },
    player::Player,
};
use bevy::{prelude::*, world_serialization::WorldAssetRoot};
use std::f32::consts::{FRAC_PI_2, TAU};

pub fn install_objectives(app: &mut App) {
    app.add_systems(
        Update,
        show_objectives
            .in_set(CombatSet::Presentation)
            .run_if(resource_exists::<LevelReady>)
            .run_if(resource_exists::<Models>),
    );
}

#[derive(Component)]
struct ObjectiveModel;

struct Instance {
    entity: Entity,
    model: &'static str,
}

fn show_objectives(
    mut commands: Commands,
    time: Res<Time>,
    server: Res<AssetServer>,
    models: Res<Models>,
    level: Res<Level>,
    rules: Res<MatchRules>,
    soldiers: Query<(&Soldier, &Player, &Transform, Has<LocalPlayer>)>,
    mut poses: Query<&mut Transform, (With<ObjectiveModel>, Without<Soldier>)>,
    mut instances: Local<Vec<Option<Instance>>>,
) {
    let count = rules.prop_count();
    if instances.len() > count {
        for old in instances.drain(count..).flatten() {
            commands.entity(old.entity).try_despawn();
        }
    }
    if count == 0 {
        return;
    }
    instances.resize_with(count, || None);
    let viewer = soldiers.iter().find(|p| p.3).map(|p| p.0.id);
    let factions = models.factions(&level.map);
    for (index, slot) in instances.iter_mut().enumerate() {
        let Some(prop) = rules.prop(index, viewer, factions) else {
            if let Some(old) = slot.take() {
                commands.entity(old.entity).try_despawn();
            }
            continue;
        };
        let mut position = prop.position;
        let mut yaw = prop.yaw;
        if let Some(id) = prop.carrier
            && let Some((_, player, pose, _)) = soldiers.iter().find(|p| p.0.id == id)
        {
            yaw = player.yaw;
            position = pose.translation + Quat::from_rotation_y(yaw) * Vec3::Z * 0.28;
        } else if rules.mode == Mode::KillConfirmed {
            yaw = time.elapsed_secs_wrapped() * TAU;
            position.y += (18.0 + 6.0 * yaw.cos()) * SOURCE_UNIT_METERS;
        }
        let pose = Transform {
            translation: position,
            rotation: Quat::from_rotation_y(yaw + FRAC_PI_2),
            scale: Vec3::splat(SOURCE_UNIT_METERS),
        };
        if let Some(existing) = slot
            && let Ok(mut transform) = poses.get_mut(existing.entity)
        {
            if existing.model == prop.model {
                transform.set_if_neq(pose);
                continue;
            }
            commands.entity(existing.entity).despawn();
        }
        *slot = models.objective(prop.model).map(|path| Instance {
            entity: commands
                .spawn((
                    ObjectiveModel,
                    WorldAssetRoot(server.load(path.to_owned())),
                    pose,
                ))
                .id(),
            model: prop.model,
        });
    }
}
