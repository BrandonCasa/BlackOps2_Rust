//! Scene attachments only. Native props below stand in for unfinished art.
//! Blender exports live in src/maps/dead_air/art/ and use metre units.
//! A bench has its origin at the deck centre, parts at the mounting plane.
use super::*;
use crate::assets::{GameDefinition, native_scene};
use crate::maps::dead_air::stage::{Surface, asset_surface, exports::Models};
use bevy::world_serialization::WorldAssetRoot;
#[cfg(feature = "renzora")]
use bevy::{light as bevy_light, pbr as bevy_pbr};
use bevy_light::SpotLight;
use bevy_pbr::MeshMaterial3d;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

#[derive(Component)]
struct Socket(usize);

#[derive(Component)]
struct Pending(Handle<Gltf>);

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        hardware.after(setup).in_set(SessionSetup::World),
    )
    .add_systems(
        Update,
        (fit, show_collected).run_if(in_state(GameState::Playing)),
    );
}

// Use the map's opaque forward pass so the imported PBR maps receive
// the same room reflection probe and atmospheric lighting as the deck.
fn fit(
    mut commands: Commands,
    pending: Query<(Entity, &Pending)>,
    models: Models,
    mut materials: ResMut<Assets<Surface>>,
) {
    for (entity, file) in &pending {
        let Some(draws) = models.read(&file.0) else {
            continue;
        };
        let mut paints = HashMap::new();
        for part in draws {
            let paint = paints
                .entry(part.source.id())
                .or_insert_with(|| materials.add(asset_surface(part.material, false)));
            commands.spawn((
                ChildOf(entity),
                Name::new(part.name),
                part.mesh,
                MeshMaterial3d(paint.clone()),
                part.bounds,
                part.transform,
            ));
        }
        commands.entity(entity).remove::<Pending>();
    }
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
        let deck = Transform::from_xyz(0., -1.24, -0.13);
        let center = match bench.kind {
            Kind::Shaker => {
                let root = commands
                    .spawn((
                        ChildOf(entity),
                        Name::new("Deck Shaker / service bench"),
                        Pending(server.load(concat!(
                            "embedded://",
                            env!("CARGO_PKG_NAME"),
                            "/maps/dead_air/art/deck_shaker_bench.glb"
                        ))),
                        deck,
                        Visibility::Inherited,
                    ))
                    .id();
                // The service sheet is on the negative-Z backplate. Place the
                // light below the shade, on the operator's side of the sheet.
                commands.spawn((
                    ChildOf(root),
                    SpotLight {
                        color: Color::srgb_u8(255, 201, 143),
                        intensity: 1240.,
                        range: 1.93,
                        radius: 0.09,
                        inner_angle: 0.75,
                        outer_angle: 1.33,
                        shadow_maps_enabled: true,
                        ..default()
                    },
                    Transform::from_xyz(0.052, 1.763, 0.227)
                        .looking_at(Vec3::new(0.052, 1.087, -0.047), Vec3::Z),
                ));
                // Centreline through the three roller seats in the source asset.
                deck.translation + Vec3::new(0.051, 1.024, 0.037)
            }
            Kind::Lifeline => {
                commands.spawn((
                    ChildOf(entity),
                    stock("p6_zm_work_bench"),
                    deck.with_rotation(Quat::from_rotation_y(FRAC_PI_2))
                        .with_scale(Vec3::new(0.9125, 0.868, 0.875)),
                ));
                Vec3::new(0., -0.27, -0.13)
            }
        };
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
                Transform::from_translation(center + Vec3::X * (index as f32 - 1.) * 0.56)
                    .mul_transform(mount),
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
