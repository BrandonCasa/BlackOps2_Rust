//! Opt-in fixed-tick history for rides and player launches between BRP calls.
use super::Controller;
use crate::{
    GameState,
    maps::DeviceLaunch,
    movement::platforms::{MovingPlatform, PlatformSupport},
    player::Player,
};
use bevy::prelude::*;
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Resource, Default)]
struct Trace {
    session: Option<u64>,
    active: bool,
    rows: VecDeque<Value>,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Trace>()
        .add_systems(FixedLast, record.run_if(in_state(GameState::Playing)));
}

fn record(
    controller: Res<Controller>,
    mut trace: ResMut<Trace>,
    mut launches: MessageReader<DeviceLaunch>,
    players: Query<(Entity, &Player, &Transform, &PlatformSupport)>,
    platforms: Query<&Transform, With<MovingPlatform>>,
) {
    if trace.session != controller.session {
        *trace = Trace {
            session: controller.session,
            ..default()
        };
    }
    let (Some(_), Ok((owner, player, pose, support))) = (trace.session, players.single()) else {
        launches.clear();
        return;
    };
    let launch = launches
        .read()
        .find(|event| event.actor == owner)
        .map(|event| json!({"device":event.device.to_bits(),"velocity":event.velocity.to_array()}));
    // Retain the first tick back on stationary ground too. This catches
    // landing or an interruption in support even at accelerated frame rates.
    let active = support.entity.is_some() || !player.grounded || launch.is_some();
    let keep = active || trace.active;
    trace.active = active;
    if !keep {
        return;
    }
    let platform = support.entity.and_then(|id| platforms.get(id).ok());
    let feet = pose.translation - Vec3::Y * player.height * 0.5;
    if trace.rows.len() == 512 {
        trace.rows.pop_front();
    }
    trace.rows.push_back(json!({
        "tick":controller.tick, "owner":owner.to_bits(),
        "feet":feet.to_array(), "velocity":player.velocity.to_array(), "grounded":player.grounded,
        "platform":support.entity.map(Entity::to_bits),
        "deck":platform.map(|t| t.translation.to_array()), "launch":launch,
    }));
}

#[test]
fn records_the_players_launch_and_landing_without_reusing_other_sessions() {
    let mut app = App::new();
    app.add_message::<DeviceLaunch>();
    install(&mut app);
    let world = app.world_mut();
    let mut controller = Controller::new(0, default(), 50, 1);
    controller.session = Some(1);
    world.insert_resource(controller);
    world.insert_resource(State::new(GameState::Playing));
    let deck = world
        .spawn((MovingPlatform, Transform::from_xyz(0., 2., 0.)))
        .id();
    let mut support = PlatformSupport::default();
    support.entity = Some(deck);
    let owner = world
        .spawn((
            crate::test_support::standing_player(1.8, 1.6),
            Transform::from_xyz(0., 2.9, 0.),
            support,
        ))
        .id();
    let step = |world: &mut World| {
        world.resource_mut::<Controller>().tick += 1;
        world.run_schedule(FixedLast);
    };
    step(world);
    world.get_mut::<PlatformSupport>(owner).unwrap().entity = None;
    world.get_mut::<Player>(owner).unwrap().grounded = false;
    for actor in [deck, owner] {
        world.write_message(DeviceLaunch {
            actor,
            device: deck,
            velocity: Vec3::Y,
        });
    }
    step(world);
    world.get_mut::<Player>(owner).unwrap().grounded = true;
    step(world);
    step(world);
    let rows = &world.resource::<Trace>().rows;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["deck"], json!([0., 2., 0.]));
    assert_eq!(rows[1]["owner"], owner.to_bits());
    assert_eq!(rows[1]["launch"]["device"], deck.to_bits());
    assert_eq!(rows[2]["grounded"], true);
    assert_eq!(rows[2]["tick"], 3);
    world.resource_mut::<Controller>().session = Some(2);
    step(world);
    assert!(world.resource::<Trace>().rows.is_empty());
}

pub(super) fn inspect(world: &World, result: &mut Value) {
    if let Some(trace) = world.get_resource::<Trace>()
        && trace.session == world.resource::<Controller>().session
    {
        result["device_trace"] = json!(trace.rows);
    }
}
