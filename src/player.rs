use crate::{
    GameState,
    assets::GameDefinition,
    equipment::{GrenadeInventory, TacticalInventory},
    gameplay::{GameStep, SessionEntity},
    input::{Action, Actions, ControlSettings, GameInput, PressMode},
    life::{LifeState, PlayerLethalPolicy, Vitality},
    movement::{
        Dive, Landing, Mobility, SprintState, Stance::*, physics, platforms::PlatformPlugin,
    },
    session,
    weapons::{WeaponAction, WeaponInventory, WeaponSignal},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::mem::take;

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
    TacticalInventory,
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

#[derive(Default, Resource)]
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
            session::SessionTeardown,
            (session::reset::<TickActions>, session::clear::<Landing>),
        );
        let aim = look.after(crate::input::collect);
        #[cfg(feature = "dev-tools")]
        let aim = {
            app.add_message::<crate::movement::Jump>();
            aim.run_if(crate::validation::physical_look)
        };
        app.add_plugins(PlatformPlugin)
            .init_resource::<TickActions>()
            .add_message::<Landing>();
        app.add_systems(
            OnEnter(GameState::StartingSession),
            spawn_player.in_set(session::SessionSetup::Player),
        );
        app.add_systems(PreUpdate, aim);
        app.add_systems(
            FixedUpdate,
            (
                snapshot.before(GameStep::Movement),
                move_player
                    .in_set(GameStep::Movement)
                    .run_if(crate::cheats::walking),
            )
                .run_if(in_state(GameState::Playing)),
        );
    }
}

fn snapshot(mut q: Query<(&Player, &Transform, &mut PreviousEye)>) {
    for (p, t, mut old) in &mut q {
        old.0 = p.eye(t)
    }
}

pub(crate) fn starting_weapons(definition: &GameDefinition) -> WeaponInventory {
    let id = match definition.map {
        crate::maps::MapId::Origins => "weapon.c96_zm",
        _ => "weapon.m1911_zm",
    };
    let mut gear = WeaponInventory::default();
    for w in &definition.content.weapons {
        if w.id.0 == id {
            let _ = gear.grant(w);
            gear.equip_new(w);
            break;
        }
    }
    gear
}

fn spawn_player(mut cmd: Commands, def: Res<GameDefinition>, existing: Query<(), With<Player>>) {
    if !existing.is_empty() {
        return;
    }
    let max = def.player_health.maximum;
    let Ok(life) = Vitality::human(max, max, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer)
    else {
        return;
    };
    let t = &def.tuning;
    let height = t.standing_height;
    let feet = Vec3::from_array(def.spawn);
    let p = Player {
        height,
        yaw: def.yaw,
        eye_height: t.eye_height,
        grounded: false,
        velocity: Vec3::ZERO,
        crouched: false,
        prone: false,
        pitch: 0.,
    };
    let frag = "weapon.frag_grenade_zm";
    let info = def
        .content
        .weapons
        .iter()
        .find(|item| item.id.0 == frag)
        .and_then(|item| item.throwable.as_ref())
        .expect("validated starting grenade");
    let grenades = GrenadeInventory::new(crate::origins::content::WeaponId(frag.into()), info);
    cmd.spawn((
        p,
        player_bounds(t.radius, height),
        SprintState::new(t.sprint_seconds),
        Mobility::default(),
        life,
        starting_weapons(&def),
        grenades,
        Transform::from_translation(feet + Vec3::Y * (height * 0.5)),
        PreviousEye(feet + Vec3::Y * t.eye_height),
        Visibility::Inherited,
        Name::new("Player"),
    ));
}

pub fn capsule(radius: f32, height: f32) -> Collider {
    Collider::capsule(radius, height - radius * 2.)
}

pub(crate) fn player_bounds(radius: f32, height: f32) -> Collider {
    let width = 2. * radius;
    Collider::cuboid(width, height, width)
}

impl Player {
    pub(crate) fn eye(&self, pose: &Transform) -> Vec3 {
        pose.translation + Vec3::Y * (self.eye_height - 0.5 * self.height)
    }
    pub(crate) fn resize(
        &mut self,
        pose: &mut Transform,
        radius: f32,
        height: f32,
        slide: &MoveAndSlide,
        filter: &SpatialQueryFilter,
    ) -> Option<Collider> {
        let rise = (height - self.height) * 0.5;
        if rise == 0. {
            return None;
        }
        let at = pose.translation + Vec3::Y * rise;
        let bounds = player_bounds(radius, height);
        if rise > 0. {
            let mut clear = true;
            slide.intersections(&bounds, at, Quat::IDENTITY, 0., filter, |_, c, _| {
                clear = !(c.penetration > 0.015);
                clear
            });
            if !clear {
                return None;
            }
        }
        self.height = height;
        pose.translation = at;
        Some(bounds)
    }
}

