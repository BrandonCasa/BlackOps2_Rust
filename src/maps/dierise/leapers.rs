use super::*;
use crate::access::{ZONE_SENSOR_LAYER, ZoneSensor};
use crate::{
    damage::{DamageApplied, EnemyDeath},
    enemies::{body_center, body_shape},
    gameplay::Zombie,
    life::{LifeState, Vitality},
    native_fx,
    origins::{EnemyAnimation, ZoneId},
    powerups::spawn_named,
    rounds::{Gait, PopulationKind, RoundStarted, SpawnZone},
};
use avian3d::prelude::{ColliderDisabled, SpatialQuery, SpatialQueryFilter};

struct Spawn {
    zone: ZoneId,
    pose: Transform,
    jump: Option<String>,
    used: bool,
}

#[derive(Resource, Default)]
struct Waves {
    next: u32,
    wave: u32,
    active: bool,
    sites: Vec<Spawn>,
    delay: f32,
    start_shots: u32,
    hits: u32,
    kills: u32,
    perfect: u32,
    ending: f32,
    leaps: u32,
    announced: bool,
}

#[derive(Component)]
struct Leaper {
    voice: f32,
    step: f32,
    position: Vec3,
    moved: f32,
    samples: u32,
    zone_check: f32,
    in_zone: bool,
    in_bounds: bool,
    chase_time: f32,
    outside: f32,
    shaft: f32,
    cooldown: f32,
    trail: Option<Entity>,
    impact: Option<f32>,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Waves>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            setup.in_set(SessionSetup::World),
        )
        .add_systems(
            FixedUpdate,
            (chase, waves)
                .chain()
                .in_set(GameStep::Rounds)
                .after(crate::rounds::advance)
                .run_if(in_state(GameState::Playing))
                .run_if(crate::cheats::rounds_active),
        );
}

fn setup(game: Res<GameDefinition>, mut waves: ResMut<Waves>) {
    let sites = game
        .sites
        .spawners("leaper_location")
        .map(|(s, zone)| {
            let jump = match s.get("script_parameters") {
                "emerge_top" => Some("zm_spawn_elevator_from_ceiling".to_string()),
                "emerge_bottom" => Some("zm_spawn_elevator_from_floor".to_string()),
                _ => match s.get("script_string") {
                    "" | "find_flesh" => None,
                    name => Some(format!("leap_{name}")),
                },
            };
            Spawn {
                zone,
                pose: s.pose,
                jump,
                used: false,
            }
        })
        .collect();
    *waves = Waves { sites, ..default() };
}

/// Never leave an occupied zone just because all of its spots have been used.
/// Only reset the spots in the selected zones when starting the next cycle.
fn select_spawn<'a>(
    sites: &'a mut [Spawn],
    access: &ZoneAccess,
    session: &mut Session,
    candidates: &mut Vec<usize>,
) -> Option<&'a Spawn> {
    candidates.clear();
    for zones in [&access.occupied, &access.active] {
        if zones.is_empty() {
            continue;
        }
        candidates.extend(
            sites
                .iter()
                .enumerate()
                .filter_map(|(i, s)| zones.contains(&s.zone).then_some(i)),
        );
        if !candidates.is_empty() {
            break;
        }
    }
    if candidates.is_empty() {
        return None;
    }
    if candidates.iter().all(|&i| sites[i].used) {
        for &i in candidates.iter() {
            sites[i].used = false;
        }
    } else {
        candidates.retain(|&i| !sites[i].used);
    }
    let &i = session.draw(candidates)?;
    sites[i].used = true;
    Some(&sites[i])
}

