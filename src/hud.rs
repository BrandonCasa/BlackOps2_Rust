use crate::{GameState, life::Vitality, player::Player};
use bevy::prelude::*;

mod grenades;
pub(crate) mod native;
mod origins;
mod scoreboard;
#[cfg(any(not(feature = "renzora"), test))]
mod svg;
#[cfg(all(feature = "renzora", test))]
mod svg_profile;
mod victis;
mod vulture;
mod widgets;

#[cfg(not(feature = "renzora"))]
pub(crate) fn install_svg(app: &mut App) {
    app.init_asset_loader::<svg::SvgLoader>();
}

#[derive(Component)]
pub(crate) struct Crosshair;
#[derive(Component)]
pub(crate) struct PlayerOverlay;
#[derive(Component)]
struct DamageEdge;

pub struct HudPlugin;
impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(origins::OriginsHudPlugin)
            .add_systems(OnEnter(GameState::StartingSession), setup)
            .add_systems(Update, damage_feedback);
        grenades::install(app);
    }
}

fn setup(
    mut commands: Commands,
    cameras: Query<Entity, With<crate::rendering::display::GameUiCamera>>,
    server: Res<AssetServer>,
    game: Res<crate::assets::GameDefinition>,
    existing: Query<Entity, With<DamageEdge>>,
) {
    let Ok(camera) = cameras.single() else { return };
    for entity in &existing {
        commands.entity(entity).despawn();
    }
    let Some(image) = game
        .content
        .ui_assets
        .iter()
        .find(|image| image.id.0 == "ui.overlay_low_health")
    else {
        return;
    };
    commands.spawn((
        PlayerOverlay,
        native::NativeUiRoot,
        DamageEdge,
        ImageNode {
            image: native::load_image(&server, image),
            image_mode: NodeImageMode::Stretch,
            color: Color::NONE,
            ..default()
        },
        UiTargetCamera(camera),
        GlobalZIndex(20),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100.),
            height: percent(100.),
            ..default()
        },
    ));
}

fn damage_feedback(
    players: Query<(&Vitality, &crate::player_health::Recovery), With<Player>>,
    definition: Option<Res<crate::assets::GameDefinition>>,
    state: Res<State<GameState>>,
    mut edges: Query<&mut ImageNode, With<DamageEdge>>,
) {
    let alpha = if **state == GameState::Playing {
        players.single().ok().zip(definition.as_ref()).map_or(
            0.,
            |((health, recovery), definition)| {
                let flash = recovery.feedback
                    * (1. - recovery.age / definition.player_health.feedback_seconds).max(0.);
                let critical =
                    if recovery.critical && health.state() == crate::life::LifeState::Standing {
                        0.3 + 0.15 * (recovery.age * std::f32::consts::TAU / 0.8).sin()
                    } else {
                        0.
                    };
                (flash
                    + critical
                    + if health.state() == crate::life::LifeState::Downed {
                        0.5
                    } else {
                        0.
                    })
                .clamp(0., 0.65)
            },
        )
    } else {
        0.
    };
    for mut image in &mut edges {
        image.color = Color::linear_rgba(1., 1., 1., alpha);
    }
}
