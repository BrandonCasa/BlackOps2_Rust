use super::{Battle, CombatSet, LocalPlayer};
use crate::{
    GameState,
    input::{self, Action, Actions, ControlSettings, GameInput, PressMode, settings},
    movement::Mobility,
    multiplayer::menu::InputBlocked,
    player::Player,
    weapons::{WeaponIntent, WeaponInventory},
};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Control {
    pub movement: [f32; 2],
    pub yaw: f32,
    pub pitch: f32,
    pub sprint: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sprint_pressed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sprint_toggle: bool,
    pub crouch: bool,
    pub prone: bool,
    pub jump: bool,
    pub fire: bool,
    pub ads: bool,
    pub cycle: bool,
    pub alternate: bool,
    pub slot: Option<usize>,
    pub melee: bool,
    pub reload: bool,
    pub interact: bool,
    pub lethal: bool,
    pub tactical: bool,
    pub streak: Option<usize>,
}

impl Control {
    pub fn from_input(input: &mut GameInput, yaw: f32, pitch: f32) -> Self {
        let (jump, fire, melee, reload) = input.take_edges();
        Self {
            movement: input.movement.to_array(),
            yaw,
            pitch,
            sprint: input.sprint,
            sprint_pressed: false,
            sprint_toggle: false,
            crouch: input.crouch,
            prone: std::mem::take(&mut input.prone),
            jump,
            fire: fire || input.fire_held,
            ads: input.ads,
            cycle: std::mem::take(&mut input.cycle_weapon),
            alternate: std::mem::take(&mut input.staff_secondary),
            slot: input.weapon_slot.take(),
            melee,
            reload,
            interact: input.use_held,
            lethal: input.grenade_held,
            tactical: input.tactical_held,
            streak: None,
        }
    }

    pub(crate) fn sample(
        input: &mut GameInput,
        actions: &mut Actions,
        inventory: &WeaponInventory,
        yaw: f32,
        pitch: f32,
    ) -> Self {
        if input.prone || input.jump || actions.state(Action::Sprint).pressed {
            actions.clear_toggle(Action::Crouch);
            input.crouch = false;
        }
        let mut command = Self::from_input(input, yaw, pitch);
        // Movement uses the held state for sprint and the edge for takeoff.
        command.jump |= actions.state(Action::Jump).held;
        command.slot = command.slot.filter(|&slot| slot < 2);
        if inventory.dual_wielding() {
            // The network's aim button is the left trigger while dual wielding.
            // Don't carry an aim toggle over to the next gun.
            actions.clear_toggle(Action::Aim);
            input.ads = false;
            let aim = actions.state(Action::Aim);
            command.ads = aim.held || aim.pressed;
        }
        command
    }

    pub(crate) fn weapon_intent(
        self,
        previous: Self,
        dual: bool,
        sprint: bool,
        suspended: bool,
    ) -> WeaponIntent {
        WeaponIntent {
            suspended,
            sprint,
            pressed: self.fire && !previous.fire,
            held: self.fire,
            secondary_pressed: dual && self.ads && !previous.ads,
            secondary_held: dual && self.ads,
            reload: self.reload && !previous.reload,
            melee: self.melee && !previous.melee,
            cycle: self.cycle && !previous.cycle,
            slot: self.slot.filter(|_| self.slot != previous.slot),
            ads: self.ads && !dual && !sprint,
        }
    }

    pub(crate) fn looking(yaw: f32, pitch: f32) -> Self {
        Self {
            yaw,
            pitch,
            ..default()
        }
    }

    pub(super) fn wants_sprint(self, running: bool) -> bool {
        self.sprint || (self.sprint_toggle && running)
    }

    pub(crate) fn normalized(mut self) -> Option<Self> {
        if !self.yaw.is_finite()
            || !self.pitch.is_finite()
            || !self.movement.into_iter().all(f32::is_finite)
            || self.slot.is_some_and(|slot| slot > 1)
            || self.streak.is_some_and(|slot| slot > 2)
        {
            return None;
        }
        let limit = 85_f32.to_radians();
        self.pitch = self.pitch.clamp(-limit, limit);
        self.yaw = (self.yaw + PI).rem_euclid(TAU) - PI;
        self.movement = self.movement.map(|axis| axis.clamp(-1., 1.));
        self.sprint_pressed &= self.sprint;
        Some(self)
    }
}

#[derive(Component, Default)]
pub(super) struct CommandsForTick {
    pub current: Control,
    pub previous: Control,
}

#[cfg(feature = "dev-tools")]
#[derive(Component)]
pub struct ScriptedControl(pub Control);

// A scripted pawn keeps its simulated aim between fixed ticks. The input
// collector must still drain desktop motion while BRP holds a frame.
#[cfg(feature = "dev-tools")]
type DevicePawn = (With<LocalPlayer>, Without<ScriptedControl>);
#[cfg(not(feature = "dev-tools"))]
type DevicePawn = With<LocalPlayer>;

