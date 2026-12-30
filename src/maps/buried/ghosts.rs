//! Mansion encounters. The resident follows the player's path through the
//! house. On a raid ordinary enemies outside are replaced temporarily too.
use super::time_bomb::TimeMachine;
use super::*;
use crate::{
    audio::{self, SoundSource},
    barriers::Barriers,
    damage::{DamageApplied, DamageQueue, Impact, ImpactSource},
    equipment::GrenadeInventory,
    gameplay::Zombie,
    life::{LifeState, Vitality},
    mines::MineInventory,
    origins::{ContentId, DamageCategory, content::EnemyAnimation},
    perks::PerkInventory,
    player::MovementScale,
    rounds::{Gait, PopulationKind},
    weapons::HitRegion,
};
use avian3d::prelude::SpatialQuery;
use std::collections::VecDeque;

const MODEL: &str = "c_zom_zombie_buried_ghost_woman_fb";
const IDLE: &str = "ai_zombie_ghost_idle";
const PLAYING_PIANO: &str = "ai_zombie_ghost_playing_piano";
const APPEAR: &str = "maps/zombie_buried/fx_buried_ghost_spawn";
const VANISH: &str = "maps/zombie_buried/fx_buried_ghost_evaporation";
const TRAIL: &str = "maps/zombie_buried/fx_buried_ghost_trail";
const DRAIN: &str = "maps/zombie_buried/fx_buried_ghost_drain";
const IMPACT: &str = "maps/zombie_buried/fx_buried_ghost_impact";
const DEATH: &str = "maps/zombie_buried/fx_buried_ghost_death";
const CENTER: f32 = 36. * INCH;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mansion>()
            .init_resource::<Raid>()
            .init_resource::<Piano>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                setup.in_set(SessionSetup::World),
            )
            .add_systems(
                FixedUpdate,
                (
                    (raid, presentation, appear, route).chain().in_set(UseMap),
                    drain.after(GameStep::EnemyIntent).before(GameStep::Combat),
                    resist.after(GameStep::Combat).before(GameStep::Damage),
                    (damage, piano).in_set(GameStep::Rewards),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Clone, Component)]
pub(super) struct Ghost {
    inside: bool,
    cooldown: f32,
    escape: f32,
    last: Vec3,
    blocked: f32,
    waiting: f32,
    dying: f32,
}

#[derive(Component)]
struct Haunt {
    trail: Entity,
    drone: Entity,
    draining: bool,
}

struct Room {
    name: String,
    volume: Volume,
    always: bool,
    adjacent: Vec<usize>,
    spawns: Vec<Transform>,
}

#[derive(Default, Resource)]
pub(super) struct Mansion {
    rooms: Vec<Room>,
    exemptions: Vec<Volume>,
    start: Option<Volume>,
    lower: Vec<Transform>,
    exits: Vec<Transform>,
    windows: Vec<Transform>,
    pit: Option<Volume>,
    pit_perk: Vec3,
    clock: f32,
    room: Option<usize>,
    pub(super) in_house: bool,
    window: Option<Entity>,
    index: usize,
    phase: f32,
    loop_sound: Option<(Entity, bool)>,
    vox: f32,
    slowed: bool,
    drains: u32,
    stolen: u32,
    kills: u32,
    pub(super) drops: u32,
    pub(super) bottle: Option<Entity>,
}

#[derive(Resource, Default, Clone)]
pub(super) struct Raid {
    pub active: bool,
    last: u32,
    next: u32,
    number: u32,
    health: u32,
    delay: f32,
    end: f32,
    last_death: Option<Vec3>,
    outside: VecDeque<Transform>,
}

#[derive(Component)]
struct Bullseye;
#[derive(Component)]
struct Tip;

#[derive(Resource, Default)]
struct Piano {
    chalk: Option<Volume>,
    behind: bool,
    player: Option<Entity>,
    seconds: f32,
    rewarded: bool,
    shots: u32,
    #[cfg(feature = "dev-tools")]
    impact: Option<Vec3>,
}

