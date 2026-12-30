use super::{Cheats, Gun, physics};
use crate::{GameState, assets::GameDefinition, gameplay::SessionEntity, player::Player};
use avian3d::prelude::*;
use bevy::{
    ecs::system::SystemState, input::mouse::MouseWheel, prelude::*,
    world_serialization::WorldAssetRoot,
};

#[derive(Default, Clone, PartialEq, Eq)]
pub(super) enum Spawn {
    Enemy {
        id: String,
        label: String,
    },
    Powerup(String),
    #[default]
    MysteryBox,
}
impl Spawn {
    pub fn label(&self) -> &str {
        match self {
            Self::Enemy { label, .. } => label,
            Self::Powerup(id) => match id.as_str() {
                "powerup.nuke" => "Nuke",
                "powerup.full_ammo" => "Max Ammo",
                "powerup.insta_kill" => "Insta-Kill",
                "powerup.double_points" => "Double Points",
                "powerup.fire_sale" => "Fire Sale",
                "powerup.zombie_blood" => "Zombie Blood",
                "powerup.carpenter" => "Carpenter",
                "powerup.random_perk" => "Random Perk",
                "powerup.bonus_points_player" => "Bonus Points",
                "powerup.bonus_points_team" => "Team Bonus Points",
                _ => "Power-up",
            },
            Self::MysteryBox => "Mystery Box",
        }
    }
}

pub(super) fn choices(game: &GameDefinition) -> Vec<Spawn> {
    let mut choices = vec![Spawn::MysteryBox];
    choices.extend(
        game.content
            .powerups
            .iter()
            .filter(|p| p.presentation.is_some())
            .map(|p| Spawn::Powerup(p.id.0.clone())),
    );
    let mut variants = Vec::new();
    let mut numbers = std::collections::BTreeMap::new();
    for enemy in &game.content.enemies {
        let Some(body) = &enemy.presentation else {
            continue;
        };
        let id = enemy.id.0.clone();
        let label = match id.as_str() {
            "enemy.zombie" => "Zombie",
            "enemy.panzer" => "Panzer Soldat",
            "enemy.screecher" => "Denizen",
            "enemy.avogadro" => "Avogadro",
            "enemy.leaper" => "Leaper",
            "enemy.ghost" => "Ghost",
            "enemy.sloth" => "Sloth",
            "enemy.actor_zm_tomb_basic_zone_capture.0" => "Generator Defender",
            _ => {
                let kind = match enemy.family.as_str() {
                    "german" => "German Zombie",
                    "crusader" => "Crusader",
                    "zm_transit" => "TranZit Zombie",
                    _ if body.0.contains("_miner_") => "Miner Zombie",
                    _ if body.0.contains("_sgirl_") => "Saloon Zombie",
                    _ if body.0.contains("_scientist_") => "Scientist Zombie",
                    _ if body.0.contains("_soldier_") => "Soldier Zombie",
                    _ => "Civilian Zombie",
                };
                let number = numbers.entry(kind).or_insert(0);
                *number += 1;
                variants.push(Spawn::Enemy {
                    id,
                    label: format!("{kind} {number:02}"),
                });
                continue;
            }
        };
        choices.push(Spawn::Enemy {
            id,
            label: label.into(),
        });
    }
    choices.extend(variants);
    choices
}

#[derive(Component)]
pub(crate) struct SandboxSpawn;
#[derive(Resource, Default)]
pub(super) struct SpawnHistory(Vec<Entity>);
#[derive(Resource, Default)]
pub(super) struct GunInput {
    gun: Gun,
    pub fire: bool,
    pub held: bool,
    pub secondary: bool,
    pub wheel: f32,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(
        PreUpdate,
        select_gun
            .after(bevy::input::InputSystems)
            .before(crate::input::collect),
    );
    app.add_systems(
        FixedLast,
        operate
            .run_if(in_state(GameState::Playing))
            .run_if(equipped),
    );
}
fn equipped(cheats: Res<Cheats>, physics: Res<physics::PhysicsGun>) -> bool {
    cheats.gun != Gun::Weapon || physics.held.is_some()
}

