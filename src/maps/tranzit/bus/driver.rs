use super::*;
use crate::actions::Rumble;
use std::collections::BTreeMap;

pub(super) struct Driver {
    head: Entity,
    target: Entity,
    pub hits: u8,
    hit_due: f32,
    reset: f32,
    choke: f32,
    pub skip: bool,
    anger: Option<(Reaction, f32)>,
    pub cooldown: f32,
    speech: Option<Entity>,
    line: &'static str,
    arrivals: BTreeMap<&'static str, u8>,
    power_down: bool,
    cycled: f32,
    idle_index: usize,
    idle_left: f32,
    clock: MotorSounds,
    hints: [Vec3; 3],
    hint_left: f32,
    target_offset: Transform,
    danger: bool,
    focused: bool,
    threats: [u32; 4],
    stops: BTreeMap<String, u8>,
    passenger_lock: f32,
    cooldowns: [f32; 7],
    safe: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Reaction {
    Spark,
    Throw,
    Shove,
    Slam,
    Warn,
    Unlock,
}

pub(super) fn spawn(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    id: Entity,
    bus: &Transform,
) -> Driver {
    let source = game.site("bus_driver_head");
    let mut offset = source.pose;
    offset.translation = local(bus, source.pose.translation);
    offset.rotation = bus.rotation.inverse() * offset.rotation;
    let head = prop(commands, game, server, source.model(), offset);
    commands
        .entity(head)
        .insert((ChildOf(id), ScriptAnimation::default()));
    let target_offset = Transform::from_translation(offset.translation + Vec3::Y * 48. * INCH);
    let target = commands
        .spawn((
            SessionEntity,
            bus.mul_transform(target_offset),
            blast_target(),
            shootable(
                Collider::cuboid(24. * INCH, 49. * INCH, 26. * INCH),
                EnvironmentOwner::Vehicle,
            ),
        ))
        .id();
    Driver {
        head,
        target,
        hits: 0,
        hit_due: 0.,
        reset: 0.,
        choke: 0.,
        skip: false,
        anger: None,
        cooldown: 0.,
        speech: None,
        line: "idle",
        arrivals: default(),
        power_down: false,
        cycled: 0.,
        idle_index: 0,
        idle_left: 0.,
        clock: default(),
        hints: [
            "bus_ladder_trigger",
            "trigger_plow",
            "bus_hatch_bottom_trigger",
        ]
        .map(|name| local(bus, game.site(name).pose.translation)),
        target_offset,
        hint_left: 0.,
        danger: false,
        focused: false,
        threats: [0; 4],
        stops: default(),
        passenger_lock: 0.,
        cooldowns: [0.; 7],
        safe: 0.,
    }
}

impl Driver {
    pub(super) fn locked(&self) -> bool {
        self.anger
            .is_some_and(|(state, _)| state != Reaction::Spark)
    }
    pub(super) fn line(&mut self, commands: &mut Commands, text: &str, index: u32) {
        // A door line can outlast the turn-back animation by several seconds.
        if self.power_down
            || self.cooldown > 0.
            || self
                .speech
                .is_some_and(|voice| commands.get_entity(voice).is_ok())
        {
            return;
        }
        let (line, seconds) = match text {
            "player_enter" => ("ai_zombie_bus_driver_player_enter", 4.6667),
            "player_exit" => ("ai_zombie_bus_driver_player_exit", 4.6667),
            "player_1attack" | "player_2attack" | "player_3attack" | "player_pissed" => {
                ("ai_zombie_bus_driver_idle_dialog_angry", 5.)
            }
            "zombie_attack" => ("ai_zombie_bus_driver_idle_dialog_angry", 5.),
            _ if self.focused => ("ai_zombie_bus_driver_idle_dialog_focused", 5.8333),
            _ if self.danger => ("ai_zombie_bus_driver_idle_dialog_panicked", 3.3333),
            "zombie_roof" | "zombie_enter" => ("ai_zombie_bus_driver_idle_dialog_panicked", 3.3333),
            "doors_open" | "doors_close" => ("ai_zombie_bus_driver_turnback_short_dialog", 2.3333),
            "hint_upgrade" => ("ai_zombie_bus_driver_forward_short_dialog", 2.3333),
            "bridge_collapse" => ("ai_zombie_bus_driver_idle_dialog_focused", 5.8333),
            _ => ("ai_zombie_bus_driver_idle_dialog", 6.6667),
        };
        self.cooldown = seconds;
        self.line = line;
        self.speech = Some(audio::emit(
            commands,
            format!("vox_bus_{text}_{index}"),
            SoundSource::attached(self.head),
        ));
    }
    pub(super) fn arrival(&mut self, commands: &mut Commands, area: &'static str) {
        let visit = self.arrivals.entry(area).or_default();
        *visit = if *visit == 5 { 4 } else { *visit + 1 };
        let name = format!("near_{area}{visit}");
        self.line(commands, &name, 0);
    }
    pub(super) fn location(
        &mut self,
        commands: &mut Commands,
        session: &mut Session,
        rider: Entity,
        cue: String,
    ) {
        if self.danger && session.character != 1 {
            return;
        }
        let line = if cue.starts_with("map_in") {
            let count = self.stops.entry(cue.clone()).or_default();
            *count = (*count + 1).min(4);
            format!("{cue}{count}")
        } else if session.random() % 100 > 75 {
            "bus_ride".into()
        } else {
            cue
        };
        if session.random() % 100 < 25 {
            audio::voice(commands, &line, rider);
        }
    }
    pub(super) fn threats(
        &mut self,
        commands: &mut Commands,
        session: &mut Session,
        counts: [u32; 4],
        near: bool,
        chasing: u32,
        passenger: Option<Entity>,
        dt: f32,
    ) {
        // zm_transit_bus::busupdatenearzombies, busthink, do_player_bus_zombie_vox.
        let old = std::mem::replace(&mut self.threats, counts);
        self.focused = near && counts == [0; 4];
        self.danger = near || counts != [0; 4];
        if self.danger || passenger.is_none() {
            self.safe = 0.;
        } else {
            self.safe += dt;
        }
        self.passenger_lock = (self.passenger_lock - dt).max(0.);
        for timer in &mut self.cooldowns {
            *timer = (*timer - dt).max(0.);
        }
        let mut comment = None;
        for (i, (current, before)) in counts.into_iter().zip(old).enumerate() {
            if current == 0 || current == before || i != 0 && current < before {
                continue;
            }
            let warning = match i {
                0 if matches!(current, 1 | 4 | 8) && session.random() % 100 < 20 => {
                    Some("zombie_enter")
                }
                1 if matches!(current, 1 | 3 | 5) && session.random() % 100 < 35 => {
                    Some("zombie_attack")
                }
                2 if matches!(current, 1 | 4 | 8) && session.random() % 100 < 35 => {
                    Some("zombie_roof")
                }
                _ => None,
            };
            if let Some(cue) = warning {
                if self.cooldown <= 0. && !self.power_down {
                    self.line(commands, cue, session.random() % 5);
                }
            } else if i != 3 || matches!(current, 1 | 3) {
                comment.get_or_insert(i);
            }
        }
        if chasing > 2 {
            comment.get_or_insert(4);
        }
        if self.safe >= 4.1 {
            self.safe -= 4.1;
            comment.get_or_insert(5);
        }
        let (Some(index), Some(owner)) = (comment, passenger) else {
            return;
        };
        self.comment(commands, session, owner, index);
    }
    pub(super) fn arriving(
        &mut self,
        commands: &mut Commands,
        session: &mut Session,
        owner: Entity,
    ) {
        self.comment(commands, session, owner, 6);
    }
    fn comment(
        &mut self,
        commands: &mut Commands,
        session: &mut Session,
        owner: Entity,
        index: usize,
    ) {
        if self.passenger_lock > 0. {
            return;
        }
        self.passenger_lock = 10.;
        let (cue, chance) = [
            ("bus_zom_ent", 25),
            ("bus_zom_atk", 25),
            ("bus_zom_roof", 25),
            ("bus_zom_climb", 30),
            ("bus_zom_chase", 15),
            ("bus_zom_none", 40),
            ("bus_stop", 10),
        ][index];
        if self.cooldowns[index] <= 0. && session.random() % 100 < chance {
            audio::voice(commands, cue, owner);
            self.cooldowns[index] = if index == 5 { 60. } else { 30. };
        }
    }

