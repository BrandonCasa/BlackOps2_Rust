use super::{INCH, MobilityTuning};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::time::Duration;

#[derive(Default, Copy, Clone, Component)]
pub struct SurfaceFlags(pub u32);

pub fn fall_percent(
    height: f32,
    diving: bool,
    protected: bool,
    flags: u32,
    tuning: &MobilityTuning,
) -> u32 {
    if flags & 1 == 1 {
        return 0;
    }
    let (a, b) = match diving {
        true => (tuning.dive_fall_minimum, tuning.dive_fall_fatal),
        false => (tuning.fall_minimum, tuning.fall_fatal),
    };
    let damage = (100. * ((height - a) / (b - a)).clamp(0., 1.)) as u32;
    if protected { damage.min(1) } else { damage }
}

pub fn landing_response(height: f32, percent: u32, slick: bool) -> (f32, f32) {
    match percent {
        0 if !(height >= 12. * INCH) => (1., 0.),
        1..=99 if !slick => {
            let extra = (35 * percent).min(1500);
            let scale = if extra >= 1000 {
                0.2
            } else {
                0.5 - extra as f32 * 0.001 * 0.3
            };
            (scale, (extra + 500) as f32 * 0.001)
        }
        _ => (0.67, 0.),
    }
}

#[derive(Clone, serde::Deserialize, Copy)]
#[serde(default)]
pub struct PhysicsTuning {
    pub ground_acceleration: f32,
    pub crouch_acceleration: f32,
    pub prone_acceleration: f32,
    pub air_acceleration: f32,
    pub friction: f32,
    pub stop_speed: f32,
    pub strafe_scale: f32,
    pub backward_scale: f32,
    pub sprint_strafe_scale: f32,
    pub ground_normal_min: f32,
    pub ground_probe: f32,
    pub step_down: f32,
    pub skin_width: f32,
    pub step_slowdown_height: f32,
    pub step_speed_min: f32,
}

impl Default for PhysicsTuning {
    fn default() -> Self {
        Self {
            ground_acceleration: 9.,
            crouch_acceleration: 12.,
            prone_acceleration: 19.,
            air_acceleration: 1.,
            friction: 5.5,
            stop_speed: 100. * INCH,
            strafe_scale: 0.8,
            backward_scale: 0.7,
            sprint_strafe_scale: 0.667,
            ground_normal_min: 0.7,
            ground_probe: INCH,
            step_down: 9. * INCH,
            skin_width: 0.00635,
            step_slowdown_height: INCH * 0.5,
            step_speed_min: 1. - 0.8,
        }
    }
}

