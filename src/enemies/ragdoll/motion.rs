//! Internal impulses only. Gravity, contact, friction and the gun remain
//! external to the muscles, so losing the floor ends any chance of recovery.
use super::{ClientPhysicsClock, PhysicalRagdoll, RAGDOLL_ACTIVE_SECONDS, RagdollEntity};
use crate::origins::content::{EnemyRagdoll, RagdollBone, RagdollJoint};
use avian3d::prelude::*;
use bevy::prelude::*;

pub(super) fn variation(owner: Entity, index: usize) -> f32 {
    let seed = owner.to_bits().wrapping_add(index as u64);
    let hash = (seed ^ (seed >> 32)).wrapping_mul(0x9e3779b97f4a7c15);
    (hash >> 40) as f32 / 16777216.
}

#[derive(Component)]
pub(super) struct JointDrive {
    bodies: [Entity; 2],
    pub(super) basis: Quat,
    axes: [Axis; 3],
    count: usize,
}

struct Axis {
    local: Vec3,
    min: f32,
    max: f32,
    neutral: f32,
    damping: f32,
    inv_width: f32,
}

impl JointDrive {
    pub(super) fn new(
        parent: Entity,
        child: Entity,
        basis: Quat,
        joint: &RagdollJoint,
        bone: &RagdollBone,
        variation: f32,
    ) -> Self {
        // Radians relative to the exported pose (the elbows already bend).
        // The mirrored capsules share the same flexion axis.
        let flexion = match bone.joint.as_str() {
            "j_knee_le" | "j_knee_ri" => -0.52,
            "j_hip_le" | "j_hip_ri" => 0.36,
            "j_elbow_le" | "j_elbow_ri" => -0.32,
            "j_shoulder_le" | "j_shoulder_ri" => -0.18,
            "j_neck" => 0.09,
            _ => 0.035,
        };
        // Hinges have one axis, swivels up to three. Keep all coefficients
        // inline with the joint rather than allocating for each bone.
        let count = joint.limits.len();
        assert!(
            (1..=3).contains(&count),
            "invalid ragdoll joint {}",
            bone.joint
        );
        let axes = std::array::from_fn(|i| {
            let limit = &joint.limits[i.min(count - 1)];
            let local = Vec3::from_array(limit.axis);
            let rest = local.y * flexion * (0.8 + 0.4 * variation);
            Axis {
                local,
                min: limit.minimum,
                max: limit.maximum,
                neutral: rest.clamp(limit.minimum, limit.maximum),
                damping: limit.friction * 0.047,
                inv_width: ((limit.maximum - limit.minimum) * 0.27)
                    .clamp(0.001, 0.55)
                    .recip(),
            }
        });
        Self {
            bodies: [parent, child],
            basis,
            axes,
            count,
        }
    }
}

impl Axis {
    fn delta_speed(&self, angle: f32, speed: f32, dt: f32, spring: f32) -> f32 {
        // Implicit spring/damper. Feather in extra braking only when moving
        // toward the stop. A limb coming back out must be free to unwind.
        let gap = if speed > 0. {
            self.max - angle
        } else {
            angle - self.min
        };
        // Start braking before a fast limb crosses the soft zone in one step.
        let gap = gap - speed.abs() * dt.min(0.05) * 0.5;
        let edge = (1. - gap * self.inv_width).clamp(0., 1.);
        let damping = self.damping + 48. * edge * edge * (3. - 2. * edge);
        let change = (spring * (self.neutral - angle) - (damping + spring * dt) * speed) * dt
            / (1. + dt * (damping + spring * dt));
        // Predict crossing even on a long frame. For animations already
        // outside the range, recover over time instead of snapping to a stop.
        let nearest = angle.clamp(self.min, self.max);
        let recovery = ((nearest - angle) * (22. / (1. + 22. * dt))).clamp(-7., 7.);
        let min_speed = (self.min - nearest) / dt + recovery;
        let max_speed = (self.max - nearest) / dt + recovery;
        (speed + change).clamp(min_speed, max_speed) - speed
    }
}

