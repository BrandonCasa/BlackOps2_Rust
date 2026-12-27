use super::*;
use crate::maps::OnVehicle;

#[derive(Component)]
pub(super) struct Pursuit {
    slot: usize,
    reconsider: f32,
}
#[derive(Component)]
pub(super) struct Rider {
    slot: usize,
    side: char,
    phase: Phase,
    animation: String,
    anchor: Transform,
    correction: Vec3,
    previous: Transform,
    elapsed: f32,
    piece: usize,
    stuck: f32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Jump,
    Grab,
    Pull,
    Attack,
    Idle,
    Climb,
    ClimbRoof,
    ThroughDoor,
    Inside,
    Roof,
    TearHatch,
    Drop,
    Ascend,
    Detach,
    Exit,
}
impl Phase {
    fn scripted(self) -> bool {
        !matches!(self, Self::Inside | Self::Roof)
    }
    fn claimed(self) -> bool {
        matches!(
            self,
            Self::Jump
                | Self::Grab
                | Self::Pull
                | Self::Attack
                | Self::Idle
                | Self::Climb
                | Self::ClimbRoof
                | Self::ThroughDoor
                | Self::Detach
                | Self::Exit
        )
    }
}
impl Rider {
    fn start(&mut self, phase: Phase, clip: String, anchor: Transform, zombie: &mut Zombie) {
        self.phase = phase;
        self.elapsed = 0.;
        self.animation = clip;
        self.anchor = anchor;
        self.correction = Vec3::ZERO;
        zombie.transition(EnemyAnimation::Traverse);
        zombie.tank_animation = Some(self.animation.clone());
        zombie.tank_chasing = false;
        zombie.velocity = Vec3::ZERO;
        zombie.elapsed = 0.;
    }
    fn walk(&mut self, phase: Phase, commands: &mut Commands, entity: Entity, zombie: &mut Zombie) {
        self.phase = phase;
        self.elapsed = 0.;
        self.stuck = 0.;
        zombie.tank_animation = None;
        zombie.transition(EnemyAnimation::Idle);
        commands
            .entity(entity)
            .remove::<(BoardingBus, EnemyGoal, ColliderDisabled)>()
            .insert(OnVehicle);
    }
    fn detach(&mut self, open: &Opening, zombie: &mut Zombie) {
        let front = if self.slot == FRONT { "front_" } else { "" };
        let crawl = if zombie.crawler() { "crawl_" } else { "" };
        self.start(
            Phase::Detach,
            format!("ai_zombie_{crawl}bus_{front}window_dismount_{}", self.side),
            open.bind,
            zombie,
        );
    }
    fn reach(&mut self, open: &Opening, zombie: &mut Zombie, attack: bool) {
        let front = if self.slot == FRONT { "front_" } else { "" };
        let clip = if attack { "attack" } else { "idle" };
        self.start(
            if attack { Phase::Attack } else { Phase::Idle },
            format!("ai_zombie_bus_{front}window_{clip}_{}", self.side),
            open.bind,
            zombie,
        );
    }
    fn enter(&mut self, open: &Opening, zombie: &mut Zombie, session: &mut Session) {
        let front = if self.slot == FRONT { "front" } else { "side" };
        let fast =
            session.round >= 5 && (session.random() % 100) * 7 <= 100 * (session.round.min(12) - 5);
        let speed = if fast { "_fast" } else { "" };
        self.start(
            Phase::Climb,
            format!("ai_zombie_bus_{front}_window_enter_{}_v1{speed}", self.side),
            open.bind,
            zombie,
        );
    }
    fn tear(&mut self, open: &Opening, zombie: &mut Zombie) {
        let part = if self.phase == Phase::Grab {
            "pull"
        } else {
            "grab"
        };
        self.start(
            if part == "pull" {
                Phase::Pull
            } else {
                Phase::Grab
            },
            format!(
                "ai_zombie_bus_boardtear_{}_{}_{}",
                self.side,
                self.piece + 1,
                part
            ),
            open.bind,
            zombie,
        );
    }
    fn drop(&mut self, zombie: &mut Zombie, back: bool) {
        let crawl = if zombie.crawler() { "crawl_" } else { "" };
        let side = if back { 'b' } else { 'f' };
        self.start(
            Phase::Drop,
            format!("ai_zombie_{crawl}jump_down_bus_hatch_from_{side}"),
            hatch(),
            zombie,
        );
    }
    fn gate(&mut self, open: &Opening, zombie: &mut Zombie, session: &mut Session, player: Vec3) {
        if let Some(idx) = open
            .pieces
            .iter()
            .position(|p| p.state == BoardState::Closed)
        {
            self.piece = idx;
            self.tear(open, zombie);
        } else if !open.clear() {
            self.reach(open, zombie, false);
        } else if open.in_reach(player) {
            self.reach(open, zombie, true);
        } else {
            self.enter(open, zombie, session);
        }
    }
}