pub(super) fn install(app: &mut App, headless: bool) {
    if !headless {
        settings::install(app, settings::local_path());
        app.insert_resource(State::new(GameState::Playing))
            .init_resource::<Actions>()
            .init_resource::<GameInput>()
            .add_systems(
                PreUpdate,
                (mirror_pause, input::collect, look)
                    .chain()
                    .in_set(CombatSet::Input)
                    .after(bevy::input::InputSystems),
            )
            .add_systems(FixedUpdate, sample_local.in_set(CombatSet::Input))
            .add_systems(
                FixedUpdate,
                input::finish_tick
                    .after(CombatSet::Input)
                    .before(CombatSet::Simulation),
            );
    }
    #[cfg(feature = "dev-tools")]
    app.add_systems(
        FixedUpdate,
        apply_script
            .after(CombatSet::Input)
            .before(CombatSet::Simulation),
    );
    app.add_systems(FixedUpdate, remember.after(CombatSet::Replication));
}

// Keep simulating the match when a controller opens the menu. The shared
// input collector suppresses held buttons until release in the paused state.
fn mirror_pause(
    blocked: Option<Res<InputBlocked>>,
    mut state: ResMut<State<GameState>>,
    mut was_blocked: Local<bool>,
) {
    let open = blocked.is_some_and(|menu| menu.0);
    // Closing a class menu can precede input::collect in this same PreUpdate.
    // Let collect consume the selection click and suppress it until release.
    let next = if open || *was_blocked {
        GameState::Paused
    } else {
        GameState::Playing
    };
    *was_blocked = open;
    if **state != next {
        *state = State::new(next);
    }
}

fn look(
    mut input: ResMut<GameInput>,
    settings: Res<ControlSettings>,
    battle: Res<Battle>,
    blocked: Option<Res<InputBlocked>>,
    config: Res<crate::multiplayer::MatchConfig>,
    camera: Query<&Projection, With<super::CombatCamera>>,
    mut player: Query<
        (
            &mut Player,
            &WeaponInventory,
            &Mobility,
            Option<&super::Soldier>,
        ),
        DevicePawn,
    >,
) {
    let delta = input.take_look();
    if blocked.is_some_and(|menu| menu.0) {
        input.clear();
        return;
    }
    let Ok((mut player, inventory, mobility, soldier)) = player.single_mut() else {
        return;
    };
    let zoom = match (soldier, camera.single()) {
        (Some(soldier), Ok(Projection::Perspective(lens))) if soldier.status.remote.is_none() => {
            let hip = super::presentation::vertical_fov(config.fov, lens.aspect_ratio);
            inventory.look_zoom(hip.to_degrees(), &soldier.weapons)
        }
        _ => crate::weapons::SightZoom::hip(crate::rendering::BASE_FOV_DEGREES),
    };
    (player.yaw, player.pitch) =
        settings.turn(&battle.tuning, zoom, delta, player.yaw, player.pitch);
    player.yaw = mobility.view_yaw(player.yaw);
}

fn sample_local(
    mut input: ResMut<GameInput>,
    mut actions: ResMut<Actions>,
    settings: Res<ControlSettings>,
    blocked: Option<Res<InputBlocked>>,
    mut pawn: Query<(&Player, &WeaponInventory, &mut CommandsForTick), DevicePawn>,
) {
    let Ok((player, inventory, mut commands)) = pawn.single_mut() else {
        input.clear();
        return;
    };
    if blocked.is_some_and(|menu| menu.0) {
        commands.current = Control::looking(player.yaw, player.pitch);
        input.clear();
        return;
    }
    commands.current = Control::sample(
        &mut input,
        &mut actions,
        inventory,
        player.yaw,
        player.pitch,
    );
    // A guest can tap and release before the next snapshot. Send the button
    // and let the motor that knows whether the sprint started sustain it.
    let sprint = actions.state(Action::Sprint);
    commands.current.sprint_pressed = sprint.pressed;
    if settings.sprint_mode == PressMode::Toggle {
        commands.current.sprint_toggle = input.sprint;
        commands.current.sprint = sprint.held || sprint.pressed;
    }
    commands.current.streak = [Action::Mine, Action::Buildable, Action::Drone]
        .into_iter()
        .position(|action| actions.state(action).pressed);
}

#[cfg(feature = "dev-tools")]
fn apply_script(
    mut players: Query<(
        &ScriptedControl,
        &mut CommandsForTick,
        &mut Player,
        &Mobility,
        Has<LocalPlayer>,
    )>,
) {
    for (script, mut input, mut player, mobility, local) in &mut players {
        if let Some(control) = script.0.normalized() {
            // Graphical clients keep their own look angles between server snapshots.
            if local {
                (player.yaw, player.pitch) = (mobility.view_yaw(control.yaw), control.pitch);
            }
            input.current = control;
        }
    }
}

