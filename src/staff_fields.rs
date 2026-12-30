use crate::{
    GameState,
    assets::GameDefinition,
    audio::{self, SoundSource},
    combat_effects::Wounds,
    damage::{DamageQueue, Impact, ImpactSource},
    enemies::Zombie,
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

const CAPTURE_RADIUS: f32 = 30. * crate::assets::SOURCE_UNIT_METERS;

#[derive(Component)]
pub(crate) struct VortexVictim {
    pub(crate) field: Entity,
    radial: Vec3,
    start_y: f32,
    elapsed: f32,
}

impl VortexVictim {
    pub(crate) fn new(field: Entity) -> Self {
        Self {
            field,
            radial: Vec3::ZERO,
            start_y: 0.,
            elapsed: 0.,
        }
    }
}

#[derive(Component)]
pub struct ElementalField {
    pub owner: Entity,
    pub weapon: WeaponId,
    pub category: DamageCategory,
    pub remaining: f32,
    pub radius: f32,
    pub(crate) loop_voice: Option<Entity>,
    pulse: f32,
    delay: Option<f32>,
    tier: u32,
    endpoint: Option<Vec3>,
    targets: BTreeMap<Entity, FieldTarget>,
}
#[derive(Default)]
struct FieldTarget {
    remaining: f32,
    zapped: bool,
}
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct VortexLift;

pub struct StaffFieldsPlugin;
impl Plugin for StaffFieldsPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(retire)
            .add_systems(
                FixedUpdate,
                tick.in_set(GameStep::Combat)
                    .before(crate::gameplay::combat)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                PhysicsSchedule,
                lift.in_set(VortexLift)
                    .after(PhysicsStepSystems::First)
                    .before(PhysicsStepSystems::BroadPhase)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn retire(
    removed: On<Remove<ElementalField>>,
    mut commands: Commands,
    fields: Query<&ElementalField>,
    mut actors: Query<&mut Wounds>,
) {
    let field = fields.get(removed.entity).unwrap();
    if matches!(field.category, DamageCategory::Fire)
        && let Some(sound) = field.loop_voice
    {
        // The grenade loop has zero release time. Cancel its request even
        // when the field was cleared before the mixer accepted this voice.
        commands.entity(sound).try_despawn();
    }
    if !matches!(field.category, DamageCategory::Wind) {
        return;
    }
    for mut wounds in &mut actors {
        if wounds
            .wind_pull
            .is_some_and(|pull| pull.field == removed.entity)
        {
            wounds.wind_pull = None;
        }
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
    let start = origin + *direction * origin.distance(endpoint).min(2.54);
    create(commands, owner, weapon, start, Some(endpoint));
}
fn create(
    commands: &mut Commands,
    owner: Entity,
    weapon: &WeaponDefinition,
    center: Vec3,
    endpoint: Option<Vec3>,
) {
    let Some(tier @ (2 | 3)) = weapon.staff_tier() else {
        return;
    };
    let category = weapon.category;
    let (remaining, radius, delay, pulse) = match category {
        DamageCategory::Fire => (5., if tier == 3 { 2.54 } else { 2.032 }, 0., 0.2),
        DamageCategory::Ice => (if tier == 3 { 9. } else { 6. }, 4.445, 1., 0.),
        DamageCategory::Wind => (tier as f32 * 3.5, 6.35, 0.5, 0.),
        DamageCategory::Lightning if endpoint.is_some() => {
            (8., if tier == 3 { 6.35 } else { 3.81 }, 0., 0.)
        }
        _ => return,
    };
    let field = ElementalField {
        owner,
        weapon: weapon.id.clone(),
        category,
        remaining,
        radius,
        pulse,
        delay: Some(delay),
        tier,
        endpoint,
        targets: BTreeMap::new(),
        loop_voice: None,
    };
    commands.queue(move |world: &mut World| {
        if !matches!(category, DamageCategory::Fire)
            && let Some(previous) = world
                .query::<(Entity, &ElementalField)>()
                .iter(world)
                .find_map(|(id, old)| (old.category == category).then_some(id))
        {
            world.despawn(previous);
        }
        world.spawn((
            SessionEntity,
            field,
            Transform::from_translation(center),
            Visibility::Inherited,
        ));
    });
}
fn lift(
    mut commands: Commands,
    time: Res<Time<Physics>>,
    fields: Query<(&Transform, &ElementalField)>,
    mut victims: Query<(
        Entity,
        &mut VortexVictim,
        Option<&crate::enemies::ragdoll::PhysicalRagdoll>,
    )>,
    mut limbs: Query<Forces>,
) {
    let dt = time.delta_secs();
    if dt <= 0. {
        return;
    }
    for (owner, mut victim, body) in &mut victims {
        let Ok((center, field)) = fields.get(victim.field) else {
            commands.entity(owner).remove::<VortexVictim>();
            continue;
        };
        let Some(body) = body else { continue };
        let Some(hips) = body.bodies().next().and_then(|id| limbs.get(id).ok()) else {
            continue;
        };
        let hips_position = hips.position();
        let axis = center.translation.with_y(hips_position.y);
        if victim.elapsed == 0. {
            victim.start_y = hips_position.y;
            victim.radial = (hips_position - axis).try_normalize().unwrap_or(Vec3::X);
        }
        let duration = (if field.tier == 3 { 110. } else { 160. }) / 30.;
        if victim.elapsed >= duration {
            commands.entity(owner).remove::<VortexVictim>();
            continue;
        }
        // Use the midair clips' 1338-unit travel along the widening spiral.
        let speed = 1338. * crate::assets::SOURCE_UNIT_METERS / duration;
        let rise = field.radius / duration;
        let spread = rise * 0.2;
        let radius = CAPTURE_RADIUS + spread * victim.elapsed;
        let tangent_speed = (speed * speed - rise * rise - spread * spread).sqrt();
        let omega = tangent_speed / radius;
        let radial = victim.radial;
        let tangent = Vec3::Y.cross(radial);
        let target_y = victim.start_y + rise * victim.elapsed;
        let target = axis.with_y(target_y) + radial * radius;
        let correction = (target - hips_position).clamp_length_max(0.75) * 8.;
        let flow = tangent * tangent_speed + radial * spread + Vec3::Y * rise + correction;
        let centripetal = -radial * (tangent_speed * omega);
        let spin = Vec3::Y * (omega * 0.6) + tangent * 1.5;
        victim.radial = Quat::from_rotation_y(omega * dt) * radial;
        victim.elapsed += dt;
        for limb in body.bodies() {
            if let Ok(mut bone) = limbs.get_mut(limb) {
                let velocity = flow + spin.cross(bone.position() - hips_position);
                let acceleration = (velocity - bone.linear_velocity()) / (0.05 + dt);
                bone.apply_linear_acceleration(
                    acceleration + centripetal + Vec3::Y * crate::enemies::ragdoll::GRAVITY,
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
    mut fields: Query<(Entity, &mut Transform, &mut ElementalField), Without<Zombie>>,
    mut enemies: Query<
        (
            Entity,
            &mut Transform,
            &Collider,
            &Vitality,
            Option<&crate::rounds::PopulationKind>,
            &mut Wounds,
            &mut Zombie,
        ),
        Without<ElementalField>,
    >,
    mut damage: ResMut<DamageQueue>,
    mut session: ResMut<crate::gameplay::Session>,
    effects: Res<crate::powerups::PowerupEffects>,
    mut candidates: Local<Vec<(Entity, f32)>>,
) {
    let dt = time.delta_secs();
    for (entity, mut center, mut field) in &mut fields {
        if let Some(endpoint) = field.endpoint {
            let delta = endpoint - center.translation;
            let speed = if field.tier == 3 {
                30.48 / 8.
            } else {
                20.32 / 8.
            };
            center.translation += delta.normalize_or_zero() * (speed * dt).min(delta.length());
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
            field.start(&mut commands, &query, entity, *center);
        }
        if !matches!(field.category, DamageCategory::Wind) {
            field.remaining -= dt;
        }
        let fire_burst =
            matches!(field.category, DamageCategory::Fire) && field.remaining <= dt * 0.5;
        if field.remaining <= 0. || fire_burst {
            if matches!(field.category, DamageCategory::Lightning) {
                audio::emit(
                    &mut commands,
                    "wpn_lightningstaff_ball_explo",
                    SoundSource::World(center.translation),
                );
            }
            commands.entity(entity).despawn();
            if !fire_burst {
                continue;
            }
        }
        match field.category {
            DamageCategory::Fire if !fire_burst => {
                field.pulse -= dt;
                if field.pulse > dt * 0.5 {
                    continue;
                }
                field.pulse += 0.2;
            }
            DamageCategory::Ice => {
                for target in field.targets.values_mut() {
                    target.remaining -= dt;
                }
            }
            DamageCategory::Wind => field.pulse -= dt,
            _ => {}
        }
        let radius = if fire_burst {
            field.radius * 2.
        } else {
            field.radius
        };
        let category = field.category;
        let radius_squared = radius * radius;
        candidates.clear();
        for (target, pose, _, health, kind, mut wounds, zombie) in &mut enemies {
            let distance = pose.translation.distance_squared(center.translation);
            if distance <= radius_squared && eligible(category, health, kind, &zombie) {
                candidates.push((target, distance));
            } else if matches!(category, DamageCategory::Wind) && wounds.wind_pull.is_some() {
                wounds.wind_pull = None;
            } else {
                field.targets.remove(&target);
            }
        }
        candidates.sort_unstable_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| a.0.to_bits().cmp(&b.0.to_bits()))
        });
        let origin = center.translation;
        let mut wind_filter = None;
        for &(target, _) in candidates.iter() {
            let Ok((_, mut pose, shape, health, kind, mut wounds, mut zombie)) =
                enemies.get_mut(target)
            else {
                continue;
            };
            if matches!(category, DamageCategory::Wind)
                && field.pulse > 0.
                && wounds.wind_pull.is_none()
            {
                continue;
            }
            let blocked = |point: Vec3| {
                let Ok((direction, distance)) = Dir3::new_and_length(point - origin) else {
                    return false;
                };
                query
                    .cast_ray_predicate(
                        origin,
                        direction,
                        distance,
                        true,
                        &crate::environment::solids([]),
                        &|other| other != field.owner && !actors.contains(other),
                    )
                    .is_some()
            };
            if blocked(pose.translation) && blocked(pose.translation + Vec3::Y * 0.3) {
                if matches!(category, DamageCategory::Wind) {
                    wounds.wind_pull = None;
                } else {
                    field.targets.remove(&target);
                }
                continue;
            }
            match category {
                DamageCategory::Fire => damage.0.push(field.impact(target, 11)),
                DamageCategory::Ice => {
                    if kind == Some(&crate::rounds::PopulationKind::Special)
                        || zombie.definition.0 == "enemy.panzer"
                    {
                        let timer = field.targets.entry(target).or_default();
                        if timer.remaining <= 0. {
                            timer.remaining = 1.;
                            damage.0.push(field.impact(target, 3300));
                        }
                    } else {
                        wounds.freeze(
                            field.owner,
                            &field.weapon,
                            health.maximum(),
                            true,
                            &mut session,
                        );
                    }
                }
                DamageCategory::Lightning => {
                    let timer = field.targets.entry(target).or_insert(FieldTarget {
                        remaining: 0.5 + dt,
                        zapped: false,
                    });
                    timer.remaining -= dt;
                    if timer.remaining > 1e-6 {
                        continue;
                    }
                    timer.remaining += 1.;
                    crate::combat_effects::lightning_arc(
                        &mut commands,
                        target,
                        center.translation,
                        pose.translation,
                    );
                    wounds.electrical = wounds.electrical.max(1.1);
                    zombie.stunned = zombie.stunned.max(1.1);
                    if !timer.zapped {
                        timer.zapped = true;
                        continue;
                    }
                    let amount = if effects.insta_kill > 0. {
                        health.current().unwrap_or(0)
                    } else if field.tier == 3 {
                        3500
                    } else {
                        2500
                    };
                    damage.0.push(field.impact(target, amount));
                }
                DamageCategory::Wind => {
                    if wounds.wind_pull.is_none() {
                        zombie.knockdown(dt * 2.);
                        zombie.elapsed = 0.;
                        field.pulse = 0.5;
                        wounds.wind_pull = Some(WindPull {
                            field: entity,
                            fast: field.tier == 3 || zombie.crawler(),
                        });
                    }
                    let delta = pose.translation - center.translation;
                    let radial = delta.with_y(0.).try_normalize().unwrap_or(Vec3::X);
                    let tangent = Vec3::Y.cross(radial);
                    let speed = 1.27 / if field.tier == 3 { 0.8 } else { 1. };
                    if delta.xz().length_squared() <= CAPTURE_RADIUS.powi(2) {
                        zombie.velocity = tangent * (speed * 2.) + Vec3::Y * speed;
                        damage
                            .0
                            .push(field.impact(target, health.current().unwrap_or(0)));
                        continue;
                    }
                    let Some(enemy) = game.content.enemy(&zombie.definition) else {
                        continue;
                    };
                    let swirl = (CAPTURE_RADIUS / delta.xz().length()).sqrt();
                    let pull = (tangent * (2. * swirl) - radial) * speed;
                    pose.rotation = Quat::from_rotation_y((-delta.z).atan2(delta.x));
                    let feet =
                        pose.translation - crate::enemies::body_center(enemy, zombie.crawler());
                    let filter = wind_filter
                        .get_or_insert_with(|| crate::environment::actor_solids(actors.iter()));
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
    zombie: &Zombie,
) -> bool {
    health.state() == LifeState::ActorAlive
        && (!matches!(category, DamageCategory::Wind) || zombie.completed_emerging())
        && (!matches!(category, DamageCategory::Wind | DamageCategory::Lightning)
            || kind != Some(&crate::rounds::PopulationKind::Special)
                && zombie.definition.0 != "enemy.panzer")
}

impl ElementalField {
    fn impact(&self, target: Entity, amount: u32) -> Impact {
        Impact {
            point: None,
            attacker: self.owner,
            target,
            source: if matches!(self.category, DamageCategory::Fire) {
                ImpactSource::Projectile(self.weapon.clone())
            } else {
                ImpactSource::Status(self.weapon.clone())
            },
            category: self.category,
            region: HitRegion::Torso,
            amount,
        }
    }

    fn start(
        &mut self,
        commands: &mut Commands,
        query: &SpatialQuery,
        entity: Entity,
        center: Transform,
    ) {
        let (sound, effect) = match self.category {
            DamageCategory::Fire => ("wpn_firestaff_grenade_loop", None),
            DamageCategory::Wind => (
                "wpn_airstaff_tornado",
                Some("weapon/zmb_staff/fx_zmb_staff_air_ug_impact_miss"),
            ),
            DamageCategory::Lightning => (
                "wpn_lightningstaff_ball",
                Some("weapon/zmb_staff/fx_zmb_staff_elec_ug_impact_miss"),
            ),
            DamageCategory::Ice => (
                "wpn_waterstaff_storm",
                Some("weapon/zmb_staff/fx_zmb_staff_ice_ug_impact_hit"),
            ),
            _ => unreachable!(),
        };
        if self.loop_voice.is_some() {
            return;
        }
        self.loop_voice = Some(audio::emit_loop(
            commands,
            sound,
            SoundSource::attached(entity),
        ));
        if matches!(self.category, DamageCategory::Ice) {
            audio::emit(
                commands,
                "wpn_waterstaff_storm_imp",
                SoundSource::World(center.translation),
            );
            let origin = center.translation + Vec3::Y * crate::assets::SOURCE_UNIT_METERS;
            if let Some(hit) = query.cast_ray(
                origin,
                Dir3::NEG_Y,
                self.radius,
                false,
                &crate::environment::solids([self.owner]),
            ) {
                crate::native_fx::emit(
                    commands,
                    "weapon/zmb_staff/fx_zmb_staff_ice_ug_impact_hit_decal",
                    Transform::from_translation(origin - Vec3::Y * hit.distance)
                        .with_rotation(Quat::from_rotation_arc(Vec3::X, hit.normal)),
                );
            }
        }
        if let Some(effect) = effect {
            crate::native_fx::follow(commands, effect, entity, center);
        }
    }
}

#[test]
fn overlapping_charged_fire_fields_release_their_own_loops_on_expiry_and_removal() {
    use crate::{audio::SoundRequest, test_support};
    let mut app = test_support::fixed_physics_app();
    let world = app.world_mut();
    world.init_resource::<DamageQueue>();
    world.init_resource::<crate::gameplay::Session>();
    world.init_resource::<crate::powerups::PowerupEffects>();
    world.insert_resource(test_support::armed_game());
    world.add_observer(retire);
    let owner = world.spawn_empty().id();
    let gun = test_support::weapon("weapon.staff_fire_upgraded3_zm");
    let discharge = |world: &mut World, point: Vec3| {
        spawn(&mut world.commands(), owner, gun, point);
        world.flush();
        world
            .query::<(Entity, &Transform, &ElementalField)>()
            .iter(world)
            .find(|(_, pose, _)| pose.translation == point)
            .unwrap()
            .0
    };
    let step = |world: &mut World| {
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_millis(100));
        world.run_system_cached(tick).unwrap();
    };
    let first = discharge(world, Vec3::ZERO);
    step(world);
    let voice = world
        .get::<ElementalField>(first)
        .unwrap()
        .loop_voice
        .unwrap();
    world.entity_mut(voice).remove::<SoundRequest>();
    let second = discharge(world, Vec3::X);
    step(world);
    let other = world
        .get::<ElementalField>(second)
        .unwrap()
        .loop_voice
        .unwrap();
    assert_ne!(voice, other);
    assert_eq!(world.query::<&SoundRequest>().iter(world).count(), 1);
    for _ in 0..47 {
        step(world);
    }
    assert!(world.get_entity(voice).is_ok());
    assert!(world.get_entity(other).is_ok());
    step(world);
    assert!(world.get_entity(first).is_err() && world.get_entity(voice).is_err());
    assert!(world.get_entity(second).is_ok() && world.get_entity(other).is_ok());
    world.despawn(second);
    world.flush();
    assert!(world.get_entity(other).is_err());
    assert_eq!(world.query::<&SoundRequest>().iter(world).count(), 0);
}
