use crate::{
    GameState,
    assets::GameDefinition,
    audio::{self, SoundSource},
    damage::{DamageQueue, Impact, ImpactSource},
    gameplay::{GameStep, SessionEntity},
    life::{LifeState, Vitality},
    origins::{DamageCategory, WeaponDefinition, WeaponId},
    weapons::HitRegion,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct WindPull {
    pub field: Entity,
    pub fast: bool,
}

impl WindPull {
    pub fn clip(self, seed: u32) -> &'static str {
        let clips: &[&str] = if self.fast {
            &[
                "ai_zombie_airstaff_death_vacuumed_midair_a",
                "ai_zombie_airstaff_death_vacuumed_midair_b",
                "ai_zombie_airstaff_death_vacuumed_midair_c",
                "ai_zombie_airstaff_death_vacuumed_midair_d",
            ]
        } else {
            &[
                "ai_zombie_airstaff_death_vacuumed_a",
                "ai_zombie_airstaff_death_vacuumed_b",
                "ai_zombie_airstaff_death_vacuumed_c",
            ]
        };
        clips[seed as usize % clips.len()]
    }
}

#[derive(Component)]
pub(crate) struct VortexVictim(pub Entity);

#[derive(Component)]
pub struct ElementalField {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub category: DamageCategory,
    pub remaining: f32,
    pub radius: f32,
    pulse: f32,
    delay: Option<f32>,
    tier: u32,
    endpoint: Option<Vec3>,
    speed: f32,
    targets: BTreeMap<Entity, FieldTarget>,
    capture_tick: f32,
}
struct FieldTarget {
    remaining: f32,
    phase: u8,
}
#[derive(Resource, Default)]
struct ActiveFields(BTreeMap<u8, Entity>);
pub struct StaffFieldsPlugin;
impl Plugin for StaffFieldsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveFields>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                |mut fields: ResMut<ActiveFields>| fields.0.clear(),
            )
            .add_systems(
                FixedUpdate,
                tick.in_set(GameStep::Combat)
                    .before(crate::gameplay::combat)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                PhysicsSchedule,
                lift.after(PhysicsStepSystems::First)
                    .before(PhysicsStepSystems::BroadPhase)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
pub fn spawn(commands: &mut Commands, owner: Entity, weapon: &WeaponDefinition, center: Vec3) {
    create(commands, owner, weapon, center, None);
}
pub fn traveling(
    commands: &mut Commands,
    owner: Entity,
    weapon: &WeaponDefinition,
    origin: Vec3,
    direction: Dir3,
    endpoint: Vec3,
) {
    if matches!(weapon.category, DamageCategory::Lightning)
        && (weapon.id.0.contains("upgraded2") || weapon.id.0.contains("upgraded3"))
    {
        create(
            commands,
            owner,
            weapon,
            origin + *direction * origin.distance(endpoint).min(2.54),
            Some(endpoint),
        );
    }
}
fn create(
    commands: &mut Commands,
    owner: Entity,
    weapon: &WeaponDefinition,
    center: Vec3,
    endpoint: Option<Vec3>,
) {
    let id = &weapon.id.0;
    let tier = if id.contains("_upgraded3_zm") {
        3
    } else if id.contains("_upgraded2_zm") {
        2
    } else {
        return;
    };
    if !id.starts_with("weapon.staff_") {
        return;
    }
    if matches!(weapon.category, DamageCategory::Lightning) && endpoint.is_none() {
        return;
    }
    let (remaining, radius, delay, key) = match weapon.category {
        DamageCategory::Fire => (5., if tier == 3 { 2.54 } else { 2.032 }, 0., None),
        DamageCategory::Ice => (if tier == 3 { 9. } else { 6. }, 4.445, 1., Some(1)),
        DamageCategory::Wind => (tier as f32 * 3.5, 6.35, 0.5, Some(2)),
        DamageCategory::Lightning => (8., if tier == 3 { 6.35 } else { 3.81 }, 0., Some(3)),
        _ => return,
    };
    let field = ElementalField {
        owner,
        weapon: weapon.id.clone(),
        category: weapon.category,
        remaining,
        radius,
        pulse: if matches!(weapon.category, DamageCategory::Fire) {
            0.2
        } else {
            0.
        },
        delay: Some(delay),
        tier,
        endpoint,
        speed: if tier == 3 { 30.48 / 8. } else { 20.32 / 8. },
        targets: BTreeMap::new(),
        capture_tick: 0.,
    };
    commands.queue(move |world: &mut World| {
        if let Some(key) = key
            && let Some(previous) = world.resource_mut::<ActiveFields>().0.remove(&key)
        {
            let _ = world.despawn(previous);
        }
        let entity = world
            .spawn((
                SessionEntity,
                field,
                Transform::from_translation(center),
                Visibility::Inherited,
            ))
            .id();
        if let Some(key) = key {
            world.resource_mut::<ActiveFields>().0.insert(key, entity);
        }
    });
}
fn lift(
    mut commands: Commands,
    time: Res<Time<Physics>>,
    fields: Query<(&Transform, &ElementalField)>,
    victims: Query<(
        Entity,
        &VortexVictim,
        &crate::enemies::Zombie,
        &crate::enemies::ragdoll::PhysicalRagdoll,
    )>,
    mut limbs: Query<Forces>,
) {
    let dt = time.delta_secs();
    if dt <= 0. {
        return;
    }
    for (owner, victim, zombie, body) in &victims {
        let Ok((center, field)) = fields.get(victim.0) else {
            commands.entity(owner).remove::<VortexVictim>();
            continue;
        };
        let Some(hips) = body.bodies().next().and_then(|id| limbs.get(id).ok()) else {
            continue;
        };
        let hips_position = hips.position();
        let offset = hips_position - center.translation;
        let duration = (if field.tier == 3 { 110. } else { 160. }) / 30.;
        if offset.y >= field.radius || zombie.elapsed >= duration {
            commands.entity(owner).remove::<VortexVictim>();
            continue;
        }
        // The midair clips travel 1338 source units over 110 or 160 frames.
        let speed = 1338. * crate::assets::SOURCE_UNIT_METERS / duration;
        let radial = offset.with_y(0.).try_normalize().unwrap_or(Vec3::X);
        let radius = 0.762 + offset.y.max(0.) * 0.16;
        let orbit = Vec3::Y.cross(radial) * (speed * 0.7)
            + radial * ((radius - offset.xz().length()) * 4.);
        let flow = orbit + Vec3::Y * (speed * 0.7);
        for limb in body.bodies() {
            if let Ok(mut bone) = limbs.get_mut(limb) {
                let spin = Vec3::Y.cross(bone.position() - hips_position) * 2.;
                let acceleration = (flow + spin - bone.linear_velocity()) * (12. / (1. + 12. * dt));
                bone.apply_linear_acceleration(
                    acceleration + Vec3::Y * crate::enemies::ragdoll::GRAVITY,
                );
            }
        }
    }
}

fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    query: SpatialQuery,
    slide: MoveAndSlide,
    actors: Query<Entity, With<Vitality>>,
    mut fields: Query<
        (Entity, &mut Transform, &mut ElementalField),
        Without<crate::enemies::Zombie>,
    >,
    mut enemies: Query<
        (
            Entity,
            &mut Transform,
            &Collider,
            &Vitality,
            Option<&crate::rounds::PopulationKind>,
            &mut crate::combat_effects::Wounds,
            &mut crate::enemies::Zombie,
        ),
        Without<ElementalField>,
    >,
    mut damage: ResMut<DamageQueue>,
    mut session: ResMut<crate::gameplay::Session>,
    effects: Res<crate::powerups::PowerupEffects>,
    mut candidates: Local<Vec<(Entity, f32)>>,
) {
    let dt = time.delta_secs();
    for (_, _, _, _, _, mut wounds, _) in &mut enemies {
        if wounds.wind_pull.is_some() {
            wounds.wind_pull = None;
        }
    }
    for (entity, mut center, mut field) in &mut fields {
        if !game.content.weapons.iter().any(|w| w.id == field.weapon) {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(endpoint) = field.endpoint {
            let delta = endpoint - center.translation;
            center.translation +=
                delta.normalize_or_zero() * (field.speed * dt).min(delta.length());
        }
        if matches!(field.category, DamageCategory::Wind) {
            field.remaining -= dt;
        }
        if let Some(delay) = &mut field.delay {
            *delay -= dt;
            if *delay > 0. {
                continue;
            }
            field.delay = None;
            let sound = match field.category {
                DamageCategory::Fire => "wpn_firestaff_grenade_loop",
                DamageCategory::Wind => "wpn_airstaff_tornado",
                DamageCategory::Ice => "wpn_waterstaff_storm",
                DamageCategory::Lightning => "wpn_lightningstaff_ball",
                _ => unreachable!(),
            };
            audio::emit_loop(&mut commands, sound, SoundSource::attached(entity));
            if matches!(field.category, DamageCategory::Ice) {
                audio::emit(
                    &mut commands,
                    "wpn_waterstaff_storm_imp",
                    SoundSource::World(center.translation),
                );
                let origin = center.translation + Vec3::Y * 0.0254;
                if let Some(hit) = query.cast_ray(
                    origin,
                    Dir3::NEG_Y,
                    field.radius,
                    false,
                    &crate::environment::solids([field.owner]),
                ) {
                    crate::native_fx::emit(
                        &mut commands,
                        "weapon/zmb_staff/fx_zmb_staff_ice_ug_impact_hit_decal",
                        Transform::from_translation(origin - Vec3::Y * hit.distance)
                            .with_rotation(Quat::from_rotation_arc(Vec3::X, hit.normal)),
                    );
                }
            }
            let effect = match field.category {
                DamageCategory::Ice => Some("weapon/zmb_staff/fx_zmb_staff_ice_ug_impact_hit"),
                DamageCategory::Wind => Some("weapon/zmb_staff/fx_zmb_staff_air_ug_impact_miss"),
                DamageCategory::Lightning => Some("weapon/zmb_staff/fx_zmb_staff_elec_ug_impact_miss"),
                _ => None,
            };
            if let Some(effect) = effect {
                crate::native_fx::follow(&mut commands, effect, entity, *center);
            }
        }
        if !matches!(field.category, DamageCategory::Wind) {
            field.remaining -= dt;
        }
        if field.remaining <= 0. {
            if matches!(field.category, DamageCategory::Lightning) {
                audio::emit(
                    &mut commands,
                    "wpn_lightningstaff_ball_explo",
                    SoundSource::World(center.translation),
                );
            }
            commands.entity(entity).despawn();
            continue;
        }
        field.pulse -= dt;
        field.capture_tick -= dt;
        for target in field.targets.values_mut() {
            target.remaining -= dt;
        }
        let pulse = field.pulse <= 0.;
        if pulse {
            field.pulse += if matches!(field.category, DamageCategory::Fire) {
                0.2
            } else {
                0.1
            };
        } else if matches!(field.category, DamageCategory::Fire | DamageCategory::Ice) {
            continue;
        }
        let radius = if matches!(field.category, DamageCategory::Fire) && field.remaining <= 0.2 {
            field.radius * 2.
        } else {
            field.radius
        };
        let category = field.category;
        let radius_squared = radius * radius;
        candidates.clear();
        candidates.extend(enemies.iter().filter_map(
            |(target, pose, _, health, kind, _, zombie)| {
                let distance = pose.translation.distance_squared(center.translation);
                (eligible(category, health, kind, zombie) && distance <= radius_squared)
                    .then_some((target, distance))
            },
        ));
        candidates.sort_unstable_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| a.0.to_bits().cmp(&b.0.to_bits()))
        });
        field.targets.retain(|&target, _| {
            enemies
                .get(target)
                .is_ok_and(|(_, pose, _, health, kind, _, zombie)| {
                    eligible(category, health, kind, zombie)
                        && pose.translation.distance_squared(center.translation) <= radius_squared
                })
        });
        let mut wind_filter = None;
        for &(target, _) in candidates.iter() {
            let Ok((_, mut pose, shape, health, kind, mut wounds, mut zombie)) =
                enemies.get_mut(target)
            else {
                continue;
            };
            let delta = pose.translation - center.translation;
            let origin = if matches!(category, DamageCategory::Lightning) {
                center.translation
            } else {
                center.translation + Vec3::Y * 0.3
            };
            let ray = pose.translation - origin;
            if let Ok(direction) = Dir3::new(ray)
                && query
                    .cast_ray_predicate(
                        origin,
                        direction,
                        ray.length(),
                        true,
                        &crate::environment::solids([]),
                        &|other| !actors.contains(other),
                    )
                    .is_some()
            {
                field.targets.remove(&target);
                continue;
            }
            match field.category {
                DamageCategory::Fire => {
                    let native = 11;
                    damage.0.push(Impact {
                        point: None,
                        attacker: field.owner,
                        target,
                        source: ImpactSource::Projectile(field.weapon.clone()),
                        category: DamageCategory::Fire,
                        region: HitRegion::Torso,
                        amount: native,
                    });
                }
                DamageCategory::Ice => {
                    if kind == Some(&crate::rounds::PopulationKind::Special)
                        || zombie.definition.0 == "enemy.panzer"
                    {
                        let timer = field.targets.entry(target).or_insert(FieldTarget {
                            remaining: 0.,
                            phase: 0,
                        });
                        if timer.remaining <= 0. {
                            timer.remaining = 1.;
                            damage.0.push(Impact {
                                point: None,
                                attacker: field.owner,
                                target,
                                source: ImpactSource::Status(field.weapon.clone()),
                                category: DamageCategory::Ice,
                                region: HitRegion::Torso,
                                amount: 3300,
                            });
                        }
                    } else if wounds.frozen == 0. && wounds.ice_recovery == 0. {
                        wounds.freeze(
                            field.owner,
                            field.weapon.clone(),
                            health.maximum(),
                            true,
                            session.random() as f32 / u32::MAX as f32,
                        );
                    }
                }
                DamageCategory::Lightning => {
                    if let Some(amount) = field.lightning_tick(
                        target,
                        health,
                        &mut wounds,
                        &mut zombie,
                        effects.insta_kill > 0.,
                    ) {
                        damage.0.push(Impact {
                            point: None,
                            attacker: field.owner,
                            target,
                            source: ImpactSource::Status(field.weapon.clone()),
                            category: DamageCategory::Lightning,
                            region: HitRegion::Torso,
                            amount,
                        });
                    }
                }
                DamageCategory::Wind => {
                    if !field.targets.contains_key(&target) && field.capture_tick <= 0. {
                        zombie.knockdown(dt * 2.);
                        zombie.elapsed = 0.;
                        field.targets.insert(
                            target,
                            FieldTarget {
                                remaining: 0.,
                                phase: 0,
                            },
                        );
                        field.capture_tick = 0.5;
                    }
                    if !field.targets.contains_key(&target) {
                        continue;
                    }
                    wounds.wind_pull = Some(WindPull {
                        field: entity,
                        fast: field.tier == 3 || zombie.crawler(),
                    });
                    if delta.xz().length_squared() <= 0.762_f32.powi(2) {
                        damage.0.push(Impact {
                            point: None,
                            attacker: field.owner,
                            target,
                            source: ImpactSource::Status(field.weapon.clone()),
                            category: DamageCategory::Wind,
                            region: HitRegion::Torso,
                            amount: health.current().unwrap_or(0),
                        });
                        continue;
                    }
                    let Some(enemy) = game.content.enemies.iter().find(|e| e.id == zombie.definition)
                    else {
                        continue;
                    };
                    let speed = 1.27 / if field.tier == 3 { 0.8 } else { 1. };
                    let pull = -delta.with_y(0.).normalize_or_zero() * speed;
                    pose.rotation = Quat::from_rotation_y((-delta.z).atan2(delta.x));
                    let feet = pose.translation - crate::enemies::body_center(enemy, zombie.crawler());
                    let filter = wind_filter.get_or_insert_with(|| {
                        crate::environment::actor_solids(actors.iter())
                    });
                    let grounded = query
                        .cast_ray(feet + Vec3::Y * 0.1, Dir3::NEG_Y, 0.25, false, filter)
                        .is_some_and(|hit| hit.normal.y > 0.65);
                    let result = crate::player::slide_character(
                        &slide,
                        &query,
                        crate::player::MotionShape {
                            collider: shape,
                            radius: enemy.physics.map_or(0.3, |physics| physics.radius),
                            step_height: game.tuning.step_height,
                            grounded,
                        },
                        pose.translation,
                        pull.with_y(zombie.velocity.y - game.tuning.gravity * dt),
                        time.delta(),
                        filter,
                    );
                    pose.translation = result.position;
                    zombie.velocity = result.projected_velocity;
                }
                _ => {}
            }
        }
    }
}

