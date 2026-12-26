use super::{Command, Controller, Phase, Request, executed, fail, pause};
use crate::{GameState, gameplay::Session, player::Player, weapons::WeaponInventory};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::time::Instant;

pub(super) fn execute(world: &mut World, request: &Request) -> Result<bool, String> {
    let state = *world.resource::<State<GameState>>().get();
    if matches!(
        request.action,
        Command::SpawnChoice { .. }
            | Command::RobotChoice { .. }
            | Command::WeatherChoice { .. }
            | Command::PowerupChoice { .. }
    ) && !matches!(state, GameState::Playing | GameState::Paused)
    {
        return Err("Opportunity selection requires a playing or paused match".into());
    }
    let key = (request.session, request.id);
    match &request.action {
        Command::StartAt { stage } => {
            require_playing(state)?;
            start_at(world, stage)?;
            Ok(true)
        }
        Command::Loadout {
            active,
            secondary,
            attachment,
        } => {
            require_playing(state)?;
            let game = world.resource::<crate::assets::GameDefinition>();
            if game.map != crate::maps::MapId::Origins
                && let Some(weapon) = game.content.weapons.iter().find(|w| w.id.0 == *active)
                && (weapon.tactical() || weapon.melee_upgrade())
            {
                if secondary.is_some() || attachment.is_some() {
                    return Err("Attachments or a secondary cannot accompany equipment".into());
                }
                let weapon = weapon.clone();
                if weapon.tactical() {
                    world
                        .query_filtered::<&mut crate::equipment::TacticalInventory, With<Player>>()
                        .single_mut(world)
                        .map_err(|e| e.to_string())?
                        .receive(&weapon)
                        .map_err(|e| format!("{e:?}"))?;
                } else {
                    world
                        .query_filtered::<&mut WeaponInventory, With<Player>>()
                        .single_mut(world)
                        .map_err(|e| e.to_string())?
                        .set_melee_override(Some(weapon.id.clone()));
                }
                return Ok(true);
            }
            let inventory = loadout(
                world.resource(),
                active,
                secondary.as_deref(),
                attachment.as_deref(),
            )?;
            *world
                .query_filtered::<&mut WeaponInventory, With<Player>>()
                .single_mut(world)
                .map_err(|e| e.to_string())? = inventory;
            Ok(true)
        }
        Command::Start => {
            if !matches!(
                state,
                GameState::Loading
                    | GameState::StartingSession
                    | GameState::Playing
                    | GameState::MainMenu
                    | GameState::GameOver
            ) {
                return Err("Start requires loading, a fresh match, the menu or game over".into());
            }
            {
                let mut c = world.resource_mut::<Controller>();
                c.session = Some(request.session);
                c.heartbeat = Instant::now();
                if matches!(state, GameState::StartingSession | GameState::Playing) {
                    c.receipts.get_mut(&key).unwrap().resulting_session = Some(request.session);
                    return Ok(false);
                }
            }
            if state == GameState::Loading {
                return Ok(false);
            }
            world.write_message(crate::frontend::FrontendAction::SelectDifficulty(
                crate::frontend::Difficulty::Original,
            ));
            world.write_message(if state == GameState::GameOver {
                crate::frontend::FrontendAction::Restart
            } else {
                crate::frontend::FrontendAction::StartSolo
            });
            Ok(false)
        }
        Command::Speed { value } => {
            require_playing(state)?;
            let controller = world.resource::<Controller>();
            if !controller.owns_input()
                || controller.active.is_some()
                || !controller.queue.is_empty()
            {
                return Err("Speed requires a playing validator session between inputs".into());
            }
            super::set_speed(world, Some(*value));
            Ok(true)
        }
        Command::Pause => {
            pause(world);
            Ok(true)
        }
        Command::Resume => {
            if world.resource::<Controller>().aborted {
                return Err("An aborted run cannot resume".into());
            }
            if state == GameState::Ending && world.resource::<Controller>().paused {
                world
                    .resource_mut::<super::cinematic::Playback>()
                    .pause(false);
                let mut c = world.resource_mut::<Controller>();
                c.paused = false;
                c.failure = None;
                c.heartbeat = Instant::now();
                world.resource_mut::<Time<Virtual>>().unpause();
                return Ok(true);
            }
            if state != GameState::Paused {
                return Err("Resume requires a paused match".into());
            }
            let saved = world.resource_mut::<Controller>().suspended.take();
            if let Some(saved) = saved {
                crate::input::resume_script(world, saved);
            }
            {
                let mut c = world.resource_mut::<Controller>();
                c.paused = false;
                c.failure = None;
                c.heartbeat = Instant::now();
            }
            world
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            Ok(true)
        }
        Command::Step => {
            if state != GameState::Paused
                || world.resource::<Controller>().failure.is_some()
                || world.resource::<Controller>().aborted
            {
                return Err("Step requires a healthy paused gameplay session".into());
            }
            let saved = world.resource_mut::<Controller>().suspended.take();
            if let Some(saved) = saved {
                crate::input::resume_script(world, saved);
            }
            {
                let mut c = world.resource_mut::<Controller>();
                c.paused = false;
                c.step = Some(key);
                c.step_frame = true;
            }
            world
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            Ok(false)
        }
        Command::Cancel { command } => {
            let target = (request.session, *command);
            let Some(receipt) = world.resource::<Controller>().receipts.get(&target) else {
                return Err("Unknown command to cancel".into());
            };
            if !matches!(receipt.phase, Phase::Accepted | Phase::Executed)
                || !matches!(receipt.request.action, Command::Input { .. })
            {
                return Err("Only pending input can be cancelled".into());
            }
            // Walking input can complete between the runner checking it and cancelling.
            if receipt.phase == Phase::Executed {
                return Ok(true);
            }
            let active = world
                .resource::<Controller>()
                .active
                .as_ref()
                .is_some_and(|(r, _)| r.id == *command);
            {
                let mut c = world.resource_mut::<Controller>();
                c.queue.retain(|r| r.id != *command);
                if active {
                    c.active = None;
                }
                c.completed.retain(|k| *k != target);
                c.receipts.get_mut(&target).unwrap().phase = Phase::Cancelled;
            }
            if active {
                crate::input::suspend_script(world);
            }
            Ok(true)
        }
        Command::Abort => {
            pause(world);
            super::set_speed(world, None);
            if state == GameState::Paused {
                // Step or Resume may already have queued Playing this frame.
                world.resource_mut::<NextState<GameState>>().reset();
            }
            super::cancel_opportunities(world);
            let mut c = world.resource_mut::<Controller>();
            c.aborted = true;
            c.step = None;
            c.step_frame = false;
            c.suspended = None;
            c.controls.clear();
            c.queue.clear();
            c.active = None;
            c.completed.clear();
            c.label = "ABORTED: scene retained for inspection".into();
            for receipt in c
                .receipts
                .values_mut()
                .filter(|r| r.phase == Phase::Accepted && r.request.id != request.id)
            {
                receipt.phase = Phase::Cancelled;
            }
            Ok(true)
        }
        Command::Finish => {
            let c = world.resource::<Controller>();
            if c.failure.is_some() || c.aborted || c.active.is_some() || !c.queue.is_empty() {
                return Err("Finish requires a healthy run with no queued input".into());
            }
            pause(world);
            super::set_speed(world, None);
            super::cancel_opportunities(world);
            let mut c = world.resource_mut::<Controller>();
            c.session = None;
            c.suspended = None;
            c.god = false;
            c.label = "CHECKPOINT COMPLETE: scene paused for inspection".into();
            Ok(true)
        }
        Command::Fail { reason } => {
            fail(world, reason.clone());
            Ok(false)
        }
        Command::Assist {
            god,
            points,
            ammo,
            doors,
        } => {
            require_playing(state)?;
            world.resource_mut::<Controller>().god = *god;
            world.resource_mut::<Session>().points = *points;
            if *ammo {
                world.resource_scope(|world, game: Mut<crate::assets::GameDefinition>| {
                    for mut inventory in world
                        .query_filtered::<&mut WeaponInventory, With<Player>>()
                        .iter_mut(world)
                    {
                        inventory.refill(&game.content.weapons);
                    }
                });
            }
            if *doors {
                let connections: Vec<_> = world
                    .query::<&crate::interactions::Usable>()
                    .iter(world)
                    .filter_map(|u| match &u.source.action {
                        crate::origins::content::InteractionAction::Door { connection, .. } => {
                            Some(connection.clone())
                        }
                        _ => None,
                    })
                    .collect();
                let flags =
                    world.resource_scope(|world, game: Mut<crate::assets::GameDefinition>| {
                        let mut access = world.resource_mut::<crate::access::ZoneAccess>();
                        let mut activated = Vec::new();
                        for connection in connections {
                            if access.unlock(&game, &connection).is_ok() {
                                for link in game
                                    .access
                                    .flag_links
                                    .iter()
                                    .filter(|link| link.connections.contains(&connection))
                                {
                                    access.set_flag(&game.content, &game.access, &link.flag);
                                    activated.push(link.flag.clone());
                                }
                            }
                        }
                        activated
                    });
                for flag in flags {
                    world.write_message(crate::access::ZoneFlagSet(flag));
                }
            }
            Ok(true)
        }
        Command::Teleport { feet } => {
            require_playing(state)?;
            world
                .run_system_cached_with(teleport, Vec3::from_array(*feet))
                .map_err(|e| e.to_string())??;
            Ok(true)
        }
        Command::SpawnChoice { candidate } => {
            world
                .resource_mut::<crate::navigation::Navigation>()
                .select_spawn(*candidate)?;
            Ok(true)
        }
        Command::RobotChoice { robot, foot } => {
            let session = world.resource::<Session>();
            let quest = world.resource::<crate::quests::MainQuest>();
            let robots = world.resource::<crate::robots::Robots>();
            let triple = session.round % 4 == 0 && robots.triple_round != session.round
                || quest.enabled && quest.stage == crate::quests::QuestStage::BreakSeal;
            let nml = world
                .resource::<crate::access::ZoneAccess>()
                .open
                .iter()
                .any(|id| id.0.contains("activate_zone_nml"));
            world
                .resource_mut::<crate::robots::Robots>()
                .select(*robot, *foot, nml, triple)?;
            Ok(true)
        }
        Command::WeatherChoice { kind } => {
            let round = world.resource::<Session>().round;
            world
                .resource_mut::<crate::environment::weather::Weather>()
                .select(round, *kind)?;
            Ok(true)
        }
        Command::PowerupChoice { id } => {
            world.resource_scope(|world, game: Mut<crate::assets::GameDefinition>| {
                world
                    .resource_mut::<crate::powerups::Drops>()
                    .select(id, &game)
            })?;
            Ok(true)
        }
        Command::NeuralRendering { enabled } => {
            use crate::upscale::neural_rendering::DlssNeuralRendering;
            let mut cameras = world
                .query_filtered::<&mut DlssNeuralRendering, With<crate::rendering::GameCamera>>();
            let mut found = false;
            for mut nr in cameras.iter_mut(world) {
                nr.intensity = if *enabled { 1.0 } else { 0.0 };
                nr.reset = true;
                found = true;
            }
            if !found {
                return Err("Neural Rendering is unavailable on the game camera".into());
            }
            Ok(true)
        }
        Command::Capture { name } => {
            let path = world
                .resource::<Controller>()
                .report
                .join(format!("{name}.png"));
            if path.exists() {
                return Err("Capture path already exists".into());
            }
            use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
            let save_path = path.clone();
            world.spawn(Screenshot::primary_window()).observe(save_to_disk(save_path)).observe(
                move |event:On<ScreenshotCaptured>,mut commands:Commands| {
                    let size=event.image.size(); let path=path.clone();
                    commands.queue(move |world:&mut World| {
                        if let Some(receipt)=world.resource_mut::<Controller>().receipts.get_mut(&key) {
                            receipt.after=serde_json::json!({"capture":path,"width":size.x,"height":size.y});
                        }
                        executed(world,key);
                    });
                });
            Ok(false)
        }
        Command::Quit => {
            world.write_message(AppExit::Success);
            Ok(true)
        }
        Command::Input { .. } => unreachable!("Input is executed only by FixedPreUpdate"),
    }
}

