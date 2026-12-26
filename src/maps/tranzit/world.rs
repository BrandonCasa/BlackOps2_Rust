use super::*;
use crate::{
    actions::Rumble,
    damage::EnemyDeath,
    enemies::{ActorRig, body_center},
    life::{LifeState, Vitality},
    movement::MotionFeedback,
    solo_revive::PerkInventory,
};

#[derive(Resource, Default)]
pub(crate) struct ReactorGrade(pub Option<f32>, Fluctuation);

#[derive(Default)]
struct Fluctuation {
    seed: u64,
    wait: f32,
    start: f32,
    goal: f32,
    step: u8,
    duration: u8,
    double: bool,
}

impl Fluctuation {
    fn sample(&mut self) -> f32 {
        self.seed = self.seed.wrapping_add(1);
        crate::weapons::sample(self.seed)
    }

    fn next(&mut self) {
        self.start = self.goal;
        self.step = 0;
        let high = self.start > 0.6;
        if self.double {
            self.double = false;
            self.duration = 4;
            self.goal = if high { 0. } else { 1. };
        } else if self.sample() >= 0.51 {
            self.duration = 8 + 4 * (self.sample() * 4.) as u8;
            self.goal = if high { self.sample() * 0.5 } else { 1. };
        } else if self.sample() >= 0.76 {
            self.double = true;
            self.duration = 4;
            self.goal = if high { 0. } else { 1. };
        } else {
            self.duration = 8;
            self.goal = self.sample() * 0.5 + if high { 0. } else { 0.5 };
        }
    }
}

impl ReactorGrade {
    fn tick(&mut self, dt: f32, seed: u64) {
        let ramp = &mut self.1;
        if self.0.is_none() {
            *ramp = Fluctuation {
                seed,
                wait: dt,
                start: 1.,
                duration: 40,
                ..default()
            };
        }
        ramp.wait -= dt;
        if ramp.wait > 0. {
            return;
        }
        // The power script advances every 50 ms. It rests an extra step
        // after each pulse except the initial fade and paired flashes.
        if ramp.step == ramp.duration {
            ramp.next();
        }
        ramp.step += 1;
        ramp.wait += 0.05;
        if ramp.step == ramp.duration && !ramp.double && ramp.duration != 40 {
            ramp.wait += 0.05;
        }
        let weight = ramp
            .start
            .lerp(ramp.goal, f32::from(ramp.step) / f32::from(ramp.duration));
        // The client vision field has three bits of blend precision.
        self.0 = Some((weight * 7.).round().clamp(0., 7.) / 7.);
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<ReactorGrade>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            (
                crate::session::reset::<ReactorGrade>.in_set(SessionSetup::Prepare),
                setup.in_set(SessionSetup::World),
            ),
        )
        .add_systems(
            FixedUpdate,
            (
                (crack_depot, lava, fall, reactor)
                    .chain()
                    .in_set(GameStep::Combat),
                glass.after(GameStep::Combat).before(GameStep::Damage),
                fire_death
                    .after(GameStep::Rewards)
                    .before(GameStep::Zombies),
                (interact, signals).chain().in_set(UseMap),
            )
                .run_if(in_state(GameState::Playing)),
        );
}

#[derive(Component)]
pub(crate) struct WorldState {
    depot: Depot,
    pits: Vec<Pit>,
    reactor: Volume,
    fall: Volume,
    restart: Transform,
    falling: f32,
    player_flames: f32,
    player_damage: f32,
    player_fire: Option<(Entity, Entity)>,
    pub burns: u32,
    explosions: u32,
    release: f32,
    released: bool,
    rumble: f32,
    flush: f32,
    wires: Vec<(Vec3, f32)>,
}

impl WorldState {
    pub(crate) fn safe_drop(&self, model: &str, point: Vec3, riding: bool) -> bool {
        // The post-release map script adds six exclusion zones to the
        // general lava test. Only the first applies to every buildable.
        let shield = model == "t6_wpn_zmb_shield_world";
        let blocked = [
            (-6252.98, -7947.23, 149.125, 60.),
            (-11752., -2515., 288., 120.),
            (-6664., 4592., -48., 48.),
            (7656., -4741., 38., 48.),
            (-11712., -776., 224., 128.),
            (-4868., -7713., -42., 16.),
        ];
        !blocked
            .iter()
            .take(if shield { 6 } else { 1 })
            .any(|&(x, y, z, rad)| point.distance_squared(inches(x, y, z)) < (rad * INCH).powi(2))
            && (riding || !self.lava_at(point))
    }

