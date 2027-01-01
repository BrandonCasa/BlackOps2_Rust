use crate::GameState;
use bevy::{
    input::{
        InputSystems,
        gamepad::GamepadButtonStateChangedEvent,
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseMotion, MouseWheel},
    },
    prelude::*,
    window::{CursorGrabMode, CursorOptions, MonitorSelection, PrimaryWindow, WindowMode},
};
use std::collections::HashSet;
mod bindings;
pub(crate) mod gamepad;
mod preferences;
pub(crate) use bindings::{DlssMode, GraphicsSettings};
pub(crate) use preferences::{Setting, SettingsMenu};
pub(crate) mod menu;
pub mod settings;
pub use bindings::{Action, Binding, ControlSettings, PressMode};

#[derive(Clone, Copy, Default, Debug)]
pub struct ActionState {
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
    toggled: bool,
    pad_held: bool,
    pad_toggle: bool,
}
impl ActionState {
    fn transition(&mut self, action: Action, held: bool) {
        if held != self.held {
            if held {
                self.pressed = true;
                self.toggled = action == Action::Sprint || !self.toggled;
                self.pad_toggle = self.pad_held && self.toggled;
            } else {
                self.released = true;
            }
            self.held = held;
        }
    }
}

#[derive(Resource, Default)]
pub struct Actions {
    states: [ActionState; Action::ALL.len()],
    physical: HashSet<Binding>,
    suppressed: HashSet<Binding>,
    settings: ControlSettings,
    pad: gamepad::PadState,
}
impl Actions {
    pub(crate) fn clear_press(&mut self, action: Action) {
        self.states[action as usize].pressed = false;
    }
    pub(crate) fn clear_toggle(&mut self, action: Action) {
        let state = &mut self.states[action as usize];
        state.toggled = false;
        state.pad_toggle = false;
    }
    pub fn state(&self, action: Action) -> ActionState {
        self.states[action as usize]
    }
    fn active(&self, action: Action) -> bool {
        let state = self.state(action);
        if self.settings.mode(action) == PressMode::Toggle {
            state.toggled
        } else {
            state.held || state.pressed
        }
    }
    fn event(&mut self, binding: Binding, pressed: bool) {
        if pressed && self.suppressed.contains(&binding) {
            return;
        }
        if pressed {
            self.physical.insert(binding);
        } else {
            self.physical.remove(&binding);
            self.suppressed.remove(&binding);
        }
        // Several bindings can drive one action and Reload and Restart can share a key.
        for (&action, bindings) in &self.settings.bindings {
            if bindings.contains(&binding) {
                let state = &mut self.states[action as usize];
                if pressed {
                    state.pad_toggle = false;
                }
                let held = pressed
                    || state.pad_held
                    || bindings.iter().any(|key| self.physical.contains(key));
                state.transition(action, held);
            }
        }
    }
    fn reset(
        &mut self,
        keys: &ButtonInput<KeyCode>,
        mouse: &ButtonInput<MouseButton>,
        preserve_posture: bool,
    ) {
        let posture = [Action::Aim, Action::Crouch].map(|a| self.state(a));
        self.states.fill(ActionState::default());
        if preserve_posture {
            for (action, previous) in [Action::Aim, Action::Crouch].into_iter().zip(posture) {
                let state = &mut self.states[action as usize];
                state.toggled = previous.toggled;
                state.pad_toggle = previous.pad_toggle;
            }
        }
        self.physical.clear();
        self.suppressed = keys
            .get_pressed()
            .map(|key| Binding::Key(*key))
            .chain(mouse.get_pressed().map(|b| Binding::Mouse(*b)))
            .collect();
    }
}

#[derive(Resource, Default)]
pub struct GameInput {
    pub movement: Vec2,
    pub sprint: bool,
    pub crouch: bool,
    pub prone: bool,
    pub jump: bool,
    pub fire: bool,
    pub fire_held: bool,
    pub ads: bool,
    pub cycle_weapon: bool,
    pub weapon_slot: Option<usize>,
    pub melee: bool,
    pub reload: bool,
    pub use_pressed: bool,
    pub use_held: bool,
    pub scoreboard: bool,
    pub grenade_held: bool,
    pub mine_held: bool,
    pub tactical_held: bool,
    pub buildable: bool,
    pub drone: bool,
    pub staff_secondary: bool,
    pub look: Vec2,
    stick_look: gamepad::StickLook,
}

impl GameInput {
    pub(crate) fn take_look(&mut self) -> (Vec2, &mut gamepad::StickLook) {
        (std::mem::take(&mut self.look), &mut self.stick_look)
    }

