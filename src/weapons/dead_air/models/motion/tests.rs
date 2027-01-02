use super::*;
use crate::weapons::WeaponIntent;

fn rest() -> Frame {
    Frame {
        shot: 10.,
        ..default()
    }
}

#[test]
fn magazine_or_shell_returns_to_battery_on_the_live_inventory_clock() {
    let mut game = crate::test_support::armed_game();
    crate::weapons::dead_air::install_test_profiles(&mut game);
    let weapons = &game.content.weapons;
    for design in &super::super::DESIGNS {
        for id in [design.id, design.packed] {
            let gun = game.content.weapon_named(id).unwrap();
            let kind = Mechanism::of(&gun.id).unwrap();
            let mut inventory = WeaponInventory::default();
            inventory.grant(gun).unwrap();
            inventory.tick(
                0.,
                WeaponIntent {
                    pressed: true,
                    ..default()
                },
                weapons,
            );
            let first = Frame::sample(&inventory, gun, None, 0.);
            let shot = Motion::sample(kind, first);
            assert_eq!(first.packed, id == design.packed);
            assert_eq!(first.spent, 1);
            assert!(shot.pull > 0.99);
            assert!(
                shot.trigger
                    .transform_point(kind.trigger())
                    .abs_diff_eq(kind.trigger(), 0.001)
            );
            assert!(shot.root.transform_point(kind.grips()[0]).x < kind.grips()[0].x - 10.);
            let mut loading = false;
            let mut handled = false;
            let mut full = false;
            // One pressed trigger includes the full four-round Morse burst.
            for tick in 1..960 {
                let now = tick as f32 / 64.;
                inventory.tick(
                    1. / 64.,
                    WeaponIntent {
                        reload: now >= 2. && !loading,
                        ..default()
                    },
                    weapons,
                );
                let frame = Frame::sample(&inventory, gun, None, now);
                let pose = Motion::sample(kind, frame);
                for local in [
                    pose.root,
                    pose.bolt,
                    pose.trigger,
                    pose.feed,
                    pose.pump,
                    pose.piston,
                    pose.rotor,
                    pose.lever,
                    pose.hammer,
                    pose.catch,
                    pose.sight,
                ] {
                    assert!(
                        local.translation.is_finite() && local.rotation.is_normalized(),
                        "{id} at {now}"
                    );
                    assert_eq!(local.scale, Vec3::ONE);
                }
                if inventory.reload_timing(gun).is_some() {
                    loading = true;
                    handled |=
                        pose.hands[1].travel.length() > 50. && pose.feed.translation.length() > 45.;
                } else if loading {
                    full = inventory.active().unwrap().magazine == gun.magazine;
                    assert!(pose.feed.translation.length() < 0.001, "{id} did not seat");
                    assert!(pose.hands.into_iter().all(|hand| hand.travel == Vec3::ZERO));
                    break;
                }
            }
            assert!(
                loading && handled && full,
                "{id} load={loading} moved={handled} full={full}"
            );
        }
    }
}

#[test]
fn arm_tracks_the_charging_handle_and_the_pump_through_their_full_strokes() {
    for i in 0..=60 {
        let cycle = i as f32 / 60.;
        let frame = Frame {
            cycle: Some(cycle),
            ..rest()
        };
        let cutlass = Motion::sample(Cutlass, frame);
        let harpoon = Motion::sample(Harpoon, frame);
        assert_eq!(cutlass.bolt.translation, cutlass.pump.translation);
        assert_eq!(cutlass.hands[1].travel, cutlass.pump.translation);
        if (0.2..0.88).contains(&cycle) {
            let knob = harpoon.bolt.transform_point(Vec3::new(-874., -24., 60.));
            let hand = Harpoon.grips()[0] + harpoon.hands[0].travel;
            assert!(knob.abs_diff_eq(hand, 0.001));
        }
        if i == 30 {
            assert_eq!(cutlass.pump.translation, -94. * Vec3::X);
            assert_eq!(harpoon.bolt.translation.x, -110.);
            assert!(
                harpoon
                    .bolt
                    .rotation
                    .abs_diff_eq(angle(-54., 0., 0.), 0.001)
            );
        }
    }
}

#[test]
fn solar_flares_twelve_detents_index_without_moving_the_axle() {
    let axle = Vec3::new(-225., -19., 0.);
    for (packed, chambers) in [(false, 6), (true, 12)] {
        let pose = Motion::sample(
            Corona,
            Frame {
                spent: 1,
                packed,
                load: Loading {
                    open: 1.,
                    ..default()
                },
                ..rest()
            },
        );
        let cylinder = pose.part(Group::Cylinder);
        assert!(
            cylinder
                .transform_point(axle)
                .abs_diff_eq(axle - Vec3::Z * 68., 0.001)
        );
        assert!(
            cylinder
                .rotation
                .abs_diff_eq(Quat::from_rotation_x(TAU / chambers as f32), 0.001)
        );
    }
}

