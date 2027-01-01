//! The two halls always have a free route through the back and north doors.
//! Opening a shortcut uses the ordinary purchase, collision and path systems.
use super::wings;
use crate::{
    GameState,
    access::{DoorDefinition, DoorProp},
    assets::ModelLoad,
    environment::{
        VolumeDefinition,
        triggers::{TriggerDefinition, TriggerShape},
    },
    gameplay::SessionEntity,
    origins::{
        ContentId, GameDefinition, InteractionAction, InteractionId, InteractionPlacement,
        Placement, PlacementId,
    },
    session::SessionSetup,
};
use bevy::prelude::*;

#[derive(Clone, Copy)]
struct Passage {
    id: &'static str,
    base: Vec3,
    normal: Vec3,
    debris: bool,
}

const PASSAGES: [Passage; 4] = [
    Passage {
        id: "station.orpheum_gates",
        base: Vec3::new(-33., wings::RISE, 0.),
        normal: Vec3::X,
        debris: false,
    },
    Passage {
        id: "station.ward_gates",
        base: Vec3::new(33., -wings::RISE, 0.),
        normal: Vec3::NEG_X,
        debris: false,
    },
    Passage {
        id: "station.orpheum_wreck",
        base: Vec3::new(-42., wings::RISE, 10.5),
        normal: Vec3::Z,
        debris: true,
    },
    Passage {
        id: "station.ward_wreck",
        base: Vec3::new(42., -wings::RISE, 10.5),
        normal: Vec3::Z,
        debris: true,
    },
];

impl Passage {
    fn price(self) -> u32 {
        if self.debris { 500 } else { 750 }
    }

    fn across(self) -> Vec3 {
        Vec3::Y.cross(self.normal)
    }

    fn yaw(self) -> f32 {
        self.normal.x.atan2(self.normal.z)
    }

    fn blocker(self) -> VolumeDefinition {
        let (height, depth) = if self.debris {
            (2.25, 0.96)
        } else {
            (3.8, 0.34)
        };
        let vertices = (0..8)
            .map(|index| {
                let sign = |bit| if index & bit == 0 { 1. } else { -1. };
                self.across() * (3. * sign(1))
                    + Vec3::Y * (height * 0.5 * sign(2))
                    + self.normal * (depth * 0.5 * sign(4))
            })
            .collect();
        VolumeDefinition {
            id: format!("block.{}", self.id),
            position: self.base + Vec3::Y * (height * 0.5),
            vertices,
            contents: 1,
            surface_flags: vec![],
        }
    }
}

pub(super) fn configure(game: &mut GameDefinition) {
    let content = &mut game.content;
    for gate in PASSAGES {
        let connection = ContentId(gate.id.into());
        game.access.doors.push(DoorDefinition {
            connection: connection.clone(),
            connections: vec![],
            debris: gate.debris,
            seconds: if gate.debris { 0.67 } else { 0.83 },
            props: vec![],
            blocks: vec![gate.blocker()],
            sound: None,
        });
        // Each doorway spans four cells. Move the row on the centre line
        // inside so no walker picks a goal embedded in a closed leaf.
        // Navigation::reset tests the resulting edges against DoorBlocker.
        for node in &mut content.navigation_nodes {
            let p = Vec3::from_array(node.position);
            let d = p - gate.base;
            if d.dot(gate.normal).abs() < 0.01 && d.dot(gate.across()).abs() < 3. {
                node.position = (p - gate.normal * 0.95).to_array();
            }
        }
        // Native use tests distance to a trigger's centre. Give both edges
        // a station as well. They share one purchase and deactivate together.
        for index in -1..=1 {
            let feet = gate.base + gate.across() * (index as f32 * 1.9);
            let key = format!("{}.{index}", gate.id);
            let trigger = format!("trigger.{key}");
            let placement = PlacementId(format!("placement.{key}"));
            let kind = if gate.debris {
                "zombie_debris"
            } else {
                "zombie_door"
            };
            game.environment.triggers.push(TriggerDefinition {
                id: trigger.clone(),
                position: feet.to_array(),
                target_position: None,
                source: [
                    ("classname".into(), "trigger_use".into()),
                    ("targetname".into(), kind.into()),
                    ("target".into(), gate.id.into()),
                ]
                .into(),
                shape: TriggerShape::Cylinder {
                    radius: 0.2,
                    height: 2.1,
                },
            });
            content.placements.push(Placement {
                id: placement.clone(),
                definition: connection.clone(),
                position: (feet + Vec3::Y * 1.4).to_array(),
                yaw: gate.yaw(),
                zone: content.zones[0].id.clone(),
            });
            content.interactions.push(InteractionPlacement {
                id: InteractionId(format!("interaction.{key}")),
                placement,
                action: InteractionAction::Door {
                    connection: connection.clone(),
                    price: gate.price(),
                },
                reach: game.tuning.use_radius,
                hold_seconds: 0.,
                hidden_prompt: false,
                source_trigger: Some(trigger),
                generator: None,
            });
        }
    }
}

pub(super) fn install(app: &mut App) {
    if app.get_sub_app(bevy::render::RenderApp).is_some() {
        app.add_systems(
            OnEnter(GameState::StartingSession),
            build.in_set(SessionSetup::World),
        );
    }
}

#[cfg(feature = "dev-tools")]
#[derive(Component)]
struct Travel {
    id: &'static str,
    start: Vec3,
    sweep: Vec3,
}

