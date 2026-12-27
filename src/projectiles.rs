use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, SessionEntity},
    origins::{DamageCategory, WeaponDefinition, WeaponId},
};
use avian3d::prelude::*;
use bevy::{
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};

const PROJECTILE_RADIUS: f32 = 0.0254;
const FIRE_SHOT_INTERVAL: f32 = 0.35;

#[derive(Clone, Copy)]
enum Flight {
    Standard,
    Dud,
    WindCone { cosine: f32, damage: u32 },
    LightningBall { range: f32 },
}

#[derive(Component)]
pub(crate) struct WeaponProjectile {
    owner: Entity,
    weapon_index: usize,
    flight: Flight,
    velocity: Vec3,
    remaining: f32,
    trail: Option<Entity>,
    loop_sound: Option<Entity>,
    traveled: f32,
    detonate: bool,
}
impl WeaponProjectile {
    fn environment_hit(
        &self,
        weapon: &WeaponDefinition,
        target: Entity,
        point: Vec3,
        direction: Dir3,
    ) -> crate::environment::support::EnvironmentalHit {
        crate::environment::support::EnvironmentalHit {
            target,
            attacker: self.owner,
            weapon: weapon.id.clone(),
            category: weapon.category,
            native_mod: crate::environment::support::weapon_damage_mod(Some(weapon), false),
            amount: weapon.damage,
            point,
            direction: *direction,
        }
    }
}
#[derive(Component)]
struct AdditionalFireShots {
    owner: Entity,
    weapon_index: usize,
    shots: std::ops::Range<u32>,
    delay: f32,
}

pub fn spawn(
    commands: &mut Commands,
    owner: Entity,
    game: &GameDefinition,
    weapon_index: usize,
    origin: Vec3,
    direction: Dir3,
) -> Option<Entity> {
    let weapon = &game.content.weapons[weapon_index];
    let flight = match (weapon.category, weapon.staff_tier()) {
        (DamageCategory::Wind, Some(1)) => {
            let (angle, damage) = if weapon.id.0.ends_with("_upgraded_zm") {
                (60_f32, 3300)
            } else {
                (45_f32, 2050)
            };
            Flight::WindCone {
                cosine: angle.to_radians().cos(),
                damage,
            }
        }
        (DamageCategory::Lightning, Some(tier @ 2..=3)) => Flight::LightningBall {
            range: if tier == 3 { 30.48 } else { 20.32 },
        },
        (DamageCategory::Fire, Some(tier @ 2..=3)) => {
            commands.spawn((
                SessionEntity,
                AdditionalFireShots {
                    owner,
                    weapon_index,
                    shots: 1..tier,
                    delay: FIRE_SHOT_INTERVAL,
                },
            ));
            Flight::Standard
        }
        _ => Flight::Standard,
    };
    spawn_one(
        commands,
        owner,
        game,
        weapon_index,
        origin,
        direction,
        flight,
    )
}

