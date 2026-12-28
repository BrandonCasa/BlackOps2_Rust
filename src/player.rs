use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, SessionEntity},
    input::GameInput,
    life::{PlayerLethalPolicy, Vitality},
};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Component)]
#[require(
    RigidBody::Kinematic,
    CustomPositionIntegration,
    SessionEntity = SessionEntity,
    crate::environment::TerrainMotion,
    crate::movement::MotionFeedback,
    crate::actions::CameraShake,
    crate::player_health::Recovery,
    crate::solo_revive::PerkInventory,
    crate::perk_effects::CherryState,
    crate::mines::MineInventory,
    crate::equipment::TacticalInventory,
    crate::crafting::BuildableInventory,
    crate::panzer::CapturedByPanzer,
)]
pub struct Player {
    pub yaw: f32,
    pub pitch: f32,
    pub velocity: Vec3,
    pub height: f32,
    pub grounded: bool,
    pub crouched: bool,
    pub prone: bool,
    pub eye_height: f32,
}

#[derive(Component)]
pub(crate) struct PreviousEye(pub Vec3);

#[derive(Component)]
pub(crate) struct MovementScale(pub f32);

fn remember_eye(mut players: Query<(&Player, &Transform, &mut PreviousEye)>) {
    for (player, pose, mut previous) in &mut players {
        previous.0 = player.eye(pose);
    }
}

#[derive(Resource, Default)]
pub struct TickActions {
    pub suspended: bool,
    pub sprint: bool,
    pub fire: bool,
    pub secondary_fire: bool,
    pub melee: bool,
    pub reload: bool,
    pub fire_held: bool,
    pub secondary_fire_held: bool,
    pub ads: bool,
    pub cycle_weapon: bool,
    pub weapon_slot: Option<usize>,
}

pub struct PlayerPlugin;
impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (
                crate::session::reset::<TickActions>,
                crate::session::clear::<crate::movement::Landing>,
            ),
        );
        #[cfg(feature = "dev-tools")]
        app.add_message::<crate::movement::Jump>();
        let look_system = look.after(crate::input::collect);
        #[cfg(feature = "dev-tools")]
        let look_system = look_system.run_if(crate::validation::physical_look);
        app.add_plugins(crate::movement::platforms::PlatformPlugin);
        app.init_resource::<TickActions>()
            .add_message::<crate::movement::Landing>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                spawn_player.in_set(crate::session::SessionSetup::Player),
            )
            .add_systems(PreUpdate, look_system)
            .add_systems(
                FixedUpdate,
                remember_eye
                    .before(GameStep::Movement)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                move_player
                    .in_set(GameStep::Movement)
                    .run_if(crate::cheats::walking)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) fn starting_weapons(definition: &GameDefinition) -> crate::weapons::WeaponInventory {
    let mut inventory = crate::weapons::WeaponInventory::default();
    let starter = if definition.map == crate::maps::MapId::Origins {
        "weapon.c96_zm"
    } else {
        "weapon.m1911_zm"
    };
    if let Some(weapon) = definition
        .content
        .weapons
        .iter()
        .find(|w| w.id.0 == starter)
    {
        let _ = inventory.grant(weapon);
        inventory.equip_new(weapon);
    }
    inventory
}

fn spawn_player(
    mut commands: Commands,
    definition: Res<GameDefinition>,
    players: Query<(), With<Player>>,
) {
    if !players.is_empty() {
        return;
    }
    let (spawn, yaw, pitch) = (definition.spawn, definition.yaw, 0.);
    let height = definition.tuning.standing_height;
    let inventory = starting_weapons(&definition);
    let Ok(vitality) = Vitality::human(
        definition.player_health.maximum,
        definition.player_health.maximum,
        1,
        PlayerLethalPolicy::SoloOrLastEligiblePlayer,
    ) else {
        return;
    };
    commands.spawn((
        Player {
            yaw,
            pitch,
            velocity: Vec3::ZERO,
            height,
            grounded: false,
            crouched: false,
            prone: false,
            eye_height: definition.tuning.eye_height,
        },
        player_bounds(definition.tuning.radius, height),
        crate::movement::SprintState::new(definition.tuning.sprint_seconds),
        crate::movement::Mobility::default(),
        vitality,
        inventory,
        crate::equipment::GrenadeInventory::new(
            crate::origins::content::WeaponId("weapon.frag_grenade_zm".into()),
            definition
                .content
                .weapons
                .iter()
                .find(|w| w.id.0 == "weapon.frag_grenade_zm")
                .and_then(|w| w.throwable.as_ref())
                .expect("validated starting grenade"),
        ),
        Transform::from_translation(Vec3::from_array(spawn) + Vec3::Y * (height * 0.5)),
        PreviousEye(Vec3::from_array(spawn) + Vec3::Y * definition.tuning.eye_height),
        Visibility::Inherited,
        Name::new("Player"),
    ));
}