    pub(crate) fn touching(&self, pose: &Transform, collider: &Collider) -> bool {
        self.pits.iter().any(|p| p.touches(pose, collider))
    }

    pub(crate) fn lava_at(&self, point: Vec3) -> bool {
        self.pits.iter().any(|pit| {
            pit.trigger.pose.translation.distance_squared(point) < (1500. * INCH).powi(2)
                && pit.extra.as_ref().map_or_else(
                    || pit.trigger.contains(point),
                    |linked| pit.scale > 0.1 && linked.contains(point),
                )
        })
    }
}

struct Depot {
    index: usize,
    check: Volume,
    focus: Vec3,
    crust: String,
    next_check: f32,
    cracked: bool,
}

struct Pit {
    trigger: Volume,
    extra: Option<Volume>,
    scale: f32,
    fx: bool,
}
impl Pit {
    fn touches(&self, pose: &Transform, collider: &Collider) -> bool {
        self.scale >= 0.1
            && self
                .trigger
                .pose
                .translation
                .distance_squared(pose.translation)
                < (1500. * INCH).powi(2)
            && self.trigger.touches(pose, collider)
            && self
                .extra
                .as_ref()
                .is_none_or(|e| e.touches(pose, collider))
    }
}

#[derive(Component)]
struct Burning {
    left: f32,
    tick: f32,
    damage_in: Option<f32>,
    spine: Option<Entity>,
    source: Entity,
    flames: Entity,
    extra: Option<Entity>,
}

#[derive(Component)]
struct Glass {
    broken: &'static str,
    delay: Option<f32>,
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut fx: ResMut<Exploders>,
) {
    for pane in game.sites.iter().filter(|s| s.named("transit_glass")) {
        // Native model bounds. The larger pane's origin is five inches
        // below the geometric center. Use the authored orientation as-is.
        let (width, height, offset, broken) = match pane.model() {
            "p6_zm_window_dest_glass_small" => {
                (44., 78., 0., "p6_zm_window_dest_glass_small_broken")
            }
            "p6_zm_window_dest_glass_big" => (126., 178., 5., "p6_zm_window_dest_glass_big_broken"),
            _ => continue,
        };
        let collider = Collider::compound(vec![(
            Vec3::Y * (offset * INCH),
            Quat::IDENTITY,
            Collider::cuboid(0.5 * INCH, height * INCH, width * INCH),
        )]);
        let id = pane.spawn(&mut commands, &game, &server);
        commands.entity(id).insert((
            Glass {
                broken,
                delay: None,
            },
            shootable(collider, EnvironmentOwner::Ambience),
            blast_target(),
        ));
    }
    let mut pits: Vec<Pit> = game
        .sites
        .iter()
        .filter(|s| s.named("lava_damage"))
        .filter_map(|site| {
            let scale = site.get("script_float").parse().unwrap_or(1.);
            if scale < 0.1 {
                return None;
            }
            let extra = (!site.get("target").is_empty())
                .then(|| Volume::new(game.site(site.get("target"))));
            Some(Pit {
                trigger: Volume::new(site),
                extra,
                scale,
                fx: !site.get("script_float").is_empty(),
            })
        })
        .collect();
    let depot_lava = game
        .sites
        .iter()
        .find(|s| s.get("script_string") == "depot_lava")
        .expect("missing depot lava trigger");
    let index = pits
        .iter()
        .position(|pit| pit.trigger.pose.translation == depot_lava.pose.translation)
        .expect("missing depot lava volume");
    pits[index].scale = 0.05;
    fx.set(2, true);
    let depot = Depot {
        index,
        check: Volume::new(game.site("depot_lava_check")),
        focus: game.site("depot_lava_volume").pose.translation,
        crust: format!("brush.native.{}", game.site("depot_black_lava").id),
        next_check: 0.,
        cracked: false,
    };
    let wires = game
        .sites
        .iter()
        .filter(|s| s.get("targetname").starts_with("power_line_"))
        .map(|s| {
            let anchor = game
                .sites
                .iter()
                .find(|point| point.get("target") == s.get("targetname"))
                .unwrap_or(s);
            (anchor.pose.translation, 0.)
        })
        .collect();
    commands.spawn((
        SessionEntity,
        WorldState {
            depot,
            pits,
            wires,
            reactor: Volume::new(game.site("zone_prr")),
            fall: Volume::new(game.site("transit_falling_death")),
            restart: game.site("control_room_respawn").pose,
            falling: 0.,
            player_flames: 0.,
            player_damage: 0.,
            player_fire: None,
            burns: 0,
            explosions: 0,
            release: 0.,
            released: false,
            rumble: 0.,
            flush: 0.,
        },
        Morse::new(),
    ));
}