pub(crate) fn look(
    mut input: ResMut<GameInput>,
    definition: Option<Res<GameDefinition>>,
    settings: Res<ControlSettings>,
    mut players: Query<(&mut Player, &WeaponInventory)>,
    transition: Query<(), With<crate::maps::WhosWhoTransition>>,
    state: Res<State<GameState>>,
) {
    if !transition.is_empty() || **state != GameState::Playing {
        input.look = Vec2::ZERO;
        return;
    }
    let Some(def) = definition else { return };
    let Ok((mut p, gear)) = players.single_mut() else {
        return;
    };
    let d = take(&mut input.look);
    let base = def.tuning.mouse_sensitivity * settings.sensitivity;
    let zoom = def.tuning.ads_mouse_sensitivity * settings.ads_sensitivity;
    let delta = d * (base + (zoom - base) * gear.ads);
    let max = 85f32.to_radians();
    p.yaw -= delta.x;
    p.pitch = (p.pitch
        + if settings.invert_mouse_y {
            delta.y
        } else {
            -delta.y
        })
    .clamp(-max, max)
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
    let cfg = physics::PhysicsTuning::default();
    physics::move_and_slide(slide, query, motor, start, velocity, delta, filter, &cfg).slide
}

fn advance_timers(m: &mut Mobility, p: &mut Player, def: &GameDefinition, dt: f32) {
    let cfg = &def.tuning.mobility;
    for t in [
        &mut m.recovery,
        &mut m.jump_recovery,
        &mut m.landing_recovery,
    ] {
        *t = (*t - dt).max(0.)
    }
    if let Some(age) = &mut m.since_dive {
        *age += dt
    }
    let Some(d) = &mut m.dive else { return };
    d.elapsed += dt;
    let Some(left) = &mut d.slide_remaining else {
        return;
    };
    *left = (*left - dt).max(0.);
    if *left == 0. || p.velocity.length_squared() < cfg.dive_minimum_speed.powi(2) {
        m.recovery = cfg.dive_recovery;
        m.since_dive = Some(0.);
        m.dive = None;
        p.velocity = Vec3::ZERO
    }
}