pub fn capsule(radius: f32, height: f32) -> Collider {
    Collider::capsule(radius, height - 2. * radius)
}

pub(crate) fn player_bounds(radius: f32, height: f32) -> Collider {
    Collider::cuboid(radius * 2., height, radius * 2.)
}

impl Player {
    pub(crate) fn eye(&self, pose: &Transform) -> Vec3 {
        pose.translation + Vec3::Y * (self.eye_height - self.height * 0.5)
    }

    pub(crate) fn resize(
        &mut self,
        pose: &mut Transform,
        radius: f32,
        height: f32,
        slide: &MoveAndSlide,
        filter: &SpatialQueryFilter,
    ) -> Option<Collider> {
        if height == self.height {
            return None;
        }
        let shape = player_bounds(radius, height);
        let center = pose.translation + Vec3::Y * ((height - self.height) * 0.5);
        if height > self.height {
            let mut blocked = false;
            slide.intersections(&shape, center, Quat::IDENTITY, 0., filter, |_, point, _| {
                blocked = point.penetration > 0.015;
                !blocked
            });
            if blocked {
                return None;
            }
        }
        pose.translation = center;
        self.height = height;
        Some(shape)
    }
}

pub(crate) fn look(
    mut input: ResMut<GameInput>,
    definition: Option<Res<GameDefinition>>,
    settings: Res<crate::input::ControlSettings>,
    mut players: Query<(&mut Player, &crate::weapons::WeaponInventory)>,
    transition: Query<
        (),
        Or<(
            With<crate::maps::WhosWhoTransition>,
            With<crate::portals::Transit>,
        )>,
    >,
    state: Res<State<GameState>>,
) {
    if **state != GameState::Playing || !transition.is_empty() {
        input.look = Vec2::ZERO;
        return;
    }
    let (Some(definition), Ok((mut player, inventory))) = (definition, players.single_mut()) else {
        return;
    };
    let hip_sensitivity = definition.tuning.mouse_sensitivity * settings.sensitivity;
    let ads_sensitivity = definition.tuning.ads_mouse_sensitivity * settings.ads_sensitivity;
    let sensitivity = hip_sensitivity + (ads_sensitivity - hip_sensitivity) * inventory.ads;
    player.yaw -= input.look.x * sensitivity;
    let vertical = if settings.invert_mouse_y { -1. } else { 1. };
    let limit = 85_f32.to_radians();
    player.pitch = (player.pitch - input.look.y * sensitivity * vertical).clamp(-limit, limit);
    input.look = Vec2::ZERO;
}