// Temporary main-map scenes. One complete native prop per moving door leaf
// or debris pile keeps the pressure-door travel, sound and collision intact.
const LEAF: &str = "model_export/p6_zm_tm_church_door_wood_lod0.glb#Scene0";
const WRECK: &str = "model_export/p6_zm_tm_barbedwire_blockade_lod0.glb#Scene0";

pub(crate) fn build(mut commands: Commands, game: Res<GameDefinition>, server: Res<AssetServer>) {
    for gate in PASSAGES {
        let door = game
            .access
            .doors
            .iter()
            .find(|door| door.connection.0 == gate.id)
            .expect("hall door");
        let start =
            Transform::from_translation(gate.base).with_rotation(Quat::from_rotation_y(gate.yaw()));
        let mut moving = |scene: &str, start: Transform, sweep: Vec3, sound: Option<&str>| {
            let mut end = start;
            end.translation += sweep;
            let _entity = commands.spawn((
                SessionEntity,
                Name::new(format!("{} (temporary native prop)", gate.id)),
                DoorProp::new(door, start, end, 0., sound.map(String::from)),
                ModelLoad::RenderOnly.root(&server, scene),
                Visibility::Inherited,
                start,
            ));
            #[cfg(feature = "dev-tools")]
            {
                let mut entity = _entity;
                entity.insert(Travel {
                    id: gate.id,
                    start: start.translation,
                    sweep,
                });
            }
        };
        if gate.debris {
            // A single stock wire barricade spans the six-metre access box.
            moving(
                WRECK,
                start.with_scale(Vec3::new(1.82, 1.7, 0.8)),
                Vec3::Y * 3.65,
                Some(super::foley::HEAVE),
            );
        } else {
            // Native hinges are at X=0 and the panel extends toward -X.
            // Start on the jambs so the handles meet on the centre seam.
            for side in [-1., 1.] {
                let across = gate.across() * side;
                let mut leaf = start.with_scale(Vec3::new(1.9685, 1.102, 1.));
                leaf.translation += across * 3.;
                if side < 0. {
                    leaf.rotate_local_y(std::f32::consts::PI);
                }
                moving(
                    LEAF,
                    leaf,
                    across * 3.07,
                    (side < 0.).then_some(super::foley::HATCH),
                );
            }
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use crate::access::{DoorBlocker, ZoneAccess};
    use serde_json::json;
    let mut blockers = world.query::<&DoorBlocker>();
    let mut pieces = world.query::<(&Travel, &Transform)>();
    let access = world.resource::<ZoneAccess>();
    json!(PASSAGES.map(|gate| {
        let open = access.opened(&ContentId(gate.id.into()));
        let blocked = blockers.iter(world).any(|b| b.0.0 == gate.id);
        let progress = pieces
            .iter(world)
            .filter(|(travel, _)| travel.id == gate.id)
            .map(|(t, pose)| pose.translation.distance(t.start) / t.sweep.length())
            .fold(if open { 1. } else { 0. }, f32::min);
        json!({"id":gate.id,"position":gate.base,"normal":gate.normal,"debris":gate.debris,
               "price":gate.price(),"open":open,"blocked":blocked,
               "temporary_native_scene":if gate.debris { WRECK } else { LEAF },
               "progress":if progress > 0.9999 { 1. } else { progress }})
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        access::ZoneAccess,
        navigation::{self, Navigation},
        test_support,
    };
    use bevy::ecs::system::RunSystemOnce;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn shortcuts_reopen_once_and_every_lane_works_without_paying() {
        let mut game = test_support::armed_game();
        super::super::configure(&mut game);
        let mut access = ZoneAccess::initial(&game.content);
        let mut world = World::new();
        for door in &game.access.doors {
            for blocker in door.blockers() {
                world.spawn(blocker);
            }
        }
        world.init_resource::<Navigation>();
        world.insert_resource(game);
        world.run_system_once(navigation::reset).unwrap();
        let nav = world.resource::<Navigation>();
        let game = world.resource::<GameDefinition>();
        let nodes: HashMap<_, _> = game
            .content
            .navigation_nodes
            .iter()
            .map(|n| (&n.id, Vec3::from_array(n.position)))
            .collect();
        let mut edges = HashMap::new();
        for link in &game.content.navigation_links {
            if nav.direct_allowed(nodes[&link.from], nodes[&link.to], &access) {
                edges
                    .entry(&link.from)
                    .or_insert_with(Vec::new)
                    .push(&link.to);
            }
        }
        let start = ContentId("node.0.9".into());
        let mut visited = HashSet::new();
        let mut stack = vec![&start];
        while let Some(node) = stack.pop() {
            if visited.insert(node) {
                stack.extend(edges[&node].iter().copied());
            }
        }
        assert_eq!(visited.len(), nodes.len());
        for gate in PASSAGES {
            let a = gate.base + gate.normal * 1.5;
            let b = gate.base - gate.normal * 0.95;
            assert!(!nav.direct_allowed(a, b, &access), "{}", gate.id);
            let id = ContentId(gate.id.into());
            assert!(access.unlock(game, &id));
            assert!(!access.unlock(game, &id));
            assert!(nav.direct_allowed(a, b, &access));
            assert!(nav.direct_allowed(b, a, &access));
        }
        assert_eq!(access.purchases, 4);
    }
}
