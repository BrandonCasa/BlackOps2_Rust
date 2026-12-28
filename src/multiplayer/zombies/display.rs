use super::{Input, Survival, Survivor, Walker};
use crate::{
    assets::GameDefinition,
    input::{self, Action, Actions, ControlSettings, GameInput, settings},
    life::{LifeState, Vitality},
    multiplayer::{Launch, combat::Control, network::Client},
    rendering::{self, GameCamera},
};
use bevy::{
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

mod actors;
mod doors;
mod first_person;
mod hud;
mod sounds;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct LocalInput;

pub(super) fn install(app: &mut App) {
    let (controls, store) = settings::SettingsStore::load(settings::local_path());
    if let Some(error) = &store.error {
        warn!("{error}");
    }
    if !app.world().contains_resource::<ControlSettings>() {
        app.insert_resource(controls);
    }
    app.insert_resource(store)
        .init_resource::<Actions>()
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
    survival: Res<Survival>,
    client: Option<Res<Client>>,
    mut launch: MessageWriter<Launch>,
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
) {
    let Ok((window, mut cursor)) = windows.single_mut() else {
        return;
    };
    let finished = survival.over || client.as_deref().and_then(Client::error).is_some();
    let leave = window.focused
        && (keys.just_pressed(KeyCode::Escape) || (finished && keys.just_pressed(KeyCode::Enter)));
    let grab = !finished && !leave && window.visible && window.focused;
    let mode = if grab {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    if cursor.visible == grab || cursor.grab_mode != mode {
        cursor.visible = !grab;
        cursor.grab_mode = mode;
    }
    if leave {
        launch.write(Launch::Menu);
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
    let hip = game.tuning.mouse_sensitivity * settings.sensitivity;
    let aimed = game.tuning.ads_mouse_sensitivity * settings.ads_sensitivity;
    let sensitivity = hip.lerp(aimed, s.inventory.ads);
    let sign = if settings.invert_mouse_y { -1. } else { 1. };
    let limit = 85_f32.to_radians();
    view.0.yaw -= delta.x * sensitivity;
    view.0.pitch = (view.0.pitch - delta.y * sign * sensitivity).clamp(-limit, limit);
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
    if input.prone || input.jump || actions.state(Action::Sprint).pressed {
        actions.clear_toggle(Action::Crouch);
        input.crouch = false;
    }
    let mut next = Control::from_input(&mut input, command.0.yaw, command.0.pitch);
    next.slot = next.slot.filter(|&slot| slot < 2);
    if s.inventory
        .active()
        .is_some_and(|gun| gun.left_magazine.is_some())
    {
        let aim = actions.state(Action::Aim);
        next.ads = aim.held || aim.pressed;
    }
    command.0 = next;
}
