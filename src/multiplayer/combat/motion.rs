use super::{Battle, CommandsForTick, Control, Soldier, damage::Impact, health, players::feet};
use crate::{
    assets::Tuning,
    environment::player_solids,
    hit_regions::Hitboxes,
    life::Vitality,
    movement::{Landing, Mobility, MotionFeedback, SprintState, Stance, physics},
    multiplayer::rules::{MatchRules, Phase},
    player::{MotionStep, Player, PreviousEye, advance_motion},
    weapons::WeaponInventory,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Ghost {
    elapsed: f32,
    missed: u8,
    samples: u8,
    origin: Option<Vec3>,
    stationary: bool,
}

impl Ghost {
    fn active(&mut self, dt: f32, position: Vec3, velocity: Vec3, using_device: bool) -> bool {
        const UNIT: f32 = crate::assets::SOURCE_UNIT_METERS;
        self.elapsed += dt;
        self.origin.get_or_insert(position);
        if self.elapsed >= 0.2 {
            self.elapsed -= 0.2;
            self.samples += 1;
            if self.samples >= 6 {
                self.stationary = self
                    .origin
                    .replace(position)
                    .is_some_and(|last| last.distance_squared(position) < (10. * UNIT).powi(2));
                self.samples = 0;
            }
            if using_device || !self.stationary && velocity.length_squared() > (100. * UNIT).powi(2)
            {
                self.missed = 0;
            } else {
                self.missed = self.missed.saturating_add(1);
            }
        }
        self.missed < 4
    }
}

pub struct MovementModifiers {
    pub owner: Entity,
    pub lightweight: bool,
    pub extra_sprint: bool,
    pub slowed: f32,
    pub weapon_speed: [f32; 2],
    pub sprint_duration: f32,
    pub no_fall_damage: bool,
}

impl MovementModifiers {
    pub fn new(owner: Entity) -> Self {
        Self {
            owner,
            lightweight: false,
            extra_sprint: false,
            slowed: 1.,
            weapon_speed: [1., 1.],
            sprint_duration: 1.,
            no_fall_damage: false,
        }
    }
}

pub fn step_player(
    player: &mut Player,
    pose: &mut Transform,
    collider: &mut Collider,
    sprint: &mut SprintState,
    mobility: &mut Mobility,
    inventory: &mut WeaponInventory,
    input: Control,
    previous: Control,
    tuning: &Tuning,
    delta: Duration,
    slide: &MoveAndSlide,
    filter: &SpatialQueryFilter,
    modifiers: MovementModifiers,
) -> Option<Landing> {
    let dt = delta.as_secs_f32();
    let m = &tuning.mobility;
    player.yaw = input.yaw;
    player.pitch = input.pitch;
    mobility.step_adjustment = 0.;
    mobility.recover(dt, &mut player.velocity, m);
    let mut jump = input.jump && !previous.jump;
    let sprint_requested = input.wants_sprint(sprint.sprinting);
    let sprint_pressed = input.sprint_pressed || input.sprint && !previous.sprint;
    if sprint_pressed {
        sprint.on_sprint_press();
    }
    let mut requested = mobility.stance;
    let mut launch_dive = false;
    if !mobility.busy() {
        if jump && requested != Stance::Standing {
            requested = Stance::Standing;
            jump = false;
        } else if input.prone && !previous.prone {
            launch_dive = sprint_requested
                && !input.ads
                && input.movement[1] > 0.1
                && mobility.can_dive(player, sprint, m)
                && inventory.action.ready_or_reloading()
                && !input.lethal
                && !input.tactical;
            requested = requested.toggle_prone();
        } else if sprint_pressed && input.movement[1] >= 105. / 127. {
            requested = Stance::Standing;
        } else if input.crouch {
            requested = Stance::Crouched;
        } else if requested == Stance::Crouched {
            requested = Stance::Standing;
        }
    }
    let desired_height = requested.height(player.eye_height, tuning);
    if let Some(shape) = player.resize(pose, tuning.radius, desired_height, slide, filter) {
        *collider = shape;
    }
    mobility.apply_stance(player, requested, desired_height, None, dt, tuning);
    let step_height = if player.prone || mobility.dive.is_some() {
        m.prone_step
    } else {
        tuning.step_height
    };
    let base = feet(player, pose);
    let ground_normal = slide
        .spatial_query
        .cast_shape(
            collider,
            pose.translation,
            Quat::IDENTITY,
            Dir3::NEG_Y,
            &ShapeCastConfig::from_max_distance(tuning.physics.ground_probe),
            filter,
        )
        .and_then(|hit| {
            physics::walkable_surface(
                slide,
                hit.entity,
                hit.point1,
                hit.normal1,
                filter,
                &tuning.physics,
            )
        })
        .filter(|(_, height)| height - base.y <= step_height + tuning.physics.skin_width)
        .map(|(normal, _)| normal)
        .or_else(|| {
            slide
                .spatial_query
                .cast_ray(
                    base + Vec3::Y * tuning.physics.skin_width,
                    Dir3::NEG_Y,
                    tuning.physics.ground_probe + tuning.physics.skin_width,
                    false,
                    filter,
                )
                .filter(|hit| hit.normal.y >= tuning.physics.ground_normal_min)
                .map(|hit| hit.normal)
        });
    player.grounded = ground_normal.is_some() && (player.velocity.y <= 1e-3 || !mobility.airborne);
    let landing = (mobility.airborne && player.grounded && !launch_dive).then(|| {
        mobility.land(
            modifiers.owner,
            base,
            &mut player.velocity,
            tuning,
            false,
            |impact_height, diving| {
                if modifiers.no_fall_damage {
                    0
                } else {
                    physics::fall_percent(impact_height, diving, false, 0, m)
                }
            },
        )
    });
    if launch_dive {
        mobility.launch_dive(base.y);
    }
    let sprint_eligible = !player.crouched
        && !mobility.busy()
        && !input.ads
        && inventory.ads < 0.05
        && !input.fire
        && !input.melee
        && !input.reload
        && !input.lethal
        && !input.tactical
        && input.movement[1] >= 105. / 127.
        && inventory.action.ready_or_reloading();
    let duration = tuning.sprint_seconds
        * modifiers.sprint_duration
        * if modifiers.extra_sprint { 2. } else { 1. };
    sprint.update(
        dt,
        sprint_requested,
        sprint_eligible,
        input.jump,
        duration,
        tuning.sprint_minimum,
        tuning.sprint_recovery_rate,
        tuning.sprint_recovery_delay,
        true,
    );
    let speed_scale = if modifiers.lightweight { 1.07 } else { 1. };
    let speed = mobility.speed(player, sprint, speed_scale, tuning)
        * modifiers.slowed
        * modifiers.weapon_speed[0].lerp(modifiers.weapon_speed[1], inventory.ads);
    let jump_started = jump
        && player.grounded
        && !player.prone
        && !mobility.busy()
        && mobility.jump_recovery == 0.;
    if jump_started {
        sprint.on_takeoff();
        inventory.jump_spread();
    }
    advance_motion(
        player,
        pose,
        collider,
        mobility,
        tuning,
        slide,
        filter,
        None,
        MotionStep {
            delta,
            direction: Vec2::from_array(input.movement),
            speed,
            speed_scale,
            sprinting: sprint.sprinting,
            ads: input.ads || inventory.ads > 0.,
            downed: false,
            launch_dive,
            jump_started,
            traction: physics::Traction::Normal,
            step_height,
            ground_normal,
        },
    );
    landing
}

pub(super) fn move_players(
    mut commands: Commands,
    battle: Res<Battle>,
    time: Res<Time<Fixed>>,
    rules: Res<MatchRules>,
    slide: MoveAndSlide,
    mut impacts: MessageWriter<Impact>,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &Collider,
        &mut SprintState,
        &mut Mobility,
        &mut WeaponInventory,
        &CommandsForTick,
        &mut Soldier,
        &Vitality,
        &mut MotionFeedback,
        &mut PreviousEye,
    )>,
) {
    if rules.phase != Phase::Playing {
        return;
    }
    for (
        entity,
        mut player,
        mut pose,
        collider,
        mut sprint,
        mut mobility,
        mut inventory,
        input,
        mut soldier,
        life,
        mut feedback,
        mut previous_eye,
    ) in &mut players
    {
        if health(life) == 0 {
            continue;
        }
        previous_eye.0 = player.eye(&pose);
        let prior_height = player.height;
        let mut collider = collider.clone();
        let lightweight = soldier.perk(&rules, "lightweight");
        let mut modifiers = MovementModifiers {
            lightweight,
            extra_sprint: soldier.perk(&rules, "extreme_conditioning"),
            no_fall_damage: lightweight,
            slowed: if soldier.status.concussion > 0. {
                0.32
            } else {
                1.
            },
            ..MovementModifiers::new(entity)
        };
        if let Some(weapon) = inventory.definition(&soldier.weapons) {
            modifiers.weapon_speed = weapon.mechanics.movement;
            modifiers.weapon_speed[1] *= 0.4;
            modifiers.sprint_duration = weapon.mechanics.sprint_duration_scale;
        }
        let current = if soldier.remote_camera() {
            Control::looking(input.current.yaw, input.current.pitch)
        } else {
            input.current
        };
        let landing = step_player(
            &mut player,
            &mut pose,
            &mut collider,
            &mut sprint,
            &mut mobility,
            &mut inventory,
            current,
            input.previous,
            &battle.tuning,
            time.delta(),
            &slide,
            &player_solids([entity]),
            modifiers,
        );
        if player.height != prior_height {
            commands.entity(entity).insert((
                collider,
                Hitboxes::humanoid(player.height, battle.tuning.radius),
            ));
        }
        if let Some(landing) = landing {
            feedback.land(&landing);
            if landing.damage_percent > 0 {
                let damage = (life.maximum() * landing.damage_percent).div_ceil(100);
                impacts.write(Impact::world(entity, damage));
            }
        }
        if pose.translation.y < -100. {
            impacts.write(Impact::world(entity, life.maximum()));
        }
        let using_device = soldier.remote_camera() || rules.planting_or_defusing(soldier.id);
        soldier.status.ghosted = soldier.loadout.has_perk("ghost")
            && soldier.ghost.active(
                time.delta_secs(),
                pose.translation,
                player.velocity,
                using_device,
            );
    }
}

