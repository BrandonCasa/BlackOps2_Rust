use super::{GameDefinition, LifeState, Player, Portals, SessionEntity, Vitality};
use crate::{
    crafting::CraftTarget,
    environment::parts::{PartState, Parts},
};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct CrystalPlinth {
    element: usize,
    part: &'static str,
    origin: Vec3,
    stage: CrystalStage,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
enum CrystalStage {
    #[default]
    Waiting,
    Plinth(f32),
    Looking(f32),
    Rising(f32),
    Ready,
}

impl CrystalStage {
    fn advance(self, dt: f32, looking: bool) -> Self {
        match self {
            Self::Plinth(t) if t <= dt => Self::Looking(0.),
            Self::Plinth(t) => Self::Plinth(t - dt),
            Self::Looking(t) if looking && t + dt >= 1. => Self::Rising(2.),
            Self::Looking(t) => Self::Looking(if looking { t + dt } else { 0. }),
            Self::Rising(t) if t <= dt => Self::Ready,
            Self::Rising(t) => Self::Rising(t - dt),
            other => other,
        }
    }

    fn offset(self) -> f32 {
        match self {
            Self::Waiting => -1.9812,
            Self::Plinth(t) => -1.016 - t / 6. * 0.9652,
            _ => -1.016,
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn mark_ready(plinths: &mut Query<&mut CrystalPlinth>) {
    for mut plinth in plinths {
        plinth.stage = CrystalStage::Ready;
    }
}

pub(super) fn spawn(commands: &mut Commands, game: &GameDefinition, server: &AssetServer) {
    for (element, (model, part, origin, yaw)) in [
        (
            "p6_zm_tm_elm_plinth_top_fire",
            "part.elemental_staff_fire.gem",
            Vec3::new(256.6416, -11.4808, 206.8068),
            135_f32,
        ),
        (
            "p6_zm_tm_elm_plinth_top_wind",
            "part.elemental_staff_air.gem",
            Vec3::new(268.6304, -11.4808, 206.8068),
            45.,
        ),
        (
            "p6_zm_tm_elm_plinth_top_lightning",
            "part.elemental_staff_lightning.gem",
            Vec3::new(256.6416, -11.4808, 194.818),
            315.,
        ),
        (
            "p6_zm_tm_elm_plinth_top_ice",
            "part.elemental_staff_water.gem",
            Vec3::new(268.6304, -11.4808, 194.818),
            315.,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // The plinth owns progression even if its optional model isn't available.
        let mut plinth = commands.spawn((
            SessionEntity,
            CrystalPlinth {
                element,
                part,
                origin,
                stage: CrystalStage::Waiting,
            },
            Transform::from_translation(origin - Vec3::Y * 1.9812)
                .with_rotation(Quat::from_rotation_y(yaw.to_radians())),
        ));
        if let Some(scene) = crate::assets::native_scene(game, model) {
            plinth.insert(WorldAssetRoot(
                server
                    .load_builder()
                    .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                        settings.load_animations = false;
                    })
                    .load(scene.clone()),
            ));
        }
    }
}

pub(super) fn update(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut portals: ResMut<Portals>,
    parts: Res<Parts>,
    players: Query<(&Player, &Transform, &Vitality), Without<CrystalPlinth>>,
    mut gems: Query<(&mut Transform, &mut Visibility), (With<CraftTarget>, Without<Player>)>,
    mut plinths: Query<(&mut CrystalPlinth, &mut Transform), Without<CraftTarget>>,
) {
    let dt = time.delta_secs();
    for (mut plinth, mut base) in &mut plinths {
        let index = plinth.element;
        if portals.visited[index] && plinth.stage == CrystalStage::Waiting {
            plinth.stage = CrystalStage::Plinth(6.);
        }
        // Resolve the current entity from crafting so recovery can replace a picked-up gem.
        let Some(&PartState::Available { entity }) = parts.pieces.get(plinth.part) else {
            base.translation = plinth.origin + Vec3::Y * plinth.stage.offset();
            continue;
        };
        let entity = Entity::from_bits(entity);
        let Ok((mut pose, mut visibility)) = gems.get_mut(entity) else {
            continue;
        };
        let stage = plinth.stage;
        *visibility = if matches!(stage, CrystalStage::Rising(_) | CrystalStage::Ready) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        let looking = matches!(stage, CrystalStage::Looking(_))
            && players.iter().any(|(player, body, health)| {
                let eye = body.translation + Vec3::Y * (player.eye_height - player.height * 0.5);
                let delta = pose.translation - eye;
                health.state() == LifeState::Standing
                    && delta.length_squared() < 161.29
                    && delta.normalize_or_zero().dot(
                        Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z,
                    ) > 0.
            });
        plinth.stage = stage.advance(dt, looking);
        match (stage, plinth.stage) {
            (CrystalStage::Looking(_), CrystalStage::Rising(_)) => {
                pose.translation.y -= 0.381;
                crate::staff_upgrades::part_glow(&mut commands, entity, plinth.part);
                crate::audio::emit_loop(
                    &mut commands,
                    "zmb_squest_crystal_loop",
                    crate::audio::SoundSource::attached(entity),
                );
                portals.crystals_ready[index] = true;
            }
            (CrystalStage::Rising(t), _) => {
                pose.translation.y += 0.1905 * dt.min(t);
                pose.rotate_y(dt);
            }
            (CrystalStage::Ready, _) => pose.rotate_y(dt),
            _ => {}
        }
        base.translation = plinth.origin + Vec3::Y * plinth.stage.offset();
    }
}

#[cfg(test)]
mod tests {
    use super::CrystalStage::*;

    #[test]
    fn crystal_requires_continuous_gaze_after_plinth_finishes() {
        let stage = Plinth(6.).advance(5., true).advance(1., true);
        assert_eq!(stage, Looking(0.));
        let interrupted = stage.advance(0.75, true).advance(0.25, false);
        assert_eq!(interrupted, Looking(0.));
        let rising = interrupted.advance(0.5, true).advance(0.5, true);
        assert_eq!(rising, Rising(2.));
        assert_eq!(rising.advance(1.5, false).advance(1., false), Ready);
    }

    #[test]
    fn crystal_plinth_stays_down_until_visited() {
        assert_eq!(Waiting.advance(30., true), Waiting);
        assert!((Waiting.offset() - Plinth(6.).offset()).abs() < 0.00001);
        assert_eq!(Plinth(0.).offset(), Ready.offset());
    }
}