    fn idle(&mut self, dt: f32, random: &mut Session) -> &'static str {
        const TAKES: [(&str, f32); 9] = [
            ("ai_zombie_bus_driver_idle", 2.5667),
            ("ai_zombie_bus_driver_idle_a", 2.1667),
            ("ai_zombie_bus_driver_idle_b", 2.),
            ("ai_zombie_bus_driver_idle_c", 2.1667),
            ("ai_zombie_bus_driver_idle_d", 2.3333),
            ("ai_zombie_bus_driver_idle_twitch_a", 4.5),
            ("ai_zombie_bus_driver_idle_twitch_b", 4.6667),
            ("ai_zombie_bus_driver_idle_twitch_focused", 5.8333),
            ("ai_zombie_bus_driver_idle_twitch_panicked", 3.3333),
        ];
        self.idle_left -= dt;
        if self.idle_left <= 0. {
            let index = if self.danger {
                5 + random.random() as usize % 4
            } else if random.random() % 100 > 90 {
                5 + random.random() as usize % 2
            } else {
                random.random() as usize % 5
            };
            self.idle_index = if index == self.idle_index { 0 } else { index };
            self.idle_left = TAKES[self.idle_index].1;
        }
        TAKES[self.idle_index].0
    }
}

#[derive(Default)]
struct MotorSounds {
    clip: &'static str,
    events: &'static [(f32, &'static str)],
    elapsed: f32,
}
impl MotorSounds {
    fn update(&mut self, commands: &mut Commands, head: Entity, clip: &'static str, dt: f32) {
        const J: &str = "evt_zmb_robot_jerk";
        const H: &str = "evt_zmb_robot_hat";
        const S: &str = "evt_zmb_robot_spin";
        if clip != self.clip {
            self.clip = clip;
            self.elapsed = 0.;
            // sndspeakinganimaudio and sndplaydriveranimsnd are sequences of
            // individual server waits, including two simultaneous events.
            self.events = match clip {
                "ai_zombie_bus_driver_idle_dialog" => &[(0.4, J), (2.4, J), (2.25, J), (1.1, J)],
                "ai_zombie_bus_driver_idle_dialog_angry" => &[(0.31, J), (3.55, J)],
                "ai_zombie_bus_driver_idle_dialog_focused" => &[(0.18, J), (4.83, J)],
                "ai_zombie_bus_driver_idle_dialog_panicked" => {
                    &[(0.23, J), (0.77, J), (1.4, J), (0.15, S), (0.53, H)]
                }
                "ai_zombie_bus_driver_player_enter" => &[(0.3, J), (3.64, J)],
                "ai_zombie_bus_driver_player_exit" => &[(0.38, J), (3.4, J)],
                "ai_zombie_bus_driver_turnback_short_dialog" => &[(0.3, J)],
                "ai_zombie_bus_driver_idle_twitch_a" => {
                    &[(0.55, J), (1.2, H), (0.79, S), (1.1, H), (0., S)]
                }
                "ai_zombie_bus_driver_idle_twitch_focused" => &[(0.25, J), (4.8, J)],
                "ai_zombie_bus_driver_idle_twitch_panicked" => {
                    &[(0.31, J), (0.79, J), (1.3, J), (0.18, S), (0.52, H)]
                }
                "ai_zombie_bus_driver_idle_twitch_b" => {
                    &[(0.22, H), (1.06, S), (1.05, H), (1.07, S), (0.59, H)]
                }
                "ai_zombie_bus_driver_idle_d" => &[(0.24, S), (1.04, H)],
                "ai_zombie_bus_driver_emp_powerdown" => &[(0.1, J), (0.9, J)],
                "ai_zombie_bus_driver_emp_powerup" => &[(0.63, J)],
                _ => &[],
            };
        }
        self.elapsed += dt;
        while let Some((&(delay, cue), rest)) = self.events.split_first() {
            let delay = motion::wait(delay);
            if self.elapsed + 1e-5 < delay {
                break;
            }
            self.elapsed -= delay;
            self.events = rest;
            audio::emit(commands, cue, SoundSource::attached(head));
        }
    }
}

