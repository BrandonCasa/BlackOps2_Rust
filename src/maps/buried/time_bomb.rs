//! Save at grenade release. Only the native player, round and script data
//! travel back in time. Open routes and built devices persist in normal play.
use super::super::exchange::Account;
use super::*;
use crate::{
    barriers::Barriers,
    combat_effects::Wounds,
    damage::DamageQueue,
    enemies::ScriptRate,
    equipment::{GrenadeInventory, TacticalInventory},
    gameplay::Zombie,
    input::GameInput,
    life::{LifeState, Vitality},
    mines::MineInventory,
    movement::{Mobility, Stance},
    origins::{ContentId, WeaponId, ZoneId},
    player_health::Recovery,
    rounds::{Gait, PopulationKind, SpawnZone},
    solo_revive::PerkInventory,
    weapons::AmmoSnapshot,
};
use avian3d::prelude::SpatialQuery;

const ID: &str = "weapon.time_bomb_zm";
const MODEL: &str = "t6_wpn_zmb_timebomb_world";
const DETONATE: &str = "weapon/time_bomb/fx_time_bomb_detonate";
const DEATH: &str = "maps/zombie_buried/fx_buried_time_bomb_death";
const RETURN: &str = "maps/zombie_buried/fx_buried_time_bomb_spawn";

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TimeMachine>()
            .add_message::<Rewound>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                crate::session::reset::<TimeMachine>.in_set(SessionSetup::Prepare),
            )
            .add_systems(
                crate::session::SessionTeardown,
                crate::session::clear::<Rewound>,
            )
            .add_systems(
                FixedUpdate,
                (
                    update.before(GameStep::Movement),
                    (input, trajectory).chain().in_set(UseMap),
                    immune.after(GameStep::Combat).before(GameStep::Damage),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Message)]
pub(super) struct Rewound {
    pub wisp_complete: bool,
    pub future: bool,
}

struct SavedPlayer {
    entity: Entity,
    position: Vec3,
    angles: Vec2,
    height: f32,
    eye: f32,
    shape: Collider,
    stance: Stance,
    inventory: WeaponInventory,
    heat: (f32, bool),
    perks: PerkInventory,
    life: Vitality,
    mine: (Option<WeaponId>, u32),
    lethal: (WeaponId, u32, u32),
    points: u32,
    account: u32,
    locker: Option<AmmoSnapshot>,
    equipment: Option<Recipe>,
    durability: f32,
}

struct SavedEnemy {
    definition: ContentId,
    gait: Gait,
    pose: Transform,
    shape: Collider,
    life: Vitality,
    group: PopulationKind,
    zone: Option<ZoneId>,
    crawler: bool,
    ghost: Option<ghosts::Ghost>,
}

struct Moment {
    player: SavedPlayer,
    enemies: Vec<SavedEnemy>,
    raid: ghosts::Raid,
    round: u32,
    pending: u32,
    spawn: Timer,
    intermission: Option<Timer>,
    wisp_complete: bool,
}

#[derive(Component)]
struct Device {
    velocity: Vec3,
    age: f32,
    stuck: bool,
    tick: Entity,
    highlighted: bool,
}

#[derive(Resource, Default)]
pub(super) struct TimeMachine {
    bomb: Option<Entity>,
    saved: Option<Moment>,
    held: f32,
    was_held: bool,
    release: Option<f32>,
    detonate: Option<f32>,
    warp: Option<f32>,
    protection: f32,
    pub future_ready: bool,
    pub future: f32,
    pub wisp_complete: bool,
    pub restores: u32,
    pub(super) blasts: u32,
    future_trips: u32,
    tpo: Option<Volume>,
}

