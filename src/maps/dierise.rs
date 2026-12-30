use super::{
    motion::Motion,
    movers::{ScriptAnimation, platform},
    *,
};
use crate::{
    access::ZoneAccess,
    audio::{self, SoundSource},
    gameplay::Session,
    interactions::Usable,
    native_fx::Exploders,
    origins::InteractionAction,
    player::Player,
    stations::{Station, Stations},
};
use avian3d::prelude::Collider;

mod awards;
mod hazards;
mod leapers;
pub(crate) use leapers::spawn_leaper;
mod sliquifier;
pub(crate) use sliquifier::{Goo, GooPool, POOL_LIMIT};
mod tower;
pub(crate) mod whos_who;
pub(super) struct Plugin;

impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        if app.world().get_resource::<MapId>() != Some(&MapId::DieRise) {
            return;
        }
        awards::install(app);
        hazards::install(app);
        leapers::install(app);
        whos_who::install(app);
        app.add_plugins((sliquifier::Plugin, tower::Plugin));
        app.add_systems(
            OnEnter(GameState::StartingSession),
            setup.in_set(SessionSetup::Player),
        )
        .add_systems(
            FixedUpdate,
            (
                (drive, follow)
                    .chain()
                    .before(crate::movement::platforms::SyncPlatforms)
                    .in_set(GameStep::Movement)
                    .run_if(in_state(GameState::Playing)),
                consoles.in_set(UseMap),
            ),
        );
    }
}

