//! Weapon inventory and action state. Stock owns the equipped modes and ammunition pools.
//! Handling, loading and trigger logic advance on the same gameplay ticks.

use crate::origins::{
    WeaponAnimation,
    content::{
        AdsSight, ContentId, FirePattern, PerkFiringDefinition, WeaponDefinition, WeaponDelivery,
        WeaponId, WeaponMechanics,
    },
};
use InventoryError::*;
use WeaponAction::*;
use WeaponEmission as Emission;
use WeaponSignal as S;
use bevy::prelude::*;
use std::collections::BTreeMap;

mod handling;
mod loading;
mod stock;
mod trigger;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HitRegion {
    None,
    Helmet,
    Head,
    Neck,
    UpperTorso,
    MidTorso,
    LowerTorso,
    RightUpperArm,
    LeftUpperArm,
    RightLowerArm,
    LeftLowerArm,
    RightHand,
    LeftHand,
    RightUpperLeg,
    LeftUpperLeg,
    RightLowerLeg,
    LeftLowerLeg,
    RightFoot,
    LeftFoot,
    Gun,
    Shield,
    Torso,
    Arm,
    LeftArm,
    RightArm,
    Powerplant,
    Leg,
}

impl HitRegion {
    pub fn native_index(self) -> usize {
        use HitRegion::*;
        match self {
            Torso | Powerplant => MidTorso as usize,
            RightArm | Arm => RightUpperArm as usize,
            LeftArm => LeftUpperArm as usize,
            Leg => RightUpperLeg as usize,
            native => native as usize,
        }
    }
    pub fn head(self) -> bool {
        matches!(self.native_index(), 1..=2)
    }
    pub fn left_arm(self) -> bool {
        matches!(self.native_index(), 8 | 10 | 12)
    }
    pub fn right_arm(self) -> bool {
        matches!(self.native_index(), 7 | 9 | 11)
    }
    pub fn leg(self) -> bool {
        matches!(self.native_index(), 13..=18)
    }
}
pub fn location_damage(w: &WeaponDefinition, damage: u32, region: HitRegion) -> u32 {
    if w.mechanics.delivery == WeaponDelivery::Melee {
        return damage;
    }
    let factor = w.mechanics.hit_multipliers[region.native_index()];
    ((f64::from(damage) * factor as f64) as u32).max(1)
}
pub fn damage_at(w: &WeaponDefinition, distance: f32, region: HitRegion) -> u32 {
    let m = &w.mechanics;
    if m.delivery == WeaponDelivery::Melee {
        return w.damage;
    }
    let [start, end] = m.damage_range;
    let mut base = w.damage as f32;
    if end > start {
        base +=
            (m.minimum_damage as f32 - base) * ((distance - start) / (end - start)).clamp(0., 1.);
    }
    location_damage(w, base as u32, region)
}

pub fn sample(seed: u64) -> f32 {
    fn mix(x: u64, shift: u32, multiplier: u64) -> u64 {
        (x ^ (x >> shift)).wrapping_mul(multiplier)
    }
    let a = mix(
        seed.wrapping_add(0x9e37_79b9_7f4a_7c15),
        30,
        0xbf58_476d_1ce4_e5b9,
    );
    let b = mix(a, 27, 0x94d0_49bb_1331_11eb);
    (b >> 40) as f32 / 16777216.
}
pub fn spread_direction(rotation: Quat, degrees: f32, seed: u64) -> Dir3 {
    let theta = std::f32::consts::TAU * sample(seed.wrapping_add(1));
    let r = degrees.to_radians().tan() * sample(seed);
    let local = Vec3::new(theta.cos() * r, theta.sin() * r, -1.);
    Dir3::new(rotation * local).unwrap_or(Dir3::NEG_Z)
}

#[derive(Debug, Clone)]
pub enum InventoryError {
    Full,
    AlreadyOwned,
    InvalidSlot,
    MissingDefinition,
    Busy,
}

