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
    assert_eq!(list.label("ghost"), "Ghost");
    assert!(
        list.camos
            .iter()
            .all(|c| !list.perks.iter().any(|p| p.id == c.id))
    );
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
        assert!(restored.valid_after_pickups());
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
    class.tactical = vec!["willy_pete_mp".into(); 2];
    assert!(class.validate().is_err());
    class.tactical.pop();
    class.validate().unwrap();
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
fn stocks_replace_aimed_pace_and_leave_hip_speed_unchanged() {
    for (id, pace) in [
        ("mp7_mp", 1.),
        ("an94_mp", 0.88),
        ("870mcs_mp", 0.88),
        ("mk48_mp", 0.72),
    ] {
        let mut gun = Gun::new(id);
        let base = gun.definition().unwrap();
        gun.attachments.push("stalker".into());
        let fitted = gun.definition().unwrap();
        let speed = crate::player::weapon_movement_scale;
        assert_eq!(speed(&base, 0.), speed(&fitted, 0.));
        assert!((speed(&fitted, 1.) - pace).abs() < 1e-6, "{id}");
        assert!(speed(&fitted, 1.) > speed(&base, 1.));
    }
}

#[test]
fn scopes_follow_the_fitted_optic_and_zoom_controls() {
    for (base, addon, shader) in [
        ("ballista_mp", "is", None),
        ("dsr50_mp", "acog", None),
        ("dsr50_mp", "ir", Some("ui.scope_overlay_envg_ir")),
        ("as50_mp", "vzoom", Some("ui.scope_overlay_vzoom")),
        ("mk48_mp", "vzoom", Some("ui.scope_overlay_specter")),
    ] {
        let mut gun = Gun::new(base);
        gun.attachments.push(addon.to_owned());
        let weapon = gun.definition().unwrap();
        let mut inventory = WeaponInventory::default();
        inventory.grant(&weapon).unwrap();
        assert_eq!(
            inventory.ads_overlay(&weapon).map(|id| id.0.as_str()),
            shader
        );
        if addon == "vzoom" {
            let first = inventory.effective_ads_fov(&weapon);
            inventory.toggle_zoom(&weapon);
            assert_ne!(inventory.effective_ads_fov(&weapon), first);
        }
    }
}

#[test]
fn fmj_extends_authored_surface_depths_without_turning_solid_materials_soft() {
    let mut gun = Gun::new("an94_mp");
    let base = gun.definition().unwrap().mechanics.penetration.unwrap();
    gun.attachments.push("fmj".into());
    let fmj = gun.definition().unwrap().mechanics.penetration.unwrap();
    assert_eq!(base[2], 0.3302);
    assert_eq!(base[5], 0.2286);
    assert_eq!(base[29], 0.);
    assert_eq!(fmj, base.map(|depth| depth * 2.));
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

#[test]
fn alternate_modes_preserve_rifle_ammo_and_track_grenades_separately() {
    for (device, expected) in [("sf", 29), ("gl", 1)] {
        let mut class = Loadout::empty();
        let mut gun = Gun::new("an94_mp");
        gun.attachments.push(device.into());
        class.primary = Some(gun);
        class.validate().unwrap();
        let weapons = class.definitions();
        let mut inventory = WeaponInventory::default();
        inventory.grant(&weapons[0]).unwrap();
        inventory.tick(
            0.,
            WeaponIntent {
                pressed: true,
                held: true,
                ..Default::default()
            },
            &weapons,
        );
        inventory.tick(1., WeaponIntent::default(), &weapons);
        assert_eq!(inventory.active().unwrap().magazine, 29);
        assert!(inventory.toggle_staff_mode(&weapons));
        assert_eq!(inventory.active().unwrap().magazine, expected);
        inventory.tick(1., WeaponIntent::default(), &weapons);

        // Dropping the gun in the alternate mode must preserve the rifle,
        // including a shared select-fire clip but excluding launcher rounds.
        let reserve = inventory.reserve(&weapons[0]);
        inventory
            .set_ammo(&weapons[1], expected - 1, None, 0)
            .unwrap();
        let dropped = inventory.ammo_snapshot(&weapons[0]).unwrap();
        assert_eq!(dropped.weapon.definition, weapons[0].id);
        assert_eq!(
            dropped.weapon.magazine,
            if device == "sf" { 28 } else { 29 }
        );
        assert_eq!(dropped.reserve, if device == "sf" { 0 } else { reserve });

        assert!(inventory.toggle_staff_mode(&weapons));
        assert_eq!(
            inventory.active().unwrap().magazine,
            dropped.weapon.magazine
        );
    }
}

#[test]
fn invalid_loadouts_cannot_select_unlisted_modes_or_auxiliary_weapons() {
    for id in ["sf_an94_mp", "knife_mp", "m32_wager_mp", "../../none"] {
        let class = Loadout {
            primary: Some(Gun::new(id)),
            ..Loadout::default()
        };
        assert!(class.validate().is_err());
    }
}

#[test]
fn exchanges_replicate_without_relaxing_spawn_budgets_or_accepting_unknown_guns() {
    let mut kit = Loadout::default();
    let mut gun = Gun::new("an94_mp");
    gun.attachments.push("silencer".into());
    kit.secondary = Some(gun);
    assert!(kit.validate().is_err());
    assert!(kit.valid_after_pickups());
    kit.secondary
        .as_mut()
        .unwrap()
        .attachments
        .push("unknown".into());
    assert!(!kit.valid_after_pickups());
    kit.secondary = Some(Gun::new("unknown_mp"));
    assert!(!kit.valid_after_pickups());
    kit.secondary = Some(Gun::new("frag_grenade_mp"));
    assert!(!kit.valid_after_pickups());
}

#[test]
fn traded_weapons_must_have_distinct_inventory_ids() {
    let mut kit = Loadout::default();
    kit.primary.clone_from(&kit.secondary);
    assert!(!kit.valid_after_pickups());
    kit.primary.as_mut().unwrap().attachments.push("dw".into());
    assert!(kit.valid_after_pickups());
    let weapons = kit.definitions();
    assert_ne!(weapons[0].id, weapons[1].id);
    kit.secondary.clone_from(&kit.primary);
    assert!(!kit.valid_after_pickups());
}
