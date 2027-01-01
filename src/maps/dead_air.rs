//! Station 09. The same deck plan drives the set, collision and walker lanes.
pub(crate) mod broadcast;
pub(crate) mod bulkheads;
pub(crate) mod carrier;
mod catwalks;
pub(crate) mod crew;
pub(crate) mod cast;
pub(crate) mod fabrication;
pub(crate) mod foley;
pub(crate) mod frequencies;
mod lockers;
pub(crate) mod pulse;
pub(crate) mod salvage;
pub(crate) mod soundtrack;
pub(crate) mod stage;
mod theatre;
pub(crate) mod voice;
mod ward;
mod wings;

use super::MapId;
use crate::{
    GameState,
    access::{ActorSpawnerDefinition, SpawnDefinition},
    assets::{GameDefinition, MapRoot, WorldCollider, WorldContents, world_collision_layers},
    movement::physics::SurfaceFlags,
    origins::{
        ContentId, InteractionAction, InteractionId, InteractionPlacement, NavigationLink,
        NavigationNode, PerkId, Placement, PlacementId, Traversal, WeaponId, ZoneDefinition,
        ZoneId,
    },
    session::SessionSetup,
    stations::{BOX_WEAPONS, BoxVisual, Site, Station, StationLayout},
    weapons::dead_air::{RELAY, SIREN, UNDERTOW},
};
use avian3d::prelude::{Collider, RigidBody};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

const fn deck(x: f32, z: f32) -> Vec3 {
    Vec3::new(x, 0., z)
}

const BUILDINGS: [Vec3; 4] = [
    deck(-11., -9.),
    deck(11., -9.),
    deck(-11., 9.),
    deck(11., 9.),
];
const CARGO: [Vec3; 6] = [
    deck(-18., 0.),
    deck(18., 0.),
    deck(-6., -15.),
    deck(6., -15.),
    deck(-6., 15.),
    deck(6., 15.),
];
const RELAYS: [Vec3; 3] = [deck(-19., -10.), deck(0., -16.), deck(19., -10.)];
const CONSOLE: Vec3 = deck(0., 3.2);
const PACK: Vec3 = deck(0., -3.1);
const BOX_SIZE: Vec3 = Vec3::new(2.2, 0.72, 1.0);
const BOXES: [Vec3; 5] = [
    deck(20.5, 18.9),
    deck(-20.5, 18.9),
    deck(10., -18.9),
    Vec3::new(-42., wings::RISE, 18.9),
    Vec3::new(42., -wings::RISE, 18.9),
];
const PERKS: [(&str, Vec3, f32); 5] = [
    ("perk.quick_revive", deck(-11., 12.2), 0.),
    ("perk.speed_cola", deck(11., 12.2), 0.),
    ("perk.juggernog", deck(-11., -12.2), PI),
    ("perk.stamin_up", deck(11., -12.2), PI),
    ("perk.mule_kick", deck(23., 4.), -FRAC_PI_2),
];

pub(crate) fn install_poster(app: &mut App) {
    bevy::asset::embedded_asset!(app, "dead_air/poster.png");
}

pub(crate) fn poster(server: &AssetServer) -> ImageNode {
    ImageNode::new(bevy::asset::load_embedded_asset!(
        server,
        "dead_air/poster.png"
    ))
}

// Network survival starts in Playing. The host owns waves and purchases,
// and clients construct the same visual shell without any solo systems.
pub(crate) fn install_coop(app: &mut App) {
    stage::install(app);
    cast::install(app);
    foley::install(app, true);
    voice::embed(app);
    crew::install_coop(app);
    broadcast::install_set(app);
    app.insert_resource(broadcast::Signal::Tuning([0; 3]))
        .add_systems(Startup, (stage::assemble, catwalks::build, coop_pack));
}

