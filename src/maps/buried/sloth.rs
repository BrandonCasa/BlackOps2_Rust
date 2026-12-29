//! The prisoner is an ally with his own script state. He does not count
//! towards a wave, acquire combat aggro or share the zombie damage route.
use super::*;
use crate::{
    audio::{self, SoundFade, SoundSource, SurfaceSound},
    damage::{DamageQueue, Impact, ImpactSource},
    gameplay::{Navigation, Zombie},
    interactions::{InteractionFocus, InteractionSearch},
    life::{LifeState, Vitality},
    origins::{AnimationDefinition, DamageCategory},
    player::MotionShape,
    weapons::HitRegion,
};
use avian3d::prelude::{MoveAndSlide, ShapeCastConfig, SpatialQuery};
use town::Supplies;

mod jobs;
mod traverse;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Town>()
            .add_observer(
                |removed: On<Remove<Barricade>>, mut nav: ResMut<Navigation>| {
                    nav.connect_paths(removed.entity);
                },
            )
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
                    offer_gift.in_set(crate::interactions::SelectInteraction),
                    (gifts, rewind).chain().in_set(UseMap),
                    (surroundings, decide, jobs::work, travel, animate)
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
    overhead: Vec<(Vec3, String)>,
    hunched: Option<Volume>,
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
    Smell,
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
    jump: Option<traverse::Jump>,
    next: f32,
    stuck: f32,
    progress: Vec3,
    delay: f32,
    crowd: f32,
    inside: bool,
    nearby: bool,
    scan: f32,
    sniff: f32,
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
    back: Option<Entity>,
    eye: Option<Entity>,
    neck: Option<Entity>,
    breath: Breath,
    held: Option<Entity>,
    mouth: Option<Entity>,
    pub(super) defending: bool,
    pub(super) captive: Option<Entity>,
    job: Option<jobs::Job>,
    carry: Vec<Part>,
    attack: Option<Entity>,

    frightened: bool,
}

#[derive(Component)]
struct Summon {
    handle: Entity,
    original: Transform,
    mood: Mood,
}

pub(crate) fn summon_sloth(world: &mut World, target: Transform) -> Result<Entity, &'static str> {
    let (id, original, actor) = world
        .query_filtered::<(Entity, &Transform, &Sloth), Without<Summon>>()
        .single(world)
        .map_err(|_| "Sloth is already summoned")?;
    if actor.jump.is_some()
        || actor.job.is_some()
        || !matches!(
            actor.mood,
            Mood::Locked | Mood::Cower | Mood::Roam | Mood::Follow | Mood::Waiting
        )
    {
        return Err("Sloth is busy");
    }
    let original = *original;
    let mood = actor.mood;
    let handle = world.spawn(SessionEntity).id();
    let mut entity = world.entity_mut(id);
    entity.insert((
        Summon {
            handle,
            original,
            mood,
        },
        target,
    ));
    let mut actor = entity.get_mut::<Sloth>().unwrap();
    actor.phase(Mood::Roam);
    actor.idle("idle");
    actor.progress = target.translation;
    actor.vertical = 0.;
    Ok(handle)
}