#[derive(Clone)]
pub enum WeaponEmission {
    Ads {
        weapon: WeaponId,
        aiming: bool,
    },
    Shot(WeaponId),
    Eject(WeaponId),
    DryFire(WeaponId),
    Melee,
    ReloadStarted {
        weapon: WeaponId,
        magazine: u32,
        capacity: u32,
        seconds: f32,
    },
    ReloadCompleted(WeaponId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeaponSignal {
    Prime,
    #[default]
    Idle,
    Equip,
    FirstEquip,
    QuickEquip,
    Unequip,
    Fire,
    Rechamber,
    DryFire,
    Reload,
    ReloadEmpty,
    ShellInsert,
    ReloadStart,
    ReloadEnd,
    Melee,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellPhase {
    Start,
    Loop,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeaponAction {
    Ready,
    Equipping {
        remaining: f32,
        duration: f32,
    },
    Unequipping {
        remaining: f32,
        duration: f32,
        target: Option<usize>,
    },
    Reloading {
        remaining: f32,
        empty: bool,
        transferred: bool,
    },
    ShellReload {
        remaining: f32,
        phase: ShellPhase,
        inserted: bool,
    },
    Melee {
        remaining: f32,
        hit: bool,
    },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WeaponIntent {
    pub suspended: bool,
    pub sprint: bool,
    pub pressed: bool,
    pub held: bool,
    pub secondary_pressed: bool,
    pub secondary_held: bool,
    pub reload: bool,
    pub melee: bool,
    pub cycle: bool,
    pub slot: Option<usize>,
    pub ads: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OwnedWeapon {
    pub definition: WeaponId,
    pub magazine: u32,
    pub left_magazine: Option<u32>,
    pub attachment: Option<String>,
    raised: bool,
    shots_since_cycle: u32,
    rechamber_elapsed: Option<f32>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AmmoSnapshot {
    pub weapon: OwnedWeapon,
    pub reserve: u32,
    pub reserve_capacity: u32,
    pub magazine_capacity: u32,
}

#[derive(Clone, Default)]
struct Stock {
    count: u32,
    limit: u32,
}

#[derive(Clone, Copy)]
struct Shot {
    age: f32,
    period: f32,
    last: bool,
}

#[derive(Clone)]
struct Loading {
    full: f32,
    left: f32,
    marker: Option<f32>,
}

#[derive(Clone, Default)]
struct Hand {
    clock: f32,
    queued: bool,
    loading: Option<Loading>,
    shot: Option<Shot>,
    signal: S,
    sequence: u64,
}

#[derive(Clone, Default)]
struct Armory {
    slots: [Option<OwnedWeapon>; 4],
    index: usize,
    pools: BTreeMap<ContentId, Stock>,
    sizes: BTreeMap<WeaponId, (ContentId, u32, u32)>,
    stored: BTreeMap<WeaponId, AmmoSnapshot>,
    revive: BTreeMap<WeaponId, (u32, Stock)>,
    parent: Option<OwnedWeapon>,
    staff: Option<OwnedWeapon>,
    clips: BTreeMap<WeaponId, u32>,
}

#[derive(Component, Clone)]
pub struct WeaponInventory {
    pub action: WeaponAction,
    pub signal: WeaponSignal,
    pub sequence: u64,
    pub ads: f32,
    pub charge_level: u32,
    pub firing: PerkFiringDefinition,
    pub(crate) shots_in_run: u32,
    bag: Armory,
    capacity: usize,
    hands: [Hand; 2],
    shot: Option<Shot>,
    clock: f32,
    burst: u32,
    charge: f32,
    scale: f32,
    pending: WeaponIntent,
    blade: Option<WeaponId>,
    zoom: usize,
    leaving: bool,
    aimed: bool,
    bloom: f32,
    view: Option<Vec2>,
}

impl Default for WeaponInventory {
    fn default() -> Self {
        Self {
            action: Ready,
            signal: S::Idle,
            sequence: 0,
            ads: 0.,
            charge_level: 0,
            firing: default(),
            shots_in_run: 0,
            bag: default(),
            capacity: 2,
            hands: default(),
            shot: None,
            clock: 0.,
            burst: 0,
            charge: 0.,
            scale: 1.,
            pending: default(),
            blade: None,
            zoom: 0,
            leaving: false,
            aimed: false,
            bloom: 0.,
            view: None,
        }
    }
}

fn find<'a>(all: &'a [WeaponDefinition], id: &WeaponId) -> Option<&'a WeaponDefinition> {
    all.iter().find(|w| &w.id == id)
}

impl WeaponInventory {
    pub fn active(&self) -> Option<&OwnedWeapon> {
        self.bag.slots[self.bag.index].as_ref()
    }
    fn held(&mut self) -> Option<&mut OwnedWeapon> {
        self.bag.slots[self.bag.index].as_mut()
    }
    pub fn definition<'a>(&self, all: &'a [WeaponDefinition]) -> Option<&'a WeaponDefinition> {
        find(all, &self.active()?.definition)
    }
    fn signal(&mut self, next: S) {
        self.sequence = self.sequence.wrapping_add(1);
        self.signal = next;
        if !matches!(next, S::Idle | S::Fire) {
            self.shot = None
        }
    }
    pub fn cancel_charge(&mut self) {
        self.charge_level = 0;
        self.charge = 0.;
    }
    pub fn cancel_action(&mut self) {
        self.pending = default();
        self.hands = default();
        self.burst = 0;
        self.shot = None;
        self.cancel_charge();
        self.idle();
    }
    fn idle(&mut self) {
        self.action = Ready;
        self.signal(S::Idle);
    }
    pub(crate) fn suspend(&mut self) {
        if self.action == Ready
            && self.signal == S::Idle
            && self.shot.is_none()
            && self
                .hands
                .iter()
                .all(|h| h.loading.is_none() && h.shot.is_none())
        {
            return;
        }
        let clocks = self.hands.each_ref().map(|h| h.clock);
        self.cancel_action();
        for (h, t) in self.hands.iter_mut().zip(clocks) {
            h.clock = t
        }
    }
}

#[test]
fn menu_equips_an_owned_weapon_without_replacing_it() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let sniper = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.dsr50_zm")
        .unwrap();
    let ray = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.ray_gun_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.equip_from_menu(sniper);
    let slot = inventory.active_slot();
    inventory.bag.slots[slot].as_mut().unwrap().magazine = 1;
    inventory.set_attachment(&sniper.id, Some("silencer".into()));
    inventory.equip_from_menu(ray);
    assert_eq!(inventory.active().unwrap().definition, ray.id);
    inventory.equip_from_menu(sniper);
    assert_eq!(inventory.active_slot(), slot);
    assert_eq!(inventory.active().unwrap().magazine, 1);
    assert_eq!(inventory.attachment(), "silencer");
    assert_eq!(inventory.owned().count(), 2);
}

#[test]
fn weapon_swap_completes_each_raise_and_drop_on_its_authored_tick() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let mut inventory = WeaponInventory::default();
    for name in ["weapon.dsr50_zm", "weapon.ray_gun_zm"] {
        let weapon = weapons.iter().find(|w| w.id.0 == name).unwrap();
        let slot = inventory.grant(weapon).unwrap();
        inventory.bag.slots[slot].as_mut().unwrap().raised = true;
    }
    for (target, drop_ticks, raise_ticks) in [(1, 45, 48), (0, 48, 45)] {
        inventory.select(target, &weapons).unwrap();
        for tick in 1..=drop_ticks {
            inventory.tick(1. / 60., WeaponIntent::default(), &weapons);
            assert_eq!(inventory.active_slot() == target, tick == drop_ticks);
        }
        for tick in 1..=raise_ticks {
            assert!(matches!(inventory.action, WeaponAction::Equipping { .. }));
            inventory.tick(1. / 60., WeaponIntent::default(), &weapons);
            assert_eq!(inventory.action == WeaponAction::Ready, tick == raise_ticks);
        }
    }
}

#[test]
fn empty_charged_staff_observes_dry_fire_cooldown_and_returns_to_idle() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let staff = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.staff_air_upgraded_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(staff).unwrap();
    inventory.debit_ammunition(staff, u32::MAX);
    let press = WeaponIntent {
        pressed: true,
        ..default()
    };
    assert!(matches!(
        inventory.tick(0., press, &weapons).as_slice(),
        [WeaponEmission::DryFire(_)]
    ));
    assert!(inventory.tick(0.1, press, &weapons).is_empty());
    assert_eq!(inventory.signal, WeaponSignal::DryFire);
    inventory.tick(0.08, default(), &weapons);
    assert_eq!(inventory.signal, WeaponSignal::Idle);
}