fn coop_pack(mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>) {
    let model = crate::assets::native_scene(&game, "p6_zm_tm_packapunch")
        .expect("Dead Air Pack-a-Punch model");
    commands.spawn((
        bevy::world_serialization::WorldAssetRoot(server.load(model.clone())),
        Transform::from_translation(PACK).with_rotation(Quat::from_rotation_y(PI)),
        Visibility::Inherited,
    ));
}

pub(super) fn install(app: &mut App) {
    install_poster(app);
    stage::install(app);
    cast::install(app);
    crew::install(app);
    bulkheads::install(app);
    carrier::install(app);
    fabrication::install(app);
    frequencies::install(app);
    salvage::install(app);
    soundtrack::install(app);
    voice::install(app);
    foley::install(app, false);
    broadcast::install(app);
    pulse::install(app);
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        app.add_systems(
            OnEnter(GameState::StartingSession),
            catwalks::build.in_set(SessionSetup::World),
        );
    }
    app.add_plugins(crate::weapons::dead_air::Plugin)
        .add_systems(
            Update,
            box_collision
                .after(crate::stations::present_boxes)
                .run_if(in_state(GameState::Playing)),
        );
}

pub(crate) fn configure(game: &mut GameDefinition) {
    game.map = MapId::DeadAir;
    game.spawn = [0., 0.04, 14.];
    // The first crewman still has to rise and walk down a lane after this.
    game.rounds.initial_spawn_seconds = 4.;
    game.yaw = 0.;
    game.spawn_points = vec![game.spawn];
    game.waypoints.clear();
    game.survey_views.clear();
    game.additional_scenes.clear();
    game.navigation_zones.clear();
    game.environment = default();
    game.audio.emitters = [
        ("amb_weather_2d_rain_outdoor", [0., 0., 0.]),
        ("amb_robot_fans", [-19., 1.5, -10.]),
        ("zmb_sq_electric_pillar", [0., 3., 0.]),
        ("amb_light_md", [42., 0.8, -5.]),
    ]
    .into_iter()
    .map(|(alias, position)| crate::audio::EmitterDefinition {
        alias: alias.into(),
        position,
    })
    .collect();
    game.access = default();
    game.generator_crystals = None;
    game.stations = Some(StationLayout {
        boxes: BOXES
            .into_iter()
            .map(|p| Site {
                position: p.to_array(),
                yaw: if p.z > 0. { PI } else { 0. },
            })
            .collect(),
        pack: Site {
            position: PACK.to_array(),
            yaw: PI,
        },
        weapons: BOX_WEAPONS
            .iter()
            .map(|id| WeaponId(format!("weapon.{id}")))
            .chain([RELAY, SIREN, UNDERTOW].map(|id| WeaponId(id.into())))
            .chain(lockers::racks().map(|rack| WeaponId(rack.weapon.into())))
            .collect(),
    });
    crate::weapons::dead_air::install(game);

    let zone = ZoneId("zone.station_09".into());
    let content = &mut game.content;
    content.zones = vec![ZoneDefinition {
        id: zone.clone(),
        initially_open: true,
    }];
    content.zone_connections.clear();
    content.barriers.clear();
    content.generators.clear();
    content.placements.clear();
    content.interactions.clear();
    for perk in &mut content.perks {
        perk.generator = None;
        perk.bump_trigger = None;
    }
    let mut place = |id: &str, position: Vec3, yaw: f32, action| {
        let placement = PlacementId(format!("placement.{id}"));
        content.placements.push(Placement {
            id: placement.clone(),
            definition: ContentId(id.into()),
            position: position.to_array(),
            yaw,
            zone: zone.clone(),
        });
        content.interactions.push(InteractionPlacement {
            id: InteractionId(format!("interaction.{id}")),
            placement,
            action,
            reach: 2.1,
            hold_seconds: 0.2,
            hidden_prompt: false,
            source_trigger: None,
            generator: None,
        });
    };
    for (id, point, yaw) in PERKS.into_iter().chain(frequencies::sites()) {
        place(
            id,
            point,
            yaw,
            InteractionAction::Perk {
                perk: PerkId(id.into()),
            },
        );
    }
    for (station, (id, price)) in BUILDINGS.into_iter().zip([
        (RELAY, 2750),
        (SIREN, 3250),
        ("weapon.m14_zm", 500),
        ("weapon.mp40_zm", 1300),
    ]) {
        let side = station.x.signum();
        place(
            id,
            Vec3::new(side * 7.75, 1.36, station.z),
            -side * FRAC_PI_2,
            InteractionAction::Weapon {
                weapon: WeaponId(id.into()),
                price,
                ammo_price: None,
            },
        );
    }

    place(
        UNDERTOW,
        catwalks::HARPOON,
        PI,
        InteractionAction::Weapon {
            weapon: WeaponId(UNDERTOW.into()),
            price: 4000,
            ammo_price: None,
        },
    );

    for (side, id, price) in [
        (-1., "weapon.thompson_zm", 1500),
        (1., "weapon.galil_zm", 2000),
    ] {
        place(
            id,
            Vec3::new(49.95 * side, 1.36 - side * wings::RISE, -6.),
            side * FRAC_PI_2,
            InteractionAction::Weapon {
                weapon: WeaponId(id.into()),
                price,
                ammo_price: None,
            },
        );
    }

    for rack in lockers::racks() {
        place(
            rack.weapon,
            rack.mount(),
            if rack.outward() == Vec3::Z { 0. } else { PI },
            InteractionAction::Weapon {
                weapon: WeaponId(rack.weapon.into()),
                price: rack.price,
                ammo_price: None,
            },
        );
    }

    // Choose a cast member independently from the open riser, as in native rounds.
    for actor in content.enemies.iter_mut().filter(|e| e.family == "german") {
        // The face is a separate part on j_spine4. Only replace the hat.
        actor.parts.retain(|part| part.socket != "j_head");
        if game
            .access
            .spawners
            .iter()
            .any(|s| s.archetype == actor.archetype)
        {
            continue;
        }
        game.access.spawners.push(ActorSpawnerDefinition {
            id: format!("station.{}", actor.archetype),
            archetype: actor.archetype.clone(),
            position: [0., -4., 0.],
            yaw: 0.,
            desired_origin: None,
        });
    }
    for side in [-1., 1.] {
        for point in [
            deck(side * 22.5, -16.5),
            deck(side * 22.5, -4.5),
            deck(side * 21., 10.5),
            deck(side * 18., 18.),
            deck(side * 3., 18.),
            deck(side * 16.5, -18.),
            deck(side * 3., -12.),
            deck(side * 15., 4.5),
            deck(side * 6., -4.5),
            deck(side * 27., 0.),
            deck(side * 30., 15.),
            deck(side * 30., -15.),
            deck(side * 42., 7.5),
            deck(side * 42., -7.5),
            deck(side * 52.5, -13.5),
            deck(side * 52.5, 13.5),
            // Local approaches to the transmitter, stern and outside yards.
            deck(side * 4.5, 6.),
            deck(side * 6., 1.5),
            deck(side * 12., 15.),
            deck(side * 9., 18.),
            deck(side * 42., -16.5),
            deck(side * 42., 16.5),
            deck(side * 52.5, 0.),
        ] {
            game.access.spawns.push(SpawnDefinition {
                id: format!("riser.{}", game.access.spawns.len()),
                zone: zone.clone(),
                position: (catwalks::lane(point).unwrap() + Vec3::Y * 0.04).to_array(),
                yaw: point.z.atan2(-point.x),
                rising: true,
                falling: false,
                find_flesh: true,
                desired_origin: None,
            });
        }
    }
    routes(content, zone);
    frequencies::configure(game);
    salvage::configure(game);
    bulkheads::configure(game);
    soundtrack::configure(game);
    voice::configure(game);
    cast::configure(game);
}