impl Sloth {
    fn phase(&mut self, mood: Mood) {
        self.mood = mood;
        self.elapsed = 0.;
        self.goal = None;
        self.next = 0.;
        self.stuck = 0.;
        self.delay = 0.;
        self.attack = None;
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
    fn follow(&mut self, target: Vec3) {
        if self.run > 0. {
            self.walk(
                target,
                if self.inside { "run_hunched" } else { "run" },
                221.27335,
            );
        } else if self.inside {
            self.walk(target, "walk_hunched", 75.22887);
        } else if self.nearby {
            self.walk(target, "walk_scared", 70.63444);
        } else {
            self.walk(target, "walk", 75.22887);
        }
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
    mut nav: ResMut<Navigation>,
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
        overhead: game
            .sites
            .iter()
            .filter(|s| {
                s.named("hunched_struct")
                    || (s.named("zombie_door")
                        || s.named("sloth_barricade") && s.get("script_noteworthy") == "door")
                        && !s.get("script_flag").is_empty()
            })
            .map(|s| (s.pose.translation, s.get("script_flag").to_owned()))
            .collect(),
        hunched: Some(Volume::new(game.site("hunched_volume"))),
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
            jump: None,
            next: 0.,
            stuck: 0.,
            progress: cell_pose.translation,
            delay: 0.,
            crowd: 0.,
            inside: true,
            nearby: false,
            scan: 0.,
            sniff: 0.,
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
            back: None,
            eye: None,
            neck: None,
            breath: Breath::default(),
            held: None,
            mouth: None,
            defending: false,
            captive: None,
            job: None,
            carry: Vec::new(),
            attack: None,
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
        let barrier = commands
            .spawn((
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
            ))
            .id();
        nav.block_clips(
            barrier,
            sites(&game, target)
                .filter(|s| s.get("script_noteworthy") == "clip")
                .filter_map(|s| Some((&s.pose, s.collider.as_ref()?))),
        );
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
            "tag_stowed_back" => actor.back = Some(child),
            "tag_eye" => actor.eye = Some(child),
            "j_neck" => actor.neck = Some(child),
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
    mut actors: Query<(Entity, &Transform, &Sloth, &mut UseSite, Has<Summon>)>,
) {
    let Ok((player, pp)) = players.single() else {
        return;
    };
    let Ok((e, pose, actor, mut gift, summoned)) = actors.single_mut() else {
        return;
    };
    if let Ok(mut latch) = lock.single_mut() {
        if town.open || summoned {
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
    if (town.open || summoned)
        && actor.jump.is_none()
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

// The moving gift trigger uses the mutual horizontal facing check above.
// Zombies passing through its 96-inch radius do not cancel the 750 ms hold.
// Still check solid world geometry so the gift cannot pass through a wall.
fn offer_gift(
    search: Res<InteractionSearch>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    zombies: Query<Entity, With<Zombie>>,
    actors: Query<(Entity, &Transform, &UseSite), With<Sloth>>,
) {
    let Ok((entity, pose, gift)) = actors.single() else {
        return;
    };
    if !gift.enabled {
        return;
    }
    let point = pose.transform_point(gift.offset);
    let delta = point - search.eye;
    let distance = delta.length();
    if distance > gift.reach {
        return;
    }
    let Ok(direction) = Dir3::new(delta) else {
        return;
    };
    let filter = crate::environment::solids(
        [search.owner, entity]
            .into_iter()
            .chain(&sensors)
            .chain(&zombies),
    );
    if spatial
        .cast_ray(search.eye, direction, distance, true, &filter)
        .is_none()
    {
        search.offer(entity, search.score(point), false);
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
    mut actors: Query<(Entity, &Transform, &mut Sloth, Has<Summon>)>,
) {
    let Ok((player, pp)) = players.single() else {
        return;
    };
    let Ok((entity, pose, mut actor, summoned)) = actors.single_mut() else {
        return;
    };
    for &Activated(e) in events.read() {
        if locks.contains(e) && !town.open && !summoned && inventory.take(Recipe::Keys).is_some() {
            town.door(&mut commands, &mut brushes, true);
            actor.phase(Mood::Opening);
            actor.play("idle_jail_2_cower", false);
            continue;
        }
        if entity != e || !town.open && !summoned {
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

fn surroundings(
    time: Res<Time<Fixed>>,
    town: Res<Town>,
    access: Res<ZoneAccess>,
    aid: Res<super::vulture::Aid>,
    spatial: SpatialQuery,
    zones: Query<&crate::access::ZoneSensor>,
    zombies: Query<(&Transform, &Vitality), With<Zombie>>,
    fumes: Query<(&Transform, &super::vulture::Cloud)>,
    mut actors: Query<(&Transform, &mut Sloth)>,
) {
    let Ok((t, mut actor)) = actors.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    actor.scan -= dt;
    actor.sniff -= dt;
    if actor.scan > 0. {
        return;
    }
    actor.scan += 0.1;
    let feet = t.translation;
    let body = t.with_translation(feet + Vec3::Y * HALF);
    actor.inside = town.overhead.iter().any(|(p, flag)| {
        feet.distance_squared(*p) < (120. * INCH).powi(2)
            && (flag.is_empty() || access.flags.contains(flag))
    }) || town
        .hunched
        .as_ref()
        .is_some_and(|v| v.touches(&body, &actor.body))
        || spatial
            .shape_intersections(
                &actor.body,
                body.translation,
                Quat::IDENTITY,
                &avian3d::prelude::SpatialQueryFilter::from_mask(crate::access::ZONE_SENSOR_LAYER),
            )
            .into_iter()
            .any(|e| {
                zones.get(e).is_ok_and(|sensor| {
                    matches!(
                        sensor.zone.0.as_str(),
                        "zone.underground_jail"
                            | "zone.underground_jail2"
                            | "zone.underground_courthouse"
                            | "zone.underground_bar"
                            | "zone.morgue"
                            | "zone.morgue_upstairs"
                            | "zone.church_main"
                            | "zone.church_upstairs"
                            | "zone.stables"
                            | "zone.bank"
                            | "zone.candy_store"
                            | "zone.candy_store_floor2"
                            | "zone.toy_store"
                            | "zone.toy_store_floor2"
                            | "zone.general_store"
                            | "zone.gun_store"
                            | "zone.tunnels_north"
                            | "zone.tunnels_north2"
                            | "zone.tunnels_center"
                            | "zone.tunnel_gun2stables"
                            | "zone.tunnel_gun2saloon"
                    )
                })
            });
    let radius = if actor.nearby { 120. } else { 60. };
    actor.nearby = zombies.iter().any(|(other, h)| {
        h.state() == LifeState::ActorAlive
            && body.translation.distance_squared(other.translation) <= (radius * INCH).powi(2)
    });
    if actor.jump.is_none()
        && actor.sniff <= 0.
        && matches!(actor.mood, Mood::Roam | Mood::Follow)
        && aid.active
        && fumes.iter().any(|(p, f)| {
            f.left > 0. && feet.distance_squared(p.translation) < (70. * INCH).powi(2)
        })
    {
        actor.phase(Mood::Smell);
        actor.play("smell_react", false);
    }
}

fn decide(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    assembly: Res<Assembly>,
    mansion: Res<ghosts::Mansion>,
    mut session: ResMut<Session>,
    mut town: ResMut<Town>,
    mut brushes: ResMut<Brushes>,
    mut supplies: ResMut<Supplies>,
    players: Query<(Entity, &Player, &Transform, &Vitality)>,
    focus: Res<InteractionFocus>,
    zombies: Query<(Entity, &Transform, &Vitality, &Zombie)>,
    mut queue: ResMut<DamageQueue>,
    mut actors: Query<
        (Entity, &mut Transform, &mut Sloth, Option<&Summon>),
        (Without<Player>, Without<Zombie>),
    >,
) {
    let Ok((player_entity, p, pp, hp)) = players.single() else {
        return;
    };
    let Ok((entity, mut pose, mut actor, summoned)) = actors.single_mut() else {
        return;
    };
    if let Some(summon) = summoned
        && commands.get_entity(summon.handle).is_err()
    {
        actor.stop_holding(&mut commands);
        jobs::deliver(&mut commands, &server, &game, &mut actor, pose.translation);
        actor.job = None;
        actor.captive = None;
        actor.jump = None;
        actor.vertical = 0.;
        actor.run = 0.;
        actor.injury = 0.;
        *pose = summon.original;
        actor.progress = pose.translation;
        actor.phase(summon.mood);
        actor.idle(if summon.mood == Mood::Locked {
            "idle_jail"
        } else {
            "idle"
        });
        commands.entity(entity).remove::<Summon>();
        return;
    }
    let dt = time.delta_secs();
    actor.slowed = (actor.slowed - dt).max(0.);
    actor.run = (actor.run - dt).max(0.);
    if actor.jump.is_some() {
        return;
    }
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
    if actor.run > 0. && matches!(actor.mood, Mood::Follow | Mood::Roam) {
        let face = pose.rotation * Vec3::X;
        for (e, other, h, _) in &zombies {
            let delta = other.translation - (here + Vec3::Y * HALF);
            if h.state() == LifeState::ActorAlive
                && Some(e) != actor.captive
                && delta.length_squared() < (64. * INCH).powi(2)
                && delta.dot(face) > 0.
            {
                crush(&mut queue, player_entity, e, other.translation, *h);
            }
        }
    }
    match actor.mood {
        Mood::Smell => {
            if done {
                actor.sniff = 30.;
                actor.phase(Mood::Roam);
                actor.idle("idle");
            }
        }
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
                    actor.follow(target);
                }
            } else if actor.mood != Mood::Cower {
                if actor.mood != Mood::Roam {
                    actor.phase(Mood::Roam);
                }
                if actor.goal.is_none_or(|g| g.distance(here) < 32. * INCH) || actor.stuck > 2. {
                    let target = town.roam[session.random() as usize % town.roam.len()];
                    actor.stuck = 0.;
                    actor.follow(target);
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
            for (e, z, h, _) in &zombies {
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
            if actor.elapsed > 45. || mansion.in_house || hp.state() != LifeState::Standing {
                actor.phase(Mood::Roam);
                actor.idle("idle");
                return;
            }
            if actor.attack.is_some() {
                if !done {
                    return;
                }
                actor.attack = None;
            }
            let nearest = zombies
                .iter()
                .filter(|(_, t, h, z)| {
                    h.state() == LifeState::ActorAlive
                        && z.completed_emerging()
                        && !z.scripted_motion()
                        && (t.translation.y - pp.translation.y).abs() <= 120. * INCH
                        && t.translation.distance_squared(pp.translation) <= (240. * INCH).powi(2)
                })
                .min_by(|(_, a, _, _), (_, b, _, _)| {
                    a.translation
                        .distance_squared(pp.translation)
                        .total_cmp(&b.translation.distance_squared(pp.translation))
                });
            if let Some((e, other, _, _)) = nearest {
                let delta = other.translation - (here + Vec3::Y * HALF);
                if delta.length_squared() < (64. * INCH).powi(2) {
                    face(&mut pose, delta);
                    actor.goal = None;
                    let variant = session.random() as usize % 4;
                    let clip = ["attack_v1", "attack_v2", "attack_v3", "attack_v4"][variant];
                    actor.play(clip, false);
                    actor.previous = "";
                    actor.frame = 0.;
                    actor.attack = Some(e);
                } else {
                    actor.walk(other.translation - Vec3::Y * HALF, "run_protect", 193.83609);
                }
            } else if to.length_squared() >= (180. * INCH).powi(2) {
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
                actor.walk(town.cell.translation, "run_wounded", 221.98611);
            }
        }
        Mood::Home => {
            if wants && to.length() < 180. * INCH {
                actor.phase(Mood::Follow);
            } else if done && to.length() > 180. * INCH {
                // The cell lock now owns his position. Undo must not move him
                // back outside the closed door.
                if let Some(summon) = summoned {
                    commands.entity(summon.handle).try_despawn();
                    commands.entity(entity).remove::<Summon>();
                }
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
    if traverse::advance(&mut actor, &mut pose, &game, &town) {
        return;
    }
    let charge = actor.mood == Mood::Rush;
    if !charge && actor.goal.is_none() {
        return;
    }
    let dt = time.delta_secs();
    let here = pose.translation;
    let mut filter =
        crate::environment::actor_solids([entity].into_iter().chain(&players).chain(&sensors));
    // Detect opposing traffic on a narrow stair, including actors that
    // slide back and forth every frame but make no progress up the steps.
    actor.crowd = (actor.crowd - dt).max(0.);
    if actor.progress.distance_squared(here) > (24. * INCH).powi(2) {
        actor.delay = 0.;
        actor.progress = here;
    } else {
        actor.delay += dt;
        if actor.delay >= 1.5 {
            actor.crowd = 1.5;
            actor.delay = 0.;
            actor.next = 0.;
        }
    }
    if charge || actor.run > 0. || actor.defending || actor.crowd > 0. {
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
            let blocked = |next, filter: &avian3d::prelude::SpatialQueryFilter| {
                crate::navigation::blocked_walk_turn(
                    &spatial,
                    here + Vec3::Y * HALF,
                    next + Vec3::Y * HALF,
                    RADIUS,
                    filter,
                )
            };
            let clear =
                line.length() < 6. && target_delta.y.abs() < 1. && !blocked(target, &filter);
            let previous = actor.waypoint;
            actor.waypoint = if clear {
                target
            } else {
                nav.chase_destination(here, target, Some(previous), &access, false, |point| {
                    blocked(point, &filter)
                })
            };
            if !clear
                && let Some(step) = traverse::link(&mut nav, &access, here, actor.waypoint, target)
            {
                filter.excluded_entities.extend(&zombies);
                let mut end = step.end;
                if let Some(hit) = spatial.cast_ray(end, Dir3::NEG_Y, 2. * HALF, false, &filter)
                    && hit.normal.y >= game.tuning.physics.ground_normal_min
                {
                    end.y += game.tuning.physics.skin_width - hit.distance;
                }
                traverse::begin(&mut actor, &mut pose, step, end);
                return;
            }
            // Recover from a crowd or an unusable raised path marker. Keep
            // the alternate long enough to actually leave the blocked edge.
            if actor.stuck > 0.7 || actor.crowd >= 1.49 {
                let alternate = nav.alternate(here, target, previous, &access);
                actor.waypoint = alternate;
                // Both edges can point into the same jamb at the jail exit.
                // Sweep the actor's actual width and walk around the corner.
                let toward = (alternate - here).with_y(0.).normalize_or_zero();
                let step = (48. * INCH) * toward;
                if blocked(here + step, &filter) {
                    for degrees in [35f32, -35., 70., -70., 100., -100., 135., -135.] {
                        let end = here + Quat::from_rotation_y(degrees.to_radians()) * step;
                        if !blocked(end, &filter)
                            && nav.direct_allowed(here, end, &access)
                            && spatial
                                .cast_ray(
                                    end + Vec3::Y * HALF,
                                    Dir3::NEG_Y,
                                    2. * HALF,
                                    false,
                                    &filter,
                                )
                                .is_some_and(|hit| {
                                    hit.normal.y >= game.tuning.physics.ground_normal_min
                                })
                        {
                            actor.waypoint = end;
                            break;
                        }
                    }
                }
                actor.next = 0.8;
                actor.stuck = 0.;
            }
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

#[derive(Default)]
struct Breath {
    mood: Option<Mood>,
    source: Option<Entity>,
    delay: f32,
    alias: &'static str,
}

impl Breath {
    fn update(
        &mut self,
        commands: &mut Commands,
        session: &mut Session,
        anchor: Entity,
        mood: Mood,
        dt: f32,
    ) {
        if self.mood != Some(mood) {
            self.mood = Some(mood);
            let next = match mood {
                Mood::Locked | Mood::Closing => Some("breathe"),
                Mood::Cower | Mood::Retreat | Mood::Home => Some("scared"),
                Mood::Follow | Mood::Waiting | Mood::Crash | Mood::Break | Mood::Dance => {
                    Some("happy")
                }
                Mood::Aiming | Mood::Protect => Some("angry"),
                Mood::Job => Some(if session.random() % 2 == 0 {
                    "happy"
                } else {
                    "angry"
                }),
                Mood::Roam | Mood::Smell => Some(if session.random() % 2 == 0 {
                    "breathe"
                } else {
                    "happy"
                }),
                _ => None,
            };
            if let Some(alias) = next {
                if let Some(source) = self.source.take() {
                    audio::fade_out(commands, source, 0.75);
                }
                self.alias = alias;
                self.delay = 0.75;
            }
        }
        if self.delay > 0. {
            self.delay -= dt;
            if self.delay <= 0. {
                let source = audio::emit_loop(
                    commands,
                    format!("zmb_ai_sloth_lp_{}", self.alias),
                    SoundSource::attached(anchor),
                );
                commands.entity(source).insert(SoundFade {
                    remaining: 0.75,
                    duration: 0.75,
                    out: false,
                });
                self.source = Some(source);
            }
        }
    }
}

fn animate(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    town: Res<Town>,
    mut session: ResMut<Session>,
    spatial: SpatialQuery,
    surfaces: Query<&SurfaceSound>,
    players: Query<Entity, With<Player>>,
    zombies: Query<(Entity, &Transform, &Vitality), With<Zombie>>,
    rigs: Query<&crate::enemies::ActorRig>,
    mut queue: ResMut<DamageQueue>,
    mut actors: Query<(Entity, &Transform, &mut Sloth, &mut ScriptAnimation)>,
) {
    for (e, pose, mut actor, mut animation) in &mut actors {
        let anchor = actor.neck.unwrap_or(e);
        let mood = actor.mood;
        actor
            .breath
            .update(&mut commands, &mut session, anchor, mood, time.delta_secs());
        let track = town.clip(&game, actor.clip);
        let changed = actor.previous != actor.clip;
        if changed {
            *animation = default();
            animation.play(track.id.0.rsplit('.').next().unwrap(), actor.looping);
            actor.previous = actor.clip;
        }
        let step = time.delta_secs() * if actor.slowed > 0. { 0.3 } else { 1. };
        let end = actor.frame + step;
        for note in &track.notifications {
            if note.seconds < actor.frame || note.seconds >= end {
                continue;
            }
            if matches!(
                note.event.as_str(),
                "j_wrist_ri" | "j_wrist_le" | "j_ball_ri"
            ) && let Some(victim) = actor.attack
                && let Ok(player) = players.single()
            {
                let facing = pose.rotation * Vec3::X;
                for (other, t, health) in &zombies {
                    if health.state() != LifeState::ActorAlive || Some(other) == actor.captive {
                        continue;
                    }
                    if other == victim {
                        if let Some(head) = rigs.iter().find_map(|rig| rig.joint(other, "j_head")) {
                            native_fx::attach(
                                &mut commands,
                                "misc/fx_zombie_bloodsplat",
                                head,
                                Transform::IDENTITY,
                            );
                        }
                    } else {
                        let delta = t.translation - (pose.translation + Vec3::Y * HALF);
                        if delta.length_squared() >= (64. * INCH).powi(2)
                            || delta.with_y(0.).normalize_or_zero().dot(facing) <= 0.7
                        {
                            continue;
                        }
                    }
                    crush(&mut queue, player, other, t.translation, *health);
                }
            } else if let Some(alias) = note.event.strip_prefix("sndnt#")
                && let Some(alias) = game.audio.resolve_alias(alias)
            {
                sound(&mut commands, alias, pose.translation);
            } else if note.event.starts_with("footstep_") {
                let gait = if actor.mood == Mood::Rush {
                    "sprint"
                } else if actor.clip.starts_with("run") {
                    "run"
                } else {
                    "walk"
                };
                let surface = spatial
                    .cast_ray_predicate(
                        pose.translation + Vec3::Y * 0.4,
                        Dir3::NEG_Y,
                        2.,
                        true,
                        &crate::environment::actor_solids([e]),
                        &|e| surfaces.contains(e),
                    )
                    .and_then(|hit| surfaces.get(hit.entity).ok())
                    .map_or("default", |s| s.0.as_str());
                let alias = format!("fly_step_sloth_{gait}_{surface}");
                if let Some(alias) = game.audio.resolve_alias(&alias).or_else(|| {
                    game.audio
                        .resolve_alias(&format!("fly_step_sloth_{gait}_default"))
                }) {
                    sound(&mut commands, alias, pose.translation);
                }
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
            sound(
                &mut commands,
                "zmb_ai_sloth_attack_impact",
                death.0.impact.point.unwrap_or(pose.translation),
            );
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
        "jump":s.jump.is_some(),"slow":s.slowed,"run":s.run,"inside":s.inside,"near_zombies":s.nearby
    });
    result["barricades"]=serde_json::json!(world.query::<&Barricade>().iter(world)
        .map(|b|serde_json::json!({"location":b.zone,"flag":b.flag,"position":b.volume.pose.translation,"inward":b.inward})).collect::<Vec<_>>());
}
