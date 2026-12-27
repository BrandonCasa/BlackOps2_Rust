use crate::{
    GameState,
    assets::{GameDefinition, SOURCE_UNIT_METERS as UNIT},
    audio::{SoundSource, emit, emit_loop},
    combat_effects::{Wounds, lightning_arc},
    damage::{DamageQueue, Impact, ImpactSource},
    enemies::{Zombie, body_center, ragdoll},
    environment::{actor_solids, solids},
    gameplay::{GameStep, Session, SessionEntity},
    life::{LifeState, Vitality},
    native_fx,
    origins::{
        DamageCategory::{self, Fire, Ice, Lightning, Wind},
        WeaponDefinition, WeaponId,
    },
    player::{MotionShape, slide_character},
    rounds::PopulationKind,
    weapons::HitRegion,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::BTreeMap;
const CORE: f32 = UNIT * 30.;
#[derive(Copy, Clone)]
pub(crate) struct WindPull {
    pub field: Entity,
    pub fast: bool,
}

impl WindPull {
    pub fn clip(self, seed: u32) -> &'static str {
        if !self.fast {
            return [
                "ai_zombie_airstaff_death_vacuumed_a",
                "ai_zombie_airstaff_death_vacuumed_b",
                "ai_zombie_airstaff_death_vacuumed_c",
            ][(seed % 3) as usize];
        }
        [
            "ai_zombie_airstaff_death_vacuumed_midair_a",
            "ai_zombie_airstaff_death_vacuumed_midair_b",
            "ai_zombie_airstaff_death_vacuumed_midair_c",
            "ai_zombie_airstaff_death_vacuumed_midair_d",
        ][(seed % 4) as usize]
    }
}

#[derive(Component)]
pub(crate) struct VortexVictim {
    pub(crate) field: Entity,
    dir: Vec3,
    height: f32,
    age: f32,
}

