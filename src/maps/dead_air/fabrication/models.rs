//! Scene attachments only. Native props below stand in for unfinished art.
//! Blender exports live in src/maps/dead_air/art/ and use metre units.
//! A bench has its origin at the deck centre, parts at the mounting plane.
use super::*;
use crate::assets::{GameDefinition, native_scene};
use bevy::world_serialization::WorldAssetRoot;
use std::f32::consts::FRAC_PI_2;

#[derive(Component)]
struct Socket(usize);

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        hardware.after(setup).in_set(SessionSetup::World),
    )
    .add_systems(Update, show_collected.run_if(in_state(GameState::Playing)));
}

fn stand_in(
    game: &GameDefinition,
    server: &AssetServer,
    model: &'static str,
) -> (Name, WorldAssetRoot) {
    let scene =
        native_scene(game, model).unwrap_or_else(|| panic!("missing workshop prop {model}"));
    (
        Name::new(format!("Workshop placeholder / {model}")),
        WorldAssetRoot(server.load(scene.clone())),
    )
}

// Proxy mounts account for the individual origins in the local Origins export.
// The scene loader already normalizes inches to metres.
fn part_mount(kind: Kind, index: usize) -> (&'static str, Transform) {
    let (name, size, x, y, z) = match (kind, index) {
        (Kind::Shaker, 0) => ("veh_t6_dlc_oldwest_wagon_wheel", 0.38, 0., 0.238, 0.),
        (Kind::Shaker, 1) => ("veh_t6_dlc_zm_quad_piece_engine", 1., 0., 0.198, 0.),
        (Kind::Shaker, 2) => ("p6_zm_tm_copper_spool_large", 0.22, 0., 0.167, 0.),
        (Kind::Lifeline, 0) => ("p6_zm_tm_pipe_valve", 0.39, 0.119, 0.106, 0.),
        (Kind::Lifeline, 1) => ("p6_zm_tm_large_bottle", 1., 0., 0., 0.),
        (Kind::Lifeline, 2) => ("p6_zm_tm_rotary_switch", 2.6, 0., 0.19, -0.088),
        _ => unreachable!(),
    };
    (
        name,
        Transform::from_xyz(x, y, z).with_scale(Vec3::splat(size)),
    )
}

fn hardware(
    mut commands: Commands,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    benches: Query<(Entity, &Bench)>,
    parts: Query<(Entity, &Part)>,
    devices: Query<(Entity, &Device)>,
) {
    let stock = |name| stand_in(&game, &server, name);
    for (entity, bench) in &benches {
        // The table matches the width, height and depth of the existing collider.
        commands.spawn((
            ChildOf(entity),
            stock("p6_zm_work_bench"),
            Transform::from_xyz(0., -1.24, -0.13)
                .with_rotation(Quat::from_rotation_y(FRAC_PI_2))
                .with_scale(Vec3::new(0.9125, 0.868, 0.875)),
        ));
        for (pickup, item) in parts.iter().filter(|(_, item)| item.bench == entity) {
            let index = item.index;
            let (model, mount) = part_mount(bench.kind, index);
            let (name, scene) = stock(model);
            commands.spawn((
                ChildOf(pickup),
                stock("p6_zm_tm_barrel_green_dirty"),
                Transform::from_xyz(0., -1.27, 0.21).with_scale(Vec3::splat(0.96)),
            ));
            commands.spawn((
                ChildOf(pickup),
                name.clone(),
                scene.clone(),
                Transform::from_xyz(0., -0.195, 0.21).mul_transform(mount),
            ));
            commands.spawn((
                ChildOf(entity),
                Socket(index),
                name,
                scene,
                Visibility::Hidden,
                Transform::from_xyz((index as f32 - 1.) * 0.56, -0.27, -0.13).mul_transform(mount),
            ));
        }
    }
    for (entity, device) in &devices {
        let (model, size, y) = match device.0 {
            Kind::Shaker => ("p6_zm_tm_diesel_machine", 0.56, 0.),
            Kind::Lifeline => ("p6_zm_tm_pump_tank_02", 0.267, 0.06),
        };
        commands.spawn((
            ChildOf(entity),
            stock(model),
            Transform::from_xyz(0., y, 0.).with_scale(Vec3::splat(size)),
        ));
    }
}

fn show_collected(
    benches: Query<&Bench, Changed<Bench>>,
    mut sockets: Query<(&ChildOf, &Socket, &mut Visibility)>,
) {
    for (owner, socket, mut visible) in &mut sockets {
        if let Ok(bench) = benches.get(owner.parent())
            && bench.parts & (1 << socket.0) != 0
        {
            *visible = Visibility::Inherited;
        }
    }
}