fn glass(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    time: Res<Time<Fixed>>,
    mut panes: Query<(Entity, &mut Glass, &Transform)>,
    players: Query<(), With<Player>>,
    mut hits: MessageReader<EnvironmentalHit>,
) {
    for (entity, mut pane, pose) in &mut panes {
        if let Some(delay) = &mut pane.delay {
            *delay -= time.delta_secs();
            if *delay <= f32::EPSILON {
                sound(&mut commands, "fly_glass_break", pose.translation);
                prop(&mut commands, &game, &server, pane.broken, *pose);
                commands.entity(entity).despawn();
            }
        }
    }
    for hit in hits.read() {
        if !players.contains(hit.attacker) {
            continue;
        }
        let Ok((_, mut pane, pose)) = panes.get_mut(hit.target) else {
            continue;
        };
        if pane.delay.is_none() {
            pane.delay = Some(0.1);
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_tranzit_window_dest_lg",
                *pose,
            );
        }
    }
}

fn interact(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut states: Query<&mut WorldState>,
    players: Query<(&Player, &Transform)>,
) {
    let Ok(mut state) = states.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    state.flush = (state.flush - dt).max(0.);
    if state.flush <= 0.
        && let Ok((player, pose)) = players.single()
    {
        let point = inches(11182., 7584., -596.);
        let feet = pose.translation - Vec3::Y * player.height * 0.5;
        if (feet.y - point.y).abs() <= 5. * INCH
            && point.xz().distance_squared(feet.xz()) < (150. * INCH).powi(2)
        {
            sound(&mut commands, "zmb_toilet_flush", point);
            state.flush = 5.1;
        }
    }
}

fn crack_depot(
    mut commands: Commands,
    mut states: Query<&mut WorldState>,
    players: Query<(&Player, &Transform, &MotionFeedback, &Collider)>,
    brushes: Query<(Entity, &MapBrush)>,
    mut fx: ResMut<Exploders>,
    session: Res<Session>,
    time: Res<Time<Fixed>>,
) {
    if session.round < 3 {
        return;
    }
    let (Ok(mut state), Ok((player, pose, look, body))) = (states.single_mut(), players.single())
    else {
        return;
    };
    if state.depot.cracked {
        return;
    }
    state.depot.next_check -= time.delta_secs();
    if state.depot.next_check > 0. {
        return;
    }
    state.depot.next_check = 2.;
    let feet = pose.translation - Vec3::Y * (player.height * 0.5);
    let forward = look.aim_rotation(player) * Vec3::NEG_Z;
    // The original visibility test uses the player's origin and an 80% FOV.
    if !state.depot.check.touches(pose, body)
        || forward.dot((state.depot.focus - feet).normalize_or_zero())
            < (crate::rendering::BASE_FOV_DEGREES * 0.4)
                .to_radians()
                .cos()
    {
        return;
    }
    let index = state.depot.index;
    state.depot.cracked = true;
    state.pits[index].scale = 0.4;
    let point = state.pits[index].trigger.pose.translation;
    Rumble::explosion(&mut commands, point, [0.5, 1.5, 1000. * INCH]);
    sound(&mut commands, "zmb_depot_crack", point);
    if let Some((entity, _)) = brushes.iter().find(|(_, b)| b.id == state.depot.crust) {
        commands.entity(entity).despawn();
    }
    fx.set(2, false);
    fx.set(3, true);
}