    pub(crate) fn continuing_use(&self) -> bool {
        self.use_held && !self.use_pressed
    }

    pub fn take_edges(&mut self) -> (bool, bool, bool, bool) {
        let result = (self.jump, self.fire, self.melee, self.reload);
        self.jump = false;
        self.fire = false;
        self.melee = false;
        self.reload = false;
        result
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

pub(crate) fn reset(world: &mut World) {
    world.resource_scope(|world, mut actions: Mut<Actions>| {
        actions.settings = world.resource::<ControlSettings>().clone();
        actions.pad = default();
        actions.reset(
            world.resource::<ButtonInput<KeyCode>>(),
            world.resource::<ButtonInput<MouseButton>>(),
            false,
        );
    });
    world.resource_mut::<GameInput>().clear();
    world.resource_mut::<ButtonInput<KeyCode>>().clear();
    world.resource_mut::<ButtonInput<MouseButton>>().clear();
    world.resource_mut::<Messages<KeyboardInput>>().clear();
    world.resource_mut::<Messages<MouseButtonInput>>().clear();
    if let Some(mut events) = world.get_resource_mut::<Messages<GamepadButtonStateChangedEvent>>() {
        events.clear();
    }
    world.resource_mut::<Messages<MouseMotion>>().clear();
    world.resource_mut::<Messages<MouseWheel>>().clear();
    menu::reset(world);
}

pub struct GameInputPlugin;
#[derive(Message)]
pub struct RestartGame;
impl Plugin for GameInputPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (reset, crate::session::clear::<RestartGame>),
        );
        settings::install(app, settings::local_path());
        app.init_resource::<Actions>()
            .init_resource::<GameInput>()
            .add_message::<RestartGame>()
            .add_systems(
                PreUpdate,
                toggle_fullscreen.after(InputSystems).before(collect),
            )
            .add_systems(PreUpdate, collect.after(InputSystems))
            .add_systems(Update, pause_and_restart)
            .add_systems(
                FixedUpdate,
                finish_tick
                    .after(crate::gameplay::GameStep::Rounds)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Last, settings::save);
        menu::install(app);
    }
}

fn toggle_fullscreen(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if !keys.just_pressed(KeyCode::Enter)
        || !(keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight))
    {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    if !window.focused {
        return;
    }
    window.mode = match window.mode {
        WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
        _ => WindowMode::Windowed,
    };
    keys.clear_just_pressed(KeyCode::Enter);
}

pub(crate) fn collect(
    keys: Res<ButtonInput<KeyCode>>,
    mut key_events: MessageReader<KeyboardInput>,
    mut mouse_events: MessageReader<MouseButtonInput>,
    mut motion: MessageReader<MouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    mouse: Res<ButtonInput<MouseButton>>,
    pads: gamepad::Gamepads,
    mut pad_events: MessageReader<GamepadButtonStateChangedEvent>,
    time: Option<Res<Time<Real>>>,
    mut inventories: Query<&mut crate::weapons::WeaponInventory, With<crate::player::Player>>,
    state: Res<State<GameState>>,
    settings: Res<ControlSettings>,
    mut actions: ResMut<Actions>,
    mut input: ResMut<GameInput>,
    #[cfg(feature = "dev-tools")] validator: Option<Res<crate::validation::Controller>>,
) {
    #[cfg(feature = "dev-tools")]
    if validator
        .as_ref()
        .is_some_and(|controller| controller.owns_input())
    {
        key_events.clear();
        mouse_events.clear();
        pad_events.clear();
        motion.clear();
        wheel.clear();
        return;
    }
    let active = **state == GameState::Playing && pads.focused();
    let mappings_changed = (settings.is_changed() || actions.is_added())
        && (settings.bindings != actions.settings.bindings
            || settings.aim_mode != actions.settings.aim_mode
            || settings.crouch_mode != actions.settings.crouch_mode
            || settings.sprint_mode != actions.settings.sprint_mode);
    if mappings_changed {
        actions.settings = settings.clone();
    }
    let (movement, look) = pads.sample(&mut actions, &mut pad_events, active && !mappings_changed);
    if !active || mappings_changed {
        // Losing input is not a trigger release. A stored charge would fire
        // as soon as the next weapon tick saw the cleared controls.
        if let Ok(mut inventory) = inventories.single_mut()
            && inventory.charge_level > 0
        {
            inventory.cancel_charge();
        }
        input.clear();
        actions.reset(
            &keys,
            &mouse,
            !mappings_changed && matches!(**state, GameState::Playing | GameState::Paused),
        );
        key_events.clear();
        mouse_events.clear();
        motion.clear();
        wheel.clear();
        return;
    }
    for event in key_events.read().filter(|e| !e.repeat) {
        if event.key_code == KeyCode::Enter
            && (keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight))
        {
            continue;
        }
        actions.event(Binding::Key(event.key_code), event.state.is_pressed());
    }
    for event in mouse_events.read() {
        actions.event(Binding::Mouse(event.button), event.state.is_pressed());
    }
    for event in wheel.read().filter(|e| e.y != 0.) {
        let binding = if event.y > 0. {
            Binding::WheelUp
        } else {
            Binding::WheelDown
        };
        actions.event(binding, true);
        actions.event(binding, false);
    }
    let stale = actions
        .physical
        .iter()
        .copied()
        .filter(|b| !b.held(&keys, &mouse))
        .collect::<Vec<_>>();
    for binding in stale {
        actions.event(binding, false);
    }
    actions.suppressed.retain(|b| b.held(&keys, &mouse));
    let dual = inventories
        .single()
        .is_ok_and(crate::weapons::WeaponInventory::dual_wielding);
    write_actions(&mut actions, &mut input, dual);
    input.movement = (input.movement + movement).clamp(Vec2::NEG_ONE, Vec2::ONE);
    input.stick_look.axes = look;
    input.stick_look.seconds = time.map_or(0., |time| time.delta_secs());
    for event in motion.read() {
        input.look += event.delta;
    }
}