// All three sections share one open zone. Start with local walks and spread
// to adjacent lanes as runners arrive, inside the ordinary actor retire radius.
pub(crate) fn nearby_riser(player: Vec3, spawn: Vec3, round: u32) -> bool {
    let range = 18. + 1.5 * round.saturating_sub(1).min(8) as f32;
    (36.0..=range * range).contains(&player.xz().distance_squared(spawn.xz()))
        && !catwalks::across_shutters(player, spawn)
}

fn structures() -> impl Iterator<Item = (Vec3, Vec3)> {
    [
        (Vec3::ZERO, Vec3::new(5., 5.2, 5.)),
        (CONSOLE, Vec3::new(0.6, 1.05, 0.6)),
        (PACK, Vec3::new(2.6, 2.1, 1.)),
    ]
    .into_iter()
    .chain(BUILDINGS.map(|p| (p, Vec3::new(6., 4.6, 5.))))
    .chain(CARGO.map(|p| (p, Vec3::new(3., 1.65, 2.))))
    .chain(RELAYS.map(|p| (p, Vec3::new(0.6, 2.2, 0.6))))
    .chain([-1., 1.].into_iter().flat_map(wings::obstacles))
}

pub(crate) fn collision(commands: &mut Commands) {
    let mut solid = |center: Vec3, size: Vec3, contents: u32| {
        commands.spawn((
            MapRoot,
            WorldCollider,
            WorldContents(contents),
            world_collision_layers(contents),
            SurfaceFlags(13 << 20), // metal
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(center),
        ));
    };
    solid(Vec3::NEG_Y * 0.5, Vec3::new(48., 1., 40.), 1);
    // Clip only actors above the rail so shots pass out over the ocean.
    for (y, height, contents) in [(0.56, 1.12, 1), (2.16, 2.08, 0x30000)] {
        for sign in [-1., 1.] {
            let wing_y = y - sign * wings::RISE;
            solid(
                Vec3::new(sign * (wings::EDGE - 0.08), wing_y, 0.),
                Vec3::new(0.24, height, 40.),
                contents,
            );
            for z in [-19.92, 19.92] {
                solid(
                    Vec3::new(sign * 42., wing_y, z),
                    Vec3::new(24., height, 0.24),
                    contents,
                );
            }
            solid(
                Vec3::new(0., y, sign * 19.92),
                Vec3::new(48., height, 0.24),
                contents,
            );
        }
    }
    solid(
        Vec3::new(0., 4.7, 19.92),
        Vec3::new(33., 3.2, 0.24),
        0x30000,
    );
    for side in [-1., 1.] {
        solid(
            Vec3::new(42. * side, -side * wings::RISE - 0.5, 0.),
            Vec3::new(24., 1., 40.),
            1,
        );
    }
    for (base, size) in structures().chain([-1., 1.].into_iter().flat_map(wings::overhead)) {
        solid(base + Vec3::Y * (size.y / 2.), size, 1);
    }
    for side in [-1., 1.] {
        for (z, width, lower, upper, contents) in [
            (0., 40., -1., 0., 1),
            (-19.92, 0.24, 0., 1.12, 1),
            (19.92, 0.24, 0., 1.12, 1),
            (-19.92, 0.24, 1.12, 3.2, 0x30000),
            (19.92, 0.24, 1.12, 3.2, 0x30000),
        ] {
            let hull = wings::incline(side, z, width, lower, upper);
            commands.spawn((
                MapRoot,
                WorldCollider,
                WorldContents(contents),
                world_collision_layers(contents),
                SurfaceFlags(13 << 20),
                RigidBody::Static,
                Collider::convex_hull(&hull).expect("graded approach"),
                Transform::IDENTITY,
            ));
        }
    }
    catwalks::collision(commands);
}

