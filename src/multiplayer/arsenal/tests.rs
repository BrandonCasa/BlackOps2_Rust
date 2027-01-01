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
fn ads_timing_and_optic_zoom_use_the_patched_attachment_variants() {
    for (id, optic, quickdraw, seconds, fractions) in [
        ("mp7_mp", "reflex", true, [0.1, 0.1], [0., 0.]),
        ("an94_mp", "rangefinder", true, [0.15, 0.15], [0.3, 0.]),
        ("mk48_mp", "vzoom", true, [0.3375, 0.3], [0.016, 0.05]),
        ("fiveseven_mp", "reflex", false, [0.125, 0.125], [0.9, 0.]),
        ("ballista_mp", "is", false, [0.2975, 0.35], [0.5, 0.4]),
        ("dsr50_mp", "ir", false, [0.4, 0.6], [0.016, 0.05]),
    ] {
        let mut gun = Gun::new(id);
        gun.attachments.push(optic.into());
        if quickdraw {
            gun.attachments.push("fastads".into());
        }
        gun.validate(2).unwrap();
        let weapon = gun.definition().unwrap();
        for (actual, expected) in weapon.mechanics.ads_seconds.into_iter().zip(seconds) {
            assert!((actual - expected).abs() < 1e-6, "{id} {optic}");
        }
        let fitted = &weapon.attachments["defaultattachment"];
        assert_eq!(fitted.ads_zoom_fraction, Some(fractions), "{id} {optic}");
        if optic == "ir" {
            assert!(fitted.ads_fov.is_empty());
        }
    }
}

#[test]
fn ads_zoom_and_mouse_response_round_trip_for_every_multiplayer_gun_and_attachment() {
    let controls = crate::input::ControlSettings::default();
    let tuning = crate::assets::Tuning::default();
    let hip = 55.;
    for entry in &catalog().weapons {
        for addon in std::iter::once(None).chain(entry.attachments.iter().map(Some)) {
            let mut gun = Gun::new(&entry.id);
            gun.attachments.extend(addon.cloned());
            let weapon = gun.definition().unwrap();
            let weapons = std::slice::from_ref(&weapon);
            let mechanics = &weapon.mechanics;
            let enabled = mechanics.ads_enabled && weapon.dual_weapon.is_none();
            let mut local = WeaponInventory::default();
            local.grant(&weapon).unwrap();
            let mut guest = local.clone();
            let optic = weapon
                .attachments
                .get(local.attachment())
                .and_then(|a| a.ads_zoom_fraction)
                .unwrap_or_default();
            for (direction, aiming) in [true, false].into_iter().enumerate() {
                let ticks = mechanics.ads_seconds[direction] * 60.;
                let window = if optic[direction] == 0. {
                    mechanics.ads_zoom_fraction[direction]
                } else {
                    optic[direction]
                };
                let input = WeaponIntent {
                    ads: aiming,
                    ..Default::default()
                };
                for frame in 1..=(ticks - 1e-5).ceil() as u32 {
                    local.tick(1. / 60., input, weapons);
                    let elapsed = (frame as f32 / ticks).min(1.);
                    let pose = if !enabled {
                        0.
                    } else if aiming {
                        elapsed
                    } else {
                        1. - elapsed
                    };
                    assert!((local.ads - pose).abs() < 1e-5, "{gun:?} frame {frame}");
                    let expected = if window == 0. {
                        f32::from(pose == 1.)
                    } else {
                        (1. - (1. - pose) / window).max(0.)
                    };
                    let zoom = local.look_zoom(hip, weapons);
                    assert!(
                        (zoom.progress - expected).abs() < 3e-5,
                        "{gun:?} frame {frame}"
                    );
                    let scale = controls.mouse_scale(&tuning, zoom);
                    assert!(scale.is_finite() && scale.min_element() > 0.);
                    guest.apply_playback(local.playback());
                    assert_eq!(guest.playback(), local.playback());
                    assert_eq!(guest.ads_fov(hip, &weapon), local.ads_fov(hip, &weapon));
                }
                let aimed = enabled && aiming;
                assert_eq!(local.ads, f32::from(aimed), "{gun:?}");
                let target = if aimed {
                    local.effective_ads_fov(&weapon)
                } else {
                    hip
                };
                assert!((local.ads_fov(hip, &weapon).to_degrees() - target).abs() < 1e-4);
                if aimed {
                    local.toggle_zoom(&weapon);
                }
            }
        }
    }
}

#[test]
fn variable_and_dual_optics_interpolate_from_the_wide_view_on_their_own_clocks() {
    for (weapon, optic, wide, narrow, enter, leave) in [
        ("dsr50_mp", "vzoom", 35., 15., 0.125, 0.125),
        ("mk48_mp", "vzoom", 30., 12.5, 0.125, 0.125),
        ("mk48_mp", "dualoptic", 45., 30., 0.15, 0.08),
        ("an94_mp", "dualoptic", 50., 30., 0.15, 0.08),
    ] {
        let mut gun = Gun::new(weapon);
        gun.attachments.push(optic.into());
        gun.validate(1).unwrap();
        let def = gun.definition().unwrap();
        let mut inv = WeaponInventory::default();
        inv.grant(&def).unwrap();
        let aim = WeaponIntent {
            ads: true,
            ..Default::default()
        };
        let tick = |inv: &mut WeaponInventory, dt, angle: f32| {
            inv.tick(dt, aim, std::slice::from_ref(&def));
            let half = inv.ads_fov(55., &def) * 0.5;
            let actual = half.tan().atan2(0.75).to_degrees() * 2.;
            assert!(
                (actual - angle).abs() < 1e-4,
                "{weapon} {optic}: {actual} vs {angle}"
            );
        };
        tick(&mut inv, 1., wide);
        assert!(inv.toggle_zoom(&def));
        tick(&mut inv, enter / 2., (wide + narrow) * 0.5);
        tick(&mut inv, enter / 2., narrow);
        assert!(inv.toggle_zoom(&def));
        tick(&mut inv, leave / 2., (wide + narrow) * 0.5);
        tick(&mut inv, leave / 2., wide);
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
            assert!(!inventory.toggle_zoom(&weapon));
            inventory.ads = 1.;
            assert!(inventory.toggle_zoom(&weapon));
            assert!(inventory.effective_ads_fov(&weapon) < first);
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