impl PhysicsTuning {
    pub fn wish_velocity(
        &self,
        input: Vec2,
        yaw: f32,
        speed: f32,
        sprint: bool,
        grounded: bool,
    ) -> Vec3 {
        let Vec2 { x, y } = input.clamp(-Vec2::ONE, Vec2::ONE);
        let magnitude = if grounded {
            let longitudinal = if y < 0. {
                -y * self.backward_scale
            } else {
                y.abs()
            };
            longitudinal.max(x.abs() * self.strafe_scale)
        } else {
            x.abs().max(y.abs())
        };
        let lateral = if sprint {
            x * self.sprint_strafe_scale
        } else {
            x
        };
        let local = Vec3::new(lateral, 0., -y).normalize_or_zero();
        Quat::from_rotation_y(yaw) * local * speed * magnitude
    }
    pub fn velocity(
        &self,
        mut velocity: Vec3,
        mut wish: Vec3,
        ground_normal: Option<Vec3>,
        prone: bool,
        crouched: bool,
        slick: bool,
        landing_recovery: bool,
        dt: f32,
    ) -> Vec3 {
        if let Some(n) = ground_normal {
            let s = velocity.xz().length();
            if s < INCH {
                velocity = Vec3::ZERO
            } else {
                let drag = match (slick, landing_recovery) {
                    (true, _) => 1.5 * s,
                    (false, true) => s.max(self.stop_speed) * self.friction * 0.3,
                    _ => s.max(self.stop_speed) * self.friction,
                };
                velocity *= (s - drag * dt).max(0.) / s;
            }
            wish = ground_velocity(wish, n);
        }
        let goal = wish.length();
        if goal > 0. {
            let rate = match () {
                _ if ground_normal.is_none() => self.air_acceleration,
                _ if slick => 2.,
                _ if prone => self.prone_acceleration,
                _ if crouched => self.crouch_acceleration,
                _ => self.ground_acceleration,
            };
            let limit =
                rate * if landing_recovery { 0.25 } else { 1. } * goal.max(self.stop_speed) * dt;
            let axis = wish / goal;
            velocity += axis * (goal - velocity.dot(axis)).max(0.).min(limit);
        }
        if let Some(slope) = ground_normal.filter(|_| slick) {
            let downhill = slope.with_y(0.).normalize_or_zero();
            let target = 4000. * INCH;
            velocity += downhill
                * (target - velocity.dot(downhill))
                    .max(0.)
                    .min(2. * target * dt);
            return velocity.clamp_length_max(500. * crate::assets::SOURCE_UNIT_METERS);
        }
        velocity
    }
    pub fn slide_config(&self) -> MoveAndSlideConfig {
        MoveAndSlideConfig {
            plane_similarity_dot_threshold: 0.999,
            skin_width: self.skin_width,
            ..default()
        }
    }
    pub fn step_scale(&self, adjustment: f32, height: f32, step_height: f32) -> f32 {
        if adjustment.abs() <= self.step_slowdown_height {
            return 1.;
        }
        let fraction = (1. - height.abs() / step_height).max(0.);
        self.step_speed_min + fraction * (1. - self.step_speed_min)
    }
}

pub fn ground_velocity(velocity: Vec3, normal: Vec3) -> Vec3 {
    let flat = velocity.xz();
    if flat.length_squared() == 0. || normal.y.abs() < 0.001 {
        return velocity;
    }
    let projected = velocity.with_y(-flat.dot(normal.xz()) / normal.y);
    let ratio = velocity.length() / projected.length();
    if velocity.y > 0. || projected.y < 0. || ratio < 1. {
        projected * ratio
    } else {
        velocity
    }
}

pub(crate) fn is_robot_foot(slide: &MoveAndSlide, entity: Entity) -> bool {
    match slide.colliders.get(entity) {
        Ok((_, _, _, Some(mask))) => mask.memberships.0 & crate::robots::FOOT_COLLISION_LAYER != 0,
        _ => false,
    }
}

pub fn walkable_surface(
    slide: &MoveAndSlide,
    entity: Entity,
    point: Vec3,
    normal: Vec3,
    filter: &SpatialQueryFilter,
    tuning: &PhysicsTuning,
) -> Option<(Vec3, f32)> {
    if is_robot_foot(slide, entity) {
        return None;
    }
    let min = tuning.ground_normal_min;
    if normal.y >= min {
        return Some((normal, point.y));
    }
    if normal.y <= 0. {
        return None;
    }
    let probe = tuning.ground_probe;
    let inset = normal.with_y(0.).normalize_or_zero() * tuning.skin_width;
    let from = point - inset + Vec3::Y * probe;
    let hit = slide.spatial_query.cast_ray_predicate(
        from,
        Dir3::NEG_Y,
        2. * probe,
        false,
        filter,
        &|e| !is_robot_foot(slide, e),
    )?;
    let y = from.y - hit.distance;
    ((y - point.y).abs() <= probe && hit.normal.y >= min).then_some((hit.normal, y))
}
pub struct MotionOutput {
    pub slide: MoveAndSlideOutput,
    pub step_adjustment: f32,
    pub step_rise: Option<f32>,
    pub step_normal: Option<Vec3>,
    pub step_surface: Option<(Vec3, f32)>,
}

