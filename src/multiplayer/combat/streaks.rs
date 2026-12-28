//! Deploy earned support into the same damage, projectile and equipment systems
//! as normal weapons. Crew members remain vulnerable while driving a vehicle.
mod targeting;
pub(super) use targeting::advance;

use super::{
    Battle, CommandsForTick, Soldier,
    bots::Bot,
    equipment::{self, Device, Item, Throw},
    health,
    players::feet,
};
use crate::{
    environment::solids,
    life::Vitality,
    multiplayer::{
        arsenal::Gun,
        rules::{MatchRules, Phase},
    },
    player::Player,
    weapons::{WeaponInventory, sample},
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Remote {
    pub prop: u64,
    pub position: Vec3,
    tilt: f32,
}

impl Remote {
    pub fn rotation(self, player: &Player) -> Quat {
        let pitch = (player.pitch + self.tilt).clamp(-1.53, 1.48);
        Quat::from_euler(EulerRot::YXZ, player.yaw, pitch, 0.)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(super) enum Streak {
    Uav,
    Car,
    Hunter,
    Package,
    Counter,
    Guardian,
    Hellstorm,
    Lightning,
    Sentry,
    DeathMachine,
    WarMachine,
    Dragonfire,
    Tank,
    Chopper,
    Satellite,
    Escort,
    Emp,
    Warthog,
    Lodestar,
    Vtol,
    Dogs,
    Swarm,
}

impl Streak {
    const IDS: [(Self, &'static str); 22] = [
        (Self::Uav, "spyplane"),
        (Self::Car, "rcbomb"),
        (Self::Hunter, "missile_drone"),
        (Self::Package, "supply_drop"),
        (Self::Counter, "counteruav"),
        (Self::Guardian, "microwave_turret"),
        (Self::Hellstorm, "remote_missile"),
        (Self::Lightning, "planemortar"),
        (Self::Sentry, "auto_turret"),
        (Self::DeathMachine, "minigun"),
        (Self::WarMachine, "m32"),
        (Self::Dragonfire, "qrdrone"),
        (Self::Tank, "ai_tank_drop"),
        (Self::Chopper, "helicopter_comlink"),
        (Self::Satellite, "spyplane_direction"),
        (Self::Escort, "helicopter_guard"),
        (Self::Emp, "emp"),
        (Self::Warthog, "straferun"),
        (Self::Lodestar, "remote_mortar"),
        (Self::Vtol, "helicopter_player_gunner"),
        (Self::Dogs, "dogs"),
        (Self::Swarm, "missile_swarm"),
    ];

    fn parse(id: &str) -> Option<Self> {
        Self::IDS
            .into_iter()
            .find(|(_, name)| *name == id)
            .map(|(streak, _)| streak)
    }

    pub fn id(self) -> &'static str {
        Self::IDS
            .into_iter()
            .find(|(streak, _)| *streak == self)
            .unwrap()
            .1
    }

    fn bonus_weapon(self) -> Option<&'static str> {
        match self {
            Self::DeathMachine => Some("minigun_mp"),
            Self::WarMachine => Some("m32_mp"),
            _ => None,
        }
    }

    fn reward(seed: u64) -> Self {
        let roll = sample(seed).powi(2);
        let n = (roll * Self::IDS.len() as f32) as usize;
        match Self::IDS[n.min(Self::IDS.len() - 1)].0 {
            Self::Package => Self::Uav,
            other => other,
        }
    }

    fn vehicle(self) -> Option<(Item, f32, u32)> {
        use Streak::*;
        Some(match self {
            Uav | Counter => (Item::Drone, 30., 160),
            Satellite => (Item::Jet, 45., u32::MAX),
            Car => (Item::Car, 30., 60),
            Hunter | Swarm => (Item::Drone, 20., 60),
            Package => (Item::CarePackage, 55., 300),
            Guardian => (Item::Guardian, 90., 350),
            Hellstorm => (Item::Rocket, 8., 100),
            Lightning => (Item::Jet, 5., 260),
            Sentry => (Item::Sentry, 90., 360),
            Dragonfire => (Item::Drone, 40., 220),
            Tank => (Item::Tank, 60., 650),
            Chopper | Escort => (Item::Helicopter, 45., 700),
            Warthog => (Item::Jet, 18., 450),
            Lodestar => (Item::Jet, 30., 600),
            Vtol => (Item::Helicopter, 40., 950),
            Dogs => (Item::Dog, 45., 100),
            DeathMachine | WarMachine | Emp => return None,
        })
    }

    fn manual(self) -> bool {
        matches!(
            self,
            Self::Car | Self::Dragonfire | Self::Hellstorm | Self::Lodestar | Self::Vtol
        )
    }
}

#[derive(Component)]
pub(super) struct Support {
    target: Vec3,
    anchor: Vec3,
    pilot: bool,
    waypoint: Option<Vec3>,
    next_route: f32,
}

fn drop_target(query: &SpatialQuery, eye: Vec3, forward: Vec3, range: f32) -> Vec3 {
    let aim = Dir3::new(forward).unwrap_or(Dir3::NEG_Z);
    let wall = query.cast_ray(eye, aim, range, true, &solids([]));
    let goal = eye + forward * wall.map_or(range, |hit| (hit.distance - 0.5).max(0.));
    let ground = query.cast_ray(goal, Dir3::NEG_Y, 48., true, &solids([]));
    goal - Vec3::Y * ground.map_or(0., |hit| (hit.distance - 0.2).max(0.))
}

fn deploy(
    commands: &mut Commands,
    query: &SpatialQuery,
    streak: Streak,
    owner: u32,
    player: &Player,
    pose: &Transform,
    bot: bool,
) {
    let Some((kind, life, hp)) = streak.vehicle() else {
        return;
    };
    let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
    let direction = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z;
    let eye = player.eye(pose);
    let ground = feet(player, pose);
    let near = drop_target(query, eye, forward, 1.25);
    let goal = match streak {
        Streak::Package | Streak::Tank => drop_target(query, eye, forward, 3.),
        Streak::Lightning | Streak::Warthog | Streak::Hellstorm => {
            drop_target(query, eye, direction, 38.)
        }
        _ => near,
    };
    let replicas = match streak {
        Streak::Dogs => 4,
        Streak::Swarm => 8,
        _ => 1,
    };
    for index in 0..replicas {
        let side =
            Quat::from_rotation_y(std::f32::consts::TAU * index as f32 / replicas as f32) * Vec3::X;
        let start = match streak {
            Streak::Uav | Streak::Counter => ground + forward * 25. + Vec3::Y * 35.,
            Streak::Satellite => ground + Vec3::Y * 80.,
            Streak::Car => near,
            Streak::Hunter | Streak::Dragonfire => eye + forward * 0.45,
            Streak::Package | Streak::Tank => goal + Vec3::Y * 15.,
            Streak::Guardian | Streak::Sentry => near + Vec3::Y * 0.5,
            Streak::Hellstorm => goal - forward * 18. + Vec3::Y * 32.,
            Streak::Lightning | Streak::Warthog => goal - forward * 48. + Vec3::Y * 16.,
            Streak::Chopper | Streak::Escort => ground + Vec3::Y * 13.,
            Streak::Vtol | Streak::Lodestar => ground - forward * 12. + Vec3::Y * 20.,
            Streak::Dogs => ground + Vec3::Y * 0.45 + side * 0.35,
            Streak::Swarm => ground + side * 14. + Vec3::Y * 24.,
            _ => unreachable!(),
        };
        let mut device = Device::new(kind, owner, start, forward, life);
        device.streak = Some(streak);
        device.health = hp;
        device.pulse = match streak {
            Streak::Lightning | Streak::Warthog => 1.2,
            Streak::Sentry | Streak::Guardian => 0.8,
            Streak::Swarm => index as f32 * 1.15,
            _ => 0.,
        };
        commands.spawn((
            device,
            Support {
                target: goal,
                anchor: ground,
                pilot: !bot && streak.manual(),
                waypoint: None,
                next_route: 0.,
            },
        ));
    }
}

#[cfg(feature = "dev-tools")]
type Autopilot = (With<Bot>, Without<super::ScriptedControl>);
#[cfg(not(feature = "dev-tools"))]
type Autopilot = With<Bot>;

pub(super) fn activate(
    mut commands: Commands,
    battle: Res<Battle>,
    mut rules: ResMut<MatchRules>,
    query: SpatialQuery,
    mut devices: Query<&mut Device>,
    automated: Query<(), Autopilot>,
    mut players: Query<(
        &mut Soldier,
        &Vitality,
        &Player,
        &Transform,
        &CommandsForTick,
        &mut WeaponInventory,
        &Throw,
        Entity,
    )>,
    mut pulses: Local<Vec<u32>>,
) {
    if rules.phase != Phase::Playing {
        return;
    }
    pulses.clear();
    for (mut soldier, life, player, pose, input, mut inventory, hand, entity) in &mut players {
        if health(life) == 0 || soldier.remote_camera() || soldier.jammed() || hand.busy() {
            continue;
        }
        let id = soldier.id;
        let (now, previous) = (input.current, input.previous);
        let reward = if now.interact && !previous.interact {
            devices
                .iter_mut()
                .find(|device| {
                    device.kind == Item::CarePackage
                        && device.health > 0
                        && device.position.distance_squared(pose.translation) < 1.8 * 1.8
                })
                .map(|mut device| {
                    device.health = 0;
                    Streak::reward(battle.tick ^ id as u64)
                })
        } else {
            None
        };
        let choice = reward.or_else(|| {
            let slot = now.streak.filter(|_| now.streak != previous.streak)?;
            rules
                .spend_streak(id, slot)
                .and_then(|name| Streak::parse(&name))
        });
        let Some(streak) = choice else { continue };
        if let Some(weapon) = streak
            .bonus_weapon()
            .and_then(|name| Gun::new(name).definition())
        {
            inventory.set_third_slot(true, &soldier.weapons);
            inventory.equip_from_menu(&weapon);
            inventory.fill_received(&weapon);
            if !soldier.weapons.iter().any(|def| def.id == weapon.id) {
                soldier.weapons.push(weapon);
            }
        } else if streak == Streak::Emp {
            pulses.push(id);
        } else {
            deploy(
                &mut commands,
                &query,
                streak,
                id,
                player,
                pose,
                automated.contains(entity),
            );
        }
    }
    for &owner in pulses.iter() {
        for (mut soldier, ..) in &mut players {
            if equipment::hostile(&rules, owner, soldier.id) {
                soldier.status.emp = 30.;
            }
        }
        for mut device in &mut devices {
            if equipment::hostile(&rules, owner, device.owner)
                && !matches!(
                    device.kind,
                    Item::Smoke
                        | Item::Axe
                        | Item::Blade
                        | Item::Kit
                        | Item::Dog
                        | Item::CarePackage
                )
            {
                device.health = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_selectable_streak_has_a_runtime_deployment() {
        for item in &crate::multiplayer::arsenal::catalog().scorestreaks {
            let streak = Streak::parse(&item.id).expect("selectable reward");
            assert_eq!(streak.id(), item.id);
            if let Some(weapon) = streak.bonus_weapon() {
                assert!(Gun::new(weapon).definition().is_some());
            } else if streak != Streak::Emp {
                let (_, lifetime, hp) = streak.vehicle().unwrap();
                assert!(lifetime > 0. && hp > 0);
            }
        }
    }

    #[test]
    fn packages_cannot_reward_another_package() {
        for seed in 0..4096 {
            assert_ne!(Streak::reward(seed), Streak::Package);
        }
    }
}
