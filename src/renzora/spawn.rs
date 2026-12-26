//! PlayerStart stores world-space feet after transform propagation. Apply a
//! checked override in the game only. The editor can preview the same result.
use super::PlayerStart;
use crate::{assets::GameDefinition, navigation::authoring::MapCollision};
use bevy::prelude::*;

/// Measure the transformed forward direction directly. A rotated child of a
/// nonuniformly scaled parent can have a valid heading even with shear.
pub fn heading(at: &GlobalTransform) -> Option<f32> {
    let matrix = at.affine().matrix3;
    let x = matrix.x_axis.try_normalize()?;
    let y = matrix.y_axis.try_normalize()?;
    let z = matrix.z_axis.try_normalize()?;
    if x.cross(y).dot(z) <= 1e-5 || z.x * z.x + z.z * z.z < 1e-8 {
        return None;
    }
    let yaw = z.x.atan2(z.z);
    yaw.is_finite().then_some(yaw)
}

pub fn validate(
    at: &GlobalTransform,
    game: &GameDefinition,
    collision: &MapCollision,
) -> Result<(Vec3, f32), String> {
    let feet = at.translation();
    if !feet.is_finite() {
        return Err("Invalid feet position".into());
    }
    let yaw = heading(at).ok_or("Check rotation and scale")?;
    // Preserve the exported angle across the ±pi boundary, and allow the
    // author to change just the heading at the original spawn.
    let yaw = if Vec2::from_angle(yaw).abs_diff_eq(Vec2::from_angle(game.yaw), 1e-6) {
        game.yaw
    } else {
        yaw
    };
    let original = Vec3::from_array(game.spawn);
    let feet = if feet.abs_diff_eq(original, 1e-4) {
        original
    } else {
        collision.validate_player_start(game, feet)?
    };
    Ok((feet, yaw))
}

pub(super) fn apply(
    mut game: ResMut<GameDefinition>,
    mut export: Local<Option<([f32; 3], f32)>>,
    starts: Query<Option<&GlobalTransform>, With<PlayerStart>>,
    collision: MapCollision,
) {
    // GameDefinition survives a match restart. A previous override must
    // never become the fallback or bypass the next collision check.
    if game.is_added() {
        *export = None;
    }
    let original = *export.get_or_insert((game.spawn, game.yaw));
    if (game.spawn, game.yaw) != original {
        game.spawn = original.0;
        game.yaw = original.1;
    }
    if starts.is_empty() {
        return;
    }
    let start = starts
        .single()
        .ok()
        .flatten()
        .ok_or_else(|| "Expected one player start with a transform".to_owned())
        .and_then(|at| validate(at, &game, &collision));
    match start {
        Ok((feet, yaw)) => {
            game.spawn = feet.to_array();
            game.yaw = yaw;
        }
        Err(reason) => warn!("Using exported player start. {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{WorldCollider, WorldContents};
    use avian3d::prelude::Collider;

    #[test]
    fn heading_tracks_the_world_forward_axis_and_rejects_degenerate_poses() {
        let parent = GlobalTransform::from(
            Transform::from_xyz(3., 2., -1.)
                .with_scale(Vec3::new(2., 3., 1.))
                .with_rotation(Quat::from_rotation_y(0.6)),
        );
        let at = parent.mul_transform(Transform::from_rotation(Quat::from_rotation_y(0.4)));
        let forward = at.affine().transform_vector3(Vec3::NEG_Z).normalize();
        assert!((heading(&at).unwrap() - (-forward.x).atan2(-forward.z)).abs() < 1e-5);
        for pose in [
            Transform::from_scale(Vec3::ZERO),
            Transform::from_scale(Vec3::splat(f32::NAN)),
            Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        ] {
            assert!(heading(&GlobalTransform::from(pose)).is_none());
        }
    }

    #[test]
    fn restarts_recheck_the_marker_and_keep_the_export_as_fallback() {
        let mut game: GameDefinition =
            crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
        game.access.doors.clear();
        let original = (game.spawn, game.yaw);
        let mut app = App::new();
        app.insert_resource(game);
        crate::renzora::map::install_game(&mut app);
        let feet = Vec3::from_array(original.0) + Vec3::X;
        let floor = app
            .world_mut()
            .spawn((
                WorldCollider,
                WorldContents(1),
                GlobalTransform::from_translation(feet - 0.8 * Vec3::Y),
                Collider::cuboid(8., 1., 8.),
            ))
            .id();
        let start = app
            .world_mut()
            .spawn((
                PlayerStart,
                GlobalTransform::from(
                    Transform::from_translation(feet).with_rotation(Quat::from_rotation_y(0.75)),
                ),
            ))
            .id();
        let restart = |app: &mut App| {
            app.world_mut()
                .run_schedule(OnEnter(crate::GameState::StartingSession));
            let game = app.world().resource::<GameDefinition>();
            (game.spawn, game.yaw)
        };
        let custom = restart(&mut app);
        assert_eq!(custom.0, feet.to_array());
        assert!((custom.1 - 0.75).abs() < 1e-5);
        assert_eq!(restart(&mut app), custom);

        // Same marker, different geometry. A cached override is now inside a wall.
        app.world_mut()
            .entity_mut(floor)
            .insert(GlobalTransform::from_translation(feet + Vec3::Y));
        assert_eq!(restart(&mut app), original);
        app.world_mut()
            .entity_mut(start)
            .insert(GlobalTransform::from_translation(Vec3::splat(f32::NAN)));
        assert_eq!(restart(&mut app), original);
        app.world_mut()
            .entity_mut(start)
            .insert(GlobalTransform::from_translation(original.0.into()));
        assert_eq!(restart(&mut app), (original.0, 0.));
        app.world_mut()
            .spawn((PlayerStart, GlobalTransform::IDENTITY));
        assert_eq!(restart(&mut app), original);
    }
}
