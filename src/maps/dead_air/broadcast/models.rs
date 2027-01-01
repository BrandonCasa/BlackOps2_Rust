use super::*;
use std::f32::consts::FRAC_PI_2;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnEnter(GameState::StartingSession),
        build.in_set(SessionSetup::World),
    )
    .add_systems(Update, illuminate.run_if(in_state(GameState::Playing)));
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

    // Ribbed ceramic insulators between copper caps with twin grounding rods.
    for base in RELAYS {
        for (y, radius, height, material) in [
            (0.52, 0.3, 1.04, &dark),
            (0.11, 0.35, 0.22, &copper),
            (0.94, 0.34, 0.14, &copper),
            (1.43, 0.16, 0.9, &dark),
            (1.86, 0.29, 0.08, &copper),
            (2.14, 0.043, 0.5, &copper),
        ] {
            piece(
                &drum,
                material,
                base + Vec3::Y * y,
                Vec3::new(radius, height, radius),
            );
        }
        for x in [-0.27, 0.27] {
            piece(
                &drum,
                &copper,
                base + Vec3::new(x, 1.48, 0.),
                Vec3::new(0.018, 1.52, 0.018),
            );
        }
    }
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
    for (i, base) in RELAYS.into_iter().enumerate() {
        for level in 1..=CHARGE {
            commands.spawn((
                SessionEntity,
                Indicator::Coil(i, level),
                Mesh3d(drum.clone()),
                MeshMaterial3d(lamps.amber.clone()),
                Transform::from_translation(base + Vec3::Y * (0.95 + f32::from(level) * 0.155))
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
