use super::{Input, Survival, Survivor, Walker};
use crate::{
    assets::GameDefinition,
    input::{self, Actions, ControlSettings, GameInput, gamepad::Gamepads},
    life::{LifeState, Vitality},
    multiplayer::{Launch, combat::Control, network::Client},
    rendering::{self, GameCamera},
};
use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};

mod actors;
mod doors;
mod first_person;
mod hud;
mod sounds;

#[cfg(feature = "dev-tools")]
pub(super) use actors::inspect_grips;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct LocalInput;

pub(super) fn install(app: &mut App) {
    app.init_resource::<Actions>()
        .init_resource::<GameInput>()
        .add_systems(
            PreUpdate,
            (input::collect, look)
                .chain()
                .after(bevy::input::InputSystems),
        )
        .add_systems(
            FixedUpdate,
            (sample, input::finish_tick).chain().in_set(LocalInput),
        )
        .add_systems(Update, leave_match);
    first_person::install(app);
    actors::install(app);
    doors::install(app);
    hud::install(app);
    sounds::install(app);
}

fn local_slot(client: Option<&Client>) -> Option<u8> {
    client.map_or(Some(0), Client::slot)
}

#[cfg(feature = "dev-tools")]
pub(super) fn ready_rigs(world: &mut World) -> (bool, std::collections::HashSet<Entity>) {
    if !world.contains_resource::<GameInput>() {
        return (false, default());
    }
    let mut rigs = world.query::<&crate::presentation::Rig>();
    let arms = rigs.iter(world).any(|rig| rig.arms && rig.ready);
    let weapon = rigs
        .iter(world)
        .any(|rig| !rig.arms && !rig.knife && rig.ready && rig.attached);
    (arms && weapon, actors::ready(world))
}

fn leave_match(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Gamepads,
    survival: Res<Survival>,
    mut was_over: Local<bool>,
    client: Option<Res<Client>>,
    mut launch: MessageWriter<Launch>,
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
) {
    let Ok((window, cursor)) = windows.single_mut() else {
        return;
    };
    if let Some(reason) = client.as_deref().and_then(Client::error) {
        input::update_cursor(window, cursor, false);
        launch.write(Launch::Disconnected(format!("Disconnected. {reason}")));
        return;
    }
    let finished = survival.over;
    let confirm = finished
        && *was_over
        && (keys.just_pressed(KeyCode::Enter) || pads.just_pressed(GamepadButton::South));
    *was_over = finished;
    let leave = window.focused && (keys.just_pressed(KeyCode::Escape) || confirm);
    input::update_cursor(window, cursor, !finished && !leave);
    if leave {
        launch.write(Launch::Menu);
    }
}

#[test]
fn controller_leave_requires_a_fresh_confirmation_after_game_over() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Survival>()
        .add_message::<Launch>()
        .add_systems(Update, leave_match);
    app.world_mut().spawn((Window::default(), PrimaryWindow));
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    for (over, button, leave) in [
        (false, GamepadButton::Start, false),
        (false, GamepadButton::South, false),
        (true, GamepadButton::South, false),
        (true, GamepadButton::Start, false),
        (true, GamepadButton::South, true),
    ] {
        app.world_mut().resource_mut::<Survival>().over = over;
        let mut pad = app.world_mut().get_mut::<Gamepad>(pad).unwrap();
        pad.digital_mut().reset_all();
        pad.digital_mut().press(button);
        app.update();
        assert_eq!(
            matches!(
                app.world_mut()
                    .resource_mut::<Messages<Launch>>()
                    .drain()
                    .next(),
                Some(Launch::Menu)
            ),
            leave
        );
    }
}

fn look(
    mut input: ResMut<GameInput>,
    settings: Res<ControlSettings>,
    game: Res<GameDefinition>,
    client: Option<Res<Client>>,
    mut players: Query<(&Survivor, &mut Input)>,
) {
    let delta = std::mem::take(&mut input.look);
    let local = local_slot(client.as_deref());
    let Some((s, mut view)) = players.iter_mut().find(|(s, _)| Some(s.id) == local) else {
        return;
    };
    (view.0.yaw, view.0.pitch) = settings.turn(
        &game.tuning,
        s.inventory
            .look_zoom(crate::rendering::BASE_FOV_DEGREES, &game.content.weapons),
        delta,
        view.0.yaw,
        view.0.pitch,
    );
}

fn sample(
    mut input: ResMut<GameInput>,
    mut actions: ResMut<Actions>,
    client: Option<Res<Client>>,
    mut players: Query<(&Survivor, &mut Input)>,
) {
    let local = local_slot(client.as_deref());
    let Some((s, mut command)) = players.iter_mut().find(|(s, _)| Some(s.id) == local) else {
        input.clear();
        return;
    };
    command.0 = Control::sample(
        &mut input,
        &mut actions,
        &s.inventory,
        command.0.yaw,
        command.0.pitch,
    );
}
