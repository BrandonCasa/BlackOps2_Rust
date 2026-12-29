use super::super::{
    Battle, Soldier,
    damage::{Affliction, Impact},
    health,
    presentation::{Effect, Prop},
};
use super::{Armed, Device, Item, hostile};
use crate::{
    environment::solids,
    equipment::{ThrowableDefinition, blast_blocked},
    hit_regions::{self, RayTargets},
    life::Vitality,
    movement::physics::SurfaceFlags,
    multiplayer::rules::{KillCause, MatchRules, Phase},
    origins::WeaponDefinition,
    player::Player,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

#[derive(Message)]
pub(in crate::multiplayer::combat) struct Blast {
    owner: Option<u32>,
    center: Vec3,
    payload: Payload,
}

impl Blast {
    pub fn streak(owner: u32, center: Vec3, radius: f32) -> Self {
        let mut payload = Payload::new(radius, [250, 25]);
        payload.cause = KillCause::Streak;
        payload.at(owner, center)
    }
}

// A grenade can be returned and a device can change hands. Bind the source
// and position only when a pulse or explosion actually happens.
#[derive(Clone, Copy)]
pub(super) struct Payload {
    radius: f32,
    inner: f32,
    damage: [u32; 2],
    cause: KillCause,
    status: Option<Affliction>,
}

impl Payload {
    fn new(radius: f32, damage: [u32; 2]) -> Self {
        Self {
            radius,
            inner: 0.,
            damage,
            cause: KillCause::Explosive,
            status: None,
        }
    }

    pub(super) fn at(self, owner: impl Into<Option<u32>>, center: Vec3) -> Blast {
        Blast {
            owner: owner.into(),
            center,
            payload: self,
        }
    }

    fn strength(&self, distance: f32) -> f32 {
        if distance <= self.inner {
            return 1.;
        }
        if distance >= self.radius {
            return 0.;
        }
        (self.radius - distance) / (self.radius - self.inner)
    }
}

#[derive(Component)]
pub(in crate::multiplayer::combat) struct Projectile {
    kind: Item,
    pub owner: u32,
    position: Vec3,
    // A dropped grenade starts at rest and must still fall. Only settled
    // or attached projectiles stop integrating motion.
    velocity: Option<Vec3>,
    forward: Vec3,
    age: f32,
    lifetime: f32,
    fuse: f32,
    direct: u32,
    payload: Payload,
    tuning: Option<ThrowableDefinition>,
    attached: Option<(Entity, Vec3)>,
    locked: Option<Entity>,
}

impl Projectile {
    pub(super) fn return_frag(
        &mut self,
        defender: &Soldier,
        player: &Player,
        pose: &Transform,
        rotation: Quat,
        query: &SpatialQuery,
    ) -> bool {
        if self.kind != Item::Frag
            || self.age < 0.15
            || self.fuse <= 0.
            || pose.translation.distance_squared(self.position) > 1.8 * 1.8
        {
            return false;
        }
        let eye = player.eye(pose);
        let offset = self.position - eye;
        if let Ok(direction) = Dir3::new(offset)
            && query
                .cast_ray(eye, direction, offset.length(), true, &solids([]))
                .is_some()
        {
            return false;
        }
        let tuning = self.tuning.as_ref().expect("hand grenade timing");
        if defender.loadout.has_perk("fast_hands") && self.owner != defender.id {
            self.fuse = tuning.fuse_seconds;
        }
        self.owner = defender.id;
        self.velocity = Some(crate::equipment::native_launch_velocity(
            tuning,
            rotation,
            player.velocity,
        ));
        self.position = eye;
        self.forward = rotation * Vec3::NEG_Z;
        self.age = 0.;
        true
    }

    pub fn prop(&self, entity: Entity) -> Prop {
        Prop {
            id: entity.to_bits(),
            kind: self.kind,
            streak: None,
            in_flight: true,
            age: self.age,
            loot: None,
            owner: self.owner,
            position: self.position,
            direction: self.forward,
        }
    }

    pub(super) fn thrown(
        armed: &Armed,
        owner: u32,
        position: Vec3,
        velocity: Vec3,
        forward: Vec3,
        fuse: f32,
    ) -> Self {
        let kind = armed.kind;
        let tuning = &armed.tuning;
        let mut payload = Payload::new(tuning.radius, [tuning.inner_damage, tuning.outer_damage]);
        payload.inner = tuning.inner_radius;
        payload.status = match kind {
            Item::Stun => Some(Affliction::Concussion(4.)),
            Item::Shock => Some(Affliction::Concussion(2.5)),
            Item::Flash => Some(Affliction::Flash(4.)),
            Item::Emp => Some(Affliction::Emp(6.)),
            Item::Sensor => Some(Affliction::Reveal(1.2)),
            _ => None,
        };
        if kind == Item::Sensor {
            payload.damage = [0; 2];
        }
        let timed = matches!(
            kind,
            Item::Frag | Item::Semtex | Item::Stun | Item::Flash | Item::Emp
        );
        Self {
            kind,
            owner,
            position,
            velocity: Some(velocity),
            forward,
            age: 0.,
            lifetime: 10.,
            fuse: if timed { fuse } else { f32::INFINITY },
            direct: if kind == Item::Axe { 125 } else { 0 },
            payload,
            tuning: Some(tuning.clone()),
            attached: None,
            locked: None,
        }
    }
}

pub(in crate::multiplayer::combat) fn launch(
    commands: &mut Commands,
    owner: u32,
    weapon: &WeaponDefinition,
    position: Vec3,
    direction: Dir3,
    locked: Option<Entity>,
) {
    let m = &weapon.mechanics;
    let kind = match weapon.id.0.as_str() {
        "weapon.knife_ballistic_mp" => Item::Blade,
        "weapon.crossbow_mp" => Item::Bolt,
        "weapon.smaw_mp" | "weapon.fhj18_mp" | "weapon.usrpg_mp" => Item::Rocket,
        _ => Item::Shell,
    };
    let mut payload = Payload::new(m.explosion_radius, m.explosion_damage);
    if weapon.id.0 == "weapon.m32_mp" {
        payload.cause = KillCause::Streak;
    }
    commands.spawn(Projectile {
        kind,
        owner,
        position,
        forward: *direction,
        velocity: Some(*direction * m.projectile_speed + Vec3::Y * m.projectile_up_speed),
        age: 0.,
        lifetime: m.projectile_lifetime.max(3.),
        fuse: if kind == Item::Shell && m.fuse_seconds > 0. {
            m.fuse_seconds
        } else {
            f32::INFINITY
        },
        direct: weapon.damage,
        payload,
        tuning: None,
        attached: None,
        locked,
    });
}

pub(in crate::multiplayer::combat) fn projectiles(
    mut commands: Commands,
    mut shots: Query<(Entity, &mut Projectile)>,
    time: Res<Time<Fixed>>,
    battle: Res<Battle>,
    rules: Res<MatchRules>,
    query: SpatialQuery,
    targets: RayTargets<With<Player>>,
    players: Query<(Entity, &Soldier)>,
    surfaces: Query<&SurfaceFlags>,
    mut devices: Query<(Entity, &mut Device)>,
    mut impacts: MessageWriter<Impact>,
    mut blasts: MessageWriter<Blast>,
    mut effects: MessageWriter<Effect>,
) {
    let dt = time.delta_secs();
    'shots: for (entity, mut projectile) in &mut shots {
        let shot = &mut *projectile;
        shot.age += dt;
        shot.fuse -= dt;
        if rules.phase != Phase::Playing || shot.age > shot.lifetime {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some((target, offset)) = shot.attached {
            // Respawning replaces the pawn on the same entity.
            match targets.get(target) {
                Ok((_, life, pose, _)) if health(life) > 0 => {
                    shot.position = pose.translation + offset;
                }
                _ => shot.attached = None,
            }
        }
        if shot.fuse <= 0. {
            blasts.write(shot.payload.at(shot.owner, shot.position));
            commands.entity(entity).despawn();
            continue;
        }
        let Some(velocity) = &mut shot.velocity else {
            continue;
        };
        if let Some(target) = shot.locked
            && let Ok((_, device)) = devices.get(target)
        {
            let speed = velocity.length();
            *velocity = (device.position - shot.position).normalize_or_zero() * speed;
        }
        let gravity = match shot.kind {
            Item::Rocket => 0.,
            Item::Bolt | Item::Blade => battle.tuning.gravity * 0.25,
            _ => battle.tuning.gravity,
        };
        let delta = *velocity * dt - Vec3::Y * (gravity * dt * dt * 0.5);
        velocity.y -= gravity * dt;
        let Ok(direction) = Dir3::new(delta) else {
            continue;
        };
        let distance = delta.length();
        let owner = players
            .iter()
            .find(|(_, soldier)| soldier.id == shot.owner)
            .map_or(Entity::PLACEHOLDER, |(entity, ..)| entity);
        let actor = hit_regions::cast(&targets, &query, owner, shot.position, direction, distance);
        let wall = query.cast_ray(shot.position, direction, distance, true, &solids([]));
        let limit = actor
            .map(|h| h.hit.distance)
            .or_else(|| wall.map(|hit| hit.distance))
            .unwrap_or(distance);
        for (_, mut device) in &mut devices {
            if device.health == 0 {
                continue;
            }
            if device.kind == Item::Trophy
                && device.age > 0.5
                && !matches!(shot.kind, Item::Blade | Item::Axe)
                && hostile(&rules, device.owner, shot.owner)
                && shot.position.distance_squared(device.position) < 6. * 6.
            {
                device.charges -= 1;
                if device.charges == 0 {
                    device.health = 0;
                }
                effects.write(Effect::Spark {
                    position: shot.position,
                    normal: -*direction,
                });
                commands.entity(entity).despawn();
                continue 'shots;
            }
            if matches!(shot.kind, Item::Rocket | Item::Shell)
                && let Some(distance) = device.intersection(shot.position, direction, limit)
            {
                device.damage(shot.owner, shot.direct, &rules);
                let point = shot.position + *direction * distance;
                blasts.write(shot.payload.at(shot.owner, point));
                commands.entity(entity).despawn();
                continue 'shots;
            }
        }
        if wall.is_none() && actor.is_none() {
            shot.position += delta;
            continue;
        }
        let normal = if actor.is_some() {
            -*direction
        } else {
            wall.unwrap().normal
        };
        shot.position += *direction * limit + normal * 0.045;
        if let Some(hit) = actor
            && shot.direct > 0
        {
            let cause = match shot.kind {
                Item::Axe => KillCause::Axe,
                Item::Shell | Item::Rocket => shot.payload.cause,
                _ => KillCause::Gun,
            };
            impacts.write(Impact::hit(
                hit.target,
                shot.owner,
                shot.position,
                shot.direct,
                cause,
            ));
        }
        match shot.kind {
            Item::Rocket | Item::Shell => {
                blasts.write(shot.payload.at(shot.owner, shot.position));
            }
            Item::Bolt | Item::Semtex => {
                shot.velocity = None;
                if shot.kind == Item::Bolt {
                    shot.fuse = 1.;
                }
                if let Some(hit) = actor
                    && let Ok((_, _, pose, _)) = targets.get(hit.target)
                {
                    shot.attached = Some((hit.target, shot.position - pose.translation));
                }
                continue;
            }
            Item::Frag | Item::Stun | Item::Flash | Item::Emp => {
                let surface = wall
                    .and_then(|hit| surfaces.get(hit.entity).ok())
                    .map_or(0, |flags| ((flags.0 >> 20) & 31) as usize);
                let tuning = shot.tuning.as_ref().unwrap();
                let perpendicular = normal * velocity.dot(normal);
                *velocity = (*velocity - perpendicular) * tuning.tangent_bounce[surface]
                    - perpendicular * tuning.normal_bounce[surface];
                if normal.y > 0.65 && velocity.length_squared() < 0.25 {
                    shot.velocity = None;
                }
                continue;
            }
            kind => {
                let seconds = match kind {
                    Item::Smoke => 12.,
                    Item::Sensor => 4.5,
                    Item::Blade | Item::Axe => 25.,
                    _ => 120.,
                };
                let mut device =
                    Device::new(kind, shot.owner, shot.position, shot.forward, seconds);
                device.payload = Some(shot.payload);
                commands.spawn(device);
            }
        }
        commands.entity(entity).despawn();
    }
}

pub(in crate::multiplayer::combat) fn blasts(
    query: SpatialQuery,
    mut rules: ResMut<MatchRules>,
    mut explosions: MessageReader<Blast>,
    mut impacts: MessageWriter<Impact>,
    mut effects: MessageWriter<Effect>,
    players: Query<(Entity, &Soldier, &Player, &Transform, &Vitality)>,
    mut devices: Query<&mut Device>,
    mut objective: Local<Vec<Blast>>,
) {
    objective.clear();
    objective.extend(rules.drain_blasts().map(|(center, owner)| {
        Payload::new(512. * crate::assets::SOURCE_UNIT_METERS, [200, 20]).at(owner, center)
    }));
    for &Blast {
        owner,
        center,
        payload,
    } in explosions.read().chain(objective.iter())
    {
        let owner = owner.filter(|&id| rules.player(id).is_some());
        let source = players
            .iter()
            .find(|(_, soldier, ..)| Some(soldier.id) == owner)
            .map_or(Entity::PLACEHOLDER, |(entity, ..)| entity);
        if !matches!(payload.status, Some(Affliction::Reveal(_))) {
            effects.write(Effect::Explosion {
                position: center,
                radius: payload.radius,
            });
        }
        for (entity, soldier, player, pose, life) in &players {
            let delta = pose.translation - center;
            let distance = delta.length();
            if distance > payload.radius
                || health(life) == 0
                || blast_blocked(&query, center, delta, source, entity, |e| {
                    players.contains(e)
                })
            {
                continue;
            }
            let strength = payload.strength(distance);
            let amount = (payload.damage[1] as f32).lerp(payload.damage[0] as f32, strength) as u32;
            let status = match payload.status {
                Some(Affliction::Flash(seconds)) => {
                    let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
                    let alignment = forward.dot(-delta.normalize_or_zero()).clamp(0., 1.);
                    Some(Affliction::Flash(
                        seconds * strength * (0.15 + alignment * 0.85),
                    ))
                }
                Some(Affliction::Concussion(seconds)) => {
                    Some(Affliction::Concussion(seconds * strength))
                }
                Some(Affliction::Reveal(_)) if Some(soldier.id) == owner => continue,
                other => other,
            };
            impacts.write(Impact {
                target: entity,
                attacker: owner,
                origin: center,
                amount,
                cause: payload.cause,
                status,
            });
        }
        if payload.damage[0] > 5 || matches!(payload.status, Some(Affliction::Emp(_))) {
            for mut device in &mut devices {
                let distance = device.position.distance(center);
                if distance > payload.radius || device.kind == Item::Smoke {
                    continue;
                }
                let amount = if matches!(payload.status, Some(Affliction::Emp(_))) {
                    u32::MAX
                } else {
                    (payload.damage[0] as f32 * payload.strength(distance)) as u32
                };
                if let Some(owner) = owner {
                    device.damage(owner, amount, &rules);
                }
            }
        }
    }
}

#[test]
fn blast_falloff_keeps_the_full_inner_radius_and_minimum_edge_damage() {
    let mut payload = Payload::new(5., [150, 25]);
    payload.inner = 1.;
    assert_eq!(payload.strength(0.75), 1.);
    assert_eq!(payload.strength(3.), 0.5);
    assert_eq!(payload.strength(5.), 0.);
}