pub(crate) fn move_player(
    mut input: ResMut<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    mut controls: ResMut<crate::input::Actions>,
    mut actions: ResMut<TickActions>,
    definition: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    reserved: Query<&crate::actions::HandReservation>,
    movement_locks: Query<
        (),
        Or<(
            With<crate::robots::StompReaction>,
            With<crate::robots::RobotTransit>,
            With<crate::tank::TankRescue>,
            With<crate::maps::WhosWhoTransition>,
            With<crate::maps::Climb>,
        )>,
    >,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &Collider,
        &mut crate::weapons::WeaponInventory,
        &Vitality,
        Option<&crate::perks::PerkDrinking>,
        &crate::solo_revive::PerkInventory,
        &mut crate::movement::SprintState,
        &mut crate::movement::Mobility,
        &crate::equipment::GrenadeInventory,
        &crate::equipment::TacticalInventory,
        &crate::mines::MineInventory,
        &crate::environment::TerrainMotion,
        (
            &crate::panzer::CapturedByPanzer,
            Has<crate::maps::DenizenAttack>,
            Option<&MovementScale>,
            &crate::movement::platforms::PlatformSupport,
        ),
    )>,
    mut commands: Commands,
    slide: MoveAndSlide,
    mut landings: MessageWriter<crate::movement::Landing>,
    #[cfg(feature = "dev-tools")] mut jumps: MessageWriter<crate::movement::Jump>,
    surfaces: Query<&crate::movement::physics::SurfaceFlags>,
    sensors: crate::environment::SceneSensors,
    passengers: Query<Entity, With<crate::maps::OnVehicle>>,
) {
    let prone_edge = std::mem::take(&mut input.prone);
    let (mut jump, fire, melee, reload) = input.take_edges();
    let jump_command = jump || controls.state(crate::input::Action::Jump).held;
    *actions = TickActions {
        fire,
        melee,
        reload,
        fire_held: input.fire_held,
        ads: input.ads,
        cycle_weapon: std::mem::take(&mut input.cycle_weapon),
        weapon_slot: input.weapon_slot.take(),
        ..default()
    };
    let Ok((
        entity,
        mut player,
        mut transform,
        collider,
        mut inventory,
        vitality,
        drinking,
        perks,
        mut sprint,
        mut mobility,
        lethal,
        tactical,
        mines,
        terrain,
        (captured, denizen, scale, platform),
    )) = players.single_mut()
    else {
        return;
    };
    if inventory
        .active()
        .is_some_and(|w| w.left_magazine.is_some())
    {
        let trigger = controls.state(crate::input::Action::Aim);
        actions.secondary_fire = trigger.pressed;
        actions.secondary_fire_held = trigger.held || trigger.pressed;
        actions.ads = false;
    }
    if drinking.is_some() || reserved.contains(entity) {
        *actions = TickActions::default();
    }
    mobility.step_adjustment = 0.;
    let downed = vitality.state() == crate::life::LifeState::Downed;
    if downed {
        actions.melee = false;
        actions.ads = false;
        actions.cycle_weapon = false;
        actions.weapon_slot = None;
    }
    if !matches!(
        vitality.state(),
        crate::life::LifeState::Standing | crate::life::LifeState::Downed
    ) {
        *actions = TickActions::default();
        return;
    }
    if movement_locks.contains(entity)
        || captured.0.is_some()
        || reserved
            .get(entity)
            .is_ok_and(|r| r.action == crate::actions::HandAction::Portal)
    {
        player.velocity = Vec3::ZERO;
        return;
    }
    let mut collider = collider.clone();
    let tuning = &definition.tuning;
    let dt = time.delta_secs();
    let filter = crate::environment::player_solids(std::iter::once(entity).chain(&sensors));
    let m = &tuning.mobility;
    mobility.recovery = (mobility.recovery - dt).max(0.);
    mobility.jump_recovery = (mobility.jump_recovery - dt).max(0.);
    mobility.landing_recovery = (mobility.landing_recovery - dt).max(0.);
    if let Some(age) = mobility.since_dive.as_mut() {
        *age += dt;
    }
    if let Some(dive) = mobility.dive.as_mut() {
        dive.elapsed += dt;
    }
    let finish_dive = if let Some(dive) = mobility.dive.as_mut()
        && let Some(remaining) = dive.slide_remaining.as_mut()
    {
        *remaining = (*remaining - dt).max(0.);
        *remaining == 0. || player.velocity.length_squared() < m.dive_minimum_speed.powi(2)
    } else {
        false
    };
    if finish_dive {
        mobility.dive = None;
        mobility.recovery = m.dive_recovery;
        mobility.since_dive = Some(0.);
        player.velocity = Vec3::ZERO;
    }
    let mut requested = mobility.stance;
    let mut launch_dive = false;
    if downed {
        mobility.dive = None;
        mobility.recovery = 0.;
        mobility.airborne = false;
        requested = crate::movement::Stance::Crouched;
    } else if drinking.is_none() && !reserved.contains(entity) && !mobility.busy() {
        if jump && mobility.stance != crate::movement::Stance::Standing {
            requested = crate::movement::Stance::Standing;
            controls.clear_toggle(crate::input::Action::Crouch);
            input.crouch = false;
            jump = false;
        } else if prone_edge {
            controls.clear_toggle(crate::input::Action::Crouch);
            input.crouch = false;
            requested = if mobility.stance == crate::movement::Stance::Prone {
                crate::movement::Stance::Standing
            } else {
                crate::movement::Stance::Prone
            };
            launch_dive = sprint.sprinting
                && input.sprint
                && input.movement.y > 0.1
                && !input.ads
                && sprint.continuous_seconds() > m.dive_startup
                && player.velocity.xz().length_squared() > m.dive_minimum_speed.powi(2)
                && mobility
                    .since_dive
                    .is_none_or(|age| age > m.dive_exhaustion)
                && player.grounded
                && mobility.stance == crate::movement::Stance::Standing
                && matches!(
                    inventory.action,
                    crate::weapons::WeaponAction::Ready
                        | crate::weapons::WeaponAction::Reloading { .. }
                        | crate::weapons::WeaponAction::ShellReload { .. }
                )
                && !lethal.busy()
                && !tactical.busy()
                && !mines.busy()
                && !input.grenade_held
                && !input.tactical_held
                && !input.mine_held;
        } else if controls.state(crate::input::Action::Sprint).pressed
            && input.movement.y >= 105. / 127.
        {
            requested = crate::movement::Stance::Standing;
            controls.clear_toggle(crate::input::Action::Crouch);
            input.crouch = false;
        } else if input.crouch {
            requested = crate::movement::Stance::Crouched;
        } else if mobility.stance == crate::movement::Stance::Crouched {
            requested = crate::movement::Stance::Standing;
        }
    }
    let staged_stance = match requested {
        crate::movement::Stance::Prone if player.eye_height > tuning.crouch_eye => {
            crate::movement::Stance::Crouched
        }
        crate::movement::Stance::Standing if player.eye_height < tuning.crouch_eye => {
            crate::movement::Stance::Crouched
        }
        stance => stance,
    };
    let desired_height = if drinking.is_some() {
        player.height
    } else if downed {
        definition.solo_revive.downed_height
    } else {
        match staged_stance {
            crate::movement::Stance::Standing => tuning.standing_height,
            crate::movement::Stance::Crouched => tuning.crouch_height,
            crate::movement::Stance::Prone => m.prone_height,
        }
    };
    if let Some(shape) = player.resize(
        &mut transform,
        tuning.radius,
        desired_height,
        &slide,
        &filter,
    ) {
        collider = shape;
        commands.entity(entity).insert(collider.clone());
    }
    let stance_blocked = desired_height != player.height;
    if !stance_blocked {
        mobility.stance = requested;
    }
    player.crouched = player.height < tuning.standing_height || downed;
    player.prone = player.height == m.prone_height && !downed;
    let step_height = if player.prone || downed || mobility.dive.is_some() {
        m.prone_step
    } else {
        tuning.step_height.max(terrain.step_up)
    };
    let deck_solids = (platform.entity.is_some() && !passengers.is_empty()).then(|| {
        let mut solids = filter.clone();
        solids.excluded_entities.extend(&passengers);
        solids
    });
    let floor_filter = deck_solids.as_ref().unwrap_or(&filter);
    // A level player box rides on its uphill corner. As a deck levels out,
    // follow that same surface down even when there is no walking input.
    let riding = player.grounded && platform.entity.is_some();
    let probe = if riding {
        tuning.physics.step_down
    } else {
        tuning.physics.ground_probe
    };
    let ground = slide
        .spatial_query
        .cast_shape(
            &collider,
            transform.translation,
            Quat::IDENTITY,
            Dir3::NEG_Y,
            &ShapeCastConfig::from_max_distance(probe),
            floor_filter,
        )
        .filter(|hit| {
            hit.distance <= tuning.physics.ground_probe || Some(hit.entity) == platform.entity
        });
    if riding
        && let Some(hit) = ground
        && Some(hit.entity) == platform.entity
        && hit.normal1.y >= tuning.physics.ground_normal_min
    {
        transform.translation.y -= (hit.distance - tuning.physics.skin_width).max(0.);
    }
    let support = slide.spatial_query.cast_ray_predicate(
        transform.translation - Vec3::Y * (player.height * 0.5 - tuning.physics.skin_width),
        Dir3::NEG_Y,
        tuning.physics.ground_probe + tuning.physics.skin_width,
        false,
        floor_filter,
        &|entity| !crate::movement::physics::is_robot_foot(&slide, entity),
    );
    let ground_normal = ground
        .and_then(|hit| {
            crate::movement::physics::walkable_surface(
                &slide,
                hit.entity,
                hit.point1,
                hit.normal1,
                floor_filter,
                &tuning.physics,
            )
        })
        .filter(|(_, height)| {
            height - (transform.translation.y - player.height * 0.5)
                <= step_height + tuning.physics.skin_width
        })
        .map(|(normal, _)| normal)
        .or_else(|| {
            support
                .filter(|hit| hit.normal.y >= tuning.physics.ground_normal_min)
                .map(|hit| hit.normal)
        });
    // Floor resolution can leave a small upward velocity on impact.
    player.grounded = ground_normal.is_some() && (player.velocity.y <= 1e-3 || !mobility.airborne);
    let mut surface_flags = support
        .map(|hit| hit.entity)
        .or_else(|| ground.map(|hit| hit.entity))
        .and_then(|entity| surfaces.get(entity).ok())
        .map_or(0, |surface| surface.0);
    if terrain.cushioned {
        surface_flags |= 1;
    }
    let slick = terrain.slick || surface_flags & 2 != 0;
    let feet = transform.translation - Vec3::Y * player.height * 0.5;
    if mobility.airborne && player.grounded && !launch_dive {
        let height = (mobility.peak - feet.y).max(0.);
        let impact_height = (mobility.fall_velocity.powi(2) / (2. * tuning.gravity)
            + mobility.fall_origin
            - feet.y)
            .max(0.);
        let diving = mobility.dive.is_some();
        let protected = definition
            .content
            .perks
            .iter()
            .any(|perk| perk.fall_protection && perks.owned.contains(&perk.id));
        let mut percent = crate::movement::physics::fall_percent(
            impact_height,
            diving,
            protected,
            surface_flags,
            m,
        );
        // Broken concrete can stick up through the mattress. On a hard
        // landing also check the cushion within one step of the footprint.
        if percent > 0
            && definition.map == crate::maps::MapId::DieRise
            && slide
                .spatial_query
                .cast_shape_predicate(
                    &collider,
                    transform.translation,
                    Quat::IDENTITY,
                    Dir3::NEG_Y,
                    &ShapeCastConfig::from_max_distance(tuning.step_height),
                    floor_filter,
                    &|e| surfaces.get(e).is_ok_and(|f| f.0 & 1 != 0),
                )
                .is_some_and(|hit| hit.normal1.y >= tuning.physics.ground_normal_min)
        {
            percent = 0;
        }
        landings.write(crate::movement::Landing {
            owner: entity,
            position: feet,
            height,
            impact_height,
            speed: mobility.fall_speed,
            diving,
            damage_percent: percent,
        });
        let (impact_scale, recovery) =
            crate::movement::physics::landing_response(impact_height, percent, slick);
        player.velocity *= impact_scale;
        mobility.landing_recovery = recovery;
        mobility.airborne = false;
        if diving {
            mobility.dive.as_mut().unwrap().slide_remaining = Some(m.dive_slide);
        }
    }
    if launch_dive {
        crate::audio::emit(
            &mut commands,
            "fly_dtp_launch_plr",
            crate::audio::SoundSource::attached(entity),
        );
        mobility.dive = Some(crate::movement::Dive {
            launch_height: feet.y,
            elapsed: 0.,
            slide_remaining: None,
        });
        mobility.airborne = true;
        mobility.peak = feet.y;
        mobility.fall_speed = 0.;
    }
    if mobility.busy() {
        *actions = TickActions {
            suspended: true,
            ..default()
        };
        input.use_held = false;
        input.grenade_held = false;
        input.mine_held = false;
        input.tactical_held = false;
        input.buildable = false;
        input.drone = false;
        input.staff_secondary = false;
    }
    let target_eye = if downed {
        definition.solo_revive.downed_eye
    } else if stance_blocked {
        if player.prone {
            m.prone_eye
        } else {
            tuning.crouch_eye
        }
    } else if mobility.stance == crate::movement::Stance::Prone {
        m.prone_eye
    } else if mobility.stance == crate::movement::Stance::Crouched {
        tuning.crouch_eye
    } else {
        tuning.eye_height
    };
    player.eye_height = mobility.stance_eye.update(
        player.eye_height,
        target_eye,
        tuning.eye_height,
        tuning.crouch_eye,
        m.prone_eye,
        dt,
        &m.stance,
    );
    let (duration_scale, speed_scale) = definition
        .content
        .perks
        .iter()
        .filter(|p| perks.owned.contains(&p.id))
        .filter_map(|p| p.sprint.as_ref())
        .fold((1_f32, 1_f32), |(duration, speed), p| {
            (duration.max(p.duration_scale), speed.max(p.speed_scale))
        });
    let eligible = !downed
        && !player.crouched
        && !mobility.busy()
        && drinking.is_none()
        && !input.ads
        && inventory.ads < 0.05
        && matches!(
            inventory.action,
            crate::weapons::WeaponAction::Ready
                | crate::weapons::WeaponAction::Reloading { .. }
                | crate::weapons::WeaponAction::ShellReload { .. }
        )
        && !matches!(
            inventory.signal,
            crate::weapons::WeaponSignal::Fire
                | crate::weapons::WeaponSignal::Rechamber
                | crate::weapons::WeaponSignal::DryFire
        )
        && !actions.fire
        && !actions.fire_held
        && !actions.secondary_fire
        && !actions.secondary_fire_held
        && !actions.melee
        && !actions.reload
        && input.movement.y >= 105. / 127.;
    let was_sprinting = sprint.sprinting;
    if !was_sprinting
        && !eligible
        && settings.sprint_mode == crate::input::PressMode::Toggle
        && !controls.state(crate::input::Action::Sprint).held
    {
        controls.clear_toggle(crate::input::Action::Sprint);
        input.sprint = false;
    }
    let weapon_sprint_scale = inventory
        .definition(&definition.content.weapons)
        .map_or(1., |weapon| weapon.mechanics.sprint_duration_scale);
    sprint.update(
        dt,
        input.sprint,
        eligible,
        jump_command,
        tuning.sprint_seconds * duration_scale * weapon_sprint_scale,
        tuning.sprint_minimum,
        tuning.sprint_recovery_rate,
        tuning.sprint_recovery_delay,
        settings.sprint_mode == crate::input::PressMode::Hold,
    );
    if was_sprinting && !sprint.sprinting && settings.sprint_mode == crate::input::PressMode::Toggle
    {
        controls.clear_toggle(crate::input::Action::Sprint);
        input.sprint = false;
    }
    actions.sprint = sprint.sprinting;
    let movement_scale = terrain.scale
        * if denizen { 0.5 } else { 1. }
        * scale.map_or(1., |scale| scale.0)
        * inventory
            .definition(&definition.content.weapons)
            .map_or(1., |weapon| {
                weapon.mechanics.movement[0]
                    + (weapon.mechanics.movement[1] - weapon.mechanics.movement[0]) * inventory.ads
            });
    let speed = if downed {
        definition.solo_revive.downed_speed
    } else if let Some(scale) = mobility.stance_eye.speed_scale(
        m.prone_speed / tuning.walk_speed,
        tuning.crouch_speed / tuning.walk_speed,
        &m.stance,
    ) {
        tuning.walk_speed * scale
    } else if player.prone {
        m.prone_speed
    } else if player.crouched {
        tuning.crouch_speed
    } else if sprint.sprinting {
        tuning.sprint_speed * speed_scale
    } else {
        tuning.walk_speed * speed_scale
    } * movement_scale;
    let jump_started = jump
        && player.grounded
        && !downed
        && !player.prone
        && !mobility.busy()
        && mobility.jump_recovery == 0.
        && !slick
        && drinking.is_none();
    if jump_started {
        commands.write_message(crate::environment::Footstep {
            owner: entity,
            position: feet,
        });
        sprint.on_takeoff();
        inventory.jump_spread();
        #[cfg(feature = "dev-tools")]
        jumps.write(crate::movement::Jump {
            owner: entity,
            position: feet,
            velocity: player.velocity.with_y(tuning.jump_speed),
        });
    }
    advance_motion(
        &mut player,
        &mut transform,
        &collider,
        &mut mobility,
        tuning,
        &slide,
        &filter,
        deck_solids.as_ref(),
        MotionStep {
            delta: time.delta(),
            direction: input.movement,
            speed,
            speed_scale,
            sprinting: sprint.sprinting,
            ads: input.ads || inventory.ads > 0.,
            downed,
            launch_dive,
            jump_started,
            slick,
            step_height,
            ground_normal,
        },
    );

    if transform.translation.y < -100. {
        transform.translation =
            Vec3::from_array(definition.spawn) + Vec3::Y * (player.height * 0.5);
        player.velocity = Vec3::ZERO;
        mobility.airborne = false;
        mobility.dive = None;
    }
}