// Keep the crate solid only while it is at this site. During Fire Sale
// someone can already be standing on a previously empty pad.
fn box_collision(
    mut commands: Commands,
    boxes: Query<(&ChildOf, &Visibility), With<BoxVisual>>,
    sites: Query<(&Transform, Has<Collider>), With<Station>>,
    players: Query<&Transform, With<crate::player::Player>>,
) {
    for (parent, visibility) in &boxes {
        let site = parent.parent();
        let Ok((pose, solid)) = sites.get(site) else {
            continue;
        };
        if *visibility == Visibility::Hidden {
            if solid {
                commands.entity(site).remove::<(Collider, RigidBody)>();
            }
        } else if !solid
            && !players.iter().any(|p| {
                (p.translation - pose.translation)
                    .xz()
                    .abs()
                    .cmple(BOX_SIZE.xz() * 0.5 + Vec2::splat(0.5))
                    .all()
            })
        {
            commands.entity(site).insert((
                RigidBody::Static,
                world_collision_layers(1),
                Collider::compound(vec![(
                    Vec3::Y * BOX_SIZE.y * 0.5,
                    Quat::IDENTITY,
                    Collider::cuboid(BOX_SIZE.x, BOX_SIZE.y, BOX_SIZE.z),
                )]),
            ));
        }
    }
}

