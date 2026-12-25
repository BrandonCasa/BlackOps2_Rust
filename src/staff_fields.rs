use crate::{
    GameState,
    assets::GameDefinition,
    damage::{DamageQueue, Impact, ImpactSource},
    gameplay::{GameStep, SessionEntity},
    life::{LifeState, Vitality},
    origins::{DamageCategory, WeaponDefinition, WeaponId},
    weapons::HitRegion,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::BTreeMap;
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
            origin + *direction * 2.54,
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
fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    query: SpatialQuery,
    slide: MoveAndSlide,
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
        wounds.field_captured = false;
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
            let effect = match field.category {
                DamageCategory::Fire => "weapon/zmb_staff/fx_zmb_staff_fire_ug_impact_exp_loop",
                DamageCategory::Ice => "weapon/zmb_staff/fx_zmb_staff_ice_ug_impact_hit",
                DamageCategory::Wind => "weapon/zmb_staff/fx_zmb_staff_air_ug_impact_miss",
                DamageCategory::Lightning => "weapon/zmb_staff/fx_zmb_staff_elec_ug_impact_miss",
                _ => unreachable!(),
            };
            crate::native_fx::attach(&mut commands, effect, entity, Transform::default());
        }
        if !matches!(field.category, DamageCategory::Wind) {
            field.remaining -= dt;
        }
        if field.remaining <= 0. {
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
        } else if matches!(field.category, DamageCategory::Fire) {
            // Fire has no persistent target state to maintain between pulses.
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
        // Entity lookup is direct. Rescanning every candidate for each retained
        // target made this quadratic in a crowded field.
        field.targets.retain(|&target, _| {
            enemies
                .get(target)
                .is_ok_and(|(_, pose, _, health, kind, _, zombie)| {
                    eligible(category, health, kind, zombie)
                        && pose.translation.distance_squared(center.translation) <= radius_squared
                })
        });
        for &(target, _) in candidates.iter() {
            let Ok((_, mut pose, shape, health, kind, mut wounds, mut zombie)) =
                enemies.get_mut(target)
            else {
                continue;
            };
            let delta = pose.translation - center.translation;
            let distance = delta.length();
            if let Ok(direction) = Dir3::new(delta) {
                if query
                    .cast_ray(
                        center.translation + Vec3::Y * 0.3,
                        direction,
                        (distance - 0.4).max(0.),
                        true,
                        &crate::environment::solids([target, entity]),
                    )
                    .is_some()
                {
                    field.targets.remove(&target);
                    continue;
                }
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
                DamageCategory::Ice if pulse => {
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
                                source: ImpactSource::Status(WeaponId(
                                    "weapon.staff_water_upgraded_zm".into(),
                                )),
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
                    wounds.field_captured = true;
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
                    let speed = 1.27 / if field.tier == 3 { 0.8 } else { 1. };
                    let mut velocity = -delta.with_y(0.).normalize_or_zero() * speed;
                    let ahead = pose.translation + velocity * dt + Vec3::Y * 1.27;
                    if let Some(floor) = query.cast_ray(
                        ahead,
                        Dir3::NEG_Y,
                        3.81,
                        false,
                        &crate::environment::actor_solids([target]),
                    ) {
                        velocity.y = ((ahead.y - floor.distance + 0.85) - pose.translation.y) / dt;
                    }
                    let result = slide.move_and_slide(
                        shape,
                        pose.translation,
                        pose.rotation,
                        velocity,
                        time.delta(),
                        &MoveAndSlideConfig::default(),
                        &crate::environment::actor_solids([target]),
                        |_| MoveAndSlideHitResponse::Accept,
                    );
                    pose.translation = result.position;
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
        timer.remaining = 1.;
        wounds.electrical = 1.1;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat_effects::Wounds,
        enemies::Zombie,
        origins::ContentId,
        rounds::{Gait, PopulationKind},
    };

    #[test]
    fn elemental_target_filter_preserves_special_enemy_exclusions() {
        let health = Vitality::ordinary_actor(4000, 4000).unwrap();
        let ordinary = Zombie::new(Vec3::ZERO, ContentId("enemy.zombie".into()), Gait::Walk);
        let panzer = Zombie::new(Vec3::ZERO, ContentId("enemy.panzer".into()), Gait::Walk);
        for category in [DamageCategory::Fire, DamageCategory::Ice] {
            assert!(eligible(
                category,
                &health,
                Some(&PopulationKind::Special),
                &ordinary
            ));
            assert!(eligible(category, &health, None, &panzer));
        }
        for category in [DamageCategory::Wind, DamageCategory::Lightning] {
            assert!(!eligible(
                category,
                &health,
                Some(&PopulationKind::Special),
                &ordinary
            ));
            assert!(!eligible(category, &health, None, &panzer));
            assert!(eligible(category, &health, None, &ordinary));
        }
    }

    #[test]
    fn lightning_preserves_contact_delay_stun_phase_and_damage_intervals() {
        let target = World::new().spawn_empty().id();
        let health = Vitality::ordinary_actor(2345, 5000).unwrap();
        for (tier, insta_kill, amount) in [(2, false, 2500), (3, false, 3500), (3, true, 2345)] {
            let mut field = ElementalField {
                owner: target,
                weapon: WeaponId("weapon.staff_lightning_upgraded2_zm".into()),
                category: DamageCategory::Lightning,
                remaining: 8.,
                radius: 3.81,
                pulse: 0.,
                delay: None,
                tier,
                endpoint: None,
                speed: 0.,
                targets: BTreeMap::new(),
                capture_tick: 0.,
            };
            let mut zombie = Zombie::new(Vec3::ZERO, ContentId("enemy.zombie".into()), Gait::Walk);
            zombie.stunned = 2.;
            let mut wounds = Wounds::default();
            assert_eq!(
                field.lightning_tick(target, &health, &mut wounds, &mut zombie, insta_kill),
                None
            );
            assert_eq!(field.targets[&target].remaining, 0.5);
            assert_eq!(wounds.electrical, 0.);
            field.targets.get_mut(&target).unwrap().remaining = 0.;
            assert_eq!(
                field.lightning_tick(target, &health, &mut wounds, &mut zombie, insta_kill),
                None
            );
            assert_eq!(field.targets[&target].phase, 1);
            assert_eq!(field.targets[&target].remaining, 1.);
            assert_eq!(wounds.electrical, 1.1);
            assert_eq!(zombie.stunned, 2.);
            assert_eq!(
                field.lightning_tick(target, &health, &mut wounds, &mut zombie, insta_kill),
                None
            );
            field.targets.get_mut(&target).unwrap().remaining = 0.;
            assert_eq!(
                field.lightning_tick(target, &health, &mut wounds, &mut zombie, insta_kill),
                Some(amount)
            );
            assert_eq!(field.targets[&target].remaining, 1.);
        }
    }
}