fn lava(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut states: Query<&mut WorldState>,
    on_bus: Res<OnBus>,
    players: Query<(
        Entity,
        &Transform,
        &Player,
        &Vitality,
        &PerkInventory,
        &Collider,
    )>,
    mut heat: Query<&mut LavaBurn>,
    mut zombies: Query<(
        Entity,
        &Transform,
        &Vitality,
        &Zombie,
        &Collider,
        Option<&Children>,
        Option<&mut Burning>,
    )>,
    rigs: Query<&ActorRig>,
    tags: Query<&GlobalTransform>,
    mut queue: ResMut<DamageQueue>,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
) {
    let (Ok(mut state), Ok((owner, pose, player, life, perks, shape))) =
        (states.single_mut(), players.single())
    else {
        return;
    };
    let dt = time.delta_secs();
    if let Ok(mut burn) = heat.get_mut(owner) {
        burn.0 -= dt;
        if burn.0 <= 0. {
            commands.entity(owner).remove::<LavaBurn>();
        }
    }
    state.player_flames = (state.player_flames - dt).max(0.);
    state.player_damage = (state.player_damage - dt).max(0.);
    let feet = pose.translation - Vec3::Y * (player.height * 0.5 - INCH);
    if state.player_damage <= 0.
        && life.state() == LifeState::Standing
        && !on_bus.0
        && let Some(pit) = state.pits.iter().find(|p| p.touches(pose, shape))
    {
        let scale = pit.scale;
        let fx = pit.fx;
        let jug = perks.owned.iter().any(|id| id.0 == "perk.juggernog")
            && life.current().is_some_and(|hp| hp > 100);
        let amount = if jug {
            15
        } else {
            (15. * scale).round().max(1.) as u32
        };
        impact(
            &mut queue,
            owner,
            owner,
            feet,
            ImpactSource::Environment("lava".into()),
            DamageCategory::Fire,
            amount,
        );
        state.player_damage = 0.5;
        commands.entity(owner).insert(LavaBurn(scale.min(1.5)));
        state.burns += 1;
        if fx && state.player_fire.is_none() {
            state.player_flames = 12.;
            let looping = audio::emit_loop(
                &mut commands,
                "evt_plr_fire_loop",
                SoundSource::attached(owner),
            );
            let fx = native_fx::attach(
                &mut commands,
                "env/fire/fx_fire_zombie_md",
                owner,
                Transform::IDENTITY,
            );
            state.player_fire = Some((looping, fx));
        }
    }
    if (state.player_flames <= 0. || life.state() != LifeState::Standing)
        && let Some((looping, fx)) = state.player_fire.take()
    {
        audio::fade_out(&mut commands, looping, 0.25);
        native_fx::stop(&mut commands, fx);
    }
    let mut burning = zombies.iter().filter(|(.., fire)| fire.is_some()).count();
    let eye = player.eye(pose);
    for (enemy, enemy_pose, health, actor, shape, children, fire) in &mut zombies {
        if health.state() != LifeState::ActorAlive {
            continue;
        }
        if fire.is_none()
            && (burning >= 6 || !state.pits.iter().any(|p| p.touches(enemy_pose, shape)))
        {
            continue;
        }
        let offset = game
            .content
            .enemies
            .iter()
            .find(|d| d.id == actor.definition)
            .map_or(Vec3::Y * 36. * INCH, |d| body_center(d, actor.crawler()));
        let spot = enemy_pose.translation - offset;
        let socket = |name| {
            children?
                .iter()
                .find_map(|child| rigs.get(child).ok()?.socket(enemy, name))
        };
        let mut singe = || {
            let eyes = socket("j_head")
                .and_then(|joint| tags.get(joint).ok())
                .map_or(spot + Vec3::Y * 60. * INCH, |joint| joint.translation());
            if eye.distance_squared(eyes) < (25. * INCH).powi(2) {
                state.burns += 1;
                impact(
                    &mut queue,
                    owner,
                    owner,
                    eye,
                    ImpactSource::Environment("lava.zombie".into()),
                    DamageCategory::Fire,
                    2,
                );
            }
        };
        if let Some(mut burning) = fire {
            burning.left -= dt;
            burning.tick -= dt;
            if burning.left <= 0. {
                burning.extinguish(&mut commands);
                commands.entity(enemy).remove::<Burning>();
                continue;
            }
            if burning.tick <= 0. {
                burning.tick += 1.;
                if burning.extra.is_none() {
                    let sites = ["j_wrist_le", "j_wrist_ri", "j_ankle_le", "j_ankle_ri"];
                    let index = session.random() as usize % if actor.crawler() { 2 } else { 4 };
                    if let Some(joint) = socket(sites[index]) {
                        burning.extra = Some(native_fx::attach(
                            &mut commands,
                            "env/fire/fx_fire_zombie_md",
                            joint,
                            Transform::IDENTITY,
                        ));
                    }
                }
                singe();
            }
            if let Some(delay) = burning.damage_in {
                burning.damage_in = (delay > dt).then_some(delay - dt);
                if delay <= dt
                    && health
                        .current()
                        .is_some_and(|hp| hp > health.maximum() / 2 && hp > 1)
                {
                    impact(
                        &mut queue,
                        owner,
                        enemy,
                        spot,
                        ImpactSource::Environment("lava".into()),
                        DamageCategory::Fire,
                        1,
                    );
                }
            }
        } else {
            burning += 1;
            let spine = socket("j_spinelower");
            let flames = native_fx::attach(
                &mut commands,
                "env/fire/fx_fire_lava_player_torso",
                spine.unwrap_or(enemy),
                Transform::IDENTITY,
            );
            let source =
                audio::emit_loop(&mut commands, "zmb_fire_loop", SoundSource::attached(enemy));
            commands.entity(source).insert(ChildOf(enemy));
            commands.entity(enemy).insert(Burning {
                left: 12.,
                tick: 1.,
                damage_in: Some(1.25 * session.random() as f32 / u32::MAX as f32),
                spine,
                source,
                flames,
                extra: None,
            });
            singe();
        }
    }
}
impl Burning {
    fn extinguish(&self, commands: &mut Commands) {
        audio::fade_out(commands, self.source, 0.25);
        native_fx::stop(commands, self.flames);
        if let Some(extra) = self.extra {
            native_fx::stop(commands, extra)
        }
    }
}

