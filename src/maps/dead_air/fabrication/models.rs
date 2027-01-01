//! The same six meshes travel from the rail brackets to the workshop jigs
//! and finally onto the working machines. No asset creation during play.
use super::*;
use crate::maps::dead_air::stage::{
    self, Surface,
    rig::{GLOW, Model},
};
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy_pbr::MeshMaterial3d;
use std::f32::consts::TAU;

const BLACK: u32 = 0x19252b | Model::METAL;
const STEEL: u32 = 0xadbdc1 | Model::MACHINED;
const BRASS: u32 = 0xda9350 | Model::MACHINED;
const COPPER: u32 = 0xc46637 | Model::METAL;
const IVORY: u32 = 0xe7dfc2 | Model::CERAMIC;

fn enamel(kind: Kind) -> u32 {
    match kind {
        Kind::Shaker => 0xd95122,
        Kind::Lifeline => 0x18706a,
    }
}

fn lamp(kind: Kind) -> u32 {
    GLOW | match kind {
        Kind::Shaker => 0xffb82d,
        Kind::Lifeline => 0x45ffba,
    }
}

fn worktop(kind: Kind) -> Model {
    let mut m = Model::default();
    let p = Vec3::new;
    let paint = enamel(kind);
    let light = lamp(kind);
    m.panel(p(0., -0.32, -0.13), p(1.96, 0.1, 0.73), STEEL);
    m.panel(p(0., -0.73, -0.21), p(1.76, 0.85, 0.46), BLACK);
    m.panel(p(0., 0.18, -0.4), p(1.87, 1.05, 0.09), BLACK);
    for side in [-1., 1.] {
        for z in [-0.39, 0.13] {
            m.panel(p(side * 0.88, -0.8, z), p(0.115, 0.88, 0.11), paint);
            m.panel(p(side * 0.88, -1.2, z), p(0.16, 0.08, 0.16), BLACK);
        }
        m.panel(p(side * 0.9, 0.23, -0.36), p(0.064, 1.08, 0.11), STEEL);
        for i in 0..4 {
            let c = p(side * 0.4, -0.485 - i as f32 * 0.18, 0.045);
            m.panel(c, p(0.78, 0.167, 0.07), paint);
            m.panel(c + Vec3::Z * 0.046, p(0.28, 0.072, 0.04), BLACK);
            m.panel(c + p(0., 0.015, 0.073), p(0.26, 0.027, 0.04), STEEL);
            m.panel(c + p(0.26, 0., 0.038), p(0.13, 0.05, 0.006), IVORY);
        }
    }
    m.panel(p(0., 0.61, -0.28), p(1.74, 0.29, 0.085), paint);
    m.panel(p(0., 0.61, -0.225), p(1.68, 0.253, 0.03), BLACK);
    let name = match kind {
        Kind::Shaker => "DECK SHAKER",
        Kind::Lifeline => "LIFELINE",
    };
    m.sign(name, p(0., 0.61, -0.198), Vec3::Z, 0.159, light);
    m.panel(p(0., 0.415, -0.22), p(1.78, 0.068, 0.33), STEEL);
    m.tube(
        p(-0.83, 0.377, -0.105),
        p(0.83, 0.377, -0.105),
        0.018,
        light,
    );
    for (index, x) in [-0.57, 0., 0.57].into_iter().enumerate() {
        let c = p(x, 0., -0.336);
        m.panel(c, p(0.51, 0.58, 0.04), 0x43565c);
        m.hoop(c + Vec3::Z * 0.023, Vec3::Z, 0.21, 0.01, BLACK);
        m.sign(
            ["1", "2", "3"][index],
            c + Vec3::Z * 0.025,
            Vec3::Z,
            0.083,
            light,
        );
        m.panel(p(x, -0.24, -0.07), p(0.48, 0.06, 0.4), BLACK);
        for sign in [-1., 1.] {
            m.panel(
                p(x + sign * 0.19, -0.196, -0.066),
                p(0.052, 0.072, 0.36),
                BRASS,
            );
            m.tube(
                p(x + sign * 0.135, -0.177, 0.066),
                p(x + sign * 0.135, -0.177, -0.215),
                0.026,
                STEEL,
            );
            m.panel(
                p(x + sign * 0.19, -0.2, 0.119),
                p(0.05, 0.028, 0.012),
                light,
            );
        }
    }
    m
}

