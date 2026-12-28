use crate::origins::content::{FirePattern, WeaponDefinition, WeaponId};
use bevy::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct AmmoSnapshot {
    pub weapon: OwnedWeapon,
    pub reserve: u32,
    pub reserve_capacity: u32,
    pub magazine_capacity: u32,
}
impl AmmoSnapshot {
    pub(crate) fn rounds(&self) -> u32 {
        self.reserve.saturating_add(self.weapon.loaded_rounds())
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct OwnedWeapon {
    pub definition: WeaponId,
    pub magazine: u32,
    pub left_magazine: Option<u32>,
    pub attachment: Option<String>,
    raised: bool,
    shots_since_cycle: u32,
    rechamber_elapsed: Option<f32>,
}
impl OwnedWeapon {
    fn new(definition: &WeaponDefinition) -> Self {
        Self {
            definition: definition.id.clone(),
            magazine: definition.magazine,
            left_magazine: definition.dual_weapon.as_ref().map(|_| definition.magazine),
            attachment: None,
            raised: false,
            shots_since_cycle: 0,
            rechamber_elapsed: None,
        }
    }
    fn loaded_rounds(&self) -> u32 {
        self.magazine
            .saturating_add(self.left_magazine.unwrap_or(0))
    }
    pub(crate) fn fires_left(&self, id: &WeaponId) -> bool {
        self.left_magazine.is_some() && self.definition != *id
    }
    fn attachment_name(&self) -> &str {
        self.attachment.as_deref().unwrap_or("defaultattachment")
    }
    fn consume_rounds(&mut self, definition: &WeaponDefinition, cost: u32) {
        self.magazine -= cost;
        if let Some(cycle) = definition.mechanics.rechamber {
            self.shots_since_cycle += 1;
            if self.shots_since_cycle == cycle.shots {
                self.shots_since_cycle = 0;
                self.rechamber_elapsed = (self.magazine > 0).then_some(0.);
            }
        }
    }
}

// Account for accumulated subtraction error at fixed-step boundaries.
const SWITCH_EPSILON: f32 = 0.00001;

#[cfg(test)]
pub(crate) fn test_weapons() -> &'static [WeaponDefinition] {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<WeaponDefinition>,
    }
    static CATALOG: std::sync::LazyLock<Catalog> = std::sync::LazyLock::new(|| {
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"))
    });
    &CATALOG.weapons
}

#[test]
fn menu_equips_an_owned_weapon_without_replacing_it() {
    let weapons = test_weapons();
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
    inventory.slots[slot].as_mut().unwrap().magazine = 1;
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
    let weapons = test_weapons();
    let mut inventory = WeaponInventory::default();
    for name in ["weapon.dsr50_zm", "weapon.ray_gun_zm"] {
        let weapon = weapons.iter().find(|w| w.id.0 == name).unwrap();
        let slot = inventory.grant(weapon).unwrap();
        inventory.slots[slot].as_mut().unwrap().raised = true;
    }
    for (target, drop_ticks, raise_ticks) in [(1, 45, 48), (0, 48, 45)] {
        inventory.select(target, weapons).unwrap();
        for tick in 1..=drop_ticks {
            inventory.tick(1. / 60., WeaponIntent::default(), weapons);
            assert_eq!(inventory.active_slot() == target, tick == drop_ticks);
        }
        for tick in 1..=raise_ticks {
            assert!(matches!(inventory.action, WeaponAction::Equipping { .. }));
            inventory.tick(1. / 60., WeaponIntent::default(), weapons);
            assert_eq!(inventory.action == WeaponAction::Ready, tick == raise_ticks);
        }
    }
}

const REVIVE_AMMO: &str = "ammo.staff_revive";

impl WeaponDefinition {
    fn ammo_key(&self) -> &str {
        if self.id.0 == "weapon.staff_revive_zm" {
            return REVIVE_AMMO;
        }
        self.ammo_group
            .as_ref()
            .map_or(&self.id.0, |group| &group.0)
    }

    fn upgraded_staff(&self) -> bool {
        self.id.0.starts_with("weapon.staff_") && self.id.0.contains("_upgraded")
    }
    pub(crate) fn intro_shot(&self, shot: u32) -> bool {
        (1..=self.mechanics.intro_fire_shots).contains(&shot)
            && self.mechanics.intro_fire_seconds > 0.
    }
    fn fire_seconds(&self, remaining: u32, shot: u32) -> f32 {
        if remaining == 0 && self.mechanics.last_fire_seconds > 0. {
            self.mechanics.last_fire_seconds
        } else if self.intro_shot(shot) {
            self.mechanics.intro_fire_seconds
        } else {
            self.fire_interval
        }
    }
}
#[test]
fn empty_charged_staff_observes_dry_fire_cooldown_and_returns_to_idle() {
    let weapons = test_weapons();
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
        inventory.tick(0., press, weapons).as_slice(),
        [WeaponEmission::DryFire(_)]
    ));
    assert!(inventory.tick(0.1, press, weapons).is_empty());
    assert_eq!(inventory.signal, WeaponSignal::DryFire);
    inventory.tick(0.08, default(), weapons);
    assert_eq!(inventory.signal, WeaponSignal::Idle);
}