fn setup(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut mansion: ResMut<Mansion>,
    mut raid: ResMut<Raid>,
    mut piano: ResMut<Piano>,
) {
    let rooms: Vec<_> = game
        .sites
        .iter()
        .filter(|s| s.get("script_noteworthy") == "ghost_zone")
        .collect();
    let spots = |name: &str| game.sites.named(name).map(|s| s.pose).collect();
    *mansion = Mansion {
        rooms: rooms
            .iter()
            .map(|s| {
                let adjacent = ["script_string", "script_parameters"]
                    .into_iter()
                    .flat_map(|k| s.get(k).split_whitespace())
                    .filter_map(|name| rooms.iter().position(|r| r.named(name)))
                    .collect();
                Room {
                    name: s.get("targetname").into(),
                    volume: Volume::new(s),
                    always: s.get("script_flag") == "no_cleanup",
                    adjacent,
                    spawns: spots(s.get("target")),
                }
            })
            .collect(),
        exemptions: game
            .sites
            .iter()
            .filter(|s| s.get("script_noteworthy") == "ghost_round_override")
            .map(Volume::new)
            .collect(),
        start: Some(Volume::new(game.site("ghost_start_area"))),
        lower: spots("ghost_zone_start_lower_location"),
        exits: spots("ghost_start_zone_spawners"),
        windows: spots("ghost_front_standing_location"),
        pit: Some(Volume::new(game.site("sloth_pack_volume"))),
        pit_perk: game.site("ghost_gazebo_pit_perk_pos").pose.translation,
        ..default()
    };
    *raid = Raid {
        health: 100,
        ..default()
    };
    *piano = Piano {
        chalk: Some(Volume::new(game.site("ee_bar_chalk_line_trigger"))),
        ..default()
    };
    let bullseye = game
        .sites
        .named("dart_board")
        .find(|s| s.get("script_noteworthy") == "bullseye")
        .expect("saloon bullseye brush");
    commands.spawn((Bullseye, damage_volume(bullseye)));
    let mut tip = UseSite::new("tip the pianist [Cost: 10]").disabled();
    tip.reach = 64. * INCH;
    commands.spawn((
        SessionEntity,
        Tip,
        game.site("ee_ghost_piano_mansion_use_trigger").pose,
        tip,
    ));
}

fn spawn(
    commands: &mut Commands,
    game: &GameDefinition,
    health: u32,
    mut pose: Transform,
    inside: bool,
) -> Entity {
    let enemy = game
        .content
        .enemies
        .iter()
        .find(|e| e.family == "ghost")
        .expect("mansion ghost actor");
    pose.translation.y += CENTER;
    commands
        .spawn((
            SessionEntity,
            Name::new("Mansion ghost"),
            pose,
            Visibility::Inherited,
            Zombie::new(pose.translation, enemy.id.clone(), Gait::Run),
            crate::enemies::body_shape(enemy, false),
            Vitality::ordinary_actor(health, health).expect("ghost round health"),
            PopulationKind::Special,
            Ghost {
                inside,
                cooldown: 0.,
                escape: 0.,
                last: pose.translation,
                blocked: 0.,
                waiting: 0.,
                dying: 0.,
            },
        ))
        .id()
}

pub(crate) fn spawn_ghost(world: &mut World, game: &GameDefinition, pose: Transform) -> Entity {
    let health = world.resource::<Raid>().health;
    spawn(&mut world.commands(), game, health, pose, false)
}

fn appear(mut commands: Commands, spawns: Query<(Entity, &Transform), Added<Ghost>>) {
    for (e, t) in &spawns {
        let trail = native_fx::attach(&mut commands, TRAIL, e, Transform::IDENTITY);
        native_fx::emit(&mut commands, APPEAR, *t);
        sound(&mut commands, "zmb_ai_ghost_apparate", t.translation);
        let drone = audio::emit_loop(&mut commands, "zmb_ai_ghost_loop", SoundSource::attached(e));
        commands.entity(e).insert(Haunt {
            trail,
            drone,
            draining: false,
        });
    }
}

