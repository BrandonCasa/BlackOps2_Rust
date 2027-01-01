//! The two halls always have a free route through the back and north doors.
//! Opening a shortcut uses the ordinary purchase, collision and path systems.
use super::{
    stage::{
        self, Surface,
        rig::{GLOW, Model},
    },
    wings,
};
use crate::{
    GameState,
    access::{DoorDefinition, DoorProp},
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
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::prelude::*;
use bevy_pbr::MeshMaterial3d;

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

pub(crate) fn build(
    mut commands: Commands,
    game: Res<GameDefinition>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
) {
    let material = MeshMaterial3d(surfaces.add(stage::surface(Color::WHITE)));
    for gate in PASSAGES {
        let door = game
            .access
            .doors
            .iter()
            .find(|d| d.connection.0 == gate.id)
            .expect("hall door");
        let start =
            Transform::from_translation(gate.base).with_rotation(Quat::from_rotation_y(gate.yaw()));
        let theatre = gate.base.x < 0.;
        let enamel = if theatre { 0x80302b } else { 0x216574 };
        let mut moving = |model: Model, sweep: Vec3, sound: Option<&str>| {
            let mut end = start;
            end.translation += sweep;
            let _entity = commands.spawn((
                SessionEntity,
                DoorProp::new(door, start, end, 0., sound.map(String::from)),
                Mesh3d(meshes.add(model.build())),
                material.clone(),
                start,
            ));
            #[cfg(feature = "dev-tools")]
            {
                let mut entity = _entity;
                entity.insert(Travel {
                    id: gate.id,
                    start: gate.base,
                    sweep,
                });
            }
        };
        if gate.debris {
            // Native debris motion shakes the pallet, then retires it in a
            // dust puff with an impact sound at the lintel.
            moving(wreck(enamel, theatre), Vec3::Y * 3.65, None);
        } else {
            for side in [-1., 1.] {
                moving(
                    leaf(enamel, side),
                    gate.across() * (side * 3.07),
                    (side < 0.).then_some("zmb_pneumatic_door"),
                );
            }
        }
    }
}

const STEEL: u32 = Model::METAL | 0x708088;
const IRON: u32 = Model::METAL | 0x1d292d;
const BRASS: u32 = Model::METAL | 0xd4904b;
const IVORY: u32 = 0xe5dbb9;
const AMBER: u32 = GLOW | 0xff9627;

// Each shutter slides into the 400 mm wall section behind the jambs.
// The lock, ribs, inspection grille and stencils read from either side.
fn leaf(paint: u32, side: f32) -> Model {
    let mut m = Model::default();
    let x = 1.5 * side;
    m.panel(Vec3::new(x, 1.9, 0.), Vec3::new(2.995, 3.8, 0.16), IRON);
    for face in [-1., 1.] {
        let p = |u: f32, y: f32, z: f32| Vec3::new(x + u * side, y, z * face);
        let n = Vec3::Z * face;
        m.panel(p(0., 1.93, 0.087), Vec3::new(2.82, 3.53, 0.026), paint);
        for i in 0..9 {
            let u = -1.24 + i as f32 * 0.31;
            m.panel(p(u, 1.9, 0.105), Vec3::new(0.065, 3.49, 0.021), IRON);
            for y in [0.23, 3.59] {
                m.tube(p(u, y, 0.122), p(u, y, 0.149), 0.026, STEEL);
            }
        }
        for y in [0.23, 3.59] {
            m.panel(p(0., y, 0.116), Vec3::new(2.84, 0.15, 0.028), IRON);
        }
        for u in [-1.43, 1.43] {
            m.panel(p(u, 1.9, 0.107), Vec3::new(0.1, 3.58, 0.06), STEEL);
        }
        m.panel(p(0., 2.94, 0.116), Vec3::new(2.46, 0.69, 0.043), IRON);
        for j in 0..5 {
            let y = 2.7 + j as f32 * 0.118;
            m.panel(p(0., y, 0.142), Vec3::new(2.26, 0.046, 0.033), STEEL);
        }
        for j in -3..=3 {
            let u = j as f32 * 0.3;
            m.beam(
                p(u - 0.11, 0.38, 0.12),
                p(u + 0.11, 0.69, 0.12),
                0.105,
                if j % 2 == 0 { 0xf4a12a } else { IRON },
            );
        }
        m.panel(p(0., 1.62, 0.126), Vec3::new(2.77, 0.97, 0.033), IRON);
        m.sign("750", p(0., 1.62, 0.158), n, 0.42, 0xffbf50);
        for dir in [-1., 1.] {
            m.beam(
                p(0.75, 1.62 + dir * 0.25, 0.157),
                p(1.01, 1.62, 0.157),
                0.043,
                AMBER,
            );
        }
        let hub = p(-1.13, 1.62, 0.145);
        m.tube(hub, hub + n * 0.027, 0.165, STEEL);
        m.hoop(hub + n * 0.029, n, 0.146, 0.012, BRASS);
        m.panel(hub + n * 0.035, Vec3::new(0.154, 0.044, 0.012), AMBER);
        m.tube(p(-1.27, 0.34, 0.146), p(-1.27, 1.11, 0.146), 0.031, BRASS);
        m.tube(p(-1.27, 2.13, 0.146), p(-1.27, 3.52, 0.146), 0.031, BRASS);
    }
    m
}

// A broken shipping pallet, misaligned crates and fallen pipework.
fn wreck(paint: u32, theatre: bool) -> Model {
    let mut m = Model::default();
    let oak = |i: i32| Model::TIMBER | [0x855435, 0x966943, 0x67432f][i.rem_euclid(3) as usize];
    m.panel(Vec3::new(0., 0.1, 0.), Vec3::new(5.97, 0.2, 0.88), IRON);
    for i in 0..4 {
        let x = -2.22 + i as f32 * 1.48;
        let h = [1.58, 1.86, 1.41, 1.71][i as usize];
        let box_at = |y, z| Vec3::new(x, y, z);
        m.panel(box_at(0.2 + h * 0.5, 0.), Vec3::new(1.46, h, 0.56), IRON);
        for face in [-1., 1.] {
            let p = |u: f32, y: f32, z: f32| Vec3::new(x + u, y, z * face);
            for j in 0..7 {
                m.panel(
                    p((j - 3) as f32 * 0.2, 0.2 + h * 0.5, 0.31),
                    Vec3::new(0.19, h - 0.06, 0.066),
                    oak(i + j),
                );
            }
            for y in [0.27, h + 0.13] {
                m.panel(p(0., y, 0.35), Vec3::new(1.42, 0.14, 0.076), oak(i));
                for u in [-0.6, 0.6] {
                    m.tube(p(u, y, 0.387), p(u, y, 0.41), 0.023, STEEL);
                }
            }
            for u in [-0.44, 0.44] {
                m.panel(
                    p(u, 0.2 + h * 0.5, 0.391),
                    Vec3::new(0.063, h, 0.012),
                    BRASS,
                );
            }
            let dir = if i % 2 == 0 { 1. } else { -1. };
            m.beam(
                p(-dir * 0.57, 0.38, 0.374),
                p(dir * 0.57, h + 0.03, 0.374),
                0.086,
                oak(i + 2),
            );
        }
    }
    for i in -1..=1 {
        let t = i as f32;
        let a = Vec3::new(-2.95, 1.97 + t * 0.08, t * 0.265);
        let b = Vec3::new(2.84, 2.43 - t * 0.063, t * 0.25);
        m.tube(a, b, 0.113, if i == 0 { paint } else { STEEL });
        for f in [0.08, 0.39, 0.81, 0.98] {
            m.hoop(a.lerp(b, f), b - a, 0.126, 0.025, BRASS);
        }
    }
    for face in [-1., 1.] {
        let n = Vec3::Z * face;
        let p = |y, z| Vec3::new(0., y, z * face);
        m.beam(
            Vec3::new(-2.84, 0.58, 0.442 * face),
            Vec3::new(2.86, 1.67, 0.442 * face),
            0.088,
            paint,
        );
        m.panel(p(1.24, 0.492), Vec3::new(2., 0.93, 0.059), IVORY);
        m.panel(p(1.24, 0.53), Vec3::new(1.92, 0.85, 0.035), IRON);
        m.sign(
            if theatre { "STAGE" } else { "TRIAGE" },
            p(1.44, 0.56),
            n,
            0.16,
            0xf8db92,
        );
        m.sign("500", p(1.08, 0.568), n, 0.28, 0xff9627);
    }
    m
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