fn bracket(kind: Kind, index: usize) -> Model {
    let mut m = Model::default();
    let p = Vec3::new;
    m.panel(p(0., -0.242, -0.134), p(0.55, 0.054, 0.58), BLACK);
    m.panel(p(0., 0.08, -0.252), p(0.535, 0.62, 0.065), enamel(kind));
    m.panel(p(0., 0.08, -0.213), p(0.496, 0.571, 0.016), BLACK);
    m.hoop(p(0., 0., -0.197), Vec3::Z, 0.226, 0.009, lamp(kind));
    m.sign(
        ["01", "02", "03"][index],
        p(0., 0.297, -0.19),
        Vec3::Z,
        0.084,
        lamp(kind),
    );
    for s in [-1., 1.] {
        m.beam(
            p(s * 0.207, -0.49, -0.347),
            p(s * 0.207, -0.27, 0.083),
            0.039,
            STEEL,
        );
        m.panel(p(s * 0.19, -0.207, 0.107), p(0.036, 0.067, 0.075), BRASS);
        m.tube(
            p(s * 0.2, -0.24, 0.16),
            p(s * 0.04, -0.24, 0.16),
            0.01,
            lamp(kind),
        );
    }
    m
}

fn part(kind: Kind, index: usize) -> Model {
    let mut m = Model::default();
    let p = Vec3::new;
    let light = lamp(kind);
    let paint = enamel(kind);
    match (kind, index) {
        (Kind::Shaker, 0) => {
            // Balanced flywheel with six steel spokes and split counterweights.
            m.tube(Vec3::NEG_Z * 0.083, Vec3::Z * 0.082, 0.065, BRASS);
            m.tube(Vec3::Z * 0.081, Vec3::Z * 0.112, 0.035, BLACK);
            m.hoop(Vec3::ZERO, Vec3::Z, 0.17, 0.038, paint);
            m.hoop(Vec3::Z * 0.035, Vec3::Z, 0.167, 0.008, light);
            for n in 0..12 {
                let spoke = Quat::from_rotation_z(n as f32 * TAU / 12.) * Vec3::Y;
                if n % 2 == 0 {
                    m.beam(Vec3::ZERO, spoke * 0.16, 0.029, STEEL);
                }
                m.tube(spoke * 0.186, spoke * 0.186 + Vec3::Z * 0.043, 0.011, BRASS);
            }
        }
        (Kind::Shaker, 1) => {
            m.tube(Vec3::NEG_Y * 0.2, Vec3::Y * 0.205, 0.066, STEEL);
            for (y, h, r, c) in [
                (-0.16, 0.066, 0.133, BLACK),
                (-0.095, 0.066, 0.109, BRASS),
                (0.08, 0.128, 0.104, paint),
                (0.147, 0.027, 0.12, BLACK),
                (0.179, 0.018, 0.082, light),
            ] {
                m.tube(Vec3::Y * (y - h * 0.5), Vec3::Y * (y + h * 0.5), r, c);
            }
            for n in 0..8 {
                let c = Quat::from_rotation_y(n as f32 * TAU / 8.) * Vec3::Z * 0.107;
                m.tube(c + Vec3::Y * 0.005, c + Vec3::Y * 0.137, 0.011, STEEL);
            }
        }
        (Kind::Shaker, 2) => {
            m.tube(Vec3::NEG_Y * 0.186, Vec3::Y * 0.186, 0.088, IVORY);
            for n in 0..9 {
                m.hoop(
                    Vec3::Y * ((n as f32 - 4.) * 0.031),
                    Vec3::Y,
                    0.099,
                    0.014,
                    COPPER,
                );
            }
            for sign in [-1., 1.] {
                let c = Vec3::Y * sign;
                m.tube(c * 0.139, c * 0.173, 0.12, BLACK);
                m.tube(c * 0.173, c * 0.192, 0.104, light);
                m.tube(c * 0.192, c * 0.209, 0.097, BRASS);
            }
        }
        (Kind::Lifeline, 0) => {
            m.panel(Vec3::ZERO, p(0.41, 0.16, 0.12), paint);
            for x in [-0.145, 0., 0.145] {
                m.tube(p(x, -0.15, 0.), p(x, 0.15, 0.), 0.043, BRASS);
                m.tube(p(x, -0.176, 0.), p(x, -0.135, 0.), 0.057, STEEL);
                m.tube(p(x, 0.1, 0.), p(x, 0.17, 0.), 0.052, IVORY);
                m.tube(p(x, 0.162, 0.), p(x, 0.18, 0.), 0.04, light);
                m.tube(p(x, 0., 0.06), p(x, 0., 0.119), 0.025, STEEL);
            }
            m.hoop(Vec3::Z * 0.113, Vec3::Z, 0.089, 0.013, 0xbf3023);
            m.beam(p(0., -0.09, 0.113), p(0., 0.09, 0.113), 0.015, 0xbf3023);
        }
        (Kind::Lifeline, 1) => {
            m.tube(Vec3::NEG_Y * 0.196, Vec3::Y * 0.128, 0.117, IVORY);
            for (y, r, c) in [
                (-0.194, 0.121, BLACK),
                (-0.13, 0.122, paint),
                (0.089, 0.122, paint),
                (0.127, 0.103, STEEL),
                (0.15, 0.078, STEEL),
                (0.176, 0.04, BRASS),
            ] {
                m.tube(Vec3::Y * (y - 0.016), Vec3::Y * (y + 0.016), r, c);
            }
            m.tube(p(-0.082, 0.19, 0.), p(0.082, 0.19, 0.), 0.024, BRASS);
            m.panel(p(0., -0.024, 0.112), p(0.131, 0.151, 0.024), paint);
            m.sign("O2", p(0., -0.024, 0.127), Vec3::Z, 0.079, light);
        }
        (Kind::Lifeline, 2) => {
            m.tube(Vec3::NEG_Y * 0.208, Vec3::Y * 0.091, 0.033, BRASS);
            m.tube(p(-0.19, -0.117, 0.), p(0.19, -0.117, 0.), 0.034, STEEL);
            let c = Vec3::Y * 0.047;
            m.tube(c - Vec3::Z * 0.085, c + Vec3::Z * 0.051, 0.146, BLACK);
            m.hoop(c + Vec3::Z * 0.052, Vec3::Z, 0.134, 0.014, BRASS);
            m.tube(c + Vec3::Z * 0.051, c + Vec3::Z * 0.06, 0.124, IVORY);
            for i in -6..=6 {
                let v = Quat::from_rotation_z(i as f32 * 0.34) * Vec3::Y;
                m.beam(
                    c + v * 0.091 + Vec3::Z * 0.061,
                    c + v * 0.117 + Vec3::Z * 0.061,
                    0.009,
                    if i < -3 { 0xb8312b } else { BLACK },
                );
            }
            m.beam(
                c + p(-0.075, 0.054, 0.07),
                c + p(0.022, -0.018, 0.07),
                0.014,
                0xb8312b,
            );
            m.tube(c + Vec3::Z * 0.064, c + Vec3::Z * 0.077, 0.023, paint);
            m.tube(p(-0.148, -0.117, 0.), p(-0.148, -0.117, 0.06), 0.029, light);
        }
        _ => unreachable!(),
    }
    m
}

