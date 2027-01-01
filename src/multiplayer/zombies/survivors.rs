use super::{Input, REVIVE_SECONDS, Survival, Survivor, Walker, ordnance};
use crate::{
    access::{DoorBlocker, ZoneAccess},
    assets::GameDefinition,
    environment::{player_solids, solids},
    life::{DamageOutcome, LifeState, ResolvedDamage, ReviveRestoration, Vitality},
    movement::physics::{SurfaceFlags, Traction},
    movement::{Mobility, SprintState},
    multiplayer::{
        combat::{MovementModifiers, step_player},
        network::MAX_ZOMBIES_PLAYERS,
    },
    origins::{ContentId, InteractionAction, WeaponDelivery},
    player_health::Recovery,
    weapons::{self, WeaponEmission},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::fmt::Write;

pub(super) fn hurt(
    life: &mut Vitality,
    recovery: &mut Recovery,
    game: &GameDefinition,
    amount: u32,
) {
    let Ok(damage) = ResolvedDamage::new(amount) else {
        return;
    };
    let before = life.current().unwrap_or_default();
    if let Ok(DamageOutcome::Hurt { after, .. } | DamageOutcome::Downed { after, .. }) =
        life.apply(damage)
    {
        recovery.hit(before, after, life.maximum(), &game.player_health);
    }
}

pub(super) fn movement(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut survival: ResMut<Survival>,
    goo: Option<Res<crate::maps::dierise::Goo>>,
    slide: MoveAndSlide,
    mut players: Query<(
        Entity,
        &mut Survivor,
        &Input,
        &mut Transform,
        &Collider,
        &mut SprintState,
        &mut Mobility,
        &mut Vitality,
        &mut Recovery,
    )>,
) {
    if survival.over {
        return;
    }
    for (
        entity,
        mut survivor,
        input,
        mut pose,
        collider,
        mut sprint,
        mut mobility,
        mut life,
        mut recovery,
    ) in &mut players
    {
        if life.state() != LifeState::Standing {
            continue;
        }
        let survivor = &mut *survivor;
        let mut modifiers = MovementModifiers::new(entity);
        if let Some(weapon) = survivor.inventory.definition(&game.content.weapons) {
            modifiers.apply_weapon(weapon, survivor.inventory.ads);
        }
        let old_height = survivor.player.height;
        let feet = pose.translation - Vec3::Y * old_height * 0.5;
        let wet = goo.as_deref().is_some_and(|f| f.wet_at(feet));
        if wet {
            modifiers.traction = Traction::Goo;
            if !survivor.goo_contact && survivor.player.grounded {
                survival.ordnance.contact(None, feet);
            }
        }
        survivor.goo_contact = wet;
        let mut bounds = collider.clone();
        let (landing, _) = step_player(
            &mut survivor.player,
            &mut pose,
            &mut bounds,
            &mut sprint,
            &mut mobility,
            &mut survivor.inventory,
            input.0,
            survivor.previous,
            &game.tuning,
            time.delta(),
            &slide,
            &player_solids([entity]),
            modifiers,
        );
        if old_height != survivor.player.height {
            commands.entity(entity).insert(bounds);
        }
        let percent = if pose.translation.y < -100. {
            100
        } else {
            landing.map_or(0, |l| l.damage_percent)
        };
        if percent > 0 {
            let amount = (life.maximum() * percent).div_ceil(100);
            hurt(&mut life, &mut recovery, &game, amount);
        }
    }
}

enum Purchase {
    Pack,
    Door {
        connection: ContentId,
        price: u32,
    },
    Gun {
        index: usize,
        price: u32,
        ammo_price: u32,
    },
}

struct Site {
    point: Vec3,
    reach_squared: f32,
    purchase: Purchase,
}

// Only door access and the player's inventory change during a match.
pub(super) struct PurchaseSites(Vec<Site>);

impl FromWorld for PurchaseSites {
    fn from_world(world: &mut World) -> Self {
        let game = world.resource::<GameDefinition>();
        let content = &game.content;
        let mut sites = Vec::new();
        if game.map == crate::maps::MapId::DeadAir
            && let Some(layout) = &game.stations
        {
            sites.push(Site {
                point: Vec3::from_array(layout.pack.position) + Vec3::Y,
                reach_squared: 2.1_f32.powi(2),
                purchase: Purchase::Pack,
            });
        }
        for site in &content.interactions {
            let purchase = match &site.action {
                InteractionAction::Door { connection, price } => Purchase::Door {
                    connection: connection.clone(),
                    price: *price,
                },
                InteractionAction::Weapon {
                    weapon,
                    price,
                    ammo_price,
                } => {
                    // Survival traces shots. A mine or grenade must never be
                    // sold into a gun slot and fired as a hitscan weapon.
                    let Some(index) = content.weapons.iter().position(|gun| {
                        gun.id == *weapon && gun.mechanics.delivery == WeaponDelivery::Hitscan
                    }) else {
                        continue;
                    };
                    let gun = &content.weapons[index];
                    Purchase::Gun {
                        index,
                        price: *price,
                        ammo_price: crate::interactions::wall_cost(
                            *price,
                            *ammo_price,
                            false,
                            Some(gun),
                        ),
                    }
                }
                _ => continue,
            };
            if let Some(placement) = content.placement(&site.placement) {
                sites.push(Site {
                    point: Vec3::from_array(placement.position),
                    reach_squared: site.reach * site.reach,
                    purchase,
                });
            }
        }
        Self(sites)
    }
}

pub(super) fn interact(
    mut commands: Commands,
    game: Res<GameDefinition>,
    sites: Local<PurchaseSites>,
    mut access: ResMut<ZoneAccess>,
    mut survival: ResMut<Survival>,
    layout: Option<Res<ordnance::Layout>>,
    time: Option<Res<Time<Fixed>>>,
    blockers: Query<(Entity, &DoorBlocker)>,
    mut players: Query<(&mut Survivor, &Vitality, &Input, &Transform)>,
) {
    if survival.over {
        return;
    }
    let content = &game.content;
    let mut downed = [None; MAX_ZOMBIES_PLAYERS as usize];
    for (s, life, _, pose) in &players {
        if life.state() == LifeState::Downed {
            downed[s.id as usize] = Some(pose.translation);
        }
    }
    for (mut survivor, life, input, pose) in &mut players {
        survivor.prompt.clear();
        if life.state() != LifeState::Standing {
            survival.workbench.cancel(survivor.id);
            if life.state() == LifeState::HumanTerminal {
                survival.workbench.release(survivor.id);
            }
            continue;
        }
        if downed
            .iter()
            .flatten()
            .any(|p| pose.translation.distance(*p) <= game.tuning.use_radius)
        {
            survivor.prompt.push_str("Hold to revive teammate");
            survival.workbench.cancel(survivor.id);
            continue;
        }
        let pressed = input.0.interact && !survivor.previous.interact;
        let feet = pose.translation - Vec3::Y * survivor.player.height * 0.5;
        if let Some(layout) = layout.as_deref()
            && survival.workbench.interact(
                &game,
                layout,
                &mut survivor,
                feet,
                input.0.interact,
                time.as_deref().map_or(0., |t| t.delta_secs()),
            )
        {
            continue;
        }
        let closest = sites
            .0
            .iter()
            .filter_map(|site| {
                if let Purchase::Door { connection, .. } = &site.purchase
                    && access.opened(connection)
                {
                    return None;
                }
                let near = feet.with_y(site.point.y.clamp(feet.y, feet.y + survivor.player.height));
                let distance = site.point.distance_squared(near);
                (distance <= site.reach_squared).then_some((distance, &site.purchase))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, action)) = closest else { continue };
        match action {
            Purchase::Pack => {
                // Replace the active slot atomically on the host. A shared
                // tray could otherwise hand a deposit to a different player.
                let Some(upgrade) = survivor
                    .inventory
                    .definition(&content.weapons)
                    .and_then(|gun| gun.upgraded.as_ref())
                    .and_then(|id| content.weapon(id))
                    .filter(|gun| gun.mechanics.delivery == WeaponDelivery::Hitscan)
                else {
                    survivor.prompt.push_str("No upgrade available");
                    continue;
                };
                write!(survivor.prompt, "Pack-a-Punch  {}  [5000]", upgrade.name).unwrap();
                let slot = survivor.inventory.active_slot();
                if pressed
                    && survivor.points >= 5000
                    && survivor.inventory.replace(slot, upgrade).is_ok()
                {
                    survivor.points -= 5000;
                }
            }
            Purchase::Gun {
                index,
                price,
                ammo_price,
            } => {
                let gun = &content.weapons[*index];
                let owned = survivor.inventory.owned_ids().any(|id| *id == gun.id);
                let cost = if owned { *ammo_price } else { *price };
                let suffix = if owned { " ammo" } else { "" };
                write!(survivor.prompt, "Buy {}{suffix}  [{cost}]", gun.name).unwrap();
                if !pressed || survivor.points < cost {
                    continue;
                }
                let bought = if owned {
                    survivor.inventory.refill_weapon(gun)
                } else {
                    survivor.inventory.receive(gun).is_ok()
                };
                if bought {
                    survivor.points -= cost;
                }
            }
            Purchase::Door { connection, price } => {
                write!(survivor.prompt, "Open door  [{price}]").unwrap();
                if !pressed || survivor.points < *price || !access.unlock(&game, connection) {
                    continue;
                }
                survivor.points -= price;
                let access = &mut *access;
                access.active.clone_from(&access.reachable);
                for (entity, blocker) in &blockers {
                    if access.opened(&blocker.0) {
                        commands.entity(entity).try_despawn();
                    }
                }
            }
        }
    }
}

pub(super) fn shoot(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    spatial: SpatialQuery,
    mut survival: ResMut<Survival>,
    mut players: Query<
        (
            &mut Survivor,
            &Vitality,
            &Input,
            &Transform,
            &SprintState,
            &Mobility,
        ),
        Without<Walker>,
    >,
    mut enemies: ordnance::Victims,
    surfaces: Query<&SurfaceFlags>,
) {
    if survival.over {
        return;
    }
    let weapons = &game.content.weapons;
    for (mut survivor, life, input, pose, sprint, mobility) in &mut players {
        let survivor = &mut *survivor;
        let prev = std::mem::replace(&mut survivor.previous, input.0);
        if life.state() != LifeState::Standing {
            continue;
        }
        let inventory = &mut survivor.inventory;
        if input.0.alternate
            && !prev.alternate
            && !mobility.busy()
            && let Some(weapon) = inventory.definition(weapons)
        {
            inventory.toggle_zoom(weapon);
        }
        let intent = input.0.weapon_intent(
            prev,
            inventory.dual_wielding(),
            sprint.sprinting,
            mobility.busy(),
        );
        let events = inventory.tick(time.delta_secs(), intent, weapons);
        let player = &survivor.player;
        inventory.update_spread(
            player,
            input.0.movement != [0.; 2],
            game.tuning.walk_speed,
            time.delta_secs(),
            weapons,
        );
        for event in events {
            let weapon = match event {
                WeaponEmission::Melee => None,
                WeaponEmission::Shot(id) => {
                    let Some(weapon) = weapons.iter().find(|weapon| weapon.id == id) else {
                        continue;
                    };
                    Some(weapon)
                }
                _ => continue,
            };
            let origin = player.eye(pose);
            let aim = Quat::from_rotation_y(player.yaw) * Quat::from_rotation_x(player.pitch);
            let range = weapon.map_or(1.8, |gun| gun.mechanics.range);
            let filter = solids([]);
            let directions =
                inventory.attack_directions(aim, player.eye_height, weapon, inventory.sequence);
            let mut source = None;
            for direction in directions {
                if let Some(gun) = weapon
                    && gun.mechanics.delivery == WeaponDelivery::Projectile
                {
                    if matches!(
                        gun.id.0.as_str(),
                        "weapon.slipgun_zm" | "weapon.slipgun_upgraded_zm"
                    ) {
                        survival.ordnance.fire(
                            survivor.id,
                            gun,
                            origin,
                            origin + *direction * range.max(1.),
                            Some(inventory),
                        );
                    }
                    break;
                }
                let solid = spatial.cast_ray(origin, direction, range, true, &filter);
                let limit = solid.map_or(range, |hit| hit.distance);
                let target = ordnance::nearest(&enemies, origin, direction, limit);
                let end = origin + *direction * target.map_or(limit, |(_, _, hit)| hit.distance);
                let mut secondary = Vec::new();
                if source.is_none()
                    && let Some(gun) = weapon
                {
                    let shot =
                        survival
                            .ordnance
                            .fire(survivor.id, gun, origin, end, Some(inventory));
                    if let Some((_, id, _)) = target {
                        survival
                            .ordnance
                            .impact(&shot, Some(id), end, -*direction, 7);
                    } else if let Some(hit) = solid {
                        let material = surfaces
                            .get(hit.entity)
                            .map_or(0, |f| ((f.0 >> 20) & 0x1f) as u8);
                        survival
                            .ordnance
                            .impact(&shot, None, end, hit.normal, material);
                    }
                    if target.is_some() || solid.is_some() {
                        secondary = survival.ordnance.discharge(
                            &shot,
                            gun,
                            origin,
                            end,
                            target.map(|(entity, ..)| entity),
                            &spatial,
                            &enemies,
                        );
                    }
                    source = Some(shot);
                }
                let direct = target.map(|(entity, walker, hit)| ordnance::Hit {
                    entity,
                    walker,
                    point: end,
                    region: hit.region,
                    amount: weapon.map_or(game.tuning.melee_damage, |gun| {
                        weapons::damage_at(gun, hit.distance, hit.region)
                    }),
                });
                // Resolve the bullet first to preserve headshot credit. A
                // lethal direct hit cannot award a second kill for the splash.
                for hit in direct.into_iter().chain(secondary) {
                    let Ok(damage) = ResolvedDamage::new(hit.amount) else {
                        continue;
                    };
                    let Ok((_, _, pose, _, mut life)) = enemies.get_mut(hit.entity) else {
                        continue;
                    };
                    let points = match life.apply(damage) {
                        Ok(DamageOutcome::ActorDied { .. }) => {
                            if let Some(shot) = &source {
                                survival.ordnance.kill(shot, hit.walker, hit.point, 0);
                            }
                            commands.entity(hit.entity).despawn();
                            survival.remaining = survival.remaining.saturating_sub(1);
                            survivor.kills = survivor.kills.saturating_add(1);
                            let round = survival.round;
                            let bounty = survival
                                .salvage
                                .as_mut()
                                .map_or(0, |team| team.kill(round, hit.region, pose.translation));
                            game.tuning.zombie_kill_points(hit.region, weapon.is_none()) + bounty
                        }
                        Ok(DamageOutcome::Hurt { .. }) => game.tuning.combat_points[0],
                        _ => 0,
                    };
                    survivor.points = survivor.points.saturating_add(points);
                }
            }
        }
    }
}

pub(super) fn revive(
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut survival: ResMut<Survival>,
    mut players: Query<(
        Entity,
        &mut Survivor,
        &Input,
        &Transform,
        &mut Vitality,
        &mut Recovery,
    )>,
) {
    if players.is_empty() || survival.over {
        return;
    }
    let mut helpers = [None; MAX_ZOMBIES_PLAYERS as usize];
    let mut standing = false;
    for (entity, s, input, pose, life, _) in &players {
        if life.state() == LifeState::Standing {
            standing = true;
            if input.0.interact {
                helpers[s.id as usize] = Some((entity, pose.translation));
            }
        }
    }
    if !standing {
        survival.over = true;
        survival.intermission = 10.;
        for (_, _, _, _, mut life, _) in &mut players {
            let _ = life.kill_human();
        }
        return;
    }
    for (entity, mut s, _, pose, mut life, mut recovery) in &mut players {
        let Some(episode) = life.downed_episode() else {
            continue;
        };
        let helper = helpers
            .iter_mut()
            .filter(|p| {
                p.is_some_and(|(_, pos)| pos.distance(pose.translation) <= game.tuning.use_radius)
            })
            .min_by_key(|p| p.unwrap().0)
            .and_then(Option::take)
            .map(|v| v.0);
        if let Some(token) = life.teammate_revive()
            && Some(token.reviver()) != helper
        {
            life.cancel_revive(entity, token)
                .expect("Active teammate attempt");
            s.revive = 0.;
        }
        if let Some(reviver) = helper {
            let token = life.teammate_revive().unwrap_or_else(|| {
                life.begin_revive(entity, reviver, episode)
                    .expect("Standing teammate assisting a downed survivor")
            });
            s.revive += time.delta_secs();
            if s.revive + 1e-5 >= REVIVE_SECONDS {
                let restore = ReviveRestoration::full(life.maximum());
                life.complete_revive(entity, token, restore)
                    .expect("Active teammate attempt");
                *recovery = Recovery::default();
                recovery.immunity = 1.;
                s.revive = 0.;
                s.downed = 0.;
            }
        } else {
            s.downed += time.delta_secs();
            if s.downed >= super::DOWNED_SECONDS
                && let Ok(expiry) = life.downed_expiry(entity)
            {
                let _ = life.expire_downed(entity, expiry);
            }
        }
    }
}