impl VortexVictim {
    pub(crate) fn new(field: Entity) -> Self {
        Self {
            dir: Vec3::ZERO,
            height: 0.,
            age: 0.,
            field,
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
    next: f32,
    warmup: Option<f32>,
    high: bool,
    goal: Option<Vec3>,
    contacts: BTreeMap<Entity, (f32, bool)>,
}

#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, SystemSet)]
pub(crate) struct VortexLift;
pub struct StaffFieldsPlugin;
impl Plugin for StaffFieldsPlugin {
    fn build(&self, a: &mut App) {
        a.add_observer(release)
            .add_systems(
                PhysicsSchedule,
                spiral
                    .in_set(VortexLift)
                    .after(PhysicsStepSystems::First)
                    .before(PhysicsStepSystems::BroadPhase)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                apply
                    .before(crate::gameplay::combat)
                    .in_set(GameStep::Combat)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn release(e: On<Remove<ElementalField>>, q: Query<&ElementalField>, mut all: Query<&mut Wounds>) {
    if q.get(e.entity).unwrap().category == Wind {
        for mut w in &mut all {
            if w.wind_pull.is_some_and(|v| v.field == e.entity) {
                w.wind_pull = None
            }
        }
    }
}
pub fn spawn(commands: &mut Commands, owner: Entity, weapon: &WeaponDefinition, center: Vec3) {
    launch(commands, owner, weapon, center, None)
}
pub fn traveling(
    commands: &mut Commands,
    owner: Entity,
    weapon: &WeaponDefinition,
    origin: Vec3,
    direction: Dir3,
    endpoint: Vec3,
) {
    let offset = origin.distance(endpoint).min(2.54);
    launch(
        commands,
        owner,
        weapon,
        origin + *direction * offset,
        Some(endpoint),
    )
}

fn launch(c: &mut Commands, owner: Entity, w: &WeaponDefinition, at: Vec3, goal: Option<Vec3>) {
    let high = match w.staff_tier() {
        Some(2) => false,
        Some(3) => true,
        _ => return,
    };
    let category = w.category;
    let (radius, remaining, delay) = match category {
        Fire => (if high { 2.54 } else { 2.032 }, 5., 0.),
        Ice => (4.445, if high { 9. } else { 6. }, 1.),
        Wind => (6.35, if high { 10.5 } else { 7. }, 0.5),
        Lightning if goal.is_some() => (if high { 6.35 } else { 3.81 }, 8., 0.),
        _ => return,
    };
    let field = ElementalField {
        category,
        owner,
        weapon: w.id.clone(),
        remaining,
        radius,
        goal,
        high,
        next: if category == Fire { 0.2 } else { 0. },
        warmup: Some(delay),
        contacts: default(),
    };
    c.queue(move |world: &mut World| {
        if category != Fire {
            let old = world
                .query::<(Entity, &ElementalField)>()
                .iter(world)
                .find(|(_, f)| f.category == category)
                .map(|p| p.0);
            if let Some(id) = old {
                world.despawn(id);
            }
        }
        world.spawn((
            field,
            Transform::from_translation(at),
            SessionEntity,
            Visibility::Inherited,
        ));
    });
}

fn spiral(
    mut c: Commands,
    time: Res<Time<Physics>>,
    q: Query<(&ElementalField, &Transform)>,
    mut lifted: Query<(Entity, &mut VortexVictim, Option<&ragdoll::PhysicalRagdoll>)>,
    mut parts: Query<Forces>,
) {
    let dt = time.delta_secs();
    if dt <= 0. {
        return;
    }
    for (id, mut v, body) in &mut lifted {
        let Ok((storm, center)) = q.get(v.field) else {
            c.entity(id).remove::<VortexVictim>();
            continue;
        };
        let Some(body) = body else { continue };
        let Some(base) = body
            .bodies()
            .next()
            .and_then(|b| parts.get(b).ok())
            .map(|p| p.position())
        else {
            continue;
        };
        let duration = if storm.high { 110. / 30. } else { 160. / 30. };
        if v.age >= duration {
            c.entity(id).remove::<VortexVictim>();
            continue;
        }
        let mid = center.translation;
        if v.age == 0. {
            v.dir = (base - mid.with_y(base.y))
                .try_normalize()
                .unwrap_or(Vec3::X);
            v.height = base.y
        }
        let up = storm.radius / duration;
        let out = up * 0.2;
        let speed = 1338. * UNIT / duration;
        let around = (speed * speed - up * up - out * out).sqrt();
        let r = CORE + v.age * out;
        let rate = around / r;
        let normal = v.dir;
        let tangent = Vec3::Y.cross(normal);
        let error = mid.with_y(v.height + v.age * up) + normal * r - base;
        let flow =
            tangent * around + normal * out + Vec3::Y * up + error.clamp_length_max(0.75) * 8.;
        let turn = Vec3::Y * (rate * 0.6) + tangent * 1.5;
        v.age += dt;
        v.dir = Quat::from_rotation_y(rate * dt) * normal;
        for bone in body.bodies() {
            let Ok(mut force) = parts.get_mut(bone) else {
                continue;
            };
            let desired = flow + turn.cross(force.position() - base);
            let accel =
                (desired - force.linear_velocity()) / (dt + 0.05) - normal * (around * rate);
            force.apply_linear_acceleration(accel + Vec3::Y * ragdoll::GRAVITY);
        }
    }
}

impl ElementalField {
    fn begin(&self, c: &mut Commands, space: &SpatialQuery, id: Entity, t: Transform) {
        let (sound, fx) = match self.category {
            Wind => (
                "wpn_airstaff_tornado",
                "weapon/zmb_staff/fx_zmb_staff_air_ug_impact_miss",
            ),
            Ice => (
                "wpn_waterstaff_storm",
                "weapon/zmb_staff/fx_zmb_staff_ice_ug_impact_hit",
            ),
            Lightning => (
                "wpn_lightningstaff_ball",
                "weapon/zmb_staff/fx_zmb_staff_elec_ug_impact_miss",
            ),
            Fire => ("wpn_firestaff_grenade_loop", ""),
            _ => unreachable!(),
        };
        emit_loop(c, sound, SoundSource::attached(id));
        if self.category == Ice {
            emit(
                c,
                "wpn_waterstaff_storm_imp",
                SoundSource::World(t.translation),
            );
            let above = t.translation + Vec3::Y * UNIT;
            if let Some(hit) = space.cast_ray(
                above,
                Dir3::NEG_Y,
                self.radius,
                false,
                &solids([self.owner]),
            ) {
                let rot = Quat::from_rotation_arc(Vec3::X, hit.normal);
                native_fx::emit(
                    c,
                    "weapon/zmb_staff/fx_zmb_staff_ice_ug_impact_hit_decal",
                    Transform::from_translation(above - Vec3::Y * hit.distance).with_rotation(rot),
                );
            }
        }
        if !fx.is_empty() {
            native_fx::follow(c, fx, id, t);
        }
    }
    fn advance(
        &mut self,
        c: &mut Commands,
        space: &SpatialQuery,
        id: Entity,
        t: &mut Transform,
        dt: f32,
    ) -> Option<f32> {
        if let Some(goal) = self.goal {
            let d = goal - t.translation;
            let speed = if self.high { 3.81 } else { 2.54 };
            t.translation += d.normalize_or_zero() * d.length().min(speed * dt);
        }
        if self.category == Wind {
            self.remaining -= dt
        }
        if let Some(wait) = self.warmup {
            if wait > dt {
                self.warmup = Some(wait - dt);
                return None;
            }
            self.warmup = None;
            self.begin(c, space, id, *t);
        }
        if self.category != Wind {
            self.remaining -= dt
        }
        if self.category == Fire && self.remaining <= dt * 0.5 {
            c.entity(id).despawn();
            return Some(self.radius * 2.);
        }
        if self.remaining <= 0. {
            if self.category == Lightning {
                emit(
                    c,
                    "wpn_lightningstaff_ball_explo",
                    SoundSource::World(t.translation),
                );
            }
            c.entity(id).despawn();
            return None;
        }
        match self.category {
            Ice => {
                for v in self.contacts.values_mut() {
                    v.0 -= dt
                }
            }
            Wind => self.next -= dt,
            Fire => {
                self.next -= dt;
                if self.next > dt * 0.5 {
                    return None;
                }
                self.next += 0.2
            }
            _ => {}
        }
        Some(self.radius)
    }
    fn hit(&self, q: &mut DamageQueue, target: Entity, amount: u32) {
        let w = self.weapon.clone();
        let source = if self.category == Fire {
            ImpactSource::Projectile(w)
        } else {
            ImpactSource::Status(w)
        };
        q.0.push(Impact {
            amount,
            target,
            source,
            category: self.category,
            attacker: self.owner,
            point: None,
            region: HitRegion::Torso,
        })
    }
}

fn elite(kind: Option<&PopulationKind>, z: &Zombie) -> bool {
    kind == Some(&PopulationKind::Special) || z.definition.0 == "enemy.panzer"
}

fn apply(
    mut c: Commands,
    clock: Res<Time<Fixed>>,
    g: Res<GameDefinition>,
    space: SpatialQuery,
    slide: MoveAndSlide,
    actors: Query<Entity, With<Vitality>>,
    mut fields: Query<(Entity, &mut Transform, &mut ElementalField), Without<Zombie>>,
    mut enemies: Query<
        (
            Entity,
            &mut Transform,
            &Collider,
            &Vitality,
            Option<&PopulationKind>,
            &mut Wounds,
            &mut Zombie,
        ),
        Without<ElementalField>,
    >,
    mut damage: ResMut<DamageQueue>,
    mut run: ResMut<Session>,
    effects: Res<crate::powerups::PowerupEffects>,
    mut list: Local<Vec<(Entity, f32)>>,
) {
    let dt = clock.delta_secs();
    for (id, mut t, mut f) in &mut fields {
        let Some(radius) = f.advance(&mut c, &space, id, &mut t, dt) else {
            continue;
        };
        let p = t.translation;
        let wind = f.category == Wind;
        list.clear();
        for (target, at, _, hp, kind, mut w, z) in &mut enemies {
            let d = p.distance_squared(at.translation);
            if d <= radius * radius
                && hp.state() == LifeState::ActorAlive
                && (!wind || z.completed_emerging())
                && (!(wind || f.category == Lightning) || !elite(kind, &z))
            {
                list.push((target, d))
            } else if wind && w.wind_pull.is_some() {
                w.wind_pull = None
            } else {
                f.contacts.remove(&target);
            }
        }
        list.sort_unstable_by(|(a, x), (b, y)| {
            x.total_cmp(y).then_with(|| a.to_bits().cmp(&b.to_bits()))
        });
        let mut mask = None;
        let owner = f.owner;
        let obstructed = |to: Vec3| {
            let Ok((dir, len)) = Dir3::new_and_length(to - p) else {
                return false;
            };
            space
                .cast_ray_predicate(p, dir, len, true, &solids([]), &|e| {
                    e != owner && !actors.contains(e)
                })
                .is_some()
        };
        for &(target, _) in list.iter() {
            let Ok((_, mut at, shape, hp, kind, mut w, mut z)) = enemies.get_mut(target) else {
                continue;
            };
            if wind && f.next > 0. && w.wind_pull.is_none() {
                continue;
            }
            if obstructed(at.translation) && obstructed(at.translation + Vec3::Y * 0.3) {
                if wind {
                    w.wind_pull = None
                } else {
                    f.contacts.remove(&target);
                }
                continue;
            }
            match f.category {
                Fire => f.hit(&mut damage, target, 11),
                Ice if elite(kind, &z) => {
                    let timer = f.contacts.entry(target).or_default();
                    if timer.0 <= 0. {
                        timer.0 = 1.;
                        f.hit(&mut damage, target, 3300)
                    }
                }
                Ice => {
                    w.freeze(owner, &f.weapon, hp.maximum(), true, &mut run);
                }
                Lightning => {
                    let timer = f.contacts.entry(target).or_insert((0.5 + dt, false));
                    timer.0 -= dt;
                    if timer.0 > 1e-6 {
                        continue;
                    }
                    timer.0 += 1.;
                    lightning_arc(&mut c, target, p, at.translation);
                    w.electrical = w.electrical.max(1.1);
                    z.stunned = z.stunned.max(1.1);
                    if !std::mem::replace(&mut timer.1, true) {
                        continue;
                    }
                    let amount = match (effects.insta_kill > 0., f.high) {
                        (true, _) => hp.current().unwrap_or(0),
                        (_, true) => 3500,
                        _ => 2500,
                    };
                    f.hit(&mut damage, target, amount)
                }
                Wind => {
                    if w.wind_pull.is_none() {
                        z.knockdown(2. * dt);
                        z.elapsed = 0.;
                        f.next = 0.5;
                        w.wind_pull = Some(WindPull {
                            field: id,
                            fast: f.high || z.crawler(),
                        });
                    }
                    let offset = at.translation - p;
                    let radial = offset.with_y(0.).try_normalize().unwrap_or(Vec3::X);
                    let tangent = Vec3::Y.cross(radial);
                    let speed = if f.high { 1.27 / 0.8 } else { 1.27 };
                    let d = offset.xz().length_squared();
                    if d <= CORE * CORE {
                        z.velocity = tangent * (2. * speed) + Vec3::Y * speed;
                        f.hit(&mut damage, target, hp.current().unwrap_or(0));
                        continue;
                    }
                    let Some(def) = g.content.enemies.iter().find(|a| a.id == z.definition) else {
                        continue;
                    };
                    let filter = mask.get_or_insert_with(|| actor_solids(actors.iter()));
                    let foot = at.translation - body_center(def, z.crawler());
                    let grounded = space
                        .cast_ray(foot + Vec3::Y * 0.1, Dir3::NEG_Y, 0.25, false, filter)
                        .is_some_and(|h| h.normal.y > 0.65);
                    let motion = MotionShape {
                        grounded,
                        collider: shape,
                        step_height: g.tuning.step_height,
                        radius: def.physics.map_or(0.3, |s| s.radius),
                    };
                    let velocity = (tangent * (2. * (CORE / d.sqrt()).sqrt()) - radial) * speed;
                    at.rotation = Quat::from_rotation_y((-offset.z).atan2(offset.x));
                    let result = slide_character(
                        &slide,
                        &space,
                        motion,
                        at.translation,
                        velocity.with_y(z.velocity.y - g.tuning.gravity * dt),
                        clock.delta(),
                        filter,
                    );
                    z.velocity = result.projected_velocity;
                    at.translation = result.position;
                }
                _ => {}
            }
        }
    }
}
