//! The same original assemblies serve hands, co-op, the box, rack and upgrade tray.
//! The embedded scene only supplies the socket hierarchy. Each mechanism is built
//! in millimetres, with +X down the bore, +Y up and +Z to the player's right.
mod corona;
mod cutlass;
mod foundry;
mod harpoon;
mod morse;
mod motion;
mod relay;
mod riptide;
mod siren;
mod undertow;
mod workshop;
use super::*;
use crate::maps::dead_air::stage::{Surface, surface, weapon_surface};
use bevy::ecs::system::EntityCommands;
use bevy::{
    camera::{
        primitives::{Aabb, MeshAabb},
        visibility::{NoFrustumCulling, RenderLayers},
    },
    render::RenderApp,
    world_serialization::WorldInstanceReady,
};
#[cfg(feature = "renzora")]
use bevy::{light as bevy_light, pbr as bevy_pbr};
use bevy_pbr::MeshMaterial3d;
pub(crate) use motion::remote;
use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, TAU},
};

use crate::maps::dead_air::stage::rig::Model;
use workshop::{gauge, sleeve};

const BLUED: u32 = 0x354250 | Model::MACHINED;
const NICKEL: u32 = 0xacb9bc | Model::MACHINED;
const BRASS: u32 = 0xcb9044 | Model::MACHINED;
const RUBBER: u32 = 0x101621 | Model::CERAMIC;
const BONE: u32 = 0xe4d6b5 | Model::CERAMIC;

const SOCKET_SCENE: &str = concat!(
    "embedded://",
    env!("CARGO_PKG_NAME"),
    "/weapons/dead_air/models/socket.gltf#Scene0"
);

pub(crate) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_some() {
        bevy::asset::embedded_asset!(app, "models/socket.gltf");
        motion::install(app);
        app.add_observer(mount)
            .add_systems(Update, resonate.run_if(in_state(GameState::Playing)));
    }
}

pub(super) fn configure(game: &mut GameDefinition, weapon: &mut crate::origins::WeaponDefinition) {
    use crate::origins::{ContentId, PresentationDefinition};
    let id = ContentId(format!("{}.assembly", weapon.id.0));
    game.content.presentations.push(PresentationDefinition {
        id: id.clone(),
        scene: Some(SOCKET_SCENE.into()),
        animations: vec![],
        sounds: vec![],
    });
    weapon.presentation = Some(id.clone());
    weapon.pickup = Some(id);
    weapon.native_view_model_index = None;
    weapon.ads_presentation = None;
    weapon.dual_weapon = None;
    weapon.model_parts.clear();
    weapon.pickup_parts.clear();
    weapon.world_parts.clear();
    for sight in weapon.attachments.values_mut() {
        sight.presentation = None;
        sight.ads_presentation = None;
        sight.hide_tags.clear();
    }
}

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

#[derive(Component, Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Group {
    Body,
    Bolt,
    Magazine,
    Trigger,
    Pump,
    Cylinder,
    Rotor,
    Catch,
    Lever,
    Barrel,
    Hammer,
    Cell,
    Sight,
}

#[derive(Component)]
pub(super) struct ActionRoot {
    pub(super) rig: Entity,
    pub(super) weapon: WeaponId,
}

struct Design {
    id: &'static str,
    packed: &'static str,
    colors: [u32; 2],
    grip: Vec3,
    build: fn(bool, u32) -> Vec<(Group, Mesh)>,
}

