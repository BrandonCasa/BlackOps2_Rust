//! A grip is established once by the hand rig. Reach, recoil, operating
//! handles and trigger pull are driven by the same pins as their mechanisms.
//! The shoulders and tag_weapon are siblings in the hand skeleton, so this
//! whole solve is local to tag_torso and never reads stale global transforms.
use super::{Mechanism, Motion, RestPose, Rig};
use bevy::{prelude::*, world_serialization::WorldInstanceReady};
use std::f32::consts::FRAC_PI_2;
mod contact;

#[derive(Component)]
pub(super) struct Arms {
    weapon: Entity,
    chains: [[Entity; 3]; 2],
    twists: [Entity; 2],
    trigger: [Entity; 3],
    fingers: [Entity; 4],
    grip: [Entity; 3],
    thumbs: [Entity; 2],
    knuckles: [[Entity; 5]; 2],
}

pub(super) fn bind(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    rigs: Query<&Rig>,
    names: Query<&Name>,
    children: Query<&Children>,
) {
    let Ok(rig) = rigs.get(event.entity) else {
        return;
    };
    if !rig.arms || rig.left || Mechanism::of(&rig.weapon).is_none() {
        return;
    }
    let find = |bone: &str| {
        children
            .iter_descendants(event.entity)
            .find(|&e| names.get(e).is_ok_and(|n| n.as_str() == bone))
    };
    if let Some(arms) = Arms::resolve(find) {
        commands.entity(event.entity).insert(arms);
    }
}

impl Arms {
    pub(super) fn resolve(find: impl Fn(&str) -> Option<Entity>) -> Option<Self> {
        Some(Arms {
            weapon: find("tag_weapon")?,
            chains: [
                [
                    find("j_shoulder_ri")?,
                    find("j_elbow_ri")?,
                    find("j_wrist_ri")?,
                ],
                [
                    find("j_shoulder_le")?,
                    find("j_elbow_le")?,
                    find("j_wrist_le")?,
                ],
            ],
            twists: [find("j_wristtwist_ri")?, find("j_wristtwist_le")?],
            trigger: [
                find("j_index_ri_0")?,
                find("j_index_ri_1")?,
                find("j_index_ri_2")?,
            ],
            thumbs: [find("j_thumb_ri_1")?, find("j_thumb_le_1")?],
            knuckles: [
                [
                    find("j_thumb_ri_0")?,
                    find("j_index_ri_0")?,
                    find("j_mid_ri_0")?,
                    find("j_ring_ri_0")?,
                    find("j_pinky_ri_0")?,
                ],
                [
                    find("j_thumb_le_0")?,
                    find("j_index_le_0")?,
                    find("j_mid_le_0")?,
                    find("j_ring_le_0")?,
                    find("j_pinky_le_0")?,
                ],
            ],
            grip: [
                find("j_mid_ri_1")?,
                find("j_ring_ri_1")?,
                find("j_pinky_ri_1")?,
            ],
            fingers: [
                find("j_index_le_1")?,
                find("j_mid_le_1")?,
                find("j_ring_le_1")?,
                find("j_pinky_le_1")?,
            ],
        })
    }
}

// Intersect the two bone-length spheres. Project the original elbow pole
// onto that circle to retain the bend direction of the left and right arms.
pub(crate) fn bend(upper: Vec3, lower: Vec3, target: Vec3) -> (Quat, Quat) {
    aim_bend(upper, lower, target, upper)
}

fn aim_bend(upper: Vec3, lower: Vec3, target: Vec3, pole: Vec3) -> (Quat, Quat) {
    let a = upper.length();
    let b = lower.length();
    let Some(axis) = target.try_normalize() else {
        return (Quat::IDENTITY, Quat::IDENTITY);
    };
    if a < 0.01 || b < 0.01 {
        return (Quat::IDENTITY, Quat::IDENTITY);
    }
    let d = target.length().clamp((a - b).abs() + 0.001, a + b - 0.001);
    let along = (a * a - b * b + d * d) / (2. * d);
    let height = (a * a - along * along).max(0.).sqrt();
    let pole = (pole - axis * pole.dot(axis))
        .try_normalize()
        .unwrap_or_else(|| axis.any_orthonormal_vector());
    let next = axis * along + pole * height;
    (
        Quat::from_rotation_arc(upper / a, next.normalize()),
        Quat::from_rotation_arc(lower / b, (axis * d - next).normalize()),
    )
}