fn save(world: &mut World, owner: Entity) {
    let player = world.entity(owner);
    let p = player.get::<Player>().unwrap();
    let pose = player.get::<Transform>().unwrap();
    let perks = player.get::<PerkInventory>().unwrap();
    let mine = player.get::<MineInventory>().unwrap();
    let lethal = player.get::<GrenadeInventory>().unwrap();
    let account = world.resource::<Account>();
    let assembly = world.resource::<Assembly>();
    let session = world.resource::<Session>();
    let player = SavedPlayer {
        entity: owner,
        position: feet(p, pose),
        angles: Vec2::new(p.yaw, p.pitch),
        height: p.height,
        eye: p.eye_height,
        shape: player.get::<Collider>().unwrap().clone(),
        stance: player.get::<Mobility>().unwrap().stance,
        inventory: player.get::<WeaponInventory>().unwrap().clone(),
        heat: world.resource::<paralyzer::Gun>().snapshot_heat(),
        life: *player.get::<Vitality>().unwrap(),
        perks: PerkInventory {
            owned: perks.owned.clone(),
            solo_charges: perks.solo_charges,
            solo_purchases: perks.solo_purchases,
            earned_slots: perks.earned_slots,
        },
        mine: (mine.definition.clone(), mine.count),
        lethal: (lethal.definition.clone(), lethal.count, lethal.capacity),
        account: account.balance,
        locker: account.locker.clone(),
        points: session.points,
        equipment: assembly.equipment,
        durability: assembly.durability,
    };
    let mut snapshot = Moment {
        player,
        enemies: Vec::new(),
        raid: world.resource::<ghosts::Raid>().clone(),
        round: session.round,
        pending: session.pending,
        spawn: session.spawn_timer.clone(),
        intermission: session.intermission.clone(),
        wisp_complete: world.resource::<TimeMachine>().wisp_complete,
    };
    for (z, pose, shape, life, kind, zone, ghost) in world
        .query::<(
            &Zombie,
            &Transform,
            &Collider,
            &Vitality,
            &PopulationKind,
            Option<&SpawnZone>,
            Option<&ghosts::Ghost>,
        )>()
        .iter(world)
    {
        if life.state() != LifeState::ActorAlive || *kind == PopulationKind::GeneratorDefender {
            continue;
        }
        if !z.completed_emerging() {
            snapshot.pending = snapshot.pending.saturating_add(1);
            continue;
        }
        snapshot.enemies.push(SavedEnemy {
            definition: z.definition.clone(),
            gait: z.gait,
            pose: *pose,
            shape: shape.clone(),
            life: *life,
            group: *kind,
            zone: zone.map(|z| z.0.clone()),
            crawler: z.crawler(),
            ghost: ghost.cloned(),
        });
    }
    world.resource_mut::<TimeMachine>().saved = Some(snapshot);
}

fn clear_enemies(world: &mut World) {
    let actors: Vec<_> = world
        .query::<(Entity, &Transform, &Vitality, &Zombie)>()
        .iter(world)
        .filter(|(_, _, h, _)| h.state() == LifeState::ActorAlive)
        .map(|(e, t, _, _)| (e, *t))
        .collect();
    for (e, t) in actors {
        world.resource_mut::<Barriers>().release(e);
        native_fx::emit(&mut world.commands(), DEATH, t);
        world.despawn(e);
    }
    let pending: Vec<_> = world
        .query_filtered::<Entity, With<crate::rounds::ReplacementHealth>>()
        .iter(world)
        .collect();
    for e in pending {
        world.despawn(e);
    }
}

fn future(world: &mut World, owner: Entity) {
    save(world, owner);
    clear_enemies(world);
    let mut session = world.resource_mut::<Session>();
    session.round = 115;
    session.pending = 115;
    session.intermission = None;
    session.spawn_timer = Timer::from_seconds(0.05, TimerMode::Once);
    world.resource_mut::<Locks>().ghosts = false;
    world.resource_mut::<ghosts::Raid>().active = false;
    let mut state = world.resource_mut::<TimeMachine>();
    state.future = 60.;
    state.future_trips += 1;
    state.protection = 2.;
    world.resource_mut::<BuriedVision>().noir = true;
}

