use super::*;
use crate::weapons::WeaponIntent;
use Mechanism::*;

fn markers(
    track: &mut Track,
    kind: Mechanism,
    sequence: u64,
    signal: WeaponSignal,
    frame: Foley,
) -> Vec<&'static str> {
    let mut seen = Vec::new();
    track.advance(
        (Entity::PLACEHOLDER, kind, false),
        sequence,
        signal,
        frame,
        |name| seen.push(name),
    );
    seen
}

#[test]
fn samples_keep_real_mixer_profiles_and_have_no_native_secondaries() {
    let mut game = crate::test_support::AUDIO.clone();
    let start = game.content.sounds.len();
    configure(&mut game);
    assert_eq!(game.content.sounds.len() - start, RECORDINGS.len());
    let mut slots = std::collections::HashSet::new();
    for recording in RECORDINGS {
        let layer = &game.audio.aliases[recording.name].native[0];
        let profile = &game.audio.aliases[recording.mixer].native[0];
        let slot = layer.sound_index.unwrap();
        assert!(slot >= start && slots.insert(slot));
        let sample = &game.content.sounds[slot];
        assert_eq!(layer.sound.as_ref(), Some(&sample.id));
        assert!(sample.path.starts_with("embedded://"));
        assert!(
            sample
                .path
                .ends_with(&format!("/maps/dead_air/{}.ogg", recording.file))
        );
        assert!(sample.pitch[0] < 1. && sample.pitch[1] > 1.);
        assert!(sample.volume > 0. && sample.volume < layer.volume_max);
        assert!(layer.reverb_send > 0. && layer.reverb_send < 0.5);
        assert_eq!(layer.channel, audio::Channel::Effects);
        assert_eq!(layer.priority, profile.priority);
        assert_eq!(layer.bus, profile.bus);
        assert_eq!(layer.duck_group, profile.duck_group);
        assert_eq!(
            layer.spatial,
            matches!(recording.name, HATCH | SLIDE | SLAM | HEAVE | SKID | DEBRIS)
        );
        if !layer.spatial {
            assert!(layer.secondary.is_none());
            assert_eq!(layer.delay, 0.);
        }
    }
    for (first, second, third, stop) in [(HATCH, SLIDE, SLAM, 0.83), (HEAVE, SKID, DEBRIS, 0.67)] {
        let a = &game.audio.aliases[first].native[0];
        let b = &game.audio.aliases[second].native[0];
        let c = &game.audio.aliases[third].native[0];
        assert_eq!(a.secondary.as_deref(), Some(second));
        assert_eq!(b.secondary.as_deref(), Some(third));
        assert!(c.secondary.is_none());
        assert!(a.delay == 0. && a.delay < b.delay && b.delay < c.delay && c.delay < stop);
    }
}

#[test]
fn replace_only_handling_notifies_and_bindings_for_station_receivers() {
    let mut game = crate::test_support::AUDIO.clone();
    game.content.weapons = crate::test_support::weapons().to_vec();
    weapons::install_test_profiles(&mut game);
    let stock = WeaponId("weapon.scar_zm".into());
    let custom = WeaponId(weapons::MORSE.into());
    let native_reload = game.audio.bindings.get("weapon.scar_zm.reload").cloned();
    let shot = game.audio.bindings["weapon.morse_zm.shot"].clone();
    let original_map = game.map;
    game.map = MapId::DeadAir;
    assert!(!owns(&game, &custom));
    configure(&mut game);
    assert!(!owns(&game, &stock));
    assert!(owns(&game, &custom));
    let def = game.content.weapon(&custom).unwrap();
    let reload = &def.animation_actions[&WeaponAnimation::Reload];
    assert!(owns_notes(&game, &custom, reload));
    assert!(!owns_notes(&game, &stock, reload));
    assert!(!owns_notes(
        &game,
        &custom,
        &def.animation_actions[&WeaponAnimation::Fire]
    ));
    assert_eq!(
        game.audio.bindings.get("weapon.scar_zm.reload"),
        native_reload.as_ref()
    );
    assert_eq!(game.audio.bindings["weapon.morse_zm.shot"], shot);
    for id in [weapons::MORSE, weapons::MAYDAY] {
        for event in ["reload", "reload_empty", "dry_fire"] {
            assert!(!game.audio.bindings.contains_key(&format!("{id}.{event}")));
        }
    }
    game.map = original_map;
    assert!(!owns(&game, &custom));
}