// Contact corrections from each fore-end cross section, in mm. The first
// joint of the support index should pass *under* the rail while the thumb
// opposes it on the far cheek. The two precision grips additionally curl
// the extended index around the trigger instead of pointing down the stock.
fn contact(kind: Mechanism) -> (Vec3, [f32; 3]) {
    use Mechanism::*;
    match kind {
        Riptide => (Vec3::new(18., 1., -4.), [3., 21., 6.]),
        Cutlass => (Vec3::new(-15., -4., 0.), [3., 9., 2.]),
        Morse => (Vec3::new(58., -12., -5.), [12., 59., 21.]),
        Harpoon => (Vec3::new(16., 0., 0.), [2., 5., 3.]),
        Corona => (Vec3::new(-7., 6., -3.), [1., 5., 3.]),
        Siren => (Vec3::new(9., -6., 2.), [9., 61., 18.]),
        Relay => (Vec3::new(80., 33., -5.), [2., 8., 4.]),
        Undertow => (Vec3::new(19., -1., 0.), [1., 2., 2.]),
    }
}

// Local +X follows the radius. Leave the sideways bend in the wrist and
// distribute the pronation down the twist bone, where the cuff is skinned.
fn forearm_twist(delta: Quat) -> Quat {
    let twist = Quat::from_xyzw(delta.x, 0., 0., delta.w);
    if twist.length_squared() < 1e-6 {
        return Quat::IDENTITY;
    }
    Quat::IDENTITY.slerp(twist.normalize(), 0.69)
}

impl Arms {
    #[cfg(feature = "dev-tools")]
    pub(super) fn inspect(&self, world: &World) -> serde_json::Value {
        use serde_json::json;
        let joint = |entity| {
            let local = world.get::<Transform>(entity)?;
            let global = world.get::<GlobalTransform>(entity)?;
            Some(json!({
                "position": global.translation().to_array(),
                "rotation": local.rotation.to_array()
            }))
        };
        json!({
            "right_wrist":joint(self.chains[0][2]),
            "left_wrist":joint(self.chains[1][2]),
            "trigger_finger":joint(self.trigger[1]),
            "support_finger":joint(self.fingers[0])
        })
    }

