//! Resolve scene joints after the bodies at both ends have been installed.
use avian3d::prelude::*;
use bevy::prelude::*;
use renzora_physics_api::physics::{JointKind, PhysicsJoint, RuntimePhysics2d};

/// Keep the joint data intact while its two scene bodies finish loading.
#[derive(Component)]
pub(super) struct PendingJoint;

/// Avian components a [`PhysicsJoint`] becomes.
pub(super) type JointParts = (
    FixedJoint,
    SphericalJoint,
    RevoluteJoint,
    PrismaticJoint,
    DistanceJoint,
    JointCollisionDisabled,
    PendingJoint,
);

/// Each 3D [`PhysicsJoint`] becomes the matching avian joint on the same entity.
pub(super) fn sync_joints(
    mut commands: Commands,
    mut removed: RemovedComponents<PhysicsJoint>,
    joints: Query<
        (Entity, &PhysicsJoint, Has<PendingJoint>),
        Or<(Changed<PhysicsJoint>, With<PendingJoint>)>,
    >,
    bodies: Query<(Has<RuntimePhysics2d>, Has<RigidBody>)>,
) {
    for entity in removed.read() {
        if let Ok(mut e) = commands.get_entity(entity) {
            e.try_remove::<JointParts>();
        }
    }
    for (entity, joint, pending) in &joints {
        let ends = [joint.body1, joint.body2].map(|body| bodies.get(body));
        if ends.iter().any(|end| matches!(end, Ok((true, _)))) {
            commands.entity(entity).try_remove::<JointParts>();
            continue;
        }
        if !ends.iter().all(|end| matches!(end, Ok((_, true)))) {
            if !pending {
                commands
                    .entity(entity)
                    .try_remove::<JointParts>()
                    .try_insert(PendingJoint);
            }
            continue;
        }
        let mut e = commands.entity(entity);
        e.try_remove::<JointParts>();
        let (b1, b2, c) = (joint.body1, joint.body2, joint.compliance);
        match joint.kind {
            JointKind::Fixed => {
                e.try_insert(
                    FixedJoint::new(b1, b2)
                        .with_local_anchor1(joint.anchor1)
                        .with_local_anchor2(joint.anchor2)
                        .with_angle_compliance(c),
                );
            }
            JointKind::Spherical {
                twist_axis,
                swing_limit,
                twist_limit,
            } => {
                let mut j = SphericalJoint::new(b1, b2)
                    .with_local_anchor1(joint.anchor1)
                    .with_local_anchor2(joint.anchor2)
                    .with_twist_axis(twist_axis.normalize_or(Vec3::Y))
                    .with_swing_compliance(c)
                    .with_twist_compliance(c);
                if let Some(swing) = swing_limit {
                    j = j.with_swing_limits(-swing, swing);
                }
                if let Some(twist) = twist_limit {
                    j = j.with_twist_limits(-twist, twist);
                }
                e.try_insert(j);
            }
            JointKind::Revolute { axis, limits } => {
                let mut j = RevoluteJoint::new(b1, b2)
                    .with_local_anchor1(joint.anchor1)
                    .with_local_anchor2(joint.anchor2)
                    .with_hinge_axis(axis.normalize_or(Vec3::Y))
                    .with_align_compliance(c)
                    .with_limit_compliance(c);
                if let Some((min, max)) = limits {
                    j = j.with_angle_limits(min, max);
                }
                e.try_insert(j);
            }
            JointKind::Prismatic { axis, limits } => {
                let mut j = PrismaticJoint::new(b1, b2)
                    .with_local_anchor1(joint.anchor1)
                    .with_local_anchor2(joint.anchor2)
                    .with_slider_axis(axis.normalize_or(Vec3::X))
                    .with_align_compliance(c)
                    .with_angle_compliance(c)
                    .with_limit_compliance(c);
                if let Some((min, max)) = limits {
                    j = j.with_limits(min, max);
                }
                e.try_insert(j);
            }
            JointKind::Distance { min, max } => {
                e.try_insert(
                    DistanceJoint::new(b1, b2)
                        .with_local_anchor1(joint.anchor1)
                        .with_local_anchor2(joint.anchor2)
                        .with_limits(min, max)
                        .with_compliance(c),
                );
            }
        }
        if !joint.collide_connected {
            e.try_insert(JointCollisionDisabled);
        }
    }
}
