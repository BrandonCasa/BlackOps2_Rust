//! mpv paints a child of the game window. The editor waits for a presentation
//! from the game window itself before showing it and its children.
use super::LoadingPlayback;
use crate::{GameState, rendering::GameCamera};
use bevy::{camera::visibility::RenderLayers, prelude::*};
use renzora_scene_api::HideInHierarchy;

#[derive(Component)]
pub(super) struct LoadingSurface;

pub(super) fn show(mut commands: Commands) {
    // A normal Bevy camera can present while the native film pass has no
    // scene to composite. Only the text below targets this camera.
    let camera = commands
        .spawn((
            LoadingSurface,
            HideInHierarchy,
            Camera2d,
            Camera {
                order: -1,
                clear_color: ClearColorConfig::Custom(Color::srgb(0.035, 0.045, 0.055)),
                ..default()
            },
            RenderLayers::none(),
            Msaa::Off,
        ))
        .id();
    commands
        .spawn((
            LoadingSurface,
            HideInHierarchy,
            UiTargetCamera(camera),
            Node {
                width: percent(100.),
                height: percent(100.),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|ui| {
            ui.spawn((
                Text::new("Loading Origins…"),
                TextFont {
                    font_size: 24.0.into(),
                    ..default()
                },
                TextColor(Color::srgb(0.90, 0.91, 0.93)),
                Pickable::IGNORE,
            ));
        });
}

/// Renzora reactivates its default scene camera every Update. Keep it
/// suspended until finish_starting_session requests the first native frame,
/// then yield before extraction so the game can satisfy that request.
pub(super) fn update(
    mut commands: Commands,
    state: Res<State<GameState>>,
    playback: Res<LoadingPlayback>,
    mut game: Query<&mut Camera, With<GameCamera>>,
    roots: Query<Entity, With<LoadingSurface>>,
) {
    if matches!(**state, GameState::Loading | GameState::StartingSession) {
        let Some(frame) = playback.first_frame.as_ref() else {
            for mut camera in &mut game {
                camera.is_active = false;
            }
            return;
        };
        // Keep the background below the film pass while pipelines compile.
        // A requested frame doesn't yet mean the game can display one.
        if !frame.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
    }
    for entity in &roots {
        commands.entity(entity).try_despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_loading_yields_to_the_game_camera_after_the_first_film_frame() {
        let mut app = App::new();
        app.insert_resource(State::new(GameState::StartingSession))
            .init_resource::<LoadingPlayback>()
            .add_systems(Startup, show)
            .add_systems(PostUpdate, update);
        let game = app.world_mut().spawn((GameCamera, Camera::default())).id();
        app.update();
        let world = app.world_mut();
        let target = world.query::<&UiTargetCamera>().single(world).unwrap().0;
        assert_ne!(target, game);
        assert!(!world.get::<Camera>(game).unwrap().is_active);
        assert!(world.get::<Camera>(target).unwrap().is_active);
        assert_eq!(
            world.query::<&Text>().single(world).unwrap().0,
            "Loading Origins…"
        );
        // The SDK activates the default camera again while assets are loading.
        world.get_mut::<Camera>(game).unwrap().is_active = true;
        app.update();
        let world = app.world_mut();
        assert!(!world.get::<Camera>(game).unwrap().is_active);
        assert!(world.get::<Camera>(target).unwrap().is_active);
        world.resource_mut::<LoadingPlayback>().first_frame = Some(Default::default());
        world.get_mut::<Camera>(game).unwrap().is_active = true;
        app.update();
        let world = app.world_mut();
        assert!(world.get::<Camera>(game).unwrap().is_active);
        assert!(world.get::<Camera>(target).unwrap().is_active);
        world
            .resource::<LoadingPlayback>()
            .first_frame
            .as_ref()
            .unwrap()
            .store(true, std::sync::atomic::Ordering::Release);
        app.update();
        let world = app.world_mut();
        assert!(world.get_entity(target).is_err());
        assert!(world.query::<&Text>().iter(world).next().is_none());
        assert!(world.get::<Camera>(game).unwrap().is_active);
    }
}
