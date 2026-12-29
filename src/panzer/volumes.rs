//! The map supplies a fixed number of flamethrower volumes. Leave their
//! original collider shapes intact when assigning them to active actors.
use super::{Panzer, PanzerPhase};
use crate::{
    enemies::ActorRig,
    environment::triggers::{self, TriggerDefinition, TriggerState},
};
use bevy::prelude::*;

#[derive(Component)]
pub(crate) struct FlameVolume {
    pub(super) owner: Option<Entity>,
    home: Transform,
}

impl FlameVolume {
    pub(crate) fn from_trigger(source: &TriggerDefinition) -> Option<Self> {
        (source.source.get("script_noteworthy")? == "flamethrower_trigger").then(|| Self {
            owner: None,
            home: source.transform(),
        })
    }
    fn update(
        &mut self,
        mut pose: Mut<Transform>,
        mut state: Mut<TriggerState>,
        attachment: Option<(Entity, Transform)>,
    ) {
        self.owner = attachment.map(|(entity, _)| entity);
        if state.enabled != self.owner.is_some() || state.automatic {
            state.enabled = self.owner.is_some();
            state.automatic = false;
        }
        pose.set_if_neq(attachment.map_or(self.home, |(_, transform)| transform));
    }
}

#[derive(Component)]
pub(super) struct ClawTrigger(pub Entity);

pub(super) fn bind_triggers(
    mut commands: Commands,
    panzers: Query<(Entity, &Panzer, &Children)>,
    rigs: Query<&ActorRig>,
    sockets: Query<&GlobalTransform>,
    mut volumes: Query<(&mut FlameVolume, &mut Transform, &mut TriggerState)>,
    mut claws: Query<
        (Entity, &ClawTrigger, &mut Transform, &mut TriggerState),
        Without<FlameVolume>,
    >,
    mut available: Local<Vec<(Entity, Transform)>>,
) {
    available.clear();
    for (owner, panzer, children) in &panzers {
        if panzer.uses_flamethrower()
            && let Some(bone) = rigs
                .iter_many(children)
                .matched()
                .find_map(|rig| rig.socket(owner, "tag_flamethrower_FX"))
            && let Ok(socket) = sockets.get(bone)
        {
            available.push((owner, socket.compute_transform()));
        }
    }
    // Keep assignments stable when multiple actors start/stop firing together.
    for (mut volume, pose, state) in &mut volumes {
        let Some(owner) = volume.owner else { continue };
        if let Some(index) = available.iter().position(|(entity, _)| *entity == owner) {
            volume.update(pose, state, Some(available.remove(index)));
        } else {
            volume.owner = None;
        }
    }
    let mut remaining = available.drain(..);
    for (mut volume, pose, state) in &mut volumes {
        if volume.owner.is_none() {
            volume.update(pose, state, remaining.next());
        }
    }
    let claw_pose = |owner, children: &Children| {
        let bone = rigs
            .iter_many(children)
            .matched()
            .find_map(|rig| rig.claw_socket(owner))?;
        sockets
            .get(bone)
            .ok()
            .map(GlobalTransform::compute_transform)
    };
    for (entity, claw, mut pose, mut state) in &mut claws {
        if let Ok((_, panzer, children)) = panzers.get(claw.0)
            && !matches!(panzer.phase, PanzerPhase::Dead(_))
            && let Some(transform) = claw_pose(claw.0, children)
        {
            state.enabled = true;
            pose.set_if_neq(transform);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for (owner, panzer, children) in &panzers {
        if matches!(panzer.phase, PanzerPhase::Dead(_))
            || claws.iter().any(|(_, claw, _, _)| claw.0 == owner)
        {
            continue;
        }
        let Some(socket) = claw_pose(owner, children) else {
            continue;
        };
        let definition = triggers::TriggerDefinition {
            id: format!("script.panzer.claw.{}", owner.to_bits()),
            position: socket.translation.to_array(),
            target_position: None,
            source: [
                ("classname".into(), "trigger_damage".into()),
                ("spawnflags".into(), "0".into()),
            ]
            .into(),
            shape: triggers::TriggerShape::Cylinder {
                radius: 3. * 0.0254,
                height: 15. * 0.0254,
            },
        };
        if let Some(entity) = triggers::spawn_owned(
            &mut commands,
            &definition,
            owner,
            crate::environment::support::EnvironmentOwner::Enemy,
        ) {
            commands
                .entity(entity)
                .remove::<triggers::MapTrigger>()
                .insert((ClawTrigger(owner), socket));
        }
    }
}

#[test]
fn the_next_firing_actor_can_take_over_a_volume_when_the_first_loses_its_socket() {
    let source = crate::test_support::GAME
        .environment
        .triggers
        .iter()
        .find(|source| FlameVolume::from_trigger(source).is_some())
        .unwrap();
    let mut world = World::new();
    let trigger = source.spawn(&mut world.commands()).unwrap().id();
    let sockets = [Vec3::X, Vec3::Z].map(|point| {
        let actor = super::spawn(
            &mut world.commands(),
            point,
            1000,
            true,
            PanzerPhase::Flame,
            Quat::IDENTITY,
        );
        world.flush();
        let socket = world.spawn(GlobalTransform::from_translation(point)).id();
        world.spawn((
            ChildOf(actor),
            ActorRig::fixture(
                actor,
                crate::origins::ContentId("actor.c_zom_mech_body".into()),
                [("tag_flamethrower_FX".into(), socket)].into(),
            ),
        ));
        (actor, socket, point)
    });
    for (actor, socket, point) in sockets {
        world.run_system_cached(bind_triggers).unwrap();
        let state = world.get::<TriggerState>(trigger).unwrap();
        assert!(state.enabled && !state.automatic);
        assert_eq!(
            world.get::<FlameVolume>(trigger).unwrap().owner,
            Some(actor)
        );
        assert_eq!(world.get::<Transform>(trigger).unwrap().translation, point);
        world.despawn(socket);
    }
    world.run_system_cached(bind_triggers).unwrap();
    assert!(world.get::<FlameVolume>(trigger).unwrap().owner.is_none());
    assert!(!world.get::<TriggerState>(trigger).unwrap().enabled);
    assert_eq!(world.get::<Transform>(trigger), Some(&source.transform()));
}