fn write_actions(actions: &mut Actions, input: &mut GameInput, dual: bool) {
    use Action::*;
    if dual {
        actions.clear_toggle(Aim);
    }
    input.movement = Vec2::new(
        (actions.state(Right).held as i8 - actions.state(Left).held as i8) as f32,
        (actions.state(Forward).held as i8 - actions.state(Backward).held as i8) as f32,
    );
    input.sprint = actions.active(Sprint);
    input.crouch = actions.active(Crouch);
    input.fire_held = actions.active(Fire);
    input.ads = !dual && actions.active(Aim);
    input.use_pressed |= actions.state(Interact).pressed;
    input.use_held = actions.active(Interact);
    input.scoreboard = actions.active(Scoreboard);
    input.grenade_held = actions.active(Lethal);
    input.mine_held = actions.active(Mine);
    input.tactical_held = actions.active(Tactical);
    input.buildable |= actions.state(Buildable).pressed;
    input.drone |= actions.state(Drone).pressed;
    input.staff_secondary |= actions.state(StaffSecondary).pressed;
    input.jump |= actions.state(Jump).pressed;
    input.prone |= actions.state(Prone).pressed;
    input.fire |= actions.state(Fire).pressed;
    input.reload |= actions.state(Reload).pressed;
    input.melee |= actions.state(Melee).pressed;
    input.cycle_weapon |= actions.state(CycleWeapon).pressed;
    for (slot, action) in [WeaponOne, WeaponTwo, WeaponThree].into_iter().enumerate() {
        if actions.state(action).pressed {
            input.weapon_slot = Some(slot);
        }
    }
}

#[cfg(any(test, feature = "dev-tools"))]
pub(crate) fn scripted_tick(world: &mut World, held: &[Action], look: Vec2) {
    let dual = world
        .query_filtered::<&crate::weapons::WeaponInventory, With<crate::player::Player>>()
        .single(world)
        .is_ok_and(crate::weapons::WeaponInventory::dual_wielding);
    world.resource_scope(|world, mut actions: Mut<Actions>| {
        for action in Action::ALL {
            actions.states[action as usize].transition(action, held.contains(&action));
        }
        let mut input = world.resource_mut::<GameInput>();
        write_actions(&mut actions, &mut input, dual);
        input.look = look;
    });
}

#[cfg(feature = "dev-tools")]
#[derive(Clone)]
pub(crate) struct SuspendedActions([ActionState; Action::ALL.len()]);

#[cfg(feature = "dev-tools")]
pub(crate) fn suspend_script(world: &mut World) -> SuspendedActions {
    let mut saved = world.resource::<Actions>().states;
    for state in &mut saved {
        state.pressed = false;
        state.released = false;
    }
    reset(world);
    world.insert_resource(crate::player::TickActions::default());
    SuspendedActions(saved)
}