#[test]
fn magazine_markers_cross_once_through_skips_clock_corrections_and_cancel() {
    let mut track = Track::default();
    let sample = |t| Foley {
        feed: Some(t),
        ..default()
    };
    let mut advance = |frame| markers(&mut track, Morse, 8, WeaponSignal::Reload, frame);
    assert_eq!(advance(sample(0.25)), [CUFF, CATCH, SNAP, EXTRACT]);
    assert!(advance(sample(0.1)).is_empty());
    assert!(advance(sample(0.25)).is_empty());
    assert_eq!(advance(sample(0.62)), [POUCH, INSERT]);
    assert!(markers(&mut track, Morse, 9, WeaponSignal::Melee, default()).is_empty());
    assert_eq!(
        markers(&mut track, Morse, 10, WeaponSignal::Reload, sample(0.749)),
        [CUFF, CATCH, SNAP, EXTRACT, POUCH, INSERT]
    );
    assert_eq!(
        markers(&mut track, Morse, 10, WeaponSignal::Reload, sample(0.75)),
        [SEAT]
    );
    assert_eq!(
        markers(&mut track, Morse, 10, WeaponSignal::Reload, sample(1.)),
        [BOLT_OUT, LATCH]
    );
    assert_eq!(
        markers(&mut track, Relay, 10, WeaponSignal::Reload, sample(1.)),
        [
            CUFF, CATCH, DISCHARGE, EXTRACT, POUCH, INSERT, SEAT, RATCHET, ARC
        ]
    );
}

#[test]
fn each_shell_is_a_new_action_but_the_two_halves_of_a_stroke_share_a_clock() {
    let mut track = Track::default();
    let shell = Foley {
        shell: Some(0.70),
        ..default()
    };
    for seq in [14, 15] {
        let mut tick = || markers(&mut track, Cutlass, seq, WeaponSignal::ShellInsert, shell);
        assert_eq!(tick(), [POUCH, CATCH, INSERT, SEAT]);
        assert!(tick().is_empty());
    }
    let close = Foley {
        closing: Some(0.9),
        ..default()
    };
    assert_eq!(
        markers(&mut track, Cutlass, 16, WeaponSignal::ReloadEnd, close),
        [BOLT_OUT, LEVER, SNAP]
    );
    let pump = |t| Foley {
        cycle: Some(t),
        ..default()
    };
    assert_eq!(
        markers(&mut track, Cutlass, 17, WeaponSignal::Fire, pump(0.47)),
        [BOLT_OUT, INDEX]
    );
    assert_eq!(
        markers(&mut track, Cutlass, 18, WeaponSignal::Rechamber, pump(0.6)),
        [LEVER]
    );
    assert_eq!(
        markers(&mut track, Cutlass, 19, WeaponSignal::Idle, pump(0.94)),
        [SNAP]
    );
    assert_eq!(
        markers(&mut track, Harpoon, 20, WeaponSignal::Fire, pump(0.5)),
        [LEVER, BOLT_OUT]
    );
    assert!(markers(&mut track, Harpoon, 21, WeaponSignal::Melee, pump(0.95)).is_empty());
    assert!(markers(&mut track, Harpoon, 22, WeaponSignal::Idle, pump(0.98)).is_empty());
    assert_eq!(
        markers(&mut track, Harpoon, 23, WeaponSignal::Fire, pump(1.)),
        [LEVER, BOLT_OUT, SNAP, LATCH]
    );
}

#[test]
fn draw_holster_and_dry_fire_are_edges() {
    let mut track = Track::default();
    let draw = Foley {
        raise: Some(0.8),
        ..default()
    };
    assert_eq!(
        markers(&mut track, Siren, 2, WeaponSignal::FirstEquip, draw),
        [CUFF, KIT, LATCH]
    );
    let dry = Foley {
        dry: true,
        ..default()
    };
    for seq in [3, 4] {
        let mut trigger = || markers(&mut track, Siren, seq, WeaponSignal::DryFire, dry);
        assert_eq!(trigger(), [SEAR]);
        assert!(trigger().is_empty());
    }
    let lower = Foley {
        lower: Some(0.8),
        ..default()
    };
    assert_eq!(
        markers(&mut track, Siren, 5, WeaponSignal::Unequip, lower),
        [BUCKLE, POUCH]
    );
}

#[test]
fn sampled_magazine_seat_tracks_real_ammo_transfer_at_both_reload_speeds() {
    let mut game = crate::test_support::armed_game();
    weapons::install_test_profiles(&mut game);
    for id in [weapons::RIPTIDE, weapons::WHITEWATER] {
        let def = game.content.weapon_named(id).unwrap();
        for scale in [1., 0.5] {
            let mut inventory = WeaponInventory::default();
            inventory.grant(def).unwrap();
            inventory.set_reload_duration_scale(scale);
            let mut track = Track::default();
            let mut transfers = 0;
            let mut seats = 0;
            for frame in 0..420 {
                let intent = WeaponIntent {
                    pressed: frame == 0,
                    reload: frame == 40,
                    ..default()
                };
                // ReloadCompleted follows the hand returning to the grip.
                // The magazine enters the well earlier in the action.
                let before = inventory.active().unwrap().magazine;
                inventory.tick(1. / 64., intent, &game.content.weapons);
                let advanced = inventory.active().unwrap().magazine > before;
                let sample = weapons::foley(&inventory, def).unwrap();
                let cues = markers(
                    &mut track,
                    Riptide,
                    inventory.sequence,
                    inventory.signal,
                    sample,
                );
                if advanced {
                    transfers += 1;
                }
                if cues.contains(&SEAT) {
                    seats += 1;
                }
                assert_eq!(
                    advanced,
                    cues.contains(&SEAT),
                    "{id} x{scale} frame {frame}"
                );
            }
            assert_eq!((transfers, seats), (1, 1));
        }
    }
}