#[derive(Component)]
struct Shaft {
    name: String,
    machine: &'static str,
    floors: Vec<Vec3>,
    level: usize,
    next: usize,
    destination: Option<usize>,
    state: State,
    time: f32,
    occupied: f32,
    wait: f32,
    origin: Vec3,
    travel: f32,
    running: Option<Entity>,
    locked: bool,
    closed: Collider,
    open: Collider,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum State {
    Off,
    Idle,
    Warning,
    Depart,
    Moving,
    Broken,
    Reset,
}

#[derive(Component)]
struct Carried {
    shaft: Entity,
    offset: Vec3,
}

#[derive(Component)]
struct Console {
    shaft: Entity,
    level: usize,
}

impl Shaft {
    fn freight(&self) -> bool {
        self.machine == "freight"
    }
    fn set(&mut self, state: State) {
        self.state = state;
        self.time = 0.;
        self.occupied = 0.;
    }
    fn rest(&mut self, session: &mut Session) {
        self.set(State::Idle);
        self.wait = match self.machine {
            "revive" => 15 + session.random() % 10,
            "freight" => 3,
            _ => 5 + session.random() % 15,
        } as f32;
    }
    fn start(&mut self, point: Vec3, next: usize) {
        self.origin = point;
        self.next = next;
        self.travel = if self.freight() {
            3.
        } else {
            point.distance(self.floors[next]) / (100. * INCH)
        };
        self.set(State::Moving);
    }
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    mut effects: ResMut<Exploders>,
    mut machines: Query<
        (Entity, Option<&Usable>, Option<&Station>, &mut Transform),
        Or<(With<Usable>, With<Station>)>,
    >,
) {
    effects.set(9, true);
    let mut green = [
        ("perk.whos_who", "whoswho", -3.),
        ("perk.speed_cola", "speed", 14.),
    ];
    let mut blue = [
        ("perk.mule_kick", "mulekick", 8.),
        ("perk.juggernog", "jugg", 6.),
        ("perk.double_tap", "doubletap", 5.),
        ("pack", "pap", 0.),
    ];
    let split = session.one_in(2);
    green.swap(0, (session.random() % 2) as usize);
    for i in 1..blue.len() {
        blue.swap(i, session.random() as usize % (i + 1));
    }
    let mut green = green.into_iter();
    let mut blue = blue.into_iter();
    let body = "p6_anim_zm_hr_elevator_common";
    let open = game
        .mover_shapes
        .collider(body, |bone| !bone.starts_with("j_door"))
        .expect("lift platform");
    let closed = game
        .mover_shapes
        .collider(body, |_| true)
        .expect("lift doors");
    for s in game
        .sites
        .iter()
        .filter(|s| s.get("script_noteworthy") == "zm_random_machine")
    {
        let name = s.get("script_parameters");
        let body = game.site(&format!("elevator_{name}_body"));
        let mut floors = Vec::new();
        for node in game.site_chain(body) {
            let i = node
                .get("script_location")
                .parse::<usize>()
                .expect("lift stop index");
            assert!(
                i < game.sites.len(),
                "Die Rise shaft {name} has invalid stop {i}"
            );
            floors.resize(floors.len().max(i + 1), Vec3::ZERO);
            floors[i] = node.pose.translation;
            if floors.len() >= 12 {
                break;
            }
        }
        assert!(floors.len() >= 2, "Die Rise shaft {name} missing stops");
        if name != "bldg3c" {
            floors.push(floors[1]);
        }
        let (id, kind, offset) = if s.named("force_quick_revive") {
            ("perk.quick_revive", "revive", 10.)
        } else if name.starts_with("bldg1") {
            green.next().expect("green lift")
        } else {
            blue.next().expect("blue lift")
        };
        let forced = match name {
            "bldg1c" | "bldg3d" => Some(1),
            "bldg3c" => Some(3),
            "bldg3" | "bldg3b" => Some(if (name == "bldg3") == split { 1 } else { 2 }),
            _ => None,
        };
        let level = forced.unwrap_or(0);
        assert!(
            level < floors.len(),
            "Die Rise shaft {name} missing start {level}"
        );
        let mut origin = floors[level];
        if matches!(name, "bldg3" | "bldg3b") && level == 1 {
            origin.y -= 1264. * INCH;
        }
        let mut pose = body.pose;
        pose.translation = origin;
        let stop_count = floors.len();
        let mut shaft = Shaft {
            name: name.into(),
            machine: kind,
            floors,
            level,
            next: level,
            destination: forced.map(|i| i + 1),
            state: State::Off,
            time: 0.,
            occupied: 0.,
            wait: 0.,
            origin,
            travel: 0.,
            running: None,
            locked: kind != "revive",
            open: open.clone(),
            closed: closed.clone(),
        };
        let mut anim = ScriptAnimation::default();
        let collider = if shaft.locked {
            anim.play("v_zombie_elevator_doors_close", false);
            closed.clone()
        } else {
            anim.play("v_zombie_elevator_doors_open", false);
            shaft.rest(&mut session);
            open.clone()
        };
        let elevator = body.spawn(&mut commands, &game, &server);
        commands
            .entity(elevator)
            .insert((pose, platform(collider), shaft, anim));
        let point = game.site(s.get("target"));
        let mut offset = point.pose.translation
            - body.pose.translation
            - body.pose.rotation * Vec3::X * offset * INCH;
        if name == "bldg3b" && kind != "pap" {
            offset.y += 8. * INCH;
        }
        for (e, usable, station, mut t) in &mut machines {
            if usable.is_some_and(
                |u| matches!(&u.source.action,InteractionAction::Perk{perk} if perk.0==id),
            ) || (kind == "pap" && matches!(station, Some(Station::PackAPunch)))
            {
                *t = point.pose;
                t.translation = origin + offset;
                commands.entity(e).insert(Carried {
                    shaft: elevator,
                    offset,
                });
                if kind != "revive" {
                    commands.entity(e).insert(Inaccessible);
                }
                break;
            }
        }
        for button in game
            .sites
            .named("elevator_key_console_trigger")
            .filter(|q| q.get("script_noteworthy") == name)
        {
            let floor: usize = button
                .get("script_parameters")
                .parse()
                .expect("console floor");
            assert!(
                floor < stop_count,
                "Die Rise shaft {name} missing console stop {floor}"
            );
            commands.spawn((
                SessionEntity,
                button.pose,
                Console {
                    shaft: elevator,
                    level: floor,
                },
                UseSite::new("call elevator").disabled(),
            ));
        }
        for indicator in game.sites.named(&format!("elevator_{name}_indicator")) {
            indicator.spawn(&mut commands, &game, &server);
        }
    }
    let freight = game.site("elevator_bldg1a_body");
    let origin = freight.pose.translation;
    let bottom = game.site(freight.get("target")).pose.translation;
    let shape = game
        .mover_shapes
        .collider(freight.model(), |_| true)
        .expect("freight platform");
    let mut animation = ScriptAnimation::default();
    animation.play("v_zombie_elevator_escape_player1_loop", true);
    let id = freight.spawn(&mut commands, &game, &server);
    commands.entity(id).insert((
        platform(shape.clone()),
        animation,
        Shaft {
            name: "bldg1a".into(),
            machine: "freight",
            floors: vec![origin, bottom],
            level: 0,
            next: 0,
            destination: None,
            state: State::Idle,
            time: 0.,
            occupied: 0.,
            wait: 3.,
            origin,
            travel: 3.,
            running: None,
            locked: false,
            open: shape.clone(),
            closed: shape,
        },
    ));
    commands.spawn((
        SessionEntity,
        game.site("escape_pod_key_console_trigger").pose,
        Console {
            shaft: id,
            level: 0,
        },
        UseSite::new("reset freight elevator").disabled(),
    ));
}

fn consoles(
    mut controls: Query<(&Console, &mut UseSite)>,
    mut shafts: Query<&mut Shaft>,
    mut events: MessageReader<Activated>,
    mut assembly: ResMut<Assembly>,
    power: Res<Power>,
) {
    for (button, mut site) in &mut controls {
        let Ok(car) = shafts.get(button.shaft) else {
            continue;
        };
        site.enabled = if car.freight() {
            car.state == State::Broken
        } else {
            power.on
                && car.floors[car.level] != car.floors[button.level]
                && car.destination.is_none()
        };
        if !site.enabled {
            continue;
        }
        if assembly.carrying(Recipe::Keys) {
            site.prompt(
                if car.freight() {
                    "reset freight elevator"
                } else {
                    "call elevator"
                },
                0.,
            );
        } else {
            site.hint("Elevator key required");
        }
    }
    for a in events.read() {
        let Ok((button, site)) = controls.get(a.0) else {
            continue;
        };
        if !site.enabled || assembly.take(Recipe::Keys).is_none() {
            continue;
        }
        let mut car = shafts.get_mut(button.shaft).unwrap();
        if car.freight() {
            car.set(State::Reset);
        } else {
            car.destination = Some(button.level);
        }
    }
}

fn drive(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    power: Res<Power>,
    stations: Res<Stations>,
    game: Res<GameDefinition>,
    mut access: ResMut<ZoneAccess>,
    players: Query<(&Transform, &Player), Without<Shaft>>,
    mut shafts: Query<(Entity, &mut Shaft, &mut Transform, &mut ScriptAnimation)>,
) {
    let Ok((player_pose, player)) = players.single() else {
        return;
    };
    let dt = time.delta_secs();
    let feet = player_pose.translation - Vec3::Y * 0.5 * player.height;
    for (e, mut car, mut t, mut anim) in &mut shafts {
        let local = t.rotation.inverse() * (feet - t.translation) / INCH;
        let inside =
            local.x.abs() < 85. && local.z.abs() < 84. && (-10. ..=120.).contains(&local.y);
        let on_roof =
            local.x.abs() < 98. && local.z.abs() < 98. && (119. ..185.).contains(&local.y);
        let prev = car.time;
        car.time += dt;
        if inside || on_roof {
            car.occupied += dt;
        } else {
            car.occupied = 0.;
        }
        let pos = t.translation;
        let busy = car.machine == "pap" && stations.pack_busy();
        if let Some(target) = car.destination
            && power.on
            && !busy
        {
            car.destination = None;
            if let Some(sound) = car.running.take() {
                audio::fade_out(&mut commands, sound, 0.5);
            }
            let next = target % car.floors.len();
            car.start(pos, next);
        }
        match car.state {
            State::Off if power.on => {
                car.rest(&mut session);
                anim.play("v_zombie_elevator_doors_open", false);
            }
            State::Idle if car.freight() => {
                if inside && car.occupied <= dt {
                    sound(&mut commands, "zmb_esc_pod_bump", pos);
                    crate::native_fx::emit(
                        &mut commands,
                        "maps/zombie_highrise/fx_highrise_elevator_tell",
                        *t,
                    );
                }
                anim.play(
                    if inside {
                        "v_zombie_elevator_escape_player2_loop"
                    } else {
                        "v_zombie_elevator_escape_player1_loop"
                    },
                    true,
                );
                if car.occupied >= 3. && inside {
                    car.start(pos, 1);
                    anim.play("v_zombie_elevator_escape_player4_cablebreak", false);
                    sound(&mut commands, "zmb_esc_pod_break", pos);
                    crate::native_fx::emit(
                        &mut commands,
                        "maps/zombie_highrise/fx_highrise_elevator_sparks",
                        *t,
                    );
                }
            }
            State::Reset if car.time >= 6. => {
                car.start(pos, 0);
                sound(&mut commands, "zmb_elevator_run_start", pos);
            }
            State::Idle if car.time >= car.wait || car.occupied >= 5. => {
                let early = car.occupied >= 5.;
                car.set(State::Warning);
                car.wait = if early { 0. } else { 5. };
                if car.machine == "pap" {
                    car.wait += (1 + session.random() % 2) as f32;
                }
                anim.play(
                    format!(
                        "v_zombie_elevator_doors_{}_banging_before_leaving",
                        car.machine
                    ),
                    true,
                );
                crate::native_fx::emit(
                    &mut commands,
                    "maps/zombie_highrise/fx_highrise_elevator_perk_fast",
                    *t,
                );
            }
            State::Warning if car.time >= car.wait && !busy => {
                let next = (car.level + 1) % car.floors.len();
                car.next = next;
                if next == 0 {
                    car.set(State::Depart);
                    sound(&mut commands, "amb_alarm_bell", pos);
                } else {
                    car.start(pos, next);
                }
            }
            State::Depart if car.time >= 3. && !busy => car.start(pos, 0),
            State::Moving => {
                let duration = car.travel;
                if car.time <= dt && !car.freight() {
                    sound(&mut commands, "zmb_elevator_ding", pos);
                    anim.play("v_zombie_elevator_doors_idle_movement", true);
                }
                if prev < 0.4 && car.time >= 0.4 && (!car.freight() || car.next == 0) {
                    sound(&mut commands, "zmb_elevator_ding", pos);
                    sound(&mut commands, "zmb_elevator_run_start", pos);
                    car.running = Some(audio::emit_loop(
                        &mut commands,
                        "zmb_elevator_run",
                        SoundSource::attached(e),
                    ));
                }
                let ramp = if car.freight() { 0.1 } else { duration * 0.25 };
                let alpha = Motion::new(duration, ramp, ramp).sample(car.time);
                let to = car.floors[car.next];
                t.translation = car.origin.lerp(to, alpha);
                if car.time >= duration {
                    t.translation = to;
                    if let Some(sound) = car.running.take() {
                        audio::fade_out(&mut commands, sound, 0.5);
                        audio::emit(
                            &mut commands,
                            "zmb_elevator_run_stop",
                            SoundSource::attached(e),
                        );
                    }
                    car.level = car.next;
                    if car.freight() && car.level == 1 {
                        car.set(State::Broken);
                        access.set_flag(&game.content, &game.access, "escape_pod_needs_reset");
                        sound(&mut commands, "zmb_esc_pod_crash", to);
                        crate::native_fx::emit(
                            &mut commands,
                            "maps/zombie_highrise/fx_highrise_elevator_impact",
                            *t,
                        );
                        crate::native_fx::emit(
                            &mut commands,
                            "maps/zombie_highrise/fx_highrise_elevator_light",
                            *t,
                        );
                    } else {
                        if car.freight() {
                            access.flags.remove("escape_pod_needs_reset");
                        } else {
                            anim.play("v_zombie_elevator_doors_open", false);
                            crate::native_fx::emit(
                                &mut commands,
                                "maps/zombie_highrise/fx_highrise_elevator_perk_slow",
                                *t,
                            );
                        }
                        car.rest(&mut session);
                        sound(&mut commands, "zmb_elevator_ding", to);
                    }
                }
            }
            _ => {}
        }
        let locked = matches!(car.state, State::Moving | State::Off | State::Depart);
        if locked != car.locked {
            car.locked = locked;
            commands.entity(e).insert(if locked {
                car.closed.clone()
            } else {
                car.open.clone()
            });
        }
    }
}

fn follow(
    mut commands: Commands,
    shafts: Query<(&Shaft, &Transform)>,
    mut riders: Query<(Entity, &Carried, &mut Transform, Has<Inaccessible>), Without<Shaft>>,
) {
    for (entity, rider, mut pose, locked) in &mut riders {
        let Ok((car, t)) = shafts.get(rider.shaft) else {
            continue;
        };
        pose.translation = t.translation + rider.offset;
        if locked != car.locked {
            if car.locked {
                commands.entity(entity).insert(Inaccessible);
            } else {
                commands.entity(entity).remove::<Inaccessible>();
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    awards::inspect(world, result);
    leapers::inspect(world, result);
    whos_who::inspect(world, result);
    sliquifier::inspect(world, result);
    tower::inspect(world, result);
    result["elevators"] = json!(
        world
            .query::<(Entity, &Shaft, &Transform)>()
            .iter(world)
            .map(
                |(e, s, t)| json!({"entity":e.to_bits(),"shaft":s.name,"floor":s.level,
            "next":s.next,"state":format!("{:?}",s.state),"machine":s.machine,
            "position":t.translation.to_array(),"duration":s.travel,"elapsed":s.time,
            "stops":s.floors.iter().map(|p|p.to_array()).collect::<Vec<_>>()})
            )
            .collect::<Vec<_>>()
    );
}