#[cfg(feature = "dev-tools")]
pub(crate) fn resume_script(world: &mut World, saved: SuspendedActions) {
    world.resource_mut::<Actions>().states = saved.0;
}

pub(crate) fn finish_tick(mut actions: ResMut<Actions>, mut input: ResMut<GameInput>) {
    input.use_pressed = false;
    input.buildable = false;
    input.drone = false;
    input.staff_secondary = false;
    let input = &mut *input;
    for (action, held) in [
        (Action::Fire, &mut input.fire_held),
        (Action::Interact, &mut input.use_held),
        (Action::Scoreboard, &mut input.scoreboard),
        (Action::Lethal, &mut input.grenade_held),
        (Action::Tactical, &mut input.tactical_held),
        (Action::Mine, &mut input.mine_held),
    ] {
        let state = actions.state(action);
        if state.pressed && !state.held {
            *held = false;
        }
    }
    for (action, held) in [
        (Action::Aim, &mut input.ads),
        (Action::Sprint, &mut input.sprint),
        (Action::Crouch, &mut input.crouch),
    ] {
        let state = actions.state(action);
        if actions.settings.mode(action) == PressMode::Hold && state.pressed && !state.held {
            *held = false;
        }
    }
    for state in &mut actions.states {
        state.pressed = false;
        state.released = false;
    }
}

#[cfg(all(test, not(feature = "renzora")))]
#[test]
fn a_left_trigger_tap_never_toggles_aim_on_the_next_weapon() {
    use crate::{multiplayer::combat::Control, test_support::weapon, weapons::WeaponInventory};
    let mut actions = Actions::default();
    actions.settings.aim_mode = PressMode::Toggle;
    let mut input = GameInput::default();
    let dual = WeaponInventory::temporary(weapon("weapon.fivesevendw_zm"), 2);
    let button = Binding::Mouse(MouseButton::Right);
    actions.event(button, true);
    actions.event(button, false);
    // A multiplayer world can have several inventories in the input query.
    write_actions(&mut actions, &mut input, false);
    assert!(Control::sample(&mut input, &mut actions, &dual, 0., 0.).ads);
    assert!(!actions.active(Action::Aim));
    assert!(!input.ads);
}

pub(crate) fn pause_and_restart(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    pads: gamepad::Gamepads,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    mut cursors: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    settings: Res<ControlSettings>,
    menu: Res<menu::ControlMenu>,
    cheats: Option<Res<crate::cheats::Cheats>>,
    mut restart: MessageReader<RestartGame>,
    #[cfg(feature = "dev-tools")] mut validator: Option<ResMut<crate::validation::Controller>>,
) {
    #[cfg(feature = "dev-tools")]
    if let Some(ref mut validator) = validator
        && validator.owns_input()
    {
        if keys.just_pressed(KeyCode::Escape) {
            validator.request_pause_toggle();
        }
        if keys.just_pressed(KeyCode::F12) {
            validator.request_abort();
        }
        // Only the controller can resume a failed validation run.
        return;
    }
    let requested = restart.read().count() > 0;
    if !cheats.as_ref().is_some_and(|c| c.menu_open)
        && menu.capturing.is_none()
        && !menu.handled_input
        && (keys.just_pressed(KeyCode::Escape)
            || pads.just_pressed(GamepadButton::Start)
            || settings.just_pressed(Action::Pause, &keys, &mouse))
    {
        match **state {
            GameState::Playing => next.set(GameState::Paused),
            GameState::Paused => next.set(GameState::Playing),
            _ => {}
        }
    }
    if **state == GameState::Playing && cursors.iter().any(|(w, _)| !w.focused) {
        next.set(GameState::Paused);
    }
    if **state == GameState::GameOver
        && (settings.just_pressed(Action::Restart, &keys, &mouse) || requested)
    {
        next.set(GameState::StartingSession);
    }
    for (window, cursor) in &mut cursors {
        let playing =
            **state == GameState::Playing && !cheats.as_ref().is_some_and(|c| c.menu_open);
        update_cursor(window, cursor, playing);
    }
}

