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
    line: &'static str,
    arrivals: BTreeMap<&'static str, u8>,
    power_down: bool,
    cycled: f32,
    idle_index: usize,
    idle_left: f32,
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
    let target = commands
        .spawn((
            ChildOf(id),
            Transform::from_translation(offset.translation + Vec3::Y * 48. * INCH),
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
        line: "idle",
        arrivals: default(),
        power_down: false,
        cycled: 0.,
        idle_index: 0,
        idle_left: 0.,
    }
}

impl Driver {
    pub(super) fn locked(&self) -> bool {
        self.anger
            .is_some_and(|(state, _)| state != Reaction::Spark)
    }
    pub(super) fn line(&mut self, commands: &mut Commands, text: &str, index: u32) {
        if self.power_down {
            return;
        }
        let (line, seconds) = match text {
            "player_enter" => ("ai_zombie_bus_driver_player_enter", 4.6667),
            "player_exit" => ("ai_zombie_bus_driver_player_exit", 4.6667),
            "player_1attack" | "player_2attack" | "player_3attack" | "player_pissed" => {
                ("ai_zombie_bus_driver_idle_dialog_angry", 5.)
            }
            "zombie_roof" | "zombie_attack" | "zombie_enter" => {
                ("ai_zombie_bus_driver_idle_dialog_panicked", 3.3333)
            }
            "doors_open" | "doors_close" => ("ai_zombie_bus_driver_turnback_short_dialog", 2.3333),
            "hint_upgrade" => ("ai_zombie_bus_driver_forward_short_dialog", 2.3333),
            "bridge_collapse" => ("ai_zombie_bus_driver_idle_dialog_focused", 5.8333),
            _ => ("ai_zombie_bus_driver_idle_dialog", 6.6667),
        };
        self.cooldown = seconds;
        self.line = line;
        audio::emit(
            commands,
            format!("vox_bus_{text}_{index}"),
            SoundSource::attached(self.head),
        );
    }
    pub(super) fn arrival(&mut self, commands: &mut Commands, area: &'static str) {
        let visit = self.arrivals.entry(area).or_default();
        *visit = if *visit == 5 { 4 } else { *visit + 1 };
        let name = format!("near_{area}{visit}");
        self.line(commands, &name, 0);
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
            self.idle_index =
                (self.idle_index + 1 + random.random() as usize % (TAKES.len() - 1)) % TAKES.len();
            self.idle_left = TAKES[self.idle_index].1;
        }
        TAKES[self.idle_index].0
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
    let driver = &mut bus.driver;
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
                "maps/zombie/fx_zmb_tranzit_spark_blue_lg_os",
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
        audio::emit(
            &mut commands,
            "evt_zmb_robot_jerk",
            SoundSource::attached(driver.head),
        );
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
        head.play(clip, repeat);
    }
}