#[test]
fn rejected_start_does_not_take_over_a_paused_match() {
    let mut world = World::new();
    world.insert_resource(State::new(GameState::Paused));
    world.insert_resource(Controller::new(0, default(), 1, 1));
    let request = Request {
        session: 1,
        id: 1,
        label: default(),
        action: Command::Start,
    };
    assert!(execute(&mut world, &request).is_err());
    assert!(!world.resource::<Controller>().owns_input());
}

fn loadout(
    game: &crate::assets::GameDefinition,
    active: &str,
    secondary: Option<&str>,
    attachment: Option<&str>,
) -> Result<WeaponInventory, String> {
    let weapon = |id: &str| {
        game.content
            .weapons
            .iter()
            .find(|weapon| weapon.id.0 == id && weapon.presentation.is_some())
            .ok_or_else(|| format!("Missing {id}"))
    };
    let mut inventory = WeaponInventory::default();
    if let Some(id) = secondary {
        inventory.grant(weapon(id)?).map_err(|e| format!("{e:?}"))?;
    }
    let active = weapon(active)?;
    inventory.receive(active).map_err(|e| format!("{e:?}"))?;
    if let Some(name) = attachment {
        if !active.attachments.contains_key(name) {
            return Err(format!("Unknown attachment {name} for {}", active.id.0));
        }
        inventory.set_attachment(&active.id, Some(name.into()));
    }
    Ok(inventory)
}

