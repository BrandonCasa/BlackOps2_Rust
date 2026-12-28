use super::{
    Battle, CommandsForTick, Control, Soldier,
    equipment::Device,
    health,
    players::{Selection, feet},
};
use crate::{
    access::ZoneAccess,
    environment::{player_solids, solids},
    life::Vitality,
    multiplayer::{
        MatchConfig,
        arsenal::Loadout,
        network::Client,
        rules::{MatchRules, Phase, default_streaks},
    },
    navigation::{Navigation, blocked_walk_turn},
    origins::{FirePattern, WeaponDelivery},
    player::Player,
    weapons::{self, WeaponInventory},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::{
    f32::consts::{PI, TAU},
    sync::OnceLock,
};

#[derive(Component, Default)]
pub(super) struct Bot {
    tracking: Option<Entity>,
    waypoint: Option<Vec3>,
    last_position: Vec3,
    obstruction: f32,
    detour: f32,
    reaction: f32,
}

const ARRIVAL: f32 = 0.28;

impl Bot {
    fn pending_turn(&self, here: Vec3) -> Option<Vec3> {
        // The shared graph lets callers finish a tight turn before following
        // the next link. Release that turn at the same radius we stop walking.
        self.waypoint
            .filter(|point| point.xz().distance_squared(here.xz()) > ARRIVAL * ARRIVAL)
    }
}

impl Bot {
    pub(super) fn selection(index: u8) -> Selection {
        static PRESETS: OnceLock<Vec<Loadout>> = OnceLock::new();
        let classes = PRESETS.get_or_init(Loadout::presets);
        Selection {
            loadout: classes[index as usize % classes.len()].clone(),
            streaks: default_streaks(),
        }
    }
}

pub(super) fn load_paths(
    mut commands: Commands,
    config: Res<MatchConfig>,
    client: Option<Res<Client>>,
) {
    if client.is_some() || config.bots == 0 {
        return;
    }
    let path = config.level_root().join("pathdata.json");
    match std::fs::read(&path)
        .map_err(|err| err.to_string())
        .and_then(|bytes| Navigation::from_walkable_paths(&bytes))
    {
        Ok(paths) => {
            commands.insert_resource(paths);
        }
        Err(err) => error!("Could not load bot navigation {}: {err}", path.display()),
    }
}

fn angles(delta: Vec3) -> Vec2 {
    Vec2::new(
        (-delta.x).atan2(-delta.z),
        delta.y.atan2(delta.xz().length()),
    )
}

fn turn(yaw: f32, goal: f32) -> f32 {
    (goal - yaw + PI).rem_euclid(TAU) - PI
}

fn visible(query: &SpatialQuery, devices: &Query<&Device>, start: Vec3, end: Vec3) -> bool {
    let delta = end - start;
    let Ok(direction) = Dir3::new(delta) else {
        return true;
    };
    let length = delta.length();
    !devices
        .iter()
        .any(|device| device.blocks_sight(start, direction, length))
        && query
            .cast_ray(start, direction, length, true, &solids([]))
            .is_none()
}

pub(super) fn think(
    battle: Res<Battle>,
    time: Res<Time<Fixed>>,
    rules: Res<MatchRules>,
    mut paths: Option<ResMut<Navigation>>,
    access: Local<ZoneAccess>,
    query: SpatialQuery,
    devices: Query<&Device>,
    #[cfg(feature = "dev-tools")] scripted: Query<(), With<super::ScriptedControl>>,
    players: Query<(
        Entity,
        &Soldier,
        &Player,
        &Transform,
        &Vitality,
        &WeaponInventory,
    )>,
    mut bots: Query<(Entity, &mut Bot, &mut CommandsForTick)>,
) {
    if rules.phase != Phase::Playing {
        return;
    }
    let dt = time.delta_secs();
    for (entity, mut bot, mut input) in &mut bots {
        #[cfg(feature = "dev-tools")]
        if scripted.contains(entity) {
            continue;
        }
        let Ok((_, soldier, player, pose, life, inventory)) = players.get(entity) else {
            continue;
        };
        if health(life) == 0 {
            *bot = Bot::default();
            continue;
        }
        let tick = battle.tick + soldier.id as u64 * 7;
        let eye = player.eye(pose);
        let here = feet(player, pose);
        let enemy = |other: &Soldier| {
            other.id != soldier.id && (!rules.mode.team_based() || soldier.team != other.team)
        };
        if tick.is_multiple_of(6) || bot.waypoint.is_none() && bot.tracking.is_none() {
            let mut best = f32::INFINITY;
            let mut seen = None;
            let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
            for (target, other, actor, transform, health_state, _) in &players {
                if !enemy(other) || health(health_state) == 0 {
                    continue;
                }
                let delta = transform.translation - pose.translation;
                let distance = delta.length_squared();
                if distance > 90. * 90. || distance >= best {
                    continue;
                }
                let hearing = if other.loadout.has_perk("dead_silence") {
                    0.
                } else if soldier.loadout.has_perk("awareness") {
                    14.
                } else {
                    6.
                };
                if distance > hearing * hearing
                    && forward.dot(delta.normalize_or_zero()) < 0.2
                    && !soldier.reveals(other)
                    && soldier.damage_flash == 0.
                {
                    continue;
                }
                if visible(&query, &devices, eye, actor.eye(transform) - Vec3::Y * 0.18) {
                    best = distance;
                    seen = Some(target);
                }
            }
            if bot.tracking != seen {
                bot.tracking = seen;
                bot.reaction = 0.18 + weapons::sample(tick) * 0.3;
            }
        }
        bot.reaction = (bot.reaction - dt).max(0.);
        let target = bot
            .tracking
            .and_then(|target| players.get(target).ok())
            .filter(|(_, _, _, _, life, _)| health(life) > 0 && soldier.status.flash < 0.6);
        let objective = rules.target(soldier.id, here);
        let engaged = target.is_some();
        let mut next = Control::looking(player.yaw, player.pitch);
        let Some(weapon) = inventory.definition(&soldier.weapons) else {
            continue;
        };
        let magazine = inventory.active().map_or(0, |held| held.magazine);
        let empty = magazine == 0 && inventory.reserve(weapon) == 0;
        let knife = weapon.mechanics.delivery == WeaponDelivery::Melee || empty;
        bot.detour = (bot.detour - dt).max(0.);
        if (tick.is_multiple_of(12) || bot.waypoint.is_none()) && !engaged && bot.detour == 0. {
            let goal = objective.or_else(|| {
                players
                    .iter()
                    .filter(|(_, other, _, _, life, _)| enemy(other) && health(life) > 0)
                    .map(|(_, _, player, pose, _, _)| feet(player, pose))
                    .min_by(|a, b| {
                        a.distance_squared(here)
                            .total_cmp(&b.distance_squared(here))
                    })
            });
            if let Some(goal) = goal {
                let radius = battle.tuning.radius;
                let center = Vec3::Y * (player.height * 0.5);
                let blocked = |point: Vec3| {
                    blocked_walk_turn(
                        &query,
                        pose.translation,
                        point + center,
                        radius,
                        &player_solids([entity]),
                    )
                };
                let direct = goal.distance_squared(here) < 12. * 12.
                    && (goal.y - here.y).abs() < 1.
                    && !blocked(goal);
                let mut waypoint = goal;
                if let Some(graph) = paths.as_deref_mut()
                    && !direct
                {
                    waypoint = graph.chase_destination(
                        here,
                        goal,
                        bot.pending_turn(here),
                        &access,
                        false,
                        blocked,
                    );
                    if bot.obstruction > 0.8
                        && let Some(old) = bot.waypoint
                    {
                        waypoint = graph.alternate(here, goal, old, &access);
                        bot.obstruction = 0.;
                        bot.detour = 0.7;
                    }
                }
                bot.waypoint = Some(waypoint);
            }
        }
        if input.current.movement != [0.; 2]
            && here.xz().distance_squared(bot.last_position.xz()) < (dt * 0.25).powi(2)
        {
            bot.obstruction += dt;
        } else {
            bot.obstruction = 0.;
        }
        bot.last_position = here;
        let mut movement = Vec3::ZERO;
        let mut aim = None;
        if let Some((_, _, victim, body, _, _)) = target {
            let point = victim.eye(body) - Vec3::Y * (victim.height * 0.15);
            let offset = point - eye;
            let distance = offset.length();
            let mut target_angles = angles(offset);
            let wobble = 0.014 * (tick as f32 * 0.055).sin();
            target_angles += Vec2::new(wobble, wobble * 0.5);
            aim = Some(target_angles);
            let aligned = turn(player.yaw, target_angles.x).abs() < 0.065
                && (player.pitch - target_angles.y).abs() < 0.065
                && bot.reaction == 0.;
            next.melee = distance < 1.35 && aligned && !input.current.melee;
            next.ads = !knife && distance > 8.;
            let interval = (weapon.fire_interval / dt).ceil() as u64 + 2;
            next.fire = aligned
                && !knife
                && !next.melee
                && match weapon.mechanics.fire {
                    FirePattern::Automatic => tick % 70 < 56,
                    _ => tick.is_multiple_of(interval.max(2)),
                };
            if knife || distance > 15. {
                movement = offset.with_y(0.);
            } else if distance > 2. {
                movement = Vec3::Y.cross(offset) * if tick % 164 < 82 { 1. } else { -1. };
            }
            if (7.0..20.).contains(&distance) && aligned && soldier.grenades > 0 && tick % 450 < 24
            {
                next.lethal = true;
                next.fire = false;
                aim = Some(target_angles + Vec2::Y * 0.18);
            }
        } else if let Some(point) = bot.waypoint {
            let delta = point - here;
            if delta.xz().length_squared() > ARRIVAL * ARRIVAL {
                movement = delta.with_y(0.);
                aim = Some(angles(movement));
                next.sprint = delta.length_squared() > 6.25;
                next.jump = (delta.y > 0.42 && delta.xz().length() < 1.5 || bot.obstruction > 0.35)
                    && player.grounded
                    && tick.is_multiple_of(12);
            }
        }
        if let Some(goal) = objective
            && here.distance_squared(goal) < 1.1 * 1.1
        {
            next.interact = true;
            next.sprint = false;
            movement = Vec3::ZERO;
        }
        if let Some(goal) = aim {
            let rate = dt
                * if soldier.status.concussion > 0. {
                    0.8
                } else {
                    5.8
                };
            next.yaw += turn(player.yaw, goal.x).clamp(-rate, rate);
            next.pitch += (goal.y - player.pitch).clamp(-rate, rate);
        }
        let local = Quat::from_rotation_y(-next.yaw) * movement.normalize_or_zero();
        next.movement = [local.x, -local.z];
        next.reload = !engaged && magazine < weapon.magazine / 3;
        next.cycle = empty && inventory.owned().count() > 1 && tick.is_multiple_of(60);
        next.streak = rules
            .player(soldier.id)
            .and_then(|p| p.ready.iter().position(|ready| *ready));
        input.current = next.normalized().unwrap_or_default();
    }
}

#[test]
fn a_bot_releases_a_completed_turn_even_if_the_path_node_is_above_foot_height() {
    let waypoint = Vec3::new(0., 0.55, 0.);
    let bot = Bot {
        waypoint: Some(waypoint),
        ..default()
    };
    assert_eq!(bot.pending_turn(Vec3::X * 0.2), None);
    assert_eq!(bot.pending_turn(Vec3::X * 0.5), Some(waypoint));
}

#[test]
fn bots_face_the_same_forward_axis_as_player_aim() {
    for direction in [
        Vec3::NEG_Z,
        Vec3::X,
        Vec3::Z,
        Vec3::NEG_X,
        Vec3::new(-1., 2., 3.),
    ] {
        let look = angles(direction);
        let aim = Quat::from_euler(EulerRot::YXZ, look.x, look.y, 0.) * Vec3::NEG_Z;
        assert!(aim.abs_diff_eq(direction.normalize(), 1e-5));
    }
    assert!((turn(PI - 0.02, -PI + 0.03) - 0.05).abs() < 1e-5);
}
