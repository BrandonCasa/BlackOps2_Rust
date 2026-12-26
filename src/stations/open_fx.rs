use super::{BoxPose, BoxVisual};
use crate::{audio, native_fx};
use bevy::prelude::*;
use std::time::Duration;

#[derive(Component)]
pub(super) struct Open {
    effect: Option<Entity>,
    sound: Entity,
    next_portal: Duration,
}

pub(super) fn present(
    mut commands: Commands,
    time: Res<Time>,
    map: Option<Res<crate::maps::MapId>>,
    mut boxes: Query<(Entity, &ChildOf, &BoxVisual, Option<&mut Open>)>,
) {
    for (model, parent, visual, active) in &mut boxes {
        // The Tomb script anchors both effects on the stationary box origin,
        // not on animated lid bones or the scaled imported model.
        let owner = parent.parent();
        let source = audio::SoundSource::attached(owner);
        match (visual.pose, active) {
            (BoxPose::Open, None) => {
                audio::emit(&mut commands, "zmb_hellbox_open", source);
                let sound = audio::emit_loop(&mut commands, "zmb_hellbox_open_effect", source);
                let effect = crate::maps::origins_only(map.as_ref().map(Res::clone)).then(|| {
                    native_fx::attach(
                        &mut commands,
                        "maps/zombie_tomb/fx_tomb_magicbox_open",
                        owner,
                        Transform::IDENTITY,
                    )
                });
                commands.entity(model).insert(Open {
                    effect,
                    sound,
                    next_portal: time.elapsed() + Duration::from_millis(500),
                });
            }
            (BoxPose::Open, Some(mut open)) => {
                // Each portal burst is finite. The lid stays open while the
                // weapon is offered, including the transition out of the roll.
                while open.effect.is_some() && time.elapsed() >= open.next_portal {
                    native_fx::attach(
                        &mut commands,
                        "maps/zombie_tomb/fx_tomb_magicbox_portal",
                        owner,
                        Transform::IDENTITY,
                    );
                    open.next_portal += Duration::from_millis(100);
                }
            }
            (pose, Some(open)) => {
                if let Some(effect) = open.effect {
                    native_fx::stop(&mut commands, effect);
                }
                audio::fade_out(&mut commands, open.sound, 1.);
                if pose == BoxPose::Closed {
                    audio::emit(&mut commands, "zmb_hellbox_close", source);
                }
                commands.entity(model).remove::<Open>();
            }
            (_, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mystery_box_portal_waits_half_a_second_then_pulses_until_close_or_departure() {
        let mut app = App::new();
        app.init_resource::<Time>().add_systems(Update, present);
        let owner = app.world_mut().spawn_empty().id();
        let model = app
            .world_mut()
            .spawn((BoxVisual::new(0), ChildOf(owner)))
            .id();
        let tick = |app: &mut App, pose, ms| {
            app.world_mut().get_mut::<BoxVisual>(model).unwrap().pose = pose;
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(ms));
            app.update();
            let world = app.world();
            let effects = world.get::<Children>(owner).unwrap().len() - 1;
            (effects, world.get::<Open>(model).map(|open| open.sound))
        };
        assert_eq!(tick(&mut app, BoxPose::Closed, 0), (0, None));
        let (effects, first) = tick(&mut app, BoxPose::Open, 10);
        assert_eq!(effects, 1);
        assert_eq!(tick(&mut app, BoxPose::Open, 499), (1, first));
        assert_eq!(tick(&mut app, BoxPose::Open, 1), (2, first));
        assert_eq!(tick(&mut app, BoxPose::Open, 99), (2, first));
        assert_eq!(tick(&mut app, BoxPose::Open, 1), (3, first));
        assert_eq!(tick(&mut app, BoxPose::Open, 200), (5, first));
        // Consume the first loop request as the mixer does when playback starts.
        let started = app
            .world_mut()
            .entity_mut(first.unwrap())
            .take::<audio::SoundRequest>();
        assert!(started.is_some());
        assert_eq!(tick(&mut app, BoxPose::Closed, 100), (5, None));
        let fade = app.world().get::<audio::SoundFade>(first.unwrap()).unwrap();
        assert!(fade.out);
        assert_eq!(fade.duration, 1.);
        assert_eq!(tick(&mut app, BoxPose::Closed, 600), (5, None));
        let (effects, second) = tick(&mut app, BoxPose::Open, 1000);
        assert_eq!(effects, 6);
        assert_ne!(first, second);
        assert_eq!(tick(&mut app, BoxPose::Leaving, 50), (6, None));
        assert_eq!(tick(&mut app, BoxPose::Leaving, 800), (6, None));
        // The second loop never reached the mixer and is cancelled on departure.
        assert!(app.world().get_entity(second.unwrap()).is_err());
        // Two open cues and one close cue remain. Departure has no close cue.
        let world = app.world_mut();
        assert_eq!(world.query::<&audio::SoundRequest>().iter(world).count(), 3);
    }
}