fn raid(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    access: Res<ZoneAccess>,
    time_bomb: Res<TimeMachine>,
    mut locks: ResMut<Locks>,
    mut mansion: ResMut<Mansion>,
    mut state: ResMut<Raid>,
    mut barriers: ResMut<Barriers>,
    spatial: SpatialQuery,
    players: Query<(Entity, &Player, &Transform, &Collider, &Vitality)>,
    actors: Query<
        (Entity, &Zombie, &Transform, &Vitality, Option<&Ghost>),
        Without<crate::cheats::SandboxSpawn>,
    >,
    sight: Sight,
) {
    if locks.rewind || time_bomb.future > 0. {
        return;
    }
    let dt = time.delta_secs();
    mansion.clock -= dt;
    if mansion.clock > 0. {
        return;
    }
    mansion.clock += 0.1;
    let Ok((owner, player, body, shape, life)) = players.single() else {
        return;
    };
    let in_house = life.state() == LifeState::Standing
        && access.occupied.iter().any(|z| z.0 == "zone.mansion")
        && (state.active || !mansion.exemptions.iter().any(|v| v.touches(body, shape)));
    mansion.in_house = in_house;
    if in_house {
        let touched = |r: &Room| r.volume.touches(body, shape);
        mansion.room = mansion
            .room
            .filter(|&i| touched(&mansion.rooms[i]))
            .or_else(|| {
                mansion.room.and_then(|i| {
                    mansion.rooms[i]
                        .adjacent
                        .iter()
                        .copied()
                        .find(|&j| touched(&mansion.rooms[j]))
                })
            })
            .or_else(|| mansion.rooms.iter().position(touched))
            .or_else(|| {
                mansion
                    .rooms
                    .iter()
                    .position(|r| r.name == "ghost_to_maze_zone_1")
            });
    } else {
        mansion.room = None;
    }
    if in_house && !state.active && session.round >= state.next {
        state.active = true;
        state.last = session.round;
        state.next = session.round + 4 + session.random() % 2;
        state.number += 1;
        state.health = match state.number {
            1 => (session.round * 80).max(400),
            2 => state.health + 500,
            3 => state.health + 400,
            _ => 1600,
        }
        .min(1600);
        state.delay = 0.5;
        state.end = 0.;
        state.last_death = None;
        for (e, _, t, h, ghost) in &actors {
            if ghost.is_some() || h.state() != LifeState::ActorAlive {
                continue;
            }
            if state.outside.len() < 20 {
                let mut pose = *t;
                pose.translation.y -= CENTER;
                state.outside.push_back(pose);
            }
            barriers.release(e);
            commands.entity(e).try_despawn();
            session.pending = session.pending.saturating_add(1);
        }
        locks.ghosts = true;
    }
    let mut n = 0;
    let mut resident = false;
    for (_, _, _, life, g) in &actors {
        if let Some(g) = g
            && (g.dying > 0. || life.state() == LifeState::ActorAlive)
        {
            n += 1;
            resident |= g.inside;
        }
    }
    if state.active {
        state.delay -= 0.1;
        if state.delay <= 0.
            && let Some(pose) = state.outside.pop_front()
        {
            spawn(&mut commands, &game, state.health, pose, false);
            state.delay = 0.05 * (1 + session.random() % 7) as f32;
            n += 1;
        }
    }
    if in_house
        && !resident
        && let Some(i) = mansion.room
    {
        let spots = &mansion.rooms[i].spawns;
        let eye = player.eye(body);
        let first = (session.random() as usize) % spots.len().max(1);
        if let Some(pose) = spots
            .iter()
            .cycle()
            .skip(first)
            .take(spots.len())
            .find(|p| sight.blocked(&spatial, eye, p.translation, [owner], false))
        {
            spawn(&mut commands, &game, state.health, *pose, true);
        }
    }
    if !state.active {
        return;
    }
    if in_house || n > 0 || !state.outside.is_empty() {
        state.end = 0.;
        return;
    }
    state.end += 0.1;
    if state.end < 0.5 {
        return;
    }
    state.active = false;
    locks.ghosts = false;
    if let Some(last) = state.last_death.take() {
        let start = last + Vec3::Y * 10. * INCH;
        let filter = crate::environment::solids(sight.sensors.iter().chain([owner]));
        let point = spatial
            .cast_ray(start, Dir3::NEG_Y, 160. * INCH, false, &filter)
            .map_or(last, |hit| start - Vec3::Y * hit.distance);
        if let Some(bottle) = crate::powerups::spawn_named(
            &mut commands,
            &game,
            &server,
            "random_perk",
            point + Vec3::Y * 25. * INCH,
        ) {
            mansion.bottle = Some(bottle);
            mansion.drops += 1;
        }
    }
}

fn random_haunt(commands: &mut Commands, session: &mut Session, point: Vec3) {
    sound(
        commands,
        &format!("vox_fg_ghost_haunt_{}", session.random() % 20),
        point,
    );
}