fn select_gun(
    hands: Query<(), super::ForcedHands>,
    mut cheats: ResMut<Cheats>,
    state: Res<State<GameState>>,
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut game: ResMut<crate::input::GameInput>,
    mut controls: ResMut<crate::input::Actions>,
    mut trigger: ResMut<GunInput>,
    mut inventories: Query<&mut crate::weapons::WeaponInventory, With<Player>>,
) {
    // Focus loss requests pause in Update, after the next fixed tick may already run.
    if **state != GameState::Playing
        || cheats.menu_open
        || !windows.single().is_ok_and(|window| window.focused)
    {
        *trigger = default();
        return;
    }
    if keys.just_pressed(KeyCode::F2) && cheats.tool_granted {
        cheats.equip(Gun::Tool);
    }
    if keys.just_pressed(KeyCode::F3) && cheats.physics_granted {
        cheats.equip(Gun::Physics);
    }
    if keys.just_pressed(KeyCode::F4) {
        cheats.equip(Gun::Weapon);
    }
    if !hands.is_empty() {
        *trigger = default();
        return;
    }
    // Several render frames can share a fixed tick. Drop the old gun's
    // queued presses before collect reads any fresh clicks for the new one.
    if cheats.gun != trigger.gun {
        // Tool mode suspends weapon ticks, including the usual ADS release.
        if cheats.gun != Gun::Weapon
            && let Ok(mut inventory) = inventories.single_mut()
        {
            inventory.stow();
        }
        *trigger = GunInput {
            gun: cheats.gun,
            ..default()
        };
        controls.clear_press(crate::input::Action::Fire);
        controls.clear_press(crate::input::Action::Aim);
        game.fire = false;
    }
}

pub(super) fn input(
    mut game: ResMut<crate::input::GameInput>,
    mut controls: ResMut<crate::input::Actions>,
    mut trigger: ResMut<GunInput>,
    mut wheel: MessageReader<MouseWheel>,
) {
    let scroll = wheel.read().map(|event| event.y).sum::<f32>();
    if trigger.gun == Gun::Weapon {
        return;
    }
    trigger.fire |= game.fire;
    trigger.held = game.fire_held;
    trigger.secondary |= controls.state(crate::input::Action::Aim).pressed;
    controls.clear_toggle(crate::input::Action::Aim);
    trigger.wheel += scroll;
    game.fire = false;
    game.fire_held = false;
    game.ads = false;
    game.melee = false;
    game.reload = false;
    game.cycle_weapon = false;
    game.weapon_slot = None;
    game.grenade_held = false;
    game.mine_held = false;
    game.tactical_held = false;
    game.buildable = false;
    game.drone = false;
    game.staff_secondary = false;
}

#[cfg(test)]
fn gun_input_app() -> (App, Entity) {
    use crate::input::{Actions, ControlSettings, GameInput, PressMode, collect};
    use bevy::input::InputPlugin;
    use bevy::window::PrimaryWindow;

    let mut app = App::new();
    app.add_plugins(InputPlugin)
        .insert_resource(State::new(GameState::Playing))
        .insert_resource(Cheats {
            gun: Gun::Tool,
            ..default()
        })
        .insert_resource(ControlSettings {
            aim_mode: PressMode::Toggle,
            ..default()
        })
        .init_resource::<Actions>()
        .init_resource::<GameInput>()
        .init_resource::<GunInput>()
        .init_resource::<physics::PhysicsGun>()
        .add_systems(
            PreUpdate,
            (collect, input).chain().after(bevy::input::InputSystems),
        );
    install(&mut app);
    let world = app.world_mut();
    let window = world
        .spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ))
        .id();
    world.run_schedule(PreUpdate);
    (app, window)
}

#[test]
fn losing_focus_before_the_fixed_tick_cancels_a_physics_gun_press() {
    use bevy::input::{ButtonState, mouse::MouseButtonInput};

    let (mut app, window) = gun_input_app();
    let world = app.world_mut();
    world.resource_mut::<Cheats>().gun = Gun::Physics;
    world.write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window,
    });
    world.run_schedule(PreUpdate);
    assert!(world.resource::<GunInput>().fire);
    world.get_mut::<Window>(window).unwrap().focused = false;
    world.run_schedule(PreUpdate);
    let input = world.resource::<GunInput>();
    assert!(!input.fire && !input.held);
}