#[test]
fn shell_close_keeps_only_the_latest_switch_or_melee() {
    let weapons = test_weapons();
    let gun = weapons
        .iter()
        .find(|w| w.id.0 == "weapon.870mcs_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(gun).unwrap();
    inventory
        .grant(weapons.iter().find(|w| w.id.0 == "weapon.mp40_zm").unwrap())
        .unwrap();
    inventory.slots[0].as_mut().unwrap().magazine -= 1;
    inventory.tick(
        0.,
        WeaponIntent {
            reload: true,
            ..default()
        },
        weapons,
    );
    inventory.tick(
        0.,
        WeaponIntent {
            pressed: true,
            ..default()
        },
        weapons,
    );
    assert_eq!(inventory.signal, WeaponSignal::ReloadEnd);
    let sequence = inventory.sequence;
    inventory.tick(
        0.1,
        WeaponIntent {
            slot: Some(1),
            ..default()
        },
        weapons,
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
        weapons,
    );
    melee.tick(
        0.1,
        WeaponIntent {
            melee: true,
            ..default()
        },
        weapons,
    );
    for state in [&mut inventory, &mut back, &mut melee] {
        state.tick(gun.mechanics.reload_end_seconds, default(), weapons);
        state.tick(0., default(), weapons);
        assert_eq!(state.active().unwrap().magazine, gun.magazine - 1);
    }
    assert_eq!(inventory.signal, WeaponSignal::Unequip);
    assert_eq!(back.signal, WeaponSignal::Idle);
    assert_eq!(melee.signal, WeaponSignal::Melee);
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShellPhase {
    Start,
    Loop,
    End,
}

#[test]
fn empty_shotgun_starts_the_authored_reload_without_transferring_rounds() {
    let weapons = test_weapons();
    let gun = weapons
        .iter()
        .find(|weapon| weapon.id.0 == "weapon.870mcs_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    assert_eq!(inventory.action, WeaponAction::Ready);
    assert_eq!(inventory.signal, WeaponSignal::Idle);
    let slot = inventory.grant(gun).unwrap();
    inventory.slots[slot].as_mut().unwrap().magazine = 0;
    let reserve = inventory.reserve(gun);
    inventory.tick(0., WeaponIntent::default(), weapons);
    assert_eq!(inventory.signal, WeaponSignal::ReloadStart);
    let duration = gun.mechanics.reload_start_seconds;
    assert_eq!(
        inventory.action,
        WeaponAction::ShellReload {
            remaining: duration,
            phase: ShellPhase::Start,
            inserted: gun.mechanics.reload_start_insert > duration,
        }
    );
    assert_eq!(inventory.active().unwrap().magazine, 0);
    assert_eq!(inventory.reserve(gun), reserve);
}

#[test]
fn holding_fire_through_the_first_shell_does_not_reopen_the_reload() {
    let weapons = test_weapons();
    for id in ["weapon.870mcs_zm", "weapon.ksg_zm"] {
        let gun = weapons.iter().find(|w| w.id.0 == id).unwrap();
        let mut inventory = WeaponInventory::default();
        inventory.grant(gun).unwrap();
        inventory.slots[0].as_mut().unwrap().magazine = 0;
        let reserve = inventory.reserve(gun);
        inventory.tick(0., default(), weapons);
        assert_eq!(inventory.signal, WeaponSignal::ReloadStart);

        let trigger = WeaponIntent {
            held: true,
            ..default()
        };
        inventory.tick(gun.mechanics.reload_start_insert, trigger, weapons);
        assert_eq!(inventory.active().unwrap().magazine, 1);
        assert_eq!(inventory.signal, WeaponSignal::ReloadEnd);
        inventory.tick(gun.mechanics.reload_end_seconds, trigger, weapons);
        let fired = inventory.tick(0.001, trigger, weapons);
        assert!(matches!(fired.as_slice(), [WeaponEmission::Shot(weapon)] if weapon == &gun.id));
        assert_eq!(inventory.active().unwrap().magazine, 0);
        assert_eq!(inventory.reserve(gun), reserve - 1);
    }
}

#[derive(Clone, Default)]
struct AmmoPool {
    rounds: u32,
    capacity: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct FiredRound {
    elapsed: f32,
    interval: f32,
    last: bool,
}
impl FiredRound {
    fn new(interval: f32, remaining: u32) -> Self {
        Self {
            elapsed: 0.,
            interval,
            last: remaining == 0,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct WeaponHand {
    cooldown: f32,
    reload_requested: bool,
    reload: Option<HandReload>,
    signal: WeaponSignal,
    sequence: u64,
    shot: Option<FiredRound>,
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct HandReload {
    duration: f32,
    remaining: f32,
    transfer: f32,
    transferred: bool,
}

/// Presentation clocks for a remote weapon. Ammunition and ownership remain
/// separate so applying a pose can never grant a weapon or advance simulation.
#[cfg(not(feature = "renzora"))]
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct WeaponPlayback {
    pub(crate) action: WeaponAction,
    pub(crate) signal: WeaponSignal,
    pub(crate) sequence: u64,
    pub(crate) ads: f32,
    charge: u32,
    burst_shots: u32,
    cooldown: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    shot: Option<FiredRound>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hands: Option<[WeaponHand; 2]>,
}

#[cfg(not(feature = "renzora"))]
impl WeaponInventory {
    pub(crate) fn playback(&self) -> WeaponPlayback {
        WeaponPlayback {
            action: self.action,
            signal: self.signal,
            sequence: self.sequence,
            ads: self.ads,
            charge: self.charge_level,
            burst_shots: self.shots_in_run,
            cooldown: self.cooldown,
            shot: self.shot,
            hands: self
                .active()
                .is_some_and(|gun| gun.left_magazine.is_some())
                .then_some(self.hands),
        }
    }

    pub(crate) fn apply_playback(&mut self, playback: WeaponPlayback) {
        self.action = playback.action;
        self.signal = playback.signal;
        self.sequence = playback.sequence;
        self.ads = playback.ads;
        self.charge_level = playback.charge;
        self.shots_in_run = playback.burst_shots;
        self.cooldown = playback.cooldown;
        self.shot = playback.shot;
        self.hands = playback.hands.unwrap_or_default();
    }
}

#[cfg(not(feature = "renzora"))]
#[test]
fn weapon_playback_roundtrip_preserves_shots_without_transferring_ammo() {
    let weapons = test_weapons();
    for id in ["weapon.c96_zm", "weapon.fivesevendw_zm"] {
        let gun = weapons.iter().find(|w| w.id.0 == id).unwrap();
        let mut authority = WeaponInventory::default();
        authority.grant(gun).unwrap();
        let mut view = authority.clone();
        for intent in [
            WeaponIntent {
                pressed: true,
                ..default()
            },
            WeaponIntent {
                secondary_pressed: true,
                ..default()
            },
            WeaponIntent {
                reload: true,
                ..default()
            },
        ] {
            authority.tick(gun.fire_interval, intent, weapons);
            let bytes = serde_json::to_vec(&authority.playback()).unwrap();
            view.apply_playback(serde_json::from_slice(&bytes).unwrap());
            assert_eq!(view.playback(), authority.playback());
            assert_eq!(view.active().unwrap().magazine, gun.magazine);
            for left in [false, true] {
                assert_eq!(
                    view.hand_shot_elapsed(left),
                    authority.hand_shot_elapsed(left)
                );
                assert_eq!(
                    view.hand_reload_timing(left),
                    authority.hand_reload_timing(left)
                );
            }
        }
    }
}

#[test]
fn shot_playback_tracks_each_hand_without_restarting_on_following_ticks() {
    let weapons = test_weapons();
    for id in ["weapon.c96_zm", "weapon.fivesevendw_zm"] {
        let gun = weapons.iter().find(|w| w.id.0 == id).unwrap();
        let mut inventory = WeaponInventory::default();
        inventory.grant(gun).unwrap();
        assert_eq!(inventory.hand_shot_elapsed(false), None);
        inventory.tick(
            0.,
            WeaponIntent {
                pressed: true,
                ..default()
            },
            weapons,
        );
        assert_eq!(inventory.hand_signal(false), WeaponSignal::Fire);
        assert_eq!(inventory.hand_shot_elapsed(false), Some(0.));
        assert!(!inventory.hand_last_shot(false));
        let sequence = inventory.hand_sequence(false);
        inventory.tick(0.01, default(), weapons);
        assert_eq!(inventory.hand_shot_elapsed(false), Some(0.01));
        assert_eq!(inventory.hand_sequence(false), sequence);
        if gun.dual_weapon.is_some() {
            assert_eq!(inventory.hand_shot_elapsed(true), None);
            assert_eq!(inventory.hand_signal(true), WeaponSignal::Idle);
        }
    }
}

#[test]
fn ammo_updates_keep_both_magazines_and_only_refill_missing_reserve() {
    let gun = test_weapons()
        .iter()
        .find(|w| w.id.0 == "weapon.fivesevendw_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    inventory.grant(gun).unwrap();
    inventory
        .set_ammo(gun, 3, Some(5), gun.reserve - 2)
        .unwrap();
    assert_eq!(inventory.add_reserve(gun, gun.magazine), 2);
    assert_eq!(inventory.add_reserve(gun, gun.magazine), 0);
    let snapshot = inventory.ammo_snapshot(gun).unwrap();
    assert_eq!(snapshot.reserve, gun.reserve);
    assert_eq!(snapshot.weapon.magazine, 3);
    assert_eq!(snapshot.weapon.left_magazine, Some(5));

    let mut upgraded = gun.clone();
    upgraded.magazine += 4;
    upgraded.reserve += 10;
    inventory.restore_received(&upgraded, &snapshot);
    let restored = inventory.active().unwrap();
    assert_eq!(restored.magazine, 7);
    assert_eq!(restored.left_magazine, Some(9));
    assert_eq!(inventory.reserve(&upgraded), upgraded.reserve);
}

#[test]
fn dual_reload_waits_only_for_the_hand_still_firing() {
    let weapons = test_weapons();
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
        weapons,
    );
    inventory.tick(
        right.fire_interval,
        WeaponIntent {
            secondary_pressed: true,
            ..default()
        },
        weapons,
    );
    let sequence = inventory.hand_sequence(true);
    let first = inventory.tick(
        0.01,
        WeaponIntent {
            reload: true,
            ..default()
        },
        weapons,
    );
    assert!(
        matches!(first.as_slice(), [WeaponEmission::ReloadStarted { weapon, .. }] if weapon == &right.id)
    );
    assert_eq!(inventory.hand_signal(false), WeaponSignal::Reload);
    assert_eq!(inventory.hand_signal(true), WeaponSignal::Fire);
    assert_eq!(inventory.hand_sequence(true), sequence);
    let mut interrupted = inventory.clone();
    let next = inventory.tick(right.fire_interval, default(), weapons);
    assert!(
        matches!(next.as_slice(), [WeaponEmission::ReloadStarted { weapon, .. }] if weapon == left)
    );
    assert_eq!(inventory.hand_signal(true), WeaponSignal::Reload);
    assert!(inventory.tick(0.01, default(), weapons).is_empty());
    interrupted.tick(
        0.01,
        WeaponIntent {
            sprint: true,
            ..default()
        },
        weapons,
    );
    assert!(
        interrupted
            .tick(right.fire_interval, default(), weapons)
            .is_empty()
    );
    for hand in [false, true] {
        assert!(interrupted.hand_reload_timing(hand).is_none());
    }
}

#[derive(Component, Clone)]
pub struct WeaponInventory {
    slots: [Option<OwnedWeapon>; 4],
    active: usize,
    capacity: usize,
    ammunition: BTreeMap<String, AmmoPool>,
    pub action: WeaponAction,
    cooldown: f32,
    hands: [WeaponHand; 2],
    burst: u32,
    pub(crate) shots_in_run: u32,
    pub sequence: u64,
    pub signal: WeaponSignal,
    shot: Option<FiredRound>,
    pub ads: f32,
    pub charge_level: u32,
    charging: f32,
    staff_backup: Option<OwnedWeapon>,
    revive_ammo: BTreeMap<WeaponId, (u32, AmmoPool)>,
    alternate_backup: Option<OwnedWeapon>,
    alternate_ammo: BTreeMap<WeaponId, OwnedWeapon>,
    melee_override: Option<WeaponId>,
    zoom_level: usize,
    stored_staff: BTreeMap<WeaponId, AmmoSnapshot>,
    weapon_ammo: BTreeMap<WeaponId, (String, u32, u32)>,
    ads_leaving: bool,
    ads_requested: bool,
    spread_amount: f32,
    spread_angles: Option<Vec2>,
    pending: WeaponIntent,
    reload_duration_scale: f32,
    pub firing: crate::origins::content::PerkFiringDefinition,
}
impl Default for WeaponInventory {
    fn default() -> Self {
        Self {
            slots: [None, None, None, None],
            active: 0,
            capacity: 2,
            ammunition: BTreeMap::new(),
            action: WeaponAction::Ready,
            cooldown: 0.,
            hands: default(),
            burst: 0,
            shots_in_run: 0,
            sequence: 0,
            signal: WeaponSignal::Idle,
            shot: None,
            ads: 0.,
            charge_level: 0,
            charging: 0.,
            staff_backup: None,
            revive_ammo: BTreeMap::new(),
            alternate_backup: None,
            alternate_ammo: BTreeMap::new(),
            melee_override: None,
            zoom_level: 0,
            stored_staff: BTreeMap::new(),
            weapon_ammo: BTreeMap::new(),
            ads_leaving: false,
            ads_requested: false,
            spread_amount: 0.,
            spread_angles: None,
            pending: WeaponIntent::default(),
            reload_duration_scale: 1.,
            firing: default(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

#[test]
fn network_weapon_actions_preserve_partial_reloads_and_swaps() {
    for (action, signal) in [
        (
            WeaponAction::ShellReload {
                remaining: 0.125,
                phase: ShellPhase::Loop,
                inserted: true,
            },
            WeaponSignal::ShellInsert,
        ),
        (
            WeaponAction::Unequipping {
                remaining: 0.25,
                duration: 0.75,
                target: Some(1),
            },
            WeaponSignal::Unequip,
        ),
        (
            WeaponAction::Melee {
                remaining: 0.5,
                hit: false,
            },
            WeaponSignal::Melee,
        ),
    ] {
        let frame = serde_json::to_vec(&(action, signal)).unwrap();
        let decoded: (WeaponAction, WeaponSignal) = serde_json::from_slice(&frame).unwrap();
        assert_eq!(decoded, (action, signal));
    }
}

#[derive(Clone, Copy, Debug, Default)]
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

#[test]
fn stowing_a_weapon_releases_aim_and_attack_inputs_but_keeps_the_cooldown() {
    let mut gun = WeaponInventory {
        ads: 1.,
        ads_requested: true,
        charge_level: 2,
        burst: 3,
        cooldown: 0.15,
        pending: WeaponIntent {
            pressed: true,
            secondary_pressed: true,
            ..default()
        },
        ..default()
    };
    gun.stow();
    assert_eq!(gun.ads, 0.);
    assert!(!gun.native_ads_requested());
    assert_eq!((gun.charge_level, gun.burst), (0, 0));
    assert!(!gun.pending.pressed && !gun.pending.secondary_pressed);
    assert_eq!(gun.cooldown, 0.15);
}

#[test]
fn ads_reaches_aimed_spread_and_returns_to_hip_on_the_authored_ticks() {
    let weapons = test_weapons();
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
            inventory.tick(dt, aim, weapons);
            assert_eq!(inventory.ads == 1., tick == enter, "{name} aim tick {tick}");
        }
        assert_eq!(
            inventory.spread_angle(weapon, 1.6),
            weapon.mechanics.spread[3]
        );
        for tick in 1..=leave {
            inventory.tick(dt, default(), weapons);
            assert_eq!(inventory.ads == 0., tick == leave, "{name} hip tick {tick}");
        }
        if enter == leave {
            for _ in 0..enter / 2 {
                inventory.tick(dt, aim, weapons);
            }
            assert!(inventory.ads > 0. && inventory.ads < 1.);
            for _ in 0..enter / 2 {
                inventory.tick(dt, default(), weapons);
            }
            assert_eq!(inventory.ads, 0., "{name} interrupted aim");
        }
    }
}

#[test]
fn switches_follow_the_selected_slot_even_before_the_previous_swap_finishes() {
    let weapons = test_weapons();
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

    inventory.tick(0., cycle, weapons);
    let mut three = inventory.clone();
    three.set_third_slot(true, weapons);
    three.grant(find("weapon.mp40_zm")).unwrap();
    three.tick(dual.mechanics.unequip_seconds, cycle, weapons);
    assert_eq!(three.active_slot(), 2);

    let sequence = inventory.sequence;
    inventory.tick(0.01, cycle, weapons);
    assert_eq!(inventory.sequence, sequence);
    inventory.tick(dual.mechanics.unequip_seconds, default(), weapons);
    assert_eq!(inventory.active_slot(), 0);
    assert_eq!(inventory.signal, WeaponSignal::Equip);

    inventory.tick(0.01, select(1), weapons);
    let mut cancelled = inventory.clone();
    cancelled.tick(0.01, select(0), weapons);
    cancelled.tick(dual.mechanics.equip_seconds, default(), weapons);
    assert_eq!(cancelled.action, WeaponAction::Ready);
    inventory.tick(dual.mechanics.equip_seconds, default(), weapons);
    assert_eq!(inventory.signal, WeaponSignal::Unequip);
    inventory.tick(dual.mechanics.unequip_seconds, default(), weapons);
    assert_eq!(inventory.active_slot(), 1);
    inventory.tick(rifle.mechanics.equip_seconds, default(), weapons);
    assert_eq!(inventory.action, WeaponAction::Ready);
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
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
        match self {
            Self::None => 0,
            Self::Helmet => 1,
            Self::Head => 2,
            Self::Neck => 3,
            Self::UpperTorso => 4,
            Self::MidTorso | Self::Torso | Self::Powerplant => 5,
            Self::LowerTorso => 6,
            Self::RightUpperArm | Self::RightArm | Self::Arm => 7,
            Self::LeftUpperArm | Self::LeftArm => 8,
            Self::RightLowerArm => 9,
            Self::LeftLowerArm => 10,
            Self::RightHand => 11,
            Self::LeftHand => 12,
            Self::RightUpperLeg | Self::Leg => 13,
            Self::LeftUpperLeg => 14,
            Self::RightLowerLeg => 15,
            Self::LeftLowerLeg => 16,
            Self::RightFoot => 17,
            Self::LeftFoot => 18,
            Self::Gun => 19,
            Self::Shield => 20,
        }
    }
    pub fn head(self) -> bool {
        matches!(self, Self::Head | Self::Helmet)
    }
    pub fn left_arm(self) -> bool {
        matches!(
            self,
            Self::LeftArm | Self::LeftUpperArm | Self::LeftLowerArm | Self::LeftHand
        )
    }
    pub fn right_arm(self) -> bool {
        matches!(
            self,
            Self::Arm
                | Self::RightArm
                | Self::RightUpperArm
                | Self::RightLowerArm
                | Self::RightHand
        )
    }
    pub fn leg(self) -> bool {
        matches!(
            self,
            Self::Leg
                | Self::RightUpperLeg
                | Self::LeftUpperLeg
                | Self::RightLowerLeg
                | Self::LeftLowerLeg
                | Self::RightFoot
                | Self::LeftFoot
        )
    }
}
pub fn damage_at(definition: &WeaponDefinition, distance: f32, region: HitRegion) -> u32 {
    if definition.mechanics.delivery == crate::origins::content::WeaponDelivery::Melee {
        return definition.damage;
    }
    let [near, far] = definition.mechanics.damage_range;
    let fraction = if far > near {
        ((distance - near) / (far - near)).clamp(0., 1.)
    } else {
        0.
    };
    let damage = definition.damage as f32
        + (definition.mechanics.minimum_damage as f32 - definition.damage as f32) * fraction;
    location_damage(definition, damage as u32, region)
}
pub fn location_damage(definition: &WeaponDefinition, damage: u32, region: HitRegion) -> u32 {
    if definition.mechanics.delivery == crate::origins::content::WeaponDelivery::Melee {
        return damage;
    }
    (damage as f64 * definition.mechanics.hit_multipliers[region.native_index()] as f64)
        .trunc()
        .max(1.) as u32
}

pub fn sample(seed: u64) -> f32 {
    let mut value = seed.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 40) as f32 / (1_u32 << 24) as f32
}
pub fn spread_direction(rotation: Quat, degrees: f32, seed: u64) -> Dir3 {
    let radius = sample(seed) * degrees.to_radians().tan();
    let angle = sample(seed.wrapping_add(1)) * std::f32::consts::TAU;
    Dir3::new(rotation * Vec3::new(radius * angle.cos(), radius * angle.sin(), -1.))
        .unwrap_or(Dir3::NEG_Z)
}

#[test]
fn pellets_share_the_shot_spread_but_sample_separate_directions() {
    let gun = test_weapons()
        .iter()
        .find(|w| w.id.0 == "weapon.870mcs_zm")
        .unwrap();
    let mut inventory = WeaponInventory::default();
    let aim = Quat::from_rotation_y(0.6);
    let spread = inventory.spread_angle(gun, 1.6);
    let rays: Vec<_> = inventory
        .attack_directions(aim, 1.6, Some(gun), u64::MAX)
        .collect();
    assert_eq!(rays.len(), 4);
    assert_eq!(rays[0], spread_direction(aim, spread, u64::MAX));
    for (i, ray) in rays.iter().enumerate() {
        assert!(!rays[..i].contains(ray));
    }
    assert_eq!(inventory.attack_directions(aim, 1.6, None, 0).count(), 1);
}

// Reload markers are authored in milliseconds. Repeated 60 Hz subtraction
// can leave a few microseconds at a marker and slip a whole simulation tick.
const RELOAD_EPSILON: f32 = 0.00001;

fn reload_remaining(remaining: f32, dt: f32) -> f32 {
    if remaining <= dt + RELOAD_EPSILON {
        0.
    } else {
        remaining - dt
    }
}

#[test]
fn reload_clocks_transfer_and_finish_on_authored_fixed_ticks() {
    let weapons = test_weapons();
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
        let gun = inventory.slots[slot].as_mut().unwrap();
        gun.magazine = initial;
        gun.left_magazine = gun.left_magazine.map(|_| initial);
        inventory.tick(
            dt,
            WeaponIntent {
                reload: true,
                ..default()
            },
            weapons,
        );
        for tick in 1..=finish {
            let events = inventory.tick(dt, default(), weapons);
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

impl WeaponInventory {
    pub(crate) fn jump_spread(&mut self) {
        self.spread_amount = (self.spread_amount + 64. / 255.).min(1.);
    }

    pub(crate) fn update_spread(
        &mut self,
        player: &crate::player::Player,
        moving: bool,
        base_speed: f32,
        dt: f32,
        definitions: &[WeaponDefinition],
    ) {
        let angles = Vec2::new(player.yaw, player.pitch);
        let previous = self.spread_angles.replace(angles).unwrap_or(angles);
        let Some(profile) = self
            .definition(definitions)
            .and_then(|w| w.mechanics.hip_spread)
        else {
            return;
        };
        if self.ads == 1. {
            self.spread_amount = 0.;
            return;
        }
        let delta = (angles - previous).map(|angle| {
            (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
        });
        let mut added = delta.abs().element_sum().to_degrees() * 0.01 * profile.turn_add;
        let speed = player.velocity.xz().length();
        if moving && speed > 11. * crate::assets::SOURCE_UNIT_METERS {
            added += dt * speed / base_speed * profile.move_add;
        }
        if !player.grounded {
            added += dt * 2.56;
        }
        if profile.decay == 0. {
            self.spread_amount = (self.spread_amount - dt).max(0.);
        } else if added > 0. {
            self.spread_amount = (self.spread_amount + added).min(1.);
        } else {
            let stance = if !player.grounded {
                0.5
            } else if player.prone {
                profile.stance_decay[1]
            } else if player.crouched {
                profile.stance_decay[0]
            } else {
                1.
            };
            self.spread_amount = (self.spread_amount - dt * profile.decay * stance).max(0.);
        }
    }

    pub(crate) fn spread_angle(&self, weapon: &WeaponDefinition, eye_height: f32) -> f32 {
        let minimum = weapon.mechanics.spread;
        let maximum = weapon
            .mechanics
            .hip_spread
            .map_or([minimum[0], minimum[1], minimum[2]], |profile| {
                profile.maximum
            });
        let eye = (eye_height / crate::assets::SOURCE_UNIT_METERS).clamp(11., 60.);
        let (low, high, fraction) = if eye <= 40. {
            (2, 1, (eye - 11.) / 29.)
        } else {
            (1, 0, (eye - 40.) / 20.)
        };
        let hip_min = minimum[low] + (minimum[high] - minimum[low]) * fraction;
        let hip_max = maximum[low] + (maximum[high] - maximum[low]) * fraction;
        let base = if self.ads == 1. { minimum[3] } else { hip_min };
        let spread = base + (hip_max - base) * self.spread_amount;
        let perk_scale = if self.ads == 1. {
            1.
        } else {
            self.firing.hip_spread_scale
        };
        spread * perk_scale * self.attachment_spread()
    }

    pub fn cancel_charge(&mut self) {
        self.charging = 0.;
        self.charge_level = 0;
    }
    pub fn set_melee_override(&mut self, weapon: Option<WeaponId>) {
        if !matches!(self.action, WeaponAction::Melee { .. }) {
            self.melee_override = weapon;
        }
    }
    pub fn melee_definition<'a>(
        &self,
        definitions: &'a [WeaponDefinition],
    ) -> Option<&'a WeaponDefinition> {
        if let Some(id) = &self.melee_override {
            return definitions.iter().find(|w| w.id == *id);
        }
        let active = self.staff_backup.as_ref().or_else(|| self.active())?;
        let family = active
            .definition
            .0
            .strip_prefix("weapon.staff_")?
            .strip_suffix("_upgraded_zm")?;
        let melee = format!("weapon.staff_{family}_melee_zm");
        definitions.iter().find(|w| w.id.0 == melee)
    }
    // Select fire shares the parent's magazine. An underbarrel launcher has its own.
    fn sync_magazine(&self, parent: &mut OwnedWeapon, alternate: &OwnedWeapon) {
        if self
            .weapon_ammo
            .get(&parent.definition)
            .zip(self.weapon_ammo.get(&alternate.definition))
            .is_some_and(|(a, b)| a.0 == b.0)
        {
            parent.magazine = alternate.magazine;
        }
    }
    fn restore_staff_mode(&mut self) {
        if let Some(original) = self.staff_backup.take() {
            let magazine = self.active().expect("equipped revive staff").magazine;
            let reserve = self
                .ammunition
                .remove(REVIVE_AMMO)
                .expect("equipped revive staff has its own ammunition");
            self.revive_ammo
                .insert(original.definition.clone(), (magazine, reserve));
            self.slots[self.active] = Some(original);
        }
        if let Some(mut original) = self.alternate_backup.take() {
            if let Some(alternate) = self.slots[self.active].take() {
                self.sync_magazine(&mut original, &alternate);
                self.alternate_ammo
                    .insert(alternate.definition.clone(), alternate);
            }
            self.slots[self.active] = Some(original);
        }
    }
    pub fn toggle_staff_mode(&mut self, definitions: &[WeaponDefinition]) -> bool {
        if self.action != WeaponAction::Ready {
            return false;
        }
        let Some(current) = self.definition(definitions) else {
            return false;
        };
        if self.staff_backup.is_some() || current.upgraded_staff() {
            self.lower_weapon(current.mechanics.unequip_seconds, None);
            return true;
        }
        self.switch_alternate(definitions)
    }
    fn switch_alternate(&mut self, definitions: &[WeaponDefinition]) -> bool {
        if self.staff_backup.is_some() || self.alternate_backup.is_some() {
            self.restore_staff_mode();
        } else if !self.equip_alternate(definitions) {
            return false;
        }
        let Some(weapon) = self.definition(definitions) else {
            return false;
        };
        self.cancel_action();
        let duration = weapon.mechanics.equip_seconds;
        self.action = WeaponAction::Equipping {
            remaining: duration,
            duration,
        };
        self.emit(WeaponSignal::Equip);
        true
    }
    fn equip_alternate(&mut self, definitions: &[WeaponDefinition]) -> bool {
        let Some(current) = self.definition(definitions) else {
            return false;
        };
        let staff = current.upgraded_staff();
        let alternate = if staff {
            definitions
                .iter()
                .find(|w| w.id.0 == "weapon.staff_revive_zm")
        } else {
            current
                .attachments
                .get(self.attachment())
                .and_then(|a| a.alternate.as_ref())
                .or(current.mechanics.alternate.as_ref())
                .and_then(|id| definitions.iter().find(|w| w.id == *id))
        };
        let Some(alternate) = alternate else {
            return false;
        };
        let active = self.slots[self.active].take().expect("active weapon");
        let group = alternate.ammo_key();
        let initial = AmmoPool {
            rounds: alternate.mechanics.starting_reserve,
            capacity: alternate.reserve,
        };
        let magazine = if staff {
            let (magazine, reserve) = self
                .revive_ammo
                .remove(&active.definition)
                .unwrap_or((alternate.magazine, initial));
            self.ammunition.insert(group.to_owned(), reserve);
            self.staff_backup = Some(active);
            magazine
        } else {
            let magazine = if current.ammo_key() == group {
                active.magazine
            } else {
                self.alternate_ammo
                    .remove(&alternate.id)
                    .map_or(alternate.magazine, |w| w.magazine)
            };
            self.weapon_ammo.insert(
                alternate.id.clone(),
                (group.to_owned(), alternate.magazine, alternate.reserve),
            );
            self.alternate_backup = Some(active);
            self.ammunition.entry(group.to_owned()).or_insert(initial);
            magazine
        };
        self.slots[self.active] = Some(OwnedWeapon {
            magazine,
            raised: true,
            ..OwnedWeapon::new(alternate)
        });
        true
    }
    pub fn toggle_zoom(&mut self, definition: &WeaponDefinition) {
        if definition
            .attachments
            .get(self.attachment())
            .is_some_and(|a| a.ads_fov.len() > 1)
        {
            self.zoom_level ^= 1;
        }
    }
    pub(crate) fn ads_overlay<'a>(
        &self,
        definition: &'a WeaponDefinition,
    ) -> Option<&'a crate::origins::ContentId> {
        definition
            .attachments
            .get(self.attachment())?
            .ads_overlay
            .as_ref()
    }
    pub fn effective_ads_fov(&self, definition: &WeaponDefinition) -> f32 {
        definition
            .attachments
            .get(self.attachment())
            .and_then(|a| {
                a.ads_fov
                    .get(self.zoom_level.min(a.ads_fov.len().saturating_sub(1)))
            })
            .copied()
            .unwrap_or(definition.mechanics.ads_fov)
    }
    pub fn effective_ads_sight<'a>(
        &self,
        definition: &'a WeaponDefinition,
    ) -> Option<&'a crate::origins::content::AdsSight> {
        definition
            .attachments
            .get(self.attachment())
            .and_then(|a| a.ads_sight.as_ref())
            .or(definition.mechanics.ads_sight.as_ref())
    }
    pub fn ads_zoom(&self, mechanics: &crate::origins::content::WeaponMechanics) -> f32 {
        let fraction = mechanics.ads_zoom_fraction[usize::from(self.ads_leaving)];
        if fraction <= 0. {
            return if self.ads >= 1. { 1. } else { 0. };
        }
        ((self.ads - (1. - fraction)) / fraction).clamp(0., 1.)
    }
    pub(crate) fn native_ads_requested(&self) -> bool {
        self.ads_requested
    }
    pub fn ads_fov(&self, hip_vertical: f32, definition: &WeaponDefinition) -> f32 {
        let mechanics = &definition.mechanics;
        let horizontal = |vertical: f32| 2. * (vertical.to_radians() * 0.5).tan().atan2(0.75);
        let hip = horizontal(hip_vertical);
        let aimed = horizontal(self.effective_ads_fov(definition));
        let zoom = definition
            .attachments
            .get(self.attachment())
            .and_then(|a| a.ads_zoom_fraction)
            .map_or_else(
                || self.ads_zoom(mechanics),
                |fractions| {
                    let fraction = fractions[usize::from(self.ads_leaving)];
                    if fraction <= 0. {
                        if self.ads >= 1. { 1. } else { 0. }
                    } else {
                        ((self.ads - (1. - fraction)) / fraction).clamp(0., 1.)
                    }
                },
            );
        2. * (((hip + (aimed - hip) * zoom) * 0.5).tan() * 0.75).atan()
    }
    pub fn set_reload_duration_scale(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0. && scale <= 1. {
            self.reload_duration_scale = scale;
        }
    }
    pub fn reload_duration_scale(&self) -> f32 {
        self.reload_duration_scale
    }
    pub fn reload_timing(&self, definition: &WeaponDefinition) -> Option<(f32, f32)> {
        match self.action {
            WeaponAction::Reloading {
                remaining, empty, ..
            } => Some((
                if empty {
                    definition.mechanics.empty_reload
                } else {
                    definition.reload_seconds
                },
                remaining,
            )),
            WeaponAction::ShellReload {
                remaining, phase, ..
            } => Some((
                match phase {
                    ShellPhase::Start => definition.mechanics.reload_start_seconds,
                    ShellPhase::Loop => definition.reload_seconds,
                    ShellPhase::End => definition.mechanics.reload_end_seconds,
                },
                remaining,
            )),
            _ => None,
        }
        .filter(|(duration, _)| *duration > 0.)
    }
    pub fn shot_elapsed(&self) -> Option<f32> {
        self.shot.map(|shot| shot.elapsed)
    }

    pub(crate) fn fire_ready(&self) -> bool {
        self.action == WeaponAction::Ready
            && self.active().is_some_and(|weapon| {
                if weapon.left_magazine.is_some() {
                    self.hands[0].cooldown == 0. && self.hands[0].reload.is_none()
                } else {
                    self.cooldown == 0. && weapon.rechamber_elapsed.is_none()
                }
            })
    }

    pub fn presentation_timing(
        &self,
        definition: &WeaponDefinition,
        melee: &WeaponDefinition,
    ) -> Option<(f32, f32)> {
        if let Some(cycle) = definition.mechanics.rechamber {
            let active = self.active()?;
            match self.signal {
                WeaponSignal::Fire => {
                    return Some((self.shot?.interval, self.cooldown));
                }
                WeaponSignal::Rechamber => {
                    return Some((cycle.seconds, cycle.seconds - active.rechamber_elapsed?));
                }
                _ => {}
            }
        }
        self.reload_timing(definition).or_else(|| {
            match self.action {
                WeaponAction::Equipping {
                    remaining,
                    duration,
                }
                | WeaponAction::Unequipping {
                    remaining,
                    duration,
                    ..
                } => Some((duration, remaining)),
                WeaponAction::Melee { remaining, .. } => Some((
                    melee.mechanics.melee_seconds[1].max(melee.mechanics.melee_seconds[0]),
                    remaining,
                )),
                _ => None,
            }
            .filter(|(duration, _)| *duration > 0.)
        })
    }
    pub fn active(&self) -> Option<&OwnedWeapon> {
        self.slots[self.active].as_ref()
    }
    pub fn attachment(&self) -> &str {
        self.active()
            .map_or("defaultattachment", OwnedWeapon::attachment_name)
    }
    pub fn set_attachment(&mut self, id: &WeaponId, attachment: Option<String>) {
        if let Some(weapon) = self
            .slots
            .iter_mut()
            .flatten()
            .find(|w| w.definition == *id)
        {
            weapon.attachment = attachment;
        }
    }
    pub fn attachment_spread(&self) -> f32 {
        1.
    }
    pub fn attachment_range(&self) -> f32 {
        match self.attachment() {
            "extbarrel" => 1.16,
            "silencer" => 0.7,
            _ => 1.,
        }
    }
    // Alternate fire replaces the active slot, but its parent is still owned.
    pub(crate) fn owned_ids(&self) -> impl Iterator<Item = &WeaponId> {
        self.slots
            .iter()
            .flatten()
            .chain(&self.staff_backup)
            .chain(&self.alternate_backup)
            .map(|weapon| &weapon.definition)
    }
    pub(crate) fn owns_staff(&self, id: &str) -> bool {
        self.owned_ids().any(|weapon| weapon.0 == id)
    }
    pub(crate) fn store_staff(&mut self, weapon: &OwnedWeapon) {
        if !weapon.definition.0.starts_with("weapon.staff_") {
            return;
        }
        let Some((group, magazine, reserve)) = self.weapon_ammo.get(&weapon.definition) else {
            return;
        };
        self.stored_staff.insert(
            weapon.definition.clone(),
            AmmoSnapshot {
                weapon: weapon.clone(),
                magazine_capacity: *magazine,
                reserve_capacity: *reserve,
                reserve: self.ammunition.get(group).map_or(0, |pool| pool.rounds),
            },
        );
    }
    pub fn exchange_staff(
        &mut self,
        definition: &WeaponDefinition,
    ) -> Result<usize, InventoryError> {
        if self.action != WeaponAction::Ready {
            return Err(InventoryError::Busy);
        }
        self.restore_staff_mode();
        for slot in 0..self.capacity {
            if let Some(weapon) =
                self.slots[slot].take_if(|w| w.definition.0.starts_with("weapon.staff_"))
            {
                self.store_staff(&weapon);
            }
        }
        let slot = self.receive(definition)?;
        if let Some(snapshot) = self.stored_staff.remove(&definition.id) {
            self.restore_received(definition, &snapshot);
        }
        Ok(slot)
    }
    pub fn deposit_active(&mut self) -> Result<OwnedWeapon, InventoryError> {
        if self.action != WeaponAction::Ready {
            return Err(InventoryError::Busy);
        }
        self.restore_staff_mode();
        let weapon = self.slots[self.active]
            .take()
            .ok_or(InventoryError::InvalidSlot)?;
        self.active = self.slots[..self.capacity]
            .iter()
            .position(Option::is_some)
            .unwrap_or(0);
        self.cancel_action();
        Ok(weapon)
    }
    pub fn ammo_snapshot(&self, definition: &WeaponDefinition) -> Option<AmmoSnapshot> {
        let active = self.active()?;
        let weapon = if let Some(parent) = &self.alternate_backup
            && parent.definition == definition.id
        {
            let mut original = parent.clone();
            self.sync_magazine(&mut original, active);
            original
        } else {
            active.clone()
        };
        Some(AmmoSnapshot {
            weapon,
            reserve: self.reserve(definition),
            reserve_capacity: definition.reserve,
            magazine_capacity: definition.magazine,
        })
    }
    pub fn restore_received(&mut self, definition: &WeaponDefinition, snapshot: &AmmoSnapshot) {
        // An upgrade fills the additional capacity without replacing spent rounds.
        let extra = definition
            .magazine
            .saturating_sub(snapshot.magazine_capacity);
        let reserve = definition.reserve.saturating_sub(snapshot.reserve_capacity);
        if let Some(weapon) = self.set_ammo(
            definition,
            snapshot.weapon.magazine.saturating_add(extra),
            snapshot
                .weapon
                .left_magazine
                .map(|n| n.saturating_add(extra)),
            snapshot.reserve.saturating_add(reserve),
        ) && definition.id == snapshot.weapon.definition
        {
            weapon.shots_since_cycle = snapshot.weapon.shots_since_cycle;
            weapon.rechamber_elapsed = snapshot.weapon.rechamber_elapsed;
        }
    }
    pub fn fill_received(&mut self, definition: &WeaponDefinition) {
        self.set_ammo(
            definition,
            definition.magazine,
            definition.dual_weapon.as_ref().map(|_| definition.magazine),
            definition.reserve,
        );
    }
    pub(crate) fn set_ammo(
        &mut self,
        definition: &WeaponDefinition,
        magazine: u32,
        left: Option<u32>,
        reserve: u32,
    ) -> Option<&mut OwnedWeapon> {
        let weapon = self
            .slots
            .iter_mut()
            .flatten()
            .find(|w| w.definition == definition.id)?;
        let pool = self.ammunition.get_mut(definition.ammo_key())?;
        weapon.magazine = magazine.min(definition.magazine);
        weapon.left_magazine = left.map(|n| n.min(definition.magazine));
        pool.capacity = definition.reserve;
        pool.rounds = reserve.min(pool.capacity);
        Some(weapon)
    }
    pub fn active_slot(&self) -> usize {
        self.active
    }
    pub fn capacity(&self) -> usize {
        self.capacity
    }
    pub fn perk_weapon(&self) -> Option<&OwnedWeapon> {
        (self.capacity >= 3)
            .then(|| self.slots[2].as_ref())
            .flatten()
    }
    pub fn owned(&self) -> impl Iterator<Item = (usize, &OwnedWeapon)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(slot, weapon)| weapon.as_ref().map(|w| (slot, w)))
    }
    pub fn definition<'a>(
        &self,
        definitions: &'a [WeaponDefinition],
    ) -> Option<&'a WeaponDefinition> {
        let weapon = self.active()?;
        definitions.iter().find(|d| d.id == weapon.definition)
    }
    pub fn reserve(&self, definition: &WeaponDefinition) -> u32 {
        self.ammunition
            .get(definition.ammo_key())
            .map_or(0, |p| p.rounds)
    }
    pub fn temporary(definition: &WeaponDefinition, reserve_clips: u32) -> Self {
        let mut inventory = Self::default();
        inventory
            .grant(definition)
            .expect("empty temporary inventory");
        let reserve = definition.magazine.saturating_mul(reserve_clips);
        inventory.ammunition.insert(
            definition.ammo_key().to_owned(),
            AmmoPool {
                rounds: reserve,
                capacity: reserve,
            },
        );
        inventory
    }
    pub(crate) fn recover_blade(&mut self, definition: &WeaponDefinition) -> bool {
        let Some(slot) = self.slots.iter().position(|s| {
            s.as_ref()
                .is_some_and(|gun| gun.definition == definition.id)
        }) else {
            return false;
        };
        let gun = self.slots[slot].as_mut().unwrap();
        let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) else {
            return false;
        };
        let total = pool.rounds + gun.magazine;
        if total > definition.reserve || (slot == self.active && gun.magazine == 0 && total != 0) {
            return false;
        }
        if slot != self.active && gun.magazine == 0 {
            gun.magazine = 1;
        } else {
            pool.rounds += 1;
        }
        true
    }
    pub fn total_ammunition(&self, definition: &WeaponDefinition) -> u32 {
        self.owned()
            .find(|(_, weapon)| weapon.definition == definition.id)
            .map_or(0, |(_, weapon)| weapon.loaded_rounds())
            .saturating_add(self.reserve(definition))
    }
    pub fn last_stand(
        &self,
        definition: &WeaponDefinition,
        reserve_clips: u32,
        free_ammunition: bool,
    ) -> (Self, u32) {
        let mut inventory = Self::temporary(definition, reserve_clips);
        if let Some((_, weapon)) = self
            .owned()
            .find(|(_, weapon)| weapon.definition == definition.id)
        {
            inventory.slots[0] = Some(weapon.clone());
            if !free_ammunition {
                let reserve = if matches!(
                    definition.id.0.as_str(),
                    "weapon.ray_gun_zm" | "weapon.ray_gun_upgraded_zm"
                ) {
                    inventory.slots[0]
                        .as_mut()
                        .expect("selected last-stand weapon")
                        .magazine = self.total_ammunition(definition).min(definition.magazine);
                    0
                } else {
                    self.reserve(definition)
                        .min(definition.magazine.saturating_mul(reserve_clips))
                };
                inventory
                    .ammunition
                    .get_mut(definition.ammo_key())
                    .expect("temporary ammunition pool")
                    .rounds = reserve;
            }
        }
        let given = if free_ammunition {
            0
        } else {
            inventory.total_ammunition(definition)
        };
        (inventory, given)
    }
    pub fn debit_ammunition(&mut self, definition: &WeaponDefinition, amount: u32) {
        let stock = self.reserve(definition);
        if let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) {
            pool.rounds = stock.saturating_sub(amount);
        }
        let magazine_used = amount.saturating_sub(stock);
        if let Some(weapon) = self
            .slots
            .iter_mut()
            .flatten()
            .find(|weapon| weapon.definition == definition.id)
        {
            if let Some(left) = &mut weapon.left_magazine {
                *left = left.saturating_sub(magazine_used.saturating_sub(weapon.magazine));
            }
            weapon.magazine = weapon.magazine.saturating_sub(magazine_used);
        }
    }
    fn grant_ammo(&mut self, definition: &WeaponDefinition) {
        let group = definition.ammo_key();
        self.weapon_ammo.insert(
            definition.id.clone(),
            (group.to_owned(), definition.magazine, definition.reserve),
        );
        let pool = self.ammunition.entry(group.to_owned()).or_default();
        pool.capacity = pool.capacity.max(definition.reserve);
        pool.rounds = pool
            .rounds
            .max(definition.mechanics.starting_reserve)
            .min(pool.capacity);
    }
    pub fn grant(&mut self, definition: &WeaponDefinition) -> Result<usize, InventoryError> {
        if self.owned().any(|(_, w)| w.definition == definition.id) {
            return Err(InventoryError::AlreadyOwned);
        }
        let slot = self.slots[..self.capacity]
            .iter()
            .position(Option::is_none)
            .ok_or(InventoryError::Full)?;
        self.grant_ammo(definition);
        self.slots[slot] = Some(OwnedWeapon::new(definition));
        Ok(slot)
    }
    pub fn replace(
        &mut self,
        slot: usize,
        definition: &WeaponDefinition,
    ) -> Result<(), InventoryError> {
        if slot >= self.capacity {
            return Err(InventoryError::InvalidSlot);
        }
        if self
            .owned()
            .any(|(i, w)| i != slot && w.definition == definition.id)
        {
            return Err(InventoryError::AlreadyOwned);
        }
        if !matches!(
            self.action,
            WeaponAction::Ready | WeaponAction::Reloading { .. } | WeaponAction::ShellReload { .. }
        ) {
            return Err(InventoryError::Busy);
        }
        if slot == self.active {
            self.restore_staff_mode();
        }
        if let Some(previous) = self.slots[slot].replace(OwnedWeapon::new(definition)) {
            self.store_staff(&previous);
        }
        self.grant_ammo(definition);
        if slot == self.active {
            self.equip_new(definition);
        }
        Ok(())
    }
    pub(crate) fn grant_fourth_weapon(&mut self) {
        self.capacity = 4;
    }
    pub fn set_third_slot(
        &mut self,
        enabled: bool,
        definitions: &[WeaponDefinition],
    ) -> Option<OwnedWeapon> {
        // Richtofen's endgame retains Mule Kick through last stand.
        if self.capacity == 4 || (self.capacity == 3) == enabled {
            return None;
        }
        if !enabled && self.active == 2 {
            self.restore_staff_mode();
        }
        self.capacity = if enabled { 3 } else { 2 };
        if !enabled {
            let removed = self.slots[2].take();
            if let Some(weapon) = &removed {
                self.store_staff(weapon);
            }
            if let Some(definition) = removed
                .as_ref()
                .and_then(|w| definitions.iter().find(|d| d.id == w.definition))
            {
                let group = definition.ammo_key();
                let shared = self
                    .owned()
                    .filter_map(|(_, w)| definitions.iter().find(|d| d.id == w.definition))
                    .any(|d| d.ammo_key() == group);
                if !shared {
                    self.ammunition.remove(group);
                }
            }
            if self.active == 2 {
                self.active = self.slots[..2]
                    .iter()
                    .position(Option::is_some)
                    .unwrap_or(0);
            }
            self.cancel_action();
            return removed;
        }
        None
    }
    pub fn refill(&mut self, definitions: &[WeaponDefinition]) {
        for snapshot in self.stored_staff.values_mut() {
            snapshot.reserve = snapshot.reserve_capacity;
        }
        for (_, pool) in self.revive_ammo.values_mut() {
            pool.rounds = pool.capacity;
        }
        if let Some(pool) = self.ammunition.get_mut(REVIVE_AMMO) {
            pool.rounds = pool.capacity;
        }
        for owned in self
            .slots
            .iter()
            .flatten()
            .chain(&self.staff_backup)
            .chain(&self.alternate_backup)
        {
            let Some(weapon) = definitions.iter().find(|d| d.id == owned.definition) else {
                continue;
            };
            let alternate = weapon
                .attachments
                .get(owned.attachment_name())
                .and_then(|a| a.alternate.as_ref())
                .and_then(|id| definitions.iter().find(|d| d.id == *id));
            for definition in std::iter::once(weapon).chain(alternate) {
                let pool = self
                    .ammunition
                    .entry(definition.ammo_key().to_owned())
                    .or_default();
                pool.capacity = pool.capacity.max(definition.reserve);
                pool.rounds = pool.capacity;
            }
        }
    }
    pub fn refill_weapon(&mut self, definition: &WeaponDefinition) -> bool {
        self.add_reserve(definition, u32::MAX) > 0
    }
    pub(crate) fn add_reserve(&mut self, definition: &WeaponDefinition, rounds: u32) -> u32 {
        let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) else {
            return 0;
        };
        let added = rounds.min(pool.capacity.saturating_sub(pool.rounds));
        pool.rounds += added;
        added
    }
    pub fn receive(&mut self, definition: &WeaponDefinition) -> Result<usize, InventoryError> {
        if !matches!(
            self.action,
            WeaponAction::Ready | WeaponAction::Reloading { .. } | WeaponAction::ShellReload { .. }
        ) {
            return Err(InventoryError::Busy);
        }
        if self.owned_ids().any(|id| *id == definition.id) {
            return Err(InventoryError::AlreadyOwned);
        }
        self.restore_staff_mode();
        for slot in &mut self.slots {
            if slot
                .as_ref()
                .is_some_and(|weapon| weapon.definition.0 == "weapon.zombie_fists_zm")
            {
                *slot = None;
            }
        }
        let slot = match self.grant(definition) {
            Ok(slot) => slot,
            Err(InventoryError::Full) => {
                self.replace(self.active, definition)?;
                return Ok(self.active);
            }
            Err(error) => return Err(error),
        };
        self.active = slot;
        self.equip_new(definition);
        Ok(slot)
    }
    // Rewards never occupy a free class slot or displace a class weapon.
    pub(crate) fn equip_reward(&mut self, weapon: &WeaponDefinition) {
        self.restore_staff_mode();
        self.capacity = self.capacity.max(3);
        self.grant_ammo(weapon);
        self.slots[2] = Some(OwnedWeapon::new(weapon));
        self.active = 2;
        self.equip_new(weapon);
        self.fill_received(weapon);
    }

    pub(crate) fn equip_replica(
        &mut self,
        weapon: &WeaponDefinition,
        definitions: &[WeaponDefinition],
    ) {
        if self
            .active()
            .is_some_and(|active| active.definition == weapon.id)
        {
            return;
        }
        // Keep the parent's slot and ammunition even if the first snapshot
        // for this player arrives while an underbarrel weapon is selected.
        if let Some(parent) = definitions
            .iter()
            .find(|def| def.mechanics.alternate.as_ref() == Some(&weapon.id))
        {
            self.equip_from_menu(parent);
            self.equip_alternate(definitions);
        } else {
            self.equip_from_menu(weapon);
        }
    }

    pub(crate) fn equip_from_menu(&mut self, weapon: &WeaponDefinition) {
        if self
            .active()
            .is_some_and(|held| held.definition == weapon.id)
        {
            return;
        }
        // An alternate fire mode can temporarily occupy the parent weapon's slot.
        self.restore_staff_mode();
        let owned = self
            .owned()
            .find_map(|(slot, held)| (held.definition == weapon.id).then_some(slot));
        if let Some(slot) = owned {
            self.active = slot;
            self.equip_new(weapon);
        } else {
            self.action = WeaponAction::Ready;
            if self.receive(weapon).is_ok() {
                self.fill_received(weapon);
            }
        }
    }
    pub(crate) fn equip_new(&mut self, definition: &WeaponDefinition) {
        self.cancel_action();
        self.cooldown = 0.;
        let first = self.first_raise(definition);
        let duration = if first {
            definition.mechanics.first_equip_seconds
        } else {
            definition.mechanics.equip_seconds
        };
        self.action = WeaponAction::Equipping {
            remaining: duration,
            duration,
        };
        self.emit(if first {
            WeaponSignal::FirstEquip
        } else {
            WeaponSignal::Equip
        });
    }
    fn first_raise(&mut self, definition: &WeaponDefinition) -> bool {
        let Some(weapon) = self.slots[self.active].as_mut() else {
            return false;
        };
        let first = !weapon.raised
            && definition.mechanics.first_equip_seconds > 0.
            && definition
                .animation_actions
                .contains_key(&crate::origins::WeaponAnimation::FirstEquip);
        weapon.raised = true;
        first
    }
    pub fn cancel_action(&mut self) {
        self.cancel_charge();
        self.hands = default();
        self.shot = None;
        self.action = WeaponAction::Ready;
        self.burst = 0;
        self.pending = WeaponIntent::default();
        self.emit(WeaponSignal::Idle);
    }
    pub(crate) fn suspend(&mut self) {
        if self.action != WeaponAction::Ready
            || self.signal != WeaponSignal::Idle
            || self.shot.is_some()
            || self
                .hands
                .iter()
                .any(|h| h.reload.is_some() || h.shot.is_some())
        {
            let cooldowns = self.hands.each_ref().map(|hand| hand.cooldown);
            self.cancel_action();
            for (hand, cooldown) in self.hands.iter_mut().zip(cooldowns) {
                hand.cooldown = cooldown;
            }
        }
    }
    pub(crate) fn stow(&mut self) {
        self.suspend();
        self.cancel_charge();
        self.pending = default();
        self.burst = 0;
        self.shots_in_run = 0;
        self.ads = 0.;
        self.ads_requested = false;
        self.ads_leaving = false;
    }
    pub(crate) fn restore_offhand(&mut self, seconds: f32) {
        self.cancel_action();
        self.action = WeaponAction::Equipping {
            remaining: seconds,
            duration: seconds,
        };
        self.emit(WeaponSignal::QuickEquip);
    }
    // Sample the spread before applying the shot's increase, once for the entire volley.
    #[cfg(any(test, not(feature = "renzora")))]
    pub(crate) fn attack_directions(
        &mut self,
        aim: Quat,
        eye_height: f32,
        weapon: Option<&WeaponDefinition>,
        seed: u64,
    ) -> impl Iterator<Item = Dir3> + use<> {
        let (spread, pellets) = if let Some(gun) = weapon {
            let spread = self.spread_angle(gun, eye_height);
            self.shot_spread(gun);
            (spread, gun.mechanics.pellets.max(1))
        } else {
            (0., 1)
        };
        (0..pellets).map(move |pellet| {
            spread_direction(aim, spread, seed.wrapping_add(u64::from(pellet) * 19))
        })
    }

    pub(crate) fn shot_spread(&mut self, definition: &WeaponDefinition) {
        if self.ads != 1.
            && let Some(profile) = definition.mechanics.hip_spread
        {
            self.spread_amount = (self.spread_amount + profile.fire_add).min(1.);
        }
    }
    fn emit(&mut self, signal: WeaponSignal) {
        if !matches!(signal, WeaponSignal::Fire | WeaponSignal::Idle) {
            self.shot = None;
        }
        self.signal = signal;
        self.sequence = self.sequence.wrapping_add(1);
    }
    fn insert(&mut self, definition: &WeaponDefinition, amount: u32) {
        let Some(weapon) = self.slots[self.active].as_mut() else {
            return;
        };
        let Some(pool) = self.ammunition.get_mut(definition.ammo_key()) else {
            return;
        };
        let transfer = definition
            .magazine
            .saturating_sub(weapon.magazine)
            .min(amount)
            .min(pool.rounds);
        weapon.magazine += transfer;
        if transfer > 0 {
            weapon.shots_since_cycle = 0;
        }
        pool.rounds -= transfer;
    }
    pub fn hand_signal(&self, left: bool) -> WeaponSignal {
        if self.active().is_some_and(|w| w.left_magazine.is_some())
            && self.action == WeaponAction::Ready
        {
            self.hands[usize::from(left)].signal
        } else {
            self.signal
        }
    }
    pub fn hand_sequence(&self, left: bool) -> u64 {
        if self.active().is_some_and(|w| w.left_magazine.is_some())
            && self.action == WeaponAction::Ready
        {
            self.hands[usize::from(left)].sequence
        } else {
            self.sequence
        }
    }
    fn hand_shot(&self, left: bool) -> Option<FiredRound> {
        if self.active().is_some_and(|w| w.left_magazine.is_some()) {
            self.hands[usize::from(left)].shot
        } else {
            self.shot
        }
    }
    pub fn hand_shot_elapsed(&self, left: bool) -> Option<f32> {
        self.hand_shot(left).map(|shot| shot.elapsed)
    }
    pub(crate) fn hand_last_shot(&self, left: bool) -> bool {
        self.hand_shot(left).is_some_and(|shot| shot.last)
    }
    pub fn hand_reload_timing(&self, left: bool) -> Option<(f32, f32)> {
        self.hands[usize::from(left)]
            .reload
            .as_ref()
            .map(|reload| (reload.duration, reload.remaining))
    }
    fn tick_dual(
        &mut self,
        dt: f32,
        intent: WeaponIntent,
        definitions: [&WeaponDefinition; 2],
        emissions: &mut Vec<WeaponEmission>,
    ) {
        let Some(weapon) = self.slots[self.active].as_mut() else {
            return;
        };
        let Some(left) = weapon.left_magazine.as_mut() else {
            return;
        };
        let magazines = [&mut weapon.magazine, left];
        let pool = self
            .ammunition
            .get_mut(definitions[0].ammo_key())
            .expect("equipped dual weapon has an ammunition pool");
        let triggers = [
            (intent.pressed, intent.held),
            (intent.secondary_pressed, intent.secondary_held),
        ];
        let mut fired = false;
        let mut dry_fire = false;
        let interrupted = intent.sprint || intent.melee || intent.slot.is_some();
        for ((hand, (magazine, definition)), (pressed, held)) in self
            .hands
            .iter_mut()
            .zip(magazines.into_iter().zip(definitions))
            .zip(triggers)
        {
            let overrun = if hand.cooldown > 0. {
                (dt - hand.cooldown).max(0.)
            } else {
                0.
            };
            hand.cooldown = (hand.cooldown - dt).max(0.);
            if let Some(shot) = &mut hand.shot {
                shot.elapsed += dt;
            }
            if hand.cooldown == 0.
                && matches!(hand.signal, WeaponSignal::Fire | WeaponSignal::DryFire)
            {
                hand.signal = WeaponSignal::Idle;
                hand.sequence = hand.sequence.wrapping_add(1);
            }
            if let Some(reload) = &mut hand.reload {
                reload.remaining =
                    reload_remaining(reload.remaining, dt / self.reload_duration_scale);
                if !reload.transferred
                    && reload.duration - reload.remaining + RELOAD_EPSILON >= reload.transfer
                {
                    let transfer = definition
                        .magazine
                        .saturating_sub(*magazine)
                        .min(pool.rounds);
                    *magazine += transfer;
                    pool.rounds -= transfer;
                    reload.transferred = true;
                }
                if reload.remaining == 0. {
                    hand.reload = None;
                    hand.signal = WeaponSignal::Idle;
                    hand.sequence = hand.sequence.wrapping_add(1);
                    emissions.push(WeaponEmission::ReloadCompleted(definition.id.clone()));
                }
            }
            if interrupted && hand.reload.take().is_some() {
                hand.signal = WeaponSignal::Idle;
                hand.sequence = hand.sequence.wrapping_add(1);
            }
            let requested = std::mem::take(&mut hand.reload_requested) || intent.reload;
            if !interrupted
                && !intent.suspended
                && (requested || *magazine == 0)
                && hand.reload.is_none()
                && *magazine < definition.magazine
                && pool.rounds > 0
            {
                if hand.cooldown > 0. {
                    hand.reload_requested = requested;
                    continue;
                }
                let empty = *magazine == 0;
                let duration = if empty {
                    definition.mechanics.empty_reload
                } else {
                    definition.reload_seconds
                };
                let transfer = definition
                    .mechanics
                    .reload_transfer_seconds
                    .map(|timing| timing[usize::from(empty)])
                    .filter(|seconds| *seconds > 0.)
                    .unwrap_or(duration)
                    .min(duration);
                hand.reload = Some(HandReload {
                    duration,
                    remaining: duration,
                    transfer,
                    transferred: false,
                });
                hand.signal = if empty {
                    WeaponSignal::ReloadEmpty
                } else {
                    WeaponSignal::Reload
                };
                hand.sequence = hand.sequence.wrapping_add(1);
                hand.shot = None;
                emissions.push(WeaponEmission::ReloadStarted {
                    weapon: definition.id.clone(),
                    magazine: *magazine,
                    capacity: definition.magazine,
                    seconds: duration * self.reload_duration_scale,
                });
            }
            let firing =
                pressed || held && matches!(definition.mechanics.fire, FirePattern::Automatic);
            if interrupted
                || intent.suspended
                || !firing
                || hand.reload.is_some()
                || hand.cooldown > 0.
            {
                continue;
            }
            hand.sequence = hand.sequence.wrapping_add(1);
            if *magazine == 0 {
                hand.cooldown = 0.18;
                hand.signal = WeaponSignal::DryFire;
                hand.shot = None;
                emissions.push(WeaponEmission::DryFire(definition.id.clone()));
                dry_fire = true;
            } else {
                *magazine -= 1;
                let interval = definition.fire_seconds(*magazine, 1) * self.firing.interval_scale;
                hand.cooldown = (interval
                    - if held && matches!(definition.mechanics.fire, FirePattern::Automatic) {
                        overrun
                    } else {
                        0.
                    })
                .max(0.);
                hand.signal = WeaponSignal::Fire;
                hand.shot = Some(FiredRound::new(interval, *magazine));
                emissions.push(WeaponEmission::Shot(definition.id.clone()));
                fired = true;
            }
        }
        self.cooldown = self
            .hands
            .iter()
            .map(|hand| hand.cooldown)
            .fold(0., f32::max);
        if fired {
            self.emit(WeaponSignal::Fire);
        } else if dry_fire {
            self.emit(WeaponSignal::DryFire);
        }
    }
    pub fn select(
        &mut self,
        slot: usize,
        definitions: &[WeaponDefinition],
    ) -> Result<(), InventoryError> {
        if slot >= self.capacity || self.slots[slot].is_none() {
            return Err(InventoryError::InvalidSlot);
        }
        if slot == self.active {
            return Ok(());
        }
        if self.action != WeaponAction::Ready {
            return Err(InventoryError::Busy);
        }
        if self.alternate_backup.is_some() {
            self.restore_staff_mode();
        }
        let definition = self
            .definition(definitions)
            .ok_or(InventoryError::MissingDefinition)?;
        self.hands = default();
        self.burst = 0;
        let duration = if self.active().is_some_and(|w| w.magazine == 0)
            && definition.mechanics.empty_unequip_seconds > 0.
            && definition
                .animation_actions
                .contains_key(&crate::origins::WeaponAnimation::UnequipEmpty)
        {
            definition.mechanics.empty_unequip_seconds
        } else {
            definition.mechanics.unequip_seconds
        };
        self.lower_weapon(duration, Some(slot));
        Ok(())
    }
    fn lower_weapon(&mut self, duration: f32, target: Option<usize>) {
        self.cancel_charge();
        self.action = WeaponAction::Unequipping {
            remaining: duration,
            duration,
            target,
        };
        self.emit(WeaponSignal::Unequip);
    }
    fn advance_rechamber(
        &mut self,
        definition: &WeaponDefinition,
        step: f32,
        emissions: &mut Vec<WeaponEmission>,
    ) -> Option<f32> {
        let cycle = definition.mechanics.rechamber?;
        let weapon = self.slots[self.active].as_mut()?;
        let elapsed = weapon.rechamber_elapsed?;
        let scale = self.firing.interval_scale;
        let next = elapsed + step / scale;
        if definition.effects.shell.is_some()
            && next >= cycle.bolt_seconds
            && (elapsed < cycle.bolt_seconds || elapsed == 0. && next > 0.)
        {
            emissions.push(WeaponEmission::Eject(definition.id.clone()));
        }
        if next + 1e-6 < cycle.seconds {
            weapon.rechamber_elapsed = Some(next);
            if self.signal != WeaponSignal::Rechamber {
                self.emit(WeaponSignal::Rechamber);
            }
            return None;
        }
        weapon.rechamber_elapsed = None;
        self.emit(WeaponSignal::Idle);
        Some(((next - cycle.seconds) * scale).max(0.))
    }
    fn fire_round(
        &mut self,
        definition: &WeaponDefinition,
        cost: u32,
        overrun: f32,
    ) -> WeaponEmission {
        let weapon = self.slots[self.active].as_mut().expect("firing weapon");
        weapon.consume_rounds(definition, cost);
        self.burst = self.burst.saturating_sub(1).min(weapon.magazine);
        let mut interval = definition.fire_seconds(weapon.magazine, self.shots_in_run);
        if self.burst == 0 && matches!(definition.mechanics.fire, FirePattern::Burst { .. }) {
            interval += definition.mechanics.burst_delay;
        }
        interval *= self.firing.interval_scale;
        self.cooldown = (interval - overrun).max(0.);
        self.shot = Some(FiredRound::new(interval, weapon.magazine));
        self.emit(WeaponSignal::Fire);
        WeaponEmission::Shot(definition.id.clone())
    }
    fn dry_fire(&mut self, definition: &WeaponDefinition) -> WeaponEmission {
        self.burst = 0;
        self.cooldown = 0.18;
        self.emit(WeaponSignal::DryFire);
        WeaponEmission::DryFire(definition.id.clone())
    }
    fn charge_shot(
        &mut self,
        dt: f32,
        intent: WeaponIntent,
        definition: &WeaponDefinition,
        definitions: &[WeaponDefinition],
    ) -> Option<WeaponEmission> {
        const COSTS: [u32; 3] = [1, 3, 6];
        let magazine = self.active()?.magazine;
        if intent.held || intent.pressed {
            if magazine == 0 {
                if !intent.pressed {
                    return None;
                }
                return Some(self.dry_fire(definition));
            }
            self.charging = (self.charging + dt).min(1.);
            let queued = 1 + ((self.charging + 1e-6) / 0.5) as u32;
            self.charge_level = queued.min(COSTS.partition_point(|&cost| cost <= magazine) as u32);
            return None;
        }
        let level = self.charge_level as usize;
        self.cancel_charge();
        if level == 0 || magazine == 0 {
            return None;
        }
        let mut shot = definition;
        let mut cost = COSTS[0];
        for &price in &COSTS[1..level] {
            let Some(next) = shot
                .mechanics
                .alternate
                .as_ref()
                .filter(|_| price <= magazine)
                .and_then(|id| definitions.iter().find(|w| w.id == *id))
            else {
                break;
            };
            shot = next;
            cost = price;
        }
        self.shots_in_run = 1;
        Some(self.fire_round(shot, cost, 0.))
    }
    pub fn tick(
        &mut self,
        dt: f32,
        mut intent: WeaponIntent,
        definitions: &[WeaponDefinition],
    ) -> Vec<WeaponEmission> {
        let mut emissions = Vec::new();
        if intent.suspended {
            self.suspend();
            self.cancel_charge();
            self.pending = default();
            intent = WeaponIntent {
                suspended: true,
                ..default()
            };
        }
        if let Some(shot) = &mut self.shot {
            shot.elapsed += dt;
        }
        let reload_dt = dt / self.reload_duration_scale
            * if self.attachment() == "dualclip" {
                1. / 0.675
            } else {
                1.
            };
        if self.action == WeaponAction::Ready {
            intent.pressed |= self.pending.pressed && intent.held && !intent.suspended;
            intent.secondary_pressed |=
                self.pending.secondary_pressed && intent.secondary_held && !intent.suspended;
            intent.melee |= self.pending.melee;
            intent.reload |= self.pending.reload;
            intent.cycle |= self.pending.cycle;
            intent.slot = intent.slot.or(self.pending.slot);
            self.pending = WeaponIntent::default();
        } else if !intent.suspended {
            self.pending.pressed |= intent.pressed;
            self.pending.secondary_pressed |= intent.secondary_pressed;
        }
        let selected = match self.action {
            WeaponAction::Unequipping {
                target: Some(slot), ..
            } => slot,
            WeaponAction::Equipping { .. }
            | WeaponAction::ShellReload {
                phase: ShellPhase::End,
                ..
            } => self.pending.slot.unwrap_or(self.active),
            _ => self.active,
        };
        let direct_selection = intent.slot.is_some();
        intent.slot = intent
            .slot
            .filter(|&slot| slot != selected && slot < self.capacity && self.slots[slot].is_some());
        if !direct_selection && intent.cycle {
            intent.slot = (1..self.capacity)
                .map(|offset| (selected + offset) % self.capacity)
                .find(|&slot| self.slots[slot].is_some());
        }
        intent.cycle = false;
        if intent.melee || intent.slot.is_some() || self.action != WeaponAction::Ready {
            self.cancel_charge();
        }
        let was_cooling = self.cooldown > 0.;
        let mut fire_overrun = if was_cooling {
            (dt - self.cooldown).max(0.)
        } else {
            0.
        };
        self.cooldown = if self.cooldown <= dt + 0.000001 {
            0.
        } else {
            self.cooldown - dt
        };
        if was_cooling
            && self.cooldown == 0.
            && self.burst == 0
            && self.action == WeaponAction::Ready
            && matches!(self.signal, WeaponSignal::Fire | WeaponSignal::DryFire)
        {
            self.emit(WeaponSignal::Idle);
        }
        let Some(definition) = self.definition(definitions) else {
            return emissions;
        };
        intent.reload |= !intent.suspended
            && !intent.sprint
            && self.cooldown == 0.
            && self
                .active()
                .is_some_and(|w| w.magazine == 0 && w.left_magazine.is_none())
            && self.reserve(definition) > 0
            && !(intent.ads && definition.mechanics.no_ads_auto_reload);
        let reloading = intent.reload
            && self.reserve(definition) > 0
            && self
                .active()
                .is_some_and(|w| w.magazine < definition.magazine);
        let aiming = intent.ads
            && definition.mechanics.ads_enabled
            && definition.dual_weapon.is_none()
            && self.action == WeaponAction::Ready
            && !reloading
            && !intent.melee
            && intent.slot.is_none();
        if aiming != self.ads_requested {
            self.ads_leaving = !aiming;
            emissions.push(WeaponEmission::Ads {
                weapon: definition.id.clone(),
                aiming,
            });
        }
        self.ads_requested = aiming;
        let target = if aiming { 1. } else { 0. };
        let attachment_scale = if aiming && self.attachment() == "is" {
            0.85
        } else {
            1.
        };
        let step =
            dt / (definition.mechanics.ads_seconds[if aiming { 0 } else { 1 }] * attachment_scale);
        // Full ADS switches the shot to its aimed spread and kick profile.
        // Discard accumulated rounding error at both ends of the transition.
        let delta = target - self.ads;
        self.ads = if delta.abs() <= step + 1e-6 {
            target
        } else {
            self.ads + step.copysign(delta)
        };
        let melee_definition = self
            .melee_definition(definitions)
            .or_else(|| definitions.iter().find(|w| w.id.0 == "weapon.knife_zm"))
            .unwrap_or(definition);
        match self.action {
            WeaponAction::Ready => {}
            WeaponAction::Melee { remaining, mut hit } => {
                let remaining = if remaining <= dt + 0.000001 {
                    0.
                } else {
                    remaining - dt
                };
                if !hit
                    && melee_definition.mechanics.melee_seconds[1]
                        .max(melee_definition.mechanics.melee_seconds[0])
                        - remaining
                        + 0.000001
                        >= melee_definition.mechanics.melee_seconds[0]
                {
                    emissions.push(WeaponEmission::Melee);
                    hit = true;
                }
                if remaining > 0. {
                    self.action = WeaponAction::Melee { remaining, hit };
                    return emissions;
                }
                self.action = WeaponAction::Ready;
                self.emit(WeaponSignal::Idle);
            }
            WeaponAction::Equipping {
                remaining,
                duration,
            } => {
                if let Some(slot) = intent.slot {
                    self.pending.slot = (slot != self.active).then_some(slot);
                }
                if remaining > dt + SWITCH_EPSILON {
                    self.action = WeaponAction::Equipping {
                        remaining: remaining - dt,
                        duration,
                    };
                    return emissions;
                }
                intent.slot = self.pending.slot.take();
                self.action = WeaponAction::Ready;
                self.emit(WeaponSignal::Idle);
            }
            WeaponAction::Unequipping {
                remaining,
                duration,
                target,
            } => {
                // Retarget the in-progress drop without restarting its timer.
                // A missing target means a staff mode change, handled separately.
                let target = target.map(|slot| intent.slot.unwrap_or(slot));
                if remaining > dt + SWITCH_EPSILON {
                    self.action = WeaponAction::Unequipping {
                        remaining: remaining - dt,
                        duration,
                        target,
                    };
                } else if let Some(target) = target
                    && let Some(next) = self.slots[target]
                        .as_ref()
                        .and_then(|w| definitions.iter().find(|d| d.id == w.definition))
                {
                    if target != self.active {
                        self.restore_staff_mode();
                        self.active = target;
                        self.cooldown = 0.;
                    }
                    let first = self.first_raise(next);
                    let duration = if first {
                        next.mechanics.first_equip_seconds
                    } else if self.slots[target].as_ref().is_some_and(|w| w.magazine == 0)
                        && next.mechanics.empty_equip_seconds > 0.
                        && next
                            .animation_actions
                            .contains_key(&crate::origins::WeaponAnimation::EquipEmpty)
                    {
                        next.mechanics.empty_equip_seconds
                    } else {
                        next.mechanics.equip_seconds
                    };
                    self.action = WeaponAction::Equipping {
                        remaining: duration,
                        duration,
                    };
                    self.emit(if first {
                        WeaponSignal::FirstEquip
                    } else {
                        WeaponSignal::Equip
                    });
                } else if target.is_some() || !self.switch_alternate(definitions) {
                    self.cancel_action();
                }
                return emissions;
            }
            WeaponAction::Reloading {
                remaining,
                empty,
                mut transferred,
            } => {
                let remaining = reload_remaining(remaining, reload_dt);
                if !transferred && let Some(timing) = definition.mechanics.reload_transfer_seconds {
                    let duration = if empty {
                        definition.mechanics.empty_reload
                    } else {
                        definition.reload_seconds
                    };
                    let transfer = if timing[usize::from(empty)] > 0. {
                        timing[usize::from(empty)].min(duration)
                    } else {
                        duration
                    };
                    if duration - remaining + RELOAD_EPSILON >= transfer {
                        self.insert(definition, u32::MAX);
                        transferred = true;
                    }
                }
                if intent.sprint || intent.melee || intent.slot.is_some() {
                    self.cancel_action();
                } else if remaining > 0. {
                    self.action = WeaponAction::Reloading {
                        remaining,
                        empty,
                        transferred,
                    };
                    return emissions;
                } else {
                    if !transferred {
                        self.insert(definition, u32::MAX);
                    }
                    emissions.push(WeaponEmission::ReloadCompleted(definition.id.clone()));
                    self.action = WeaponAction::Ready;
                    self.emit(WeaponSignal::Idle);
                }
            }
            WeaponAction::ShellReload {
                remaining,
                phase,
                mut inserted,
            } => {
                let remaining = reload_remaining(remaining, reload_dt);
                let duration = if phase == ShellPhase::Start {
                    definition.mechanics.reload_start_seconds
                } else {
                    definition.reload_seconds
                };
                let at = if phase == ShellPhase::Start {
                    definition.mechanics.reload_start_insert
                } else {
                    definition.mechanics.shell_seconds
                };
                if phase != ShellPhase::End
                    && !inserted
                    && duration - remaining + RELOAD_EPSILON >= at.min(duration)
                {
                    self.insert(definition, 1);
                    emissions.push(WeaponEmission::ReloadCompleted(definition.id.clone()));
                    inserted = true;
                }
                if intent.sprint {
                    self.cancel_action();
                    return emissions;
                }
                if phase == ShellPhase::End && (intent.slot.is_some() || intent.melee) {
                    self.pending = WeaponIntent {
                        slot: intent.slot.filter(|&slot| slot != self.active),
                        melee: intent.slot.is_none() && intent.melee,
                        ..default()
                    };
                }
                let interrupt = intent.slot.is_some()
                    || intent.melee
                    || ((intent.pressed || intent.held)
                        && self.active().is_some_and(|w| w.magazine > 0));
                if phase != ShellPhase::End && interrupt {
                    // Auto-reload was computed before this tick inserted the first shell.
                    // Only carry the action that interrupted the reload through the close.
                    self.pending = WeaponIntent {
                        pressed: intent.pressed || intent.held,
                        melee: intent.melee,
                        slot: intent.slot,
                        ..default()
                    };
                    self.action = WeaponAction::ShellReload {
                        remaining: definition.mechanics.reload_end_seconds,
                        phase: ShellPhase::End,
                        inserted: true,
                    };
                    self.emit(WeaponSignal::ReloadEnd);
                    return emissions;
                }
                if remaining > 0. {
                    self.action = WeaponAction::ShellReload {
                        remaining,
                        phase,
                        inserted,
                    };
                    return emissions;
                }
                if phase == ShellPhase::End {
                    self.action = WeaponAction::Ready;
                    self.emit(WeaponSignal::Idle);
                    return emissions;
                }
                if self.reserve(definition) > 0
                    && self
                        .active()
                        .is_some_and(|w| w.magazine < definition.magazine)
                {
                    self.action = WeaponAction::ShellReload {
                        remaining: definition.reload_seconds,
                        phase: ShellPhase::Loop,
                        inserted: false,
                    };
                    self.emit(WeaponSignal::ShellInsert);
                } else {
                    self.action = WeaponAction::ShellReload {
                        remaining: definition.mechanics.reload_end_seconds,
                        phase: ShellPhase::End,
                        inserted: true,
                    };
                    self.emit(WeaponSignal::ReloadEnd);
                }
                return emissions;
            }
        }
        intent.pressed |= std::mem::take(&mut self.pending.pressed) && intent.held;
        intent.secondary_pressed |=
            std::mem::take(&mut self.pending.secondary_pressed) && intent.secondary_held;
        if let Some(partner) = definition
            .dual_weapon
            .as_ref()
            .and_then(|id| definitions.iter().find(|w| w.id == *id))
        {
            self.tick_dual(dt, intent, [definition, partner], &mut emissions);
            if !intent.melee && intent.slot.is_none() {
                return emissions;
            }
        }
        if let Some(slot) = intent.slot {
            let _ = self.select(slot, definitions);
        }
        if self.action != WeaponAction::Ready {
            return emissions;
        }
        if intent.melee {
            self.hands = default();
            self.burst = 0;
            self.action = WeaponAction::Melee {
                remaining: melee_definition.mechanics.melee_seconds[1]
                    .max(melee_definition.mechanics.melee_seconds[0]),
                hit: false,
            };
            self.emit(WeaponSignal::Melee);
            return emissions;
        }
        if !intent.suspended && self.active().is_some_and(|w| w.rechamber_elapsed.is_some()) {
            let step = if was_cooling { fire_overrun } else { dt };
            if self.cooldown == 0.
                && let Some(overrun) = self.advance_rechamber(definition, step, &mut emissions)
            {
                fire_overrun = overrun;
            } else {
                self.pending.reload = intent.reload;
                return emissions;
            }
        }
        if intent.reload
            && self.reserve(definition) > 0
            && self
                .active()
                .is_some_and(|w| w.magazine < definition.magazine)
        {
            if self.cooldown > 0. && self.signal == WeaponSignal::Fire {
                self.pending.reload = true;
                return emissions;
            }
            self.cancel_charge();
            self.burst = 0;
            let empty = self.active().is_some_and(|w| w.magazine == 0);
            let duration = if definition.mechanics.shell_reload {
                definition.mechanics.reload_start_seconds
            } else if empty {
                definition.mechanics.empty_reload
            } else {
                definition.reload_seconds
            };
            emissions.push(WeaponEmission::ReloadStarted {
                weapon: definition.id.clone(),
                magazine: self.active().map_or(0, |w| w.magazine),
                capacity: definition.magazine,
                seconds: duration
                    * self.reload_duration_scale
                    * if self.attachment() == "dualclip" {
                        0.675
                    } else {
                        1.
                    },
            });
            self.action = if definition.mechanics.shell_reload {
                WeaponAction::ShellReload {
                    remaining: definition.mechanics.reload_start_seconds,
                    phase: ShellPhase::Start,
                    inserted: definition.mechanics.reload_start_insert
                        > definition.mechanics.reload_start_seconds,
                }
            } else {
                WeaponAction::Reloading {
                    remaining: if empty {
                        definition.mechanics.empty_reload
                    } else {
                        definition.reload_seconds
                    },
                    empty,
                    transferred: false,
                }
            };
            self.emit(if definition.mechanics.shell_reload {
                WeaponSignal::ReloadStart
            } else if empty {
                WeaponSignal::ReloadEmpty
            } else {
                WeaponSignal::Reload
            });
            return emissions;
        }
        if matches!(definition.mechanics.fire, FirePattern::Charge) {
            if !intent.suspended && self.fire_ready() {
                emissions.extend(self.charge_shot(dt, intent, definition, definitions));
            }
            return emissions;
        }
        if intent.pressed
            && let FirePattern::Burst { shots } = definition.mechanics.fire
            && self.burst == 0
            && self.cooldown == 0.
        {
            self.shots_in_run = 0;
            self.burst = shots;
        }
        let firing = match definition.mechanics.fire {
            FirePattern::Semi => intent.pressed,
            FirePattern::Automatic => intent.held || intent.pressed,
            FirePattern::Burst { .. } => self.burst > 0,
            FirePattern::Charge => false,
        };
        if firing && self.fire_ready() {
            if self.active().is_some_and(|w| w.magazine == 0) {
                emissions.push(self.dry_fire(definition));
            } else {
                self.shots_in_run = if was_cooling && self.shot.is_some() {
                    self.shots_in_run + 1
                } else {
                    1
                };
                if matches!(definition.mechanics.fire, FirePattern::Semi) {
                    fire_overrun = 0.;
                }
                emissions.push(self.fire_round(definition, 1, fire_overrun));
            }
        }
        emissions
    }
}