fn routes(content: &mut crate::origins::ContentCatalog, zone: ZoneId) {
    // Leave room for the walker hull on both sides of every edge. Perks
    // install their own colliders. Keep lanes clear of all box locations,
    // including the two empty pads that come online during Fire Sale.
    let obstacles: Vec<_> = structures()
        .chain(PERKS.map(|(_, p, _)| (p, Vec3::splat(1.55))))
        .chain(frequencies::obstacles())
        .chain(BOXES.map(|p| (p, BOX_SIZE)))
        .map(|(p, size)| (p.xz(), size.xz() * 0.5 + Vec2::splat(0.55)))
        .collect();
    let clear = |p: Vec2| {
        !obstacles
            .iter()
            .any(|(center, bounds)| (p - center).abs().cmple(*bounds).all())
    };
    let mut grid = std::collections::BTreeMap::new();
    content.navigation_nodes.clear();
    content.navigation_links.clear();
    for x in -35..=35 {
        for z in -12..=12 {
            let Some(point) = catwalks::lane(deck(x as f32 * 1.5, z as f32 * 1.5)) else {
                continue;
            };
            if !clear(point.xz()) {
                continue;
            }
            let id = ContentId(format!("node.{x}.{z}"));
            content.navigation_nodes.push(NavigationNode {
                id: id.clone(),
                position: point.to_array(),
                zone: zone.clone(),
                native: None,
            });
            grid.insert((x, z), id);
        }
    }
    for (&(x, z), from) in &grid {
        for dx in -1..=1 {
            for dz in -1..=1 {
                if (dx == 0 && dz == 0)
                    || !grid.contains_key(&(x + dx, z))
                    || !grid.contains_key(&(x, z + dz))
                {
                    continue;
                }
                let Some(to) = grid.get(&(x + dx, z + dz)) else {
                    continue;
                };
                content.navigation_links.push(NavigationLink {
                    id: ContentId(format!("{}.{}", from.0, to.0)),
                    from: from.clone(),
                    to: to.clone(),
                    traversal: Traversal::Walk,
                    cost: None,
                    connection: None,
                    blockers: vec![],
                    source_animation: None,
                    negotiation: None,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        access::ZoneAccess,
        gameplay::{Session, Zombie},
        navigation::{self, Navigation},
        player::Player,
        rounds::{self, RoundEvidence},
        test_support,
    };
    use bevy::ecs::system::RunSystemOnce;

    fn game() -> GameDefinition {
        let mut game = test_support::armed_game();
        game.content.enemies = test_support::ACTORS.enemies.clone();
        configure(&mut game);
        game
    }

    #[test]
    fn deck_replaces_the_donor_and_has_a_complete_loadout() {
        let game = game();
        assert!(game.environment.brush_entities.is_empty());
        assert_eq!(game.access.doors.len(), 4);
        assert!(game.content.generators.is_empty());
        let inventory = crate::player::starting_weapons(&game);
        assert_eq!(inventory.active().unwrap().definition.0, "weapon.c96_zm");
        let mut affordable = false;
        for item in &game.content.interactions {
            let placement = game.content.placement(&item.placement).unwrap();
            assert_eq!(placement.zone, game.content.zones[0].id);
            match &item.action {
                InteractionAction::Weapon { weapon, price, .. } => {
                    let w = game.content.weapon(weapon).unwrap();
                    assert!(w.pickup.is_some());
                    assert!(game.content.weapon(w.upgraded.as_ref().unwrap()).is_some());
                    affordable |= *price <= Session::default().points;
                }
                InteractionAction::Perk { perk } => {
                    let p = game.content.perk(perk).unwrap();
                    assert!(
                        p.generator.is_none()
                            && (p.presentation.is_some()
                                || (p.machine_shape.is_some() && frequencies::is_custom(&p.id)))
                    );
                }
                InteractionAction::Door { connection, .. } => {
                    assert!(connection.0.starts_with("station."))
                }
                _ => panic!("Donor interaction"),
            }
        }
        assert!(affordable);
        let layout = game.stations.as_ref().unwrap();
        assert!(layout.boxes.len() > 1);
        for id in &layout.weapons {
            assert!(game.content.weapon(id).is_some(), "{id:?}");
        }
    }

    #[test]
    fn every_walker_lane_connects_to_spawn_and_clears_solid_cover() {
        let game = game();
        let mut adjacency = std::collections::HashMap::new();
        let nodes: std::collections::HashMap<_, _> = game
            .content
            .navigation_nodes
            .iter()
            .map(|node| (&node.id, Vec3::from_array(node.position)))
            .collect();
        for link in &game.content.navigation_links {
            adjacency
                .entry(&link.from)
                .or_insert_with(Vec::new)
                .push(&link.to);
            let a = nodes[&link.from];
            let b = nodes[&link.to];
            assert!(
                (a.y - b.y).abs() < 0.61,
                "discontinuous walkway {a:?} -> {b:?}"
            );
            for (center, size) in structures() {
                // Segment bounding rectangle, expanded for a standing walker.
                let d = (a.lerp(b, 0.5) - center).xz().abs();
                let extents = (size + (b - a).abs()).xz() * 0.5 + Vec2::splat(0.39);
                assert!(!d.cmple(extents).all(), "blocked lane {a:?} -> {b:?}");
            }
        }
        let start = ContentId("node.0.9".to_owned());
        let mut pending = vec![&start];
        let mut visited = std::collections::HashSet::new();
        while let Some(node) = pending.pop() {
            if visited.insert(node) {
                pending.extend(adjacency[node].iter().copied());
            }
        }
        assert_eq!(visited.len(), nodes.len());
        for spawn in &game.access.spawns {
            let position = Vec3::from_array(spawn.position);
            assert!(
                nodes.values().any(|p| p.distance(position) < 0.05),
                "{}",
                spawn.id
            );
        }
    }

    #[test]
    fn a_fire_sale_cannot_trap_a_player_on_a_box_pad() {
        let mut world = World::new();
        let pose = Transform::from_translation(BOXES[1]);
        let player = world
            .spawn((test_support::standing_player(1.8, 1.53), pose))
            .id();
        let site = world.spawn((Station::Box(1), pose)).id();
        let model = world
            .spawn((BoxVisual::new(1), ChildOf(site), Visibility::Inherited))
            .id();
        world.run_system_once(box_collision).unwrap();
        assert!(world.get::<Collider>(site).is_none());
        world.get_mut::<Transform>(player).unwrap().translation = Vec3::ZERO;
        world.run_system_once(box_collision).unwrap();
        assert!(world.get::<Collider>(site).is_some());
        world.entity_mut(model).insert(Visibility::Hidden);
        world.run_system_once(box_collision).unwrap();
        assert!(world.get::<Collider>(site).is_none());
    }

    #[test]
    fn both_venues_have_continuous_floors_and_four_clear_exits() {
        use avian3d::prelude::SpatialQuery;
        let mut app = test_support::fixed_physics_app();
        app.world_mut()
            .run_system_once(|mut commands: Commands| collision(&mut commands))
            .unwrap();
        app.update();
        app.update();
        app.world_mut()
            .run_system_once(|query: SpatialQuery| {
                let solids = crate::environment::solids([]);
                for side in [-1., 1.] {
                    // Walk the full axis from the original deck through the front
                    // and rear doors to the fuse rail, then cross both side exits.
                    for i in 0..=120 {
                        let x = side * (23. + i as f32 * 0.25);
                        let point = Vec3::new(x, wings::floor(x), 0.);
                        let hit = query
                            .cast_ray(point + Vec3::Y * 2., Dir3::NEG_Y, 3., false, &solids)
                            .unwrap();
                        assert!(
                            (hit.distance - 2.).abs() < 0.01 && hit.normal.y > 0.9,
                            "bad floor at {point:?}"
                        );
                    }
                    let center = Vec3::new(42. * side, 1.6 - side * wings::RISE, 0.);
                    for dir in [Dir3::X, Dir3::NEG_X, Dir3::Z, Dir3::NEG_Z] {
                        let reach = if dir.x == 0. { 17. } else { 11. };
                        assert!(
                            query.cast_ray(center, dir, reach, true, &solids).is_none(),
                            "blocked door {center:?} {dir:?}"
                        );
                    }
                    let ceiling = query.cast_ray(center, Dir3::Y, 6., false, &solids).unwrap();
                    assert!((ceiling.distance - 4.4).abs() < 0.01);
                }
            })
            .unwrap();
    }

    #[test]
    fn the_deck_leaves_a_clear_use_ray_to_every_station() {
        use crate::interactions::{InteractionSearch, perk_use_point};
        use avian3d::prelude::SpatialQuery;

        let mut app = test_support::fixed_physics_app();
        app.insert_resource(game());
        app.world_mut()
            .run_system_once(|mut commands: Commands| collision(&mut commands))
            .unwrap();
        app.update();
        app.update();
        app.world_mut()
            .run_system_once(|game: Res<GameDefinition>, query: SpatialQuery| {
                // Sample the full ramp run and the weapon gallery, not just
                // the navigation endpoints at the two landings.
                for i in -70..=70 {
                    let x = i as f32 * 0.25;
                    let floor = query
                        .cast_ray(
                            Vec3::new(x, 5., 18.),
                            Dir3::NEG_Y,
                            6.,
                            false,
                            &crate::environment::solids([]),
                        )
                        .unwrap();
                    assert!(floor.normal.y > 0.9, "steep approach at {x}");
                    assert!(
                        (5. - floor.distance - catwalks::height(x)).abs() < 0.01,
                        "step at {x}"
                    );
                }
                let mut search = InteractionSearch::default();
                let mut check = |target: Vec3, front: Vec3, reach: f32| {
                    let approach = target + 1.3 * front;
                    let floor = catwalks::lane(approach.with_y(0.)).unwrap_or_default().y;
                    search.eye = approach.with_y(floor + 1.53);
                    search.forward = (target - search.eye).normalize();
                    assert!(
                        search.visible(&query, target, reach, 0.85, 0.12).is_some(),
                        "blocked station at {target:?}"
                    );
                };
                for item in &game.content.interactions {
                    let p = game.content.placement(&item.placement).unwrap();
                    let pose = Transform::from_translation(Vec3::from_array(p.position))
                        .with_rotation(Quat::from_rotation_y(p.yaw));
                    let target = match item.action {
                        InteractionAction::Perk { .. } => perk_use_point(&pose),
                        _ => pose.translation,
                    };
                    check(target, *pose.back(), item.reach);
                }
                check(catwalks::PULSE, Vec3::NEG_Z, 2.);
                for (fuse, normal) in pulse::FUSES
                    .into_iter()
                    .zip([Vec3::X, Vec3::NEG_X, Vec3::Z])
                {
                    check(fuse, normal, 2.);
                }
                check(CONSOLE + Vec3::Y * 1.2, Vec3::Z, 2.);
                check(
                    PACK + Quat::from_rotation_y(PI) * crate::stations::pack_tray(game.map),
                    Vec3::NEG_Z,
                    2.2,
                );
                for p in BOXES {
                    check(p + 0.8 * Vec3::Y, -p.z.signum() * Vec3::Z, 2.2);
                }
            })
            .unwrap();
    }

    #[test]
    fn local_risers_cover_the_deck_without_crossing_the_stern_wall() {
        let game = game();
        let start = Vec3::from_array(game.spawn);
        assert!(!nearby_riser(start, deck(9., 18.), 1));
        assert!(!nearby_riser(start, deck(42., 7.5), 20));
        for node in &game.content.navigation_nodes {
            let p = Vec3::from_array(node.position);
            let sites = game
                .access
                .spawns
                .iter()
                .filter(|s| nearby_riser(p, Vec3::from_array(s.position), 1))
                .count();
            assert!(sites >= 2, "only {sites} local risers at {p:?}");
        }
    }

    #[test]
    fn first_wave_spawns_on_the_deck_and_advances() {
        let game = game();
        let mut access = ZoneAccess::initial(&game.content);
        access.active.clone_from(&access.reachable);
        let player = Player::standing(&game.tuning, game.yaw);
        let pose = Transform::from_translation(
            Vec3::from_array(game.spawn) + Vec3::Y * player.height * 0.5,
        );
        let count = game.rounds.population(1);
        let mut app = test_support::fixed_physics_app();
        app.insert_resource(game)
            .insert_resource(access)
            .insert_resource(Session {
                pending: count,
                ..default()
            })
            .init_resource::<crate::session::SessionId>()
            .init_resource::<Navigation>()
            .init_resource::<rounds::Population>()
            .init_resource::<RoundEvidence>()
            .init_resource::<crate::generators::Generators>()
            .init_resource::<crate::quests::MainQuest>()
            .init_resource::<crate::panzer::PanzerWaves>()
            .init_resource::<crate::robots::Robots>()
            .add_message::<rounds::RoundStarted>()
            .add_message::<rounds::RoundEnding>();
        let world = app.world_mut();
        world
            .run_system_once(|mut commands: Commands| collision(&mut commands))
            .unwrap();
        world.run_system_once(navigation::reset).unwrap();
        world.run_system_once(navigation::refresh).unwrap();
        world.spawn((player, pose));
        app.update();
        app.update();
        let world = app.world_mut();
        let mut wave = Schedule::default();
        wave.add_systems(rounds::advance);
        for _ in 0..40 {
            world
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs(10));
            wave.run(world);
            if world.resource::<Session>().pending == 0 {
                break;
            }
        }
        let actors: Vec<_> = world
            .query_filtered::<(Entity, &Transform), With<Zombie>>()
            .iter(world)
            .map(|(e, t)| (e, t.translation))
            .collect();
        assert_eq!(
            actors.len(),
            count as usize,
            "{}",
            world.resource::<RoundEvidence>().last_rejection
        );
        for (actor, point) in actors {
            let floor = catwalks::lane(point.with_y(0.)).unwrap().y;
            assert!(point.y > floor && point.y < floor + 2.);
            world.despawn(actor);
        }
        wave.run(world);
        assert_eq!(world.resource::<Session>().round, 2);
    }
}