#[test]
fn switching_guns_between_ticks_retires_old_clicks_but_accepts_fresh_fire_and_aim() {
    use crate::input::GameInput;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::input::{ButtonState, mouse::MouseButtonInput};

    let (mut app, window) = gun_input_app();
    let world = app.world_mut();
    let buttons = |world: &mut World, state| {
        for button in [MouseButton::Left, MouseButton::Right] {
            world.write_message(MouseButtonInput {
                button,
                state,
                window,
            });
        }
    };
    let spawned = world.spawn_empty().id();
    world.insert_resource(SpawnHistory(vec![spawned]));
    for (from, to) in [
        (Gun::Physics, Gun::Tool),
        (Gun::Tool, Gun::Weapon),
        (Gun::Weapon, Gun::Physics),
    ] {
        world.resource_mut::<Cheats>().gun = from;
        buttons(world, ButtonState::Pressed);
        buttons(world, ButtonState::Released);
        world.run_schedule(PreUpdate);
        world.resource_mut::<Cheats>().gun = to;
        world.run_schedule(PreUpdate);
        let trigger = world.resource::<GunInput>();
        let game = world.resource::<GameInput>();
        assert!(!trigger.fire && !trigger.secondary && !game.fire && !game.ads);
        world.run_schedule(FixedLast);
        assert!(world.get_entity(spawned).is_ok());
    }

    world.resource_mut::<Cheats>().gun = Gun::Weapon;
    buttons(world, ButtonState::Pressed);
    world.run_schedule(PreUpdate);
    let game = world.resource::<GameInput>();
    assert!(game.fire && game.fire_held && game.ads);
    world.resource_mut::<GameInput>().take_edges();
    world.run_system_once(crate::input::finish_tick).unwrap();
    world.run_schedule(PreUpdate);
    let game = world.resource::<GameInput>();
    assert!(!game.fire && game.fire_held && game.ads);
}

#[test]
fn a_denizen_leaves_melee_available_and_does_not_replay_a_held_undo() {
    use crate::input::GameInput;
    use bevy::input::{ButtonState, mouse::MouseButtonInput};

    let (mut app, window) = gun_input_app();
    let world = app.world_mut();
    let item = world.spawn_empty().id();
    world.insert_resource(SpawnHistory(vec![item]));
    let rider = world
        .spawn(crate::maps::DenizenAttack {
            struck: false,
            scratch: 0,
            flash: 0.,
            progress: 0,
        })
        .id();
    world.resource_mut::<GameInput>().melee = true;
    world.write_message(MouseButtonInput {
        button: MouseButton::Right,
        state: ButtonState::Pressed,
        window,
    });
    world.run_schedule(PreUpdate);
    assert!(world.resource::<GameInput>().melee);
    world.run_schedule(FixedLast);
    world.despawn(rider);
    world.run_schedule(PreUpdate);
    world.run_schedule(FixedLast);
    assert!(world.get_entity(item).is_ok());
    assert!(world.resource::<GunInput>().gun == Gun::Tool);
    assert!(!world.resource::<GameInput>().melee);
}

#[test]
fn one_tool_press_across_two_frames_undoes_once_and_does_not_aim_the_weapon() {
    use crate::input::GameInput;
    use bevy::input::{ButtonState, mouse::MouseButtonInput};

    let (mut app, window) = gun_input_app();
    let world = app.world_mut();
    let first = world.spawn_empty().id();
    let last = world.spawn_empty().id();
    world.insert_resource(SpawnHistory(vec![first, last]));
    for state in [ButtonState::Pressed, ButtonState::Released] {
        world.write_message(MouseButtonInput {
            button: MouseButton::Right,
            state,
            window,
        });
    }
    // One input edge is visible on both render frames until the next fixed tick.
    world.run_schedule(PreUpdate);
    let _ = world.try_run_schedule(Update);
    world.run_schedule(PreUpdate);
    let _ = world.try_run_schedule(FixedLast);
    let _ = world.try_run_schedule(Update);
    assert!(world.get_entity(last).is_err());
    assert!(world.get_entity(first).is_ok());
    world.resource_mut::<Cheats>().gun = Gun::Weapon;
    world.run_schedule(PreUpdate);
    assert!(!world.resource::<GameInput>().ads);
}

pub(super) fn aim(world: &mut World) -> Option<(Entity, Vec3, Dir3, f32)> {
    let mut players = world.query::<(Entity, &Player, &Transform)>();
    let (entity, player, pose) = players.single(world).ok()?;
    let (origin, direction) = sightline(player, pose)?;
    Some((entity, origin, direction, player.yaw))
}

