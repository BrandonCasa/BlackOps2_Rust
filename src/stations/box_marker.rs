use super::{BoxPose, BoxVisual, Station, Stations};
use crate::{native_fx, powerups::PowerupEffects};
use bevy::prelude::*;
use std::time::Duration;

#[derive(Component)]
pub(super) enum Marker {
    Pending(Duration),
    Beam(Entity),
}

// Both marker effects travel along local +X. Point that axis up before
// applying the station yaw, keeping the original roll.
fn marker_rotation() -> Quat {
    crate::staff_puzzles::native_rotation(-90., 0., -90.)
}

pub(super) fn present(
    mut commands: Commands,
    time: Res<Time>,
    map: Option<Res<crate::maps::MapId>>,
    stations: Res<Stations>,
    effects: Res<PowerupEffects>,
    sites: Query<&Transform, With<Station>>,
    mut boxes: Query<(Entity, &ChildOf, &BoxVisual, Option<&mut Marker>)>,
) {
    for (model, parent, visual, marker) in &mut boxes {
        // An unpowered box is still marked. A temporary box stays available
        // for its outstanding prize even if the sale has just ended.
        let here = visual.pose != BoxPose::Leaving
            && (visual.index == stations.normal_box
                || visual.index >= stations.sites
                || effects.fire_sale > 0.
                || stations
                    .boxes
                    .get(visual.index)
                    .is_some_and(|phase| !matches!(phase, super::BoxPhase::Idle)));
        let site = parent.parent();
        if !here {
            if let Some(marker) = marker {
                if let Marker::Beam(beam) = *marker {
                    commands.entity(beam).try_despawn();
                }
                commands.entity(model).remove::<Marker>();
            }
            continue;
        }
        let Some(mut marker) = marker else {
            let Ok(pose) = sites.get(site) else {
                continue;
            };
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_tranzit_marker_fl",
                Transform::from_translation(pose.translation)
                    .with_rotation(pose.rotation * marker_rotation()),
            );
            commands
                .entity(model)
                .insert(Marker::Pending(time.elapsed() + Duration::from_secs(1)));
            continue;
        };
        if let Marker::Pending(start) = *marker
            && time.elapsed() >= start
        {
            *marker = Marker::Beam(native_fx::attach(
                &mut commands,
                match map.as_deref().copied().unwrap_or_default() {
                    crate::maps::MapId::Origins | crate::maps::MapId::DeadAir => {
                        "maps/zombie_tomb/fx_tomb_marker"
                    }
                    // Only start_chest, exported first, is in the inverted building.
                    crate::maps::MapId::DieRise if visual.index == 0 => {
                        "maps/zombie/fx_zmb_highrise_marker"
                    }
                    _ => "maps/zombie/fx_zmb_tranzit_marker",
                },
                site,
                Transform::from_rotation(marker_rotation()),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mystery_box_flashes_then_marks_the_sky_until_leave_or_sale_end() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Stations>()
            .init_resource::<PowerupEffects>()
            .add_systems(Update, present);
        let yaw = Quat::from_rotation_y(285_f32.to_radians());
        let origin = Vec3::new(4., 5., 6.);
        let site = app
            .world_mut()
            .spawn((
                Station::Box(0),
                Transform::from_translation(origin).with_rotation(yaw),
            ))
            .id();
        let model = app
            .world_mut()
            .spawn((BoxVisual::new(0), ChildOf(site)))
            .id();
        let tick = |app: &mut App, pose, ms| {
            app.world_mut().get_mut::<BoxVisual>(model).unwrap().pose = pose;
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(ms));
            app.update();
            match app.world().get::<Marker>(model) {
                Some(Marker::Beam(beam)) => Some(*beam),
                _ => None,
            }
        };
        assert_eq!(tick(&mut app, BoxPose::Closed, 0), None);
        let mut flashes = app
            .world_mut()
            .query_filtered::<&Transform, With<crate::gameplay::SessionEntity>>();
        let flash = flashes.single(app.world()).unwrap();
        assert_eq!(flash.translation, origin);
        assert!((flash.rotation * Vec3::X).distance(Vec3::Y) < 0.00001);
        assert!(matches!(
            app.world().get::<Marker>(model),
            Some(Marker::Pending(_))
        ));
        assert_eq!(tick(&mut app, BoxPose::Closed, 999), None);
        let beam = tick(&mut app, BoxPose::Closed, 1).unwrap();
        let offset = app.world().get::<Transform>(beam).unwrap();
        assert!((yaw * offset.rotation * Vec3::X).distance(Vec3::Y) < 0.00001);
        assert_eq!(tick(&mut app, BoxPose::Open, 4000), Some(beam));
        assert_eq!(tick(&mut app, BoxPose::Leaving, 0), None);
        assert!(app.world().get_entity(beam).is_err());
        app.world_mut().resource_mut::<Stations>().normal_box = 2;
        assert_eq!(tick(&mut app, BoxPose::Closed, 1000), None);
        assert!(app.world().get::<Marker>(model).is_none());
        app.world_mut().resource_mut::<PowerupEffects>().fire_sale = 1.;
        assert_eq!(tick(&mut app, BoxPose::Closed, 100), None);
        app.world_mut().resource_mut::<PowerupEffects>().fire_sale = 0.;
        app.world_mut().resource_mut::<Stations>().boxes[0] =
            super::super::BoxPhase::Relocating { remaining: 9. };
        assert!(tick(&mut app, BoxPose::Open, 1200).is_some());
        app.world_mut().resource_mut::<Stations>().boxes[0] = super::super::BoxPhase::Idle;
        assert_eq!(tick(&mut app, BoxPose::Closed, 0), None);
        assert!(app.world().get::<Marker>(model).is_none());
    }
}