#[test]
fn aiming_settles_breathing_and_equipping_brings_the_grip_up_to_the_sights() {
    for kind in [
        Riptide, Cutlass, Morse, Harpoon, Corona, Siren, Relay, Undertow,
    ] {
        let grip = kind.grips()[0];
        let point = |clock, ads, lowered| {
            Motion::sample(
                kind,
                Frame {
                    clock,
                    ads,
                    lowered,
                    ..rest()
                },
            )
            .root
            .transform_point(grip)
        };
        let hip = point(0., 0., 0.).distance(point(1.8, 0., 0.));
        let ads = point(0., 1., 0.).distance(point(1.8, 1., 0.));
        assert!(hip > 0.3 && ads < hip * 0.1);
        assert!(point(0., 0., 1.).y < point(0., 0., 0.).y - 140.);
    }
}

#[test]
fn blender_takes_loop_with_matching_endpoints_and_keep_the_ik_poles_live() {
    use library::Take;
    for kind in [
        Riptide, Cutlass, Morse, Harpoon, Corona, Siren, Relay, Undertow,
    ] {
        for take in [Take::Stand, Take::Walk, Take::Sprint] {
            let first = take.sample(kind, 0.);
            let last = take.sample(kind, 1.);
            assert_eq!(first.travel, last.travel);
            assert_eq!(first.angles, last.angles);
            for (a, b) in first.elbows.iter().zip(last.elbows) {
                assert!(a.distance(b) < 0.06);
            }
        }
        let mut elbow = 0.0_f32;
        let mut fingers = Take::Fire.sample(kind, 0.).digits.map(f32::abs);
        for k in 0..=480 {
            let frame = Take::Load.sample(kind, k as f32 / 480.);
            elbow = elbow.max(frame.elbows[1].length());
            for (max, value) in fingers.iter_mut().zip(frame.digits) {
                *max = max.max(value.abs());
            }
        }
        assert!(elbow > 5., "{kind:?}");
        assert!(
            fingers.iter().all(|angle| *angle > 0.1),
            "{kind:?}: {fingers:?}"
        );
    }
}

#[test]
fn fingers_follow_the_magazine_from_its_grasp_through_transfer() {
    for (kind, pin) in [
        (Riptide, Vec3::new(-324., 53., 1.)),
        (Morse, Vec3::new(-420., -125., 0.)),
        (Harpoon, Vec3::new(-764., -92., 0.)),
        (Siren, Vec3::new(-619., -72., 0.)),
        (Relay, Vec3::new(-367., -117., 0.)),
        (Undertow, Vec3::new(-223., -71., 0.)),
    ] {
        for k in 90..=360 {
            let frame = Frame {
                load: Loading {
                    open: 1.,
                    feed: k as f32 / 480.,
                    ..default()
                },
                ..rest()
            };
            let pose = Motion::sample(kind, frame);
            let palm = kind.grips()[1] + pose.hands[1].travel;
            let held = pose.feed.transform_point(pin);
            if kind == Riptide {
                // Resting left index offset measured on the hip-fire rig.
                // The cassette top is at +42.2 mm and left wall at -17.6 mm.
                let finger = palm + pose.hands[1].rotation * Vec3::new(7., -27., 0.);
                let local = pose.feed.rotation.inverse() * (finger - pose.feed.translation);
                assert!((49.0..55.0).contains(&local.y), "sample {k}: {local}");
                assert!((-27.0..-22.0).contains(&local.z), "sample {k}: {local}");
            }
            assert!(
                palm.distance(held) < 0.1,
                "{kind:?} sample {k}: {palm} vs {held}"
            );
        }
    }
}

#[test]
fn undertow_support_hand_stays_on_the_cell_during_each_shell_insert() {
    // Cell_Stack is centred at (-222.94, -71.07, 0.08) mm in the exported
    // assembly. The support hand clasps the lower, near side of the stack.
    let center = Vec3::new(-223., -71., 0.);
    let seat = Vec3::new(-16., -35., -26.);
    for k in 0..=120 {
        let pose = Motion::sample(
            Undertow,
            Frame {
                load: Loading {
                    open: 1.,
                    shell: Some(k as f32 / 120.),
                    ..default()
                },
                ..rest()
            },
        );
        let hand = Undertow.grips()[1] + pose.hands[1].travel;
        let held = pose.part(Group::Cell).transform_point(center + seat);
        assert!(hand.abs_diff_eq(held, 0.1), "insert {k}: {hand} vs {held}");
    }
}