fn waves(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut rounds: MessageReader<RoundStarted>,
    mut hits: MessageReader<DamageApplied>,
    mut deaths: MessageReader<EnemyDeath>,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    access: Res<ZoneAccess>,
    mut paused: ResMut<SuspendRounds>,
    mut w: ResMut<Waves>,
    mut candidates: Local<Vec<usize>>,
    leapers: Query<(&Transform, &Vitality, &Zombie, Has<PopulationKind>), With<Leaper>>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
) {
    for round in rounds.read() {
        if w.next == 0 {
            w.next = round.round + 4 + session.random() % 3;
        }
        if round.round == w.next {
            w.active = true;
            w.next = round.round + 4 + session.random() % 2;
            w.wave += 1;
            w.start_shots = session.shots;
            w.hits = 0;
            w.kills = 0;
            w.delay = 2.;
            w.announced = false;
            w.ending = 0.;
            for site in &mut w.sites {
                site.used = false;
            }
            paused.0 = true;
            session.pending = 6;
        }
    }
    if !w.active && leapers.is_empty() {
        hits.clear();
        deaths.clear();
        return;
    }
    let dt = time.delta_secs();
    if w.ending > 0. {
        w.ending = (w.ending - dt).max(0.);
        if w.ending == 0. {
            w.active = false;
            paused.0 = false;
        }
        return;
    }
    let enemy = game
        .content
        .enemies
        .iter()
        .find(|e| e.family == "leaper")
        .expect("Die Rise leaper rig");
    let offset = body_center(enemy, false);
    for hit in hits.read() {
        if hit.aimed_bullet
            && leapers
                .get(hit.impact.target)
                .is_ok_and(|(_, _, _, counted)| counted)
        {
            w.hits += 1;
        }
    }
    for death in deaths.read() {
        let Ok((pose, _, zombie, counted)) = leapers.get(death.0.impact.target) else {
            continue;
        };
        if !zombie.known_damage && death.0.impact.source.id() == hazards::SHAFT {
            continue;
        }
        let point = pose.translation - offset;
        sound(&mut commands, "zmb_vocals_leaper_death", point);
        native_fx::emit(
            &mut commands,
            "maps/zombie/fx_zmb_leaper_death",
            Transform::from_translation(point),
        );
        if !counted || !w.active {
            continue;
        }
        w.kills += 1;
        if w.kills == 6 {
            let start = point + Vec3::Y * 10. * INCH;
            let floor = spatial
                .cast_ray(
                    start,
                    Dir3::NEG_Y,
                    160. * INCH,
                    false,
                    &crate::environment::solids(sensors.iter().chain([death.0.impact.target])),
                )
                .map_or(point, |hit| start - Vec3::Y * hit.distance);
            spawn_named(&mut commands, &game, &server, "full_ammo", floor);
            if session.shots.saturating_sub(w.start_shots) == w.hits {
                session.award(2000);
                w.perfect += 1;
                spawn_named(
                    &mut commands,
                    &game,
                    &server,
                    "random_perk",
                    floor + Vec3::new(30., 0., -30.) * INCH,
                );
            }
            w.ending = 8.;
            return;
        }
    }
    if !w.active {
        return;
    }
    w.delay -= dt;
    if !w.announced && w.delay <= 1. {
        w.announced = true;
        sound(&mut commands, "vox_zmba_event_dogstart_0", Vec3::ZERO);
    }
    if w.delay > 0. || session.pending == 0 {
        return;
    }
    let live = leapers
        .iter()
        .filter(|(_, v, _, counted)| *counted && v.state() == LifeState::ActorAlive)
        .count();
    if live >= 2 {
        w.delay = 2.;
        return;
    }
    let wave = w.wave;
    let Some(site) = select_spawn(&mut w.sites, &access, &mut session, &mut candidates) else {
        w.delay = 0.2;
        return;
    };
    let entity = spawn(
        &mut commands,
        &mut session,
        enemy,
        wave,
        site.pose,
        site.jump.as_deref(),
    );
    commands
        .entity(entity)
        .insert((PopulationKind::Special, SpawnZone(site.zone.clone())));
    session.admitted_spawn();
    w.delay = [3., 2.5, 2., 1.5][(wave - 1).min(3) as usize] - (6 - session.pending) as f32 / 6.;
}