fn hatch() -> Transform {
    Transform::from_translation(inches(225.47, 0., 147.9))
}

fn enter_roof(session: &mut Session) -> bool {
    let chance = match session.round {
        0..=5 => 5,
        6..=10 => 20,
        11..=20 => 30,
        21..=25 => 40,
        _ => 50,
    };
    session.random() % 100 < chance
}

fn release(commands: &mut Commands, id: Entity, zombie: &mut Zombie) {
    zombie.tank_animation = None;
    zombie.tank_chasing = false;
    if zombie.action == EnemyAnimation::Traverse {
        zombie.transition(EnemyAnimation::Idle);
    }
    commands.entity(id).remove::<(
        BoardingBus,
        Rider,
        Pursuit,
        EnemyGoal,
        ColliderDisabled,
        OnVehicle,
    )>();
}

fn landing_point(open: &Opening, slot: usize) -> Vec3 {
    if slot >= DOORS {
        open.bind.transform_point(inches(83., 0., 37.))
    } else {
        open.bind.transform_point(inches(52., 0., -10.))
    }
}

fn follow(
    commands: &mut Commands,
    entity: Entity,
    zombie: &mut Zombie,
    pose: &mut Transform,
    r: &mut Rider,
    center: Vec3,
    bus: &Bus,
    body: &Transform,
    w: &mut Windows,
    passenger: bool,
    player: Vec3,
    dt: f32,
) {
    let here = local(body, pose.translation - center);
    r.elapsed += dt;
    if here.z.abs() > 100. * INCH
        || here.x < -104. * INCH
        || here.x > 390. * INCH
        || here.y < 12. * INCH
    {
        release(commands, entity, zombie);
        return;
    }
    let roof = here.y > 120. * INCH;
    let player_roof = player.y > 120. * INCH;
    if passenger && roof == player_roof {
        if r.stuck > 0. {
            commands.entity(entity).remove::<EnemyGoal>();
            r.stuck = 0.;
        }
        return;
    }
    if zombie.stunned > 0. || zombie.scripted_motion() {
        return;
    }
    let mut goal;
    if roof || passenger {
        let back = here.x < 225. * INCH;
        goal = hatch().translation + Vec3::X * if back { -40. * INCH } else { 40. * INCH };
        if !roof {
            goal.y = 38. * INCH;
        }
        if here.xz().distance_squared(goal.xz()) < (44. * INCH).powi(2) || r.stuck > 4. {
            if w.tearing.is_some() {
                return;
            }
            if roof {
                if bus.shape.hatch || bus.shape.torn {
                    r.drop(zombie, back);
                } else {
                    let (clip, anchor) = if back {
                        (
                            "ai_zombie_bus_hatch_tear_fromback",
                            inches(191.27, 11.3, 136.),
                        )
                    } else {
                        ("ai_zombie_bus_hatch_tear", inches(263.97, -7.1, 136.))
                    };
                    w.tearing = Some(entity);
                    r.start(
                        Phase::TearHatch,
                        clip.into(),
                        Transform::from_translation(anchor),
                        zombie,
                    );
                }
            } else if bus.shape.hatch || bus.shape.torn {
                let crawl = if zombie.crawler() { "crawl_" } else { "" };
                let side = if back { 'b' } else { 'f' };
                r.start(
                    Phase::Ascend,
                    format!("ai_zombie_{crawl}jump_up_bus_hatch_to_{side}"),
                    hatch(),
                    zombie,
                );
            } else {
                let slot = if here.x > 140. * INCH { FRONT } else { 0 };
                let (clip, anchor) = if slot == FRONT {
                    (
                        "ai_zombie_bus_front_window_climbup_from_inside",
                        w.slots[FRONT].bind,
                    )
                } else {
                    (
                        "ai_zombie_bus_rear_window_climbup_from_inside",
                        Transform::from_translation(inches(-102.8, 31.6, 48.35)),
                    )
                };
                r.start(Phase::Ascend, clip.into(), anchor, zombie);
            }
        }
    } else {
        let slot = if bus.shape.doors_open {
            if here.x > 180. * INCH {
                DOORS
            } else {
                DOORS + 1
            }
        } else {
            FRONT
        };
        let open = &w.slots[slot];
        goal = landing_point(open, slot);
        if here.xz().distance_squared(goal.xz()) < (42. * INCH).powi(2) || r.stuck > 6. {
            let (clip, anchor) = if slot == FRONT {
                let clip = if zombie.crawler() {
                    "ai_zombie_crawl_bus_window_exit_front"
                } else {
                    "ai_zombie_bus_window_exit_front"
                };
                (clip, open.bind)
            } else {
                (
                    "ai_zombie_bus_jump_door_exit",
                    Transform::from_translation(goal).with_rotation(
                        open.bind.rotation * Quat::from_rotation_y(std::f32::consts::PI),
                    ),
                )
            };
            r.slot = slot;
            r.start(Phase::Exit, clip.into(), anchor, zombie);
        }
    }
    if r.phase.scripted() {
        commands
            .entity(entity)
            .remove::<(EnemyGoal, OnVehicle)>()
            .insert((BoardingBus, ColliderDisabled));
        return;
    }
    r.stuck = if zombie.velocity.xz().length_squared() < 0.05 {
        r.stuck + dt
    } else {
        dt
    };
    let target = body.transform_point(goal) + center;
    commands.entity(entity).insert(EnemyGoal {
        position: target,
        face: target,
        radius: 0.,
    });
}