// Grip datum is the origin of the hand socket, expressed relative to the
// muzzle reference. Only this calibration is shared with the player's hands.
const DESIGNS: [Design; 8] = [
    Design {
        id: RIPTIDE,
        packed: WHITEWATER,
        colors: [0x37e2ec, 0x89fef7],
        grip: Vec3::new(-276., -32., 0.),
        build: riptide::build,
    },
    Design {
        id: CUTLASS,
        packed: BROADSIDE,
        colors: [0xff812f, 0xff2941],
        grip: Vec3::new(-624., -66., 0.),
        build: cutlass::build,
    },
    Design {
        id: MORSE,
        packed: MAYDAY,
        colors: [0x9fef4e, 0xffe334],
        grip: Vec3::new(-572., -37., 0.),
        build: morse::build,
    },
    Design {
        id: HARPOON,
        packed: LEVIATHAN,
        colors: [0x538aff, 0xbe6eff],
        grip: Vec3::new(-894., -55., 0.),
        build: harpoon::build,
    },
    Design {
        id: CORONA,
        packed: SOLAR_FLARE,
        colors: [0xff5b1f, 0xffd458],
        grip: Vec3::new(-304., -58., 0.),
        build: corona::build,
    },
    Design {
        id: RELAY,
        packed: NINE_LIVES,
        colors: [0x2cfde4, 0xbd55ff],
        grip: Vec3::new(-750., -73., 0.),
        build: relay::build,
    },
    Design {
        id: SIREN,
        packed: LAST_BROADCAST,
        colors: [0xff6325, 0xffd34b],
        grip: Vec3::new(-754., -22., 0.),
        build: siren::build,
    },
    Design {
        id: UNDERTOW,
        packed: MAELSTROM,
        colors: [0x478eff, 0xff398e],
        grip: Vec3::new(-371., -55., 0.),
        build: undertow::build,
    },
];

fn design(id: &str) -> Option<(&'static Design, bool)> {
    DESIGNS
        .iter()
        .find(|d| d.id == id || d.packed == id)
        .map(|d| (d, d.packed == id))
}

pub(crate) fn is_custom(id: &WeaponId) -> bool {
    design(&id.0).is_some()
}

pub(super) fn trigger(id: &WeaponId) -> Vec3 {
    design(&id.0).expect("station hand socket").0.grip
}

pub(crate) fn accent(id: &str) -> Option<Color> {
    let (d, up) = design(id)?;
    let [_, r, g, b] = d.colors[usize::from(up)].to_be_bytes();
    Some(Color::srgb_u8(r, g, b))
}

#[derive(Component)]
struct DisplayWeapon {
    weapon: WeaponId,
    carrier: Option<Entity>,
}

pub(crate) fn decorate(pickup: &mut EntityCommands, weapon: &WeaponId) {
    if is_custom(weapon) {
        pickup.insert(DisplayWeapon {
            weapon: weapon.clone(),
            carrier: None,
        });
    }
}

pub(crate) fn carry(model: &mut EntityCommands, weapon: &WeaponId, owner: Entity) -> (Vec3, Vec3) {
    model.insert(DisplayWeapon {
        weapon: weapon.clone(),
        carrier: Some(owner),
    });
    motion::grip_points(weapon)
}

#[derive(Component)]
pub(crate) struct Carried {
    pub(crate) owner: Entity,
    pub(crate) weapon: WeaponId,
}

#[derive(Component)]
pub(crate) struct Assembly;

#[derive(Clone)]
struct Piece {
    group: Group,
    mesh: Mesh3d,
    bounds: Aabb,
}

struct Pattern {
    parts: Vec<Piece>,
    center: f32,
}

impl Pattern {
    fn build(design: &Design, up: bool, meshes: &mut Assets<Mesh>) -> Self {
        let geometry = (design.build)(up, design.colors[usize::from(up)] | Model::PHOSPHOR);
        let mut left = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        let parts = geometry
            .into_iter()
            .map(|(group, mesh)| {
                // These assemblies are reused on every switch. Cache bounds before
                // Bevy releases CPU geometry, including for non-culled view parts.
                let bounds = mesh.get_aabb().expect("machined surfaces have vertices");
                left = left.min(bounds.center.x - bounds.half_extents.x);
                right = right.max(bounds.center.x + bounds.half_extents.x);
                Piece {
                    group,
                    mesh: Mesh3d(meshes.add(mesh)),
                    bounds,
                }
            })
            .collect();
        Self {
            parts,
            center: (left + right) * 0.5,
        }
    }
}