pub(crate) struct MotionStep {
    pub delta: std::time::Duration,
    pub direction: Vec2,
    pub speed: f32,
    pub speed_scale: f32,
    pub sprinting: bool,
    pub ads: bool,
    pub downed: bool,
    pub launch_dive: bool,
    pub jump_started: bool,
    pub slick: bool,
    pub step_height: f32,
    pub ground_normal: Option<Vec3>,
}

/// Integrate the same controller for local players, network participants and bots.
/// The caller resolves stance, perk modifiers, jump eligibility and moving platforms.
pub(crate) fn advance_motion(
    player: &mut Player,
    transform: &mut Transform,
    collider: &Collider,
    mobility: &mut crate::movement::Mobility,
    tuning: &crate::assets::Tuning,
    slide: &MoveAndSlide,
    filter: &SpatialQueryFilter,
    push_filter: Option<&SpatialQueryFilter>,
    step: MotionStep,
) {
    let MotionStep {
        delta,
        direction,
        speed,
        speed_scale,
        sprinting,
        ads,
        downed,
        launch_dive,
        jump_started,
        slick,
        step_height,
        ground_normal,
    } = step;
    let dt = delta.as_secs_f32();
    let m = &tuning.mobility;
    let feet = transform.translation - Vec3::Y * player.height * 0.5;
    let motion_grounded = player.grounded && !launch_dive && !jump_started;
    let desired = tuning.physics.wish_velocity(
        direction,
        player.yaw,
        if motion_grounded || downed {
            speed
        } else {
            tuning.walk_speed * speed_scale * if player.prone || ads { 0.4 } else { 1. }
        },
        sprinting && motion_grounded,
        motion_grounded,
    );
    if launch_dive {
        player.velocity.y =
            (2. * m.dive_jump_height * tuning.gravity).sqrt() * m.dive_launch_multiplier;
    } else if let Some(dive) = mobility.dive
        && feet.y >= dive.launch_height + m.dive_jump_height
    {
        player.velocity.y = if dive.slide_remaining.is_none() && dive.elapsed < m.dive_apex_seconds
        {
            0.
        } else {
            player.velocity.y.min(0.)
        };
    } else if jump_started {
        player.velocity.y = tuning.jump_speed;
        mobility.jump_recovery = m.jump_recovery;
    }
    if let Some(dive) = mobility.dive {
        let dive_grounded = motion_grounded;
        let friction_speed = if dive_grounded {
            player.velocity.xz().length()
        } else {
            player.velocity.length()
        };
        if friction_speed < 0.0254 {
            player.velocity = Vec3::ZERO;
        } else if dive_grounded && let Some(remaining) = dive.slide_remaining {
            let fraction = 1. - remaining / m.dive_slide;
            let retained = (friction_speed
                - friction_speed.max(tuning.physics.stop_speed)
                    * if slick { 1.5 } else { tuning.physics.friction }
                    * fraction
                    * dt)
                .max(0.)
                / friction_speed;
            player.velocity *= retained;
        }
        let wish = tuning.physics.wish_velocity(
            direction,
            player.yaw,
            tuning.walk_speed * speed_scale * 0.4,
            false,
            false,
        );
        let direction = wish.normalize_or_zero();
        let wish_speed = wish.length();
        let add = wish_speed - player.velocity.dot(direction);
        if add > 0. {
            let acceleration = tuning.physics.air_acceleration;
            player.velocity +=
                direction * add.min(dt * acceleration * wish_speed.max(tuning.physics.stop_speed));
        }
    } else {
        let desired = if mobility.recovery > 0. {
            Vec3::ZERO
        } else {
            desired
        };
        player.velocity = tuning.physics.velocity(
            player.velocity,
            desired,
            ground_normal.filter(|_| motion_grounded),
            player.prone || downed,
            player.crouched,
            slick,
            mobility.landing_recovery > 0.,
            dt,
        );
    }
    if motion_grounded && let Some(normal) = ground_normal {
        if mobility.dive.is_some() {
            let normal_speed = player.velocity.dot(normal);
            player.velocity -= normal * (normal_speed - normal_speed.abs() * 0.001);
        } else {
            player.velocity = crate::movement::physics::ground_velocity(player.velocity, normal);
        }
    }
    if launch_dive || jump_started {
        player.grounded = false;
    }
    let gravity_step = if !player.grounded || mobility.dive.is_some() || slick {
        tuning.gravity * dt
    } else {
        0.
    };
    mobility.fall_origin = feet.y;
    mobility.fall_velocity = player.velocity.y;
    let move_velocity = player.velocity - Vec3::Y * gravity_step * 0.5;
    if !player.grounded {
        if !mobility.airborne {
            mobility.airborne = true;
            mobility.peak = feet.y;
            mobility.fall_speed = 0.;
        }
        mobility.peak = mobility.peak.max(feet.y);
        mobility.fall_speed = mobility.fall_speed.max(gravity_step - player.velocity.y);
    }
    let motion = crate::movement::physics::move_and_slide(
        slide,
        &slide.spatial_query,
        MotionShape {
            collider,
            radius: tuning.radius,
            step_height,
            grounded: player.grounded,
        },
        transform.translation,
        move_velocity,
        delta,
        filter,
        push_filter,
        &tuning.physics,
    );
    let result = motion.slide;
    let step_scale = if player.grounded {
        mobility.step_adjustment = motion.step_adjustment;
        tuning.physics.step_scale(
            motion.step_adjustment,
            result.position.y - transform.translation.y,
            step_height,
        )
    } else {
        1.
    };
    transform.translation = result.position;
    player.velocity = result.projected_velocity;
    if (player.velocity.y - move_velocity.y).abs() < 0.00001 {
        player.velocity.y -= gravity_step * 0.5;
    }
    player.velocity *= step_scale;
}

