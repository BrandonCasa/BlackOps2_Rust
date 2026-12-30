//! Preserve the loaded blade's silhouette as the idle animation rolls the wrist.
use super::KnifeGrip;
use crate::animation::RestPose;
use bevy::prelude::*;

fn joints(root: Entity, children: &Query<&Children>, names: &Query<&Name>) -> Option<[Entity; 6]> {
    let find = |root, name| {
        children
            .iter_descendants(root)
            .find(|&entity| names.get(entity).is_ok_and(|n| n.as_str() == name))
    };
    let socket = find(root, "tag_weapon")?;
    let gun = find(socket, "j_gun")?;
    // The projectile also has a tag_origin. The off-hand knife is a direct
    // child of the gun, independent of the animated projectile socket.
    let offhand = children
        .get(gun)
        .ok()?
        .iter()
        .find(|&entity| names.get(entity).is_ok_and(|n| n.as_str() == "tag_origin"))?;
    Some([
        find(root, "j_shoulder_ri")?,
        find(root, "j_elbow_ri")?,
        find(root, "j_wrist_ri")?,
        find(root, "j_wristtwist_ri")?,
        socket,
        offhand,
    ])
}

pub(super) fn position(
    mut rigs: Query<(Entity, &mut KnifeGrip, &AnimationPlayer)>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut poses: Query<&mut Transform, With<RestPose>>,
) {
    for (entity, mut grip, player) in &mut rigs {
        let Some(idle) = grip.idle else { continue };
        let Some(layer) = player.animation(idle) else {
            grip.idle = None;
            continue;
        };
        if grip.joints.is_none() {
            grip.joints = joints(entity, &children, &names);
        }
        let Some(nodes) = grip.joints else { continue };
        let Ok(
            [
                shoulder,
                elbow,
                mut wrist,
                mut twist,
                mut socket,
                mut offhand,
            ],
        ) = poses.get_many_mut(nodes)
        else {
            continue;
        };
        adjust(
            shoulder.mul_transform(*elbow),
            &mut wrist,
            &mut twist,
            &mut socket,
            &mut offhand,
            layer.weight(),
        );
    }
}

fn adjust(
    elbow: Transform,
    wrist: &mut Transform,
    twist: &mut Transform,
    socket: &mut Transform,
    offhand: &mut Transform,
    weight: f32,
) {
    // Work in the common torso frame (+X forward, +Z up, in source inches).
    // During the idle wrist turn the blade can dip twenty degrees behind the
    // sleeve. Roll the grip and fingers together about the forearm, leaving
    // roughly two degrees of downward rake. Preserve all non-idle animation.
    let pivot = elbow.transform_point(wrist.translation);
    let blade = socket.transform_point(Vec3::X * 11.07) - pivot;
    let roll =
        (-blade.z.atan2(blade.x) - 2_f32.to_radians()).clamp(0., 20_f32.to_radians()) * weight;
    if roll <= 0. {
        return;
    }
    let Some(axis) = (-wrist.translation).try_normalize() else {
        return;
    };
    let turn = Quat::from_axis_angle(elbow.rotation * axis, roll);
    wrist.rotation = Quat::from_axis_angle(axis, roll) * wrist.rotation;
    twist.rotation = Quat::from_axis_angle(axis, roll * 0.5) * twist.rotation;

    // The left knife is skinned under j_gun even though the left hand has
    // its own pose. Keep that pose fixed when the right-hand socket turns.
    let left = socket.mul_transform(*offhand);
    socket.translation = pivot + turn * (socket.translation - pivot);
    socket.rotation = turn * socket.rotation;
    let inverse = socket.rotation.inverse();
    offhand.translation = inverse * (left.translation - socket.translation);
    offhand.rotation = inverse * left.rotation;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrist_roll_keeps_the_grasp_and_preserves_the_left_knife_across_a_blend() {
        let elbow = Transform::from_xyz(2., 1., -4.);
        let joint = Transform::from_xyz(0., 11., 0.);
        let pivot = elbow.transform_point(joint.translation);
        let handle = Transform::from_translation(pivot)
            .with_rotation(Quat::from_rotation_y(20_f32.to_radians()));
        let left = Transform::from_xyz(-7., -4., 3.).with_rotation(Quat::from_rotation_x(0.6));
        let original = handle.mul_transform(left);
        for (weight, degrees) in [(0., 20_f32), (0.5, 11.), (1., 2.)] {
            let (mut wrist, mut twist, mut socket, mut offhand) = (joint, joint, handle, left);
            adjust(
                elbow,
                &mut wrist,
                &mut twist,
                &mut socket,
                &mut offhand,
                weight,
            );
            let actual = socket.mul_transform(offhand);
            assert!(actual.translation.abs_diff_eq(original.translation, 1e-5));
            assert!(actual.rotation.abs_diff_eq(original.rotation, 1e-5));
            assert!(wrist.translation.abs_diff_eq(joint.translation, 1e-5));
            assert!(socket.translation.abs_diff_eq(pivot, 1e-5));
            let pitch = Quat::from_rotation_y(degrees.to_radians());
            assert!(socket.rotation.abs_diff_eq(pitch, 1e-5));
            assert!(
                (wrist.rotation.inverse() * socket.rotation).abs_diff_eq(handle.rotation, 1e-5)
            );
            assert!((twist.rotation * twist.rotation).abs_diff_eq(wrist.rotation, 1e-5));
        }
    }

    #[test]
    fn an_already_clear_tip_remains_at_its_authored_pose() {
        let elbow = Transform::IDENTITY;
        let mut joint = Transform::from_xyz(0., 10., 0.);
        let mut socket = joint;
        let mut left = Transform::from_xyz(1., 5., 0.);
        let mut twist = joint;
        let original = [joint, socket, left, twist];
        adjust(elbow, &mut joint, &mut twist, &mut socket, &mut left, 1.);
        assert_eq!([joint, socket, left, twist], original);
    }
}