fn fire_death(
    mut commands: Commands,
    mut deaths: MessageReader<EnemyDeath>,
    burning: Query<(&Transform, &Burning)>,
    tags: Query<&GlobalTransform>,
    players: Query<Entity, With<Player>>,
    mut states: Query<&mut WorldState>,
    bodies: Query<(Entity, &Transform, &Vitality), Or<(With<Zombie>, With<Player>)>>,
    mut queue: ResMut<DamageQueue>,
) {
    let Ok(mut state) = states.single_mut() else {
        return;
    };
    let Ok(owner) = players.single() else { return };
    for death in deaths.read() {
        let event = &death.0.impact;
        let Ok((pose, flames)) = burning.get(event.target) else {
            continue;
        };
        flames.extinguish(&mut commands);
        commands.entity(event.target).try_remove::<Burning>();
        if matches!(
            event.source.id(),
            "weapon.tazer_knuckles_zm" | "weapon.jetgun_zm"
        ) {
            continue;
        }
        state.explosions += 1;
        native_fx::emit(
            &mut commands,
            "maps/zombie/fx_zmb_tranzit_lava_torso_explo",
            Transform::from_translation(
                flames
                    .spine
                    .and_then(|id| tags.get(id).ok())
                    .map_or(pose.translation, |t| t.translation()),
            ),
        );
        for (target, body, health) in &bodies {
            if !matches!(health.state(), LifeState::Standing | LifeState::ActorAlive) {
                continue;
            }
            let distance = body.translation.distance(pose.translation) / (128. * INCH);
            if distance < 1. {
                impact(
                    &mut queue,
                    owner,
                    target,
                    pose.translation,
                    ImpactSource::Environment("lava.explosion".into()),
                    DamageCategory::Explosive,
                    (30. - distance * 15.).round() as u32,
                );
            }
        }
    }
}

fn fall(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut states: Query<&mut WorldState>,
    mut players: Query<(Entity, &mut Transform, &mut Player, &PerkInventory)>,
    mut assembly: ResMut<Assembly>,
    mut queue: ResMut<DamageQueue>,
) {
    let (Ok(mut state), Ok((owner, mut pose, mut player, perks))) =
        (states.single_mut(), players.single_mut())
    else {
        return;
    };
    let dt = time.delta_secs();
    if state.falling > 0. {
        state.falling = (state.falling - dt).max(0.);
        if state.falling == 0. {
            player.velocity = Vec3::ZERO;
            let forward = state.restart.rotation * Vec3::X;
            player.yaw = (-forward.x).atan2(-forward.z);
            player.pitch = 0.;
            player.grounded = false;
            pose.translation =
                state.restart.translation + Vec3::Y * (20. * INCH + player.height * 0.5);
        }
    } else if state.fall.contains(pose.translation) {
        state.burns += 1;
        for slot in &mut assembly.held {
            if let Some(item) = slot.take() {
                assembly::return_to_spawn(&mut commands, &server, &game, item, state.restart);
            }
        }
        impact(
            &mut queue,
            owner,
            owner,
            pose.translation,
            ImpactSource::OutOfBounds,
            DamageCategory::Environmental,
            100_000,
        );
        let revive = perks.owned.contains(&game.solo_revive.perk);
        commands
            .entity(owner)
            .insert(LavaBurn(if revive { 1. } else { 2. }));
        if revive {
            state.falling = 0.75;
        }
    }
}

