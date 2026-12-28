use super::*;
use crate::weapons::{WeaponEmission, WeaponIntent, WeaponInventory};

#[test]
fn every_unlocked_slot_has_a_weapon_and_legal_attachments() {
    let list = catalog();
    assert_eq!(list.weapons.len(), 39);
    assert_eq!(list.lethal.len(), 6);
    assert_eq!(list.tactical.len(), 9);
    assert_eq!(list.camos.len(), 46);
    assert_eq!(list.perks.len(), 16);
    assert_eq!(list.wildcards.len(), 8);
    assert_eq!(list.scorestreaks.len(), 22);
    for entry in &list.weapons {
        let mut gun = Gun::new(&entry.id);
        let def = gun.definition().unwrap();
        assert_eq!(def.name, entry.name);
        assert!(def.fire_interval > 0.);
        assert!(def.damage > 0);
        for attachment in &entry.attachments {
            gun.attachments = vec![attachment.clone()];
            gun.validate(1).unwrap();
            assert!(gun.definition().is_some());
            assert_ne!(list.label(attachment), attachment);
        }
    }
    for item in list.lethal.iter().chain(&list.tactical) {
        assert!(Gun::new(&item.id).definition().is_some());
    }
}

#[test]
fn create_a_class_checks_slots_conflicts_and_budget_after_deserialization() {
    for loadout in Loadout::presets() {
        let json = serde_json::to_string(&loadout).unwrap();
        let restored: Loadout = serde_json::from_str(&json).unwrap();
        restored.validate().unwrap();
        assert_eq!(loadout, restored);
    }
    let mut class = Loadout::empty();
    assert_eq!(class.definitions()[0].id.0, "weapon.knife_held_mp");
    class.primary = Some(Gun::new("an94_mp"));
    class.secondary = Some(Gun::new("mp7_mp"));
    assert!(class.validate().is_err());
    class.wildcards.push("overkill".into());
    class.validate().unwrap();
    class.primary.as_mut().unwrap().attachments = vec!["reflex".into(), "holo".into()];
    assert!(class.validate().is_err());
    class.primary.as_mut().unwrap().attachments =
        vec!["reflex".into(), "grip".into(), "fmj".into()];
    assert!(class.validate().is_err());
    class.wildcards.push("primary_gunfighter".into());
    class.perks = [
        vec!["lightweight".into()],
        vec!["toughness".into()],
        vec!["dexterity".into()],
    ];
    class.primary.as_mut().unwrap().camo = "gold".into();
    class.validate().unwrap();
    assert_eq!(class.points(), 10);
    class.lethal.push("frag_grenade_mp".into());
    assert!(class.validate().is_err());
    class.lethal.clear();
    class.primary.as_mut().unwrap().camo = "../unknown".into();
    assert!(class.validate().is_err());
}

#[test]
fn perks_and_equipment_require_the_corresponding_wildcards() {
    let mut class = Loadout::empty();
    class.perks[1] = vec!["fast_hands".into(), "scavenger".into()];
    class.lethal = vec!["frag_grenade_mp".into(); 2];
    assert!(class.validate().is_err());
    class.wildcards.push("perk2_greed".into());
    assert!(class.validate().is_err());
    class.wildcards.push("danger_close".into());
    class.validate().unwrap();
    class.lethal[1] = "hatchet_mp".into();
    assert!(class.validate().is_err());
    class.wildcards[1] = "tactician".into();
    class.lethal = vec!["flash_grenade_mp".into()];
    class.tactical = vec!["concussion_grenade_mp".into(); 2];
    class.validate().unwrap();
    class.tactical = class.lethal.clone();
    assert!(class.validate().is_err());
    class.tactical = vec!["pda_hack_mp".into(); 2];
    assert!(class.validate().is_err());
}

#[test]
fn attachments_and_damage_steps_use_the_patched_weapon_values() {
    let mut gun = Gun::new("an94_mp");
    let base = gun.definition().unwrap();
    assert_eq!(base.magazine, 30);
    assert_eq!(base.fire_interval, 0.096);
    assert_eq!(base.mechanics.intro_fire_seconds, 0.064);
    assert_eq!(damage_at(&base, 25.), 40);
    assert_eq!(damage_at(&base, 34.), 33);
    assert_eq!(damage_at(&base, 65.), 24);
    gun.attachments = vec!["extclip".into(), "silencer".into()];
    let modified = gun.definition().unwrap();
    assert_eq!(modified.magazine, 40);
    assert_eq!(damage_at(&modified, 25.), 33);
    assert_eq!(Gun::new("an94_mp").definition().unwrap().magazine, 30);
}

#[test]
fn multiplayer_classes_run_the_shared_inventory_and_dual_hand_fire() {
    let mut class = Loadout::empty();
    let mut pistol = Gun::new("fiveseven_mp");
    pistol.attachments.push("dw".into());
    class.secondary = Some(pistol);
    class.validate().unwrap();
    let weapons = class.definitions();
    assert_eq!(weapons.len(), 2);
    assert_eq!(weapons[0].dual_weapon.as_ref(), Some(&weapons[1].id));
    let mut inventory = WeaponInventory::default();
    inventory.grant(&weapons[0]).unwrap();
    let input = WeaponIntent {
        pressed: true,
        secondary_pressed: true,
        ..Default::default()
    };
    let fired = inventory.tick(1. / 60., input, &weapons);
    assert_eq!(fired.len(), 2);
    assert!(
        !fired
            .iter()
            .any(|e| matches!(e, WeaponEmission::DryFire(_)))
    );
    let active = inventory.active().unwrap();
    assert_eq!(active.magazine, weapons[0].magazine - 1);
    assert_eq!(active.left_magazine, Some(active.magazine));
}
