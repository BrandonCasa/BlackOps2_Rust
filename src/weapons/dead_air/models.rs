//! The emitters ride the animated muzzle joint, so they follow ADS, recoil,
//! lowering and reloads without a second animation graph.
use super::*;
use crate::maps::dead_air::stage::{Surface, surface, weapon_surface};
use bevy::ecs::system::EntityCommands;
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    render::RenderApp,
    world_serialization::WorldInstanceReady,
};
#[cfg(feature = "renzora")]
use bevy::{light as bevy_light, pbr as bevy_pbr};
use bevy_pbr::MeshMaterial3d;
use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, TAU},
};

pub(super) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_some() {
        app.add_observer(mount)
            .add_systems(Update, resonate.run_if(in_state(GameState::Playing)));
    }
}

// Author in millimetres with the bore along +X. Batch each finish into a
// single mesh even for the two dozen individually wound coil segments.
fn tube(radius: f32, length: f32, center: Vec3) -> Mesh {
    Mesh::from(Cylinder::new(radius, length)).transformed_by(
        Transform::from_translation(center).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
    )
}

fn ring(radius: f32, wire: f32) -> Mesh {
    Torus::new(radius - wire, radius + wire)
        .mesh()
        .minor_resolution(6)
        .major_resolution(24)
        .build()
}

fn winding(radius: f32, wire: f32, center: Vec3) -> Mesh {
    ring(radius, wire).transformed_by(
        Transform::from_translation(center).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
    )
}

fn induction_coils() -> [Mesh; 3] {
    let mut steel = tube(23., 138., Vec3::new(-54., 0., 0.));
    let mut copper = winding(23., 4., Vec3::X * 12.);
    let mut plasma = winding(24., 2., Vec3::X * 4.);
    for side in [-1., 1.] {
        let axis = Vec3::new(0., -9., 44. * side);
        for x in [-126., -22.] {
            let brace = Mesh::from(Cuboid::new(15., 26., 42.)).transformed_by(Transform::from_xyz(
                x,
                -9.,
                side * 24.,
            ));
            steel.merge(&brace).unwrap();
            steel.merge(&tube(21., 16., axis + Vec3::X * x)).unwrap();
            copper.merge(&winding(21., 2., axis + Vec3::X * x)).unwrap();
        }
        plasma
            .merge(&tube(14., 120., axis - Vec3::X * 73.))
            .unwrap();
        for i in 0..12 {
            copper
                .merge(&winding(
                    16.,
                    2.4,
                    axis + Vec3::X * (-113. + i as f32 * 7.5),
                ))
                .unwrap();
        }
        steel.merge(&tube(8., 78., axis + Vec3::X * 17.)).unwrap();
        plasma.merge(&tube(10., 15., axis + Vec3::X * 55.)).unwrap();
        copper.merge(&tube(6., 14., axis + Vec3::X * 68.)).unwrap();
    }
    [steel, copper, plasma]
}

fn loudspeaker() -> [Mesh; 3] {
    let mut steel = tube(24., 92., -Vec3::X * 63.);
    let mut copper = winding(24., 4., -Vec3::X * 105.);
    let mut plasma = winding(24., 2., -Vec3::X * 95.);
    // The horn flares downwards to keep the iron sights clear.
    for i in 0..9 {
        let t = i as f32 / 8.;
        let flare = 45. * t * t;
        let center = Vec3::new(-24. + 100. * t, -flare, 0.);
        steel.merge(&winding(24. + flare, 7., center)).unwrap();
        let finish = if i % 3 == 1 { &mut plasma } else { &mut copper };
        finish.merge(&winding(31. + flare, 2.8, center)).unwrap();
    }
    for i in 0..10 {
        let angle = TAU * i as f32 / 10.;
        let center = Quat::from_rotation_x(angle) * Vec3::new(-60., 28., 0.);
        let rib = Mesh::from(Cuboid::new(52., 12., 8.)).transformed_by(
            Transform::from_translation(center).with_rotation(Quat::from_rotation_x(angle)),
        );
        steel.merge(&rib).unwrap();
        plasma.merge(&tube(3., 9., center - Vec3::X * 26.)).unwrap();
    }
    [steel, copper, plasma]
}