fn reactor(
    mut commands: Commands,
    mut grade: ResMut<ReactorGrade>,
    session: Res<Session>,
    time: Res<Time<Fixed>>,
    mut states: Query<&mut WorldState>,
    switches: Query<&UseSite, With<power::Switch>>,
    assembly: Res<Assembly>,
    power: Res<Power>,
    zombies: Query<(Entity, &Transform), With<Zombie>>,
    players: Query<(Entity, &Transform), With<Player>>,
    mut queue: ResMut<DamageQueue>,
    mut fx: ResMut<Exploders>,
    access: Res<ZoneAccess>,
) {
    let (Ok(mut state), Ok((owner, player))) = (states.single_mut(), players.single()) else {
        return;
    };
    if power.on {
        state.released = true;
    }
    let first = !state.released && !power.on;
    let in_progress = assembly.built(Recipe::Switch) && switches.single().is_ok_and(|s| !s.enabled);
    if !in_progress {
        if state.release > 0. {
            fx.set(500, false);
        }
        state.release = 0.;
        state.rumble = 0.;
        if grade.0.is_some() {
            grade.0 = None;
        }
        return;
    }
    let dt = time.delta_secs();
    state.release += dt;
    if state.release < 0.3 {
        return;
    }
    if first {
        fx.set(500, true);
    }
    let nearby = access
        .occupied
        .iter()
        .any(|z| matches!(z.0.as_str(), "zone.prr" | "zone.pcr"));
    if !power.on {
        for (at, event) in [
            (1.3, "power_on"),
            (9.3, "power_core"),
            (24.3, "avogadro_reveal"),
        ] {
            if state.release - dt < at && state.release >= at && (event == "power_on" || nearby) {
                audio::voice(&mut commands, event, owner);
            }
        }
    }
    state.rumble -= dt;
    if state.rumble <= 0. && (!nearby || power.on) {
        grade.0 = None;
    } else if grade.0.is_some() || state.rumble <= 0. {
        grade.tick(dt, session.seed);
    }
    if state.rumble <= 0. {
        state.rumble = 1.;
        if nearby {
            Rumble::explosion(&mut commands, player.translation, [0.25, 1., 400. * INCH]);
        }
        if first {
            let protected = inches(11344., 7590., -729.);
            for (target, pose) in &zombies {
                if state.reactor.contains(pose.translation)
                    && protected.distance_squared(pose.translation) > (350. * INCH).powi(2)
                {
                    impact(
                        &mut queue,
                        owner,
                        target,
                        pose.translation,
                        ImpactSource::Environment("reactor".into()),
                        DamageCategory::Lightning,
                        1_000_000,
                    );
                }
            }
        }
    }
}

#[derive(Component)]
struct Morse {
    intervals: Vec<(bool, f32)>,
    step: usize,
    next: f32,
    lights: Vec<Entity>,
    pulses: u32,
}
impl Morse {
    fn new() -> Self {
        let mut intervals = Vec::new();
        const DOT: f32 = 1.2 / 10.;
        const CODE: [&str; 26] = [
            ".-", "-...", "-.-.", "-..", ".", "..-.", "--.", "....", "..", ".---", "-.-", ".-..",
            "--", "-.", "---", ".--.", "--.-", ".-.", "...", "-", "..-", "...-", ".--", "-..-",
            "-.--", "--..",
        ];
        for message in [
            "we shall prevail",
            "help me so i can help you",
            "the future is ours to destroy",
            "power is knowledge",
            "go to the light",
            "stay close to me",
            "energy can only be transformed",
        ] {
            for word in message.split_whitespace() {
                for letter in word.bytes() {
                    for pulse in CODE[(letter - b'a') as usize].bytes() {
                        intervals.push((true, if pulse == b'.' { DOT } else { DOT * 3. }));
                        intervals.push((false, DOT));
                    }
                    intervals.push((false, DOT * 3.));
                }
                intervals.push((false, DOT * 7.));
            }
            intervals.push((false, 15.));
        }
        Self {
            intervals,
            step: 0,
            next: 0.,
            lights: Vec::with_capacity(4),
            pulses: 0,
        }
    }
    fn clear(&mut self, commands: &mut Commands) {
        for light in self.lights.drain(..) {
            native_fx::stop(commands, light)
        }
    }
}