fn spawn_one(
    commands: &mut Commands,
    owner: Entity,
    game: &GameDefinition,
    weapon_index: usize,
    origin: Vec3,
    direction: Dir3,
    flight: Flight,
) -> Option<Entity> {
    let weapon = &game.content.weapons[weapon_index];
    let velocity = *direction * weapon.mechanics.projectile_speed
        + Vec3::Y * weapon.mechanics.projectile_up_speed;
    let pose = Transform::from_translation(origin)
        .with_rotation(Quat::from_rotation_arc(Vec3::X, *direction));
    let entity = commands.spawn_empty().id();
    let trail = weapon
        .mechanics
        .projectile_trail
        .as_deref()
        .map(|effect| crate::native_fx::follow(commands, effect, entity, pose));
    let loop_sound = weapon.mechanics.projectile_loop.as_ref().and_then(|alias| {
        let source = crate::audio::SoundSource::attached(entity);
        if alias == "wpn_waterstaff_impact" {
            crate::audio::emit(commands, alias.clone(), source);
            None
        } else {
            Some(crate::audio::emit_loop(commands, alias.clone(), source))
        }
    });
    commands.entity(entity).insert((
        WeaponProjectile {
            owner,
            weapon_index,
            flight,
            velocity,
            remaining: weapon.mechanics.projectile_lifetime,
            trail,
            loop_sound,
            traveled: 0.,
            detonate: false,
        },
        SessionEntity,
        pose,
        Name::new(format!("Projectile {}", weapon.id.0)),
    ));
    trail
}
#[derive(Message, Clone)]
pub struct ProjectileImpact {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub point: Vec3,
    pub direction: Dir3,
    pub normal: Vec3,
    pub target: Option<(Entity, crate::weapons::HitRegion)>,
}
pub struct ProjectilePlugin;
impl Plugin for ProjectilePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::StartingSession), prepare_models);
        app.add_systems(
            crate::session::SessionTeardown,
            crate::session::clear::<ProjectileImpact>,
        );
        app.add_message::<ProjectileImpact>().add_systems(
            FixedUpdate,
            (additional, launch, flight, remote_revive)
                .chain()
                .in_set(GameStep::Combat)
                .after(crate::gameplay::combat)
                .before(crate::equipment::resolve_blasts)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

#[derive(Resource)]
struct ProjectileModels(Vec<Option<Handle<WorldAsset>>>);

fn prepare_models(mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>) {
    // Flight can be shorter than a cold scene load. Retain the shared scene
    // handles across volleys, indexed by the same weapon slot as the shot.
    let scenes = game
        .content
        .weapons
        .iter()
        .map(|weapon| {
            weapon
                .effects
                .projectile_scene
                .clone()
                .map(|path| server.load(path))
        })
        .collect();
    commands.insert_resource(ProjectileModels(scenes));
}

fn additional(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut session: ResMut<crate::gameplay::Session>,
    mut sequences: Query<(Entity, &mut AdditionalFireShots)>,
    players: Query<
        (
            &crate::player::Player,
            &Transform,
            &crate::weapons::WeaponInventory,
            &crate::movement::MotionFeedback,
            &crate::life::Vitality,
            Option<&crate::crafting::BuildableInventory>,
        ),
        (
            Without<crate::actions::HandReservation>,
            Without<crate::robots::StompReaction>,
            Without<crate::robots::RobotTransit>,
            Without<crate::tank::TankRescue>,
        ),
    >,
    mut shot_effects: MessageWriter<crate::native_fx::shooting::Shot>,
) {
    for (entity, mut sequence) in &mut sequences {
        let Ok((player, pose, inventory, feedback, health, buildables)) =
            players.get(sequence.owner)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        let Some(held) = inventory.active().filter(|w| {
            w.definition.0 == "weapon.staff_fire_upgraded_zm"
                && health.state() == crate::life::LifeState::Standing
                && !buildables.is_some_and(|e| e.shield_held)
        }) else {
            commands.entity(entity).despawn();
            continue;
        };
        sequence.delay -= time.delta_secs();
        if sequence.delay > 0. {
            continue;
        }
        let weapon = &game.content.weapons[sequence.weapon_index];
        let index = sequence.shots.next().expect("pending fire shot");
        let yaw = (session.random() as f32 / u32::MAX as f32 * 30. - 15.).to_radians();
        let rotation = Quat::from_rotation_y(yaw)
            * feedback.aim_rotation(player)
            * Quat::from_rotation_x((-5. * index as f32).to_radians());
        let origin = player.eye(pose);
        crate::audio::binding(
            &mut commands,
            &game,
            &format!("{}.shot", weapon.id.0),
            crate::audio::SoundSource::Entity {
                entity: sequence.owner,
                offset: origin - pose.translation,
            },
        );
        let trail = spawn_one(
            &mut commands,
            sequence.owner,
            &game,
            sequence.weapon_index,
            origin,
            Dir3::new(rotation * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z),
            Flight::Standard,
        );
        shot_effects.write(crate::native_fx::shooting::Shot {
            owner: sequence.owner,
            weapon: weapon.id.clone(),
            view_weapon: held.definition.clone(),
            left: false,
            origin,
            end: None,
            trail,
            muzzle: true,
            eject: true,
            last: false,
        });
        sequence.delay += FIRE_SHOT_INTERVAL;
        if sequence.shots.is_empty() {
            commands.entity(entity).despawn();
        }
    }
}

fn launch(
    mut commands: Commands,
    game: Res<GameDefinition>,
    models: Res<ProjectileModels>,
    added: Query<(Entity, &WeaponProjectile, &Transform), Added<WeaponProjectile>>,
    targets: crate::hit_regions::RayTargets,
    zombies: Query<(), With<crate::enemies::Zombie>>,
    query: SpatialQuery,
    environmental: crate::environment::support::ShootableTargets,
    mut environment_hits: MessageWriter<crate::environment::support::EnvironmentalHit>,
    mut damage: ResMut<crate::damage::DamageQueue>,
    mut cone: Local<Vec<(Entity, Dir3, f32)>>,
) {
    for (entity, projectile, pose) in &added {
        if let Some(scene) = &models.0[projectile.weapon_index] {
            commands
                .entity(entity)
                .insert((WorldAssetRoot(scene.clone()), Visibility::Inherited));
        }
        if matches!(projectile.flight, Flight::Standard) {
            continue;
        }
        let weapon = &game.content.weapons[projectile.weapon_index];
        let direction = Dir3::new(projectile.velocity).unwrap_or(Dir3::NEG_Z);
        if let Flight::WindCone {
            cosine,
            damage: amount,
        } = projectile.flight
        {
            // Puzzle brushes use projectile range even beyond the damage cone.
            if let Some((target, distance)) = crate::environment::support::cast(
                &environmental,
                &query,
                projectile.owner,
                pose.translation,
                direction,
                weapon.mechanics.projectile_speed * weapon.mechanics.projectile_lifetime,
            ) {
                environment_hits.write(projectile.environment_hit(
                    weapon,
                    target,
                    pose.translation + *direction * distance,
                    direction,
                ));
            }
            cone.clear();
            cone.extend(targets.iter().filter_map(|(target, health, actor, _)| {
                if !zombies.contains(target) || health.state() != crate::life::LifeState::ActorAlive
                {
                    return None;
                }
                let delta = actor.translation - pose.translation;
                let (ray, distance) = Dir3::new_and_length(delta).ok()?;
                (distance <= 10.16 && ray.dot(*direction) >= cosine)
                    .then_some((target, ray, distance))
            }));
            cone.sort_unstable_by(|a, b| {
                a.2.total_cmp(&b.2)
                    .then_with(|| a.0.to_bits().cmp(&b.0.to_bits()))
            });
            let mut hits = 0;
            for &(target, ray, distance) in cone.iter() {
                if query
                    .cast_ray_predicate(
                        pose.translation,
                        ray,
                        distance,
                        true,
                        &crate::environment::solids([]),
                        &|other| other != projectile.owner && !targets.contains(other),
                    )
                    .is_some()
                {
                    continue;
                }
                damage.0.push(crate::damage::Impact {
                    point: None,
                    attacker: projectile.owner,
                    target,
                    source: crate::damage::ImpactSource::Weapon(weapon.id.clone()),
                    category: weapon.category,
                    region: crate::weapons::HitRegion::Torso,
                    amount,
                });
                hits += 1;
                if hits == 12 {
                    break;
                }
            }
        }
        if let Flight::LightningBall { range } = projectile.flight {
            let distance = query
                .cast_ray_predicate(
                    pose.translation,
                    direction,
                    range,
                    true,
                    &crate::environment::solids([entity, projectile.owner]),
                    &|other| !targets.contains(other),
                )
                .map_or(range, |hit| (hit.distance - PROJECTILE_RADIUS).max(0.));
            crate::staff_fields::traveling(
                &mut commands,
                projectile.owner,
                weapon,
                pose.translation,
                direction,
                pose.translation + *direction * distance,
            );
        }
    }
}

pub(crate) fn flight(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    (game, effects): (Res<GameDefinition>, Res<crate::native_fx::Catalog>),
    session: Res<crate::session::SessionId>,
    mut projectiles: Query<
        (Entity, &mut WeaponProjectile, &mut Transform),
        (
            Without<crate::life::Vitality>,
            Without<crate::environment::support::DamageTriggerState>,
        ),
    >,
    targets: crate::hit_regions::RayTargets,
    (query, surfaces, armor, platforms): (
        SpatialQuery,
        Query<&crate::movement::physics::SurfaceFlags>,
        Query<&crate::combat_effects::Armor>,
        crate::native_fx::shooting::ShotPlatforms,
    ),
    mut damage: ResMut<crate::damage::DamageQueue>,
    mut blasts: ResMut<crate::equipment::BlastQueue>,
    (environmental, trigger_targets): (
        crate::environment::support::ShootableTargets,
        crate::environment::support::DamageTriggerTargets,
    ),
    mut environment_hits: MessageWriter<crate::environment::support::EnvironmentalHit>,
    mut impacts: MessageWriter<ProjectileImpact>,
    mut shape: Local<Option<Collider>>,
    lava: Query<&crate::maps::Lava>,
    mut equipment: ResMut<crate::equipment::EquipmentEvidence>,
) {
    for (entity, mut projectile, mut pose) in &mut projectiles {
        let weapon = &game.content.weapons[projectile.weapon_index];
        let dt = time.delta_secs().min(projectile.remaining.max(0.));
        projectile.remaining -= time.delta_secs();
        if matches!(projectile.flight, Flight::Dud) {
            if projectile.remaining <= 0. {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let direction = Dir3::new(projectile.velocity).unwrap_or(Dir3::NEG_Z);
        pose.rotation = Quat::from_rotation_arc(Vec3::X, *direction);
        let gravity_step = if weapon.mechanics.projectile_bounce
            || weapon.mechanics.weapon_class.as_deref() == Some("grenade")
        {
            game.tuning.gravity * dt
        } else {
            0.
        };
        let delta = (projectile.velocity - Vec3::Y * gravity_step * 0.5) * dt;
        projectile.velocity.y -= gravity_step;
        let distance = delta.length();
        let direction = Dir3::new(delta).unwrap_or(direction);
        // A bounce schedules detonation at the contact point on this tick.
        // The reflected velocity orients the explosion but adds no flight segment.
        let (actor, solid, environment) = if projectile.detonate {
            (None, None, None)
        } else {
            let actor = crate::hit_regions::cast(
                &targets,
                &query,
                projectile.owner,
                pose.translation,
                direction,
                distance,
            );
            let solid = query.cast_shape_predicate(
                shape.get_or_insert_with(|| Collider::sphere(PROJECTILE_RADIUS)),
                pose.translation,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig::from_max_distance(distance),
                &crate::environment::solids([]),
                &|candidate| candidate != projectile.owner && !targets.contains(candidate),
            );
            let environment = crate::environment::support::cast(
                &environmental,
                &query,
                projectile.owner,
                pose.translation,
                direction,
                distance,
            );
            (actor, solid, environment)
        };
        let solid_distance = solid.map_or(f32::INFINITY, |hit| hit.distance);
        let actor_distance = actor.map_or(f32::INFINITY, |hit| hit.hit.distance);
        let environment_distance = environment.map_or(f32::INFINITY, |(_, distance)| distance);
        let impact_distance = solid_distance.min(actor_distance).min(environment_distance);
        if weapon.mechanics.weapon_class.as_deref() == Some("grenade")
            && let Ok(lava) = lava.single()
        {
            let elapsed = weapon.mechanics.projectile_lifetime - projectile.remaining;
            let sample = (elapsed * 4.).floor() != ((elapsed - dt) * 4.).floor();
            let contact = pose.translation + *direction * distance.min(impact_distance);
            if (impact_distance.is_finite() || sample) && lava.lava_at(contact) {
                pose.translation = contact;
                if let Some(trail) = projectile.trail.take() {
                    crate::native_fx::finish_trail(&mut commands, trail, *pose);
                }
                if let Some(sound) = projectile.loop_sound.take() {
                    crate::audio::fade_out(&mut commands, sound, 0.05);
                }
                projectile.flight = Flight::Dud;
                projectile.remaining = 3.;
                equipment.duds += 1;
                continue;
            }
        }
        let wind_blast = matches!(projectile.flight, Flight::WindCone { .. });
        if !wind_blast && !projectile.detonate {
            crate::environment::support::trace_damage(
                &trigger_targets,
                (game.map == crate::maps::MapId::Origins).then_some(&query),
                &mut environment_hits,
                projectile.owner,
                &weapon.id,
                weapon.category,
                crate::environment::support::weapon_damage_mod(Some(weapon), false),
                weapon.damage,
                pose.translation,
                direction,
                distance.min(impact_distance),
            );
        }
        if !projectile.detonate && !impact_distance.is_finite() && projectile.remaining > 0. {
            pose.translation += delta;
            projectile.traveled += distance;
            continue;
        }
        if !projectile.detonate
            && weapon.mechanics.projectile_bounce
            && solid_distance <= actor_distance
            && solid_distance <= environment_distance
            && let Some(hit) = solid
        {
            let normal = hit.normal1;
            pose.translation += *direction * hit.distance + normal * (PROJECTILE_RADIUS + 0.003);
            projectile.velocity =
                (projectile.velocity - 2. * projectile.velocity.dot(normal) * normal) * 0.5;
            projectile.detonate = true;
            continue;
        }
        let center = if projectile.detonate {
            pose.translation
        } else if !impact_distance.is_finite() {
            if !weapon.mechanics.projectile_bounce
                && !matches!(weapon.category, DamageCategory::Ice)
            {
                commands.entity(entity).despawn();
                continue;
            }
            pose.translation + delta
        } else {
            pose.translation + *direction * impact_distance
        };
        if let Some(trail) = projectile.trail {
            crate::native_fx::finish_trail(&mut commands, trail, pose.with_translation(center));
        }
        if wind_blast {
            crate::actions::Rumble::explosion(
                &mut commands,
                center,
                weapon.mechanics.view_motion.explosion_shake,
            );
            let normal = solid
                .filter(|hit| hit.distance == impact_distance)
                .map_or(-*direction, |hit| hit.normal1);
            if let Some(effect) = &weapon.mechanics.projectile_effect {
                crate::native_fx::emit(
                    &mut commands,
                    effect,
                    effects.explosion_pose(center, normal),
                );
            }
            projectile_sound(&mut commands, &game, weapon, center);
            commands.entity(entity).despawn();
            continue;
        }
        let actor_impact = actor.is_some()
            && actor_distance <= solid_distance
            && actor_distance <= environment_distance;
        if actor_impact && matches!(weapon.category, DamageCategory::Ice) {
            crate::audio::emit(
                &mut commands,
                "wpn_waterstaff_impact_zombie",
                crate::audio::SoundSource::World(center),
            );
        }
        let normal = if actor_impact {
            -*direction
        } else {
            solid.map_or(-*direction, |hit| hit.normal1)
        };
        let target = if actor_impact {
            actor.map(|hit| (hit.target, hit.hit.region))
        } else if environment_distance <= solid_distance {
            environment.map(|(entity, _)| (entity, crate::weapons::HitRegion::None))
        } else {
            solid.map(|hit| (hit.entity, crate::weapons::HitRegion::None))
        };
        impacts.write(ProjectileImpact {
            owner: projectile.owner,
            weapon: weapon.id.clone(),
            point: center,
            direction,
            normal,
            target,
        });
        let surface = if actor_impact {
            if actor.is_some_and(|hit| {
                armor
                    .get(hit.target)
                    .is_ok_and(|armor| !hit.hit.region.head() || !armor.broken)
            }) {
                13
            } else {
                7
            }
        } else {
            solid
                .and_then(|hit| surfaces.get(hit.entity).ok())
                .map_or(0, |flags| ((flags.0 >> 20) & 0x3f) as u8)
        };
        let flesh = weapon
            .effects
            .projectile_flesh
            .as_deref()
            .filter(|_| surface == 7);
        let emitters = effects.emit_explosion(
            &mut commands,
            weapon.mechanics.impact_type,
            surface,
            flesh.or(weapon.mechanics.projectile_effect.as_deref()),
            center,
            normal,
        );
        if let Some(frame) =
            target.and_then(|(target, _)| platforms.shared(projectile.owner, target))
        {
            for emitter in emitters.into_iter().flatten().chain(projectile.trail) {
                commands.entity(emitter).try_insert(frame);
            }
        }
        let charged = matches!(weapon.staff_tier(), Some(2 | 3));
        let whirlwind = charged && weapon.category == DamageCategory::Wind;
        if environment_distance <= solid_distance && environment_distance <= actor_distance {
            if let Some((target, _)) = environment {
                environment_hits
                    .write(projectile.environment_hit(weapon, target, center, direction));
            }
        } else if actor_distance <= solid_distance
            && !whirlwind
            && matches!(projectile.flight, Flight::Standard)
            && let Some(hit) = actor
        {
            if !matches!(weapon.category, DamageCategory::Fire)
                || weapon.mechanics.explosion_radius <= 0.
            {
                damage.0.push(crate::damage::Impact {
                    point: Some(hit.hit.point),
                    attacker: projectile.owner,
                    target: hit.target,
                    source: crate::damage::ImpactSource::Projectile(weapon.id.clone()),
                    category: weapon.category,
                    region: hit.hit.region,
                    amount: crate::weapons::damage_at(
                        weapon,
                        projectile.traveled + impact_distance,
                        hit.hit.region,
                    ),
                });
            }
        }
        if whirlwind || matches!(projectile.flight, Flight::LightningBall { .. }) {
            crate::actions::Rumble::explosion(
                &mut commands,
                center,
                weapon.mechanics.view_motion.explosion_shake,
            );
            projectile_sound(&mut commands, &game, weapon, center);
        } else if weapon.mechanics.explosion_radius > 0. {
            blasts.0.push(crate::equipment::BlastRequest {
                session: *session,
                owner: projectile.owner,
                definition: weapon.id.clone(),
                center: center - *direction * 0.003,
                radius: weapon.mechanics.explosion_radius,
                inner_radius: 0.,
                inner_damage: weapon.mechanics.explosion_damage[0],
                outer_damage: weapon.mechanics.explosion_damage[1],
                direction: None,
                category: Some(weapon.category),
                player_damage: Some(weapon.mechanics.player_damage),
                source: None,
            });
        } else {
            projectile_sound(&mut commands, &game, weapon, center);
        }
        if charged && !matches!(projectile.flight, Flight::LightningBall { .. }) {
            let field_origin = if projectile.detonate || !impact_distance.is_finite() {
                center
            } else if solid_distance == impact_distance {
                center + normal * PROJECTILE_RADIUS
            } else {
                center - *direction * PROJECTILE_RADIUS.min(impact_distance)
            };
            crate::staff_fields::spawn(&mut commands, projectile.owner, weapon, field_origin);
        }
        commands.entity(entity).despawn();
    }
}

fn projectile_sound(
    commands: &mut Commands,
    game: &GameDefinition,
    weapon: &WeaponDefinition,
    point: Vec3,
) {
    crate::audio::binding(
        commands,
        game,
        &format!("{}.explode", weapon.id.0),
        crate::audio::SoundSource::World(point),
    );
}

fn remote_revive(
    mut commands: Commands,
    mut impacts: MessageReader<ProjectileImpact>,
    players: Query<(Entity, &Transform, &crate::life::Vitality), With<crate::player::Player>>,
    mut revive: MessageWriter<crate::solo_revive::RemoteRevive>,
) {
    for impact in impacts
        .read()
        .filter(|i| i.weapon.0 == "weapon.staff_revive_zm")
    {
        let eligible = players
            .iter()
            .filter(|(entity, pose, health)| {
                *entity != impact.owner
                    && health.state() == crate::life::LifeState::Downed
                    && pose.translation.distance_squared(impact.point) < 0.8128_f32.powi(2)
            })
            .map(|(entity, _, _)| entity)
            .max_by_key(|e| e.to_bits());
        if let Some(player) = eligible {
            revive.write(crate::solo_revive::RemoteRevive {
                player,
                reviver: impact.owner,
                method: crate::solo_revive::ReviveMethod::Staff,
            });
            crate::audio::emit(
                &mut commands,
                "wpn_revivestaff_revive_plr",
                crate::audio::SoundSource::attached(player),
            );
        }
    }
}

#[test]
fn a_bounced_launcher_round_explodes_without_a_second_direct_hit_trace() {
    use bevy::ecs::system::RunSystemOnce;
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }

    let root = std::path::Path::new("gameplay/origins");
    let mut game: GameDefinition = crate::origins::read(&root.join("game.json"));
    let Catalog { weapons } = crate::origins::read(&root.join("weapons.json"));
    game.content.weapons = weapons;
    let weapon_index = game
        .content
        .weapons
        .iter()
        .position(|w| w.id.0 == "weapon.m32_zm")
        .unwrap();
    let speed = game.content.weapons[weapon_index]
        .mechanics
        .projectile_speed;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::new(PostUpdate),
    ))
    .insert_resource(game)
    .insert_resource(crate::origins::read::<crate::native_fx::Catalog>(
        &root.join("fx_catalog.json"),
    ))
    .init_resource::<crate::session::SessionId>()
    .init_resource::<crate::damage::DamageQueue>()
    .init_resource::<crate::equipment::BlastQueue>()
    .init_resource::<crate::equipment::EquipmentEvidence>()
    .add_message::<crate::environment::support::EnvironmentalHit>()
    .add_message::<ProjectileImpact>();
    app.finish();
    let world = app.world_mut();
    world
        .resource_mut::<Time<Fixed>>()
        .advance_by(std::time::Duration::from_secs_f32(1. / 60.));
    let owner = world.spawn_empty().id();
    world.spawn((
        crate::life::Vitality::ordinary_actor(300, 300).unwrap(),
        crate::hit_regions::Hitboxes::humanoid(1.7, 0.2),
        Transform::from_xyz(0.6, 0., 0.),
    ));
    for detonate in [true, false] {
        world.spawn((
            WeaponProjectile {
                owner,
                weapon_index,
                flight: Flight::Standard,
                velocity: Vec3::X * speed * 0.5,
                remaining: 1.,
                trail: None,
                loop_sound: None,
                traveled: 5.,
                detonate,
            },
            Transform::default(),
        ));
        world.run_system_once(flight).unwrap();
        assert_eq!(
            world.resource::<crate::damage::DamageQueue>().0.len(),
            usize::from(!detonate)
        );
        let blast = world
            .resource_mut::<crate::equipment::BlastQueue>()
            .0
            .pop()
            .unwrap();
        assert_eq!(blast.center.length() < 0.01, detonate);
    }
}
