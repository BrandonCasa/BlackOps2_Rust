use super::{
    Battle, CommandsForTick, Soldier,
    damage::Impact,
    equipment::{self, Device, Item, Throw},
    health,
    presentation::Effect,
};
use crate::{
    hit_regions::{self, PenetrationSurfaces, RayTargets},
    life::Vitality,
    movement::{Mobility, MotionFeedback, SprintState},
    multiplayer::{
        arsenal,
        rules::{KillCause, MatchRules, Mode, Phase},
    },
    origins::WeaponDelivery,
    player::Player,
    weapons::{self, WeaponEmission, WeaponIntent, WeaponInventory},
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

pub(super) fn fire(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    battle: Res<Battle>,
    mut rules: ResMut<MatchRules>,
    targets: RayTargets<With<Player>>,
    surfaces: PenetrationSurfaces,
    query: SpatialQuery,
    mut impacts: MessageWriter<Impact>,
    mut effects: MessageWriter<Effect>,
    mut devices: Query<(Entity, &mut Device)>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        &mut WeaponInventory,
        &mut Soldier,
        &CommandsForTick,
        &SprintState,
        &Mobility,
        &mut MotionFeedback,
        &Throw,
        &Vitality,
    )>,
) {
    if rules.phase != Phase::Playing {
        return;
    }
    let dt = time.delta_secs();
    for (
        entity,
        player,
        pose,
        mut inventory,
        mut soldier,
        controls,
        sprint,
        mobility,
        mut feedback,
        throwing,
        life,
    ) in &mut players
    {
        if health(life) == 0 {
            continue;
        }
        let (now, previous) = (controls.current, controls.previous);
        let suspended = throwing.busy() || mobility.busy() || soldier.remote_camera();
        let Some(weapon) = inventory.definition(&soldier.weapons) else {
            continue;
        };
        if now.alternate && !previous.alternate && !suspended {
            if inventory.ads > 0.5
                && weapon
                    .attachments
                    .get(inventory.attachment())
                    .is_some_and(|a| a.ads_fov.len() > 1)
            {
                inventory.toggle_zoom(weapon);
            } else {
                inventory.toggle_staff_mode(&soldier.weapons);
            }
        }
        let dual = weapon.dual_weapon.is_some();
        let hand_weapon = weapon.mechanics.delivery == WeaponDelivery::Melee;
        let melee = (now.melee && !previous.melee) || (hand_weapon && now.fire && !previous.fire);
        let sprint_out = weapon.mechanics.sprint_seconds[2];
        let requires_lock = weapon.id.0 == "weapon.fhj18_mp";
        let can_lock = requires_lock || weapon.id.0 == "weapon.smaw_mp";
        if sprint.sprinting {
            let recovery = if soldier.loadout.has_perk("dexterity") {
                0.5
            } else {
                1.
            };
            soldier.status.sprint_out = sprint_out * recovery;
        }
        let was_sprinting = soldier.status.sprint_out > 0.;
        soldier.status.sprint_out = (soldier.status.sprint_out - dt).max(0.);
        let eye = player.eye(pose);
        let aim = feedback.aim_rotation(player);
        let locked = if now.ads && can_lock {
            let forward = aim * Vec3::NEG_Z;
            devices
                .iter()
                .filter(|(_, device)| {
                    device.health > 0
                        && (device.kind.airborne() || device.kind == Item::Tank)
                        && equipment::hostile(&rules, soldier.id, device.owner)
                })
                .filter_map(|(id, device)| {
                    let delta = device.position - eye;
                    let direction = Dir3::new(delta).ok()?;
                    let dot = direction.dot(forward);
                    (dot > 0.96
                        && query
                            .cast_ray(
                                eye,
                                direction,
                                delta.length(),
                                true,
                                &crate::environment::solids([]),
                            )
                            .is_none())
                    .then_some((id, dot))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(entity, _)| entity)
        } else {
            None
        };
        soldier.status.locked = locked.map(Entity::to_bits);
        let ready =
            !hand_weapon && soldier.status.sprint_out == 0. && (!requires_lock || locked.is_some());
        let intent = WeaponIntent {
            suspended,
            sprint: sprint.sprinting,
            pressed: ready && now.fire && (!previous.fire || was_sprinting),
            held: ready && now.fire,
            secondary_pressed: ready && dual && now.ads && (!previous.ads || was_sprinting),
            secondary_held: ready && dual && now.ads,
            reload: now.reload && !previous.reload,
            melee,
            cycle: now.cycle && !previous.cycle,
            slot: now.slot.filter(|_| now.slot != previous.slot),
            ads: now.ads && !dual && !hand_weapon && !sprint.sprinting,
        };
        let events = inventory.tick(dt, intent, &soldier.weapons);
        inventory.update_spread(
            player,
            now.movement != [0.; 2],
            battle.tuning.walk_speed,
            dt,
            &soldier.weapons,
        );
        for event in events {
            let id = soldier.id;
            let shot = match event {
                WeaponEmission::Melee => {
                    let Some(held) = inventory.definition(&soldier.weapons) else {
                        continue;
                    };
                    let blade = if held.mechanics.delivery == WeaponDelivery::Melee {
                        held
                    } else {
                        inventory.melee_definition(&soldier.weapons).unwrap_or(held)
                    };
                    if let Some(hit) = hit_regions::melee(
                        &targets,
                        &query,
                        entity,
                        eye,
                        aim,
                        55. * crate::assets::SOURCE_UNIT_METERS,
                        blade.mechanics.melee_extent,
                    ) {
                        impacts.write(Impact::hit(
                            hit.target,
                            id,
                            eye,
                            blade.damage,
                            KillCause::Melee,
                        ));
                    }
                    continue;
                }
                WeaponEmission::Shot(weapon) if rules.fire(id) => weapon,
                _ => continue,
            };
            let silenced = soldier
                .loadout
                .primary
                .iter()
                .chain(&soldier.loadout.secondary)
                .nth(inventory.active_slot())
                .is_some_and(|gun| gun.has("silencer"));
            if !silenced {
                soldier.status.spotted = 1.2;
            }
            let Some(weapon) = soldier.weapons.iter().find(|weapon| weapon.id == shot) else {
                continue;
            };
            let mechanics = &weapon.mechanics;
            let spread = inventory.spread_angle(weapon, player.eye_height);
            let seed = (id as u64) << 48 ^ battle.tick.wrapping_mul(137) ^ inventory.sequence;
            inventory.shot_spread(weapon);
            feedback.fire(
                weapon,
                &inventory,
                (weapons::sample(seed) * u32::MAX as f32) as u32,
            );
            for pellet in 0..mechanics.pellets.max(1) {
                let direction =
                    weapons::spread_direction(aim, spread, seed.wrapping_add(pellet as u64 * 19));
                if mechanics.delivery == WeaponDelivery::Projectile {
                    equipment::launch(&mut commands, id, weapon, eye, direction, locked);
                    continue;
                }
                let trace = hit_regions::penetrating(
                    &targets,
                    &surfaces,
                    &query,
                    entity,
                    eye,
                    direction,
                    mechanics.range,
                    mechanics.penetration.as_ref(),
                );
                let mut end = trace.distance;
                if let Some((mut device, distance)) = devices
                    .iter_mut()
                    .filter_map(|(_, device)| {
                        device
                            .intersection(eye, direction, end)
                            .map(|t| (device, t))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                {
                    device.damage(id, weapon.damage, &rules);
                    end = distance;
                }
                if pellet == 0 {
                    let left = dual
                        && inventory
                            .active()
                            .is_some_and(|held| held.definition != shot);
                    let side = if left { -0.09 } else { 0.09 };
                    effects.write(Effect::Shot {
                        owner: id,
                        left,
                        flash: !silenced,
                        origin: eye + aim * Vec3::new(side * (1. - inventory.ads), -0.11, -0.55),
                        end: eye + *direction * end,
                    });
                }
                for (hit, scale) in trace.hits {
                    if hit.hit.distance > end {
                        break;
                    }
                    let base = arsenal::damage_at(weapon, hit.hit.distance);
                    let damage = weapons::location_damage(weapon, base, hit.hit.region);
                    let damage = if rules.mode == Mode::OneInTheChamber {
                        100
                    } else {
                        (damage as f32 * scale).max(1.) as u32
                    };
                    let cause = if weapon.id.0 == "weapon.minigun_mp" {
                        KillCause::Streak
                    } else if hit.hit.region.head() {
                        KillCause::Headshot
                    } else {
                        KillCause::Gun
                    };
                    impacts.write(Impact::hit(hit.target, id, eye, damage, cause));
                }
                if let Some(hit) = trace
                    .impacts
                    .iter()
                    .find(|hit| hit.surface != 7 && !hit.exit)
                {
                    effects.write(Effect::Spark {
                        position: hit.point,
                        normal: hit.normal,
                    });
                }
            }
        }
    }
}
