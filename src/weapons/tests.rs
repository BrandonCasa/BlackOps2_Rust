use super::*;
use crate::test_support::{weapon, weapons as definitions};

#[test]
fn menu_equips_an_owned_weapon_without_replacing_it() {
    let sniper = weapon("weapon.dsr50_zm");
    let ray = weapon("weapon.ray_gun_zm");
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
    let weapons = definitions();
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

#[test]
fn empty_charged_staff_observes_dry_fire_cooldown_and_returns_to_idle() {
    let weapons = definitions();
    let staff = weapon("weapon.staff_air_upgraded_zm");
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
fn a_fresh_press_releases_the_existing_staff_charge_once() {
    let weapons = definitions();
    let staff = weapon("weapon.staff_fire_upgraded_zm");
    let dt = 1. / 60.;
    let hold = WeaponIntent {
        held: true,
        ..default()
    };
    let press = WeaponIntent {
        pressed: true,
        ..hold
    };
    for (ticks, level, cost) in [(29, 1, 1), (30, 2, 3), (59, 2, 3), (60, 3, 6)] {
        let mut inventory = WeaponInventory::default();
        inventory.grant(staff).unwrap();
        for tick in 0..ticks {
            assert!(
                inventory
                    .tick(dt, if tick == 0 { press } else { hold }, weapons)
                    .is_empty()
            );
        }
        assert_eq!(inventory.charge_level, level);
        let released = inventory.tick(dt, press, weapons);
        assert!(matches!(released.as_slice(), [WeaponEmission::Shot(id)]
            if weapon(&id.0).staff_tier() == Some(level)));
        assert_eq!(inventory.charge_level, 0);
        assert_eq!(inventory.active().unwrap().magazine, staff.magazine - cost);
        // No second shot or charge builds up during the 0.75 s refire delay.
        for _ in 1..45 {
            assert!(inventory.tick(dt, hold, weapons).is_empty());
            assert_eq!(inventory.charge_level, 0);
        }
        assert!(inventory.tick(dt, hold, weapons).is_empty());
        assert_eq!(inventory.charge_level, 1);
        assert!(matches!(inventory.tick(dt, default(), weapons).as_slice(),
            [WeaponEmission::Shot(id)] if id == &staff.id));
        assert_eq!(
            inventory.active().unwrap().magazine,
            staff.magazine - cost - 1
        );
    }
}

#[test]
fn selecting_a_weapon_retargets_a_staff_mode_change_without_restarting_the_drop() {
    let weapons = definitions();
    let staff = weapon("weapon.staff_air_upgraded_zm");
    let rifle = weapon("weapon.ak74u_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(staff).unwrap();
    let slot = inventory.grant(rifle).unwrap();
    assert!(inventory.toggle_staff_mode(weapons));
    let mut uninterrupted = inventory.clone();
    uninterrupted.tick(staff.mechanics.unequip_seconds, default(), weapons);
    assert_eq!(
        uninterrupted.active().unwrap().definition.0,
        "weapon.staff_revive_zm"
    );

    for select in [
        WeaponIntent {
            slot: Some(slot),
            ..default()
        },
        WeaponIntent {
            cycle: true,
            ..default()
        },
    ] {
        let mut selected = inventory.clone();
        selected.tick(0.2, default(), weapons);
        selected.tick(0.1, select, weapons);
        assert_eq!(selected.sequence, inventory.sequence);
        selected.tick(staff.mechanics.unequip_seconds - 0.3, default(), weapons);
        assert_eq!(selected.active_slot(), slot);
        assert!(matches!(selected.action, WeaponAction::Equipping { .. }));
    }
}

#[test]
fn shell_close_keeps_only_the_latest_switch_or_melee() {
    let weapons = definitions();
    let gun = weapon("weapon.870mcs_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(gun).unwrap();
    inventory.grant(weapon("weapon.mp40_zm")).unwrap();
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

#[test]
fn empty_shotgun_starts_the_authored_reload_without_transferring_rounds() {
    let weapons = definitions();
    let gun = weapon("weapon.870mcs_zm");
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
    let weapons = definitions();
    for id in ["weapon.870mcs_zm", "weapon.ksg_zm"] {
        let gun = weapon(id);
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

#[cfg(not(feature = "renzora"))]
#[test]
fn weapon_playback_roundtrip_preserves_shots_without_transferring_ammo() {
    let weapons = definitions();
    for id in ["weapon.c96_zm", "weapon.fivesevendw_zm"] {
        let gun = weapon(id);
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
    let weapons = definitions();
    for id in ["weapon.c96_zm", "weapon.fivesevendw_zm"] {
        let gun = weapon(id);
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
    let gun = weapon("weapon.fivesevendw_zm");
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
fn dual_triggers_fire_on_the_first_ready_tick() {
    let right = weapon("weapon.fivesevendw_zm");
    let left = weapon(&right.dual_weapon.as_ref().unwrap().0);
    let mut weapons = [right.clone(), left.clone()];
    for gun in &mut weapons {
        gun.mechanics.fire = FirePattern::Semi;
        gun.mechanics.intro_fire_shots = 0;
        gun.fire_interval = 0.1;
    }
    let mut inventory = WeaponInventory::default();
    inventory.grant(&weapons[0]).unwrap();
    let press = WeaponIntent {
        pressed: true,
        secondary_pressed: true,
        ..default()
    };
    let dt = 1. / 60.;
    for tick in 0..=12 {
        let intent = if tick % 3 == 0 { press } else { default() };
        let shots = inventory.tick(dt, intent, &weapons);
        if tick % 6 == 0 {
            assert!(
                matches!(shots.as_slice(),
                    [WeaponEmission::Shot(a), WeaponEmission::Shot(b)] if a == &right.id && b == &left.id
                ),
                "tick {tick}"
            );
        } else {
            assert!(shots.is_empty(), "premature shot on tick {tick}");
        }
    }
}

#[test]
fn dual_reload_waits_only_for_the_hand_still_firing() {
    let weapons = definitions();
    let right = weapon("weapon.fivesevendw_zm");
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

#[cfg(not(feature = "renzora"))]
#[test]
fn held_melee_uses_its_own_hit_and_recovery_while_firearms_use_the_quick_knife() {
    use crate::multiplayer::arsenal::Gun;
    let knife = Gun::new("knife_held_mp").definition().unwrap();
    for (id, hit, end) in [
        ("riotshield_mp", 0.125, 0.8),
        ("knife_held_mp", 0.05, 0.45),
        ("mp7_mp", 0.05, 0.45),
    ] {
        let mut weapons = vec![Gun::new(id).definition().unwrap()];
        if weapons[0].id != knife.id {
            weapons.push(knife.clone());
        }
        let mut inventory = WeaponInventory::default();
        inventory.grant(&weapons[0]).unwrap();
        inventory.set_melee_override(Some(knife.id.clone()));
        let strike = WeaponIntent {
            melee: true,
            ..default()
        };
        assert!(inventory.tick(0., strike, &weapons).is_empty());
        assert_eq!(
            inventory.action,
            WeaponAction::Melee {
                remaining: end,
                hit: false
            }
        );
        assert!(inventory.tick(hit - 0.001, default(), &weapons).is_empty());
        assert!(
            matches!(
                inventory.tick(0.001, default(), &weapons).as_slice(),
                [WeaponEmission::Melee]
            ),
            "{id}"
        );
        assert!(
            inventory
                .tick(end - hit - 0.001, default(), &weapons)
                .is_empty()
        );
        assert!(matches!(
            inventory.action,
            WeaponAction::Melee { hit: true, .. }
        ));
        assert!(inventory.tick(0.001, default(), &weapons).is_empty());
        assert_eq!(inventory.action, WeaponAction::Ready);
    }
}

#[cfg(not(feature = "renzora"))]
mod dual_pistols {
    use super::*;
    use crate::multiplayer::arsenal::{Gun, Loadout};

    fn pair(id: &str) -> (WeaponInventory, Vec<WeaponDefinition>) {
        let mut loadout = Loadout::empty();
        let mut pistol = Gun::new(id);
        pistol.attachments.push("dw".into());
        loadout.secondary = Some(pistol);
        let weapons = loadout.definitions();
        let mut inventory = WeaponInventory::default();
        inventory.grant(&weapons[0]).unwrap();
        (inventory, weapons)
    }

    fn both() -> WeaponIntent {
        WeaponIntent {
            pressed: true,
            secondary_pressed: true,
            ..default()
        }
    }

    #[test]
    fn tap_and_hold_fire_one_burst_per_hand_at_their_own_cadence() {
        for hold in [false, true] {
            let (mut inventory, weapons) = pair("beretta93r_mp");
            let mut ticks = [Vec::new(), Vec::new()];
            for tick in 1..=30 {
                let mut intent = if matches!(tick, 1 | 14) {
                    both()
                } else {
                    default()
                };
                intent.held = hold && tick != 13;
                intent.secondary_held = intent.held;
                for event in inventory.tick(1. / 60., intent, &weapons) {
                    let WeaponEmission::Shot(id) = event else {
                        panic!("expected a shot on tick {tick}")
                    };
                    let hand = weapons.iter().position(|w| w.id == id).unwrap();
                    ticks[hand].push(tick);
                    assert_eq!(inventory.hand_shot_elapsed(hand == 1), Some(0.));
                }
            }
            assert_eq!(ticks[0], [1, 4, 8, 14, 17, 21]);
            assert_eq!(ticks[1], [1, 5, 9, 14, 18, 22]);
            let gun = inventory.active().unwrap();
            assert_eq!((gun.magazine, gun.left_magazine), (9, Some(9)));
            assert_eq!(inventory.reserve(&weapons[0]), 105);
        }
    }

    #[test]
    fn staggered_bursts_stop_at_the_last_round_without_dry_firing() {
        let (mut inventory, weapons) = pair("beretta93r_mp");
        inventory.set_ammo(&weapons[0], 2, Some(1), 0).unwrap();
        let mut shots = Vec::new();
        for tick in 1..=15 {
            let intent = WeaponIntent {
                pressed: tick == 1,
                secondary_pressed: tick == 2,
                ..default()
            };
            for event in inventory.tick(1. / 60., intent, &weapons) {
                let WeaponEmission::Shot(id) = event else {
                    panic!("expected a shot on tick {tick}")
                };
                shots.push((tick, id));
            }
        }
        assert_eq!(
            shots,
            [
                (1, weapons[0].id.clone()),
                (2, weapons[1].id.clone()),
                (4, weapons[0].id.clone()),
            ]
        );
        assert!(inventory.hand_last_shot(false) && inventory.hand_last_shot(true));
        assert!(matches!(
            inventory.tick(0., both(), &weapons).as_slice(),
            [WeaponEmission::DryFire(_), WeaponEmission::DryFire(_)]
        ));
    }

    #[test]
    fn reloading_interrupts_each_burst_at_readiness_and_preserves_only_transfers() {
        let (mut inventory, weapons) = pair("beretta93r_mp");
        inventory.tick(0., both(), &weapons);
        let reload = WeaponIntent {
            reload: true,
            ..default()
        };
        for (hand, dt) in [(0, 0.048), (1, 0.016)] {
            let events = inventory.tick(dt, if hand == 0 { reload } else { default() }, &weapons);
            assert!(
                matches!(events.as_slice(),[WeaponEmission::ReloadStarted{weapon,..}] if weapon == &weapons[hand].id)
            );
        }
        // Only the right hand crosses its 1.30 s transfer before sprint begins.
        let sprint = WeaponIntent {
            sprint: true,
            ..default()
        };
        assert!(inventory.tick(1.285, sprint, &weapons).is_empty());
        assert!(inventory.tick(1., default(), &weapons).is_empty());
        let gun = inventory.active().unwrap();
        assert_eq!((gun.magazine, gun.left_magazine), (15, Some(14)));
        assert_eq!(inventory.reserve(&weapons[0]), 104);
        for left in [false, true] {
            assert!(inventory.hand_reload_timing(left).is_none());
        }
    }

    #[test]
    fn only_consecutive_shots_carry_fractional_time_and_replicas_never_queue_them() {
        let (mut inventory, mut weapons) = pair("beretta93r_mp");
        weapons[0].mechanics.burst_delay = 0.1;
        let press = WeaponIntent {
            pressed: true,
            ..default()
        };
        inventory.tick(0., press, &weapons);
        let mut replica = WeaponInventory::default();
        replica.grant(&weapons[0]).unwrap();
        replica.apply_playback(inventory.playback());
        assert!(replica.tick(0.05, default(), &weapons).is_empty());
        inventory.tick(0.05, default(), &weapons);
        assert!((inventory.hands[0].cooldown - 0.062).abs() < 1e-6);
        inventory.tick(0.062, default(), &weapons);
        assert!((inventory.hands[0].cooldown - 0.164).abs() < 1e-6);
        assert!(inventory.tick(0.16, press, &weapons).is_empty());
        inventory.tick(0.01, press, &weapons);
        assert!((inventory.hands[0].cooldown - 0.048).abs() < 1e-6);
    }

    #[test]
    fn held_automatic_and_semi_triggers_keep_their_fire_patterns() {
        for (name, count) in [("kard_mp", 5), ("fiveseven_mp", 1)] {
            let (mut inventory, weapons) = pair(name);
            for tick in 1..=17 {
                let intent = WeaponIntent {
                    held: true,
                    secondary_held: true,
                    ..if tick == 1 { both() } else { default() }
                };
                inventory.tick(1. / 60., intent, &weapons);
            }
            let gun = inventory.active().unwrap();
            let expected = weapons[0].magazine - count;
            assert_eq!(
                (gun.magazine, gun.left_magazine),
                (expected, Some(expected))
            );
            assert!(inventory.tick(0.2, default(), &weapons).is_empty());
        }
    }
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
    let weapons = definitions();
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
    let weapons = definitions();
    let dual = weapon("weapon.fivesevendw_zm");
    let rifle = weapon("weapon.ak74u_zm");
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
    three.grant(weapon("weapon.mp40_zm")).unwrap();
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

#[test]
fn pellets_share_the_shot_spread_but_sample_separate_directions() {
    let gun = weapon("weapon.870mcs_zm");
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

#[test]
fn reload_clocks_transfer_and_finish_on_authored_fixed_ticks() {
    let weapons = definitions();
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

#[test]
fn max_ammo_refills_both_modes_only_while_the_attachment_is_owned() {
    let weapons = definitions();
    let rifle = weapon("weapon.type95_upgraded_zm");
    let launcher = weapon("weapon.gl_type95_zm");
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
            inventory.restore_primary();
        }
    }
    inventory.debit_ammunition(launcher, 2);
    inventory.set_attachment(&rifle.id, None);
    inventory.refill(weapons);
    assert_eq!(inventory.reserve(launcher), 6);

    let smg = weapon("weapon.qcw05_upgraded_zm");
    let fire_mode = weapon("weapon.sf_qcw05_upgraded_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(smg).unwrap();
    inventory.set_attachment(&smg.id, Some("sf".into()));
    assert!(inventory.equip_alternate(weapons));
    inventory.debit_ammunition(fire_mode, 5);
    inventory.refill(weapons);
    assert_eq!(inventory.reserve(smg), 200);
    assert_eq!(inventory.reserve(fire_mode), 200);
}

#[test]
fn alternate_modes_preserve_slot_ownership_and_primary_ammo() {
    let weapons = definitions();
    for (id, attachment) in [
        ("weapon.type95_upgraded_zm", Some("gl")),
        ("weapon.qcw05_upgraded_zm", Some("sf")),
        ("weapon.staff_air_upgraded_zm", None),
    ] {
        let primary = weapon(id);
        let mut inventory = WeaponInventory::default();
        inventory.grant(primary).unwrap();
        inventory.set_attachment(&primary.id, attachment.map(str::to_owned));
        inventory.set_ammo(primary, 5, None, 11).unwrap();
        assert!(inventory.equip_alternate(weapons));
        let other = inventory.definition(weapons).unwrap();
        assert_ne!(primary.id, other.id);
        assert_eq!(inventory.grant(primary), Err(InventoryError::AlreadyOwned));
        assert_eq!(
            inventory.replace(1, primary),
            Err(InventoryError::AlreadyOwned)
        );
        assert_eq!(inventory.owned().count(), 1);
        assert!(!inventory.equip_alternate(weapons));
        assert!(inventory.ammo_snapshot(weapon("weapon.mp40_zm")).is_none());

        inventory.set_ammo(other, 0, None, 1).unwrap();
        let saved = inventory.ammo_snapshot(primary).unwrap();
        assert_eq!(saved.weapon.definition, primary.id);
        let expected = if attachment == Some("sf") {
            let alternate = inventory.ammo_snapshot(other).unwrap();
            assert_eq!(alternate.reserve_capacity, primary.reserve);
            inventory.fill_received(other);
            assert_eq!(inventory.reserve(primary), primary.reserve);
            inventory.restore_received(other, &alternate);
            (0, 1)
        } else {
            (5, 11)
        };
        assert_eq!((saved.weapon.magazine, saved.reserve), expected);
        inventory.restore_primary();
        assert_eq!(inventory.active().unwrap().magazine, saved.weapon.magazine);
        assert_eq!(inventory.reserve(primary), saved.reserve);
        assert!(inventory.equip_alternate(weapons));
        assert_eq!(inventory.active().unwrap().magazine, 0);
        assert_eq!(inventory.reserve(other), 1);
    }
}

#[test]
fn restored_ammo_keeps_the_receiving_weapons_hand_count_and_limits() {
    let single = weapon("weapon.mp40_zm");
    let dual = weapon("weapon.fivesevendw_zm");
    let mut inventory = WeaponInventory::default();
    inventory.grant(single).unwrap();
    inventory.grant(dual).unwrap();
    for (gun, incoming, expected) in [
        (single, Some(u32::MAX), None),
        (dual, None, Some(0)),
        (dual, Some(u32::MAX), Some(dual.magazine)),
    ] {
        let restored = inventory
            .set_ammo(gun, u32::MAX, incoming, u32::MAX)
            .unwrap();
        assert_eq!(restored.magazine, gun.magazine);
        assert_eq!(restored.left_magazine, expected);
        assert_eq!(inventory.reserve(gun), gun.reserve);
    }
}

#[test]
fn a_missing_swap_target_cancels_without_losing_the_held_weapon() {
    let gun = weapon("weapon.mp40_zm");
    for target in [1, 4, usize::MAX] {
        let mut inventory = WeaponInventory::default();
        inventory.grant(gun).unwrap();
        inventory.action = WeaponAction::Unequipping {
            remaining: 0.01,
            duration: 0.1,
            target: Some(target),
        };
        let intent = WeaponIntent {
            cycle: true,
            ..default()
        };
        assert!(inventory.tick(0.02, intent, definitions()).is_empty());
        assert_eq!(inventory.action, WeaponAction::Ready);
        assert_eq!(inventory.active().unwrap().definition, gun.id);
    }
}

#[test]
fn instant_aim_is_finite_even_when_no_time_has_elapsed() {
    let mut gun = weapon("weapon.mp40_zm").clone();
    gun.mechanics.ads_enabled = true;
    gun.mechanics.ads_seconds = [0., 0.];
    let mut inventory = WeaponInventory::default();
    inventory.grant(&gun).unwrap();
    for ads in [true, true, false, false] {
        let intent = WeaponIntent { ads, ..default() };
        inventory.tick(0., intent, std::slice::from_ref(&gun));
        assert_eq!(inventory.ads, if ads { 1. } else { 0. });
    }
}
#[test]
fn horizontal_zoom_retraces_its_window_until_the_opposite_endpoint() {
    let mut rifle = weapon("weapon.mp40_zm").clone();
    rifle.mechanics.ads_seconds = [1., 1.];
    rifle.mechanics.ads_zoom_fraction = [0.5, 0.25];
    let vertical = |angle: f32| 2. * (0.75 * (0.5 * angle.to_radians()).tan()).atan();
    rifle.mechanics.ads_fov = vertical(40.).to_degrees();
    let hip = vertical(80.).to_degrees();
    let weapons = std::slice::from_ref(&rifle);
    let mut gun = WeaponInventory::default();
    gun.grant(&rifle).unwrap();
    for (dt, ads, angle) in [
        (0.5, true, 80.),
        (0.25, true, 60.),
        (0.125, false, 70.),
        (0.375, true, 40.),
        (0.125, false, 60.),
        (0.0625, true, 50.),
        (0.1875, false, 80.),
        (0.75, false, 80.),
    ] {
        gun.tick(dt, WeaponIntent { ads, ..default() }, weapons);
        let zoom = gun.look_zoom(hip, weapons);
        let expected = (angle * 0.5_f32).to_radians().tan() / 40_f32.to_radians().tan();
        assert!((zoom.tangent_ratio - expected).abs() < 1e-5);
        assert!((gun.ads_fov(hip, &rifle) - vertical(angle)).abs() < 1e-5);
    }
}

#[test]
fn sniper_cuts_at_full_aim_then_tracks_the_authored_release_and_zoom_switch() {
    let rifle = weapon("weapon.dsr50_upgraded_zm");
    let weapons = std::slice::from_ref(rifle);
    let mut gun = WeaponInventory::default();
    gun.grant(rifle).unwrap();
    let aim = WeaponIntent {
        ads: true,
        ..default()
    };
    gun.tick(0.399, aim, weapons);
    assert_eq!(gun.look_zoom(55., weapons).progress, 0.);
    gun.tick(0.001, aim, weapons);
    assert_eq!(gun.look_zoom(55., weapons).progress, 1.);
    gun.tick(0.0125, default(), weapons);
    assert!((gun.look_zoom(55., weapons).progress - 0.5).abs() < 1e-5);
    gun.set_attachment(&rifle.id, Some("vzoom".into()));
    gun.tick(0.1, aim, weapons);
    gun.toggle_zoom(rifle);
    gun.tick(0.0625, aim, weapons);
    let half = gun.ads_fov(55., rifle) * 0.5;
    assert!((half.tan().atan2(0.75).to_degrees() * 2. - 25.).abs() < 1e-4);
    gun.tick(0.0625, aim, weapons);
    assert!((gun.ads_fov(55., rifle).to_degrees() - gun.effective_ads_fov(rifle)).abs() < 1e-4);
}