#[test]
fn shell_close_keeps_only_the_latest_switch_or_melee() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let gun = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.870mcs_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(gun).unwrap();
    inventory
        .grant(weapons.iter().find(|w| w.id.0 == "weapon.mp40_zm").unwrap())
        .unwrap();
    inventory.bag.slots[0].as_mut().unwrap().magazine -= 1;
    inventory.tick(
        0.,
        WeaponIntent {
            reload: true,
            ..default()
        },
        &weapons,
    );
    inventory.tick(
        0.,
        WeaponIntent {
            pressed: true,
            ..default()
        },
        &weapons,
    );
    assert_eq!(inventory.signal, WeaponSignal::ReloadEnd);
    let sequence = inventory.sequence;
    inventory.tick(
        0.1,
        WeaponIntent {
            slot: Some(1),
            ..default()
        },
        &weapons,
    );
    assert_eq!(inventory.sequence, sequence);
    let mut back = inventory.clone();
    let mut melee = inventory.clone();
    back.tick(
        0.1,
        WeaponIntent {
            cycle: true,
            ..default()
        },
        &weapons,
    );
    melee.tick(
        0.1,
        WeaponIntent {
            melee: true,
            ..default()
        },
        &weapons,
    );
    for state in [&mut inventory, &mut back, &mut melee] {
        state.tick(gun.mechanics.reload_end_seconds, default(), &weapons);
        state.tick(0., default(), &weapons);
        assert_eq!(state.active().unwrap().magazine, gun.magazine - 1);
    }
    assert_eq!(inventory.signal, WeaponSignal::Unequip);
    assert_eq!(back.signal, WeaponSignal::Idle);
    assert_eq!(melee.signal, WeaponSignal::Melee);
}

