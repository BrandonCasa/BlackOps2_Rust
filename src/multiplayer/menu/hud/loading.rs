use super::{LevelReady, MatchConfig, MenuFont, ORANGE, PALE, canvas, frame, label, rect};
use crate::multiplayer::maps;
use bevy::{image::ImageLoaderSettings, prelude::*, text::LineBreak};

#[derive(Component)]
pub(super) struct LoadingScreen;

#[derive(Component)]
pub(super) struct Pulse(u8);

// Match UI is blended in the native UNORM buffer before display.wesl
// applies the display ramp. Keep the preview's authored RGB codes here,
// just like native HUD images. The main menu uses a normal sRGB camera.
fn preview_settings(settings: &mut ImageLoaderSettings) {
    settings.is_srgb = false;
}

fn caption_shade() -> (Node, BackgroundGradient) {
    (
        rect(0., 360., 1280., 360.),
        BackgroundGradient::from(LinearGradient::to_bottom(vec![
            ColorStop::new(Color::NONE, percent(0)),
            ColorStop::new(Color::BLACK.with_alpha(0.50), percent(22)),
            ColorStop::new(Color::BLACK.with_alpha(0.68), percent(58)),
            ColorStop::new(Color::BLACK.with_alpha(0.80), percent(100)),
        ])),
    )
}

pub(super) fn setup(
    mut commands: Commands,
    config: Res<MatchConfig>,
    server: Res<AssetServer>,
    face: Res<MenuFont>,
) {
    let title = maps()
        .iter()
        .find(|map| map.id == config.map)
        .map_or(config.map.as_str(), |map| map.name);
    commands
        .spawn((
            LoadingScreen,
            canvas(),
            GlobalZIndex(95),
            BackgroundColor(Color::BLACK),
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn(frame()).with_children(|p| {
                if config.level_root().join("preview.png").is_file() {
                    // The match's default source is the selected level. Keep
                    // this handle separate from the library:// menu thumbnail.
                    let preview = server
                        .load_builder()
                        .with_settings(preview_settings)
                        .load("preview.png");
                    p.spawn((
                        ImageNode::new(preview).with_mode(NodeImageMode::Stretch),
                        rect(0., 0., 1280., 720.),
                    ));
                }
                p.spawn(caption_shade());
                p.spawn((rect(84., 437., 5., 88.), BackgroundColor(ORANGE)));
                p.spawn((
                    label(&face, "MULTIPLAYER", 20., ORANGE),
                    rect(106., 433., 585., 25.),
                ));
                p.spawn((
                    label(&face, title.to_uppercase(), 64., Color::WHITE),
                    rect(103., 459., 1074., 75.),
                ));
                p.spawn((
                    label(&face, config.mode.title().to_uppercase(), 28., ORANGE),
                    rect(85., 545., 1040., 34.),
                ));
                p.spawn((
                    label(&face, config.mode.description(), 21., PALE),
                    rect(86., 582., 1018., 53.),
                ))
                .insert(TextLayout::new(Justify::Left, LineBreak::WordOrCharacter));
                p.spawn((
                    rect(85., 644., 1110., 1.),
                    BackgroundColor(Color::srgba(0.72, 0.84, 0.92, 0.48)),
                ));
                p.spawn((
                    label(&face, "PREPARING MATCH", 17., Color::WHITE),
                    rect(86., 661., 280., 24.),
                ));
                for i in 0..7 {
                    p.spawn((
                        Pulse(i),
                        rect(1085. + 16. * f32::from(i), 665., 11., 11.),
                        BackgroundColor(ORANGE),
                    ));
                }
            });
        });
}

pub(super) fn update(
    mut commands: Commands,
    ready: Option<Res<LevelReady>>,
    roots: Query<Entity, With<LoadingScreen>>,
    mut pulses: Query<(&Pulse, &mut BackgroundColor)>,
    time: Res<Time<Real>>,
) {
    if ready.is_some() {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    let phase = time.elapsed_secs() * 5.;
    for (pulse, mut color) in &mut pulses {
        color.0 = ORANGE.with_alpha(0.58 + (phase - f32::from(pulse.0) * 0.72).sin() * 0.42);
    }
}

#[test]
fn match_preview_preserves_encoded_rgb_and_leaves_the_upper_half_unshaded() {
    let mut settings = ImageLoaderSettings::default();
    preview_settings(&mut settings);
    assert!(!settings.is_srgb);
    let (shade, _) = caption_shade();
    assert_eq!(shade.top, px(360.));
    assert_eq!(shade.height, px(360.));
}

#[test]
fn loading_overlay_waits_for_the_level_and_releases_its_children() {
    let mut app = App::new();
    app.init_resource::<Time<Real>>()
        .add_systems(Update, update);
    let root = app.world_mut().spawn(LoadingScreen).id();
    let pulse = app
        .world_mut()
        .spawn((Pulse(0), BackgroundColor::default(), ChildOf(root)))
        .id();
    app.update();
    assert!(app.world().get::<Pulse>(pulse).is_some());
    app.insert_resource(LevelReady).update();
    assert!(app.world().get::<LoadingScreen>(root).is_none());
    assert!(app.world().get::<Pulse>(pulse).is_none());
}