pub struct MotionShape<'a> {
    pub collider: &'a Collider,
    pub radius: f32,
    pub step_height: f32,
    pub grounded: bool,
}
pub fn slide_character(
    slide: &MoveAndSlide,
    query: &SpatialQuery,
    motor: MotionShape<'_>,
    start: Vec3,
    velocity: Vec3,
    delta: std::time::Duration,
    filter: &SpatialQueryFilter,
) -> MoveAndSlideOutput {
    crate::movement::physics::move_and_slide(
        slide,
        query,
        motor,
        start,
        velocity,
        delta,
        filter,
        None,
        &default(),
    )
    .slide
}

#[test]
fn origins_walk_jump_and_landing_use_fixed_step_gravity() {
    use bevy::ecs::system::RunSystemOnce;
    use std::{path::Path, time::Duration};

    #[derive(serde::Deserialize)]
    struct Weapons {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let mut game: GameDefinition = crate::origins::read(Path::new("gameplay/origins/game.json"));
    let source: Weapons = crate::origins::read(Path::new("gameplay/origins/weapons.json"));
    game.content.weapons = source
        .weapons
        .into_iter()
        .filter(|w| w.id.0 == "weapon.frag_grenade_zm")
        .collect();
    let tuning = game.tuning.clone();
    game.spawn = [0., tuning.physics.skin_width, 0.];
    game.yaw = 0.;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::new(PostUpdate),
    ))
    .register_required_components::<Player, crate::movement::platforms::PlatformSupport>()
    .insert_resource(game)
    .insert_resource(Time::<Fixed>::from_hz(60.))
    .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f64(1. / 60.),
    ))
    .init_resource::<GameInput>()
    .init_resource::<TickActions>()
    .init_resource::<crate::input::ControlSettings>()
    .init_resource::<crate::input::Actions>()
    .add_message::<crate::environment::Footstep>()
    .add_message::<crate::movement::Landing>()
    .add_systems(FixedUpdate, move_player);
    #[cfg(feature = "dev-tools")]
    app.add_message::<crate::movement::Jump>();
    app.finish();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(40., 1., 40.),
        Transform::from_xyz(0., -0.5, 0.),
    ));
    app.world_mut().run_system_once(spawn_player).unwrap();
    let id = app
        .world_mut()
        .query_filtered::<Entity, With<Player>>()
        .single(app.world())
        .unwrap();
    app.world_mut().resource_mut::<GameInput>().movement = Vec2::Y;
    for _ in 0..60 {
        app.update();
    }
    let player = app.world().get::<Player>(id).unwrap();
    let ground = app.world().get::<Transform>(id).unwrap().translation;
    assert!(player.grounded);
    assert!((player.velocity.z + tuning.walk_speed).abs() < 0.001);
    assert!((-5.0..-4.0).contains(&ground.z));
    app.world_mut().resource_mut::<GameInput>().jump = true;
    app.update();
    let player = app.world().get::<Player>(id).unwrap();
    let airborne = app.world().get::<Transform>(id).unwrap().translation;
    assert!(!player.grounded);
    assert!((player.velocity.y - (tuning.jump_speed - tuning.gravity / 60.)).abs() < 0.001);
    let step = (tuning.jump_speed - tuning.gravity / 120.) / 60.;
    assert!((airborne.y - ground.y - step).abs() < 0.001);
    for _ in 0..45 {
        app.update();
    }
    assert!(app.world().get::<Player>(id).unwrap().grounded);
    assert!((app.world().get::<Transform>(id).unwrap().translation.y - ground.y).abs() < 0.01);
}
