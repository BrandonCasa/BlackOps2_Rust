use super::{CommandsForTick, Soldier, health, players::feet, presentation::Prop};
use crate::{
    equipment::{GrenadeInventory, ThrowState, ThrowableDefinition, native_launch_velocity},
    life::Vitality,
    movement::Mobility,
    multiplayer::{
        arsenal::{Gun, catalog},
        rules::{MatchRules, Phase},
    },
    player::Player,
    weapons::{AmmoSnapshot, WeaponInventory},
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

mod flight;
pub(in crate::multiplayer::combat) use flight::{Blast, Projectile, blasts, launch, projectiles};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(in crate::multiplayer::combat) enum Item {
    Frag,
    Semtex,
    Axe,
    Betty,
    C4,
    Claymore,
    Stun,
    Flash,
    Emp,
    Smoke,
    Sensor,
    Shock,
    BlackHat,
    Trophy,
    Insertion,
    Blade,
    Rocket,
    Bolt,
    Shell,
    Kit,
    CarePackage,
    Sentry,
    Guardian,
    Car,
    Drone,
    Tank,
    Helicopter,
    Jet,
    Dog,
}

impl Item {
    const CLASS_ITEMS: [(Self, &'static str); 15] = [
        (Self::Frag, "frag_grenade_mp"),
        (Self::Semtex, "sticky_grenade_mp"),
        (Self::Axe, "hatchet_mp"),
        (Self::Betty, "bouncingbetty_mp"),
        (Self::C4, "satchel_charge_mp"),
        (Self::Claymore, "claymore_mp"),
        (Self::Stun, "concussion_grenade_mp"),
        (Self::Smoke, "willy_pete_mp"),
        (Self::Sensor, "sensor_grenade_mp"),
        (Self::Emp, "emp_grenade_mp"),
        (Self::Shock, "proximity_grenade_mp"),
        (Self::BlackHat, "pda_hack_mp"),
        (Self::Flash, "flash_grenade_mp"),
        (Self::Trophy, "trophy_system_mp"),
        (Self::Insertion, "tactical_insertion_mp"),
    ];

    fn equipment(id: &str) -> Option<Self> {
        Self::CLASS_ITEMS
            .into_iter()
            .find(|(_, name)| *name == id)
            .map(|(item, _)| item)
    }

    pub fn model_id(self) -> Option<&'static str> {
        match self {
            Self::Blade => Some("knife_ballistic_mp"),
            Self::Rocket => Some("usrpg_mp"),
            Self::Bolt => Some("crossbow_mp"),
            Self::Shell => Some("m32_mp"),
            _ => Self::CLASS_ITEMS
                .into_iter()
                .find(|(item, _)| *item == self)
                .map(|(_, name)| name),
        }
    }

    pub fn airborne(self) -> bool {
        matches!(self, Self::Drone | Self::Helicopter | Self::Jet)
    }

    fn explosive(self) -> bool {
        matches!(self, Self::Betty | Self::Claymore | Self::C4)
    }
}

struct Armed {
    kind: Item,
    slot: GrenadeInventory,
    tuning: ThrowableDefinition,
    tactical: bool,
}

impl Armed {
    fn consume(&self, soldier: &mut Soldier) {
        if self.tactical {
            soldier.tactical -= 1;
        } else {
            soldier.grenades -= 1;
        }
    }
}

#[derive(Component, Default)]
pub(in crate::multiplayer) struct Throw {
    armed: Option<Armed>,
    pub(super) replica: Option<(Item, bool)>,
}

impl Throw {
    pub(super) fn interrupt(
        &mut self,
        commands: &mut Commands,
        soldier: &mut Soldier,
        position: Vec3,
    ) {
        // Only a cookable grenade is live before release. Recovery belongs
        // to a projectile that has already left the hand.
        if let Some(armed) = self.armed.take()
            && armed.tuning.cook_in_hand
            && let Some(fuse) = armed.slot.state.interrupted_fuse(&armed.tuning)
        {
            armed.consume(soldier);
            commands.spawn(Projectile::thrown(
                &armed,
                soldier.id,
                position,
                Vec3::ZERO,
                Vec3::NEG_Y,
                fuse,
            ));
        }
    }

    pub fn busy(&self) -> bool {
        self.armed.is_some() || self.replica.is_some()
    }

    pub(super) fn phase(&self) -> Option<(Item, bool)> {
        self.armed
            .as_ref()
            .map(|armed| {
                let releasing = matches!(
                    armed.slot.state,
                    ThrowState::Releasing { .. } | ThrowState::Recovery { .. }
                );
                (armed.kind, releasing)
            })
            .or(self.replica)
    }

    pub fn visual(&self) -> Option<(&'static str, bool)> {
        let (item, releasing) = self.phase()?;
        Some((item.model_id()?, releasing))
    }
}

#[derive(Component)]
pub(in crate::multiplayer::combat) struct Device {
    pub kind: Item,
    pub streak: Option<super::streaks::Streak>,
    pub owner: u32,
    pub position: Vec3,
    pub forward: Vec3,
    pub health: u32,
    pub age: f32,
    pub lifetime: f32,
    pub pulse: f32,
    pub charges: u8,
    triggered: Option<f32>,
    payload: Option<flight::Payload>,
    loot: Option<Pickup>,
}

struct Pickup {
    gun: Gun,
    ammo: AmmoSnapshot,
    index: usize,
}

impl Device {
    pub fn new(kind: Item, owner: u32, position: Vec3, forward: Vec3, lifetime: f32) -> Self {
        Self {
            kind,
            streak: None,
            owner,
            position,
            forward,
            lifetime,
            health: 40,
            age: 0.,
            pulse: 0.,
            charges: 2,
            triggered: None,
            payload: None,
            loot: None,
        }
    }

    pub fn prop(&self, entity: Entity) -> Prop {
        Prop {
            id: entity.to_bits(),
            kind: self.kind,
            streak: self.streak,
            in_flight: false,
            age: self.age,
            loot: self.loot.as_ref().map(|drop| drop.index),
            owner: self.owner,
            position: self.position,
            direction: self.forward,
        }
    }

    pub fn intersection(&self, origin: Vec3, direction: Dir3, range: f32) -> Option<f32> {
        let radius = match self.kind {
            Item::Kit | Item::Smoke | Item::Axe | Item::Blade => return None,
            Item::Helicopter | Item::Jet => 2.5,
            Item::Tank | Item::Sentry | Item::Guardian | Item::Dog => 0.55,
            Item::Drone | Item::Car | Item::CarePackage => 0.4,
            _ => 0.19,
        };
        let along = (self.position - origin).dot(*direction);
        if along <= 0. || along > range || self.health == 0 {
            return None;
        }
        let distance = (self.position - origin - *direction * along).length_squared();
        (distance <= radius * radius).then_some(along)
    }

    pub fn blocks_sight(&self, start: Vec3, direction: Dir3, length: f32) -> bool {
        if self.kind != Item::Smoke || self.health == 0 {
            return false;
        }
        let delta = self.position - start;
        let closest = direction.dot(delta).clamp(0., length);
        (delta - *direction * closest).length_squared() <= (self.age * 5.).min(4.5).powi(2)
    }

    pub fn damage(&mut self, attacker: u32, amount: u32, rules: &MatchRules) {
        if self.owner == attacker || hostile(rules, self.owner, attacker) {
            self.health = self.health.saturating_sub(amount);
        }
    }
}

pub(super) fn hostile(rules: &MatchRules, owner: u32, other: u32) -> bool {
    owner != other
        && (!rules.mode.team_based()
            || rules
                .player(owner)
                .zip(rules.player(other))
                .is_some_and(|(a, b)| a.team != b.team))
}

pub(super) fn drop_kit(
    commands: &mut Commands,
    soldier: &Soldier,
    held: &WeaponInventory,
    position: Vec3,
) {
    if let Some(kit) = weapon_drop(soldier, held, position) {
        commands.spawn(kit);
    }
}

pub(super) fn drop_supplies(commands: &mut Commands, victim: u32, position: Vec3) {
    commands.spawn(Device::new(
        Item::Kit,
        victim,
        position + Vec3::new(0.15, 0.12, 0.),
        Vec3::X,
        25.,
    ));
}

fn weapon_drop(soldier: &Soldier, held: &WeaponInventory, position: Vec3) -> Option<Device> {
    // The slot holds the physical gun, even while its alternate mode is active.
    let ammo = held.ammo_snapshot(soldier.weapons.get(held.active_slot())?)?;
    let gun = soldier
        .loadout
        .primary
        .iter()
        .chain(&soldier.loadout.secondary)
        .nth(held.active_slot())?;
    let index = catalog()
        .weapons
        .iter()
        .position(|entry| gun.weapon == entry.id)?;
    let mut device = Device::new(
        Item::Kit,
        soldier.id,
        position + Vec3::Y * 0.12,
        Vec3::X,
        25.,
    );
    device.loot = Some(Pickup {
        gun: gun.clone(),
        ammo,
        index,
    });
    Some(device)
}

fn collect(
    commands: &mut Commands,
    device: &mut Device,
    player: &mut Soldier,
    inventory: &mut WeaponInventory,
    interact: bool,
) -> bool {
    match device.kind {
        Item::Axe
            if player.loadout.lethal.iter().any(|id| id == "hatchet_mp")
                && player.grenades < player.loadout.lethal.len() as u8 =>
        {
            player.grenades += 1;
            true
        }
        Item::Blade => player
            .weapons
            .iter()
            .find(|w| w.id.0 == "weapon.knife_ballistic_mp")
            .is_some_and(|weapon| inventory.recover_blade(weapon)),
        Item::Kit if interact && device.loot.is_some() => {
            let Some(Pickup { gun, ammo, .. }) = &device.loot else {
                return false;
            };
            let Some(definition) = gun.definition() else {
                return false;
            };
            if inventory.owned_ids().any(|id| *id == definition.id) {
                return inventory.add_reserve(&definition, ammo.rounds()) > 0;
            }
            if inventory.active_slot() >= 2 {
                return false;
            }
            let old = (inventory.owned().count() == inventory.capacity())
                .then(|| weapon_drop(player, inventory, device.position - Vec3::Y * 0.12))
                .flatten();
            let Ok(slot) = inventory.receive(&definition) else {
                return false;
            };
            inventory.restore_received(&definition, ammo);
            player.replace_gun(slot, gun.clone());
            if let Some(old) = old {
                commands.spawn(old);
            }
            true
        }
        Item::Kit
            if device.loot.is_none()
                && player.loadout.has_perk("scavenger")
                && device.owner != player.id =>
        {
            let mut collected = false;
            for weapon in &player.weapons {
                if inventory
                    .owned()
                    .any(|(_, held)| held.definition == weapon.id)
                {
                    collected |= inventory.add_reserve(weapon, weapon.magazine) > 0;
                }
            }
            let lethal = player.loadout.lethal.len() as u8;
            let tactical = player.loadout.tactical.len() as u8;
            collected |= player.grenades < lethal || player.tactical < tactical;
            player.grenades = (player.grenades + 1).min(lethal);
            player.tactical = (player.tactical + 1).min(tactical);
            collected
        }
        _ => false,
    }
}

fn prime(soldier: &Soldier, tactical: bool) -> Option<Armed> {
    let (charges, weapons) = if tactical {
        (soldier.tactical, &soldier.loadout.tactical)
    } else {
        (soldier.grenades, &soldier.loadout.lethal)
    };
    let id = weapons.get(charges.checked_sub(1)? as usize)?;
    let kind = Item::equipment(id)?;
    let weapon = Gun::new(id).definition()?;
    let mut tuning = weapon.throwable?;
    if soldier.loadout.has_perk("fast_hands") {
        tuning.prime_seconds *= 0.5;
        tuning.release_delay *= 0.5;
        tuning.throw_seconds *= 0.5;
    }
    let mut slot = GrenadeInventory::new(weapon.id, &tuning);
    slot.state = ThrowState::Priming {
        remaining: tuning.prime_seconds,
    };
    Some(Armed {
        kind,
        slot,
        tuning,
        tactical,
    })
}

pub(super) fn use_equipment(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    rules: Res<MatchRules>,
    mut players: Query<(
        &mut Soldier,
        &Player,
        &Transform,
        &Vitality,
        &CommandsForTick,
        &Mobility,
        &mut Throw,
        &mut WeaponInventory,
    )>,
    mut devices: Query<&mut Device>,
    mut shots: Query<&mut Projectile>,
    query: SpatialQuery,
) {
    if rules.phase != Phase::Playing {
        return;
    }
    let dt = time.delta_secs();
    for (mut soldier, player, pose, life, input, mobility, mut hand, mut inventory) in &mut players
    {
        if health(life) == 0 || soldier.remote_camera() {
            continue;
        }
        let (now, prev) = (input.current, input.previous);
        let here = feet(player, pose);
        let eye = player.eye(pose);
        let rotation = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.);
        let forward = rotation * Vec3::NEG_Z;
        if !hand.busy() && !mobility.busy() {
            if now.interact
                && !prev.interact
                && shots
                    .iter_mut()
                    .any(|mut shot| shot.return_frag(&soldier, player, pose, rotation, &query))
            {
                continue;
            }
            for mut device in &mut devices {
                if device.health != 0
                    && device.position.distance_squared(here) < 1.35 * 1.35
                    && collect(
                        &mut commands,
                        &mut device,
                        &mut soldier,
                        &mut inventory,
                        now.interact && !prev.interact,
                    )
                {
                    device.health = 0;
                    break;
                }
            }
            let lethal = now.lethal && !prev.lethal;
            let tactical = now.tactical && !prev.tactical;
            if lethal
                && let Some(mut device) = devices
                    .iter_mut()
                    .find(|d| d.kind == Item::C4 && d.owner == soldier.id && d.health != 0)
            {
                device.health = 0;
                continue;
            }
            if lethal || tactical {
                hand.armed = prime(&soldier, tactical);
            }
        }
        let Some(armed) = &mut hand.armed else {
            continue;
        };
        let held = if armed.tactical {
            now.tactical
        } else {
            now.lethal
        };
        let Some((fuse, _)) = armed.slot.advance(held, &armed.tuning, dt) else {
            if !armed.slot.busy() {
                hand.armed = None;
            }
            continue;
        };
        let kind = armed.kind;
        let owner = soldier.id;
        if kind == Item::BlackHat {
            let target = devices
                .iter_mut()
                .filter(|d| {
                    d.health > 0
                        && hostile(&rules, owner, d.owner)
                        && (d.position - eye).normalize_or_zero().dot(forward) > 0.975
                        && !matches!(d.kind, Item::Smoke | Item::Axe | Item::Blade | Item::Kit)
                })
                .min_by(|a, b| {
                    eye.distance_squared(a.position)
                        .total_cmp(&eye.distance_squared(b.position))
                });
            let Some(mut device) = target else {
                hand.armed = None;
                continue;
            };
            device.owner = owner;
        } else if kind == Item::Insertion {
            for mut device in &mut devices {
                if device.kind == Item::Insertion && device.owner == owner {
                    device.health = 0;
                }
            }
            commands.spawn(Device::new(
                kind,
                owner,
                here + Vec3::Y * 0.04,
                forward,
                180.,
            ));
        } else {
            let velocity = native_launch_velocity(&armed.tuning, rotation, player.velocity);
            let position = if kind == Item::Claymore {
                let delta = forward.with_y(0.).normalize_or_zero();
                let range = Dir3::new(delta)
                    .ok()
                    .and_then(|dir| {
                        query.cast_ray(eye, dir, 0.7, true, &crate::environment::solids([]))
                    })
                    .map_or(0.7, |wall| (wall.distance - 0.12).max(0.));
                eye + delta * range
            } else {
                eye
            };
            commands.spawn(Projectile::thrown(
                armed, owner, position, velocity, forward, fuse,
            ));
        }
        armed.consume(&mut soldier);
        armed.slot.state = ThrowState::Recovery {
            remaining: (armed.tuning.throw_seconds - armed.tuning.release_delay).max(0.),
        };
    }
}