fn eligible(
    category: DamageCategory,
    health: &Vitality,
    kind: Option<&crate::rounds::PopulationKind>,
    zombie: &crate::enemies::Zombie,
) -> bool {
    health.state() == LifeState::ActorAlive
        && (!matches!(category, DamageCategory::Wind) || zombie.completed_emerging())
        && (!matches!(category, DamageCategory::Wind | DamageCategory::Lightning)
            || kind != Some(&crate::rounds::PopulationKind::Special)
                && zombie.definition.0 != "enemy.panzer")
}

impl ElementalField {
    fn lightning_tick(
        &mut self,
        target: Entity,
        health: &Vitality,
        wounds: &mut crate::combat_effects::Wounds,
        zombie: &mut crate::enemies::Zombie,
        insta_kill: bool,
    ) -> Option<u32> {
        let timer = self.targets.entry(target).or_insert(FieldTarget {
            remaining: 0.5,
            phase: 0,
        });
        if timer.remaining > 0. {
            return None;
        }
        timer.remaining += 1.;
        wounds.electrical = wounds.electrical.max(1.1);
        zombie.stunned = zombie.stunned.max(1.1);
        if timer.phase == 0 {
            timer.phase = 1;
            return None;
        }
        Some(if insta_kill {
            health.current().unwrap_or(0)
        } else if self.tier == 3 {
            3500
        } else {
            2500
        })
    }
}
