use super::{Remote, Streak, Support};
use crate::{
    access::ZoneAccess,
    environment::solids,
    hit_regions::{self, RayTargets},
    life::Vitality,
    multiplayer::{
        combat::{
            CommandsForTick, Soldier,
            damage::{Affliction, Impact},
            equipment::{Blast, Device, Item, hostile},
            health,
            presentation::Effect,
        },
        rules::{KillCause, MatchRules, Phase},
    },
    navigation::Navigation,
    player::Player,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

#[derive(Clone, Copy)]
pub(in crate::multiplayer::combat) struct Contact {
    entity: Entity,
    id: u32,
    position: Vec3,
    immune: bool,
}

fn clear(query: &SpatialQuery, start: Vec3, end: Vec3) -> bool {
    let delta = end - start;
    Dir3::new(delta).map_or(true, |direction| {
        query
            .cast_ray(start, direction, delta.length(), true, &solids([]))
            .is_none()
    })
}

fn target(
    device: &Device,
    enemies: &[Contact],
    rules: &MatchRules,
    query: &SpatialQuery,
    forward: Vec3,
    cutoff: f32,
    range: f32,
    require_sight: bool,
) -> Option<Contact> {
    let mut best = None;
    let mut distance = range * range;
    for &contact in enemies {
        let delta = contact.position - device.position;
        let d = delta.length_squared();
        if d >= distance
            || !hostile(rules, device.owner, contact.id)
            || (contact.immune && device.kind != Item::Dog)
            || forward.dot(delta.normalize_or_zero()) < cutoff
            || (require_sight && !clear(query, device.position, contact.position))
        {
            continue;
        }
        best = Some(contact);
        distance = d;
    }
    best
}

fn explode(device: &Device, point: Vec3, radius: f32, blasts: &mut MessageWriter<Blast>) {
    let mut blast = Blast::new(device.owner, point, radius, [250, 25]);
    blast.cause = KillCause::Streak;
    blasts.write(blast);
}

fn walk(device: &mut Device, displacement: Vec3, query: &SpatialQuery) {
    let next = device.position + displacement.with_y(0.);
    if !clear(query, device.position, next) {
        return;
    }
    let height = match device.kind {
        Item::Car => 0.17,
        Item::Dog => 0.45,
        _ => 0.52,
    };
    let above = next + Vec3::Y * 0.46;
    if let Some(floor) = query.cast_ray(above, Dir3::NEG_Y, 3.5, true, &solids([])) {
        device.position = above - Vec3::Y * (floor.distance - height);
    }
}

fn ground_pursuit(
    device: &mut Device,
    support: &mut Support,
    goal: Vec3,
    paths: Option<&mut Navigation>,
    access: &ZoneAccess,
    query: &SpatialQuery,
    dt: f32,
) {
    let ground = device.position - Vec3::Y * 0.45;
    support.next_route -= dt;
    if support.next_route <= 0. {
        support.next_route = 0.23;
        support.waypoint = if let Some(paths) = paths
            && !clear(query, device.position, goal)
        {
            Some(
                paths.chase_destination(ground, goal, support.waypoint, access, false, |point| {
                    !clear(query, device.position, point + Vec3::Y * 0.45)
                }),
            )
        } else {
            None
        };
    }
    let heading = (support.waypoint.unwrap_or(goal) - ground)
        .with_y(0.)
        .normalize_or_zero();
    let speed = if device.kind == Item::Dog { 8. } else { 4. };
    device.forward = heading;
    walk(device, heading * speed * dt, query);
}

fn aimed(
    origin: Vec3,
    direction: Dir3,
    controller: Entity,
    targets: &RayTargets<With<Player>>,
    query: &SpatialQuery,
) -> (Vec3, Option<Entity>) {
    if let Some(hit) = hit_regions::cast(targets, query, controller, origin, direction, 250.) {
        return (origin + *direction * hit.hit.distance, Some(hit.target));
    }
    let distance = query
        .cast_ray(origin, direction, 250., true, &solids([]))
        .map_or(250., |hit| (hit.distance - 0.1).max(0.));
    (origin + *direction * distance, None)
}

fn remote(
    entity: Entity,
    device: &mut Device,
    support: &mut Support,
    streak: Streak,
    driver: Entity,
    soldier: &mut Soldier,
    player: &Player,
    input: &CommandsForTick,
    query: &SpatialQuery,
    targets: &RayTargets<With<Player>>,
    dt: f32,
    effects: &mut MessageWriter<Effect>,
    impacts: &mut MessageWriter<Impact>,
    blasts: &mut MessageWriter<Blast>,
) {
    let (now, prev) = (input.current, input.previous);
    if soldier.jammed() || (now.interact && !prev.interact && device.age > 0.3) {
        support.pilot = false;
        if streak != Streak::Tank {
            device.health = 0;
        }
        return;
    }
    let mut camera = Remote {
        prop: entity.to_bits(),
        position: device.position,
        tilt: match streak {
            Streak::Hellstorm => -1.03,
            Streak::Vtol | Streak::Lodestar => -0.75,
            _ => 0.,
        },
    };
    let rotation = camera.rotation(player);
    let forward = rotation * Vec3::NEG_Z;
    let direction = Dir3::new(forward).unwrap_or(Dir3::NEG_Z);
    let movement = Quat::from_rotation_y(player.yaw)
        * Vec3::new(now.movement[0], 0., -now.movement[1]).clamp_length_max(1.);
    device.forward = forward;
    let fire = now.fire && device.age > 0.25 && device.pulse <= 0.;
    match streak {
        Streak::Car => {
            walk(
                device,
                movement * dt * if now.sprint { 13. } else { 8. },
                query,
            );
            if fire || device.lifetime - device.age < dt {
                explode(device, device.position, 6., blasts);
                device.health = 0;
            }
        }
        Streak::Hellstorm => {
            let step = 15. * dt;
            let next = device.position + forward * step;
            if fire || !clear(query, device.position, next) || device.lifetime - device.age < dt {
                let (hit, _) = aimed(device.position, direction, driver, targets, query);
                explode(device, hit, 8., blasts);
                if fire {
                    for index in 0..4 {
                        let offset =
                            Quat::from_rotation_y(index as f32 * std::f32::consts::FRAC_PI_2)
                                * Vec3::X;
                        let below = super::drop_target(
                            query,
                            hit + offset * 5. + Vec3::Y * 3.,
                            Vec3::NEG_Y,
                            4.,
                        );
                        explode(device, below, 4.5, blasts);
                    }
                }
                device.health = 0;
            } else {
                device.position = next;
            }
        }
        Streak::Dragonfire | Streak::Tank | Streak::Vtol | Streak::Lodestar => {
            if streak == Streak::Tank {
                walk(device, movement * dt * 4., query);
            } else {
                let vertical = (now.jump as i8 - now.crouch as i8) as f32;
                let velocity = if streak == Streak::Dragonfire {
                    rotation * Vec3::new(now.movement[0], vertical, -now.movement[1])
                } else {
                    movement
                };
                let next = device.position + velocity.clamp_length_max(1.) * dt * 8.;
                if (next.y - support.anchor.y).abs() < 55. && clear(query, device.position, next) {
                    device.position = next;
                }
            }
            if fire {
                let (end, target) = aimed(device.position, direction, driver, targets, query);
                device.pulse = match streak {
                    Streak::Lodestar => 1.5,
                    Streak::Vtol => 0.14,
                    _ => 0.09,
                };
                if streak == Streak::Lodestar
                    || (matches!(streak, Streak::Vtol | Streak::Tank) && now.ads)
                {
                    explode(
                        device,
                        end,
                        if streak == Streak::Lodestar { 7.5 } else { 4. },
                        blasts,
                    );
                    device.pulse = device.pulse.max(0.7);
                } else if let Some(target) = target {
                    impacts.write(Impact::hit(
                        target,
                        device.owner,
                        device.position,
                        45,
                        KillCause::Streak,
                    ));
                }
                effects.write(Effect::Tracer {
                    origin: device.position + forward * 0.4,
                    end,
                });
            }
        }
        _ => {}
    }
    if device.health > 0 {
        camera.position = device.position;
        soldier.status.remote = Some(camera);
    }
}

pub(in crate::multiplayer::combat) fn advance(
    time: Res<Time<Fixed>>,
    rules: Res<MatchRules>,
    query: SpatialQuery,
    targets: RayTargets<With<Player>>,
    mut paths: Option<ResMut<Navigation>>,
    access: Local<ZoneAccess>,
    mut devices: Query<(Entity, &mut Device, &mut Support)>,
    mut players: Query<(
        Entity,
        &mut Soldier,
        &Player,
        &Transform,
        &Vitality,
        &CommandsForTick,
    )>,
    mut contacts: Local<Vec<Contact>>,
    mut effects: MessageWriter<Effect>,
    mut impacts: MessageWriter<Impact>,
    mut blasts: MessageWriter<Blast>,
) {
    contacts.clear();
    let active = rules.phase == Phase::Playing && !devices.is_empty();
    for (entity, mut soldier, _, pose, life, _) in &mut players {
        if soldier.remote_camera() {
            soldier.status.remote = None;
        }
        if active && health(life) > 0 {
            contacts.push(Contact {
                entity,
                id: soldier.id,
                position: pose.translation,
                immune: soldier.loadout.has_perk("blind_eye"),
            });
        }
    }
    if !active {
        return;
    }
    let dt = time.delta_secs();
    for (entity, mut unit, mut task) in &mut devices {
        let device = &mut *unit;
        let support = &mut *task;
        let Some(streak) = device.streak else {
            continue;
        };
        if device.health == 0 || device.age >= device.lifetime {
            continue;
        }
        let owner = device.owner;
        if support.pilot {
            if let Some((driver, mut soldier, player, _, life, input)) = players
                .iter_mut()
                .find(|(_, soldier, ..)| soldier.id == owner)
                && health(life) > 0
            {
                remote(
                    entity,
                    device,
                    support,
                    streak,
                    driver,
                    &mut soldier,
                    player,
                    input,
                    &query,
                    &targets,
                    dt,
                    &mut effects,
                    &mut impacts,
                    &mut blasts,
                );
                continue;
            }
            support.pilot = false;
            if streak != Streak::Tank {
                device.health = 0;
                continue;
            }
        }
        match streak {
            Streak::Uav | Streak::Counter | Streak::Satellite => {
                let orbit = Quat::from_rotation_y(device.age * 0.35);
                if streak != Streak::Satellite {
                    device.position = support.anchor + Vec3::Y * 35. + orbit * Vec3::X * 27.;
                    device.forward = orbit * Vec3::NEG_Z;
                }
                if device.pulse > 0. {
                    continue;
                }
                device.pulse = 0.3;
                for (_, mut soldier, ..) in &mut players {
                    let enemy = hostile(&rules, owner, soldier.id);
                    match streak {
                        Streak::Uav if !enemy => soldier.status.radar = 0.45,
                        Streak::Satellite if !enemy => soldier.status.satellite = 0.45,
                        Streak::Counter if enemy => soldier.status.counter_radar = 0.45,
                        _ => {}
                    }
                }
            }
            Streak::Package | Streak::Tank
                if device.position.y > support.target.y + 0.24 && device.age < 2. =>
            {
                device.position.y = (device.position.y - dt * 10.).max(support.target.y + 0.24);
            }
            Streak::Sentry | Streak::Guardian => {
                if device.pulse > 0. {
                    continue;
                }
                let microwave = streak == Streak::Guardian;
                let range = if microwave { 11. } else { 45. };
                let Some(contact) = target(
                    device,
                    &contacts,
                    &rules,
                    &query,
                    device.forward,
                    if microwave { 0.82 } else { 0.28 },
                    range,
                    true,
                ) else {
                    device.pulse = 0.12;
                    continue;
                };
                device.pulse = if microwave { 0.25 } else { 0.12 };
                let mut hit = Impact::hit(
                    contact.entity,
                    owner,
                    device.position,
                    if microwave { 15 } else { 32 },
                    KillCause::Streak,
                );
                if microwave {
                    hit.status = Some(Affliction::Concussion(0.45));
                } else {
                    effects.write(Effect::Tracer {
                        origin: device.position,
                        end: contact.position,
                    });
                }
                impacts.write(hit);
            }
            Streak::Hunter | Streak::Swarm | Streak::Hellstorm => {
                if device.pulse > 0. {
                    continue;
                }
                let victim = target(
                    device,
                    &contacts,
                    &rules,
                    &query,
                    Vec3::ZERO,
                    -1.,
                    150.,
                    true,
                );
                let goal = victim.map_or_else(
                    || {
                        if streak == Streak::Hellstorm {
                            support.target
                        } else {
                            device.position + device.forward * 5. + Vec3::Y * 2.5
                        }
                    },
                    |v| v.position,
                );
                let offset = goal - device.position;
                device.forward = offset.normalize_or_zero();
                let step = 24. * dt;
                let next = device.position + device.forward * step;
                if offset.length_squared() < (step + 0.6).powi(2)
                    || !clear(&query, device.position, next)
                {
                    explode(device, device.position, 5.5, &mut blasts);
                    device.health = 0;
                } else {
                    device.position = next;
                }
            }
            Streak::Lightning | Streak::Warthog => {
                let lightning = streak == Streak::Lightning;
                let stride = if lightning {
                    device.age
                } else {
                    device.age % 4.5
                };
                device.position =
                    support.target + Vec3::Y * 16. + device.forward * (stride * 32. - 48.);
                if device.pulse > 0. {
                    continue;
                }
                if lightning {
                    let side = Vec3::Y.cross(device.forward);
                    for offset in [-1., 0., 1.] {
                        let goal = support.target + side * offset * 6.;
                        let hit = super::drop_target(&query, goal + Vec3::Y * 5., Vec3::NEG_Y, 6.);
                        explode(device, hit, 6., &mut blasts);
                    }
                    device.pulse = device.lifetime;
                } else if (0.7..2.5).contains(&stride) {
                    let hit = super::drop_target(&query, device.position, Vec3::NEG_Y, 24.);
                    explode(device, hit, 4.5, &mut blasts);
                    device.pulse = 0.18;
                }
            }
            Streak::Car | Streak::Dogs | Streak::Tank => {
                if streak == Streak::Tank
                    && device.age > 0.2
                    && let Some((_, _, _, _, _, command)) =
                        players.iter().find(|(_, s, ..)| s.id == owner)
                    && command.current.streak.is_some()
                    && command.current.streak != command.previous.streak
                    && rules.player(owner).is_some_and(|player| {
                        command
                            .current
                            .streak
                            .and_then(|index| player.streaks.get(index))
                            .is_some_and(|id| id == streak.id())
                    })
                {
                    support.pilot = true;
                    continue;
                }
                let Some(contact) = target(
                    device,
                    &contacts,
                    &rules,
                    &query,
                    Vec3::ZERO,
                    -1.,
                    150.,
                    false,
                ) else {
                    continue;
                };
                let distance = device.position.distance(contact.position);
                let visible = clear(&query, device.position, contact.position);
                if !visible || distance > if streak == Streak::Tank { 9. } else { 1.2 } {
                    ground_pursuit(
                        device,
                        support,
                        contact.position,
                        paths.as_deref_mut(),
                        &access,
                        &query,
                        dt,
                    );
                }
                if !visible || device.pulse > 0. {
                    continue;
                }
                match streak {
                    Streak::Car if distance < 2. => {
                        explode(device, device.position, 6., &mut blasts);
                        device.health = 0;
                    }
                    Streak::Dogs if distance < 1.5 => {
                        impacts.write(Impact::hit(
                            contact.entity,
                            owner,
                            device.position,
                            140,
                            KillCause::Streak,
                        ));
                        device.pulse = 1.2;
                    }
                    Streak::Tank if distance < 30. => {
                        impacts.write(Impact::hit(
                            contact.entity,
                            owner,
                            device.position,
                            36,
                            KillCause::Streak,
                        ));
                        effects.write(Effect::Tracer {
                            origin: device.position,
                            end: contact.position,
                        });
                        device.pulse = 0.12;
                    }
                    _ => {}
                }
            }
            Streak::Chopper
            | Streak::Escort
            | Streak::Vtol
            | Streak::Lodestar
            | Streak::Dragonfire => {
                let escort = streak == Streak::Escort;
                if escort && let Some(driver) = contacts.iter().find(|contact| contact.id == owner)
                {
                    support.anchor = driver.position;
                }
                let orbit = Quat::from_rotation_y(device.age * 0.45);
                device.position = support.anchor
                    + Vec3::Y * if escort { 6. } else { 17. }
                    + orbit * Vec3::X * if escort { 4. } else { 14. };
                device.forward = orbit * Vec3::NEG_Z;
                if device.pulse > 0. {
                    continue;
                }
                device.pulse = 0.16;
                if let Some(victim) = target(
                    device,
                    &contacts,
                    &rules,
                    &query,
                    Vec3::ZERO,
                    -1.,
                    65.,
                    true,
                ) {
                    if streak == Streak::Lodestar {
                        explode(device, victim.position, 7.5, &mut blasts);
                        device.pulse = 1.6;
                    } else {
                        impacts.write(Impact::hit(
                            victim.entity,
                            owner,
                            device.position,
                            33,
                            KillCause::Streak,
                        ));
                        effects.write(Effect::Tracer {
                            origin: device.position,
                            end: victim.position,
                        });
                    }
                }
            }
            Streak::Package | Streak::DeathMachine | Streak::WarMachine | Streak::Emp => {}
        }
    }
}