#[test]
fn loadout_is_atomic_and_uses_the_playable_weapon_and_attachment() {
    #[derive(serde::Deserialize)]
    struct Catalog {
        weapons: Vec<crate::origins::WeaponDefinition>,
    }
    let mut game: crate::assets::GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let catalog: Catalog =
        crate::origins::read(std::path::Path::new("gameplay/origins/weapons.json"));
    game.content.weapons = catalog.weapons;

    let mut world = World::new();
    world.insert_resource(State::new(GameState::Playing));
    world.insert_resource(game);
    let owner = world
        .spawn((
            Player {
                yaw: 0.,
                pitch: 0.,
                velocity: Vec3::ZERO,
                height: 1.8,
                grounded: true,
                crouched: false,
                prone: false,
                eye_height: 1.6,
            },
            WeaponInventory::default(),
        ))
        .id();
    let setup = |world: &mut World, action: serde_json::Value| {
        let request: Request = serde_json::from_value(serde_json::json!({
            "session": 1, "id": 2, "action": action
        }))
        .unwrap();
        execute(world, &request)
    };
    assert!(
        setup(
            &mut world,
            serde_json::json!({
                "op":"loadout","active":"weapon.dsr50_upgraded_zm",
                "secondary":"weapon.fivesevendw_zm","attachment":"vzoom"
            })
        )
        .unwrap()
    );
    for invalid in [
        serde_json::json!({"op":"loadout","active":"weapon.m14_zm","attachment":"vzoom"}),
        serde_json::json!({"op":"loadout","active":"weapon.m14_zm","secondary":"missing"}),
        serde_json::json!({"op":"loadout","active":"weapon.staff_water_dart_zm"}),
        serde_json::json!({"op":"loadout","active":"weapon.c96_zm","secondary":"weapon.c96_zm"}),
    ] {
        assert!(setup(&mut world, invalid).is_err());
        let inventory = world.get::<WeaponInventory>(owner).unwrap();
        assert_eq!(
            inventory.active().unwrap().definition.0,
            "weapon.dsr50_upgraded_zm"
        );
        assert_eq!(inventory.attachment(), "vzoom");
        assert!(inventory.owned().any(|(_, w)| w.left_magazine.is_some()));
    }
    assert!(
        setup(
            &mut world,
            serde_json::json!({"op":"loadout","active":"weapon.c96_upgraded_zm"})
        )
        .unwrap()
    );
    let inventory = world.get::<WeaponInventory>(owner).unwrap();
    assert_eq!(inventory.owned().count(), 1);
    assert_eq!(inventory.attachment(), "defaultattachment");
}