    pub(super) fn pose(
        &self,
        joints: &mut Query<&mut Transform, With<RestPose>>,
        pose: &Motion,
        origin: Vec3,
        kind: Mechanism,
    ) {
        let Ok(&mount) = joints.get(self.weapon) else {
            return;
        };
        // Convert +X forward, +Y up authoring millimetres to the exported
        // +X forward, +Z up viewhand skeleton in inches.
        let basis = mount.rotation * Quat::from_rotation_x(FRAC_PI_2);
        let (support, curl) = contact(kind);
        // Measure the index pad in the actual skeleton. Hip and sight poses
        // can differ by several centimetres at the wrist. Centre the pad on
        // the front of the trigger shoe before animating its 5 mm pull.
        let Ok([base, middle, tip]) = joints.get_many(self.trigger) else {
            return;
        };
        let pad = base.translation
            + base.rotation
                * Quat::from_rotation_z(curl[0].to_radians())
                * (middle.translation
                    + middle.rotation
                        * Quat::from_rotation_z(curl[1].to_radians())
                        * tip.translation);
        let fit = contact::grips(kind);
        for (side, grip) in kind.grips().into_iter().enumerate() {
            let chain = self.chains[side];
            let hand = pose.hands[side];
            let Ok([mut shoulder, mut elbow, mut wrist]) = joints.get_many_mut(chain) else {
                continue;
            };
            let upper = shoulder.rotation * elbow.translation;
            let forearm = shoulder.rotation * elbow.rotation;
            let lower = forearm * wrist.translation;
            let palm = forearm * wrist.rotation;
            let before = shoulder.translation + upper + lower;
            let local = origin + basis.inverse() * (before - mount.translation) * 25.4;
            let offset = if side == 0 {
                let finger = local + basis.inverse() * (palm * pad) * 25.4;
                let shoe = kind.trigger() + Vec3::new(8., -17., 8.);
                (shoe - finger).clamp_length_max(140.)
            } else {
                support
            };
            let placement = fit[side];
            let roll = hand.rotation * placement.wrist;
            let anchor = if side == 0 && placement.stock > 0. {
                kind.trigger() + Vec3::new(8., -17., 8.)
            } else {
                grip
            };
            let next = pose.root.transform_point(
                anchor
                    + hand.travel
                    + contact::feed_offset(kind, pose, side)
                    + hand.rotation * placement.palm
                    + roll * (local + offset - anchor),
            );
            let desired = mount.translation + basis * (next - origin) / 25.4;
            // The scapula slides forward slightly as the arm reaches.
            // Preserve a small bend instead of snapping the elbow straight.
            if side == 0 && kind == Mechanism::Harpoon {
                // The extended butt plate passes the upper sleeve during
                // a shoulder transition. Keep the humerus outside the pad.
                let right = basis * pose.root.rotation * Vec3::Z;
                let lateral = (shoulder.translation - mount.translation).dot(right)
                    + (origin - pose.root.translation).dot(pose.root.rotation * Vec3::Z) / 25.4;
                shoulder.translation += right * (5.65 - lateral).max(0.);
            }
            let extension = desired - shoulder.translation;
            let reach = if placement.stock > 0. { 3.65 } else { 1.86 };
            let slide =
                (extension.length() - upper.length() - lower.length() + 0.46).clamp(0., reach);
            shoulder.translation += extension.normalize_or_zero() * slide;
            // Preserve the elbow's animated plane as we adapt the Blender
            // solve to this player's static hip/sight registration.
            let pole = upper + basis * pose.elbows[side] / 25.4;
            let (mut swing, mut fold) =
                aim_bend(upper, lower, desired - shoulder.translation, pole);
            let local = pose.root.rotation.inverse() * (next - pose.root.translation);
            let clearance = if placement.stock > 0. {
                Some((Vec3::Z, (local.z - placement.stock) / 25.4))
            } else if kind == Mechanism::Relay && side == 1 {
                // As the battery tilts out, keep the elbow on its near side.
                let out = pose.feed.rotation * -Vec3::Z;
                let lateral = (local - pose.feed.translation).dot(out);
                let reach = super::hold(pose.loading.feed, 0.33, 0.41, 0.565, 0.66);
                let gap = (lateral - 109.) / 25.4;
                Some((out, lower.length() + reach * (gap - lower.length())))
            } else {
                None
            };
            if let Some((axis, limit)) = clearance {
                let right = basis * pose.root.rotation * axis;
                if let Some(corrected) = contact::clear_stock(fold * lower, right, limit) {
                    let line = desired - corrected - shoulder.translation;
                    let direction = line.normalize_or_zero();
                    shoulder.translation += line - direction * upper.length();
                    swing = Quat::from_rotation_arc(upper.normalize(), direction);
                    fold = Quat::from_rotation_arc(lower.normalize(), corrected.normalize());
                }
            }
            shoulder.rotation = swing * shoulder.rotation;
            elbow.rotation = shoulder.rotation.inverse() * fold * forearm;
            let original = wrist.rotation;
            wrist.rotation = (fold * forearm).inverse()
                * basis
                * pose.root.rotation
                * roll
                * basis.inverse()
                * palm;
            let twist = forearm_twist(wrist.rotation * original.inverse());
            if let Ok(mut forearm) = joints.get_mut(self.twists[side]) {
                forearm.rotation = twist * forearm.rotation;
            }
        }
        let mut curl_joint = |id, degrees: f32| {
            if let Ok(mut joint) = joints.get_mut(id) {
                joint.rotation *= Quat::from_rotation_z(degrees.to_radians());
            }
        };
        for ((id, grip), weight) in self.trigger.into_iter().zip(curl).zip([2.5, 6.5, 3.]) {
            curl_joint(id, grip + weight * pose.fingers[1] / 12.);
        }
        curl_joint(self.thumbs[0], pose.fingers[0]);
        curl_joint(self.thumbs[1], pose.fingers[5]);
        for (id, &angle) in self.grip.into_iter().zip(&pose.fingers[2..5]) {
            curl_joint(id, angle);
        }
        for (id, &angle) in self.fingers.into_iter().zip(&pose.fingers[6..]) {
            curl_joint(id, angle);
        }
        for (side, placement) in fit.into_iter().enumerate() {
            placement.set_fingers(self, side, joints);
        }
    }
}

#[test]
fn wrist_reaches_the_loading_gate_without_stretching_either_bone() {
    for sign in [-1., 1.] {
        let upper = Vec3::new(8., sign * 3., -8.);
        let lower = Vec3::new(9., -sign * 4., 5.);
        let target = Vec3::new(11., -sign * 5., -7.);
        let (a, b) = bend(upper, lower, target);
        assert!((a * upper + b * lower).abs_diff_eq(target, 0.0001));
        let (a, b) = bend(upper, lower, Vec3::X * 40.);
        assert!((a * upper + b * lower).length() <= upper.length() + lower.length() + 1e-4);
        assert!(a.is_finite() && b.is_finite());
    }
}