pub(super) fn deployables(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    rules: Res<MatchRules>,
    mut devices: Query<(Entity, &mut Device)>,
    players: Query<(&Soldier, &Player, &Transform, &Vitality)>,
    query: SpatialQuery,
    mut blasts: MessageWriter<Blast>,
) {
    let dt = time.delta_secs();
    for (entity, mut device) in &mut devices {
        device.age += dt;
        device.pulse -= dt;
        let kind = device.kind;
        if device.age >= device.lifetime || rules.phase != Phase::Playing {
            commands.entity(entity).despawn();
            continue;
        }
        if kind == Item::Sensor && device.pulse <= 0. && device.health > 0 {
            device.pulse = 0.8;
            if let Some(payload) = device.payload {
                blasts.write(payload.at(device.owner, device.position));
            }
        }
        if device.age > 0.6 && matches!(kind, Item::Betty | Item::Claymore | Item::Shock) {
            let mut delay = false;
            for (soldier, player, pose, life) in &players {
                if health(life) == 0 || !hostile(&rules, device.owner, soldier.id) {
                    continue;
                }
                let delta = pose.translation - device.position;
                let distance = delta.length();
                let Ok(direction) = Dir3::new(delta) else {
                    continue;
                };
                if distance > 3.5
                    || (kind == Item::Betty && player.crouched)
                    || (kind == Item::Claymore && direction.dot(device.forward) < 0.54)
                    || query
                        .cast_ray(
                            device.position,
                            direction,
                            distance,
                            true,
                            &crate::environment::solids([]),
                        )
                        .is_some()
                {
                    continue;
                }
                if soldier.loadout.has_perk("engineer") {
                    delay = true;
                    continue;
                }
                device.health = 0;
                break;
            }
            if delay {
                let activated = device.age;
                let trigger = device.triggered.get_or_insert(activated + 1.6);
                if activated >= *trigger {
                    device.health = 0;
                }
            } else {
                device.triggered = None;
            }
        }
        if device.health == 0 {
            if (kind.explosive() || kind == Item::Shock)
                && let Some(payload) = device.payload
            {
                let mut center = device.position;
                if kind == Item::Betty {
                    center.y += 0.9;
                }
                blasts.write(payload.at(device.owner, center));
            }
            commands.entity(entity).despawn();
        }
    }
}