#[test]
fn holding_fire_through_the_first_shell_does_not_reopen_the_reload() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    for id in ["weapon.870mcs_zm", "weapon.ksg_zm"] {
        let gun = weapons.iter().find(|w| w.id.0 == id).unwrap();
        let mut inventory = WeaponInventory::default();
        inventory.grant(gun).unwrap();
        inventory.bag.slots[0].as_mut().unwrap().magazine = 0;
        let reserve = inventory.reserve(gun);
        inventory.tick(0., default(), &weapons);
        assert_eq!(inventory.signal, WeaponSignal::ReloadStart);

        let trigger = WeaponIntent {
            held: true,
            ..default()
        };
        inventory.tick(gun.mechanics.reload_start_insert, trigger, &weapons);
        assert_eq!(inventory.active().unwrap().magazine, 1);
        assert_eq!(inventory.signal, WeaponSignal::ReloadEnd);
        inventory.tick(gun.mechanics.reload_end_seconds, trigger, &weapons);
        let fired = inventory.tick(0.001, trigger, &weapons);
        assert!(matches!(fired.as_slice(), [WeaponEmission::Shot(weapon)] if weapon == &gun.id));
        assert_eq!(inventory.active().unwrap().magazine, 0);
        assert_eq!(inventory.reserve(gun), reserve - 1);
    }
}

#[test]
fn dual_reload_waits_only_for_the_hand_still_firing() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let right = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.fivesevendw_zm")
        .unwrap();
    let left = right.dual_weapon.as_ref().unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(right).unwrap();
    inventory.tick(
        0.,
        WeaponIntent {
            pressed: true,
            ..default()
        },
        &weapons,
    );
    inventory.tick(
        right.fire_interval,
        WeaponIntent {
            secondary_pressed: true,
            ..default()
        },
        &weapons,
    );
    let sequence = inventory.hand_sequence(true);
    let first = inventory.tick(
        0.01,
        WeaponIntent {
            reload: true,
            ..default()
        },
        &weapons,
    );
    assert!(
        matches!(first.as_slice(), [WeaponEmission::ReloadStarted { weapon, .. }] if weapon == &right.id)
    );
    assert_eq!(inventory.hand_signal(false), WeaponSignal::Reload);
    assert_eq!(inventory.hand_signal(true), WeaponSignal::Fire);
    assert_eq!(inventory.hand_sequence(true), sequence);
    let mut interrupted = inventory.clone();
    let next = inventory.tick(right.fire_interval, default(), &weapons);
    assert!(
        matches!(next.as_slice(), [WeaponEmission::ReloadStarted { weapon, .. }] if weapon == left)
    );
    assert_eq!(inventory.hand_signal(true), WeaponSignal::Reload);
    assert!(inventory.tick(0.01, default(), &weapons).is_empty());
    interrupted.tick(
        0.01,
        WeaponIntent {
            sprint: true,
            ..default()
        },
        &weapons,
    );
    assert!(
        interrupted
            .tick(right.fire_interval, default(), &weapons)
            .is_empty()
    );
    for hand in [false, true] {
        assert!(interrupted.hand_reload_timing(hand).is_none());
    }
}