fn restore(world: &mut World) {
    let Some(moment) = world.resource_mut::<TimeMachine>().saved.take() else {
        return;
    };
    let data = moment.player;
    let owner = data.entity;
    if world.get::<Player>(owner).is_none() {
        return;
    }
    clear_enemies(world);
    let mut session = world.resource_mut::<Session>();
    session.round = moment.round;
    session.pending = moment.pending;
    session.spawn_timer = moment.spawn;
    session.intermission = moment.intermission;
    session.points = data.points;
    let mut account = world.resource_mut::<Account>();
    account.balance = data.account;
    account.locker = data.locker.clone();
    let mut profile = world.resource_mut::<Profile>();
    profile.balance = data.account;
    profile.locker = data.locker;
    world
        .resource_mut::<paralyzer::Gun>()
        .restore_heat(data.heat);
    let mut assembly = world.resource_mut::<Assembly>();
    assembly.equipment = data.equipment;
    assembly.durability = data.durability;
    let mut inventory = data.inventory;
    inventory.cancel_action();
    let eye;
    {
        let mut query = world.query::<(
            &mut Player,
            &mut Transform,
            &mut Mobility,
            &mut GrenadeInventory,
            &mut MineInventory,
            &mut Recovery,
        )>();
        let Ok((mut player, mut pose, mut mobility, mut grenade, mut mine, mut recovery)) =
            query.get_mut(world, owner)
        else {
            return;
        };
        player.height = data.height;
        player.eye_height = data.eye;
        player.crouched = data.stance == Stance::Crouched;
        player.prone = data.stance == Stance::Prone;
        player.yaw = data.angles.x;
        player.pitch = data.angles.y;
        player.velocity = Vec3::ZERO;
        player.grounded = false;
        pose.translation = data.position + Vec3::Y * data.height * 0.5;
        eye = player.eye(&pose);
        *mobility = Mobility::default();
        mobility.stance = data.stance;
        mobility.peak = data.position.y;
        mobility.fall_origin = data.position.y;
        grenade.cancel();
        (grenade.definition, grenade.count, grenade.capacity) = data.lethal;
        mine.cancel();
        (mine.definition, mine.count) = data.mine;
        recovery.immunity = 2.;
    }
    world.entity_mut(owner).insert((
        inventory,
        data.perks,
        data.life,
        data.shape,
        crate::movement::platforms::PlatformSupport::default(),
        crate::player::PreviousEye(eye),
    ));
    world.commands().queue(crate::rendering::reset_history);
    world.resource_mut::<Locks>().ghosts = moment.raid.active;
    *world.resource_mut::<ghosts::Raid>() = moment.raid;
    for z in moment.enemies {
        let pose = z.pose;
        let mut wounds = Wounds::default();
        wounds.crawler = z.crawler;
        let mut e = world.spawn((
            SessionEntity,
            Zombie::new(pose.translation, z.definition, z.gait),
            z.shape,
            z.life,
            z.group,
            pose,
            wounds,
            Visibility::Inherited,
            ScriptRate(0.2),
            Name::new("Returning zombie"),
        ));
        if let Some(ghost) = z.ghost {
            e.insert(ghost);
        }
        if let Some(zone) = z.zone {
            e.insert(SpawnZone(zone));
        }
        native_fx::emit(&mut world.commands(), RETURN, pose);
    }
    let future = world.resource::<BuriedVision>().noir;
    world.resource_mut::<BuriedVision>().noir = false;
    world.resource_mut::<TimeMachine>().restores += 1;
    world.write_message(Rewound {
        wisp_complete: moment.wisp_complete,
        future,
    });
}

fn begin(
    commands: &mut Commands,
    state: &mut TimeMachine,
    locks: &mut Locks,
    owner: Entity,
    tpo: bool,
    position: Vec3,
) {
    state.bomb = None;
    state.blasts += 1;
    state.held = 0.;
    state.detonate = None;
    state.release = None;
    native_fx::emit(commands, DETONATE, Transform::from_translation(position));
    sound(commands, "zmb_timebomb_3d_timer_end", position);
    if tpo {
        sound(commands, "zmb_timebomb_timechange_2d_sq", position);
        commands.queue(move |world: &mut World| future(world, owner));
    } else {
        sound(commands, "zmb_timebomb_timechange_2d", position);
        state.warp = Some(0.);
        locks.rewind = true;
        state.protection = 6.;
    }
}