#[test]
fn same_gun_pickup_only_transfers_available_rounds_to_missing_reserve() {
    use super::{Battle, players::Pawn};
    use crate::multiplayer::arsenal::Loadout;

    let mut gun = Gun::new("fiveseven_mp");
    gun.attachments.push("dw".into());
    let weapon = gun.definition().unwrap();
    let mut loadout = Loadout::empty();
    loadout.secondary = Some(gun);
    let battle = Battle {
        tuning: default(),
        headless: true,
        tick: 0,
    };
    let mut pawn = Pawn::new(
        &battle,
        0,
        "Player".into(),
        0,
        Vec3::ZERO,
        0.,
        loadout,
        false,
    );
    let mut world = World::new();
    for ((right, left, reserve), space, transferred) in [
        ((0, 0, 0), 12, 0),
        ((1, 2, 3), 12, 6),
        ((0, 2, 0), 1, 1),
        ((1, 2, 3), 0, 0),
    ] {
        let held = &mut pawn.inventory;
        held.set_ammo(&weapon, right, Some(left), reserve).unwrap();
        let mut drop = weapon_drop(&pawn.soldier, held, Vec3::ZERO).unwrap();
        held.set_ammo(&weapon, 4, Some(5), weapon.reserve - space)
            .unwrap();
        let taken = collect(
            &mut world.commands(),
            &mut drop,
            &mut pawn.soldier,
            held,
            true,
        );
        assert_eq!(taken, transferred > 0);
        assert_eq!(held.reserve(&weapon), weapon.reserve - space + transferred);
        let active = held.active().unwrap();
        assert_eq!((active.magazine, active.left_magazine), (4, Some(5)));
    }
}