fn remember(battle: Res<Battle>, mut players: Query<(&mut CommandsForTick, Has<LocalPlayer>)>) {
    for (mut commands, local) in &mut players {
        commands.previous = commands.current;
        if battle.headless && local {
            commands.current = Control::looking(commands.previous.yaw, commands.previous.pitch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_mouse_obeys_the_mantle_cap_between_ticks_without_storing_excess_turn() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let battle = Battle {
            tuning: default(),
            headless: false,
            tick: 0,
        };
        let settings = ControlSettings::default();
        let scale = settings.mouse_scale(&battle.tuning, crate::weapons::SightZoom::hip(55.));
        let mut mobility = Mobility::default();
        mobility.mantle = serde_json::from_str(
            r#"{"start":[0,0,0],"top":[0,1.3,-1],"elapsed":0.2,"seconds":0.8}"#,
        )
        .unwrap();
        let pawn = world
            .spawn((
                Player::standing(&battle.tuning, 0.),
                LocalPlayer,
                WeaponInventory::default(),
                mobility,
            ))
            .id();
        world.insert_resource(battle);
        world.init_resource::<crate::multiplayer::MatchConfig>();
        world.insert_resource(settings);
        world.init_resource::<GameInput>();
        for (turn, expected) in [(105_f32, 60.), (10., 60.), (-10., 50.)] {
            world.resource_mut::<GameInput>().look = Vec2::new(-turn.to_radians(), 0.1) / scale;
            world.run_system_once(look).unwrap();
            let player = world.get::<Player>(pawn).unwrap();
            assert!((player.yaw.to_degrees() - expected).abs() < 0.001);
        }
        assert!((world.get::<Player>(pawn).unwrap().pitch + 0.3).abs() < 1e-5);
        world.get_mut::<Mobility>(pawn).unwrap().mantle = None;
        world.resource_mut::<GameInput>().look = Vec2::new(-1., 0.) / scale;
        world.run_system_once(look).unwrap();
        assert!((world.get::<Player>(pawn).unwrap().yaw - 50_f32.to_radians() - 1.).abs() < 1e-5);
    }

    #[cfg(feature = "dev-tools")]
    #[test]
    fn scripted_look_matches_the_command_sent_by_the_local_camera() {
        let mut app = App::new();
        app.add_systems(FixedUpdate, apply_script);
        let pawn = app
            .world_mut()
            .spawn((
                Player::standing(&crate::test_support::GAME.tuning, 0.),
                Mobility::default(),
                LocalPlayer,
                CommandsForTick::default(),
                ScriptedControl(Control::looking(1.5, -0.4)),
            ))
            .id();
        app.world_mut().run_schedule(FixedUpdate);
        let actor = app.world().entity(pawn);
        let player = actor.get::<Player>().unwrap();
        let sent = actor.get::<CommandsForTick>().unwrap().current;
        assert!((sent.yaw - 1.5).abs() < 1e-5 && sent.pitch == -0.4);
        assert_eq!((player.yaw, player.pitch), (sent.yaw, sent.pitch));
        let world = app.world_mut();
        let mut devices = world.query_filtered::<Entity, DevicePawn>();
        assert!(devices.iter(world).next().is_none());
        world.entity_mut(pawn).remove::<ScriptedControl>();
        assert_eq!(devices.single(world).unwrap(), pawn);
    }

    #[test]
    fn closing_a_class_menu_consumes_the_selection_frame() {
        let mut app = App::new();
        app.insert_resource(State::new(GameState::Playing))
            .insert_resource(InputBlocked(true))
            .add_systems(PreUpdate, mirror_pause);
        let paused = |app: &App| **app.world().resource::<State<GameState>>() == GameState::Paused;
        app.update();
        assert!(paused(&app));
        app.world_mut().resource_mut::<InputBlocked>().0 = false;
        app.update();
        assert!(paused(&app));
        app.update();
        assert!(!paused(&app));
    }

    #[test]
    fn a_remote_command_cannot_set_velocity_or_invalid_slots() {
        assert!(serde_json::from_str::<Control>(r#"{"velocity":[0,9,0]}"#).is_err());
        for control in [
            Control {
                movement: [f32::NAN, 0.],
                ..default()
            },
            Control {
                pitch: f32::INFINITY,
                ..default()
            },
            Control {
                slot: Some(2),
                ..default()
            },
            Control {
                streak: Some(3),
                ..default()
            },
        ] {
            assert!(control.normalized().is_none());
        }
        let clamped = Control {
            movement: [-10., 8.],
            yaw: TAU,
            pitch: 9.,
            ..default()
        }
        .normalized()
        .unwrap();
        assert_eq!(clamped.movement, [-1., 1.]);
        assert!(clamped.yaw.abs() < 1e-5);
        assert_eq!(clamped.pitch, 85_f32.to_radians());
    }
}