#[derive(Default)]
struct Workshop {
    patterns: HashMap<WeaponId, Pattern>,
    coatings: [Option<MeshMaterial3d<Surface>>; 2],
}

fn mount(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    rigs: Query<&crate::presentation::Rig>,
    displays: Query<&DisplayWeapon>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut poses: Query<&mut Transform>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut shop: Local<Workshop>,
) {
    let root = event.entity;
    let (weapon, held, carrier) = if let Ok(rig) = rigs.get(root) {
        if rig.arms || rig.knife {
            return;
        }
        (&rig.weapon, true, None)
    } else if let Ok(display) = displays.get(root) {
        (&display.weapon, false, display.carrier)
    } else {
        return;
    };
    let Some((blueprint, up)) = design(&weapon.0) else {
        return;
    };
    let joint = |tag: &str| {
        children
            .iter_descendants(root)
            .find(|&e| names.get(e).is_ok_and(|n| n.as_str() == tag))
    };
    let (Some(datum), Some(action), Some(brass)) =
        (joint("datum"), joint("mechanism"), joint("tag_brass"))
    else {
        warn!("Incomplete Station 09 socket tree for {}", weapon.0);
        return;
    };
    let finish = shop.coatings[usize::from(held)]
        .get_or_insert_with(|| {
            let coating = if held { weapon_surface } else { surface };
            MeshMaterial3d(surfaces.add(coating(Color::WHITE)))
        })
        .clone();
    let pattern = shop
        .patterns
        .entry(weapon.clone())
        .or_insert_with(|| Pattern::build(blueprint, up, &mut meshes));
    let pivot = if held || carrier.is_some() {
        blueprint.grip
    } else {
        Vec3::new(pattern.center, -12., 0.)
    };
    // The glTF root speaks source inches, its mechanism speaks millimetres.
    poses.get_mut(datum).expect("weapon datum").translation =
        Vec3::new(-pivot.x, pivot.z, -pivot.y) / 25.4;
    poses.get_mut(brass).expect("ejection port").translation =
        Vec3::new(blueprint.grip.x + 94., 0., 22.);
    commands.entity(root).insert(Assembly);
    if held {
        commands.entity(action).insert(ActionRoot {
            rig: root,
            weapon: weapon.clone(),
        });
    } else if let Some(owner) = carrier {
        commands.entity(action).insert(Carried {
            owner,
            weapon: weapon.clone(),
        });
    }
    for piece in &pattern.parts {
        let mut part = commands.spawn((
            ChildOf(action),
            piece.group,
            piece.mesh.clone(),
            finish.clone(),
            piece.bounds,
            Transform::IDENTITY,
        ));
        if held {
            part.insert((
                RenderLayers::layer(1),
                NoFrustumCulling,
                bevy_light::NotShadowCaster,
            ));
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use crate::rendering::native_model::NativeModelSurface;
    use serde_json::json;
    let mut query = world.query_filtered::<(
        Entity,
        Option<&crate::presentation::Rig>,
        Option<&DisplayWeapon>,
    ), With<Assembly>>();
    let mut rows = Vec::new();
    for (entity, rig, display) in query.iter(world) {
        let weapon = rig
            .map(|r| &r.weapon)
            .or_else(|| display.map(|d| &d.weapon));
        let mut pending = vec![entity];
        let mut groups = Vec::new();
        let mut native = 0;
        let mut visible_native = 0;
        let mut position = None;
        let mut visible = false;
        while let Some(e) = pending.pop() {
            if let Some(children) = world.get::<Children>(e) {
                pending.extend(children.iter());
            }
            let shown = world
                .get::<InheritedVisibility>(e)
                .is_some_and(|shown| shown.get());
            if world.get::<NativeModelSurface>(e).is_some() {
                native += 1;
                visible_native += usize::from(shown);
            }
            if world
                .get::<Name>(e)
                .is_some_and(|n| n.as_str() == "tag_flash")
            {
                position = world
                    .get::<GlobalTransform>(e)
                    .map(|p| p.translation().to_array());
            }
            let part = if let Some(group) = world.get::<Group>(e) {
                visible |= shown;
                format!("{group:?}")
            } else if world.get::<ActionRoot>(e).is_some() || world.get::<Carried>(e).is_some() {
                "ActionRoot".into()
            } else {
                continue;
            };
            if let Some(t) = world.get::<Transform>(e) {
                groups.push(json!({"part":part,"visible":shown,"translation":t.translation.to_array(),"rotation":t.rotation.to_array()}));
            }
        }
        let hands = rig.map(|r| motion::inspect_hands(world, &r.weapon));
        let source = world
            .get::<bevy::world_serialization::WorldAssetRoot>(entity)
            .and_then(|root| root.0.path())
            .map(ToString::to_string);
        rows.push(
            json!({"rig":entity.to_bits(),"held":rig.is_some(),"weapon":weapon,
            "visible":visible,"position":position,"source":source,
            "groups":groups,"hands":hands,"native_surfaces":native,
            "visible_native_surfaces":visible_native}),
        );
    }
    json!(rows)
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
    mut waves: Local<HashMap<WeaponId, (Mesh3d, MeshMaterial3d<Surface>)>>,
    mut signals: Query<(Entity, Ref<Beacon>, &mut Transform)>,
) {
    for (entity, beacon, mut pose) in &mut signals {
        if beacon.is_added() {
            let kind = &beacon.weapon;
            let parts = waves.entry(kind.clone()).or_insert_with(|| {
                let mut finish = surface(Color::BLACK);
                finish.base.emissive = match kind.0.as_str() {
                    RELAY => LinearRgba::rgb(0.01, 0.24, 0.23),
                    NINE_LIVES => LinearRgba::rgb(0.16, 0.035, 0.3),
                    SIREN => LinearRgba::rgb(0.29, 0.055, 0.008),
                    LAST_BROADCAST => LinearRgba::rgb(0.29, 0.19, 0.015),
                    UNDERTOW => LinearRgba::rgb(0.024, 0.074, 0.4),
                    MAELSTROM => LinearRgba::rgb(0.27, 0.014, 0.13),
                    id => accent(id).expect("station effect").to_linear(),
                };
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
fn all_original_receivers_have_separate_indexed_actions() {
    use bevy::mesh::VertexAttributeValues;
    let scene: serde_json::Value =
        serde_json::from_str(include_str!("models/socket.gltf")).unwrap();
    assert!(scene.get("meshes").is_none() && scene.get("animations").is_none());
    for design in &DESIGNS {
        for up in [false, true] {
            let id = if up { design.packed } else { design.id };
            let parts = (design.build)(up, design.colors[usize::from(up)] | Model::PHOSPHOR);
            assert!(parts.len() >= 3, "{id} needs an articulated mechanism");
            assert!(
                parts.iter().any(|(g, _)| *g == Group::Body),
                "{id} has no body"
            );
            for (group, mesh) in parts {
                let n = mesh.count_vertices();
                assert!(
                    n > 0 && mesh.attributes().all(|(_, v)| v.len() == n),
                    "{id} {group:?}"
                );
                assert!(
                    mesh.indices().unwrap().iter().all(|i| i < n),
                    "{id} {group:?}"
                );
                for attribute in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
                    let Some(VertexAttributeValues::Float32x3(values)) = mesh.attribute(attribute)
                    else {
                        panic!("missing surface data {id} {group:?}")
                    };
                    assert!(
                        values.iter().flatten().all(|x| x.is_finite()),
                        "{id} {group:?}"
                    );
                }
            }
        }
    }
}