#[test]
fn ads_reaches_aimed_spread_and_returns_to_hip_on_the_authored_ticks() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let dt = 1. / 60.;
    for (name, enter, leave) in [
        ("weapon.ak74u_zm", 12, 12),
        ("weapon.mp40_zm", 12, 12),
        ("weapon.ballista_zm", 20, 21),
        ("weapon.mg08_zm", 29, 27),
        ("weapon.python_zm", 9, 9),
    ] {
        let weapon = weapons.iter().find(|w| w.id.0 == name).unwrap();
        let mut inventory = WeaponInventory::default();
        inventory.grant(weapon).unwrap();
        let aim = WeaponIntent {
            ads: true,
            ..default()
        };
        for tick in 1..=enter {
            inventory.tick(dt, aim, &weapons);
            assert_eq!(inventory.ads == 1., tick == enter, "{name} aim tick {tick}");
        }
        assert_eq!(
            inventory.spread_angle(weapon, 1.6),
            weapon.mechanics.spread[3]
        );
        for tick in 1..=leave {
            inventory.tick(dt, default(), &weapons);
            assert_eq!(inventory.ads == 0., tick == leave, "{name} hip tick {tick}");
        }
        if enter == leave {
            for _ in 0..enter / 2 {
                inventory.tick(dt, aim, &weapons);
            }
            assert!(inventory.ads > 0. && inventory.ads < 1.);
            for _ in 0..enter / 2 {
                inventory.tick(dt, default(), &weapons);
            }
            assert_eq!(inventory.ads, 0., "{name} interrupted aim");
        }
    }
}

#[test]
fn switches_follow_the_selected_slot_even_before_the_previous_swap_finishes() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let find = |id: &str| weapons.iter().find(|weapon| weapon.id.0 == id).unwrap();
    let dual = find("weapon.fivesevendw_zm");
    let rifle = find("weapon.ak74u_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(dual).unwrap();
    inventory.grant(rifle).unwrap();
    let cycle = WeaponIntent {
        cycle: true,
        ..default()
    };
    let select = |slot| WeaponIntent {
        slot: Some(slot),
        ..default()
    };

    inventory.tick(0., cycle, &weapons);
    let mut three = inventory.clone();
    three.set_third_slot(true, &weapons);
    three.grant(find("weapon.mp40_zm")).unwrap();
    three.tick(dual.mechanics.unequip_seconds, cycle, &weapons);
    assert_eq!(three.active_slot(), 2);

    let sequence = inventory.sequence;
    inventory.tick(0.01, cycle, &weapons);
    assert_eq!(inventory.sequence, sequence);
    inventory.tick(dual.mechanics.unequip_seconds, default(), &weapons);
    assert_eq!(inventory.active_slot(), 0);
    assert_eq!(inventory.signal, WeaponSignal::Equip);

    inventory.tick(0.01, select(1), &weapons);
    let mut cancelled = inventory.clone();
    cancelled.tick(0.01, select(0), &weapons);
    cancelled.tick(dual.mechanics.equip_seconds, default(), &weapons);
    assert_eq!(cancelled.action, WeaponAction::Ready);
    inventory.tick(dual.mechanics.equip_seconds, default(), &weapons);
    assert_eq!(inventory.signal, WeaponSignal::Unequip);
    inventory.tick(dual.mechanics.unequip_seconds, default(), &weapons);
    assert_eq!(inventory.active_slot(), 1);
    inventory.tick(rifle.mechanics.equip_seconds, default(), &weapons);
    assert_eq!(inventory.action, WeaponAction::Ready);
}