pub(crate) fn spawn_leaper(
    world: &mut World,
    enemy: &crate::origins::content::EnemyDefinition,
    pose: Transform,
) -> Entity {
    let wave = world.resource::<Waves>().wave.max(1);
    world.resource_scope(|world, mut session: Mut<Session>| {
        spawn(&mut world.commands(), &mut session, enemy, wave, pose, None)
    })
}

fn spawn(
    commands: &mut Commands,
    session: &mut Session,
    enemy: &crate::origins::content::EnemyDefinition,
    wave: u32,
    pose: Transform,
    jump: Option<&str>,
) -> Entity {
    let position = pose.translation + body_center(enemy, false);
    let mut zombie =
        Zombie::new(position, enemy.id.clone(), Gait::Run).with_locomotion_seed(session.random());
    if let Some(key) = jump {
        let clip = &enemy.traversals[key][0];
        zombie.scripted_traverse(position, pose.rotation, key, clip);
    }
    let hp = [400, 900, 1300, 1600][(wave - 1).min(3) as usize];
    let entity = commands
        .spawn((
            SessionEntity,
            zombie,
            Leaper {
                voice: 2. + (session.random() % 2) as f32,
                step: 1.,
                position,
                moved: 0.,
                samples: 0,
                zone_check: 0.,
                in_zone: false,
                in_bounds: false,
                chase_time: 0.,
                outside: 0.,
                shaft: 0.,
                cooldown: 0.5,
                trail: None,
                impact: None,
            },
            Vitality::ordinary_actor(hp, hp).unwrap(),
            body_shape(enemy, false),
            Transform::from_translation(position).with_rotation(pose.rotation),
            Visibility::Inherited,
            Name::new("Jumping Jack"),
        ))
        .id();
    native_fx::emit(
        commands,
        "maps/zombie/fx_zmb_leaper_spawn",
        Transform::from_translation(position),
    );
    sound(commands, "zmb_vocals_leaper_spawn", position);
    sound(commands, "zmb_leaper_spawn_fx", position);
    entity
}

