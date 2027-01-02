use super::{BoxPhase, BoxVisual, Stations};
use crate::{
    assets::{GameDefinition, native_scene},
    audio,
};
use bevy::{prelude::*, world_serialization::WorldAssetRoot};

// The Tomb leave clip runs for 231 frames at 30 Hz, after the flight.
pub(super) const LEAVE: f32 = 231. / 30.;
pub(super) const RELOCATION: f32 = 5.5 + LEAVE;

#[derive(Component)]
pub(super) struct Bear(Entity);

fn flight(age: f32) -> Option<Transform> {
    if age >= 5.5 {
        return None;
    }
    let spin = ((age - 1.5) / 4.).clamp(0., 1.);
    let out = ((age - 4.5) / 0.5).clamp(0., 1.);
    let back = ((age - 5.) / 0.5).clamp(0., 1.);
    let yaw = (-90. + 3000. * spin * spin).to_radians();
    let z = 20. * out * out - 100. * back * back;
    Some(
        Transform::from_translation(Vec3::new(0., 45., z) * 0.0254)
            .with_rotation(Quat::from_rotation_y(yaw)),
    )
}

pub(super) fn present(
    mut commands: Commands,
    server: Res<AssetServer>,
    game: Res<GameDefinition>,
    stations: Res<Stations>,
    boxes: Query<(Entity, &ChildOf, &BoxVisual, Option<&Bear>)>,
    mut transforms: Query<&mut Transform>,
) {
    for (model, parent, visual, bear) in &boxes {
        let pose = match stations.boxes.get(visual.index) {
            Some(BoxPhase::Relocating { remaining }) => flight(RELOCATION - *remaining),
            _ => None,
        };
        match (pose, bear) {
            (Some(pose), None) => {
                let Some(scene) = native_scene(&game, "zombie_teddybear") else {
                    continue;
                };
                let root = commands
                    .spawn((
                        ChildOf(parent.parent()),
                        pose,
                        Visibility::Inherited,
                        WorldAssetRoot(server.load(scene.clone())),
                    ))
                    .id();
                commands.entity(model).insert(Bear(root));
                if game.map.assets() == crate::maps::MapId::Origins {
                    audio::emit(
                        &mut commands,
                        "zmb_hellbox_bear",
                        audio::SoundSource::attached(root),
                    );
                }
            }
            (Some(pose), Some(Bear(root))) => {
                if let Ok(mut transform) = transforms.get_mut(*root) {
                    *transform = pose;
                }
            }
            (None, Some(Bear(root))) => {
                commands.entity(*root).try_despawn();
                commands.entity(model).remove::<Bear>();
            }
            (None, None) => {}
        }
    }
}

#[test]
fn on_refund_the_bear_spins_and_leaves_before_the_lid_moves() {
    let start = flight(0.).unwrap();
    assert!((start.translation.y - 1.143).abs() < 1e-5);
    assert_eq!(start, flight(1.5).unwrap());
    assert_ne!(flight(3.).unwrap().rotation, start.rotation);
    assert!((flight(5.).unwrap().translation.z - 0.508).abs() < 1e-5);
    assert!(flight(5.49).unwrap().translation.z < -1.9);
    assert!(flight(5.5).is_none());
}
