use super::{Action, Actions};
use bevy::{
    ecs::system::SystemParam, input::gamepad::GamepadButtonStateChangedEvent, prelude::*,
    window::PrimaryWindow,
};

#[derive(Default)]
pub(super) struct PadState {
    primary: Option<Entity>,
    block_move: bool,
    block_look: bool,
}

#[derive(SystemParam)]
pub(crate) struct Gamepads<'w, 's> {
    pads: Query<'w, 's, (Entity, &'static Gamepad)>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
}

impl Gamepads<'_, '_> {
    pub(super) fn focused(&self) -> bool {
        self.windows.single().is_ok_and(|window| window.focused)
    }

    fn primary(&self) -> Option<(Entity, &Gamepad)> {
        self.pads.iter().min_by_key(|(entity, _)| entity.index())
    }

    pub(crate) fn just_pressed(&self, button: GamepadButton) -> bool {
        self.focused()
            && self
                .primary()
                .is_some_and(|(_, pad)| pad.just_pressed(button))
    }

    pub(super) fn sample(
        &self,
        actions: &mut Actions,
        events: &mut MessageReader<GamepadButtonStateChangedEvent>,
        active: bool,
    ) -> (Vec2, Vec2) {
        let primary = self.primary();
        let id = primary.map(|(entity, _)| entity);
        if actions.pad.primary != id {
            for action in Action::ALL {
                actions.pad_button(action, false);
                if actions.state(action).pad_toggle {
                    actions.clear_toggle(action);
                }
            }
            actions.pad = PadState {
                primary: id,
                block_move: true,
                block_look: true,
            };
        }
        let Some((entity, pad)) = primary else {
            events.clear();
            return default();
        };
        let left = stick(pad.left_stick());
        let right = view_stick(pad.right_stick());
        if !active {
            events.clear();
            actions.pad.block_move = left != Vec2::ZERO;
            actions.pad.block_look = right != Vec2::ZERO;
            return default();
        }
        // Ordered edges preserve taps and modifier changes inside a single frame.
        for event in events.read().filter(|event| event.entity == entity) {
            use GamepadButton::*;
            let pressed = event.state.is_pressed();
            // Select + left calls the drone (third streak in multiplayer).
            // Select + right uses the staff secondary or alternate weapon.
            // Release the action chosen on press even if Select came up first.
            let modified = |alternate| {
                actions
                    .state(if pressed {
                        Action::Scoreboard
                    } else {
                        alternate
                    })
                    .pad_held
            };
            let action = match event.button {
                South => Action::Jump,
                East => Action::Crouch,
                West => Action::Reload,
                North => Action::CycleWeapon,
                LeftTrigger2 => Action::Aim,
                RightTrigger2 => Action::Fire,
                LeftTrigger => Action::Tactical,
                RightTrigger => Action::Lethal,
                LeftThumb => Action::Sprint,
                RightThumb => Action::Melee,
                Select => Action::Scoreboard,
                DPadUp => Action::Interact,
                DPadDown => Action::Prone,
                DPadLeft if modified(Action::Drone) => Action::Drone,
                DPadRight if modified(Action::StaffSecondary) => Action::StaffSecondary,
                DPadLeft => Action::Mine,
                DPadRight => Action::Buildable,
                _ => continue,
            };
            actions.pad_button(action, pressed);
        }
        actions.pad.block_move &= left != Vec2::ZERO;
        actions.pad.block_look &= right != Vec2::ZERO;
        // The shared motor uses the strongest axis for speed. Preserve the
        // stick's radial magnitude on diagonals as well as its direction.
        let movement = if actions.pad.block_move || left == Vec2::ZERO {
            Vec2::ZERO
        } else {
            left * (left.length() / left.abs().max_element())
        };
        let look = if actions.pad.block_look {
            Vec2::ZERO
        } else {
            Vec2::new(right.x, -right.y)
        };
        (movement, look)
    }
}

impl Actions {
    fn pad_button(&mut self, action: Action, held: bool) {
        let state = &mut self.states[action as usize];
        if state.pad_held == held {
            return;
        }
        state.pad_held = held;
        let active = held
            || self.settings.bindings[&action]
                .iter()
                .any(|b| self.physical.contains(b));
        state.transition(action, active);
    }
}

fn stick(raw: Vec2) -> Vec2 {
    const DEAD_ZONE: f32 = 0.18;
    let radius = raw.length();
    if !radius.is_finite() || radius <= DEAD_ZONE {
        return Vec2::ZERO;
    }
    raw * ((radius.min(1.) - DEAD_ZONE) / ((1. - DEAD_ZONE) * radius))
}

fn view_stick(raw: Vec2) -> Vec2 {
    let radius = raw.length();
    if !radius.is_finite() || radius <= 0.2 {
        return Vec2::ZERO;
    }
    let magnitude = ((radius - 0.2) / (0.99 - 0.2)).min(1.);
    // view_input_3.graph is a gain evaluated at the post-deadzone radius.
    let mut previous = (0., 0.);
    for (x, y) in [
        (0.1242, 0.0423),
        (0.2238, 0.0885),
        (0.3210, 0.1553),
        (0.4118, 0.2419),
        (0.5116, 0.3508),
        (1., 1.),
    ] {
        let (x0, y0): (f32, f32) = previous;
        if magnitude <= x {
            let gain = y0.lerp(y, (magnitude - x0) / (x - x0));
            let mut axes = raw * (magnitude * gain / radius);
            let smaller = usize::from(axes.x.abs() > axes.y.abs());
            axes[smaller] *= 1. - (axes.x.abs() - axes.y.abs()).abs();
            return axes;
        }
        previous = (x, y);
    }
    unreachable!()
}

#[derive(Default)]
pub(crate) struct StickLook {
    pub(super) axes: Vec2,
    pub(super) seconds: f32,
    rate: Vec2,
}

impl StickLook {
    pub(super) fn delta(&mut self, zoom: crate::weapons::SightZoom, sensitivity: f32) -> Vec2 {
        let dt = std::mem::take(&mut self.seconds);
        if self.axes == Vec2::ZERO {
            self.rate = Vec2::ZERO;
            return Vec2::ZERO;
        }
        // MP 007935b0 / ZM 00791ae0 use the weapon fraction for turn
        // limits, then scale by the lens relative to the 65° reference.
        let limits = Vec2::new(260., 90.).lerp(Vec2::new(90., 55.), zoom.ads);
        let scale = zoom.vertical_tan / (0.75 * 32.5_f32.to_radians().tan());
        let target = self.axes.abs() * limits * (sensitivity * scale);
        self.rate = target.min(self.rate + Vec2::splat(1200. * sensitivity * dt));
        self.axes.signum() * self.rate * (dt * std::f32::consts::PI / 180.)
    }
}

#[cfg(test)]
pub(crate) fn button(world: &mut World, pad: Entity, button: GamepadButton, pressed: bool) {
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    world.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
        pad,
        button,
        if pressed { 1. } else { 0. },
    )));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GameState,
        input::{
            ControlSettings, GameInput, RestartGame, collect, finish_tick, menu, pause_and_restart,
        },
    };
    use bevy::input::{
        ButtonState, InputPlugin, InputSystems,
        gamepad::{
            GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent, RawGamepadEvent,
        },
        keyboard::{Key, KeyboardInput},
    };
    use std::time::Duration;

    fn setup() -> (App, Entity, Entity) {
        let mut app = App::new();
        let mut time = Time::<Real>::default();
        time.advance_by(Duration::from_secs_f32(1. / 60.));
        app.add_plugins(InputPlugin)
            .insert_resource(time)
            .insert_resource(State::new(GameState::Playing))
            .init_resource::<ControlSettings>()
            .init_resource::<Actions>()
            .init_resource::<GameInput>()
            .add_systems(PreUpdate, collect.after(InputSystems))
            .add_systems(FixedUpdate, finish_tick);
        let window = app
            .world_mut()
            .spawn((
                PrimaryWindow,
                Window {
                    focused: true,
                    ..default()
                },
            ))
            .id();
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        (app, window, pad)
    }

    fn axis(world: &mut World, pad: Entity, axis: GamepadAxis, value: f32) {
        world.write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
            pad, axis, value,
        )));
    }

    #[test]
    fn quick_taps_survive_multiple_frames_until_the_next_fixed_tick() {
        use GamepadButton::*;
        let (mut app, _, pad) = setup();
        let world = app.world_mut();
        for button_id in [
            South,
            West,
            North,
            RightThumb,
            RightTrigger2,
            LeftTrigger2,
            DPadUp,
            DPadDown,
            DPadLeft,
            DPadRight,
            RightTrigger,
            LeftTrigger,
            Select,
        ] {
            button(world, pad, button_id, true);
            button(world, pad, button_id, false);
        }
        world.run_schedule(PreUpdate);
        world.run_schedule(PreUpdate);
        let mut input = world.resource_mut::<GameInput>();
        assert_eq!(input.take_edges(), (true, true, true, true));
        assert!(input.cycle_weapon && input.fire_held && input.ads && input.prone);
        assert!(input.use_pressed && input.use_held && input.mine_held && input.buildable);
        assert!(input.scoreboard && input.grenade_held && input.tactical_held);
        world.run_schedule(FixedUpdate);
        world.run_schedule(PreUpdate);
        let input = world.resource::<GameInput>();
        assert!(!input.jump && !input.fire && !input.ads && !input.fire_held);
        assert!(!input.use_pressed && !input.use_held && !input.mine_held && !input.buildable);
        assert!(!input.scoreboard && !input.grenade_held && !input.tactical_held);
    }

    #[test]
    fn view_graph_scales_radius_then_suppresses_the_smaller_axis() {
        assert_eq!(view_stick(Vec2::X * 0.2), Vec2::ZERO);
        assert_eq!(view_stick(Vec2::NAN), Vec2::ZERO);
        for (radius, gain) in [(0.1242, 0.0423), (0.5116, 0.3508), (1., 1.)] {
            let raw = Vec2::X * (0.2 + radius * 0.79);
            assert!((view_stick(raw).x - radius * gain).abs() < 1e-6);
        }
        assert!(view_stick(Vec2::new(-0.6, 0.8)).abs_diff_eq(Vec2::new(-0.48, 0.8), 1e-5));
    }

    #[test]
    fn controller_uses_pose_for_axis_limits_and_lens_for_magnification() {
        let reference = 0.75 * 32.5_f32.to_radians().tan();
        for (ads, lens, expected) in [
            (0., 1., Vec2::new(260., 90.)),
            (0.5, 1., Vec2::new(175., 72.5)),
            (1., 0.5, Vec2::new(45., 27.5)),
        ] {
            let zoom = crate::weapons::SightZoom {
                ads,
                vertical_tan: reference * lens,
                ..crate::weapons::SightZoom::hip(55.)
            };
            for hz in [30., 60., 120.] {
                let mut pad = StickLook {
                    axes: Vec2::ONE,
                    ..default()
                };
                for tick in 1..=hz as usize {
                    pad.seconds = 1. / hz;
                    let rate = (pad.delta(zoom, 1.) * hz).map(f32::to_degrees);
                    let ramp = Vec2::splat(tick as f32 * 1200. / hz);
                    assert!(
                        rate.abs_diff_eq(expected.min(ramp), 1e-4),
                        "{ads} {hz} {tick}: {rate}"
                    );
                }
                pad.axes = -Vec2::ONE;
                pad.seconds = 1. / hz;
                assert!(
                    (pad.delta(zoom, 1.) * hz)
                        .map(f32::to_degrees)
                        .abs_diff_eq(-expected, 1e-4)
                );
                pad.axes = Vec2::ZERO;
                assert_eq!(pad.delta(zoom, 1.), Vec2::ZERO);
                assert_eq!(pad.rate, Vec2::ZERO);
            }
        }
    }

    #[test]
    fn stick_dead_zone_is_radial_and_turn_distance_uses_frame_time() {
        use GamepadAxis::*;
        let (mut app, _, pad) = setup();
        let world = app.world_mut();
        for axis_id in [LeftStickX, LeftStickY, RightStickX, RightStickY] {
            axis(world, pad, axis_id, 0.1);
        }
        world.run_schedule(PreUpdate);
        assert_eq!(world.resource::<GameInput>().movement, Vec2::ZERO);
        assert_eq!(world.resource::<GameInput>().look, Vec2::ZERO);
        axis(world, pad, LeftStickX, 0.354);
        axis(world, pad, LeftStickY, 0.472);
        axis(world, pad, RightStickX, 0.6);
        axis(world, pad, RightStickY, 0.8);
        let tuning = crate::assets::Tuning::default();
        let controls = ControlSettings::default();
        let zoom = crate::weapons::SightZoom::hip(55.);
        let mut turn = |ms, frames| {
            world
                .resource_mut::<Time<Real>>()
                .advance_by(Duration::from_millis(ms));
            let mut angles = Vec2::ZERO;
            for _ in 0..frames {
                world.run_schedule(PreUpdate);
                let mut input = world.resource_mut::<GameInput>();
                assert_eq!(input.look, Vec2::ZERO);
                let (yaw, pitch) = controls.turn(&tuning, zoom, input.take_look(), 0., 0.);
                angles += Vec2::new(yaw, pitch);
            }
            angles
        };
        // Compare steady turns after the per-axis acceleration ramp.
        turn(25, 10);
        let delta = turn(100, 1);
        assert!(delta.abs_diff_eq(turn(25, 4), 1e-4));
        assert!(delta.x < 0. && delta.y > 0.);
        let walk = tuning.physics.wish_velocity(
            world.resource::<GameInput>().movement,
            0.,
            1.,
            false,
            true,
        );
        assert!(walk.abs_diff_eq(Vec3::new(0.3, 0., -0.4), 1e-5), "{walk:?}");
    }

    #[test]
    fn pause_and_focus_changes_wait_for_release_and_centered_sticks() {
        let (mut app, window, pad) = setup();
        app.init_resource::<NextState<GameState>>()
            .init_resource::<menu::ControlMenu>()
            .add_message::<RestartGame>()
            .add_systems(Update, pause_and_restart);
        let world = app.world_mut();
        button(world, pad, GamepadButton::Start, true);
        world.run_schedule(PreUpdate);
        world.run_schedule(Update);
        assert!(matches!(
            world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Paused)
        ));
        world.insert_resource(State::new(GameState::Paused));
        world.insert_resource(NextState::<GameState>::Unchanged);
        world.get_mut::<Window>(window).unwrap().focused = false;
        button(world, pad, GamepadButton::Start, false);
        button(world, pad, GamepadButton::Start, true);
        button(world, pad, GamepadButton::RightTrigger2, true);
        axis(world, pad, GamepadAxis::LeftStickY, 1.);
        axis(world, pad, GamepadAxis::RightStickX, 1.);
        world.run_schedule(PreUpdate);
        world.run_schedule(Update);
        assert!(matches!(
            world.resource::<NextState<GameState>>(),
            NextState::Unchanged
        ));
        world.get_mut::<Window>(window).unwrap().focused = true;
        button(world, pad, GamepadButton::Start, false);
        button(world, pad, GamepadButton::Start, true);
        world.run_schedule(PreUpdate);
        world.run_schedule(Update);
        assert!(matches!(
            world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Playing)
        ));
        world.insert_resource(State::new(GameState::Playing));
        world.run_schedule(PreUpdate);
        let input = world.resource::<GameInput>();
        assert!(!input.fire && !input.fire_held);
        assert_eq!((input.movement, input.look), (Vec2::ZERO, Vec2::ZERO));
        button(world, pad, GamepadButton::RightTrigger2, false);
        axis(world, pad, GamepadAxis::LeftStickY, 0.);
        world.run_schedule(PreUpdate);
        button(world, pad, GamepadButton::RightTrigger2, true);
        axis(world, pad, GamepadAxis::LeftStickY, 1.);
        world.run_schedule(PreUpdate);
        let input = world.resource::<GameInput>();
        assert!(input.fire && input.fire_held);
        assert_eq!((input.movement, input.look), (Vec2::Y, Vec2::ZERO));
    }

    #[test]
    fn disconnect_releases_only_the_primary_controllers_inputs() {
        let (mut app, window, pad) = setup();
        let world = app.world_mut();
        let second = world.spawn(Gamepad::default()).id();
        let space = |world: &mut World, state| {
            world.write_message(KeyboardInput {
                key_code: KeyCode::Space,
                logical_key: Key::Space,
                state,
                text: None,
                repeat: false,
                window,
            });
        };
        space(world, ButtonState::Pressed);
        for id in [
            GamepadButton::South,
            GamepadButton::LeftThumb,
            GamepadButton::East,
            GamepadButton::RightTrigger2,
        ] {
            button(world, pad, id, true);
        }
        button(world, second, GamepadButton::West, true);
        axis(world, second, GamepadAxis::LeftStickY, 1.);
        axis(world, second, GamepadAxis::RightStickX, 1.);
        world.run_schedule(PreUpdate);
        let mut input = world.resource_mut::<GameInput>();
        assert!(input.jump && input.fire_held && input.sprint && input.crouch && !input.reload);
        input.take_edges();
        world.run_schedule(FixedUpdate);
        space(world, ButtonState::Released);
        world.run_schedule(PreUpdate);
        assert!(world.resource::<Actions>().state(Action::Jump).held);
        space(world, ButtonState::Pressed);
        world.run_schedule(PreUpdate);
        assert!(!world.resource::<GameInput>().jump);
        world.write_message(GamepadConnectionEvent::new(
            pad,
            GamepadConnection::Disconnected,
        ));
        world.run_schedule(PreUpdate);
        let input = world.resource::<GameInput>();
        assert!(!input.fire_held && !input.sprint && !input.crouch && !input.reload);
        assert_eq!((input.movement, input.look), (Vec2::ZERO, Vec2::ZERO));
        assert!(world.resource::<Actions>().state(Action::Jump).held);
        space(world, ButtonState::Released);
        button(world, second, GamepadButton::West, false);
        button(world, second, GamepadButton::West, true);
        axis(world, second, GamepadAxis::LeftStickY, 0.);
        axis(world, second, GamepadAxis::RightStickX, 0.);
        world.run_schedule(PreUpdate);
        assert!(world.resource::<Actions>().state(Action::Jump).released);
        assert!(world.resource::<GameInput>().reload);
        axis(world, second, GamepadAxis::LeftStickY, 1.);
        axis(world, second, GamepadAxis::RightStickX, 1.);
        world.run_schedule(PreUpdate);
        let input = world.resource::<GameInput>();
        assert_eq!(input.movement, Vec2::Y);
        assert!(input.stick_look.axes.x > 0.);
    }

    #[test]
    fn dpad_keeps_the_action_chosen_on_press_even_after_select_is_released() {
        use GamepadButton::*;
        let (mut app, _, pad) = setup();
        let world = app.world_mut();
        for (direction, ordinary, modified) in [
            (DPadLeft, Action::Mine, Action::Drone),
            (DPadRight, Action::Buildable, Action::StaffSecondary),
        ] {
            button(world, pad, Select, true);
            button(world, pad, direction, true);
            button(world, pad, Select, false);
            world.run_schedule(PreUpdate);
            let actions = world.resource::<Actions>();
            assert!(actions.state(modified).pressed && actions.state(modified).held);
            assert!(!actions.state(ordinary).pressed && !actions.state(ordinary).held);
            let input = world.resource::<GameInput>();
            assert_eq!(input.drone, direction == DPadLeft);
            assert_eq!(input.staff_secondary, direction == DPadRight);
            assert!(!input.mine_held && !input.buildable);
            world.run_schedule(FixedUpdate);
            button(world, pad, direction, false);
            world.run_schedule(PreUpdate);
            let actions = world.resource::<Actions>();
            assert!(actions.state(modified).released && !actions.state(modified).held);
            assert!(!actions.state(ordinary).released);
            world.run_schedule(FixedUpdate);
        }
        // A modifier held over from menu navigation has not been accepted.
        world.insert_resource(State::new(GameState::Paused));
        button(world, pad, Select, true);
        world.run_schedule(PreUpdate);
        world.insert_resource(State::new(GameState::Playing));
        button(world, pad, DPadLeft, true);
        world.run_schedule(PreUpdate);
        let input = world.resource::<GameInput>();
        assert!(input.mine_held && !input.drone && !input.scoreboard);
    }
}
