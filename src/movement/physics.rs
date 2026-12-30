use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Component, Clone, Copy, Default)]
pub struct SurfaceFlags(pub u32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Traction {
    Normal,
    Slick,
    Goo,
}

const SLIDE_SPEED_LIMIT: f32 = 500. * crate::assets::SOURCE_UNIT_METERS;

pub fn fall_percent(
    height: f32,
    diving: bool,
    protected: bool,
    flags: u32,
    tuning: &crate::movement::MobilityTuning,
) -> u32 {
    if flags & 1 != 0 {
        return 0;
    }
    let (minimum, fatal) = if diving {
        (tuning.dive_fall_minimum, tuning.dive_fall_fatal)
    } else {
        (tuning.fall_minimum, tuning.fall_fatal)
    };
    let percent = (((height - minimum) / (fatal - minimum)).clamp(0., 1.) * 100.) as u32;
    if percent > 0 && protected { 1 } else { percent }
}

pub fn landing_response(height: f32, percent: u32, slick: bool) -> (f32, f32) {
    if percent == 0 {
        return (if height >= 12. * 0.0254 { 0.67 } else { 1. }, 0.);
    }
    if percent >= 100 || slick {
        return (0.67, 0.);
    }
    let milliseconds = (500 + percent * 35).min(2000);
    let scale = if milliseconds > 1499 {
        0.2
    } else {
        0.5 - (milliseconds as f32 - 500.) * 0.001 * 0.3
    };
    (scale, milliseconds as f32 * 0.001)
}

#[derive(Clone, Copy, serde::Deserialize)]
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

pub struct MotionOutput {
    pub slide: MoveAndSlideOutput,
    pub step_adjustment: f32,
}
impl Default for PhysicsTuning {
    fn default() -> Self {
        Self {
            ground_acceleration: 9.,
            crouch_acceleration: 12.,
            prone_acceleration: 19.,
            air_acceleration: 1.,
            friction: 5.5,
            stop_speed: 100. * 0.0254,
            strafe_scale: 0.8,
            backward_scale: 0.7,
            sprint_strafe_scale: 0.667,
            ground_normal_min: 0.7,
            ground_probe: 0.0254,
            step_down: 9. * 0.0254,
            skin_width: 0.00635,
            step_slowdown_height: 0.5 * 0.0254,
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
        let input = input.clamp(Vec2::splat(-1.), Vec2::ONE);
        let forward = input.y.abs()
            * if input.y < 0. {
                self.backward_scale
            } else {
                1.
            };
        let strafe = input.x.abs() * self.strafe_scale;
        let scale = if grounded {
            forward.max(strafe)
        } else {
            input.abs().max_element()
        };
        let direction = Vec3::new(
            input.x * if sprint { self.sprint_strafe_scale } else { 1. },
            0.,
            -input.y,
        );
        Quat::from_rotation_y(yaw) * direction.normalize_or_zero() * speed * scale
    }

    pub fn velocity(
        &self,
        velocity: Vec3,
        wish: Vec3,
        ground_normal: Option<Vec3>,
        prone: bool,
        crouched: bool,
        slick: bool,
        landing_recovery: bool,
        dt: f32,
    ) -> Vec3 {
        let mut velocity = velocity;
        let mut wish = wish;
        if let Some(normal) = ground_normal {
            let speed = velocity.xz().length();
            let friction = if slick {
                speed * 1.5
            } else {
                speed.max(self.stop_speed) * self.friction * if landing_recovery { 0.3 } else { 1. }
            };
            velocity = if speed < 0.0254 {
                Vec3::ZERO
            } else {
                velocity * ((speed - friction * dt).max(0.) / speed)
            };
            wish = ground_velocity(wish, normal);
        }
        let speed = wish.length();
        if speed > 0. {
            let direction = wish / speed;
            let acceleration = if ground_normal.is_none() {
                self.air_acceleration
            } else if slick {
                2.
            } else if prone {
                self.prone_acceleration
            } else if crouched {
                self.crouch_acceleration
            } else {
                self.ground_acceleration
            };
            let acceleration = acceleration * if landing_recovery { 0.25 } else { 1. };
            let addition = (speed - velocity.dot(direction)).max(0.);
            velocity += direction * addition.min(acceleration * speed.max(self.stop_speed) * dt);
        }
        if slick && let Some(normal) = ground_normal {
            let direction = normal.with_y(0.).normalize_or_zero();
            let wish_speed = 4000. * 0.0254;
            let addition = (wish_speed - velocity.dot(direction)).max(0.);
            velocity += direction * addition.min(2. * wish_speed * dt);
            velocity = velocity.clamp_length_max(SLIDE_SPEED_LIMIT);
        }
        velocity
    }

    pub(crate) fn goo_velocity(
        &self,
        velocity: Vec3,
        wish: Vec3,
        normal: Vec3,
        gravity: f32,
        dt: f32,
    ) -> Vec3 {
        // Keep the entry momentum when the stick is released. Air control
        // gives limited steering until the player's feet reach dry ground.
        // Project gravity onto the floor so a tiny slope cannot launch a
        // player at the full speed of a slide chute.
        let glide = (velocity - Vec3::Y * gravity * dt).reject_from_normalized(normal);
        let target = wish.reject_from_normalized(normal);
        glide
            .move_towards(target, self.air_acceleration * target.length() * dt)
            .clamp_length_max(SLIDE_SPEED_LIMIT)
    }

    pub fn slide_config(&self) -> MoveAndSlideConfig {
        MoveAndSlideConfig {
            skin_width: self.skin_width,
            plane_similarity_dot_threshold: 0.999,
            ..default()
        }
    }

    pub fn step_scale(&self, adjustment: f32, height: f32, step_height: f32) -> f32 {
        if adjustment.abs() <= self.step_slowdown_height {
            1.
        } else {
            (1. - height.abs() / step_height).max(0.) * (1. - self.step_speed_min)
                + self.step_speed_min
        }
    }
}

#[test]
fn goo_preserves_entry_speed_limits_steering_and_releases_to_normal_grip() {
    let tuning = PhysicsTuning::default();
    let dt = 1. / 60.;
    let gravity = 20.32;
    let forward = Vec3::NEG_Z * 4.826;
    let turn = Vec3::X * 3.8608;
    let mut dry = forward;
    let mut glide = forward;
    for _ in 0..12 {
        glide = tuning.goo_velocity(glide, Vec3::ZERO, Vec3::Y, gravity, dt);
        dry = tuning.velocity(
            dry,
            Vec3::ZERO,
            Some(Vec3::Y),
            false,
            false,
            false,
            false,
            dt,
        );
    }
    assert!(glide.abs_diff_eq(forward, 1e-5));
    assert!(dry.length() < 0.35 * glide.length());
    for _ in 0..12 {
        glide = tuning.goo_velocity(glide, turn, Vec3::Y, gravity, dt);
    }
    assert!(glide.x > 0. && glide.x < 1. && glide.z < -4.);
    for _ in 0..30 {
        glide = tuning.velocity(glide, turn, Some(Vec3::Y), false, false, false, false, dt);
    }
    assert!(glide.abs_diff_eq(turn, 0.25));
}

#[test]
fn goo_uses_the_actual_floor_slope_and_does_not_launch_an_idle_player() {
    let tuning = PhysicsTuning::default();
    let slide =
        |normal, velocity| tuning.goo_velocity(velocity, Vec3::ZERO, normal, 20.32, 1. / 60.);
    assert_eq!(slide(Vec3::Y, Vec3::ZERO), Vec3::ZERO);
    let slight = slide(Vec3::new(0.00001, 1., 0.).normalize(), Vec3::ZERO);
    assert!(slight.length() < 1e-5);
    let slope = Vec3::new(0.6, 0.8, 0.);
    let downhill = slide(slope, Vec3::ZERO);
    assert!(downhill.x > 0. && downhill.y < 0. && downhill.dot(slope).abs() < 1e-5);
    assert!((slide(slope, downhill * 100.).length() - SLIDE_SPEED_LIMIT).abs() < 1e-5);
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

pub fn ground_velocity(velocity: Vec3, normal: Vec3) -> Vec3 {
    if normal.y.abs() < 0.001 || velocity.xz().length_squared() == 0. {
        return velocity;
    }
    let tangent = velocity.with_y(-velocity.xz().dot(normal.xz()) / normal.y);
    let scale = velocity.length() / tangent.length();
    if scale < 1. || tangent.y < 0. || velocity.y > 0. {
        tangent * scale
    } else {
        velocity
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
    // Animated feet block movement but cannot support a step.
    if is_robot_foot(slide, entity) {
        return None;
    }
    if normal.y >= tuning.ground_normal_min {
        return Some((normal, point.y));
    }
    if normal.y <= 0. {
        return None;
    }
    let origin = point - normal.with_y(0.).normalize_or_zero() * tuning.skin_width
        + Vec3::Y * tuning.ground_probe;
    let surface = slide.spatial_query.cast_ray_predicate(
        origin,
        Dir3::NEG_Y,
        tuning.ground_probe * 2.,
        false,
        filter,
        &|entity| !is_robot_foot(slide, entity),
    )?;
    let height = origin.y - surface.distance;
    (surface.normal.y >= tuning.ground_normal_min
        && (height - point.y).abs() <= tuning.ground_probe)
        .then_some((surface.normal, height))
}

pub(crate) fn is_robot_foot(slide: &MoveAndSlide, entity: Entity) -> bool {
    slide.colliders.get(entity).is_ok_and(|(_, _, _, layers)| {
        layers.is_some_and(|layers| layers.memberships.0 & crate::robots::FOOT_COLLISION_LAYER != 0)
    })
}

pub fn move_and_slide(
    slide: &MoveAndSlide,
    query: &SpatialQuery,
    motor: crate::player::MotionShape<'_>,
    start: Vec3,
    velocity: Vec3,
    delta: std::time::Duration,
    filter: &SpatialQueryFilter,
    push_filter: Option<&SpatialQueryFilter>,
    tuning: &PhysicsTuning,
) -> MotionOutput {
    let mut config = tuning.slide_config();
    config.skin_width = config.skin_width.min(motor.radius * 0.1);
    // On a turning platform, adjacent axis-aligned bodies can overlap even
    // while standing still. Let passengers block sweeps, but leave separation
    // from the player to their own motors. Still resolve the deck and walls.
    let push = (&config).into();
    let separate = |p| match push_filter {
        Some(solids) => p + slide.depenetrate(motor.collider, p, Quat::IDENTITY, &push, solids),
        None => p,
    };
    if push_filter.is_some() {
        config.depenetration_iterations = 0;
    }
    let start = separate(start);
    let mut result = slide.move_and_slide(
        motor.collider,
        start,
        Quat::IDENTITY,
        velocity,
        delta,
        &config,
        filter,
        |hit| {
            if hit.normal.y > 0.
                && (is_robot_foot(slide, hit.entity)
                    || motor.grounded && hit.normal.y < tuning.ground_normal_min)
                && let Ok(wall) = Dir3::new(hit.normal.as_vec3().with_y(0.))
            {
                *hit.normal = wall;
            }
            MoveAndSlideHitResponse::Accept
        },
    );
    let unstepped_height = result.position.y;
    let travel = velocity.xz() * delta.as_secs_f32();
    if motor.grounded && travel.length_squared() > 0.000001 {
        let progress = (result.position.xz() - start.xz()).dot(travel) + 0.000001;
        if progress < travel.length_squared() {
            let up = slide.move_and_slide(
                motor.collider,
                start,
                Quat::IDENTITY,
                Vec3::Y * motor.step_height,
                std::time::Duration::from_secs(1),
                &config,
                filter,
                |_| MoveAndSlideHitResponse::Accept,
            );
            let rise = (up.position.y - start.y).clamp(0., motor.step_height);
            if rise > config.skin_width {
                let mut stepped = slide.move_and_slide(
                    motor.collider,
                    start + Vec3::Y * rise,
                    Quat::IDENTITY,
                    velocity,
                    delta,
                    &config,
                    filter,
                    |_| MoveAndSlideHitResponse::Accept,
                );
                if (stepped.position.xz() - start.xz()).dot(travel) > progress
                    && let Some(hit) = query.cast_shape(
                        motor.collider,
                        stepped.position,
                        Quat::IDENTITY,
                        Dir3::NEG_Y,
                        &ShapeCastConfig::from_max_distance(rise + tuning.ground_probe),
                        filter,
                    )
                    && let Some((normal, height)) =
                        walkable_surface(slide, hit.entity, hit.point1, hit.normal1, filter, tuning)
                    && height - motor.collider.aabb(start, Quat::IDENTITY, 0.).min.y
                        <= motor.step_height + config.skin_width
                {
                    stepped.position.y -= (hit.distance - config.skin_width).max(0.);
                    stepped.projected_velocity =
                        ground_velocity(stepped.projected_velocity, normal);
                    result = stepped;
                }
            }
        }
        if let Some(hit) = query.cast_shape(
            motor.collider,
            result.position,
            Quat::IDENTITY,
            Dir3::NEG_Y,
            // A player supported on the last tread already stands one skin
            // width above it. Measure the permitted descent between surfaces.
            &ShapeCastConfig::from_max_distance(tuning.step_down + config.skin_width),
            filter,
        ) && let Some((normal, _)) =
            walkable_surface(slide, hit.entity, hit.point1, hit.normal1, filter, tuning)
        {
            result.position.y -= (hit.distance - config.skin_width).max(0.);
            result.projected_velocity = ground_velocity(result.projected_velocity, normal);
        }
    }
    result.position = separate(result.position);
    MotionOutput {
        step_adjustment: result.position.y - unstepped_height,
        slide: result,
    }
}

#[test]
fn a_full_height_down_step_preserves_the_skin_gap_without_snapping_off_a_ledge() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::test_support::fixed_physics_app();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(8., 1., 8.),
        Transform::from_xyz(0., -0.5, 0.),
    ));
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(|slide: MoveAndSlide| {
            let tuning = PhysicsTuning::default();
            let collider = crate::player::player_bounds(0.35, 1.8);
            let floor = 0.9 + tuning.skin_width;
            for drop in [8.9, 9., 9.1] {
                let start = floor + drop * crate::assets::SOURCE_UNIT_METERS;
                let end = move_and_slide(
                    &slide,
                    &slide.spatial_query,
                    crate::player::MotionShape {
                        collider: &collider,
                        radius: 0.35,
                        step_height: 0.4572,
                        grounded: true,
                    },
                    Vec3::Y * start,
                    Vec3::X * 4.,
                    std::time::Duration::from_secs_f64(1. / 60.),
                    &crate::environment::player_solids([]),
                    None,
                    &tuning,
                )
                .slide
                .position;
                let expected = if drop <= 9. { floor } else { start };
                assert!(
                    (end.y - expected).abs() < 0.0001,
                    "drop {drop}: {end:?}, expected {expected}"
                );
            }
        })
        .unwrap();
}

#[test]
fn blocked_steps_still_snap_to_ground_and_short_steps_climb() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::test_support::fixed_physics_app();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(8., 1., 8.),
        Transform::from_xyz(0., -0.5, 0.),
    ));
    for (z, height) in [(-1., 3.), (1., 0.25)] {
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(2., height, 1.),
            Transform::from_xyz(1.5, height * 0.5, z),
        ));
    }
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(|slide: MoveAndSlide| {
            let shape = crate::player::player_bounds(0.3, 1.8);
            let tuning = PhysicsTuning::default();
            let advance = |z| {
                move_and_slide(
                    &slide,
                    &slide.spatial_query,
                    crate::player::MotionShape {
                        collider: &shape,
                        radius: 0.3,
                        step_height: 0.45,
                        grounded: true,
                    },
                    Vec3::new(0., 0.98, z),
                    Vec3::X * 4.,
                    std::time::Duration::from_millis(200),
                    &crate::environment::player_solids([]),
                    None,
                    &tuning,
                )
                .slide
                .position
            };
            let floor = 0.9 + tuning.skin_width;
            let wall = advance(-1.);
            assert!(
                (0.18..0.21).contains(&wall.x) && (wall.y - floor).abs() < 0.01,
                "{wall}"
            );
            let step = advance(1.);
            assert!(
                step.abs_diff_eq(Vec3::new(0.8, floor + 0.25, 1.), 0.01),
                "{step}"
            );
        })
        .unwrap();
}
