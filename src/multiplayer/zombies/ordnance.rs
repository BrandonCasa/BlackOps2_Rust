//! Survival shots are simulated once by the host. Snapshots carry the current
//! projectiles, pools and a short history so a sub-frame hit remains visible
//! even when the client only receives every third simulation tick.
use super::{Survival, Survivor, Walker};
use crate::{
    assets::{GameDefinition, SOURCE_UNIT_METERS as INCH},
    environment::solids,
    gameplay::Session,
    hit_regions::{Hitboxes, RegionHit},
    life::{DamageOutcome, ResolvedDamage, Vitality},
    maps::dierise::{Goo, POOL_LIMIT},
    multiplayer::network::MAX_ZOMBIES_PLAYERS,
    origins::{WeaponDefinition, WeaponId},
    weapons::HitRegion,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

mod bench;
mod dead_air;
mod display;
mod slip;
pub(super) use bench::{Layout, Workbench};
pub(super) use dead_air::Hit;
pub(super) use slip::{Slide, SlidePose};
#[cfg(test)]
mod tests;

const HISTORY: usize = 48;
const MAX_BOLTS: usize = 128;
const BODY: Vec3 = Vec3::new(0., 0.9, 0.);

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Source {
    owner: u8,
    shot: u32,
    weapon: WeaponId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left_view: Option<WeaponId>,
    last: bool,
}

impl Source {
    fn goo(&self) -> bool {
        matches!(
            self.weapon.0.as_str(),
            "weapon.slipgun_zm" | "weapon.slipgun_upgraded_zm"
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Shot,
    Impact,
    Kill,
    Mark,
    Slip,
    Step,
    Corona,
    Arc,
}

#[derive(Clone, Serialize, Deserialize)]
struct Event {
    id: u64,
    tick: u64,
    kind: Kind,
    source: Source,
    target: Option<u32>,
    point: Vec3,
    // Shots and arcs store an endpoint. Impacts and flares store a normal.
    vector: Vec3,
    surface: u8,
}

#[derive(Clone, Serialize, Deserialize)]
struct Bolt {
    source: Source,
    position: Vec3,
    velocity: Vec3,
    remaining: f32,
}

#[derive(Clone, Serialize, Deserialize)]
struct Pool {
    source: Source,
    origin: Vec3,
    normal: Vec3,
    age: f32,
    life: f32,
}

#[derive(Clone, Serialize, Deserialize)]
struct Mark {
    source: Source,
    target: u32,
    delay: f32,
    depth: u8,
}

#[derive(Clone)]
struct Burst {
    source: Source,
    point: Vec3,
    delay: f32,
    depth: u8,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Ordnance {
    tick: u64,
    serial: u64,
    shots: u32,
    impacts: u32,
    kills: u32,
    bolts: Vec<Bolt>,
    pools: Vec<Pool>,
    marks: Vec<Mark>,
    events: VecDeque<Event>,
    #[serde(skip)]
    bursts: Vec<Burst>,
}

impl Ordnance {
    pub(super) fn valid(&self, game: &GameDefinition) -> bool {
        let valid = |s: &Source| {
            s.owner < MAX_ZOMBIES_PLAYERS
                && game.content.weapon(&s.weapon).is_some()
                && s.left_view
                    .as_ref()
                    .is_none_or(|w| game.content.weapon(w).is_some())
        };
        self.events.len() <= HISTORY
            && self.bolts.len() <= MAX_BOLTS
            && self.pools.len() <= POOL_LIMIT
            && self.marks.len() <= game.rounds.ordinary_cap as usize
            && self.events.iter().all(|e| {
                valid(&e.source)
                    && match e.kind {
                        Kind::Corona => {
                            matches!(
                                e.source.weapon.0.as_str(),
                                crate::weapons::dead_air::CORONA
                                    | crate::weapons::dead_air::SOLAR_FLARE
                            ) && e.vector.is_normalized()
                                && e.target.is_none()
                        }
                        Kind::Arc => {
                            crate::weapons::dead_air::relay_chain(&e.source.weapon.0).is_some_and(
                                |(_, radius, _)| e.point.distance(e.vector) <= radius + 0.001,
                            ) && e.target.is_some()
                        }
                        _ => true,
                    }
                    && e.point.is_finite()
                    && e.vector.is_finite()
                    && e.id <= self.serial
                    && e.tick <= self.tick
                    && e.surface < 32
            })
            && self.bolts.iter().all(|b| {
                valid(&b.source)
                    && b.source.goo()
                    && b.position.is_finite()
                    && b.velocity.is_finite()
                    && b.remaining.is_finite()
                    && b.remaining > 0.
            })
            && self.pools.iter().all(|p| {
                valid(&p.source)
                    && p.source.goo()
                    && p.origin.is_finite()
                    && p.normal.is_normalized()
                    && p.normal.y > 0.
                    && (0. ..p.life).contains(&p.age)
                    && p.life <= 36.
            })
            && self.marks.iter().all(|m| {
                valid(&m.source)
                    && m.source.goo()
                    && m.delay.is_finite()
                    && m.delay > 0.
                    && m.depth <= 16
            })
    }

    fn record(
        &mut self,
        kind: Kind,
        source: &Source,
        target: Option<u32>,
        point: Vec3,
        vector: Vec3,
        surface: u8,
    ) {
        self.serial += 1;
        if self.events.len() == HISTORY {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            id: self.serial,
            tick: self.tick,
            kind,
            source: source.clone(),
            target,
            point,
            vector,
            surface,
        });
    }

    pub(super) fn fire(
        &mut self,
        owner: u8,
        gun: &WeaponDefinition,
        origin: Vec3,
        end: Vec3,
        inventory: Option<&crate::weapons::WeaponInventory>,
    ) -> Source {
        self.shots += 1;
        let left_view = inventory
            .and_then(|weapons| weapons.active())
            .filter(|held| held.fires_left(&gun.id))
            .map(|held| held.definition.clone());
        let source = Source {
            owner,
            shot: self.shots,
            weapon: gun.id.clone(),
            last: inventory.is_some_and(|weapons| weapons.hand_last_shot(left_view.is_some())),
            left_view,
        };
        self.record(Kind::Shot, &source, None, origin, end, 0);
        if source.goo() && self.bolts.len() < MAX_BOLTS {
            self.bolts.push(Bolt {
                source: source.clone(),
                position: origin,
                velocity: (end - origin).normalize_or_zero() * gun.mechanics.projectile_speed
                    + Vec3::Y * gun.mechanics.projectile_up_speed,
                remaining: gun.mechanics.projectile_lifetime,
            });
        }
        source
    }

    pub(super) fn impact(
        &mut self,
        source: &Source,
        target: Option<u32>,
        point: Vec3,
        normal: Vec3,
        surface: u8,
    ) {
        self.impacts += 1;
        self.record(Kind::Impact, source, target, point, normal, surface.min(31));
    }

    pub(super) fn kill(&mut self, source: &Source, target: u32, point: Vec3, depth: u8) {
        self.kills += 1;
        self.record(Kind::Kill, source, Some(target), point, Vec3::ZERO, 7);
        self.marks.retain(|m| m.target != target);
        if source.goo() && depth < 16 {
            self.bursts.push(Burst {
                source: source.clone(),
                point,
                delay: 0.1,
                depth,
            });
        }
    }

    fn deposit(
        &mut self,
        source: &Source,
        spatial: &SpatialQuery,
        start: Vec3,
        life: f32,
        existing: Option<&Goo>,
    ) {
        let Some(hit) = spatial.cast_ray(start, Dir3::NEG_Y, 120. * INCH, true, &solids([])) else {
            return;
        };
        let origin = start - Vec3::Y * hit.distance;
        if hit.normal.y <= 0. || existing.is_some_and(|goo| goo.wet_at(origin)) {
            return;
        }
        if self.pools.len() == POOL_LIMIT {
            let (index, _) = self
                .pools
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| (a.life - a.age).total_cmp(&(b.life - b.age)))
                .unwrap();
            self.pools.remove(index);
        }
        self.pools.push(Pool {
            source: source.clone(),
            origin,
            normal: hit.normal,
            age: 0.,
            life,
        });
    }

    pub(super) fn project(&self, goo: &mut Goo) {
        if !self.pools.is_empty() || goo.pools().len() != 0 {
            goo.sync_pools(
                self.pools
                    .iter()
                    .map(|p| (p.origin, p.normal, p.age, p.life)),
            );
        }
    }

    pub(super) fn contact(&mut self, target: Option<u32>, point: Vec3) {
        let Some(pool) = self
            .pools
            .iter()
            .filter(|p| (p.origin - point).dot(p.normal).abs() < 6. * INCH)
            .min_by(|a, b| {
                a.origin
                    .distance_squared(point)
                    .total_cmp(&b.origin.distance_squared(point))
            })
        else {
            return;
        };
        let source = pool.source.clone();
        self.record(
            if target.is_some() {
                Kind::Slip
            } else {
                Kind::Step
            },
            &source,
            target,
            point,
            Vec3::ZERO,
            0,
        );
    }

    pub(super) fn disconnect(&mut self, owner: u8) {
        // A replacement survivor in this slot cannot inherit a live chain.
        self.marks.retain(|m| m.source.owner != owner);
        self.bursts.retain(|b| b.source.owner != owner);
        self.bolts.retain(|b| b.source.owner != owner);
    }
}

pub(super) type Victims<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Walker,
        &'static Transform,
        &'static Hitboxes,
        &'static mut Vitality,
    ),
>;

pub(super) fn nearest(
    enemies: &Victims,
    origin: Vec3,
    direction: Dir3,
    limit: f32,
) -> Option<(Entity, u32, RegionHit)> {
    enemies
        .iter()
        .filter_map(|(entity, walker, pose, hitboxes, life)| {
            life.current()?;
            let center = pose.with_translation(pose.translation + BODY);
            let hit = hitboxes.cast(&center, origin, direction, limit)?;
            Some((entity, walker.id, hit))
        })
        .min_by(|a, b| a.2.distance.total_cmp(&b.2.distance).then(a.1.cmp(&b.1)))
}

/// Healthy targets are found from the same host hitboxes used by ordinary
/// firearms. A swept one-inch projectile cannot cross thin solid geometry.
pub(super) fn advance(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    mut survival: ResMut<Survival>,
    mut goo: ResMut<Goo>,
    spatial: SpatialQuery,
    mut players: Query<&mut Survivor>,
    mut enemies: Victims,
    mut shape: Local<Option<Collider>>,
) {
    if survival.over || survival.round == 0 {
        // Preserve the scoreboard during intermission, without publishing a
        // stale wet field or a flight that can resume in a different round.
        let ord = &mut survival.ordnance;
        ord.bolts.clear();
        ord.pools.clear();
        ord.marks.clear();
        ord.bursts.clear();
        ord.project(&mut goo);
        return;
    }
    let dt = time.delta_secs();
    let Survival {
        ordnance: ord,
        remaining,
        ..
    } = &mut *survival;
    ord.tick += 1;
    while ord.events.front().is_some_and(|e| ord.tick - e.tick > 90) {
        ord.events.pop_front();
    }
    ord.pools.retain_mut(|pool| {
        pool.age += dt;
        pool.age < pool.life
    });
    let mut bursts = std::mem::take(&mut ord.bursts);
    bursts.retain_mut(|burst| {
        burst.delay -= dt;
        if burst.delay > 0. {
            return true;
        }
        let mut near: Vec<_> = enemies
            .iter()
            .filter_map(|(_, walker, pose, _, life)| {
                let delta = pose.translation + BODY - burst.point;
                (life.current().is_some()
                    && delta.length_squared() < (120. * INCH).powi(2)
                    && !ord.marks.iter().any(|m| m.target == walker.id))
                .then_some((walker.id, delta))
            })
            .collect();
        near.sort_by(|a, b| {
            a.1.length_squared()
                .total_cmp(&b.1.length_squared())
                .then(a.0.cmp(&b.0))
        });
        let mut wait = 0.;
        for (target, delta) in near {
            if let Ok(dir) = Dir3::new(delta)
                && spatial
                    .cast_ray(burst.point, dir, delta.length(), false, &solids([]))
                    .is_some()
            {
                continue;
            }
            wait += ((0.75 + 0.75 * session.fraction()) * 20.).round() / 20.;
            ord.marks.push(Mark {
                source: burst.source.clone(),
                target,
                delay: wait,
                depth: burst.depth + 1,
            });
            ord.record(
                Kind::Mark,
                &burst.source,
                Some(target),
                burst.point + delta,
                Vec3::ZERO,
                7,
            );
        }
        false
    });
    ord.bursts = bursts;
    let mut defeat = |ord: &mut Ordnance,
                      enemies: &mut Victims,
                      victim: Entity,
                      source: &Source,
                      depth: u8,
                      region: HitRegion| {
        let Ok((_, walker, pose, _, mut life)) = enemies.get_mut(victim) else {
            return;
        };
        let Ok(damage) = ResolvedDamage::new(game.rounds.health(100)) else {
            return;
        };
        if !matches!(life.apply(damage), Ok(DamageOutcome::ActorDied { .. })) {
            return;
        }
        let center = pose.translation + BODY;
        ord.kill(source, walker.id, center, depth);
        if depth > 0 && ord.pools.len() < 8 && session.one_in(6) {
            ord.deposit(source, &spatial, center + Vec3::Y, 24., Some(&goo));
        }
        *remaining = remaining.saturating_sub(1);
        if let Some(mut survivor) = players.iter_mut().find(|p| p.id == source.owner) {
            survivor.kills = survivor.kills.saturating_add(1);
            survivor.points = survivor
                .points
                .saturating_add(game.tuning.zombie_kill_points(region, false));
        }
        commands.entity(victim).despawn();
    };
    let mut marks = std::mem::take(&mut ord.marks);
    marks.retain_mut(|mark| {
        mark.delay -= dt;
        let Some((victim, ..)) = enemies
            .iter()
            .find(|(_, walker, _, _, life)| walker.id == mark.target && life.current().is_some())
        else {
            return false;
        };
        if mark.delay > 0. {
            return true;
        }
        defeat(
            ord,
            &mut enemies,
            victim,
            &mark.source,
            mark.depth,
            HitRegion::None,
        );
        false
    });
    ord.marks = marks;
    let mut bolts = std::mem::take(&mut ord.bolts);
    bolts.retain_mut(|bolt| {
        let Ok(direction) = Dir3::new(bolt.velocity) else {
            return false;
        };
        let distance = bolt.velocity.length() * dt.min(bolt.remaining);
        let solid = spatial.cast_shape(
            shape.get_or_insert_with(|| Collider::sphere(INCH)),
            bolt.position,
            Quat::IDENTITY,
            direction,
            &ShapeCastConfig::from_max_distance(distance),
            &solids([]),
        );
        let limit = solid.map_or(distance, |hit| hit.distance);
        let target = nearest(&enemies, bolt.position, direction, limit);
        let (point, normal) = if let Some((_, _, hit)) = target {
            (hit.point, -*direction)
        } else if let Some(hit) = solid {
            (bolt.position + *direction * hit.distance, hit.normal1)
        } else {
            bolt.position += *direction * distance;
            bolt.remaining -= dt;
            return bolt.remaining > 0.;
        };
        ord.impact(
            &bolt.source,
            target.map(|(_, id, _)| id),
            point,
            normal,
            if target.is_some() { 7 } else { 0 },
        );
        let start = if target.is_none() && normal.y >= game.tuning.physics.ground_normal_min {
            point
        } else {
            point - *direction * 6. * INCH
        };
        let life = if bolt.source.weapon.0.ends_with("_upgraded_zm") {
            36.
        } else {
            24.
        };
        ord.deposit(&bolt.source, &spatial, start, life, None);
        if let Some((victim, _, hit)) = target {
            defeat(ord, &mut enemies, victim, &bolt.source, 0, hit.region);
        }
        false
    });
    ord.bolts = bolts;
    ord.project(&mut goo);
}

pub(super) fn install(app: &mut App, headless: bool) {
    app.init_resource::<Goo>();
    bench::install(app, headless);
    if !headless {
        display::install(app);
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &World) -> serde_json::Value {
    use serde_json::json;
    let ord = &world.resource::<Survival>().ordnance;
    let name = |source: &Source| source.weapon.0.trim_start_matches("weapon.").to_owned();
    let pools = world
        .get_resource::<Goo>()
        .into_iter()
        .flat_map(|goo| goo.pools())
        .filter_map(|p| {
            let owner = &ord
                .pools
                .iter()
                .rev()
                .find(|pool| pool.origin == p.origin && pool.normal == p.normal)?
                .source;
            Some(
                json!({"origin":p.origin.to_array(),"normal":p.normal.to_array(),"age":p.age,
            "remaining":p.remaining,"radius":p.radius,"owner":owner.owner,"shot":owner.shot}),
            )
        })
        .collect::<Vec<_>>();
    let workbench = world
        .resource::<Survival>()
        .workbench
        .inspect(world.get_resource::<Layout>());
    json!({"shots":ord.shots,"impacts":ord.impacts,"kills":ord.kills, "tick":ord.tick, "workbench":workbench,
        "playback":display::inspect(world),
        "bolts":ord.bolts.iter().map(|b|json!({"owner":b.source.owner,"shot":b.source.shot,
            "position":b.position.to_array()})).collect::<Vec<_>>(),
        "pools":pools, "events":ord.events.iter().map(|e|json!({"id":e.id,"tick":e.tick,
            "kind":e.kind,"owner":e.source.owner,"shot":e.source.shot,"weapon":name(&e.source),
            "target":e.target,"point":e.point.to_array()})).collect::<Vec<_>>()})
}