fn presentation(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut session: ResMut<Session>,
    mut mansion: ResMut<Mansion>,
    raid: Res<Raid>,
    locks: Res<Locks>,
    mut vision: ResMut<BuriedVision>,
    ghosts: Query<&Transform, With<Ghost>>,
) {
    let dt = time.delta_secs();
    vision.ghost_round = raid.active;
    mansion.vox -= dt;
    if mansion.vox <= 0.
        && let Some(t) = ghosts.iter().next()
    {
        random_haunt(&mut commands, &mut session, t.translation);
        mansion.vox = 6.;
    }
    let stage = if raid.number == 0 {
        6
    } else {
        session.round.saturating_sub(raid.last)
    };
    if !raid.active && !locks.rewind {
        vision.ghost_lights = stage >= 5;
    }
    if raid.active || stage < 4 || locks.rewind {
        if let Some(e) = mansion.window.take() {
            commands.entity(e).try_despawn();
            native_fx::emit(&mut commands, VANISH, mansion.windows[mansion.index]);
        }
        if let Some((e, _)) = mansion.loop_sound.take() {
            audio::fade_out(&mut commands, e, 1.);
        }
        return;
    }
    if stage >= 5
        && mansion
            .loop_sound
            .is_none_or(|(_, loud)| loud != (stage >= 6))
    {
        if let Some((e, _)) = mansion.loop_sound.take() {
            audio::fade_out(&mut commands, e, 3.);
        }
        let loud = stage >= 6;
        let alias = if loud {
            "zmb_ghost_round_lp_loud"
        } else {
            "zmb_ghost_round_lp_quiet"
        };
        let e = audio::emit_loop(
            &mut commands,
            alias,
            SoundSource::World(Vec3::new(2830., 436., -555.) * INCH),
        );
        mansion.loop_sound = Some((e, loud));
    }
    let e = if let Some(e) = mansion.window {
        e
    } else {
        mansion.index = 1;
        mansion.phase = 0.5;
        let pose = mansion.windows[1];
        let e = prop(&mut commands, &game, &server, MODEL, pose);
        let mut animation = ScriptAnimation::default();
        animation.play(IDLE, true);
        commands.entity(e).insert(animation);
        mansion.window = Some(e);
        e
    };
    mansion.phase -= dt;
    if mansion.phase <= 0. {
        let pose = mansion.windows[mansion.index];
        native_fx::emit(&mut commands, VANISH, pose);
        commands.entity(e).insert(Visibility::Hidden);
        mansion.index =
            (mansion.index + 1 + (session.random() as usize) % (mansion.windows.len() - 1))
                % mansion.windows.len();
        mansion.phase = 7.;
    } else if mansion.phase <= 6. && mansion.phase + dt > 6. {
        let pose = mansion.windows[mansion.index];
        commands.entity(e).insert((pose, Visibility::Inherited));
        native_fx::emit(&mut commands, APPEAR, pose);
    }
    if mansion.vox <= 0. && stage >= 6 {
        random_haunt(
            &mut commands,
            &mut session,
            mansion.windows[mansion.index].translation,
        );
        mansion.vox = 2. + (session.random() % 4) as f32;
    }
}

