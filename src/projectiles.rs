use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, SessionEntity},
    origins::content::{WeaponDefinition, WeaponId},
};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Component)]
pub struct WeaponProjectile {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub velocity: Vec3,
    pub remaining: f32,
    pub radius: f32,
    trail: Option<Entity>,
    traveled: f32,
    initialized: bool,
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
            weapon: self.weapon.clone(),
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
    weapon: WeaponId,
    remaining: u32,
    delay: f32,
}
pub fn spawn(
    commands: &mut Commands,
    owner: Entity,
    weapon: &WeaponDefinition,
    origin: Vec3,
    direction: Dir3,
) {
    spawn_one(commands, owner, weapon, origin, direction);
    if weapon.id.0.contains("staff_fire_upgraded2") || weapon.id.0.contains("staff_fire_upgraded3")
    {
        commands.spawn((
            SessionEntity,
            AdditionalFireShots {
                owner,
                weapon: weapon.id.clone(),
                remaining: if weapon.id.0.contains("upgraded3") {
                    2
                } else {
                    1
                },
                delay: 0.35,
            },
        ));
    }
}
fn spawn_one(
    commands: &mut Commands,
    owner: Entity,
    weapon: &WeaponDefinition,
    origin: Vec3,
    direction: Dir3,
) {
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
    commands.entity(entity).insert((
        WeaponProjectile {
            owner,
            weapon: weapon.id.clone(),
            velocity,
            remaining: weapon.mechanics.projectile_lifetime,
            radius: 0.0254,
            trail,
            traveled: 0.,
            initialized: false,
            detonate: false,
        },
        SessionEntity,
        pose,
        Name::new(format!("Projectile {}", weapon.id.0)),
    ));
    if let Some(alias) = &weapon.mechanics.projectile_loop {
        let source = crate::audio::SoundSource::attached(entity);
        if alias == "wpn_waterstaff_impact" {
            crate::audio::emit(commands, alias.clone(), source);
        } else {
            crate::audio::emit_loop(commands, alias.clone(), source);
        }
    }
}
#[derive(Message, Clone)]
pub struct ProjectileImpact {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub point: Vec3,
}
pub struct ProjectilePlugin;
impl Plugin for ProjectilePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ProjectileImpact>().add_systems(
            FixedUpdate,
            (additional, flight, remote_revive)
                .chain()
                .in_set(GameStep::Combat)
                .after(crate::gameplay::combat)
                .before(crate::equipment::resolve_blasts)
                .run_if(in_state(GameState::Playing)),
        );
    }
}
fn additional(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut session: ResMut<crate::gameplay::Session>,
    mut sequences: Query<(Entity, &mut AdditionalFireShots)>,
    players: Query<(
        &crate::player::Player,
        &Transform,
        &crate::weapons::WeaponInventory,
        &crate::movement::MotionFeedback,
        &crate::life::Vitality,
        Has<crate::actions::HandReservation>,
        Option<&crate::crafting::BuildableInventory>,
        Has<crate::robots::StompReaction>,
        Has<crate::robots::RobotTransit>,
        Has<crate::tank::TankRescue>,
    )>,
    mut shot_effects: MessageWriter<crate::native_fx::shooting::Shot>,
) {
    for (entity, mut sequence) in &mut sequences {
        let Ok((
            player,
            pose,
            inventory,
            feedback,
            health,
            reserved,
            buildables,
            stomp,
            robot_transit,
            tank_rescue,
        )) = players.get(sequence.owner)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        if health.state() != crate::life::LifeState::Standing
            || reserved
            || buildables.is_some_and(|e| e.shield_held)
            || stomp
            || robot_transit
            || tank_rescue
            || !inventory
                .active()
                .is_some_and(|w| w.definition.0 == "weapon.staff_fire_upgraded_zm")
        {
            commands.entity(entity).despawn();
            continue;
        }
        sequence.delay -= time.delta_secs();
        if sequence.delay > 0. {
            continue;
        }
        if let Some(weapon) = game
            .content
            .weapons
            .iter()
            .find(|w| w.id == sequence.weapon)
        {
            let count = if weapon.id.0.ends_with("upgraded3_zm") { 3 } else { 2 };
            let index = count - sequence.remaining;
            let yaw = (session.random() as f32 / u32::MAX as f32 * 30. - 15.).to_radians();
            let rotation = Quat::from_rotation_y(yaw)
                * feedback.view_rotation(player, inventory.recoil)
                * Quat::from_rotation_x((-5. * index as f32).to_radians());
            let origin = pose.translation + Vec3::Y * (player.eye_height - player.height * 0.5)
                + feedback.view_bob(player.yaw, 1.);
            crate::audio::binding(
                &mut commands,
                &game,
                &format!("{}.shot", sequence.weapon.0),
                crate::audio::SoundSource::Entity {
                    entity: sequence.owner,
                    offset: origin - pose.translation,
                },
            );
            shot_effects.write(crate::native_fx::shooting::Shot {
                owner: sequence.owner,
                weapon: sequence.weapon.clone(),
                view_weapon: inventory
                    .active()
                    .expect("active staff sequence")
                    .definition
                    .clone(),
                left: false,
                origin,
                end: None,
                muzzle: true,
                eject: true,
                last: false,
            });
            spawn_one(
                &mut commands,
                sequence.owner,
                weapon,
                origin,
                Dir3::new(rotation * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z),
            );
        }
        sequence.remaining -= 1;
        sequence.delay += 0.35;
        if sequence.remaining == 0 {
            commands.entity(entity).despawn();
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
    zombies: Query<(), With<crate::enemies::Zombie>>,
    (query, surfaces, armor): (
        SpatialQuery,
        Query<&crate::movement::physics::SurfaceFlags>,
        Query<&crate::combat_effects::Armor>,
    ),
    mut damage: ResMut<crate::damage::DamageQueue>,
    mut blasts: ResMut<crate::equipment::BlastQueue>,
    (environmental, trigger_targets): (
        crate::environment::support::ShootableTargets,
        crate::environment::support::DamageTriggerTargets,
    ),
    mut environment_hits: MessageWriter<crate::environment::support::EnvironmentalHit>,
    mut impacts: MessageWriter<ProjectileImpact>,
) {
    for (entity, mut projectile, mut pose) in &mut projectiles {
        let Some(weapon) = game
            .content
            .weapons
            .iter()
            .find(|weapon| weapon.id == projectile.weapon)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        let dt = time.delta_secs().min(projectile.remaining.max(0.));
        projectile.remaining -= time.delta_secs();
        let direction = Dir3::new(projectile.velocity).unwrap_or(Dir3::NEG_Z);
        pose.rotation = Quat::from_rotation_arc(Vec3::X, *direction);
        let wind_blast = matches!(
            weapon.id.0.as_str(),
            "weapon.staff_air_zm" | "weapon.staff_air_upgraded_zm"
        );
        let lightning_range = match weapon.id.0.as_str() {
            "weapon.staff_lightning_upgraded2_zm" => Some(20.32),
            "weapon.staff_lightning_upgraded3_zm" => Some(30.48),
            _ => None,
        };
        if !projectile.initialized {
            projectile.initialized = true;
            if wind_blast {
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
                let cosine = if weapon.id.0.contains("upgraded") {
                    60_f32
                } else {
                    45_f32
                }
                .to_radians()
                .cos();
                let mut cone: Vec<_> = targets
                    .iter()
                    .filter(|(target, health, _, _)| {
                        zombies.contains(*target)
                            && health.state() == crate::life::LifeState::ActorAlive
                    })
                    .filter_map(|(target, _, actor, _)| {
                        let delta = actor.translation - pose.translation;
                        let distance = delta.length();
                        let ray = Dir3::new(delta).ok()?;
                        (distance <= 10.16 && ray.dot(*direction) >= cosine)
                            .then_some((target, ray, distance))
                    })
                    .collect();
                cone.sort_unstable_by(|a, b| {
                    a.2.total_cmp(&b.2)
                        .then_with(|| a.0.to_bits().cmp(&b.0.to_bits()))
                });
                let mut hits = 0;
                for (target, ray, distance) in cone {
                    if query.cast_ray_predicate(
                        pose.translation,
                        ray,
                        distance,
                        true,
                        &crate::environment::solids([]),
                        &|other| other != projectile.owner && !targets.contains(other),
                    ).is_some() {
                        continue;
                    }
                    damage.0.push(crate::damage::Impact {
                        point: None,
                        attacker: projectile.owner,
                        target,
                        source: crate::damage::ImpactSource::Weapon(projectile.weapon.clone()),
                        category: weapon.category,
                        region: crate::weapons::HitRegion::Torso,
                        amount: if weapon.id.0.contains("upgraded") {
                            3300
                        } else {
                            2050
                        },
                    });
                    hits += 1;
                    if hits == 12 {
                        break;
                    }
                }
            }
            if let Some(range) = lightning_range {
                let distance = query
                    .cast_ray_predicate(
                        pose.translation,
                        direction,
                        range,
                        true,
                        &crate::environment::solids([entity, projectile.owner]),
                        &|other| !targets.contains(other),
                    )
                    .map_or(range, |hit| (hit.distance - projectile.radius).max(0.));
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
        let actor = crate::hit_regions::cast(
            &targets,
            &query,
            projectile.owner,
            pose.translation,
            direction,
            distance,
        );
        let solid = query.cast_shape_predicate(
            &Collider::sphere(projectile.radius),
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
        let solid_distance = solid.map_or(f32::INFINITY, |hit| hit.distance);
        let actor_distance = actor.map_or(f32::INFINITY, |hit| hit.hit.distance);
        let environment_distance = environment.map_or(f32::INFINITY, |(_, distance)| distance);
        let impact_distance = solid_distance.min(actor_distance).min(environment_distance);
        if wind_blast {
            if impact_distance.is_finite() {
                let point = pose.translation + *direction * impact_distance;
                crate::audio::binding(
                    &mut commands,
                    &game,
                    &format!("{}.explode", weapon.id.0),
                    crate::audio::SoundSource::World(point),
                );
                let normal = solid
                    .filter(|hit| hit.distance == impact_distance)
                    .map_or(-*direction, |hit| hit.normal1);
                if let Some(effect) = &weapon.mechanics.projectile_effect {
                    crate::native_fx::emit(
                        &mut commands,
                        effect,
                        effects.explosion_pose(point, normal),
                    );
                }
            } else if projectile.remaining > 0. {
                pose.translation += delta;
                continue;
            }
            commands.entity(entity).despawn();
            continue;
        }
        crate::environment::support::trace_damage(
            &trigger_targets,
            &query,
            &mut environment_hits,
            projectile.owner,
            &projectile.weapon,
            weapon.category,
            crate::environment::support::weapon_damage_mod(Some(weapon), false),
            weapon.damage,
            pose.translation,
            direction,
            distance.min(impact_distance),
        );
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
            pose.translation += *direction * hit.distance + normal * (projectile.radius + 0.003);
            projectile.velocity =
                (projectile.velocity - 2. * projectile.velocity.dot(normal) * normal) * 0.5;
            projectile.detonate = true;
            continue;
        }
        let center = if projectile.detonate {
            pose.translation
        } else if !impact_distance.is_finite() {
            if !weapon.mechanics.projectile_bounce
                && !matches!(weapon.category, crate::origins::DamageCategory::Ice)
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
        impacts.write(ProjectileImpact {
            owner: projectile.owner,
            weapon: projectile.weapon.clone(),
            point: center,
        });
        let actor_impact = actor.is_some()
            && actor_distance <= solid_distance
            && actor_distance <= environment_distance;
        let normal = if actor_impact {
            -*direction
        } else {
            solid.map_or(-*direction, |hit| hit.normal1)
        };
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
        if let Some(effect) = effects.impact(weapon.mechanics.impact_type, surface, 0) {
            crate::native_fx::emit(
                &mut commands,
                effect,
                effects.explosion_pose(center, normal),
            );
        }
        if let Some(effect) = &weapon.mechanics.projectile_effect {
            crate::native_fx::emit(
                &mut commands,
                effect.clone(),
                effects.explosion_pose(center, normal),
            );
        }
        if environment_distance <= solid_distance && environment_distance <= actor_distance {
            if let Some((target, _)) = environment {
                environment_hits.write(projectile.environment_hit(weapon, target, center, direction));
            }
        } else if actor_distance <= solid_distance
            && lightning_range.is_none()
            && let Some(hit) = actor
        {
            if !matches!(weapon.category, crate::origins::DamageCategory::Fire)
                || weapon.mechanics.explosion_radius <= 0.
            {
                damage.0.push(crate::damage::Impact {
                    point: Some(hit.hit.point),
                    attacker: projectile.owner,
                    target: hit.target,
                    source: crate::damage::ImpactSource::Projectile(projectile.weapon.clone()),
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
        if lightning_range.is_some() {
            crate::audio::binding(
                &mut commands,
                &game,
                &format!("{}.explode", projectile.weapon.0),
                crate::audio::SoundSource::World(center),
            );
        } else if weapon.mechanics.explosion_radius > 0. {
            blasts.0.push(crate::equipment::BlastRequest {
                session: *session,
                owner: projectile.owner,
                definition: projectile.weapon.clone(),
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
            crate::audio::binding(
                &mut commands,
                &game,
                &format!("{}.impact", projectile.weapon.0),
                crate::audio::SoundSource::World(center),
            );
        }
        crate::staff_fields::spawn(&mut commands, projectile.owner, weapon, center);
        commands.entity(entity).despawn();
    }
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
        let mut eligible: Vec<_> = players
            .iter()
            .filter(|(entity, pose, health)| {
                *entity != impact.owner
                    && health.state() == crate::life::LifeState::Downed
                    && pose.translation.distance_squared(impact.point) < 0.8128_f32.powi(2)
            })
            .map(|(entity, _, _)| entity)
            .collect();
        eligible.sort_by_key(|e| e.to_bits());
        if let Some(player) = eligible.last().copied() {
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
