//! Local grip registration for the assembled receiver and fore-end.
//! Offsets in receiver mm, joint rotations in degrees from the idle grip.
//! These corrections remain in the moving hand's frame during reloads.
use super::super::angle;
use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Grip {
    pub(super) palm: Vec3,
    pub(super) wrist: Quat,
    thumb: Vec3,
    knuckles: Vec3,
    curls: Vec3,
    index: Vec2,
    thumb_bend: f32,
    pub(super) stock: f32,
}

pub(super) fn grips(kind: Mechanism) -> [Grip; 2] {
    match kind {
        Mechanism::Riptide => [
            Grip {
                palm: Vec3::new(15.246, -2.868, 9.047),
                wrist: angle(2.135, 25.799, 18.695),
                thumb: Vec3::new(-16.012, 17.978, -27.076),
                knuckles: Vec3::new(-9.162, 10.045, 18.242),
                curls: Vec3::new(-22.831, 16.944, 20.876),
                index: Vec2::new(-27.527, -1.046),
                thumb_bend: -16.283,
                stock: 42.,
            },
            Grip {
                palm: Vec3::new(-0.533, -8.319, -2.922),
                wrist: angle(0.297, -1.369, 2.361),
                thumb: Vec3::new(-0.037, -0.415, -5.005),
                knuckles: Vec3::new(2.19, 3.071, 0.157),
                curls: Vec3::new(0.109, -0.442, -0.296),
                index: Vec2::new(-0.749, -1.118),
                thumb_bend: 0.209,
                stock: 0.,
            },
        ],
        Mechanism::Cutlass => [
            Grip {
                palm: Vec3::new(21.675, -6.493, 7.731),
                wrist: angle(-6.31, 13.273, 2.148),
                thumb: Vec3::new(23.496, 30.227, -5.269),
                knuckles: Vec3::new(-5.087, 17.503, 15.284),
                curls: Vec3::new(-44.528, 15.186, 20.62),
                index: Vec2::new(-8.965, -4.683),
                thumb_bend: -9.842,
                stock: 67.,
            },
            Grip {
                palm: Vec3::new(48.771, -12.25, 4.75),
                wrist: angle(10.013, 3.152, 18.851),
                thumb: Vec3::new(1.696, 6.644, 8.19),
                knuckles: Vec3::new(-6.805, -2.587, 3.733),
                curls: Vec3::new(-15.617, -16.826, -13.786),
                index: Vec2::new(-3.615, -7.281),
                thumb_bend: 9.073,
                stock: 0.,
            },
        ],
        Mechanism::Siren => [
            Grip {
                palm: Vec3::new(21.397, -6.909, 11.368),
                wrist: angle(-5.024, 5.931, 5.480),
                thumb: Vec3::new(4.279, 15.739, -7.701),
                knuckles: Vec3::new(-17.864, 1.975, 9.338),
                curls: Vec3::new(19.785, 16.324, 8.626),
                index: Vec2::new(3.104, -0.503),
                thumb_bend: 1.275,
                stock: 79.
            },
            Grip {
                palm: Vec3::new(-29.389, -72.793, -5.094),
                wrist: angle(2.017, -6.337, 0.659),
                thumb: Vec3::new(-1.367, -7.062, 8.454),
                knuckles: Vec3::new(-1.757, -0.603, -1.003),
                curls: Vec3::new(-3.292, -7.303, -1.133),
                index: Vec2::new(-3.025, -13.771),
                thumb_bend: 3.467,
                stock: 0.
            },
        ],
        Mechanism::Morse => [
            Grip {
                palm: Vec3::new(14.716, -3.681, 7.320),
                wrist: angle(-9.751, 6.839, 11.183),
                thumb: Vec3::new(7.423, 36.543, 5.422),
                knuckles: Vec3::new(-28.275, 14.709, 16.487),
                curls: Vec3::new(-9.564, 24.367, 4.408),
                index: Vec2::new(-20.760, 6.702),
                thumb_bend: -7.778,
                stock: 68.
            },
            Grip {
                palm: Vec3::new(17.437, -30.724, -4.022),
                wrist: angle(7.184, -3.085, 8.014),
                thumb: Vec3::new(-5.948, -3.025, 5.229),
                knuckles: Vec3::new(-9.000, -7.331, -12.522),
                curls: Vec3::new(-7.735, -7.826, -9.230),
                index: Vec2::new(-7.887, 0.630),
                thumb_bend: -1.915,
                stock: 0.
            },
        ],
        _ => default(),
    }
}

