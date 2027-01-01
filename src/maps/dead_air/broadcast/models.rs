use super::super::{
    carrier::{CRANK, Carrier},
    stage::rig::Model,
};
use super::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        build.in_set(SessionSetup::World),
    )
    .add_systems(
        Update,
        (illuminate, turn_wheels).run_if(in_state(GameState::Playing)),
    );
}

const STEEL: u32 = 0xaabfc4 | Model::MACHINED;
const BRASS: u32 = 0xd1964c | Model::MACHINED;
const OXIDE: u32 = 0x944527 | Model::METAL;
const IRON: u32 = 0x203442 | Model::METAL;
const EBONY: u32 = 0x171c22 | Model::CERAMIC;

fn coil_height(level: u8) -> f32 {
    0.95 + f32::from(level) * 0.155
}

// One shared lathed assembly per station. Only the wheel and the live
// charge indicators need separate transforms or materials.
fn pedestal() -> Mesh {
    let mut m = Model::default();
    let mut drum = |y: f32, radius: f32, height: f32, paint: u32| {
        m.add(
            Cylinder::new(radius, height).mesh().resolution(40).build(),
            Vec3::Y * y,
            Quat::IDENTITY,
            paint,
        );
    };
    drum(0.06, 0.358, 0.12, IRON);
    drum(0.134, 0.354, 0.028, BRASS);
    drum(0.535, 0.286, 0.79, IRON);
    drum(0.214, 0.3, 0.044, OXIDE);
    drum(0.886, 0.31, 0.092, OXIDE);
    drum(0.952, 0.344, 0.052, IRON);
    drum(0.991, 0.334, 0.026, BRASS);
    drum(1.43, 0.158, 0.9, EBONY);
    drum(1.831, 0.29, 0.024, BRASS);
    drum(1.873, 0.298, 0.061, IRON);
    drum(1.935, 0.183, 0.075, OXIDE);
    drum(2.138, 0.046, 0.404, BRASS);
    for level in 1..=CHARGE {
        let y = coil_height(level);
        for side in [-1., 1.] {
            drum(y + side * 0.049, 0.237, 0.014, BRASS);
            drum(y + side * 0.063, 0.2, 0.015, 0xb4c6bd | Model::CERAMIC);
        }
    }
    // Flange bolts, lock washers and the ribs on the lower casting.
    for i in 0..12 {
        let axis = Quat::from_rotation_y((i as f32 + 0.5) * TAU / 12.) * Vec3::Z;
        let rib = axis * 0.283;
        m.beam(rib + Vec3::Y * 0.236, rib + Vec3::Y * 0.84, 0.026, IRON);
        for (y, r) in [(0.148, 0.323), (1.004, 0.305), (1.904, 0.25)] {
            let p = axis * r + Vec3::Y * y;
            m.tube(p, p + Vec3::Y * 0.006, 0.019, EBONY);
            m.tube(p, p + Vec3::Y * 0.021, 0.013, STEEL);
        }
    }
    for x in [-0.27, 0.27] {
        let p = |y| Vec3::new(x, y, 0.);
        m.tube(p(1.), p(2.22), 0.015, OXIDE);
        for y in [1.025, 1.786, 1.94, 2.168] {
            m.tube(p(y - 0.021), p(y + 0.021), 0.026, BRASS);
        }
        m.tube(p(2.22), Vec3::Y * 2.294, 0.013, OXIDE);
    }
    let axle = |z| CRANK.with_z(z);
    m.tube(axle(0.14), axle(0.283), 0.061, IRON);
    m.tube(axle(0.28), axle(0.316), 0.066, BRASS);
    m.tube(axle(0.31), axle(0.35), 0.031, STEEL);
    m.build()
}

fn handwheel() -> Mesh {
    let mut m = Model::default();
    m.hoop(Vec3::ZERO, Vec3::Z, 0.151, 0.017, 0xd14123 | Model::CERAMIC);
    for i in 0..3 {
        let p = Quat::from_rotation_z(i as f32 * TAU / 3.) * Vec3::Y * 0.15;
        m.beam(Vec3::ZERO, p, 0.023, BRASS);
    }
    m.tube(-Vec3::Z * 0.022, Vec3::Z * 0.023, 0.041, OXIDE);
    m.tube(Vec3::Z * 0.023, Vec3::Z * 0.034, 0.022, STEEL);
    let handle = |z| Vec3::new(0., 0.149, z);
    m.tube(handle(-0.015), handle(0.128), 0.016, BRASS);
    m.tube(handle(0.038), handle(0.12), 0.022, EBONY);
    for i in 0..6 {
        let z = 0.042 + i as f32 * 0.014;
        m.tube(handle(z), handle(z + 0.006), 0.024, IRON);
    }
    m.build()
}