fn route(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mansion: Res<Mansion>,
    raid: Res<Raid>,
    access: Res<ZoneAccess>,
    game: Res<GameDefinition>,
    players: Query<&Transform, With<Player>>,
    mut actors: Query<
        (
            Entity,
            &mut Ghost,
            &mut Zombie,
            &mut Transform,
            &Collider,
            &Haunt,
            &Vitality,
        ),
        Without<Player>,
    >,
) {
    let Ok(player) = players.single() else { return };
    let at_start = access.occupied.iter().any(|z| z.0 == "zone.start_lower");
    let on_rig = access.occupied.iter().any(|z| z.0 == "zone.start");
    let rear = access.occupied.iter().any(|z| {
        matches!(
            z.0.as_str(),
            "zone.maze" | "zone.maze_staircase" | "zone.mansion_backyard"
        )
    });
    let dt = time.delta_secs();
    for (i, (entity, mut ghost, mut actor, mut pose, body, fx, life)) in
        actors.iter_mut().enumerate()
    {
        if ghost.dying > 0. {
            ghost.dying -= dt;
            if ghost.dying <= 0. {
                commands.entity(entity).try_despawn();
            }
            continue;
        }
        if life.state() != LifeState::ActorAlive {
            continue;
        }
        ghost.cooldown = (ghost.cooldown - dt).max(0.);
        ghost.waiting -= dt;
        if ghost.waiting > 0. {
            continue;
        }
        ghost.waiting += 0.1;
        let distance = pose.translation.distance(player.translation);
        let home = mansion.room.map(|i| &mansion.rooms[i]);
        let stale = ghost.inside
            && distance > 300. * INCH
            && home.is_some_and(|r| {
                !r.always
                    && !r.volume.touches(&pose, body)
                    && !r
                        .adjacent
                        .iter()
                        .any(|&i| mansion.rooms[i].volume.touches(&pose, body))
            });
        if ghost.inside && !mansion.in_house && !raid.active {
            ghost.escape += 0.1;
        } else {
            ghost.escape = 0.;
        }
        if ghost.escape >= 2. || stale {
            audio::fade_out(&mut commands, fx.drone, 0.15);
            native_fx::emit(&mut commands, VANISH, *pose);
            sound(&mut commands, "zmb_ai_ghost_disapparate", pose.translation);
            commands.entity(entity).try_despawn();
            continue;
        }
        if !raid.active {
            continue;
        }
        if pose.translation.distance_squared(ghost.last) < (1. * INCH).powi(2)
            && distance > 144. * INCH
            && !actor.scripted_motion()
        {
            ghost.blocked += 0.1;
        } else {
            ghost.blocked = 0.;
        }
        ghost.last = pose.translation;
        let in_start = mansion.start.as_ref().unwrap().touches(&pose, body);
        let warp = if at_start && !in_start {
            Some(mansion.lower[i % mansion.lower.len()])
        } else if in_start && !at_start && !on_rig {
            Some(mansion.exits[i % mansion.exits.len()])
        } else if ghost.blocked >= 10. || distance > 9600. * INCH {
            Some(
                game.site(if rear {
                    "ghost_back_flying_out_path_start"
                } else {
                    "ghost_front_flying_out_path_start"
                })
                .pose,
            )
        } else {
            None
        };
        if let Some(target) = warp {
            native_fx::emit(&mut commands, VANISH, *pose);
            *pose = target;
            pose.translation.y += CENTER;
            actor.resume_after_physics();
            native_fx::emit(&mut commands, APPEAR, *pose);
            ghost.blocked = 0.;
        }
    }
}

fn reward(mine: &mut MineInventory, grenades: &mut GrenadeInventory) {
    if mine
        .definition
        .as_ref()
        .is_some_and(|id| id.0.ends_with("claymore_zm"))
    {
        mine.count = (mine.count + 1).min(2);
    } else {
        grenades.count = (grenades.count + 1).min(grenades.capacity.min(4));
    }
}

fn drain(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut mansion: ResMut<Mansion>,
    raid: Res<Raid>,
    mut players: Query<
        (Entity, &Vitality, &mut MineInventory, &mut GrenadeInventory),
        With<Player>,
    >,
    mut ghosts: Query<(Entity, &mut Ghost, &Zombie, &Transform, &mut Haunt)>,
    mut queue: ResMut<DamageQueue>,
) {
    let Ok((owner, life, mut mine, mut grenades)) = players.single_mut() else {
        return;
    };
    let mut slowed = false;
    for (e, mut ghost, zombie, pose, mut fx) in &mut ghosts {
        let active = zombie.action == EnemyAnimation::Attack
            && ghost.dying <= 0.
            && life.state() == LifeState::Standing;
        if active != fx.draining && ghost.dying <= 0. {
            native_fx::stop(&mut commands, fx.trail);
            fx.trail = native_fx::attach(
                &mut commands,
                if active { DRAIN } else { TRAIL },
                e,
                Transform::IDENTITY,
            );
            fx.draining = active;
        }
        if !active {
            continue;
        }
        slowed |= raid.active;
        if ghost.cooldown > 0. {
            continue;
        }
        ghost.cooldown = 2.;
        reward(&mut mine, &mut grenades);
        mansion.drains += 1;
        sound(&mut commands, "zmb_ai_ghost_attack", pose.translation);
        if session.points > 0 {
            let taken = session.points.min(2000);
            session.points -= taken;
            mansion.stolen += taken;
            sound(&mut commands, "zmb_ai_ghost_money_drain", pose.translation);
        } else {
            queue.0.push(Impact {
                target: owner,
                attacker: e,
                source: ImpactSource::Enemy(ContentId("enemy.ghost".into())),
                category: DamageCategory::Melee,
                region: HitRegion::Torso,
                amount: 25,
                point: Some(pose.translation),
            });
        }
    }
    if slowed != mansion.slowed {
        if slowed {
            commands.entity(owner).insert(MovementScale(0.5));
        } else {
            commands.entity(owner).remove::<MovementScale>();
        }
        mansion.slowed = slowed;
    }
}