#[test]
fn max_ammo_refills_both_modes_only_while_the_attachment_is_owned() {
    let weapons = test_weapons();
    let lookup = |name: &str| weapons.iter().find(|w| w.id.0 == name).unwrap();
    let rifle = lookup("weapon.type95_upgraded_zm");
    let launcher = lookup("weapon.gl_type95_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(rifle).unwrap();
    inventory.refill(weapons);
    assert_eq!(inventory.reserve(launcher), 0);
    inventory.set_attachment(&rifle.id, Some("gl".into()));
    assert!(inventory.equip_alternate(weapons));
    for launcher_selected in [true, false] {
        inventory.debit_ammunition(rifle, 3);
        inventory.debit_ammunition(launcher, 1);
        let before = inventory.active().unwrap().magazine;
        inventory.refill(weapons);
        assert_eq!(inventory.reserve(rifle), 270);
        assert_eq!(inventory.reserve(launcher), 8);
        assert_eq!(inventory.active().unwrap().magazine, before);
        if launcher_selected {
            inventory.restore_staff_mode();
        }
    }
    inventory.debit_ammunition(launcher, 2);
    inventory.set_attachment(&rifle.id, None);
    inventory.refill(weapons);
    assert_eq!(inventory.reserve(launcher), 6);

    let smg = lookup("weapon.qcw05_upgraded_zm");
    let fire_mode = lookup("weapon.sf_qcw05_upgraded_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(smg).unwrap();
    inventory.set_attachment(&smg.id, Some("sf".into()));
    assert!(inventory.equip_alternate(weapons));
    inventory.debit_ammunition(fire_mode, 5);
    inventory.refill(weapons);
    assert_eq!(inventory.reserve(smg), 200);
    assert_eq!(inventory.reserve(fire_mode), 200);
}