fn chassis(kind: Kind) -> Model {
    let mut m = Model::default();
    let p = Vec3::new;
    let paint = enamel(kind);
    let light = lamp(kind);
    for (y, r, c) in [
        (0.04, 0.324, BLACK),
        (0.083, 0.314, STEEL),
        (0.123, 0.29, paint),
    ] {
        m.tube(Vec3::Y * (y - 0.022), Vec3::Y * (y + 0.022), r, c);
    }
    m.hoop(Vec3::Y * 0.125, Vec3::Y, 0.29, 0.011, light);
    for s in [-1., 1.] {
        for z in [-0.2, 0.2] {
            let b = p(s * 0.2, 0., z);
            m.tube(b, b + Vec3::Y * 0.118, 0.074, BLACK);
            m.tube(b + Vec3::Y * 0.118, b + Vec3::Y * 0.137, 0.048, BRASS);
            m.tube(
                b + Vec3::Y * 0.138,
                p(s * 0.142, 0.52, z * 0.28),
                0.024,
                STEEL,
            );
        }
        m.tube(p(s * 0.142, 0.14, 0.), p(s * 0.142, 0.71, 0.), 0.029, paint);
        m.tube(p(s * 0.142, 0.46, 0.), p(s * 0.142, 0.55, 0.), 0.034, light);
    }
    m.panel(p(0., 0.56, 0.), p(0.35, 0.073, 0.23), BLACK);
    m.tube(p(-0.14, 0.71, 0.), p(0.14, 0.71, 0.), 0.031, STEEL);
    m.tube(p(-0.096, 0.71, 0.), p(0.096, 0.71, 0.), 0.036, BLACK);
    m
}