pub(super) fn target(
    buses: Query<(&Bus, &Transform)>,
    mut targets: Query<&mut Transform, (With<ShootableEnvironment>, Without<Bus>)>,
) {
    if let Ok((bus, pose)) = buses.single()
        && let Ok(mut target) = targets.get_mut(bus.driver.target)
    {
        *target = pose.mul_transform(bus.driver.target_offset);
    }
}

pub(super) fn respond(
    mut commands: Commands,
    mut hits: MessageReader<EnvironmentalHit>,
    mut session: ResMut<Session>,
    mut buses: Query<(&mut Bus, &Transform)>,
    mut players: Query<(&mut Player, &Transform)>,
    mut shakes: MessageWriter<Rumble>,
    on: Res<OnBus>,
    time: Res<Time<Fixed>>,
) {
    let Ok((mut bus, pose)) = buses.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    let fitted = [bus.shape.ladder, bus.shape.plow, bus.shape.hatch];
    let reached = bus.visits[0] > 0;
    let driver = &mut bus.driver;
    driver.hint_left -= dt;
    if reached
        && driver.hint_left <= 0.
        && !driver.power_down
        && driver.cooldown <= 0.
        && let Ok((player, body)) = players.single_mut()
    {
        let feet = local(pose, body.translation - Vec3::Y * player.height * 0.5);
        for index in [1, 0, 2] {
            if fitted[index] || (index == 2) != on.0 {
                continue;
            }
            let radius = if index == 2 { 72. } else { 96. };
            if feet.distance_squared(driver.hints[index]) < (radius * INCH).powi(2) {
                driver.line(&mut commands, "hint_upgrade", index as u32);
                driver.hint_left = 60.;
                break;
            }
        }
    }
    driver.cooldown = (driver.cooldown - dt).max(0.);
    driver.choke = (driver.choke - dt).max(0.);
    driver.reset = (driver.reset - dt).max(0.);
    if driver.reset <= 0. {
        driver.hits = 0;
    }
    if hits.read().any(|hit| hit.target == driver.target) && driver.hit_due <= 0. {
        driver.hit_due = 1.;
    }
    if driver.hit_due > 0. {
        driver.hit_due -= dt;
        if driver.hit_due <= 0.
            && driver.choke <= 0.
            && !driver.power_down
            && driver.cooldown <= 0.
            && driver.anger.is_none()
        {
            if driver.hits == 0 {
                driver.reset = 60.;
            }
            driver.hits += 1;
            driver.choke = 10.;
            driver.line(
                &mut commands,
                &format!("player_{}attack", driver.hits),
                session.random() % 3,
            );
            if driver.hits == 3 {
                driver.hits = 0;
                driver.anger = Some((Reaction::Spark, 5.5));
            }
        }
    }
    let Some((reaction, left)) = driver.anger else {
        return;
    };
    if left > dt {
        driver.anger = Some((reaction, left - dt));
        return;
    }
    let head = driver.head;
    bus.driver.anger = match reaction {
        Reaction::Spark => {
            native_fx::attach(
                &mut commands,
                "env/electrical/fx_elec_wire_spark_burst",
                head,
                Transform::from_translation(inches(0., 0., 48.)),
            );
            let skip = session.random() % 100 > 50;
            bus.driver.skip |= skip;
            bus.driver
                .line(&mut commands, "player_pissed", u32::from(!skip));
            let already_open = bus.opened;
            if !already_open {
                bus.toggle_doors(&mut commands)
            }
            Some((Reaction::Throw, if already_open { 0. } else { 1.25 }))
        }
        Reaction::Throw => {
            native_fx::attach(
                &mut commands,
                "maps/zombie/fx_zmb_tranzit_wind_turbine_on",
                head,
                Transform::from_translation(inches(0., 0., 48.)),
            );
            Some((Reaction::Shove, 0.25))
        }
        Reaction::Shove => {
            bus.sfx(&mut commands, "zmb_powerup_grabbed");
            if on.0
                && let Ok((mut player, player_pose)) = players.single_mut()
            {
                player.velocity = pose.rotation * inches(0., -900., 0.);
                shakes.write(Rumble {
                    origin: player_pose.translation,
                    radius: 256. * INCH,
                    seconds: 1.,
                    strength: 0.25,
                });
            }
            Some((Reaction::Slam, 1.25))
        }
        Reaction::Slam => {
            if bus.opened {
                bus.toggle_doors(&mut commands)
            }
            Some((Reaction::Warn, 3.5))
        }
        Reaction::Warn => {
            bus.driver.line(&mut commands, "player_pissed", 2);
            Some((Reaction::Unlock, 28.))
        }
        Reaction::Unlock => None,
    };
}