#[derive(Component)]
struct Handwheel(usize);

fn turn_wheels(
    time: Res<Time>,
    carrier: Res<Carrier>,
    mut wheels: Query<(&Handwheel, &mut Transform)>,
) {
    for (wheel, mut pose) in &mut wheels {
        if wheel.0 > carrier.locked {
            continue;
        }
        let steps = if wheel.0 == carrier.locked {
            carrier.turns
        } else {
            0
        };
        let target = Quat::from_rotation_z(f32::from(steps) * FRAC_PI_4);
        if pose.rotation.dot(target).abs() < 0.999999 {
            pose.rotation = pose
                .rotation
                .slerp(target, 1. - (-14. * time.delta_secs()).exp());
        }
    }
}

#[derive(Component)]
struct Lamps {
    amber: Handle<Surface>,
    red: Handle<Surface>,
    cyan: Handle<Surface>,
    standby: Handle<Surface>,
}

#[derive(Component)]
enum Indicator {
    Coil(usize, u8),
    Dial(u8),
    RelayRing(usize),
    TowerRing,
}

fn illuminate(
    signal: Res<Signal>,
    palette: Query<&Lamps>,
    mut parts: Query<(&Indicator, &mut MeshMaterial3d<Surface>, &mut Visibility)>,
) {
    if !signal.is_changed() {
        return;
    }
    let Ok(lamps) = palette.single() else { return };
    let charge = match *signal {
        Signal::Tuning(v) => v,
        _ => [CHARGE; 3],
    };
    for (part, mut color, mut visible) in &mut parts {
        let light = match *part {
            Indicator::Coil(index, threshold) if charge[index] >= threshold => Some(&lamps.cyan),
            Indicator::Coil(..) => Some(&lamps.amber),
            Indicator::Dial(level) => Some(match *signal {
                Signal::Ready => &lamps.amber,
                Signal::Live(n) if n < level => &lamps.red,
                Signal::Live(_) | Signal::Shield(_) => &lamps.cyan,
                // Until the broadcast starts each third of the meter
                // represents one tuned relay.
                Signal::Tuning(v) => {
                    let relay = usize::from(level - 1) * RELAYS.len() / usize::from(DEFENSE);
                    if v[relay] == CHARGE {
                        &lamps.cyan
                    } else {
                        &lamps.standby
                    }
                }
            }),
            Indicator::RelayRing(index) => (charge[index] < CHARGE).then_some(&lamps.amber),
            Indicator::TowerRing => matches!(*signal, Signal::Live(_)).then_some(&lamps.red),
        };
        if let Some(light) = light {
            if color.0 != *light {
                color.0 = light.clone();
            }
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
}

pub(super) fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
) {
    let mut lamp = |r, g, b| {
        let mut material = stage::surface(Color::BLACK);
        material.base.emissive = LinearRgba::rgb(r, g, b);
        surfaces.add(material)
    };
    let lamps = Lamps {
        amber: lamp(0.48, 0.19, 0.006),
        red: lamp(0.48, 0.009, 0.004),
        cyan: lamp(0.008, 0.46, 0.35),
        standby: lamp(0.21, 0.038, 0.005),
    };
    let dark = surfaces.add(stage::surface(Color::srgb_u8(25, 46, 51)));
    let copper = surfaces.add(stage::surface(Color::srgb_u8(192, 104, 41)));
    let drum = meshes.add(Cylinder::new(1., 1.));
    let shell = meshes.add(Cuboid::default());
    let band = meshes.add(Annulus::new(0.966, 1.).mesh().resolution(96));
    let mut piece = |mesh: &Handle<Mesh>, color: &Handle<Surface>, position, scale| {
        commands.spawn((
            SessionEntity,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(color.clone()),
            Transform::from_translation(position).with_scale(scale),
        ));
    };

    piece(
        &shell,
        &dark,
        CONSOLE + Vec3::Y * 0.68,
        Vec3::new(0.59, 1.36, 0.52),
    );
    for x in [-0.27, 0.27] {
        piece(
            &shell,
            &copper,
            CONSOLE + Vec3::new(x, 0.71, 0.),
            Vec3::new(0.07, 1.42, 0.6),
        );
    }
    piece(
        &shell,
        &copper,
        CONSOLE + Vec3::Y * 0.08,
        Vec3::new(0.66, 0.16, 0.64),
    );
    // Push button in a raised copper collar.
    piece(
        &drum,
        &copper,
        CONSOLE + Vec3::Y * 1.39,
        Vec3::new(0.19, 0.08, 0.19),
    );
    piece(
        &drum,
        &lamps.amber,
        CONSOLE + Vec3::Y * 1.46,
        Vec3::new(0.14, 0.07, 0.14),
    );
    let hardware = surfaces.add(stage::surface(Color::WHITE));
    let station = meshes.add(pedestal());
    let crank = meshes.add(handwheel());
    for (i, base) in RELAYS.into_iter().enumerate() {
        commands.spawn((
            SessionEntity,
            Mesh3d(station.clone()),
            MeshMaterial3d(hardware.clone()),
            Transform::from_translation(base),
        ));
        commands.spawn((
            SessionEntity,
            Handwheel(i),
            Mesh3d(crank.clone()),
            MeshMaterial3d(hardware.clone()),
            Transform::from_translation(base + CRANK),
        ));
        for level in 1..=CHARGE {
            commands.spawn((
                SessionEntity,
                Indicator::Coil(i, level),
                Mesh3d(drum.clone()),
                MeshMaterial3d(lamps.amber.clone()),
                Transform::from_translation(base + Vec3::Y * coil_height(level))
                    .with_scale(Vec3::new(0.22, 0.09, 0.22)),
            ));
        }
        commands.spawn((
            SessionEntity,
            Indicator::Coil(i, CHARGE),
            Mesh3d(drum.clone()),
            MeshMaterial3d(lamps.amber.clone()),
            Transform::from_translation(base + ANTENNA).with_scale(Vec3::new(0.11, 0.24, 0.11)),
        ));
    }
    for level in 1..=DEFENSE {
        commands.spawn((
            SessionEntity,
            Indicator::Dial(level),
            Mesh3d(shell.clone()),
            MeshMaterial3d(lamps.standby.clone()),
            Transform::from_translation(CONSOLE + Vec3::Y * (0.5 + f32::from(level) * 0.09))
                .with_scale(Vec3::new(0.42, 0.044, 0.55)),
        ));
    }
    for (i, base) in RELAYS
        .map(relay_ring)
        .into_iter()
        .chain([CONSOLE])
        .enumerate()
    {
        let tower = i == RELAYS.len();
        let radius = if tower { TOWER_RADIUS } else { RADIUS };
        commands.spawn((
            SessionEntity,
            if tower {
                Indicator::TowerRing
            } else {
                Indicator::RelayRing(i)
            },
            Mesh3d(band.clone()),
            MeshMaterial3d(lamps.amber.clone()),
            Visibility::Hidden,
            Transform::from_translation(base + Vec3::Y * 0.04)
                .with_scale(Vec3::splat(radius))
                .with_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
        ));
    }
    commands.spawn((SessionEntity, lamps));
}

#[test]
fn deck_rings_and_console_bars_track_the_active_objective() {
    let mut app = App::new();
    app.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<Surface>>()
        .register_required_components::<Mesh3d, Visibility>()
        .add_systems(Startup, build)
        .add_systems(Update, illuminate);
    for (phase, relay_rings, tower, cyan_bars) in [
        (Signal::Tuning([0; 3]), 3, false, 0),
        (Signal::Tuning([CHARGE, 0, 0]), 2, false, 3),
        (Signal::Ready, 0, false, 0),
        (Signal::Live(4), 0, true, 4),
        (Signal::Shield(0), 0, false, DEFENSE),
    ] {
        app.insert_resource(phase);
        app.update();
        let world = app.world_mut();
        let mut indicators = world.query::<(&Indicator, &Visibility, &MeshMaterial3d<Surface>)>();
        let lamps = world.query::<&Lamps>().single(world).unwrap();
        let mut visible = (0, false, 0);
        for (part, visibility, color) in indicators.iter(world) {
            if *visibility == Visibility::Hidden {
                continue;
            }
            match part {
                Indicator::RelayRing(_) => visible.0 += 1,
                Indicator::TowerRing => {
                    assert_eq!(color.0, lamps.red);
                    visible.1 = true;
                }
                Indicator::Dial(_) if color.0 == lamps.cyan => visible.2 += 1,
                _ => {}
            }
        }
        assert_eq!(visible, (relay_rings, tower, cyan_bars), "{phase:?}");
    }
}