#[derive(Component)]
struct Socket(usize);
#[derive(Component)]
enum Moving {
    Wheel,
    Wave,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        hardware.after(setup).in_set(SessionSetup::World),
    )
    .add_systems(Update, animate.run_if(in_state(GameState::Playing)));
}

fn hardware(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    benches: Query<(Entity, &Bench)>,
    parts: Query<(Entity, &Part)>,
    devices: Query<(Entity, &Device)>,
) {
    let metal = MeshMaterial3d(surfaces.add(stage::surface(Color::WHITE)));
    let mut mesh = |model: Model| (Mesh3d(meshes.add(model.build())), metal.clone());
    for (bench, recipe) in &benches {
        let kind = recipe.kind;
        commands.entity(bench).insert(mesh(worktop(kind)));
        let (device, _) = devices
            .iter()
            .find(|(_, d)| d.0 == kind)
            .expect("matching machine");
        commands.entity(device).insert(mesh(chassis(kind)));
        let mut wave = Model::default();
        wave.hoop(Vec3::ZERO, Vec3::Y, 1., 0.004, lamp(kind));
        commands.spawn((
            Moving::Wave,
            ChildOf(device),
            mesh(wave),
            Transform::from_xyz(0., 0.035, 0.),
        ));
        for (pickup, item) in parts.iter().filter(|(_, item)| item.bench == bench) {
            let index = item.index;
            let piece = mesh(part(kind, index));
            commands
                .entity(pickup)
                .insert(mesh(bracket(kind, index)))
                .with_child((piece.clone(), Transform::IDENTITY));
            commands.spawn((
                Socket(index),
                ChildOf(bench),
                piece.clone(),
                Visibility::Hidden,
                Transform::from_xyz((index as f32 - 1.) * 0.57, 0., -0.068),
            ));
            let xyz = match kind {
                Kind::Shaker => [(0., 0.366, 0.196), (0., 0.341, -0.064), (0., 0.708, 0.)],
                Kind::Lifeline => [(0., 0.344, 0.182), (0., 0.35, -0.052), (0., 0.702, 0.107)],
            }[index];
            let mut part = commands.spawn((
                ChildOf(device),
                piece,
                Transform::from_xyz(xyz.0, xyz.1, xyz.2),
            ));
            if kind == Kind::Shaker && index == 0 {
                part.insert(Moving::Wheel);
            }
        }
    }
}

fn animate(
    benches: Query<Ref<Bench>>,
    mut sockets: Query<(&ChildOf, &Socket, &mut Visibility)>,
    active: Query<(&Device, &Running)>,
    mut moving: Query<(&ChildOf, &Moving, &mut Transform)>,
) {
    for (owner, socket, mut visible) in &mut sockets {
        let Ok(bench) = benches.get(owner.parent()) else {
            continue;
        };
        if bench.is_changed() && bench.parts & (1 << socket.0) != 0 {
            *visible = Visibility::Inherited;
        }
    }
    for (owner, motion, mut pose) in &mut moving {
        let Ok((device, run)) = active.get(owner.parent()) else {
            continue;
        };
        let t = run.elapsed / device.0.period();
        match motion {
            Moving::Wheel => {
                pose.rotation = Quat::from_rotation_z(-TAU * (2. * t + t.fract().sqrt()))
            }
            Moving::Wave => {
                let r = 0.36 + (device.0.radius() - 0.36) * t.fract().sqrt();
                pose.scale = Vec3::new(r, 2.5, r);
            }
        }
    }
}

#[test]
fn both_kits_have_complete_finite_shaded_geometry() {
    use bevy::mesh::VertexAttributeValues;
    for kind in [Kind::Shaker, Kind::Lifeline] {
        let pieces = (0..3).flat_map(|index| [bracket(kind, index), part(kind, index)]);
        for model in [worktop(kind), chassis(kind)].into_iter().chain(pieces) {
            let mesh = model.build();
            assert!(
                mesh.indices()
                    .unwrap()
                    .iter()
                    .all(|i| i < mesh.count_vertices())
            );
            for attribute in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
                let Some(VertexAttributeValues::Float32x3(data)) = mesh.attribute(attribute) else {
                    panic!("missing surface vectors");
                };
                assert!(data.iter().flatten().all(|v| v.is_finite()));
            }
            let Some(VertexAttributeValues::Float32x4(data)) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                panic!("missing material slots");
            };
            assert!(data.iter().any(|v| v[3] == 0.), "no illuminated detail");
        }
    }
}