pub fn move_and_slide(
    slide: &MoveAndSlide,
    query: &SpatialQuery,
    motor: crate::player::MotionShape<'_>,
    start: Vec3,
    velocity: Vec3,
    delta: Duration,
    filter: &SpatialQueryFilter,
    tuning: &PhysicsTuning,
) -> MotionOutput {
    let shape = motor.collider;
    let skin = tuning.skin_width.min(0.1 * motor.radius);
    let cfg = MoveAndSlideConfig {
        skin_width: skin,
        ..tuning.slide_config()
    };
    let rot = Quat::IDENTITY;
    let direct = slide.move_and_slide(
        shape,
        start,
        rot,
        velocity,
        delta,
        &cfg,
        filter,
        |contact| {
            let y = contact.normal.y;
            if y > 0.
                && (motor.grounded && y < tuning.ground_normal_min
                    || is_robot_foot(slide, contact.entity))
            {
                if let Ok(horizontal) = Dir3::new(contact.normal.as_vec3().with_y(0.)) {
                    *contact.normal = horizontal
                }
            }
            MoveAndSlideHitResponse::Accept
        },
    );
    let baseline = direct.position.y;
    let mut out = MotionOutput {
        slide: direct,
        step_adjustment: 0.,
        step_surface: None,
        step_rise: None,
        step_normal: None,
    };
    let path = velocity.xz() * delta.as_secs_f32();
    let distance = path.length_squared();
    if !motor.grounded || distance <= 1e-6 {
        return out;
    }
    let probe = |p, d| {
        query.cast_shape(
            shape,
            p,
            rot,
            Dir3::NEG_Y,
            &ShapeCastConfig::from_max_distance(d),
            filter,
        )
    };
    let floor = |e, p, n| walkable_surface(slide, e, p, n, filter, tuning);
    let snap = |motion: &mut MoveAndSlideOutput, d: f32, n| {
        motion.position.y -= (d - skin).max(0.);
        motion.projected_velocity = ground_velocity(motion.projected_velocity, n);
    };
    let progress = |p: Vec3| (p.xz() - start.xz()).dot(path);
    let required = progress(out.slide.position) + 1e-6;
    if required < distance {
        let advance = |p, v, t| {
            slide.move_and_slide(shape, p, rot, v, t, &cfg, filter, |_| {
                MoveAndSlideHitResponse::Accept
            })
        };
        let max = motor.step_height;
        let overhead = advance(start, Vec3::Y * max, Duration::from_secs(1));
        let lift = (overhead.position.y - start.y).clamp(0., max);
        out.step_rise = Some(lift);
        if lift > skin {
            let mut alternative = advance(start + Vec3::Y * lift, velocity, delta);
            if let Some(h) = probe(alternative.position, lift + tuning.ground_probe) {
                out.step_normal = Some(h.normal1);
                out.step_surface = floor(h.entity, h.point1, h.normal1);
                if let Some((n, y)) = out.step_surface
                    && progress(alternative.position) > required
                    && y - shape.aabb(start, rot, 0.).min.y <= max + skin
                {
                    snap(&mut alternative, h.distance, n);
                    out.slide = alternative
                }
            }
        }
    }
    if let Some(h) = probe(out.slide.position, tuning.step_down)
        && let Some((n, _)) = floor(h.entity, h.point1, h.normal1)
    {
        snap(&mut out.slide, h.distance, n)
    }
    out.step_adjustment = out.slide.position.y - baseline;
    out
}

#[test]
fn slick_slope_acceleration_stops_at_the_slide_speed_cap() {
    let tuning = PhysicsTuning::default();
    let slope = Vec3::new(0.6, 0.8, 0.);
    let mut velocity = Vec3::ZERO;
    for _ in 0..60 {
        velocity = tuning.velocity(
            velocity,
            Vec3::ZERO,
            Some(slope),
            false,
            false,
            true,
            false,
            1. / 60.,
        );
    }
    assert!(velocity.abs_diff_eq(Vec3::X * 12.7, 1e-5));
}