// Three barbed lances fed by a pair of caged pressure cylinders. All
// dimensions above the bore stay under the KSG's front sight.
fn trident() -> [Mesh; 3] {
    let mut steel = tube(21., 143., Vec3::X * -60.);
    let mut copper = winding(21., 3., Vec3::X * -129.);
    let mut plasma = winding(21., 2., Vec3::X * -122.);
    let spike = |base: Vec3, tip: Vec3, radius| {
        let axis = tip - base;
        Cone::new(radius, axis.length())
            .mesh()
            .resolution(8)
            .build()
            .transformed_by(
                Transform::from_translation((base + tip) * 0.5)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, axis.normalize())),
            )
    };
    for side in [-1., 1.] {
        let pod = Vec3::new(-73., -24., side * 31.);
        plasma.merge(&tube(14., 106., pod)).unwrap();
        for i in 0..6 {
            let axis = Quat::from_rotation_x(TAU * i as f32 / 6.) * Vec3::Y;
            steel.merge(&tube(3., 97., pod + axis * 15.)).unwrap();
        }
        for dx in [-53., 53.] {
            let cap = pod + dx * Vec3::X;
            steel.merge(&tube(19., 18., cap)).unwrap();
            copper.merge(&winding(18., 2.5, cap)).unwrap();
        }
        copper.merge(&winding(16., 2.4, pod)).unwrap();
        let yoke = Mesh::from(Cuboid::new(24., 23., 68.)).transformed_by(
            Transform::from_xyz(-14., -13., 31. * side)
                .with_rotation(Quat::from_rotation_y(0.23 * side)),
        );
        steel.merge(&yoke).unwrap();
    }
    for prong in [-1., 0., 1.] {
        let axis = Vec3::new(0., -11., 56. * prong);
        let length = if prong == 0. { 152. } else { 113. };
        steel.merge(&tube(13., 38., axis - Vec3::X * 7.)).unwrap();
        copper
            .merge(&winding(13., 3.5, axis + Vec3::X * 9.))
            .unwrap();
        plasma
            .merge(&tube(
                6.,
                length - 34.,
                axis + Vec3::X * ((length - 34.) * 0.5),
            ))
            .unwrap();
        let head = axis + Vec3::X * (length - 48.);
        for x in [22., 29., length - 57.] {
            copper.merge(&winding(6., 2.5, axis + Vec3::X * x)).unwrap();
        }
        copper
            .merge(&spike(head, head + Vec3::X * 48., 14.))
            .unwrap();
        steel.merge(&spike(head, head - Vec3::X * 9., 14.)).unwrap();
        for side in [-1., 1.] {
            steel
                .merge(&spike(
                    head + Vec3::X * 7. + Vec3::Z * (6. * side),
                    head - Vec3::X * 21. + Vec3::Z * (21. * side),
                    6.,
                ))
                .unwrap();
        }
    }
    [steel, copper, plasma]
}

#[derive(Component, Clone, Copy, Hash, Eq, PartialEq)]
enum Emitter {
    Relay,
    NineLives,
    Siren,
    LastBroadcast,
    Undertow,
    Maelstrom,
}

impl Emitter {
    fn for_weapon(weapon: &WeaponId) -> Option<Self> {
        Some(match weapon.0.as_str() {
            RELAY => Self::Relay,
            NINE_LIVES => Self::NineLives,
            SIREN => Self::Siren,
            LAST_BROADCAST => Self::LastBroadcast,
            UNDERTOW => Self::Undertow,
            MAELSTROM => Self::Maelstrom,
            _ => return None,
        })
    }

    fn glow(self) -> LinearRgba {
        match self {
            Self::Relay => LinearRgba::rgb(0.01, 0.24, 0.23),
            Self::NineLives => LinearRgba::rgb(0.16, 0.035, 0.3),
            Self::Siren => LinearRgba::rgb(0.29, 0.055, 0.008),
            Self::LastBroadcast => LinearRgba::rgb(0.29, 0.19, 0.015),
            Self::Undertow => LinearRgba::rgb(0.024, 0.074, 0.4),
            Self::Maelstrom => LinearRgba::rgb(0.27, 0.014, 0.13),
        }
    }
}

// The same pickup scene also represents the original, unmodified weapon.
// Identify the display before its model instance is ready.
pub(crate) fn decorate(pickup: &mut EntityCommands, weapon: &WeaponId) {
    if let Some(emitter) = Emitter::for_weapon(weapon) {
        pickup.insert(emitter);
    }
}

type Parts = [(Mesh3d, MeshMaterial3d<Surface>); 3];