pub(super) fn animate(
    mut commands: Commands,
    mut buses: Query<&mut Bus>,
    mut anim: Query<&mut ScriptAnimation>,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
) {
    let Ok(mut bus) = buses.single_mut() else {
        return;
    };
    if let Ok(mut door) = anim.get_mut(bus.id) {
        let moving = bus.door_cd > 0.;
        door.play(
            match (bus.opened, moving) {
                (true, true) => "v_zombie_bus_all_doors_open",
                (false, true) => "v_zombie_bus_all_doors_close",
                (true, false) => "v_zombie_bus_all_doors_idle_open",
                (false, false) => "v_zombie_bus_all_doors_idle_closed",
            },
            !moving,
        );
    }
    if let Ok(mut interior) = anim.get_mut(bus.interior) {
        let rolling = bus.stop.is_none() && bus.emp <= 0.;
        let idle = rolling && bus.moving_for >= 1.;
        let clip = if idle {
            "fxanim_zom_bus_interior_idle_anim"
        } else if rolling {
            "fxanim_zom_bus_interior_start_anim"
        } else {
            "fxanim_zom_bus_interior_end_anim"
        };
        interior.play(clip, idle);
    }
    let emp = bus.emp > 0. || bus.emp_pending > 0.;
    let driver = &mut bus.driver;
    if driver.power_down != emp {
        driver.power_down = emp;
        driver.cycled = 1.6667;
        driver.idle_left = 0.;
    }
    let dt = time.delta_secs();
    driver.cycled = (driver.cycled - dt).max(0.);
    if let Ok(mut head) = anim.get_mut(driver.head) {
        let (clip, repeat) = if emp {
            if driver.cycled > 0. {
                ("ai_zombie_bus_driver_emp_powerdown", false)
            } else {
                ("ai_zombie_bus_driver_emp_powerdown_idle", true)
            }
        } else if driver.cycled > 0. {
            ("ai_zombie_bus_driver_emp_powerup", false)
        } else if driver.cooldown > 0. {
            (driver.line, false)
        } else {
            (driver.idle(dt, &mut session), true)
        };
        let owner = driver.head;
        driver.clock.update(&mut commands, owner, clip, dt);
        head.play(clip, repeat);
    }
}