pub(crate) fn move_player(
    mut input: ResMut<GameInput>,
    settings: Res<ControlSettings>,
    mut controls: ResMut<Actions>,
    mut actions: ResMut<TickActions>,
    definition: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    reserved: Query<&crate::actions::HandReservation>,
    robot_locks: Query<
        (),
        Or<(
            With<crate::robots::StompReaction>,
            With<crate::robots::RobotTransit>,
            With<crate::tank::TankRescue>,
            With<crate::maps::WhosWhoTransition>,
        )>,
    >,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &Collider,
        &mut WeaponInventory,
        &Vitality,
        Option<&crate::perks::PerkDrinking>,
        &crate::solo_revive::PerkInventory,
        &mut SprintState,
        &mut Mobility,
        &GrenadeInventory,
        &TacticalInventory,
        &crate::mines::MineInventory,
        &crate::environment::TerrainMotion,
        (
            &crate::panzer::CapturedByPanzer,
            Has<crate::maps::DenizenAttack>,
            Option<&MovementScale>,
        ),
    )>,
    mut commands: Commands,
    slide: MoveAndSlide,
    mut landings: MessageWriter<Landing>,
    #[cfg(feature = "dev-tools")] mut jumps: MessageWriter<crate::movement::Jump>,
    surfaces: Query<&physics::SurfaceFlags>,
    sensors: crate::environment::SceneSensors,
) {
    let prone = take(&mut input.prone);
    let (mut jump, fire, melee, reload) = input.take_edges();
    let jumping = jump || controls.state(Action::Jump).held;
    *actions = TickActions {
        fire,
        melee,
        reload,
        ads: input.ads,
        fire_held: input.fire_held,
        weapon_slot: input.weapon_slot.take(),
        cycle_weapon: take(&mut input.cycle_weapon),
        ..default()
    };
    let Ok((
        id,
        mut p,
        mut pose,
        original,
        mut gear,
        hp,
        drink,
        perks,
        mut run,
        mut m,
        grenades,
        tactical,
        mines,
        terrain,
        (capture, denizen, modifier),
    )) = players.single_mut()
    else {
        return;
    };
    let hand = reserved.get(id).ok();
    let occupied = drink.is_some() || hand.is_some();
    if occupied {
        *actions = default()
    } else if gear.active().is_some_and(|x| x.left_magazine.is_some()) {
        let aim = controls.state(Action::Aim);
        actions.ads = false;
        actions.secondary_fire = aim.pressed;
        actions.secondary_fire_held = aim.pressed || aim.held
    }
    m.step_adjustment = 0.;
    let down = match hp.state() {
        LifeState::Standing => false,
        LifeState::Downed => {
            actions.weapon_slot = None;
            actions.ads = false;
            actions.melee = false;
            actions.cycle_weapon = false;
            true
        }
        _ => {
            *actions = default();
            return;
        }
    };
    if capture.0.is_some()
        || robot_locks.contains(id)
        || hand.is_some_and(|r| r.action == crate::actions::HandAction::Portal)
    {
        p.velocity = Vec3::ZERO;
        return;
    }
    let dt = time.delta_secs();
    let t = &definition.tuning;
    let cfg = &t.mobility;
    let phys = &t.physics;
    let solo = &definition.solo_revive;
    let filter = crate::environment::player_solids(std::iter::once(id).chain(&sensors));
    advance_timers(&mut m, &mut p, &definition, dt);
    let mobile = matches!(
        gear.action,
        WeaponAction::Ready | WeaponAction::Reloading { .. } | WeaponAction::ShellReload { .. }
    );
    let forward = input.movement.y >= 105. / 127.;
    let mut launch = false;
    let mut stance = m.stance;
    if down {
        m.dive = None;
        m.airborne = false;
        m.recovery = 0.;
        stance = Crouched;
    } else if !occupied && !m.busy() {
        let stand = jump && stance != Standing;
        if stand || prone || controls.state(Action::Sprint).pressed && forward {
            controls.clear_toggle(Action::Crouch);
            input.crouch = false;
            if stand {
                jump = false;
                stance = Standing
            } else if prone {
                let hands_free = !(grenades.busy()
                    || tactical.busy()
                    || mines.busy()
                    || input.grenade_held
                    || input.mine_held
                    || input.tactical_held);
                launch = stance == Standing
                    && p.grounded
                    && mobile
                    && hands_free
                    && run.sprinting
                    && input.sprint
                    && input.movement.y > 0.1
                    && !input.ads
                    && run.continuous_seconds() > cfg.dive_startup
                    && p.velocity.xz().length_squared() > cfg.dive_minimum_speed.powi(2)
                    && m.since_dive.is_none_or(|a| a > cfg.dive_exhaustion);
                stance = if stance == Prone { Standing } else { Prone }
            } else {
                stance = Standing
            }
        } else if input.crouch {
            stance = Crouched
        } else if stance == Crouched {
            stance = Standing
        }
    }
    let height = match stance {
        _ if drink.is_some() => p.height,
        _ if down => solo.downed_height,
        Standing if p.eye_height >= t.crouch_eye => t.standing_height,
        Prone if p.eye_height <= t.crouch_eye => cfg.prone_height,
        _ => t.crouch_height,
    };
    let replacement = p.resize(&mut pose, t.radius, height, &slide, &filter);
    if let Some(shape) = &replacement {
        commands.entity(id).insert(shape.clone());
    }
    let collider = replacement.as_ref().unwrap_or(original);
    let blocked = p.height != height;
    if !blocked {
        m.stance = stance
    }
    p.crouched = down || p.height < t.standing_height;
    p.prone = !down && p.height == cfg.prone_height;
    let step_height = if down || p.prone || m.dive.is_some() {
        cfg.prone_step
    } else {
        t.step_height
    };
    let feet = pose.translation - Vec3::Y * (0.5 * p.height);
    let query = &slide.spatial_query;
    let base = query.cast_shape(
        collider,
        pose.translation,
        Quat::IDENTITY,
        Dir3::NEG_Y,
        &ShapeCastConfig::from_max_distance(phys.ground_probe),
        &filter,
    );
    let ray = query.cast_ray_predicate(
        pose.translation - Vec3::Y * (p.height * 0.5 - phys.skin_width),
        Dir3::NEG_Y,
        phys.ground_probe + phys.skin_width,
        false,
        &filter,
        &|e| !physics::is_robot_foot(&slide, e),
    );
    let normal = base
        .and_then(|h| {
            physics::walkable_surface(&slide, h.entity, h.point1, h.normal1, &filter, phys)
        })
        .and_then(|(n, y)| (y - feet.y <= step_height + phys.skin_width).then_some(n))
        .or_else(|| ray.and_then(|h| (h.normal.y >= phys.ground_normal_min).then_some(h.normal)));
    let flags = ray
        .map(|h| h.entity)
        .or_else(|| base.map(|h| h.entity))
        .and_then(|e| surfaces.get(e).ok())
        .map_or(0, |f| f.0);
    let slick = flags & 2 != 0 || terrain.slick;
    p.grounded = normal.is_some() && (!m.airborne || p.velocity.y <= 0.001);
    if launch {
        crate::audio::emit(
            &mut commands,
            "fly_dtp_launch_plr",
            crate::audio::SoundSource::attached(id),
        );
        m.dive = Some(Dive {
            elapsed: 0.,
            slide_remaining: None,
            launch_height: feet.y,
        });
        m.airborne = true;
        m.peak = feet.y;
        m.fall_speed = 0.;
    } else if m.airborne && p.grounded {
        let impact_height =
            (m.fall_velocity.powi(2) / (2. * t.gravity) + m.fall_origin - feet.y).max(0.);
        let diving = m.dive.is_some();
        let protected = definition
            .content
            .perks
            .iter()
            .any(|x| x.fall_protection && perks.owned.contains(&x.id));
        let damage_percent = physics::fall_percent(impact_height, diving, protected, flags, cfg);
        landings.write(Landing {
            position: feet,
            owner: id,
            speed: m.fall_speed,
            height: (m.peak - feet.y).max(0.),
            impact_height,
            diving,
            damage_percent,
        });
        let (factor, delay) = physics::landing_response(impact_height, damage_percent, slick);
        p.velocity *= factor;
        m.landing_recovery = delay;
        m.airborne = false;
        if let Some(d) = &mut m.dive {
            d.slide_remaining = Some(cfg.dive_slide)
        }
    }
    if m.busy() {
        *actions = TickActions {
            suspended: true,
            ..default()
        };
        input.use_held = false;
        input.mine_held = false;
        input.tactical_held = false;
        input.grenade_held = false;
        input.drone = false;
        input.buildable = false;
        input.staff_secondary = false;
    }
    let target = match m.stance {
        _ if down => solo.downed_eye,
        _ if blocked && p.prone => cfg.prone_eye,
        _ if blocked => t.crouch_eye,
        Prone => cfg.prone_eye,
        Crouched => t.crouch_eye,
        Standing => t.eye_height,
    };
    p.eye_height = m.stance_eye.update(
        p.eye_height,
        target,
        t.eye_height,
        t.crouch_eye,
        cfg.prone_eye,
        dt,
        &cfg.stance,
    );
    let mut boost = 1f32;
    let mut endurance = 1f32;
    for perk in &definition.content.perks {
        if let Some(s) = &perk.sprint
            && perks.owned.contains(&perk.id)
        {
            boost = boost.max(s.speed_scale);
            endurance = endurance.max(s.duration_scale)
        }
    }
    let firing = actions.fire
        || actions.fire_held
        || actions.secondary_fire
        || actions.secondary_fire_held
        || matches!(
            gear.signal,
            WeaponSignal::Fire | WeaponSignal::Rechamber | WeaponSignal::DryFire
        );
    let allowed = forward
        && mobile
        && gear.ads < 0.05
        && drink.is_none()
        && !(down
            || p.crouched
            || m.busy()
            || input.ads
            || firing
            || actions.melee
            || actions.reload);
    let toggle = settings.sprint_mode == PressMode::Toggle;
    let was = run.sprinting;
    let clear = |controls: &mut Actions, input: &mut GameInput| {
        controls.clear_toggle(Action::Sprint);
        input.sprint = false
    };
    if toggle && !was && !allowed && !controls.state(Action::Sprint).held {
        clear(&mut controls, &mut input)
    }
    let (duration, weight) = gear
        .definition(&definition.content.weapons)
        .map_or((1., 1.), |w| {
            let v = w.mechanics.movement;
            (
                w.mechanics.sprint_duration_scale,
                v[0] + (v[1] - v[0]) * gear.ads,
            )
        });
    run.update(
        dt,
        input.sprint,
        allowed,
        jumping,
        t.sprint_seconds * endurance * duration,
        t.sprint_minimum,
        t.sprint_recovery_rate,
        t.sprint_recovery_delay,
        !toggle,
    );
    actions.sprint = run.sprinting;
    if toggle && was && !actions.sprint {
        clear(&mut controls, &mut input)
    }
    let walking = t.walk_speed * boost;
    let scale =
        terrain.scale * if denizen { 0.5 } else { 1. } * modifier.map_or(1., |s| s.0) * weight;
    let takeoff = jump
        && p.grounded
        && m.jump_recovery == 0.
        && drink.is_none()
        && !(down || p.prone || m.busy() || slick);
    let grounded = p.grounded && !launch && !takeoff;
    if launch {
        p.velocity.y = (2. * cfg.dive_jump_height * t.gravity).sqrt() * cfg.dive_launch_multiplier
    } else if let Some(d) = m.dive
        && feet.y >= d.launch_height + cfg.dive_jump_height
    {
        p.velocity.y = if d.slide_remaining.is_none() && d.elapsed < cfg.dive_apex_seconds {
            0.
        } else {
            p.velocity.y.min(0.)
        }
    } else if takeoff {
        commands.write_message(crate::environment::Footstep {
            position: feet,
            owner: id,
        });
        run.on_takeoff();
        gear.jump_spread();
        m.jump_recovery = cfg.jump_recovery;
        p.velocity.y = t.jump_speed;

        #[cfg(feature = "dev-tools")]
        jumps.write(crate::movement::Jump {
            position: feet,
            owner: id,
            velocity: p.velocity,
        });
    }
    let mut v = p.velocity;
    if let Some(d) = m.dive {
        let speed = if grounded {
            v.xz().length()
        } else {
            v.length()
        };
        if speed < 0.0254 {
            v = Vec3::ZERO
        } else if grounded && let Some(left) = d.slide_remaining {
            let drag = if slick { 1.5 } else { phys.friction };
            let loss = speed.max(phys.stop_speed) * drag * (1. - left / cfg.dive_slide) * dt;
            v *= (speed - loss).max(0.) / speed
        }
        let wish = phys.wish_velocity(input.movement, p.yaw, walking * 0.4, false, false);
        let axis = wish.normalize_or_zero();
        let goal = wish.length();
        let gap = goal - v.dot(axis);
        if gap > 0. {
            v += axis * gap.min(dt * phys.air_acceleration * goal.max(phys.stop_speed))
        }
    } else {
        let speed = match () {
            _ if down => solo.downed_speed * scale,
            _ if !grounded => {
                walking
                    * if p.prone || input.ads || gear.ads > 0. {
                        0.4
                    } else {
                        1.
                    }
            }
            _ => {
                let transition = m.stance_eye.speed_scale(
                    cfg.prone_speed / t.walk_speed,
                    t.crouch_speed / t.walk_speed,
                    &cfg.stance,
                );
                let base = match transition {
                    Some(s) => t.walk_speed * s,
                    None if p.prone => cfg.prone_speed,
                    None if p.crouched => t.crouch_speed,
                    None if run.sprinting => t.sprint_speed * boost,
                    None => walking,
                };
                base * scale
            }
        };
        let wish = if m.recovery > 0. {
            Vec3::ZERO
        } else {
            phys.wish_velocity(
                input.movement,
                p.yaw,
                speed,
                run.sprinting && grounded,
                grounded,
            )
        };
        v = phys.velocity(
            v,
            wish,
            normal.filter(|_| grounded),
            down || p.prone,
            p.crouched,
            slick,
            m.landing_recovery > 0.,
            dt,
        );
    }
    if grounded && let Some(n) = normal {
        if m.dive.is_none() {
            v = physics::ground_velocity(v, n)
        } else {
            let dot = v.dot(n);
            v -= n * (dot - dot.abs() * 0.001)
        }
    }
    p.grounded = grounded;
    let gravity = if grounded && !slick && m.dive.is_none() {
        0.
    } else {
        t.gravity * dt
    };
    m.fall_origin = feet.y;
    m.fall_velocity = v.y;
    if !grounded {
        if !m.airborne {
            m.airborne = true;
            m.peak = feet.y;
            m.fall_speed = 0.
        }
        m.peak = feet.y.max(m.peak);
        m.fall_speed = m.fall_speed.max(gravity - v.y)
    }
    let midpoint = v - Vec3::Y * (gravity * 0.5);
    let shape = MotionShape {
        grounded,
        collider,
        radius: t.radius,
        step_height,
    };
    let motion = physics::move_and_slide(
        &slide,
        query,
        shape,
        pose.translation,
        midpoint,
        time.delta(),
        &filter,
        phys,
    );
    let next = motion.slide.position;
    v = motion.slide.projected_velocity;
    if (v.y - midpoint.y).abs() < 1e-5 {
        v.y -= gravity * 0.5
    }
    if grounded {
        m.step_adjustment = motion.step_adjustment;
        v *= phys.step_scale(m.step_adjustment, next.y - pose.translation.y, step_height)
    }
    if next.y < -100. {
        m.airborne = false;
        m.dive = None;
        p.velocity = Vec3::ZERO;
        pose.translation = Vec3::from_array(definition.spawn) + Vec3::Y * (0.5 * p.height)
    } else {
        pose.translation = next;
        p.velocity = v
    }
}