fn resist(ghosts: Query<(), With<Ghost>>, mut queue: ResMut<DamageQueue>) {
    if !ghosts.is_empty() {
        queue.0.retain(|hit| {
            !ghosts.contains(hit.target) || !matches!(hit.source, ImpactSource::Powerup)
        });
    }
}

fn damage(
    mut commands: Commands,
    mut hits: MessageReader<DamageApplied>,
    mut raid: ResMut<Raid>,
    mut mansion: ResMut<Mansion>,
    mut actors: Query<(
        &mut Ghost,
        &Transform,
        &Collider,
        &Haunt,
        Has<PopulationKind>,
    )>,
    mut players: Query<(&mut MineInventory, &mut GrenadeInventory), With<Player>>,
) {
    for hit in hits.read() {
        let Ok((mut ghost, pose, body, fx, counted)) = actors.get_mut(hit.impact.target) else {
            continue;
        };
        let at = hit.impact.point.unwrap_or(pose.translation);
        native_fx::emit(&mut commands, IMPACT, Transform::from_translation(at));
        if !hit.lethal {
            continue;
        }
        if hit.impact.source.player_attributed()
            && let Ok((mut mine, mut grenades)) = players.single_mut()
        {
            reward(&mut mine, &mut grenades);
        }
        native_fx::stop(&mut commands, fx.trail);
        audio::fade_out(&mut commands, fx.drone, 0.1);
        native_fx::emit(&mut commands, DEATH, *pose);
        sound(&mut commands, "zmb_ai_ghost_death", pose.translation);
        ghost.dying = 20. / 30.;
        mansion.kills += 1;
        if counted && raid.active {
            raid.last_death = Some(
                if mansion.pit.as_ref().is_some_and(|v| v.touches(pose, body)) {
                    mansion.pit_perk
                } else {
                    pose.translation - Vec3::Y * CENTER
                },
            );
        }
    }
}

fn pianist_clip(game: &GameDefinition) -> &'static str {
    // ScriptAnimation samples clips bound to the spawned scene. The combat
    // animation catalog does not include the pianist's performance.
    if native_scene(game, MODEL)
        .and_then(|scene| game.scene_clip(scene, PLAYING_PIANO).flatten())
        .is_some()
    {
        PLAYING_PIANO
    } else {
        IDLE
    }
}