#[test]
fn abort_disarms_pending_step() {
    use crate::input::{Actions, ControlSettings, GameInput, menu::ControlMenu};
    let mut app = App::new();
    app.add_plugins((bevy::input::InputPlugin, bevy::time::TimePlugin))
        .init_resource::<Actions>()
        .init_resource::<ControlSettings>()
        .init_resource::<ControlMenu>()
        .init_resource::<GameInput>()
        .init_resource::<NextState<GameState>>()
        .init_resource::<avian3d::prelude::SubstepCount>()
        .insert_resource(State::new(GameState::Paused));
    let world = app.world_mut();
    let mut controller = Controller::new(0, default(), 1, 1);
    controller.paused = true;
    controller.session = Some(1);
    world.insert_resource(controller);
    for (id, action) in [(1, Command::Step), (2, Command::Abort)] {
        execute(
            world,
            &Request {
                session: 1,
                id,
                label: default(),
                action,
            },
        )
        .unwrap();
    }
    assert!(matches!(
        world.resource::<NextState<GameState>>(),
        NextState::Unchanged
    ));
    let controller = world.resource::<Controller>();
    assert!(!controller.stepping());
    assert!(controller.step.is_none());
}

fn start_at(world: &mut World, name: &str) -> Result<(), String> {
    use crate::environment::parts::{PartState, Parts};
    use crate::quests::QuestStage::*;
    let controller = world.resource::<Controller>();
    if world.resource::<Session>().round != 1
        || controller.receipts.values().any(|r| {
            r.request.session == controller.session.unwrap_or_default()
                && r.phase == Phase::Executed
                && matches!(
                    r.request.action,
                    Command::StartAt { .. } | Command::Input { .. }
                )
        })
    {
        return Err("A checkpoint requires a fresh validator match".into());
    }
    let player = world
        .query_filtered::<Entity, With<Player>>()
        .single(world)
        .map_err(|e| e.to_string())?;
    if name == "combat" {
        let game = world.resource::<crate::assets::GameDefinition>();
        let inventory = loadout(
            game,
            "weapon.ballista_zm",
            Some("weapon.staff_air_upgraded_zm"),
            None,
        )?;
        world.entity_mut(player).insert(inventory);
        return Ok(());
    }
    let (round, stage, souls) = match name {
        "generators-tank" => (1, UpgradeStaffs, None),
        "preparation" => (2, UpgradeStaffs, None),
        "upgrades" => (9, UpgradeStaffs, None),
        "rituals" => (12, PlaceStaffs, None),
        "placements" => (18, PlaceStaffs, None),
        "seal" => (19, BreakSeal, None),
        "recovery" => (19, RecoverDrone, None),
        "fists" => (20, UpgradeFists, None),
        "finale" => (20, Finale, None),
        "rift" => (20, Finale, Some(0)),
        "ending" => (23, Finale, Some(100)),
        _ => return Err(format!("Unknown quest checkpoint: {name}")),
    };
    world
        .get_mut::<crate::environment::digging::Digger>(player)
        .unwrap()
        .shovel = true;
    if name == "generators-tank" {
        return Ok(());
    }
    let early = name == "preparation";
    let game = world.resource::<crate::assets::GameDefinition>();
    let mut inventory = if early {
        loadout(game, "weapon.m14_zm", Some("weapon.c96_zm"), None)?
    } else {
        loadout(game, "weapon.m14_upgraded_zm", None, None)?
    };
    inventory.refill(&game.content.weapons);
    let pending = game.rounds.population(round);
    world.entity_mut(player).insert(inventory);
    let mut session = world.resource_mut::<Session>();
    session.round = round;
    session.pending = pending;
    session.intermission = None;
    session.spawn_timer.reset();
    crate::generators::start_powered(world, !early);
    if early {
        let id = "part.elemental_staff_lightning.upper_staff";
        let mut parts = world.resource_mut::<Parts>();
        let Some(PartState::Available { entity }) = parts.pieces.get(id).cloned() else {
            return Err("First tank part unavailable".into());
        };
        let entity = Entity::from_bits(entity);
        parts.take(id, entity, player);
        world.despawn(entity);
        return Ok(());
    }
    let mut waves = world.resource_mut::<crate::panzer::PanzerWaves>();
    waves.fire_part_dropped = true;
    waves.next_round = (round / 4 + 1) * 4;
    world
        .resource_mut::<crate::quest_recovery::Recovery>()
        .fire_down = true;
    crate::staff_upgrades::start_at(world, player, stage != UpgradeStaffs, souls.is_some());
    crate::portals::start_visited(world, souls.is_some());
    if stage != UpgradeStaffs {
        crate::main_quest::stage_checkpoint(world, player, stage, name != "rituals", souls);
    }
    Ok(())
}
fn teleport(
    In(feet): In<Vec3>,
    spatial: SpatialQuery,
    access: Res<crate::access::ZoneAccess>,
    volumes: crate::environment::hazards::BoundarySites,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &Collider,
        &mut crate::movement::Mobility,
    )>,
    mut commands: Commands,
) -> Result<(), String> {
    let (entity, mut player, mut pose, shape, mut mobility) =
        players.single_mut().map_err(|_| "Expected one player")?;
    let center = feet + Vec3::Y * player.height * 0.5;
    if !crate::environment::hazards::playable(
        &spatial,
        shape,
        &Transform::from_translation(center),
        &access,
        &volumes,
    ) {
        return Err("Teleport destination is outside a reachable playable volume".into());
    }
    let filter = crate::environment::player_solids([entity]);
    if spatial
        .cast_ray(feet + Vec3::Y * 0.2, Dir3::NEG_Y, 0.8, true, &filter)
        .is_none()
    {
        return Err("Teleport has no nearby supporting floor".into());
    }
    let blockers = spatial.shape_intersections(shape, center, Quat::IDENTITY, &filter);
    if !blockers.is_empty() {
        return Err(format!(
            "Teleport capsule intersects solid geometry: {:?}",
            blockers
                .iter()
                .take(4)
                .map(|e| e.to_bits())
                .collect::<Vec<_>>()
        ));
    }
    *mobility = crate::movement::Mobility::default();
    mobility.fall_origin = feet.y;
    crate::portals::relocate(
        &mut commands,
        entity,
        &mut player,
        &mut pose,
        &mut mobility,
        feet,
    );
    Ok(())
}
fn require_playing(state: GameState) -> Result<(), String> {
    if state == GameState::Playing {
        Ok(())
    } else {
        Err("Action requires a playing match".into())
    }
}