fn input(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    input: Res<GameInput>,
    mut state: ResMut<TimeMachine>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut locks: ResMut<Locks>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &Collider,
        &Vitality,
        &mut TacticalInventory,
        &GrenadeInventory,
    )>,
    devices: Query<(&Device, &Transform)>,
) {
    if state.future > 0. || state.warp.is_some() {
        return;
    }
    let Ok((owner, player, pose, body, life, mut tactical, grenade)) = players.single_mut() else {
        return;
    };
    let held = input.tactical_held;
    let pressed = held && !state.was_held;
    let released = !held && state.was_held;
    state.was_held = held;
    let Some(stock) = tactical.0.as_mut().filter(|t| t.definition.0 == ID) else {
        if let Some(e) = state.bomb.take() {
            if let Ok((device, _)) = devices.get(e) {
                crate::audio::fade_out(&mut commands, device.tick, 0.1);
            }
            commands.entity(e).try_despawn();
            state.saved = None;
        }
        state.held = 0.;
        state.release = None;
        state.detonate = None;
        return;
    };
    if life.state() != LifeState::Standing || grenade.busy() || stock.busy() {
        state.held = 0.;
        return;
    }
    let dt = time.delta_secs();
    let armed = state
        .bomb
        .and_then(|e| devices.get(e).ok())
        .is_some_and(|(dev, _)| dev.stuck || dev.age >= 0.6);
    if held && state.release.is_none() && state.detonate.is_none() && (stock.count > 0 || armed) {
        if pressed {
            state.held = 0.;
        }
        state.held += dt;
    }
    if released && state.held > 0. {
        if armed && state.saved.is_some() && (stock.count == 0 || state.held < 0.6) {
            state.detonate = Some(0.23);
        } else if stock.count > 0 {
            state.release = Some(0.15);
        }
        state.held = 0.;
    }
    if let Some(left) = state.detonate {
        if left > dt {
            state.detonate = Some(left - dt);
            return;
        }
        state.detonate = None;
        if let Some(e) = state.bomb
            && let Ok((device, position)) = devices.get(e)
        {
            let tpo = state.future_ready
                && device.highlighted
                && state.tpo.as_ref().is_some_and(|s| s.touches(pose, body));
            crate::audio::fade_out(&mut commands, device.tick, 0.1);
            commands.entity(e).despawn();
            begin(
                &mut commands,
                &mut state,
                &mut locks,
                owner,
                tpo,
                position.translation,
            );
        }
    }
    if let Some(left) = state.release {
        if left > dt {
            state.release = Some(left - dt);
            return;
        }
        state.release = None;
        if stock.count == 0 {
            return;
        }
        if let Some(e) = state.bomb.take() {
            if let Ok((device, _)) = devices.get(e) {
                crate::audio::fade_out(&mut commands, device.tick, 0.1);
            }
            commands.entity(e).try_despawn();
        }
        stock.count -= 1;
        let launch = player.eye(pose);
        let facing = forward(player);
        let bomb = prop(
            &mut commands,
            &game,
            &server,
            MODEL,
            Transform::from_translation(launch).with_rotation(Quat::from_rotation_y(player.yaw)),
        );
        state.bomb = Some(bomb);
        state.tpo = Some(Volume::new(game.site("sq_tpo_timebomb_volume")));
        let tick = crate::audio::emit_loop(
            &mut commands,
            "zmb_timebomb_3d_timer",
            crate::audio::SoundSource::attached(bomb),
        );
        sound(&mut commands, "zmb_timebomb_plant_2d", launch);
        commands.entity(bomb).insert(Device {
            velocity: facing * 650. * INCH + player.velocity,
            age: 0.,
            stuck: false,
            tick,
            highlighted: false,
        });
        commands.queue(move |world: &mut World| save(world, owner));
    }
}

fn trajectory(
    mut commands: Commands,
    state: Res<TimeMachine>,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    actors: Query<Entity, Or<(With<Player>, With<Zombie>)>>,
    surfaces: Query<&crate::audio::SurfaceSound>,
    mut devices: Query<(Entity, &mut Transform, &mut Device)>,
) {
    let dt = time.delta_secs();
    for (e, mut pose, mut device) in &mut devices {
        if !device.stuck {
            device.age += dt;
            let travel = device.velocity * dt - Vec3::Y * game.tuning.gravity * dt * dt * 0.5;
            device.velocity.y -= game.tuning.gravity * dt;
            let dir = Dir3::new(travel).unwrap_or(Dir3::NEG_Y);
            if let Some(hit) = spatial.cast_ray_predicate(
                pose.translation,
                dir,
                travel.length(),
                true,
                &crate::environment::solids(&actors),
                &|hit| !sensors.contains(hit),
            ) {
                pose.translation += *dir * hit.distance + hit.normal * (1.5 * INCH);
                pose.rotation = Quat::from_rotation_arc(Vec3::Y, hit.normal) * pose.rotation;
                device.stuck = true;
                let alias = surfaces
                    .get(hit.entity)
                    .ok()
                    .and_then(|s| {
                        crate::audio::resolve_alias(&game, &format!("wpn_satchel_plant_{}", s.0))
                    })
                    .unwrap_or("wpn_satchel_plant_default");
                sound(&mut commands, alias, pose.translation);
            } else {
                pose.translation += travel;
            }
        }
        if device.stuck
            && state.future_ready
            && !device.highlighted
            && state
                .tpo
                .as_ref()
                .is_some_and(|volume| volume.touches(&pose, &Collider::sphere(2. * INCH)))
        {
            device.highlighted = true;
            native_fx::attach(
                &mut commands,
                "maps/zombie_buried/fx_buried_ghost_drain",
                e,
                Transform::IDENTITY,
            );
        }
    }
}