fn play(
    commands: &mut Commands,
    entity: Entity,
    zombie: &mut Zombie,
    pose: &mut Transform,
    r: &mut Rider,
    center: Vec3,
    bus: &mut Bus,
    body: &Transform,
    w: &mut Windows,
    game: &GameDefinition,
    session: &mut Session,
    passenger: bool,
    player: Vec3,
    owner: Entity,
    damage: u32,
    queue: &mut DamageQueue,
    dt: f32,
    barriers: &mut Barriers,
    roof_free: bool,
) {
    let open = &w.slots[r.slot];
    if !passenger && matches!(r.phase, Phase::Grab | Phase::Attack | Phase::Idle) {
        r.detach(open, zombie);
    }
    let track = w.clip(game, &r.animation);
    let prev = r.elapsed;
    r.elapsed += dt;
    zombie.elapsed = r.elapsed;
    let step = sample(r.anchor, track, r.elapsed);
    pose.translation = body
        .transform_point(step.translation + r.correction * (1. - r.elapsed / 0.2).max(0.))
        + center;
    pose.rotation = body.rotation * step.rotation;
    r.previous = *body;
    for n in track
        .notifications
        .iter()
        .filter(|n| n.seconds >= prev && n.seconds < r.elapsed)
    {
        match n.event.as_str() {
            "board" | "destroy_piece" if r.phase == Phase::Pull => {
                let open = &mut w.slots[r.slot];
                let piece = &mut open.pieces[r.piece];
                if piece.state == BoardState::Closed {
                    piece.state = BoardState::Opening(0.);
                    w.pulled += 1;
                    barriers.destroyed += 1;
                    sound(
                        commands,
                        "zmb_break_boards",
                        body.transform_point(open.repair),
                    );
                }
            }
            "fire" if passenger && w.slots[r.slot].in_reach(player) => {
                impact(
                    queue,
                    entity,
                    owner,
                    body.transform_point(player),
                    ImpactSource::Enemy(zombie.definition.clone()),
                    DamageCategory::Melee,
                    damage,
                );
                w.swipes += 1;
            }
            "bodyfall large" | "land" => {
                Rumble::explosion(commands, pose.translation, [0.32, 0.25, 150. * INCH])
            }
            _ => {}
        }
    }
    if r.elapsed < track.seconds {
        return;
    }
    let open = &w.slots[r.slot];
    match r.phase {
        Phase::Jump => {
            Rumble::explosion(commands, pose.translation, [0.35, 0.3, 150. * INCH]);
            if !passenger {
                r.detach(open, zombie);
            } else if player.y > 120. * INCH
                || roof_free && w.roof_in <= 0. && !open.clear() && enter_roof(session)
            {
                r.start(
                    Phase::ClimbRoof,
                    format!("ai_zombie_bus_window_climbup_from_{}", r.side),
                    open.bind,
                    zombie,
                );
                w.roof_in = 10. + (session.random() % 10000) as f32 * 0.001;
            } else {
                r.gate(open, zombie, session, player);
            }
        }
        Phase::Grab => r.tear(open, zombie),
        Phase::Pull => {
            if !passenger {
                r.detach(open, zombie);
            } else if open.in_reach(player) && session.random() % 100 < 80 {
                r.reach(open, zombie, true);
            } else {
                r.gate(open, zombie, session, player);
            }
        }
        Phase::Attack => {
            if open.clear() {
                r.reach(open, zombie, false);
            } else {
                r.gate(open, zombie, session, player);
            }
        }
        Phase::Idle => r.gate(open, zombie, session, player),
        Phase::Climb | Phase::ThroughDoor | Phase::Drop => {
            w.boarded += 1;
            barriers.entries += 1;
            r.walk(Phase::Inside, commands, entity, zombie);
        }
        Phase::ClimbRoof | Phase::Ascend => {
            w.roof += 1;
            r.walk(Phase::Roof, commands, entity, zombie);
        }
        Phase::TearHatch => {
            w.tearing = None;
            bus.torn = true;
            r.drop(zombie, r.anchor.translation.x < 225. * INCH);
        }
        Phase::Exit | Phase::Detach => release(commands, entity, zombie),
        Phase::Inside | Phase::Roof => unreachable!(),
    }
}

