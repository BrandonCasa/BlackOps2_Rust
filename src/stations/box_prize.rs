//! Draw the Mystery Box contents independently of the gameplay random stream.
use super::{BOX_HOLD, BOX_WEAPONS, BoxPhase, BoxVisual, Stations};
use crate::{assets::GameDefinition, origins::content::WeaponId};
use bevy::{
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};

use crate::assets::SOURCE_UNIT_METERS as INCH;

struct Model {
    weapon: WeaponId,
    scene: Handle<WorldAsset>,
    parts: Vec<(Handle<WorldAsset>, Vec3)>,
    dual: bool,
}

#[derive(Default)]
pub(super) struct Display {
    models: Vec<Model>,
    selected: Option<usize>,
    pieces: Vec<Entity>,
    previous: Vec<Entity>,
}

impl Display {
    fn clear(&mut self, commands: &mut Commands) {
        for piece in self.pieces.drain(..).chain(self.previous.drain(..)) {
            commands.entity(piece).try_despawn();
        }
        self.selected = None;
    }

    fn load(&mut self, game: &GameDefinition, server: &AssetServer, beacon: bool) {
        for name in BOX_WEAPONS
            .iter()
            .copied()
            .chain(beacon.then_some("beacon_zm"))
        {
            let Some(weapon) = game
                .content
                .weapons
                .iter()
                .find(|w| w.id.0.strip_prefix("weapon.") == Some(name))
            else {
                continue;
            };
            let Some(pickup) = weapon.pickup.as_ref() else {
                continue;
            };
            let Some(scene) = game
                .content
                .presentations
                .iter()
                .find(|p| p.id == *pickup)
                .and_then(|p| p.scene.as_ref())
                .filter(|scene| !scene.trim().is_empty())
            else {
                continue;
            };
            self.models.push(Model {
                weapon: weapon.id.clone(),
                scene: server.load(scene.clone()),
                parts: weapon
                    .pickup_parts
                    .iter()
                    .map(|part| {
                        (
                            server.load(part.scene.clone()),
                            Vec3::from_array(part.translation),
                        )
                    })
                    .collect(),
                dual: weapon.mechanics.dual_wield,
            });
        }
    }
}

// The weapon rise starts half a second after opening. The visual switches
// follow the 30 Hz animation, independently of the server's award timer.
fn rise(seconds: f32) -> Option<(usize, [Vec3; 2])> {
    const SWITCHES: [u8; 40] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 20, 22, 24, 26, 28, 31,
        34, 37, 40, 43, 46, 49, 52, 57, 63, 69, 75, 81, 89, 99, 109,
    ];
    let frame = (seconds - 0.5) * 30.;
    if frame < 0. {
        return None;
    }
    let cycle = SWITCHES.partition_point(|f| f32::from(*f) <= frame) - 1;
    let t = (frame / 117.).clamp(0., 1.);
    let slide = 23.622 * (1. - t * t * (3. - 2. * t));
    Some((
        cycle,
        [
            Vec3::new(-6.2371, 47.8627 - slide, 0.) * INCH,
            Vec3::new(-4.2624, 47.0195 - slide, 3.8654) * INCH,
        ],
    ))
}

fn prize_offset(remaining: f32) -> Vec3 {
    // The twelve-second return accelerates for its first six seconds.
    let t = (BOX_HOLD - remaining).clamp(0., BOX_HOLD);
    let travel = if t < 6. { t * t / 12. } else { t - 3. };
    Vec3::new(0., 50. - 10. * travel / 9., 0.) * INCH
}