fn signals(
    mut commands: Commands,
    power: Res<Power>,
    mut fx: ResMut<Exploders>,
    time: Res<Time<Fixed>>,
    mut query: Query<(&mut WorldState, &mut Morse)>,
    mut session: ResMut<Session>,
) {
    let Ok((mut state, mut morse)) = query.single_mut() else {
        return;
    };
    if power.is_changed() {
        fx.set(490, power.on);
    }
    if !power.on {
        morse.step = 0;
        morse.next = 0.;
        morse.clear(&mut commands);
        return;
    }
    let dt = time.delta_secs();
    for (point, until) in &mut state.wires {
        *until -= dt;
        if *until <= 0. {
            *until = 3. + 7. * (session.random() as f32 / u32::MAX as f32);
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_tranzit_spark_blue_lg_os",
                Transform::from_translation(*point),
            );
        }
    }
    morse.next -= dt;
    if morse.next > 0. {
        return;
    }
    morse.clear(&mut commands);
    let (active, period) = morse.intervals[morse.step];
    morse.next += period;
    morse.step = (morse.step + 1) % morse.intervals.len();
    if active {
        morse.pulses += 1;
        for (index, point) in [
            inches(1448., -766., 133.5),
            inches(1144., -435., 121.),
            inches(7965., -460., 814.),
            inches(7328., -462., 1582.),
        ]
        .into_iter()
        .enumerate()
        {
            let mut pose = Transform::from_translation(point);
            if index == 0 {
                pose.rotate_y(std::f32::consts::FRAC_PI_2);
            }
            let name = if index < 2 {
                "maps/zombie/fx_zmb_morsecode_traffic_loop"
            } else {
                "maps/zombie/fx_zmb_morsecode_loop"
            };
            morse
                .lights
                .push(native_fx::emit(&mut commands, name, pose));
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    let mine_stock = world
        .query_filtered::<&crate::mines::MineInventory, With<Player>>()
        .single(world)
        .ok()
        .map(|m| json!({"weapon": m.definition, "count":m.count, "busy":m.busy()}));
    let grenades = world.resource::<crate::equipment::EquipmentEvidence>();
    let duds = grenades.duds;
    let reactor_grade = world.resource::<ReactorGrade>().0;
    let last_grenade = grenades.events.last().cloned();
    let mines = world.resource::<crate::mines::MineEvidence>();
    let blocked = mines.blocked;
    let planted = mines.placed;
    let unsafe_plants = mines.unsafe_plants;
    let detonated = mines.detonated;
    let burn = world.query::<&LavaBurn>().single(world).map_or(0., |b| b.0);
    let glass = world
        .query_filtered::<&Transform, With<Glass>>()
        .iter(world)
        .map(|t| t.translation.to_array())
        .collect::<Vec<_>>();
    if let Ok((state, morse)) = world.query::<(&WorldState, &Morse)>().single(world) {
        result["world"] = json!({
            "grenade_duds":duds,"last_grenade":last_grenade,"mine_stock":mine_stock,
            "mines_placed":planted,"mines_blocked":blocked,"unsafe_mines":unsafe_plants,
            "mines_detonated":detonated,"depot_crack":state.depot.cracked,"depot_center": state.depot.focus.to_array(),
            "lava_triggers":state.pits.len(),"lava_point":state.pits.first().map(|pit|pit.trigger.pose.translation.to_array()),
            "burns":state.burns,"burn_remaining":burn,"burning_deaths":state.explosions,
            "intact_glass":glass,"reactor_grade":reactor_grade,"power_cycle":state.release,"released":state.released,"morse_pulses":morse.pulses
        });
    }
}