// Keep a walking rider in the same frame as the player's moving floor. Update
// before spatial queries so a rear passenger cannot push through a stationary
// player as the bus turns, even when several fixed ticks share a display frame.
pub(super) fn carry(
    game: Res<GameDefinition>,
    buses: Query<&Transform, (With<Bus>, Without<Zombie>)>,
    mut actors: Query<(&Zombie, &mut Transform, &mut Rider), With<OnVehicle>>,
) {
    let Ok(body) = buses.single() else { return };
    for (zombie, mut pose, mut rider) in &mut actors {
        if rider.phase.scripted() || rider.previous == *body {
            continue;
        }
        let Some(enemy) = game
            .content
            .enemies
            .iter()
            .find(|e| e.id == zombie.definition)
        else {
            continue;
        };
        let center = body_center(enemy, zombie.crawler());
        let here = local(&rider.previous, pose.translation - center);
        pose.translation = body.transform_point(here) + center;
        pose.rotation = body.rotation * rider.previous.rotation.inverse() * pose.rotation;
        rider.previous = *body;
    }
}

pub(super) fn move_zombies(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    mut buses: Query<(&mut Bus, &Transform, &mut Windows), Without<Zombie>>,
    players: Query<(Entity, &Player, &Transform, &Vitality), Without<Zombie>>,
    mut actors: Query<(
        Entity,
        &mut Zombie,
        &mut Transform,
        &Vitality,
        Option<&mut Rider>,
        Option<&mut Pursuit>,
        &Collider,
        Has<inert::Asleep>,
    )>,
    on: Res<OnBus>,
    mut queue: ResMut<DamageQueue>,
    mut barriers: ResMut<Barriers>,
) {
    let (Ok((mut bus, body, mut windows)), Ok((owner, player, pose, life))) =
        (buses.single_mut(), players.single())
    else {
        return;
    };
    let dt = time.delta_secs();
    let w = &mut *windows;
    w.roof_in -= dt;
    let passenger = on.0 && life.state() == LifeState::Standing;
    let player = local(body, pose.translation - Vec3::Y * player.height * 0.5);
    let moving = bus.stop.is_none() && bus.emp <= 0.;
    if !moving {
        w.chasing = false;
    } else if bus.mph() > 12. {
        w.chasing = true;
    }
    let ignored = moving && in_any(&bus.no_windows, body.transform_point(inches(140., 0., 60.)));
    let doors = !moving && bus.shape.doors_open && player.y < 120. * INCH;
    let mut busy = [false; COUNT];
    let mut roof_free = true;
    let mut attached = 0;
    let mut tearing = None;
    let mut threats = [0; 4];
    let mut chasing = 0;
    let mut near = false;
    for (id, zombie, actor, health, ride, _, body_shape, _) in &actors {
        if health.state() != LifeState::ActorAlive {
            continue;
        }
        if bus.at_depot_node && bus.depot.iter().any(|v| v.touches(actor, body_shape)) {
            impact(
                &mut queue,
                owner,
                id,
                actor.translation,
                ImpactSource::Environment("depot_lava_pit".into()),
                DamageCategory::Crush,
                health.current().unwrap_or_default().saturating_add(100),
            );
            continue;
        }
        if let Some(r) = ride {
            let group = match r.phase {
                Phase::Inside => 0,
                Phase::Roof | Phase::TearHatch => 2,
                Phase::ThroughDoor
                | Phase::Climb
                | Phase::Ascend
                | Phase::ClimbRoof
                | Phase::Drop => 3,
                _ => 1,
            };
            threats[group] += 1;
            if r.phase.claimed() {
                busy[r.slot] = true;
                attached += 1;
            }
            if matches!(
                r.phase,
                Phase::ClimbRoof | Phase::Roof | Phase::TearHatch | Phase::Drop
            ) {
                roof_free = false;
            }
            if r.phase == Phase::TearHatch {
                tearing = Some(id);
            }
        } else if zombie.completed_emerging()
            && actor.translation.distance_squared(body.translation) < (350. * INCH).powi(2)
        {
            near = true;
            chasing += u32::from(zombie.tank_chasing);
        }
    }
    bus.driver.threats(
        &mut commands,
        &mut session,
        threats,
        near,
        chasing,
        passenger.then_some(owner),
        dt,
    );
    w.tearing = tearing;
    let driving = moving && bus.mph() > 5.;
    if !passenger
        && !driving
        && attached == 0
        && actors
            .iter()
            .all(|(_, _, _, _, r, c, ..)| r.is_none() && c.is_none())
    {
        return;
    }
    for (entity, mut zombie, mut actor, health, ride, chase, collider, asleep) in &mut actors {
        if health.state() != LifeState::ActorAlive {
            if ride.is_some() || chase.is_some() {
                zombie.tank_animation = None;
                zombie.tank_chasing = false;
                commands
                    .entity(entity)
                    .remove::<(Rider, Pursuit, EnemyGoal, BoardingBus, OnVehicle)>();
            }
            continue;
        }
        let Some(enemy) = game
            .content
            .enemies
            .iter()
            .find(|e| e.id == zombie.definition)
        else {
            continue;
        };
        let center = body_center(enemy, zombie.crawler());
        if let Some(mut r) = ride {
            if r.phase.scripted() {
                play(
                    &mut commands,
                    entity,
                    &mut zombie,
                    &mut actor,
                    &mut r,
                    center,
                    &mut bus,
                    body,
                    w,
                    &game,
                    &mut session,
                    passenger,
                    player,
                    owner,
                    enemy.damage,
                    &mut queue,
                    dt,
                    &mut barriers,
                    roof_free,
                );
                if r.phase == Phase::ClimbRoof {
                    roof_free = false;
                }
            } else {
                follow(
                    &mut commands,
                    entity,
                    &mut zombie,
                    &mut actor,
                    &mut r,
                    center,
                    &bus,
                    body,
                    w,
                    passenger,
                    player,
                    dt,
                );
            }
            continue;
        }
        let here = local(body, actor.translation - center);
        let close = here.length_squared() < (1000. * INCH).powi(2);
        // An unmodified bus catches the first zombie on the windshield.
        // The cattle catcher, an occupied windshield or an inert victim
        // causes a road kill even when the player is on the ground.
        let ram = driving && bus.hits_front(body, &actor, collider);
        if ram && (bus.shape.plow || busy[FRONT] || asleep) {
            impact(
                &mut queue,
                bus.id,
                entity,
                actor.translation,
                ImpactSource::Vehicle("vehicle.bus".into()),
                DamageCategory::Crush,
                health.current().unwrap_or_default().saturating_add(666),
            );
            continue;
        }
        if !ram
            && (!passenger
                || !close
                || ignored
                || !zombie.completed_emerging()
                || zombie.stunned > 0.)
        {
            if chase.is_some() {
                zombie.tank_chasing = false;
                commands.entity(entity).remove::<(EnemyGoal, Pursuit)>();
            }
            continue;
        }
        let valid = |i: usize| {
            let blocked = match bus.stop {
                Some(Stop::Diner) => matches!(i, 2 | 3 | 6 | 7),
                Some(Stop::Power | Stop::Town) => i == 5,
                _ => false,
            };
            !blocked && !busy[i] && (i >= DOORS) == doors && !(i == FRONT && bus.shape.plow)
        };
        let current = chase
            .as_ref()
            .filter(|c| c.reconsider > 0. && valid(c.slot))
            .map(|c| c.slot);
        let Some(slot) = ram.then_some(FRONT).or(current).or_else(|| {
            (0..COUNT).filter(|&i| valid(i)).min_by(|&a, &b| {
                here.distance_squared(w.slots[a].jump)
                    .total_cmp(&here.distance_squared(w.slots[b].jump))
            })
        }) else {
            continue;
        };
        let open = &w.slots[slot];
        let delta = here - open.approach;
        let reachable = delta.xz().length_squared() <= open.radius.powi(2)
            && delta.y.abs() < 74. * INCH
            && (moving || here.xz().distance_squared(open.jump.xz()) <= (16. * INCH).powi(2));
        if ram || reachable && attached < 6 && zombie.action != EnemyAnimation::Attack {
            let side = if slot >= 5 && slot < FRONT && bus.shape.doors_open {
                if slot == 5 { 'l' } else { 'r' }
            } else if session.random() % 10 > 5 {
                'r'
            } else {
                'l'
            };
            let mut rider = Rider {
                slot,
                side,
                phase: Phase::Jump,
                animation: String::new(),
                anchor: open.bind,
                correction: Vec3::ZERO,
                previous: *body,
                elapsed: 0.,
                piece: 0,
                stuck: 0.,
            };
            let (phase, clip) = if slot >= DOORS {
                (Phase::ThroughDoor, "ai_zombie_bus_jump_door".into())
            } else {
                let crawl = if zombie.crawler() { "crawl_" } else { "" };
                let front = if slot == FRONT { "front_" } else { "" };
                (
                    Phase::Jump,
                    format!("ai_zombie_{crawl}bus_jump_{front}window_to_{side}"),
                )
            };
            rider.start(phase, clip, open.bind, &mut zombie);
            rider.correction =
                here - sample(open.bind, w.clip(&game, &rider.animation), 0.).translation;
            commands
                .entity(entity)
                .remove::<(EnemyGoal, Pursuit)>()
                .insert((rider, BoardingBus, ColliderDisabled));
            attached += 1;
            w.attached += 1;
            busy[slot] = true;
        } else {
            let position = body.transform_point(open.jump) + center;
            commands.entity(entity).insert(EnemyGoal {
                position,
                face: body.transform_point(open.bind.translation),
                radius: 0.,
            });
            zombie.tank_chasing = w.chasing && !zombie.crawler();
            if let Some(mut chase) = chase {
                if chase.slot != slot || chase.reconsider <= 0. {
                    chase.slot = slot;
                    chase.reconsider = 0.6;
                } else {
                    chase.reconsider -= dt;
                }
            } else {
                commands.entity(entity).insert(Pursuit {
                    slot,
                    reconsider: 0.6,
                });
            }
        }
    }
}