pub(super) fn sightline(player: &Player, pose: &Transform) -> Option<(Vec3, Dir3)> {
    let origin = pose.translation + Vec3::Y * (player.eye_height - player.height * 0.5);
    let direction = Dir3::new(
        Quat::from_rotation_y(player.yaw) * Quat::from_rotation_x(player.pitch) * Vec3::NEG_Z,
    )
    .ok()?;
    Some((origin, direction))
}

fn operate(
    world: &mut World,
    mut spatial: Local<SystemState<SpatialQuery>>,
    mut hands: Local<QueryState<(), super::ForcedHands>>,
) {
    // A scripted action can take over after input collection in this tick.
    if !hands.query(world).is_empty() {
        *world.resource_mut::<GunInput>() = default();
        physics::release(world);
        return;
    }
    let gun = world.resource::<Cheats>().gun;
    let (fire, held, secondary, wheel) = {
        let mut input = world.resource_mut::<GunInput>();
        (
            std::mem::take(&mut input.fire),
            input.held,
            std::mem::take(&mut input.secondary),
            std::mem::take(&mut input.wheel),
        )
    };
    if gun != Gun::Physics || !held {
        physics::release(world);
    }
    if gun == Gun::Physics {
        if fire {
            physics::grab(world);
        }
        let mut physics = world.resource_mut::<physics::PhysicsGun>();
        physics.distance = (physics.distance + wheel * 0.75).clamp(1.5, 30.);
        return;
    }
    if gun != Gun::Tool {
        return;
    }
    if secondary {
        undo(world);
    }
    if !fire {
        return;
    }
    let Some((player, origin, direction, yaw)) = aim(world) else {
        return;
    };
    let query = spatial.get(world).expect("game physics is installed");
    let filter = crate::environment::solids([player]);
    let solid = |entity| {
        world.get::<Sensor>(entity).is_none()
            && world.get::<crate::life::Vitality>(entity).is_none()
    };
    let Some(hit) = query.cast_ray_predicate(origin, direction, 40., true, &filter, &solid) else {
        world.resource_mut::<Cheats>().notice = "Aim at the ground within 40 metres".into();
        return;
    };
    let point = origin + *direction * hit.distance;
    let floor = if hit.normal.y > 0.5 {
        point
    } else {
        let above = point + Vec3::Y * 1.5;
        let Some(ground) = query
            .cast_ray_predicate(above, Dir3::NEG_Y, 4., true, &filter, &solid)
            .filter(|hit| hit.normal.y > 0.5)
        else {
            world.resource_mut::<Cheats>().notice = "No supporting ground at the target".into();
            return;
        };
        above - Vec3::Y * ground.distance
    } + Vec3::Y * 0.04;
    let selection = world.resource::<Cheats>().spawn.clone();
    match spawn(world, &selection, floor, yaw) {
        Ok(entity) => {
            world.resource_mut::<SpawnHistory>().0.push(entity);
            world.resource_mut::<Cheats>().notice = format!("Spawned {}", selection.label());
        }
        Err(error) => world.resource_mut::<Cheats>().notice = error.into(),
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn spawn_range_target(
    world: &mut World,
    feet: Vec3,
    yaw: f32,
) -> Result<Entity, &'static str> {
    spawn(
        world,
        &Spawn::Enemy {
            id: "enemy.zombie".into(),
            label: "Range target".into(),
        },
        feet,
        yaw,
    )
}

fn spawn(
    world: &mut World,
    selection: &Spawn,
    feet: Vec3,
    yaw: f32,
) -> Result<Entity, &'static str> {
    world.resource_scope(|world, game: Mut<GameDefinition>| {
        let server = world.resource::<AssetServer>().clone();
        match selection {
            Spawn::Enemy { id, label } => {
                let enemy = game
                    .content
                    .enemy_named(id)
                    .ok_or("Enemy definition is unavailable")?;
                let health = if id == "enemy.panzer" {
                    enemy.health
                } else {
                    game.rounds
                        .health(world.resource::<crate::gameplay::Session>().round)
                }
                .max(1);
                let pose =
                    Transform::from_translation(feet).with_rotation(Quat::from_rotation_y(yaw));
                let entity = match id.as_str() {
                    "enemy.avogadro" => crate::maps::summon_avogadro(world, pose)?,
                    "enemy.screecher" => {
                        let goal = world
                            .query_filtered::<&Transform, With<Player>>()
                            .single(world)
                            .map_err(|_| "Denizen needs a player")?
                            .translation;
                        crate::maps::spawn_denizen(
                            &mut world.commands(),
                            &game,
                            &server,
                            pose,
                            health,
                            goal,
                        )
                    }
                    "enemy.ghost" => crate::maps::spawn_ghost(world, &game, pose),
                    "enemy.sloth" => crate::maps::summon_sloth(world, pose)?,
                    "enemy.leaper" => crate::maps::spawn_leaper(world, enemy, pose),
                    "enemy.panzer" => {
                        let entity = crate::panzer::spawn(
                            &mut world.commands(),
                            feet,
                            health,
                            false,
                            crate::panzer::PanzerPhase::Pursuit,
                            pose.rotation,
                        );
                        world.commands().entity(entity).remove::<ColliderDisabled>();
                        entity
                    }
                    _ => {
                        let center = feet + crate::enemies::body_center(enemy, false);
                        let mut actor = world.spawn((
                            crate::enemies::Zombie::new(
                                center,
                                enemy.id.clone(),
                                crate::rounds::Gait::Run,
                            ),
                            crate::enemies::body_shape(enemy, false),
                            crate::life::Vitality::ordinary_actor(health, health)
                                .expect("positive sandbox health"),
                            SessionEntity,
                            Visibility::Inherited,
                            Transform::from_translation(center).with_rotation(pose.rotation),
                            Name::new(label.clone()),
                        ));
                        if let Some(site) = game
                            .content
                            .generators
                            .iter()
                            .filter(|site| site.capture_enemy == enemy.id)
                            .min_by_key(|site| {
                                bevy::math::FloatOrd(
                                    Vec3::from_array(site.model_position).distance_squared(feet),
                                )
                            })
                        {
                            actor
                                .insert(crate::generators::GeneratorDefender::new(site.id.clone()));
                        }
                        actor.id()
                    }
                };
                world
                    .commands()
                    .entity(entity)
                    .remove::<crate::rounds::PopulationKind>()
                    .insert(SandboxSpawn);
                Ok(entity)
            }
            Spawn::Powerup(id) => {
                let entity = crate::powerups::spawn_named(
                    &mut world.commands(),
                    &game,
                    &server,
                    id,
                    feet + Vec3::Y * 0.8,
                )
                .ok_or("Powerup has no native pickup model")?;
                world.commands().entity(entity).insert(SandboxSpawn);
                Ok(entity)
            }
            Spawn::MysteryBox => {
                let scene =
                    crate::assets::native_scene(&game, crate::stations::box_model(game.map))
                        .ok_or("Mystery Box model is unavailable")?
                        .clone();
                let index = world
                    .resource_mut::<crate::stations::Stations>()
                    .add_sandbox_box();
                Ok(world
                    .spawn((
                        SandboxSpawn,
                        SessionEntity,
                        crate::stations::Station::Box(index),
                        Transform::from_translation(feet).with_rotation(Quat::from_rotation_y(yaw)),
                        Visibility::Inherited,
                        Name::new("Sandbox Mystery Box"),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            crate::stations::BoxVisual::new(index),
                            WorldAssetRoot(server.load(scene)),
                            Transform::IDENTITY,
                            Visibility::Hidden,
                        ));
                    })
                    .id())
            }
        }
    })
}

pub(super) fn undo(world: &mut World) {
    while let Some(entity) = world.resource_mut::<SpawnHistory>().0.pop() {
        if world.get_entity(entity).is_err() {
            continue;
        }
        physics::restore(world, entity);
        if let Some(crate::stations::Station::Box(index)) =
            world.get::<crate::stations::Station>(entity)
        {
            let index = *index;
            world
                .resource_mut::<crate::stations::Stations>()
                .remove_sandbox_box(index);
        }
        world.despawn(entity);
        world.resource_mut::<Cheats>().notice = "Undid last Tool Gun spawn".into();
        return;
    }
    world.resource_mut::<Cheats>().notice = "No Tool Gun spawns to undo".into();
}
