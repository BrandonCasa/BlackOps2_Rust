//! The prisoner is an ally with his own script state. He does not count
//! towards a wave, acquire combat aggro or share the zombie damage route.
use super::*;
use crate::{
    damage::{DamageQueue, Impact, ImpactSource},
    gameplay::{Navigation, Zombie},
    interactions::InteractionFocus,
    life::{LifeState, Vitality},
    origins::{AnimationDefinition, DamageCategory},
    player::MotionShape,
    weapons::HitRegion,
};
use avian3d::prelude::{MoveAndSlide, ShapeCastConfig, SpatialQuery};
use town::Supplies;

mod jobs;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Town>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(SessionSetup::Player),
            )
            .add_systems(Update, sockets.run_if(in_state(GameState::Playing)))
            .add_systems(
                FixedUpdate,
                (
                    prompts
                        .before(crate::interactions::SelectInteraction)
                        .after(GameStep::Movement),
                    (gifts, rewind).chain().in_set(UseMap),
                    (decide, jobs::work, travel, animate)
                        .chain()
                        .in_set(GameStep::EnemyIntent),
                    (react, collide, jobs::carry)
                        .chain()
                        .in_set(GameStep::Rewards),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

const RADIUS: f32 = 15. * INCH;
const HALF: f32 = 36.5 * INCH;
const CONTEXT: f32 = 180. * INCH;

#[derive(Component)]
struct Lock;

#[derive(Component)]
struct Barricade {
    zone: String,
    flag: String,
    target: String,
    pieces: Vec<Entity>,
    inward: Vec3,
    blast: Option<u32>,
    volume: Volume,
}

#[derive(Resource, Default)]
pub(super) struct Town {
    door: Option<(Entity, Transform, String)>,
    open: bool,
    cell: Transform,
    roam: Vec<Vec3>,
    routes: [Vec<(Vec3, Vec3)>; 2],
    clips: BTreeMap<String, usize>,
    pub(super) broken: Vec<String>,
    charges: u32,
    pub(super) sweets: u32,
    rescues: u32,
    protects: u32,
    kills: u32,
    tasks: Vec<&'static str>,
}

impl Town {
    fn door(&mut self, commands: &mut Commands, brushes: &mut Brushes, opened: bool) {
        let Some((entity, pose, clip)) = self.door.as_ref() else {
            return;
        };
        self.open = opened;
        let (track, alias) = if opened {
            (
                "o_zombie_sloth_idle_jail_2_cower_door",
                "zmb_jail_door_open",
            )
        } else {
            ("o_zombie_sloth_cower_2_close_door", "zmb_jail_door_close")
        };
        brushes.show(commands, clip, false, !opened);
        let mut anim = ScriptAnimation::default();
        anim.play(track, false);
        commands.entity(*entity).insert(anim);
        sound(commands, alias, pose.translation);
        if opened {
            self.rescues += 1;
        }
    }

    fn clip<'a>(&self, game: &'a GameDefinition, name: &str) -> &'a AnimationDefinition {
        &game.content.animations[self.clips[name]]
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Mood {
    Locked,
    Opening,
    Cower,
    Follow,
    Waiting,
    Roam,
    Drinking,
    Aiming,
    Rush,
    Break,
    Crash,
    Eating,
    Job,
    Protect,
    Dance,
    Vomit,
    Retreat,
    Home,
    Closing,
}

#[derive(Component)]
pub(super) struct Sloth {
    mood: Mood,
    clip: &'static str,
    previous: &'static str,
    elapsed: f32,
    frame: f32,
    looping: bool,
    goal: Option<Vec3>,
    waypoint: Vec3,
    next: f32,
    stuck: f32,
    vertical: f32,
    body: Collider,
    speed: f32,
    pub(super) slowed: f32,
    injury: f32,
    run: f32,
    hits: u8,
    start: Vec3,
    heading: Vec3,
    reward: Option<Entity>,
    hand: Option<Entity>,
    eye: Option<Entity>,
    held: Option<Entity>,
    mouth: Option<Entity>,
    pub(super) defending: bool,
    pub(super) captive: Option<Entity>,
    job: Option<jobs::Job>,
    carry: Vec<Part>,
    attack: f32,
    attacked: bool,

    frightened: bool,
}

impl Sloth {
    fn phase(&mut self, mood: Mood) {
        self.mood = mood;
        self.elapsed = 0.;
        self.goal = None;
        self.next = 0.;
        self.stuck = 0.;
        self.attack = 0.;
        self.attacked = false;
        self.defending = matches!(mood, Mood::Protect | Mood::Dance);
    }
    fn play(&mut self, clip: &'static str, looping: bool) {
        if self.clip != clip || self.looping != looping {
            self.clip = clip;
            self.frame = 0.;
            self.looping = looping;
        }
    }
    fn idle(&mut self, clip: &'static str) {
        self.goal = None;
        self.play(clip, true);
    }
    fn walk(&mut self, goal: Vec3, clip: &'static str, speed: f32) {
        self.goal = Some(goal);
        self.speed = speed * INCH;
        self.play(clip, true);
    }
    fn stop_holding(&mut self, commands: &mut Commands) {
        if let Some(e) = self.held.take() {
            commands.entity(e).try_despawn();
        }
        if let Some(e) = self.mouth.take() {
            native_fx::stop(commands, e);
        }
    }
    fn give(
        &mut self,
        commands: &mut Commands,
        game: &GameDefinition,
        server: &AssetServer,
        model: &str,
        fx: &str,
        entity: Entity,
    ) {
        self.stop_holding(commands);
        let e = prop(commands, game, server, model, Transform::IDENTITY);
        if let Some(hand) = self.hand {
            commands.entity(e).insert(ChildOf(hand));
        } else {
            commands
                .entity(e)
                .insert((ChildOf(entity), Transform::from_xyz(0.24, 1.18, 0.32)));
        }
        self.held = Some(e);
        let (joint, offset) = self
            .eye
            .map_or((entity, Transform::from_xyz(0., 1.8, 0.)), |joint| {
                (joint, Transform::IDENTITY)
            });
        self.mouth = Some(native_fx::attach(commands, fx, joint, offset));
    }
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut town: ResMut<Town>,
) {
    let door = game.site("sloth_cell_door");
    let door_model = door.spawn(&mut commands, &game, &server);
    commands
        .entity(door_model)
        .insert(ScriptAnimation::default());
    let cell = game.site("sloth_idle_pos");
    let cell_pose = cell.pose;
    *town = Town {
        door: Some((door_model, door.pose, door.get("target").into())),
        cell: cell_pose,
        roam: sites(&game, "sloth_roam")
            .map(|s| s.pose.translation)
            .collect(),
        routes: [
            ("sloth_to_maze_begin", "sloth_to_maze_end"),
            ("sloth_from_maze_begin", "sloth_from_maze_end"),
        ]
        .map(|(a, b)| {
            sites(&game, a)
                .zip(sites(&game, b))
                .map(|(u, v)| (u.pose.translation, v.pose.translation))
                .collect()
        }),
        clips: game
            .content
            .animations
            .iter()
            .enumerate()
            .filter_map(|(i, clip)| {
                clip.id
                    .0
                    .strip_prefix("animation.c_zom_buried_sloth_fb.ai_zombie_sloth_")
                    .map(|s| (s.into(), i))
            })
            .collect(),
        ..default()
    };
    let mut key = UseSite::new("").disabled();
    key.reach = 47. * INCH;
    commands.spawn((
        SessionEntity,
        game.site("cell_door_trigger").pose,
        key,
        Lock,
    ));
    let mut prompt = UseSite::new("").disabled();
    prompt.reach = 96. * INCH;
    prompt.offset = Vec3::new(32., 35., 0.) * INCH;
    let body = Collider::capsule(RADIUS, 2. * (HALF - RADIUS));
    let hit = Collider::compound(vec![(Vec3::Y * HALF, Quat::IDENTITY, body.clone())]);
    let e = prop(
        &mut commands,
        &game,
        &server,
        "c_zom_buried_sloth_fb",
        cell_pose,
    );
    commands.entity(e).insert((
        damage_shape(cell_pose, hit, cell),
        prompt,
        ScriptAnimation::default(),
        Sloth {
            mood: Mood::Locked,
            clip: "idle_jail",
            previous: "",
            elapsed: 0.,
            frame: 0.,
            looping: true,
            goal: None,
            waypoint: Vec3::ZERO,
            next: 0.,
            stuck: 0.,
            vertical: 0.,
            body,
            speed: 0.,
            slowed: 0.,
            injury: 0.,
            run: 0.,
            hits: 0,
            start: cell_pose.translation,
            heading: Vec3::Z,
            reward: None,
            hand: None,
            eye: None,
            held: None,
            mouth: None,
            defending: false,
            captive: None,
            job: None,
            carry: Vec::new(),
            attack: 0.,
            attacked: false,
            frightened: false,
        },
    ));
    for site in sites(&game, "sloth_barricade") {
        let target = site.get("target");
        let fountain = site.get("script_noteworthy") == "courtyard_fountain";
        let pieces = sites(&game, target)
            .filter(|s| s.class() == "script_model")
            .map(|s| s.spawn(&mut commands, &game, &server))
            .collect();
        let volume = if fountain {
            let h = site.get("height").parse::<f32>().unwrap() * INCH;
            let r = site.get("radius").parse::<f32>().unwrap() * INCH;
            Volume {
                pose: site
                    .pose
                    .with_translation(site.pose.translation + Vec3::Y * h * 0.5),
                shape: Collider::cylinder(r, h),
            }
        } else {
            Volume::new(site)
        };
        commands.spawn((
            SessionEntity,
            Barricade {
                target: target.into(),
                pieces,
                zone: if fountain {
                    "fountain"
                } else {
                    site.get("script_location")
                }
                .into(),
                flag: if fountain {
                    "courtyard_fountain_open"
                } else {
                    site.get("script_flag")
                }
                .into(),
                inward: site.pose.rotation * Vec3::NEG_X,
                volume,
                blast: site.get("script_int").parse().ok(),
            },
        ));
    }
}

fn sockets(
    mut actor: Query<(Entity, &mut Sloth, &crate::animation::SceneClips)>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Ok((e, mut actor, clips)) = actor.single_mut() else {
        return;
    };
    if !clips.ready || actor.hand.is_some() {
        return;
    }
    for child in children.iter_descendants(e) {
        let Ok(name) = names.get(child) else { continue };
        match name.as_str() {
            "tag_weapon_right" => actor.hand = Some(child),
            "tag_eye" => actor.eye = Some(child),
            _ => {}
        }
    }
}

fn face(pose: &mut Transform, delta: Vec3) {
    if delta.xz().length_squared() > 0.00001 {
        pose.rotation = Quat::from_rotation_y((-delta.z).atan2(delta.x));
    }
}

fn prompts(
    players: Query<(&Player, &Transform)>,
    assembly: Res<Assembly>,
    town: Res<Town>,
    focus: Res<InteractionFocus>,
    mut lock: Query<&mut UseSite, (With<Lock>, Without<Sloth>)>,
    mut actors: Query<(Entity, &Transform, &Sloth, &mut UseSite)>,
) {
    let Ok((player, pp)) = players.single() else {
        return;
    };
    let Ok((e, pose, actor, mut gift)) = actors.single_mut() else {
        return;
    };
    if let Ok(mut latch) = lock.single_mut() {
        if town.open {
            latch.enabled = false;
        } else if assembly.carrying(Recipe::Keys) {
            if latch.hint || !latch.enabled {
                latch.prompt("unlock the cell", 3.);
            }
        } else if !latch.hint || !latch.enabled {
            latch.hint("A key is required");
        }
    }
    let item = assembly.held[1].as_ref().map(|p| p.recipe);
    let delta = (pp.translation - pose.translation)
        .with_y(0.)
        .normalize_or_zero();
    let dot = if focus.target == Some(e) && focus.progress > 0. {
        0.7
    } else {
        0.75
    };
    let facing = delta.dot(pose.rotation * Vec3::X) >= dot
        && -delta.dot(forward(player).with_y(0.).normalize_or_zero()) >= dot;
    if town.open
        && facing
        && matches!(
            actor.mood,
            Mood::Cower | Mood::Follow | Mood::Waiting | Mood::Roam | Mood::Home
        )
        && let Some(kind @ (Recipe::Booze | Recipe::Candy)) = item
    {
        let label = if kind == Recipe::Candy {
            "give candy"
        } else {
            "give booze"
        };
        if !gift.enabled || gift.prompt != label {
            gift.prompt(label, 0.75);
        }
    } else if gift.enabled {
        gift.enabled = false;
    }
}

fn assist(
    origin: Vec3,
    aim: Vec3,
    loose: bool,
    barriers: &Query<(Entity, &Barricade)>,
) -> Option<(Entity, Vec3)> {
    let forward = aim.with_y(0.).normalize_or_zero();
    barriers
        .iter()
        .filter_map(|(e, b)| {
            if b.zone == "fountain" {
                return None;
            }
            let to = (b.volume.pose.translation - origin).with_y(0.);
            let distance = to.length();
            if distance > 900. * INCH
                || forward.dot(b.inward) < 0.707
                || to.normalize_or_zero().dot(b.inward) < 0.707
            {
                return None;
            }
            let nearest = forward * to.dot(forward).clamp(0., 2. * distance);
            let d = nearest.distance_squared(to);
            if !loose && d > (100. * INCH).powi(2) {
                return None;
            }
            Some((d, e, b.volume.pose.translation))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, e, p)| (e, p))
}

fn gifts(
    mut commands: Commands,
    mut events: MessageReader<Activated>,
    locks: Query<(), With<Lock>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    access: Res<ZoneAccess>,
    mut stock: ResMut<Supplies>,
    mut inventory: ResMut<Assembly>,
    mut town: ResMut<Town>,
    mut brushes: ResMut<Brushes>,
    barriers: Query<(Entity, &Barricade)>,
    players: Query<(&Player, &Transform)>,
    mut actors: Query<(Entity, &Transform, &mut Sloth)>,
) {
    let Ok((player, pp)) = players.single() else {
        return;
    };
    let Ok((entity, pose, mut actor)) = actors.single_mut() else {
        return;
    };
    for &Activated(e) in events.read() {
        if locks.contains(e) && !town.open && inventory.take(Recipe::Keys).is_some() {
            town.door(&mut commands, &mut brushes, true);
            actor.phase(Mood::Opening);
            actor.play("idle_jail_2_cower", false);
            continue;
        }
        if entity != e || !town.open {
            continue;
        }
        if let Some(item) = inventory.take(Recipe::Booze) {
            let back = -(pose.rotation * Vec3::X);
            let target = assist(pose.translation, back, false, &barriers)
                .or_else(|| assist(pp.translation, forward(player), true, &barriers));
            actor.heading = target
                .map(|(_, p)| (p - pose.translation).with_y(0.).normalize_or_zero())
                .unwrap_or(back);
            actor.reward = target.map(|(e, _)| e);
            actor.start = pose.translation;
            actor.phase(Mood::Drinking);
            actor.play("drinkbooze", false);
            actor.give(
                &mut commands,
                &game,
                &server,
                &item.model,
                "maps/zombie_buried/fx_buried_sloth_drinking",
                entity,
            );
            town.charges += 1;
            stock.spent(Recipe::Booze, access.flags.contains("jail_door1"));
        } else if let Some(item) = inventory.take(Recipe::Candy) {
            actor.phase(Mood::Eating);
            actor.play("eatcandy", false);
            actor.give(
                &mut commands,
                &game,
                &server,
                &item.model,
                "maps/zombie_buried/fx_buried_sloth_eating",
                entity,
            );
            town.sweets += 1;
            stock.spent(Recipe::Candy, true);
        }
    }
}

fn rewind(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut rewinds: MessageReader<time_bomb::Rewound>,
    players: Query<(&Transform, &Collider), With<Player>>,
    mut actors: Query<&mut Sloth>,
    mut town: ResMut<Town>,
    mut brushes: ResMut<Brushes>,
) {
    if rewinds.read().count() == 0 || town.open {
        return;
    }
    if let Ok((pose, body)) = players.single()
        && Volume::new(game.site("jail_cell_volume")).touches(pose, body)
        && let Ok(mut actor) = actors.single_mut()
    {
        town.door(&mut commands, &mut brushes, true);
        actor.phase(Mood::Opening);
        actor.play("idle_jail_2_cower", false);
    }
}

fn crush(queue: &mut DamageQueue, attacker: Entity, target: Entity, point: Vec3, health: Vitality) {
    queue.0.push(Impact {
        point: Some(point),
        attacker,
        target,
        source: ImpactSource::Environment("buried.sloth".into()),
        category: DamageCategory::Melee,
        region: HitRegion::Torso,
        amount: health.current().unwrap_or(0).saturating_mul(10),
    });
}

fn decide(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    assembly: Res<Assembly>,
    mut session: ResMut<Session>,
    mut town: ResMut<Town>,
    mut brushes: ResMut<Brushes>,
    mut supplies: ResMut<Supplies>,
    players: Query<(Entity, &Player, &Transform, &Vitality)>,
    focus: Res<InteractionFocus>,
    zombies: Query<(Entity, &Transform, &Vitality), With<Zombie>>,
    mut queue: ResMut<DamageQueue>,
    mut actors: Query<(Entity, &mut Transform, &mut Sloth), (Without<Player>, Without<Zombie>)>,
) {
    let Ok((player_entity, p, pp, hp)) = players.single() else {
        return;
    };
    let Ok((entity, mut pose, mut actor)) = actors.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    actor.slowed = (actor.slowed - dt).max(0.);
    actor.run = (actor.run - dt).max(0.);
    if actor.injury > 0. {
        actor.injury -= dt;
        if actor.injury <= 0. {
            if actor.hits >= 3 && town.open {
                actor.phase(Mood::Retreat);
            }
            actor.hits = 0;
        }
    }
    actor.elapsed += dt;
    let here = pose.translation;
    let target = feet(p, pp);
    let to = target - here;
    let giving = focus.target == Some(entity) && focus.progress > 0.;
    let wants = matches!(
        assembly.held[1].as_ref().map(|p| p.recipe),
        Some(Recipe::Booze | Recipe::Candy)
    ) && hp.state() == LifeState::Standing;
    let done = actor.frame >= town.clip(&game, actor.clip).seconds - 0.0001;
    if actor.injury > 0. && matches!(actor.mood, Mood::Follow | Mood::Waiting | Mood::Roam) {
        actor.play("pain", false);
        actor.goal = None;
        return;
    }
    match actor.mood {
        Mood::Locked if actor.frightened => actor.idle("idle_cower"),
        Mood::Locked => actor.idle("idle_jail"),
        Mood::Opening => {
            if done {
                actor.phase(Mood::Cower);
                actor.idle("idle_cower");
            }
        }
        Mood::Cower | Mood::Follow | Mood::Waiting | Mood::Roam => {
            if giving {
                face(&mut pose, to);
                actor.goal = None;
                return;
            }
            if wants {
                let limit = if actor.mood == Mood::Waiting {
                    144.
                } else {
                    90.
                };
                if to.length() <= limit * INCH {
                    if actor.mood != Mood::Waiting {
                        actor.phase(Mood::Waiting);
                    }
                    face(&mut pose, to);
                    actor.idle(if assembly.carrying(Recipe::Booze) {
                        "gimme_booze"
                    } else {
                        "gimme_candy"
                    });
                } else {
                    if actor.mood != Mood::Follow {
                        actor.phase(Mood::Follow);
                    }
                    if actor.run > 0. {
                        actor.walk(target, "run", 221.27335);
                    } else {
                        actor.walk(target, "walk", 75.22887);
                    }
                }
            } else if actor.mood != Mood::Cower {
                if actor.mood != Mood::Roam {
                    actor.phase(Mood::Roam);
                }
                if actor.goal.is_none_or(|g| g.distance(here) < 32. * INCH) || actor.stuck > 2. {
                    let target = town.roam[session.random() as usize % town.roam.len()];
                    actor.stuck = 0.;
                    if actor.run > 0. {
                        actor.walk(target, "run", 221.27335);
                    } else {
                        actor.walk(target, "walk", 75.22887);
                    }
                }
            }
        }
        Mood::Drinking => {
            if actor.frame >= 49. / 30. && actor.held.is_some() {
                actor.stop_holding(&mut commands);
                native_fx::emit(
                    &mut commands,
                    "maps/zombie_buried/fx_buried_sloth_glass_brk",
                    *pose,
                );
            }
            if actor.frame >= 89. / 30. {
                actor.phase(Mood::Aiming);
                actor.play("drinkbooze_aim", false);
                face(&mut pose, actor.heading);
            }
        }
        Mood::Aiming | Mood::Rush | Mood::Dance => {
            for (e, z, h) in &zombies {
                if h.state() == LifeState::ActorAlive
                    && (here + Vec3::Y * HALF).distance_squared(z.translation)
                        < (64. * INCH).powi(2)
                {
                    crush(&mut queue, player_entity, e, z.translation, *h);
                }
            }
            if actor.mood == Mood::Aiming && actor.frame >= 24. / 30. {
                actor.phase(Mood::Rush);
                actor.play("run_berserk", true);
                actor.speed = 321.98953 * INCH;
            } else if actor.mood == Mood::Dance && actor.elapsed >= 30. {
                actor.phase(Mood::Vomit);
                actor.play("vomit", false);
            }
        }
        Mood::Break | Mood::Crash | Mood::Vomit => {
            if done {
                actor.phase(Mood::Roam);
                actor.idle("idle");
            }
        }
        Mood::Eating => {
            if done {
                actor.stop_holding(&mut commands);
                actor.phase(Mood::Job);
                actor.job = None;
                actor.idle("idle");
            }
        }
        Mood::Job => {}
        Mood::Protect => {
            if actor.elapsed > 45. || hp.state() != LifeState::Standing {
                actor.phase(Mood::Roam);
                actor.idle("idle");
                return;
            }
            let nearest = zombies
                .iter()
                .filter(|(_, _, h)| h.state() == LifeState::ActorAlive)
                .min_by(|(_, a, _), (_, b, _)| {
                    a.translation
                        .distance_squared(pp.translation)
                        .total_cmp(&b.translation.distance_squared(pp.translation))
                });
            if let Some((e, other, h)) = nearest {
                let delta = other.translation - (here + Vec3::Y * HALF);
                if delta.length() < 72. * INCH {
                    face(&mut pose, delta);
                    actor.goal = None;
                    if actor.attack <= 0. {
                        let variant = session.random() as usize % 4;
                        let clip = ["attack_v1", "attack_v2", "attack_v3", "attack_v4"][variant];
                        actor.play(clip, false);
                        actor.frame = 0.;
                        actor.attack = town.clip(&game, clip).seconds;
                        actor.attacked = false;
                    }
                    if !actor.attacked && actor.frame >= actor.attack * 0.5 {
                        crush(&mut queue, player_entity, e, other.translation, *h);
                        actor.attacked = true;
                    }
                    if actor.frame >= actor.attack {
                        actor.attack = 0.;
                    }
                } else {
                    actor.walk(other.translation - Vec3::Y * HALF, "run_protect", 193.83609);
                    actor.attack = 0.;
                }
            } else if to.length() > 90. * INCH {
                actor.walk(target, "run_protect", 193.83609);
            } else {
                actor.idle("idle_protect");
            }
        }
        Mood::Retreat => {
            actor.stop_holding(&mut commands);
            actor.captive = None;
            actor.job = None;
            if town.cell.translation.distance(here) < 32. * INCH {
                *pose = town.cell;
                actor.phase(Mood::Home);
                actor.play("run_into_jail_2_cower", false);
            } else {
                actor.walk(town.cell.translation, "run_scared", 178.07474);
            }
        }
        Mood::Home => {
            if wants && to.length() < 180. * INCH {
                actor.phase(Mood::Follow);
            } else if done && to.length() > 180. * INCH {
                actor.phase(Mood::Closing);
                actor.play("cower_2_close_door", false);
                town.door(&mut commands, &mut brushes, false);
            }
        }
        Mood::Closing => {
            if done {
                actor.phase(Mood::Locked);
                actor.idle("idle_jail");
                supplies.spent(Recipe::Keys, true);
                actor.frightened = false;
            }
        }
    }
}

fn travel(
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    town: Res<Town>,
    mut nav: ResMut<Navigation>,
    access: Res<ZoneAccess>,
    slide: MoveAndSlide,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    players: Query<Entity, With<Player>>,
    zombies: Query<Entity, With<Zombie>>,
    mut actors: Query<(Entity, &mut Transform, &mut Sloth)>,
) {
    let Ok((entity, mut pose, mut actor)) = actors.single_mut() else {
        return;
    };
    let charge = actor.mood == Mood::Rush;
    if !charge && actor.goal.is_none() {
        return;
    }
    let dt = time.delta_secs();
    let here = pose.translation;
    let mut filter =
        crate::environment::actor_solids([entity].into_iter().chain(&players).chain(&sensors));
    if charge || actor.run > 0. || actor.defending {
        filter.excluded_entities.extend(&zombies);
    }
    let direction = if charge {
        actor.heading
    } else {
        let mut target = actor.goal.unwrap();
        let other_side = here.x > 90. && target.x < 57.;
        if other_side || (here.x < 57. && target.x > 90.) {
            let paths = &town.routes[usize::from(other_side)];
            if let Some((start, end)) = paths.iter().min_by(|(a, _), (b, _)| {
                a.distance_squared(here)
                    .total_cmp(&b.distance_squared(here))
            }) {
                target = *start;
                if here.distance(target) < 32. * INCH {
                    pose.translation = *end;

                    actor.next = 0.;
                    actor.vertical = 0.;
                    return;
                }
            }
        }
        actor.next -= dt;
        if actor.next <= 0. || actor.waypoint.distance_squared(here) < 0.2 {
            actor.next = 0.2;
            let target_delta = target - here;
            let line = target_delta.with_y(0.);
            let clear = line.length() < 6.
                && target_delta.y.abs() < 1.
                && Dir3::new(line).is_ok_and(|dir| {
                    spatial
                        .cast_ray(here + Vec3::Y * HALF, dir, line.length(), true, &filter)
                        .is_none()
                });
            actor.waypoint = if clear {
                target
            } else if actor.stuck > 0.7 {
                nav.alternate(here, target, actor.waypoint, &access)
            } else {
                nav.walk_destination(here, target, Some(actor.waypoint), &access)
            };
        }
        let delta = actor.waypoint - here;
        face(&mut pose, delta);
        delta.with_y(0.).normalize_or_zero()
    };
    let grounded = slide
        .spatial_query
        .cast_ray(here + Vec3::Y * 0.1, Dir3::NEG_Y, 0.26, false, &filter)
        .is_some_and(|h| h.normal.y > 0.5);
    actor.vertical = if grounded {
        -0.4
    } else {
        actor.vertical - game.tuning.gravity * dt
    };
    let clip = town.clip(&game, actor.clip);
    let rate = if actor.slowed > 0. { 0.3 } else { 1. };
    let speed = clip
        .root_motion
        .as_ref()
        .filter(|m| !m.translation.is_empty())
        .map_or(actor.speed * rate, |m| {
            let motion = m.loop_displacement(actor.frame, actor.frame + dt * rate);
            motion[0].abs() / dt
        });
    let result = crate::player::slide_character(
        &slide,
        &spatial,
        MotionShape {
            collider: &actor.body,
            radius: RADIUS,
            step_height: game.tuning.step_height,
            grounded,
        },
        here + Vec3::Y * HALF,
        direction * speed + Vec3::Y * actor.vertical,
        time.delta(),
        &filter,
    );
    pose.translation = result.position - Vec3::Y * HALF;
    actor.vertical = result.projected_velocity.y;
    if pose.translation.xz().distance_squared(here.xz()) < (dt * 0.3).powi(2) {
        actor.stuck += dt;
    } else {
        actor.stuck = 0.;
    }
}

fn animate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    town: Res<Town>,
    mut actors: Query<(&Transform, &mut Sloth, &mut ScriptAnimation)>,
) {
    for (pose, mut actor, mut animation) in &mut actors {
        let track = town.clip(&game, actor.clip);
        let changed = actor.previous != actor.clip;
        if changed {
            animation.play(track.id.0.rsplit('.').next().unwrap(), actor.looping);
            actor.previous = actor.clip;
        }
        let step = time.delta_secs() * if actor.slowed > 0. { 0.3 } else { 1. };
        let end = actor.frame + step;
        for note in &track.notifications {
            if note.seconds < actor.frame || note.seconds >= end {
                continue;
            }
            if let Some(alias) = note.event.strip_prefix("sndnt#")
                && let Some(alias) = crate::audio::resolve_alias(&game, alias)
            {
                sound(&mut commands, alias, pose.translation);
            }
        }
        actor.frame = if actor.looping {
            end.rem_euclid(track.seconds)
        } else {
            end.min(track.seconds)
        };
    }
}

fn react(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut hits: MessageReader<EnvironmentalHit>,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    mut town: ResMut<Town>,
    mut actors: Query<(Entity, &Transform, &mut Sloth)>,
) {
    let Ok((entity, pose, mut actor)) = actors.single_mut() else {
        return;
    };
    for death in deaths.read() {
        if death.0.impact.source.id() == "buried.sloth" {
            town.kills += 1;
        }
    }
    for hit in hits.read() {
        if hit.target != entity || hit.weapon.0.starts_with("weapon.slowgun") {
            continue;
        }
        if hit.native_mod == Some(7) {
            actor.run = 4.;
            continue;
        }
        if actor.mood == Mood::Locked {
            actor.frightened = true;
            continue;
        }
        if !town.open {
            continue;
        }
        let explosion = matches!(hit.native_mod, Some(3..=6) | Some(15));
        if actor.injury <= 0. {
            actor.injury = 1.;
            actor.hits = 0;
        }
        actor.hits = actor.hits.saturating_add(1);
        if explosion || actor.hits >= 3 {
            for item in actor.carry.drain(..) {
                assembly::spawn_part(&mut commands, &server, &game, item, *pose);
            }
            actor.stop_holding(&mut commands);
            actor.phase(Mood::Retreat);
        }
    }
}

fn collide(
    mut commands: Commands,
    game: Res<GameDefinition>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    mut actors: Query<(Entity, &Transform, &mut Sloth)>,
    barriers: Query<(Entity, &Barricade)>,
    mut brushes: ResMut<Brushes>,
    mut town: ResMut<Town>,
    mut access: ResMut<ZoneAccess>,
    mut fx: ResMut<Exploders>,
    mut session: ResMut<Session>,
    players: Query<(Entity, &Transform, &Vitality), With<Player>>,
    mut queue: ResMut<DamageQueue>,
    pickups: Query<(Entity, &Transform), With<crate::powerups::Pickup>>,
    mut gather: MessageWriter<crate::powerups::DronePickup>,
    zombies: Query<Entity, With<Zombie>>,
) {
    let Ok((entity, pose, mut actor)) = actors.single_mut() else {
        return;
    };
    if actor.mood != Mood::Rush {
        return;
    }
    let here = pose.translation;
    let center = here + Vec3::Y * HALF;
    if let Ok((player, other, h)) = players.single() {
        for (e, pickup) in &pickups {
            if center.distance_squared(pickup.translation) < (64. * INCH).powi(2) {
                gather.write(crate::powerups::DronePickup {
                    owner: player,
                    pickup: e,
                });
            }
        }
        let to = other.translation - center;
        if to.length() < 48. * INCH && to.dot(actor.heading) > 0. && actor.slowed <= 0. {
            crush(&mut queue, player, player, other.translation, *h);
        }
    }
    let touch = Transform::from_translation(center);
    for (e, barrier) in &barriers {
        if here.distance_squared(barrier.volume.pose.translation) > 36. {
            continue;
        }
        let now = barrier.volume.touches(&touch, &actor.body);
        let near = barrier.volume.touches(
            &touch.with_translation(center + actor.heading * 48. * INCH),
            &actor.body,
        );
        if !now && !near {
            continue;
        }
        for &piece in &barrier.pieces {
            commands.entity(piece).despawn();
        }
        brushes.remove(&mut commands, &barrier.target);
        access.set_flag(&game.content, &game.access, &barrier.flag);
        if let Some(number) = barrier.blast {
            fx.trigger(number);
        }
        sound(
            &mut commands,
            "zmb_sloth_barrier_break",
            barrier.volume.pose.translation,
        );
        town.broken.push(barrier.zone.clone());
        let reward = (here.distance(actor.start) / (10. * INCH)) as u32 * 10;
        session.award(reward);
        commands.entity(e).despawn();
        actor.phase(Mood::Break);
        actor.play("hit_barrier", false);
        actor.reward = None;
        return;
    }
    let filter = crate::environment::actor_solids(
        [entity]
            .into_iter()
            .chain(&sensors)
            .chain(&zombies)
            .chain(players.iter().map(|(e, _, _)| e)),
    );
    let obstacle = Dir3::new(actor.heading).is_ok_and(|dir| {
        spatial
            .cast_shape(
                &Collider::cuboid(30. * INCH, 2. * INCH, 30. * INCH),
                here + Vec3::Y * 39. * INCH,
                Quat::IDENTITY,
                dir,
                &ShapeCastConfig::from_max_distance(48. * INCH),
                &filter,
            )
            .is_some()
    });
    let reached = actor
        .reward
        .and_then(|e| barriers.get(e).ok())
        .is_some_and(|(_, b)| b.volume.pose.translation.distance(here) < 80. * INCH);
    if (!reached && obstacle) || actor.stuck >= 0.5 {
        actor.phase(Mood::Crash);
        actor.play("hit_wall", false);
        actor.reward = None;
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let Some((s, t)) = world.query::<(&Sloth, &Transform)>().iter(world).next() else {
        return;
    };
    let town = world.resource::<Town>();
    result["sloth"] = serde_json::json!({"position":t.translation,"facing":t.rotation*Vec3::X,
        "goal":s.goal,"waypoint":s.waypoint,"stuck":s.stuck,"phase":format!("{:?}",s.mood),
        "clip":s.clip,"time":s.elapsed,"open":town.open,"charges":town.charges,"candy":town.sweets,
        "rescues":town.rescues,"barriers":town.broken,"kills":town.kills,"tasks":town.tasks,
        "holding_crawler":s.captive.is_some(),"cell":town.cell.translation,
        "slow":s.slowed
    });
    result["barricades"]=serde_json::json!(world.query::<&Barricade>().iter(world)
        .map(|b|serde_json::json!({"location":b.zone,"flag":b.flag,"position":b.volume.pose.translation,"inward":b.inward})).collect::<Vec<_>>());
}