fn piano(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut state: ResMut<Piano>,
    mut session: ResMut<Session>,
    scenes: Res<layout::Scenes>,
    mut players: Query<(Entity, &Transform, &Collider, &mut PerkInventory), With<Player>>,
    board: Query<(&Transform, &Collider), With<Bullseye>>,
    mut impacts: MessageReader<crate::projectiles::ProjectileImpact>,
    mut tip: Query<(Entity, &mut UseSite), With<Tip>>,
    mut hits: MessageReader<EnvironmentalHit>,
    mut uses: MessageReader<Activated>,
) {
    let Ok((owner, pose, body, mut perks)) = players.single_mut() else {
        return;
    };
    let Ok((trigger, mut prompt)) = tip.single_mut() else {
        return;
    };
    state.behind = state.chalk.as_ref().is_some_and(|v| v.touches(pose, body));
    let seat = || game.site("ee_mansion_piano_anim_struct").pose;
    let traced = hits.read().any(|shot| {
        shot.attacker == owner
            && board.contains(shot.target)
            && shot.weapon.0.contains("knife_ballistic_")
    });
    // A solid wall can arrest the one-inch projectile just before the
    // surface trace reaches the coplanar brush. Check the actual contact.
    let mut touching = false;
    for hit in impacts.read() {
        if hit.owner != owner || !hit.weapon.0.contains("knife_ballistic_") {
            continue;
        }
        #[cfg(feature = "dev-tools")]
        {
            state.impact = Some(hit.point);
        }
        if let Ok((pose, shape)) = board.single() {
            touching |= contact_query::intersection_test(
                shape,
                pose.translation,
                pose.rotation,
                &Collider::sphere(INCH + 0.0001),
                hit.point,
                Quat::IDENTITY,
            )
            .unwrap_or(false);
        }
    }
    if state.behind && state.seconds <= 0. && (traced || touching) {
        state.shots += 1;
        scenes.play(&mut commands, "saloon_piano_play");
        scenes.play(&mut commands, "mansion_piano_play");
        let ghost = prop(&mut commands, &game, &server, MODEL, seat());
        let mut animation = ScriptAnimation::default();
        animation.play(pianist_clip(&game), true);
        commands.entity(ghost).insert(animation);
        native_fx::emit(&mut commands, APPEAR, seat());
        state.player = Some(ghost);
        state.seconds = 92.8;
        prompt.enabled = !state.rewarded;
    }
    for activated in uses.read() {
        if activated.0 != trigger
            || !prompt.enabled
            || state.seconds <= 0.
            || state.rewarded
            || session.points < 10
        {
            continue;
        }
        session.points -= 10;
        state.rewarded = true;
        prompt.enabled = false;
        crate::perks::grant_random_perk(&game, &mut perks, None, &mut session);
        sound(&mut commands, "zmb_cha_ching", pose.translation);
    }
    if state.seconds > 0. {
        state.seconds = (state.seconds - time.delta_secs()).max(0.);
        if state.seconds <= 0.
            && let Some(e) = state.player.take()
        {
            commands.entity(e).try_despawn();
            native_fx::emit(&mut commands, VANISH, seat());
            sound(&mut commands, "zmb_ai_ghost_death", seat().translation);
            prompt.enabled = false;
        }
    }
}

#[test]
fn pianist_uses_the_ghost_scene_track_even_when_it_is_not_a_combat_animation() {
    use crate::origins::{ContentId, actors::SceneModel, content::PresentationDefinition};

    let mut game = crate::test_support::GAME.clone();
    game.content.animations.clear();
    game.content.presentations = vec![PresentationDefinition {
        id: ContentId(format!("actor.{MODEL}")),
        scene: Some("ghost.glb#Scene0".into()),
        animations: default(),
        sounds: default(),
    }];
    for (path, expected) in [
        (None, IDLE),
        (Some("piano.glb#Animation0".into()), PLAYING_PIANO),
    ] {
        game.scene_models.insert(
            "ghost.glb".into(),
            SceneModel {
                model: MODEL.into(),
                clips: [(PLAYING_PIANO.into(), path)].into(),
            },
        );
        assert_eq!(pianist_clip(&game), expected);
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let Some(mansion) = world.get_resource::<Mansion>() else {
        return;
    };
    let raid = world.resource::<Raid>();
    result["mansion"] = serde_json::json!({
        "active":raid.active,"next":raid.next,"raids":raid.number,"inside":mansion.in_house,
        "bottle":mansion.bottle.and_then(|e|world.get::<Transform>(e).map(|t|t.translation)),
        "room":mansion.room.map(|i|&mansion.rooms[i].name),"health":raid.health,
        "remaining":raid.outside.len(),"drains":mansion.drains,"stolen":mansion.stolen,"kills":mansion.kills,"drops":mansion.drops,
        "rooms":mansion.rooms.iter().map(|r|serde_json::json!({"name":r.name,"position":r.volume.pose.translation})).collect::<Vec<_>>()
    });
    result["mansion"]["actors"]=serde_json::json!(world.query::<(&Ghost,&Transform,&Vitality)>().iter(world).map(|(g,t,v)|serde_json::json!({"position":t.translation,"health":v.current(),"resident":g.inside,"cooldown":g.cooldown})).collect::<Vec<_>>());
    let piano = world.resource::<Piano>();
    let game = world.resource::<GameDefinition>();
    result["piano"] = serde_json::json!({"seconds":piano.seconds,"behind":piano.behind,"rewarded":piano.rewarded,"shots":piano.shots,"line":piano.chalk.as_ref().map(|v|v.pose.translation),"board":game.site("dart_board").pose.translation,"impact":piano.impact});
}