fn mount(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    rigs: Query<&crate::presentation::Rig>,
    pickups: Query<&Emitter>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
    mut parts: Local<HashMap<(Emitter, bool), Parts>>,
) {
    let (emitter, held) = if let Ok(rig) = rigs.get(event.entity) {
        if rig.arms || rig.knife {
            return;
        }
        let Some(emitter) = Emitter::for_weapon(&rig.weapon) else {
            return;
        };
        (emitter, true)
    } else if let Ok(emitter) = pickups.get(event.entity) {
        (*emitter, false)
    } else {
        return;
    };

    let Some(tag) = children.iter_descendants(event.entity).find(|&child| {
        names
            .get(child)
            .is_ok_and(|name| name.as_str() == "tag_flash")
    }) else {
        return;
    };

    // Reuse the three draw batches across all Mystery Box preview cycles.
    let pieces = parts.entry((emitter, held)).or_insert_with(|| {
        let geometry = match emitter {
            Emitter::Relay | Emitter::NineLives => induction_coils(),
            Emitter::Siren | Emitter::LastBroadcast => loudspeaker(),
            Emitter::Undertow | Emitter::Maelstrom => trident(),
        };
        let finish = if held { weapon_surface } else { surface };
        let mut steel = finish(Color::srgb_u8(35, 55, 61));
        steel.base.metallic = 0.72;
        let mut copper = finish(Color::srgb_u8(223, 128, 58));
        copper.base.metallic = 0.84;
        copper.base.perceptual_roughness = 0.28;
        let mut plasma = finish(Color::BLACK);
        plasma.base.emissive = emitter.glow();
        let mut coatings = [steel, copper, plasma].into_iter();
        geometry.map(|mesh| {
            (
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(materials.add(coatings.next().unwrap())),
            )
        })
    });
    let local =
        crate::rendering::world::source_frame().inverse() * Mat4::from_scale(Vec3::splat(0.001));
    for piece in pieces {
        let mut part = commands.spawn((ChildOf(tag), piece.clone(), Transform::from_matrix(local)));
        if held {
            part.insert((
                RenderLayers::layer(1),
                NoFrustumCulling,
                bevy_light::NotShadowCaster,
            ));
        }
    }
}

// Three ribbons of spray taper into the eye. Only the transform animates,
// so every shot reuses the same geometry.
fn whirlpool() -> Mesh {
    let mut mesh = ring(0.45, 0.025);
    for start in [0., TAU / 3., 2. * TAU / 3.] {
        let point = |i| {
            let t = i as f32 / 40.;
            let yaw = start + t * TAU * 1.25;
            Quat::from_rotation_y(yaw) * Vec3::new(0.4 + 1.9 * t * t, 1.35 * t, 0.)
        };
        for i in 0..40 {
            let a = point(i);
            let b = point(i + 1);
            let spray = Mesh::from(Cuboid::new((b - a).length(), 0.045, 0.023)).transformed_by(
                Transform::from_translation((a + b) * 0.5)
                    .with_rotation(Quat::from_rotation_arc(Vec3::X, (b - a).normalize())),
            );
            mesh.merge(&spray).unwrap();
        }
    }
    mesh
}

fn signal_wave() -> Mesh {
    let mut wave = ring(1., 0.024);
    for axis in [Vec3::X, Vec3::Z] {
        wave.merge(&ring(0.67, 0.024).transformed_by(Transform::from_rotation(
            Quat::from_axis_angle(axis, FRAC_PI_2),
        )))
        .unwrap();
    }
    wave.merge(&Mesh::from(Cuboid::from_length(0.29))).unwrap();
    wave
}

fn resonate(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
    mut waves: Local<HashMap<Emitter, (Mesh3d, MeshMaterial3d<Surface>)>>,
    mut signals: Query<(Entity, Ref<Beacon>, &mut Transform)>,
) {
    for (entity, beacon, mut pose) in &mut signals {
        if beacon.is_added() {
            let kind = Emitter::for_weapon(&beacon.weapon).unwrap();
            let parts = waves.entry(kind).or_insert_with(|| {
                let mut finish = surface(Color::BLACK);
                finish.base.emissive = kind.glow();
                let wave = if beacon.current_radius().is_some() {
                    whirlpool()
                } else {
                    signal_wave()
                };
                (
                    Mesh3d(meshes.add(wave)),
                    MeshMaterial3d(materials.add(finish)),
                )
            });
            commands.entity(entity).insert(parts.clone());
        }
        if let Some(radius) = beacon.current_radius() {
            let t = beacon.remaining / TIDE_DURATION;
            let spin = if beacon.overloaded { 24. } else { 12. };
            pose.rotation = Quat::from_rotation_y(-t * spin);
            let size = (t.sqrt() + 0.2) * radius * 0.14;
            pose.scale = Vec3::new(size, if beacon.overloaded { 1.8 } else { 1. }, size);
            continue;
        }
        let t = beacon.remaining / DELAY;
        pose.rotation = Quat::from_euler(EulerRot::YXZ, 12. * t, 7. * t, 9. * t);
        pose.scale = Vec3::splat(0.2 + 0.62 * t + 0.06 * (TAU * t * 6.).sin());
    }
}

#[test]
fn emitters_have_complete_indexed_surfaces() {
    for mesh in induction_coils()
        .into_iter()
        .chain(loudspeaker())
        .chain(trident())
        .chain([whirlpool(), signal_wave()])
    {
        let n = mesh.count_vertices();
        assert!(n > 0);
        assert!(mesh.attributes().all(|(_, values)| values.len() == n));
        let triangles = mesh.indices().unwrap();
        assert!(triangles.len().is_multiple_of(3));
        assert!(triangles.iter().all(|index| index < n));
    }
}