pub(super) fn present(
    mut commands: Commands,
    server: Res<AssetServer>,
    game: Res<GameDefinition>,
    stations: Res<Stations>,
    unlocks: Res<crate::tablets::TabletProgress>,
    mut boxes: Query<(&mut BoxVisual, &ChildOf)>,
    mut poses: Query<&mut Transform>,
    bound: Query<(), With<crate::rendering::animated_models::NativeSkinPalette>>,
) {
    for (mut visual, parent) in &mut boxes {
        let index = visual.index;
        let elapsed = visual.elapsed;
        let phase = stations.boxes.get(index);
        let display = &mut visual.prize;
        if !matches!(
            phase,
            Some(BoxPhase::Rolling { .. } | BoxPhase::Reward { .. })
        ) {
            if !display.models.is_empty() {
                display.clear(&mut commands);
                display.models.clear();
            }
            continue;
        }
        if display.models.is_empty() {
            // Keep the preview scene handles alive through the spin.
            display.load(&game, &server, unlocks.beacon_unlocked);
        }
        let owner = parent.parent();
        let (selection, offsets) = match phase {
            Some(BoxPhase::Rolling { .. }) => {
                let Some((cycle, offsets)) = rise(elapsed) else {
                    continue;
                };
                let n = display.models.len();
                if n == 0 {
                    continue;
                }
                let idx = (cycle * 7 + index + stations.purchases as usize) % n;
                if !server.is_loaded_with_dependencies(display.models[idx].scene.id()) {
                    continue;
                }
                (idx, offsets)
            }
            Some(BoxPhase::Reward {
                weapon, remaining, ..
            }) => {
                let Some(idx) = display.models.iter().position(|m| m.weapon == *weapon) else {
                    display.clear(&mut commands);
                    continue;
                };
                let offset = prize_offset(*remaining);
                let mut other = offset;
                if display.models[idx].dual
                    && let Ok(pose) = poses.get(owner)
                {
                    // The second pistol is offset in world space on every site.
                    other += pose.rotation.inverse() * (Vec3::new(-3., -3., 3.) * INCH);
                }
                (idx, [offset, other])
            }
            _ => continue,
        };
        let rotation = Quat::from_rotation_y(std::f32::consts::PI);
        // Loading the scene does not mean its native mesh is bound yet.
        // Keep one visible preview until the next one can draw, even when
        // several switch frames elapse in a single update.
        let rolling = matches!(phase, Some(BoxPhase::Rolling { .. }));
        let ready = display.pieces.iter().all(|&piece| bound.contains(piece));
        if ready || !rolling {
            for piece in display.previous.drain(..) {
                commands.entity(piece).try_despawn();
            }
        }
        if display.selected != Some(selection) && (ready || !rolling) {
            if rolling {
                std::mem::swap(&mut display.previous, &mut display.pieces);
            } else {
                display.clear(&mut commands);
            }
            let scene = display.models[selection].scene.clone();
            let count = if display.models[selection].dual { 2 } else { 1 };
            for offset in offsets.into_iter().take(count) {
                let entity = commands
                    .spawn((
                        ChildOf(owner),
                        WorldAssetRoot(scene.clone()),
                        Transform::from_translation(offset).with_rotation(rotation),
                        Visibility::Inherited,
                    ))
                    .id();
                // A part shares the gun's rotation, motion and removal on a switch.
                for (part, translation) in &display.models[selection].parts {
                    commands.spawn((
                        ChildOf(entity),
                        WorldAssetRoot(part.clone()),
                        Transform::from_translation(*translation),
                        Visibility::Inherited,
                    ));
                }
                display.pieces.push(entity);
            }
            display.selected = Some(selection);
        }
        for pieces in [&display.pieces, &display.previous] {
            for (entity, offset) in pieces.iter().zip(offsets) {
                if let Ok(mut pose) = poses.get_mut(*entity) {
                    pose.translation = offset;
                }
            }
        }
    }
}

#[test]
fn box_rise_and_return_follow_the_preview_and_reward_clocks() {
    assert_eq!(rise(0.49), None);
    let (first, start) = rise(0.5).unwrap();
    assert_eq!(first, 0);
    assert_eq!(rise(1.5).unwrap().0, 23);
    let (last, end) = rise(4.45).unwrap();
    assert_eq!(last, 39);
    for (a, b) in start.into_iter().zip(end) {
        assert!((b - a).abs_diff_eq(Vec3::Y * (23.622 * INCH), 0.0001));
    }
    assert_eq!(prize_offset(12.), Vec3::Y * (50. * INCH));
    assert!(prize_offset(6.).abs_diff_eq(Vec3::Y * ((50. - 10. / 3.) * INCH), 0.0001));
    assert_eq!(prize_offset(0.), Vec3::Y * (40. * INCH));
}