pub(super) fn look_delta(world: &mut World, target: Vec3) -> Vec2 {
    let Ok((player, pose, inventory, feedback)) = world
        .query::<(
            &Player,
            &Transform,
            &WeaponInventory,
            &crate::movement::MotionFeedback,
        )>()
        .single(world)
    else {
        return Vec2::ZERO;
    };
    let direction = (target - player.eye(pose)).normalize_or_zero();
    let yaw = (-direction.x).atan2(-direction.z);
    let pitch = direction
        .y
        .asin()
        .clamp(-85_f32.to_radians(), 85_f32.to_radians());
    let (view_yaw, view_pitch, _) = feedback.aim_rotation(player).to_euler(EulerRot::YXZ);
    let dy = (yaw - view_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    let dp = pitch - view_pitch;
    let game = world.resource::<crate::assets::GameDefinition>();
    let settings = world.resource::<crate::input::ControlSettings>();
    let hip = game.tuning.mouse_sensitivity * settings.sensitivity;
    let ads = game.tuning.ads_mouse_sensitivity * settings.ads_sensitivity;
    let sensitivity = hip + (ads - hip) * inventory.ads;
    let maximum = std::f32::consts::FRAC_PI_2 / 60.;
    Vec2::new(
        -dy.clamp(-maximum, maximum) / sensitivity,
        -dp.clamp(-maximum, maximum) / sensitivity * if settings.invert_mouse_y { -1. } else { 1. },
    )
}

pub(super) fn protect_player(
    controller: Res<Controller>,
    players: Query<Entity, With<Player>>,
    mut queue: ResMut<crate::damage::DamageQueue>,
    mut commands: Commands,
) {
    if controller.owns_input()
        && queue.0.iter().any(|impact| {
            players.contains(impact.target)
                && matches!(impact.source, crate::damage::ImpactSource::OutOfBounds)
        })
    {
        commands.queue(|world: &mut World| {
            fail(world, "Player entered an out-of-bounds volume".into())
        });
    }
    if controller.god && controller.owns_input() {
        queue.0.retain(|impact| !players.contains(impact.target));
    }
}