impl Grip {
    pub(super) fn set_fingers(
        self,
        arms: &Arms,
        side: usize,
        joints: &mut Query<&mut Transform, With<RestPose>>,
    ) {
        if self.palm == Vec3::ZERO {
            return;
        }
        let [thumb, index, middle, ring, small] = arms.knuckles[side];
        let mut turn = |id, rotation: Quat| {
            if let Ok(mut bone) = joints.get_mut(id) {
                bone.rotation *= rotation;
            }
        };
        turn(thumb, angle(self.thumb.x, self.thumb.y, self.thumb.z));
        turn(index, angle(0., self.index.y, 0.));
        let mut bend = |id, degrees: f32| turn(id, Quat::from_rotation_z(degrees.to_radians()));
        bend(arms.thumbs[side], self.thumb_bend);
        bend(
            if side == 0 {
                arms.trigger[2]
            } else {
                arms.fingers[0]
            },
            self.index.x,
        );
        let fingers = if side == 0 {
            arms.grip
        } else {
            [arms.fingers[1], arms.fingers[2], arms.fingers[3]]
        };
        for (id, value) in [middle, ring, small]
            .into_iter()
            .zip(self.knuckles.to_array())
        {
            bend(id, value);
        }
        for (id, value) in fingers.into_iter().zip(self.curls.to_array()) {
            bend(id, value);
        }
    }
}

// The moving pivot is inside the feed. Register the hand on the lower edge
// and dip the knuckles below the well as the fore-end is released and retaken.
pub(super) fn feed_offset(kind: Mechanism, pose: &Motion, side: usize) -> Vec3 {
    use super::super::hold;
    let phase = pose.feed_phase;
    if side != 1 || phase <= 0. {
        return Vec3::ZERO;
    }
    let (base, duck) = match kind {
        Mechanism::Siren => (Vec3::new(-13., -183., -9.), Vec3::new(20., -115., -27.)),
        Mechanism::Morse => (Vec3::new(9., -117., 0.), Vec3::new(18., -87., -21.)),
        _ => return Vec3::ZERO,
    };
    let clasp = hold(phase, 0.024, 0.179, 0.75, 0.956);
    let release = hold(phase, 0., 0.052, 0.112, 0.1875)
        + hold(phase, 0.75, 0.846, 0.928, 1.);
    pose.feed.rotation * base * clasp + duck * release
}

// The stock passes the inside of the forearm as the weapon is rolled up.
// Project the elbow outward along the forearm sphere. The upper arm can then
// slide at the shoulder without stretching a bone or breaking trigger contact.
pub(super) fn clear_stock(lower: Vec3, right: Vec3, limit: f32) -> Option<Vec3> {
    let lateral = lower.dot(right);
    if lateral <= limit {
        return None;
    }
    let tangent = (lower - right * lateral).try_normalize()?;
    let radius = (lower.length_squared() - limit * limit).max(0.).sqrt();
    Some(tangent * radius + right * limit)
}

#[test]
fn stock_constraint_preserves_the_forearm_and_leaves_clear_poses_untouched() {
    for roll in [-0.74, 0., 0.61] {
        let frame = Quat::from_rotation_x(roll);
        let right = frame * Vec3::Z;
        let crossed = frame * Vec3::new(10., 1.2, 4.);
        let result = clear_stock(crossed, right, 1.25).unwrap();
        assert!((result.length() - crossed.length()).abs() < 1e-4);
        assert!((result.dot(right) - 1.25).abs() < 1e-4);
        assert!(clear_stock(-crossed, right, 1.25).is_none());
    }
}