#[test]
fn reload_clocks_transfer_and_finish_on_authored_fixed_ticks() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let dt = 1. / 60.;
    // Standard and empty reloads, with and without Speed Cola.
    for (name, empty, scale, transfer, finish) in [
        ("weapon.fivesevendw_zm", false, 1., 78, 114),
        ("weapon.fivesevendw_zm", true, 1., 78, 144),
        ("weapon.fivesevendw_upgraded_zm", false, 0.5, 39, 57),
        ("weapon.fivesevendw_upgraded_zm", true, 0.5, 39, 72),
        ("weapon.ak74u_zm", false, 1., 90, 126),
        ("weapon.ak74u_zm", true, 1., 168, 168),
        ("weapon.mg08_zm", true, 0.5, 86, 153),
        // A per-shell completion is emitted when that shell goes in.
        ("weapon.m32_zm", false, 1., 132, 132),
    ] {
        let weapon = weapons.iter().find(|w| w.id.0 == name).unwrap();
        let mut inventory = WeaponInventory::default();
        let slot = inventory.grant(weapon).unwrap();
        inventory.set_reload_duration_scale(scale);
        let initial = if empty { 0 } else { weapon.magazine - 1 };
        let gun = inventory.bag.slots[slot].as_mut().unwrap();
        gun.magazine = initial;
        gun.left_magazine = gun.left_magazine.map(|_| initial);
        inventory.tick(
            dt,
            WeaponIntent {
                reload: true,
                ..default()
            },
            &weapons,
        );
        for tick in 1..=finish {
            let events = inventory.tick(dt, default(), &weapons);
            let gun = inventory.active().unwrap();
            let rounds = if tick < transfer {
                initial
            } else {
                weapon.magazine
            };
            assert_eq!(gun.magazine, rounds, "{name} tick {tick}");
            if let Some(left) = gun.left_magazine {
                assert_eq!(left, rounds, "{name} left tick {tick}");
            }
            let completed = events
                .iter()
                .filter(|e| matches!(e, WeaponEmission::ReloadCompleted(_)))
                .count();
            let hands = if gun.left_magazine.is_some() { 2 } else { 1 };
            assert_eq!(
                completed,
                if tick == finish { hands } else { 0 },
                "{name} tick {tick}"
            );
        }
    }
}

#[test]
fn max_ammo_refills_both_modes_only_while_the_attachment_is_owned() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let Catalog { weapons } =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    let lookup = |name: &str| weapons.iter().find(|w| w.id.0 == name).unwrap();
    let rifle = lookup("weapon.type95_upgraded_zm");
    let launcher = lookup("weapon.gl_type95_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(rifle).unwrap();
    inventory.refill(&weapons);
    assert_eq!(inventory.reserve(launcher), 0);
    inventory.set_attachment(&rifle.id, Some("gl".into()));
    assert!(inventory.enter_mode(&weapons).is_some());
    for launcher_selected in [true, false] {
        inventory.debit_ammunition(rifle, 3);
        inventory.debit_ammunition(launcher, 1);
        let before = inventory.active().unwrap().magazine;
        inventory.refill(&weapons);
        assert_eq!(inventory.reserve(rifle), 270);
        assert_eq!(inventory.reserve(launcher), 8);
        assert_eq!(inventory.active().unwrap().magazine, before);
        if launcher_selected {
            inventory.revert();
        }
    }
    inventory.debit_ammunition(launcher, 2);
    inventory.set_attachment(&rifle.id, None);
    inventory.refill(&weapons);
    assert_eq!(inventory.reserve(launcher), 6);

    let smg = lookup("weapon.qcw05_upgraded_zm");
    let fire_mode = lookup("weapon.sf_qcw05_upgraded_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(smg).unwrap();
    inventory.set_attachment(&smg.id, Some("sf".into()));
    assert!(inventory.enter_mode(&weapons).is_some());
    inventory.debit_ammunition(fire_mode, 5);
    inventory.refill(&weapons);
    assert_eq!(inventory.reserve(smg), 200);
    assert_eq!(inventory.reserve(fire_mode), 200);
}
