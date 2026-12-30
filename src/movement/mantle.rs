//! A standing player can pull up onto a ledge just beyond normal jump height.
//! Only the multiplayer authority selects a path. Every step sweeps the same
//! player box, including against actors that move into a previously clear path.
use super::Mobility;
use crate::{
    assets::{SOURCE_UNIT_METERS as INCH, Tuning, WorldCollider, WorldContents},
    player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_3, PI, TAU};

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct Mantle {
    start: Vec3,
    top: Vec3,
    elapsed: f32,
    seconds: f32,
}

impl Mantle {
    pub(crate) fn valid(self) -> bool {
        self.start.is_finite()
            && self.top.is_finite()
            && self.start.xz() != self.top.xz()
            && (0.1..=2.).contains(&self.seconds)
            && (0.0..=self.seconds).contains(&self.elapsed)
    }

    pub(crate) fn progress(self) -> f32 {
        (self.elapsed / self.seconds).clamp(0., 1.)
    }

    fn position(self) -> Vec3 {
        // First clear the lip, then shift the player's weight over the ledge.
        // Ease into both stops to keep the eye velocity continuous.
        let smooth = |t: f32| t * t * (3. - 2. * t);
        let t = self.progress();
        let raised = self.start.with_y(self.top.y);
        if t < 0.6 {
            self.start.lerp(raised, smooth(t / 0.6))
        } else {
            raised.lerp(self.top, smooth((t - 0.6) / 0.4))
        }
    }

    pub(crate) fn find(
        player: &Player,
        start: Vec3,
        tuning: &Tuning,
        collider: &Collider,
        query: &SpatialQuery,
        filter: &SpatialQueryFilter,
        surfaces: &Query<&WorldContents, With<WorldCollider>>,
    ) -> Option<Self> {
        let skin = tuning.physics.skin_width;
        let feet = start - Vec3::Y * (player.height * 0.5);
        let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
        let extent = |n: Vec3| (n.x.abs() + n.z.abs()) * tuning.radius;
        let face = query.cast_ray(
            feet + Vec3::Y * (tuning.step_height + 6. * INCH),
            Dir3::new(forward).ok()?,
            extent(forward) + 10. * INCH,
            true,
            filter,
        )?;
        let inward = (-face.normal).with_y(0.).try_normalize()?;
        if !surfaces.contains(face.entity)
            || face.normal.y.abs() > 0.25
            || inward.dot(forward) < 0.5
        {
            return None;
        }

        let max_rise = 57. * INCH + skin;
        let jump_height = tuning.jump_speed.powi(2) / (2. * tuning.gravity);
        // A slanted wall needs the projected half-width of the box. Pushing
        // an extra fixed distance past it can put a corner off a narrow top.
        let lip = feet + forward * face.distance;
        let support = |p: Vec3| {
            // The map can carry a player clip flush with a solid floor. A
            // clip alone cannot support a climb. The full sweep below still
            // includes all player clips, so a higher clip blocks the route.
            let ray = query.cast_ray_predicate(
                p + Vec3::Y * max_rise,
                Dir3::NEG_Y,
                max_rise - jump_height,
                true,
                filter,
                &|id| surfaces.get(id).is_ok_and(|surface| surface.0 & 1 != 0),
            )?;
            (ray.normal.y >= tuning.physics.ground_normal_min).then_some(max_rise - ray.distance)
        };
        // Center-only checks can catch the top of a fence, the far side of a
        // gap or a sliver of trim. Require support across the landing area.
        // Keep the player's approach line. Turning the last part of the
        // climb toward the face normal can sweep into adjacent cover.
        let approach = inward.dot(forward);
        let (landing, rise) = [skin * 2., 4. * INCH].into_iter().find_map(|inset| {
            let landing = lip + forward * ((extent(inward) + inset) / approach);
            let rise = support(landing)?;
            for x in [-1., 1.] {
                for z in [-1., 1.] {
                    let corner = landing + Vec3::new(x, 0., z) * (tuning.radius - skin * 2.);
                    if (support(corner)? - rise).abs() > skin * 2. {
                        return None;
                    }
                }
            }
            Some((landing, rise))
        })?;
        let top = landing + Vec3::Y * (rise + skin + player.height * 0.5);
        let raised = start.with_y(top.y);
        if !clear(query, filter, collider, start, raised)
            || !clear(query, filter, collider, raised, top)
        {
            return None;
        }
        Some(Self {
            start,
            top,
            elapsed: 0.,
            seconds: if rise <= 45. * INCH + skin {
                17. / 30.
            } else {
                26. / 30.
            },
        })
    }
}

fn clear(
    query: &SpatialQuery,
    filter: &SpatialQueryFilter,
    collider: &Collider,
    start: Vec3,
    end: Vec3,
) -> bool {
    let delta = end - start;
    let Ok(direction) = Dir3::new(delta) else {
        return true;
    };
    let mut config = ShapeCastConfig::from_max_distance(delta.length());
    config.ignore_origin_penetration = true;
    query
        .cast_shape(collider, start, Quat::IDENTITY, direction, &config, filter)
        .is_none()
}

impl Mobility {
    /// Measure from the fixed climb axis, even during the vertical part of
    /// the pull-up. Measuring from last frame's view lets repeated turns
    /// rotate the player all the way around.
    pub(crate) fn view_yaw(&self, requested: f32) -> f32 {
        let Some(climb) = self.mantle else {
            return requested;
        };
        let direction = climb.top - climb.start;
        let heading = (-direction.x).atan2(-direction.z);
        let delta = (requested - heading + PI).rem_euclid(TAU) - PI;
        if delta.abs() <= FRAC_PI_3 {
            return requested;
        }
        (heading + FRAC_PI_3.copysign(delta) + PI).rem_euclid(TAU) - PI
    }

    pub(crate) fn advance_mantle(
        &mut self,
        player: &mut Player,
        pose: &mut Transform,
        collider: &Collider,
        query: &SpatialQuery,
        filter: &SpatialQueryFilter,
        dt: f32,
    ) {
        let Some(climb) = &mut self.mantle else {
            return;
        };
        climb.elapsed += dt;
        let next = climb.position();
        let here = pose.translation;
        player.grounded = false;
        player.velocity = Vec3::ZERO;
        if !clear(query, filter, collider, here, next) {
            self.mantle = None;
            return;
        }
        pose.translation = next;
        if climb.elapsed + super::TIMER_EPSILON >= climb.seconds {
            self.mantle = None;
            player.grounded = true;
        } else {
            player.velocity = (next - here) / dt;
        }
    }
}

#[test]
fn mantle_yaw_uses_the_fixed_climb_axis_across_wrap_and_releases_immediately() {
    let mut mobility = Mobility::default();
    let direction = Quat::from_rotation_y(170_f32.to_radians()) * Vec3::NEG_Z;
    let mut climb = Mantle {
        start: Vec3::ZERO,
        top: direction + Vec3::Y * 1.3,
        elapsed: 0.,
        seconds: 0.8,
    };
    assert!(climb.valid());
    for elapsed in [0., 0.3, 0.79] {
        climb.elapsed = elapsed;
        mobility.mantle = Some(climb);
        for (requested, expected) in [(-170_f32, -170.), (-90., -130.), (50., 110.)] {
            let limited = mobility.view_yaw(requested.to_radians());
            assert!((limited.to_degrees() - expected).abs() < 0.001);
            assert!((mobility.view_yaw(limited) - limited).abs() < 1e-5);
        }
    }
    mobility.mantle = None;
    assert_eq!(mobility.view_yaw(-1.), -1.);
    climb.top = Vec3::Y;
    assert!(!climb.valid());
}