fn chase(
    mut commands: Commands,
    mut session: ResMut<Session>,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut w: ResMut<Waves>,
    mut actors: Query<(
        Entity,
        &mut Zombie,
        &mut Transform,
        &Collider,
        &Vitality,
        &mut Leaper,
        Has<PopulationKind>,
    )>,
    player: Query<(Entity, &Transform), (With<Player>, Without<Leaper>)>,
    access: Res<ZoneAccess>,
    zones: Query<&ZoneSensor>,
    spatial: SpatialQuery,
    sensors: crate::environment::SceneSensors,
) {
    if actors.is_empty() {
        return;
    }
    let Ok((player_id, player)) = player.single() else {
        return;
    };
    let enemy = game
        .content
        .enemies
        .iter()
        .find(|e| e.family == "leaper")
        .unwrap();
    let dt = time.delta_secs();
    let mut filter = crate::environment::solids(&sensors);
    let zone_filter = SpatialQueryFilter::from_mask(ZONE_SENSOR_LAYER);
    for (entity, mut zombie, mut pose, shape, life, mut leaper, counted) in &mut actors {
        let feet = pose.translation - body_center(enemy, false);
        if zombie.action != EnemyAnimation::Traverse || life.state() != LifeState::ActorAlive {
            if let Some(trail) = leaper.trail.take() {
                native_fx::stop(&mut commands, trail);
            }
            leaper.impact = None;
        }
        if life.state() != LifeState::ActorAlive {
            continue;
        }
        leaper.voice -= dt;
        if leaper.voice <= 0. {
            if player.translation.distance_squared(feet) > (150. * INCH).powi(2) {
                sound(&mut commands, "zmb_vocals_leaper_ambience", feet);
            }
            leaper.voice = 1. + (session.random() % 11) as f32 * 0.05;
        }
        if leaper.impact.is_some_and(|t| zombie.elapsed >= t) {
            leaper.impact = None;
            native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_leaper_wall_impact",
                Transform::from_translation(feet),
            );
        }
        // Entry animations can start on another building, outside any playable volume.
        if leaper.chase_time > 0. || !zombie.scripted_motion() {
            leaper.chase_time += dt;
        }
        leaper.zone_check -= dt;
        if leaper.zone_check <= 0. {
            leaper.zone_check += 0.2;
            leaper.in_zone = false;
            leaper.in_bounds = false;
            let mut shaft = false;
            spatial.shape_intersections_callback(
                shape,
                pose.translation,
                pose.rotation,
                &zone_filter,
                |id| {
                    if let Ok(sensor) = zones.get(id) {
                        leaper.in_bounds = true;
                        leaper.in_zone |= access.occupied.contains(&sensor.zone);
                        shaft |= sensor.zone.0 == "zone.orange_elevator_shaft_bottom";
                    }
                    !(shaft && leaper.in_zone)
                },
            );
            if shaft
                && zombie
                    .traversal_start()
                    .is_some_and(|start| start.y - pose.translation.y > 300. * INCH)
            {
                if leaper.shaft >= 3. {
                    zombie.resume_after_physics();
                    commands.entity(entity).remove::<ColliderDisabled>();
                    pose.translation =
                        Vec3::new(3780., 1887., -1750.) * INCH + body_center(enemy, false);
                    leaper.shaft = 0.;
                    leaper.outside = 0.;
                    continue;
                }
                leaper.shaft += 0.2;
            } else {
                leaper.shaft = 0.;
            }
        }
        leaper.step -= dt;
        if leaper.step <= 0. {
            leaper.step += 1.;
            if leaper.in_bounds || leaper.chase_time == 0. {
                leaper.outside = 0.;
            } else if leaper.outside > 2. && leaper.chase_time > 3. && !zombie.scripted_motion() {
                sound(&mut commands, "zmb_vocals_leaper_fall", feet);
                commands.entity(entity).despawn();
                if counted {
                    session.pending += 1;
                }
                continue;
            } else {
                leaper.outside += 1.;
            }
            let delta = leaper.position.distance_squared(pose.translation);
            leaper.moved += delta;
            leaper.position = pose.translation;
            leaper.samples += 1;
            if leaper.samples == 3 {
                if leaper.moved < (24. * INCH).powi(2) {
                    if let Some(trail) = leaper.trail.take() {
                        native_fx::stop(&mut commands, trail);
                    }
                    commands.entity(entity).despawn();
                    if counted {
                        session.pending += 1;
                    }
                    continue;
                }
                leaper.samples = 0;
                leaper.moved = 0.;
            }
        }
        if zombie.action == EnemyAnimation::Attack
            || zombie.scripted_motion()
            || zombie.stunned > 0.
        {
            leaper.cooldown = if zombie.action == EnemyAnimation::Attack {
                1.5
            } else {
                0.5
            };
            if zombie.action == EnemyAnimation::Attack || zombie.stunned > 0. {
                leaper.moved = (24. * INCH).powi(2);
            }
            continue;
        }
        leaper.cooldown -= dt;
        if leaper.cooldown > 0. {
            continue;
        }
        leaper.cooldown = 0.1;
        if game.sites.named("leaper_no_jump_trigger").any(|s| {
            s.collider.as_ref().is_some_and(|c| {
                c.contains_point(s.pose.translation, s.pose.rotation, pose.translation)
            })
        }) {
            continue;
        }
        filter.excluded_entities.insert(entity);
        let trace = |a: Vec3, b: Vec3| {
            let d = b - a;
            spatial.cast_ray(a, Dir3::new(d).ok()?, d.length(), false, &filter)
        };
        if !leaper.in_zone
            && trace(pose.translation, player.translation)
                .is_some_and(|hit| hit.entity != player_id)
        {
            filter.excluded_entities.remove(&entity);
            continue;
        }
        let mut options = Vec::new();
        for key in [
            "zm_wall_up",
            "zm_wall_left",
            "zm_wall_left_large",
            "zm_wall_right",
            "zm_wall_right_large",
        ] {
            if key
                .strip_suffix("_large")
                .is_some_and(|small| options.iter().any(|&(k, _)| k == small))
            {
                continue;
            }
            let track = &enemy.traversals[key][0];
            let hit_time = game
                .content
                .animations
                .iter()
                .find(|a| a.id == track.animation)
                .and_then(|a| a.notifications.iter().find(|n| n.event == "wallhit"))
                .map(|n| n.seconds);
            let up = key == "zm_wall_up";
            let mid_time = if up {
                track.seconds * 0.488
            } else if let Some(time) = hit_time {
                time
            } else {
                continue;
            };
            let point = |p: &[f32; 4]| feet + pose.rotation * Vec3::new(p[1], p[2], p[3]);
            let mid = point(
                track
                    .motion
                    .iter()
                    .min_by(|a, b| (a[0] - mid_time).abs().total_cmp(&(b[0] - mid_time).abs()))
                    .unwrap(),
            ) + Vec3::Y * if up { 6. } else { 48. } * INCH;
            let end = point(track.motion.last().unwrap());
            let Some(hit) = trace(feet, mid) else {
                continue;
            };
            let mut forward = feet.lerp(end, 0.5);
            forward.y = mid.y;
            if hit.entity == player_id
                || hit.distance / feet.distance(mid) < if up { 0.9 } else { 0.2 }
                || (!up && trace(forward, mid).is_none())
            {
                continue;
            }
            let contact = feet + (mid - feet).normalize_or_zero() * (hit.distance - 0.01);
            if trace(contact, end).is_some()
                || trace(end + Vec3::Y * 24. * INCH, end - Vec3::Y * 60. * INCH).is_none()
            {
                continue;
            }
            options.push((key, hit_time));
        }
        filter.excluded_entities.remove(&entity);
        if options.is_empty() {
            continue;
        }
        let (key, hit_time) = options[session.random() as usize % options.len()];
        zombie.scripted_traverse(
            pose.translation,
            pose.rotation,
            key,
            &enemy.traversals[key][0],
        );
        leaper.impact = hit_time;
        leaper.trail = Some(native_fx::attach(
            &mut commands,
            "maps/zombie/fx_zmb_leaper_trail",
            entity,
            Transform::IDENTITY,
        ));
        w.leaps += 1;
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &World, result: &mut serde_json::Value) {
    if let Some(w) = world.get_resource::<Waves>() {
        result["leapers"] = serde_json::json!({"active":w.active,"wave":w.wave,"next":w.next,
            "kills":w.kills,"hits":w.hits,"perfect":w.perfect,"ending":w.ending,"leaps":w.leaps,
            "sites":w.sites.len(),"start_shots":w.start_shots});
    }
}

#[test]
fn leapers_exhaust_occupied_stops_before_resetting_only_that_zone() {
    let mut sites = ["a", "a", "b"].map(|zone| Spawn {
        zone: ZoneId(zone.into()),
        pose: Transform::IDENTITY,
        jump: None,
        used: false,
    });
    let mut session = Session::default();
    let mut candidates = vec![usize::MAX];
    let mut access = ZoneAccess::default();
    let seed = session.seed;
    assert!(select_spawn(&mut sites, &access, &mut session, &mut candidates).is_none());
    assert_eq!(session.seed, seed);
    access.active.insert(ZoneId("b".into()));
    select_spawn(&mut sites, &access, &mut session, &mut candidates).unwrap();
    assert!(sites[2].used);
    access.occupied.insert(ZoneId("a".into()));
    for _ in 0..2 {
        assert_eq!(
            select_spawn(&mut sites, &access, &mut session, &mut candidates)
                .unwrap()
                .zone
                .0,
            "a"
        );
    }
    assert!(sites.iter().all(|s| s.used));
    select_spawn(&mut sites, &access, &mut session, &mut candidates).unwrap();
    assert_ne!(sites[0].used, sites[1].used);
    assert!(sites[2].used);
}