#[test]
fn ghost_requires_speed_and_displacement_with_four_samples_of_grace() {
    let mut state = Ghost::default();
    for i in 1..=8 {
        assert!(state.active(0.2, Vec3::X * i as f32, Vec3::X * 4., false));
    }
    for _ in 0..3 {
        assert!(state.active(0.2, Vec3::X * 8., Vec3::ZERO, false));
    }
    assert!(!state.active(0.2, Vec3::X * 8., Vec3::ZERO, false));
    assert!(state.active(0.2, Vec3::X * 8., Vec3::ZERO, true));
    for _ in 0..9 {
        state.active(0.2, Vec3::X * 8., Vec3::X * 4., false);
    }
    assert!(!state.active(0.2, Vec3::X * 8., Vec3::X * 4., false));
}

pub(super) fn feedback(
    battle: Res<Battle>,
    time: Res<Time<Fixed>>,
    mut players: Query<(
        &Player,
        &SprintState,
        &Mobility,
        &WeaponInventory,
        &Soldier,
        &Vitality,
        &mut MotionFeedback,
    )>,
) {
    for (player, sprint, mobility, inventory, soldier, life, mut feedback) in &mut players {
        if health(life) != 0
            && let Some(weapon) = inventory.definition(&soldier.weapons)
        {
            feedback.advance(
                player,
                sprint,
                mobility,
                inventory,
                weapon,
                inventory.ads,
                battle.tuning.walk_speed / crate::assets::SOURCE_UNIT_METERS,
                time.delta_secs(),
            );
        }
    }
}