fn update(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut state: ResMut<TimeMachine>,
    mut input: ResMut<GameInput>,
    mut locks: ResMut<Locks>,
    mut vision: ResMut<BuriedVision>,
    actors: Query<Entity, With<Zombie>>,
    players: Query<&Transform, With<Player>>,
    devices: Query<&Transform, With<Device>>,
) {
    let device = state
        .bomb
        .and_then(|e| devices.get(e).ok())
        .map(|t| t.translation);
    let saved = device.and_then(|_| state.saved.as_ref().map(|s| s.round));
    if vision.device != device || vision.saved_round != saved {
        vision.device = device;
        vision.saved_round = saved;
    }
    let dt = time.delta_secs();
    state.protection = (state.protection - dt).max(0.);
    if state.future > 0. {
        state.future = (state.future - dt).max(0.);
        if state.future <= 0. {
            state.warp = Some(0.);
            state.protection = 6.;
            locks.rewind = true;
            if let Ok(p) = players.single() {
                sound(&mut commands, "zmb_timebomb_timechange_2d", p.translation);
            }
        }
    }
    let Some(elapsed) = state.warp else { return };
    let t = elapsed + dt;
    let alpha = if t < 4. {
        t.min(2.) * 0.5
    } else {
        1. - (t - 4.) * 0.5
    };
    vision.time_bomb = (alpha.clamp(0., 1.) * 40.).round() / 40.;
    if t < 4. {
        input.clear();
    } else if elapsed < 4. {
        commands.queue(restore);
        locks.rewind = false;
    }
    let stage = |seconds: f32| -> usize { (seconds * 2.).floor() as usize };
    if elapsed == 0. || stage(elapsed) != stage(t) {
        let rate = [
            0.8, 0.6, 0.4, 0.2, 0.05, 0.05, 0.05, 0.05, 0.2, 0.4, 0.6, 0.8,
        ]
        .get(stage(t))
        .copied();
        for e in &actors {
            if let Some(rate) = rate {
                commands.entity(e).try_insert(ScriptRate(rate));
            } else {
                commands.entity(e).try_remove::<ScriptRate>();
            }
        }
    }
    state.warp = (t < 6.).then_some(t);
}

fn immune(
    state: Res<TimeMachine>,
    players: Query<(), With<Player>>,
    mut queue: ResMut<DamageQueue>,
) {
    if state.protection > 0. {
        queue.0.retain(|hit| !players.contains(hit.target));
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let Some(state) = world.get_resource::<TimeMachine>() else {
        return;
    };
    let current = state
        .bomb
        .and_then(|e| world.get::<Transform>(e).zip(world.get::<Device>(e)));
    let armed = current.is_some_and(|(_, d)| d.stuck || d.age >= 0.6);
    result["time_bomb"] = serde_json::json!({
        "deployed":state.bomb.is_some(),"position":current.map(|(t,_)|t.translation),"armed":armed,
        "warp":state.warp,"marked":current.is_some_and(|(_,d)|d.highlighted),
        "round":state.saved.as_ref().map(|s|s.round),"enemies":state.saved.as_ref().map(|s|s.enemies.len()),
        "points":state.saved.as_ref().map(|s|s.player.points),"restores":state.restores,"uses":state.blasts,
        "future":state.future,"trips":state.future_trips,
        "target":state.tpo.as_ref().map(|p|p.pose.translation),
    });
}