pub(crate) fn update_cursor(window: &Window, mut cursor: Mut<CursorOptions>, playing: bool) {
    let grab = playing && window.visible && window.focused;
    let mode = if grab {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    if cursor.visible == grab || cursor.grab_mode != mode {
        cursor.visible = !grab;
        cursor.grab_mode = mode;
    }
}

#[test]
fn resetting_physical_input_cancels_staff_charge_without_discharging_it() {
    use crate::weapons::{WeaponEmission, WeaponIntent, WeaponInventory};
    let weapons = crate::test_support::weapons();
    let staff = crate::test_support::weapon("weapon.staff_water_upgraded_zm");
    let mut charged = WeaponInventory::default();
    charged.grant(staff).unwrap();
    charged.tick(
        0.5,
        WeaponIntent {
            held: true,
            ..default()
        },
        weapons,
    );
    assert_eq!(charged.charge_level, 2);
    for (focused, state, unbind) in [
        (false, GameState::Playing, false),
        (true, GameState::Paused, false),
        (true, GameState::Playing, true),
        (true, GameState::Playing, false),
    ] {
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .insert_resource(State::new(state))
            .init_resource::<Actions>()
            .init_resource::<ControlSettings>()
            .init_resource::<GameInput>()
            .add_systems(PreUpdate, collect.after(InputSystems));
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused,
                ..default()
            },
        ));
        let player = world
            .spawn((
                crate::test_support::standing_player(1.8, 1.6),
                charged.clone(),
            ))
            .id();
        if unbind {
            world
                .resource_mut::<ControlSettings>()
                .rebind(Action::Fire, None)
                .unwrap();
        }
        world.run_schedule(PreUpdate);
        let mut inventory = world.get_mut::<WeaponInventory>(player).unwrap();
        let released = inventory.tick(1. / 60., default(), weapons);
        if focused && state == GameState::Playing && !unbind {
            assert!(matches!(released.as_slice(), [WeaponEmission::Shot(_)]));
        } else {
            assert!(released.is_empty());
            assert_eq!(inventory.active().unwrap().magazine, staff.magazine);
        }
        assert_eq!(inventory.charge_level, 0);
    }
}

#[test]
fn only_the_game_window_controls_pause_and_cursor_lock() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ControlSettings>()
        .init_resource::<menu::ControlMenu>()
        .init_resource::<NextState<GameState>>()
        .insert_resource(State::new(GameState::Playing))
        .add_message::<RestartGame>()
        .add_systems(Update, pause_and_restart);
    let game = app
        .world_mut()
        .spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ))
        .id();
    let other = app
        .world_mut()
        .spawn(Window {
            focused: false,
            ..default()
        })
        .id();
    app.update();
    assert!(matches!(
        app.world().resource::<NextState<GameState>>(),
        NextState::Unchanged
    ));
    assert!(!app.world().get::<CursorOptions>(game).unwrap().visible);

    app.world_mut().get_mut::<Window>(other).unwrap().focused = true;
    app.world_mut().get_mut::<Window>(game).unwrap().focused = false;
    app.update();
    assert!(matches!(
        app.world().resource::<NextState<GameState>>(),
        NextState::Pending(GameState::Paused)
    ));
    assert!(app.world().get::<CursorOptions>(other).unwrap().visible);
}

#[test]
fn a_use_tap_between_ticks_is_buffered_for_exactly_one_tick() {
    use bevy::ecs::system::RunSystemOnce;

    let mut actions = Actions::default();
    let mut input = GameInput::default();
    let key = *actions.settings.bindings[&Action::Interact]
        .iter()
        .next()
        .unwrap();
    actions.event(key, true);
    actions.event(key, false);
    write_actions(&mut actions, &mut input, false);
    assert!(input.use_pressed && input.use_held);
    assert!(!input.continuing_use());

    let mut world = World::new();
    world.insert_resource(actions);
    world.insert_resource(input);
    world.run_system_once(finish_tick).unwrap();
    let input = world.resource::<GameInput>();
    assert!(!input.use_pressed && !input.use_held);
}

#[test]
fn shared_bindings_and_multiple_keys_keep_independent_edges() {
    let mut actions = Actions::default();
    for (i, action) in Action::ALL.into_iter().enumerate() {
        assert_eq!(action as usize, i);
        assert!(!actions.settings.bindings[&action].is_empty());
    }
    let reload = Binding::Key(KeyCode::KeyR);
    actions.event(reload, true);
    for action in [Action::Reload, Action::Restart] {
        assert!(actions.state(action).pressed);
    }
    let cycle = Binding::Key(KeyCode::KeyQ);
    actions.event(cycle, true);
    actions.clear_press(Action::CycleWeapon);
    actions.event(Binding::WheelDown, true);
    actions.event(Binding::WheelDown, false);
    let state = actions.state(Action::CycleWeapon);
    assert!(state.held && !state.pressed && !state.released);
    actions.event(cycle, false);
    assert!(actions.state(Action::CycleWeapon).released);
    assert!(actions.state(Action::Reload).held);
}