#[test]
fn weapon_motion_scales_between_authored_minimum_and_walk_speed() {
    use super::players::Pawn;
    use crate::assets::SOURCE_UNIT_METERS as UNIT;
    use bevy::ecs::system::RunSystemOnce;

    let battle = Battle {
        tuning: Tuning::default(),
        headless: true,
        tick: 0,
    };
    let walk = battle.tuning.walk_speed;
    let mut pawn = Pawn::new(&battle, 0, "P0".into(), 0, Vec3::ZERO, 0., default(), false);
    for weapon in &mut pawn.soldier.weapons {
        let motion = &mut weapon.mechanics.view_motion;
        *motion = default();
        motion.move_rate = [60.; 2];
        motion.movement[0].minimum_speed = 110.;
        motion.movement[0].offset = [1., 0., 0.];
    }
    let mut world = World::new();
    let mut time = Time::<Fixed>::from_hz(60.);
    time.advance_by(Duration::from_secs_f32(1. / 60.));
    world.insert_resource(time);
    world.insert_resource(battle);
    let id = world.spawn(pawn).id();
    for fraction in [0., 0.5, 1.] {
        let speed = (110. * UNIT).lerp(walk, fraction);
        world.get_mut::<Player>(id).unwrap().velocity = Vec3::NEG_Z * speed;
        world.run_system_once(feedback).unwrap();
        let pose = world
            .get::<MotionFeedback>(id)
            .unwrap()
            .weapon_pose(1., Quat::IDENTITY);
        assert!((pose.translation.length() / UNIT - fraction).abs() < 1e-5);
    }
}
