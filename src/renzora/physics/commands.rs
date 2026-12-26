//! Apply Renzora's frame and fixed-step commands to Avian bodies.
use super::{Scene3d, strip};
use avian3d::prelude::*;
use bevy::{ecs::entity::EntityHashMap, prelude::*};
use renzora_physics_api::physics::{PhysicsCommand, PhysicsCommands};

#[derive(Component)]
pub(super) struct CommandForce;

/// A command force lasts one frame, including all its physics steps.
pub(super) fn clear_frame_forces(
    previous_forces: Query<Entity, With<CommandForce>>,
    mut commands: Commands,
) {
    for entity in &previous_forces {
        commands
            .entity(entity)
            .try_remove::<(ConstantForce, ConstantTorque, CommandForce)>();
    }
}

/// Fixed and variable callbacks replace forces only on bodies they target.
pub(super) fn apply_commands(
    queue: Res<PhysicsCommands>,
    scene: Query<(), Scene3d>,
    poses: Query<(&Position, &Rotation, &ComputedCenterOfMass)>,
    mut motion: ParamSet<(
        Query<Forces>,
        Query<(&mut LinearVelocity, &mut AngularVelocity)>,
    )>,
    mut commands: Commands,
    mut forces: Local<EntityHashMap<(Vec3, Vec3)>>,
) {
    for command in &queue.0 {
        let entity = command.entity();
        if !scene.contains(entity) {
            continue;
        }
        match *command {
            PhysicsCommand::AddForce { force, .. } => {
                forces.entry(entity).or_default().0 += force;
            }
            PhysicsCommand::AddTorque { torque, .. } => {
                forces.entry(entity).or_default().1 += torque;
            }
            PhysicsCommand::AddImpulse { impulse, .. } => {
                if let Ok(mut f) = motion.p0().get_mut(entity) {
                    f.apply_linear_impulse(impulse);
                }
            }
            PhysicsCommand::AddAngularImpulse { impulse, .. } => {
                if let Ok(mut f) = motion.p0().get_mut(entity) {
                    f.apply_angular_impulse(impulse);
                }
            }
            PhysicsCommand::SetLinearVelocity { velocity, .. } => {
                // Keep command order: an impulse later in the same queue
                // must add to this velocity.
                if let Ok((mut v, _)) = motion.p1().get_mut(entity) {
                    v.0 = velocity;
                }
            }
            PhysicsCommand::SetAngularVelocity { velocity, .. } => {
                if let Ok((_, mut v)) = motion.p1().get_mut(entity) {
                    v.0 = velocity;
                }
            }
            PhysicsCommand::AddForceAtPoint { force, point, .. } => {
                if let Ok((position, rotation, center)) = poses.get(entity) {
                    let world_center = position.0 + rotation.0 * center.0;
                    let (linear, torque) = forces.entry(entity).or_default();
                    *linear += force;
                    *torque += (point - world_center).cross(force);
                }
            }
            PhysicsCommand::AddImpulseAtPoint { impulse, point, .. } => {
                if let Ok(mut f) = motion.p0().get_mut(entity) {
                    f.apply_linear_impulse_at_point(impulse, point);
                }
            }
            PhysicsCommand::Sleep { .. } => commands.queue(SleepBody(entity)),
            PhysicsCommand::Wake { .. } => commands.queue(WakeBody(entity)),
            PhysicsCommand::Strip { .. } => {
                commands.entity(entity).queue_silenced(strip);
                forces.remove(&entity);
            }
        }
    }
    for (entity, (force, torque)) in forces.drain() {
        commands.entity(entity).try_insert((
            ConstantForce(force),
            ConstantTorque(torque),
            CommandForce,
        ));
    }
}