pub(super) fn resist(
    clock: Res<ClientPhysicsClock>,
    joints: Query<(&JointDrive, &RagdollEntity)>,
    actors: Query<&PhysicalRagdoll>,
    mut bodies: Query<
        (&Rotation, &ComputedAngularInertia, &mut AngularVelocity),
        Without<Sleeping>,
    >,
) {
    let dt = clock.delta.as_secs_f32();
    if dt <= 0. {
        return;
    }
    for (joint, owner) in &joints {
        let Ok([(a, ia, mut parent), (b, ib, mut child)]) = bodies.get_many_mut(joint.bodies)
        else {
            continue;
        };
        let Ok(actor) = actors.get(owner.0) else {
            continue;
        };
        // Keep slight passive tension after the muscles relax. The sleep
        // filter prevents it from reawakening a settled body.
        let spring = 2. + 9. * (1. - actor.seconds / RAGDOLL_ACTIVE_SECONDS).max(0.);
        let frame = a.0 * joint.basis;
        let mut relative = frame.inverse() * b.0;
        if relative.w < 0. {
            relative = -relative;
        }
        // Rotate each inverse tensor just once. These bones are free dynamic
        // bodies, so their response to an angular impulse is I^-1 * impulse.
        let inv_a = ia.rotated(a.0).inverse_tensor();
        let inv_b = ib.rotated(b.0).inverse_tensor();
        let v = relative.xyz();
        let w = relative.w;
        for axis in &joint.axes[..joint.count] {
            // Differentiate 2 atan2(v·axis, w). For a bent swivel its twist
            // rate is no longer simply the angular velocity along that axis.
            let projected = v.dot(axis.local);
            let norm = w * w + projected * projected;
            if norm < 1e-6 {
                continue;
            } // Twist undefined at a half-turn of pure swing.
            let gradient = (axis.local * (w * w) + v.cross(axis.local) * w + v * projected) / norm;
            let direction = frame * gradient;
            let angle = 2. * projected.atan2(w);
            let speed = (child.0 - parent.0).dot(direction);
            let change = axis.delta_speed(angle, speed, dt, spring);
            let response_a = inv_a * direction;
            let response_b = inv_b * direction;
            let inverse = direction.dot(response_a + response_b);
            if inverse > 0. {
                let impulse = change / inverse;
                parent.0 -= response_a * impulse;
                child.0 += response_b * impulse;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Shin {
    entity: Entity,
    length: f32,
    radius: f32,
    mass: f32,
}

#[derive(Component)]
pub(crate) struct Stumble {
    hips: Entity,
    chest: Entity,
    legs: [Shin; 2],
    mass: f32,
    remaining: f32,
    duration: f32,
    airborne: f32,
    stride: Option<f32>,
    swing: Option<Step>,
}

struct Step {
    side: usize,
    from: Vec3,
    to: Vec3,
    phase: f32,
}

impl Stumble {
    pub(super) fn new(
        owner: Entity,
        profile: &EnemyRagdoll,
        bodies: &[Option<Entity>],
        headshot: bool,
        locomotion: Option<Vec3>,
        mass: f32,
    ) -> Option<Self> {
        let find = |name: &str| profile.bones.iter().position(|bone| bone.joint == name);
        let shin = |name| {
            let i = find(name)?;
            let bone = &profile.bones[i];
            bodies[bone.parent?]?;
            Some(Shin {
                entity: bodies[i]?,
                length: 2. * bone.half_length,
                radius: bone.radius,
                mass: bone.mass,
            })
        };
        let speed = locomotion.map(|v| v.xz().length().min(4.));
        let duration = if headshot {
            0.22
        } else if let Some(speed) = speed {
            0.65 + 0.065 * speed + 0.18 * variation(owner, 17)
        } else {
            0.38 + 0.10 * variation(owner, 17)
        };
        Some(Self {
            hips: bodies[find("j_mainroot")?]?,
            chest: bodies[find("j_spineupper")?]?,
            legs: [shin("j_knee_le")?, shin("j_knee_ri")?],
            mass,
            airborne: 0.,
            duration,
            remaining: duration,
            stride: speed.map(|v| 0.29 - 0.022 * v),
            swing: None,
        })
    }
}

pub(super) fn step(
    mut commands: Commands,
    clock: Res<ClientPhysicsClock>,
    mut actors: Query<(Entity, &mut Stumble)>,
    mut bodies: Query<Forces>,
    world: SpatialQuery,
    characters: Query<(), Or<(With<crate::player::Player>, With<crate::enemies::Zombie>)>>,
) {
    let dt = clock.delta.as_secs_f32();
    if dt <= 0. || actors.is_empty() {
        return;
    }
    let ground =
        SpatialQueryFilter::from_mask(crate::assets::RAGDOLL_WORLD_LAYER | LayerMask::DEFAULT.0);
    for (owner, mut state) in &mut actors {
        state.remaining -= dt;
        let [left, right] = state.legs;
        let Ok([mut hips, mut chest, l, r]) =
            bodies.get_many_mut([state.hips, state.chest, left.entity, right.entity])
        else {
            commands.entity(owner).remove::<Stumble>();
            continue;
        };
        let pelvis = hips.position();
        let upright = (chest.rotation() * Vec3::X).y;
        let mut shins = [l, r];
        let feet = [0, 1]
            .map(|i| shins[i].position() + shins[i].rotation() * Vec3::X * state.legs[i].length);
        let floor = |point: Vec3, radius: f32, reach: f32| {
            let origin = point + Vec3::Y * 0.20;
            world
                .cast_ray_predicate(
                    origin,
                    Dir3::NEG_Y,
                    reach + 0.20 + radius,
                    true,
                    &ground,
                    &|e| !characters.contains(e),
                )
                .filter(|hit| hit.normal.y > 0.56)
                .map(|hit| origin - Vec3::Y * (hit.distance - radius))
        };
        // No rescue once prone, launched, or off an edge.
        if state.remaining <= 0. || upright < 0.38 || hips.linear_velocity().y > 2.5 {
            commands.entity(owner).remove::<Stumble>();
            continue;
        }
        let contact = [0, 1].map(|i| {
            floor(feet[i], state.legs[i].radius, 0.095)
                .is_some_and(|p| pelvis.y - p.y > 0.49 && (p.y - feet[i].y).abs() < 0.10)
        });
        // A running gait can have both feet in flight. Allow a brief landing
        // window, but apply no support impulses until a foot finds the floor.
        if !contact[0] && !contact[1] {
            state.airborne += dt;
            if state.airborne > 0.15 {
                commands.entity(owner).remove::<Stumble>();
            }
            continue;
        }
        state.airborne = 0.;
        if state
            .swing
            .as_ref()
            .is_some_and(|s| contact[s.side] && !contact[1 - s.side])
        {
            state.swing = None;
        }
        // The torso is already free. The legs keep taking weight during the
        // first step, then progressively buckle as the body leans away.
        let support_left = if state.stride.is_some() {
            (state.remaining / (state.duration * 0.75)).min(1.)
        } else {
            // Planted feet stay in stance. Let both knees give way immediately.
            state.remaining / state.duration
        };
        let strength = support_left * support_left * (3. - 2. * support_left)
            * ((upright - 0.38) / 0.34).min(1.);
        // Approximate the upper-body centre and predict where the next
        // support is needed (inverted pendulum time constant sqrt(h/g)).
        let com = pelvis.lerp(chest.position(), 0.45);
        let velocity = hips.linear_velocity().lerp(chest.linear_velocity(), 0.45);
        let capture = com + velocity.with_y(0.) * (0.83 / super::GRAVITY).sqrt();
        if let Some(stride) = state.stride
            && state.swing.is_none()
            && state.remaining > stride * 0.75
        {
            let side = match contact {
                [true, false] => 1,
                [false, true] => 0,
                _ => usize::from(
                    feet[1].xz().distance_squared(capture.xz())
                        > feet[0].xz().distance_squared(capture.xz()),
                ),
            };
            let lateral = (hips.rotation() * Vec3::Y).with_y(0.).normalize_or_zero();
            let target = capture + lateral * if side == 0 { 0.12 } else { -0.12 };
            let travel = (target - feet[side]).with_y(0.).clamp_length_max(0.59);
            // Probe the landing from the stance height, even if the swing
            // foot came from a high running pose. Reject unreachable steps.
            let stance = feet[1 - side];
            if (!contact[side] || travel.length_squared() > 0.09_f32.powi(2))
                && let Some(to) = floor(
                    (feet[side] + travel).with_y(stance.y),
                    state.legs[side].radius,
                    0.28,
                )
                && (to.y - stance.y).abs() < 0.25
            {
                state.swing = Some(Step {
                    side,
                    from: feet[side],
                    to,
                    phase: 0.,
                });
            }
        }
        let stride = state.stride.unwrap_or(state.duration);
        if let Some(swing) = &mut state.swing {
            swing.phase = (swing.phase + dt / stride).min(1.);
        }
        let support = |i: usize| contact[i] && state.swing.as_ref().is_none_or(|s| s.side != i);
        let count = if support(0) && support(1) { 2. } else { 1. };
        for i in 0..2 {
            let foot = feet[i];
            let shin = &mut shins[i];
            let swing = state.swing.as_ref().filter(|s| s.side == i);
            let impulse = if let Some(s) = swing {
                let t = s.phase;
                let path =
                    s.from.lerp(s.to, t * t * (3. - 2. * t)) + Vec3::Y * (0.48 * t * (1. - t));
                let speed = (s.to - s.from) * (6. * t * (1. - t) / stride)
                    + Vec3::Y * (0.48 * (1. - 2. * t) / stride);
                let dv = ((path - foot) * 24. + speed - shin.velocity_at_point(foot))
                    .clamp_length_max(5.);
                // The ankle moves faster than the shin's centre when it
                // pivots. Reduce transverse gain to account for that lever.
                let axis = shin.rotation() * Vec3::X;
                let effective = dv * 0.38 + axis * (0.62 * axis.dot(dv));
                effective * state.legs[i].mass * (1. - (-36. * dt).exp())
            } else if support(i) {
                // The stance leg pushes down against real terrain. An equal
                // reaction travels up the leg, with no world-space pelvis pin.
                let height = pelvis.y - foot.y;
                let target_height = 0.60 + 0.23 * strength;
                let push = (super::GRAVITY + 85. * (target_height - height) - 8. * velocity.y)
                    .clamp(0., 2. * super::GRAVITY);
                let axis = (pelvis - foot).normalize_or_zero();
                -axis * (push * state.mass * dt / count)
            } else {
                continue;
            };
            // Allow one planted foot to carry a full step's weight at 20 Hz.
            let impulse = impulse.clamp_length_max(state.legs[i].mass * 8.) * strength;
            shin.apply_linear_impulse_at_point(impulse, foot);
            // Stance impulses are collinear. For an off-axis swing the
            // torso counter-rotates. Spread that reaction over chest and
            // pelvis rather than twisting the tiny pelvis collider alone.
            let mut reaction = -impulse;
            if swing.is_some() {
                let spine = chest.position() - pelvis;
                let torque = (foot - pelvis).cross(impulse);
                let couple = spine.cross(torque) / spine.length_squared().max(0.04);
                let point = chest.position();
                chest.apply_linear_impulse_at_point(couple, point);
                hips.apply_angular_impulse(-torque - spine.cross(couple));
                reaction -= couple;
            }
            hips.apply_linear_impulse_at_point(reaction, pelvis);
        }
        if state.swing.as_ref().is_some_and(|step| step.phase >= 1.) {
            state.swing = None;
        }
    }
}
