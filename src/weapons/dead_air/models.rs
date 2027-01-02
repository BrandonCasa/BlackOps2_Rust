//! Native Blender GLB assemblies are shared by first person, co-op and pickups.
//! The mesh-free scene is the socket hierarchy for the mechanism and effects.
mod assets;
mod motion;
use super::*;
use crate::maps::dead_air::stage::{Surface, surface};
use bevy::ecs::system::EntityCommands;
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::render::RenderApp;
use bevy_pbr::MeshMaterial3d;
pub(crate) use motion::{Foley, Mechanism, bend_arm, foley, remote};
use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, TAU},
};

const SOCKET_SCENE: &str = concat!(
    "embedded://",
    env!("CARGO_PKG_NAME"),
    "/weapons/dead_air/models/socket.gltf#Scene0"
);

pub(crate) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_some() {
        bevy::asset::embedded_asset!(app, "models/socket.gltf");
        motion::install(app);
        assets::install(app);
        app.add_systems(Update, resonate.run_if(in_state(GameState::Playing)));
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
    // Rear and front X, optical axis Y and eye relief in receiver millimetres.
    sight: [f32; 4],
    colors: [u32; 2],
    grip: Vec3,
}

// Grip datum is the origin of the hand socket, expressed relative to the
// muzzle reference. Only this calibration is shared with the player's hands.
const DESIGNS: [Design; 8] = [
    Design {
        id: RIPTIDE,
        packed: WHITEWATER,
        sight: [-147.2, 30.2, 55., 369.8],
        colors: [0x37e2ec, 0x89fef7],
        grip: Vec3::new(-276., -32., 0.),
    },
    Design {
        id: CUTLASS,
        packed: BROADSIDE,
        sight: [-627., -67., 38., 273.],
        colors: [0xff812f, 0xff2941],
        grip: Vec3::new(-624., -66., 0.),
    },
    Design {
        id: MORSE,
        packed: MAYDAY,
        sight: [-602., -87., 68., 282.],
        colors: [0x9fef4e, 0xffe334],
        grip: Vec3::new(-572., -37., 0.),
    },
    Design {
        id: HARPOON,
        packed: LEVIATHAN,
        sight: [-940., -601., 58., 198.],
        colors: [0x538aff, 0xbe6eff],
        grip: Vec3::new(-894., -55., 0.),
    },
    Design {
        id: CORONA,
        packed: SOLAR_FLARE,
        sight: [-290.4, -98.25, 22., 420.],
        colors: [0xff5b1f, 0xffd458],
        grip: Vec3::new(-304., -58., 0.),
    },
    Design {
        id: RELAY,
        packed: NINE_LIVES,
        sight: [-690., -117., 101., 262.],
        colors: [0x2cfde4, 0xbd55ff],
        grip: Vec3::new(-628., -81., 0.),
    },
    Design {
        id: SIREN,
        packed: LAST_BROADCAST,
        sight: [-683., -286., 143., 245.],
        colors: [0xff6325, 0xffd34b],
        grip: Vec3::new(-754., -22., 0.),
    },
    Design {
        id: UNDERTOW,
        packed: MAELSTROM,
        sight: [-443., -60., 69., 220.],
        colors: [0x478eff, 0xff398e],
        grip: Vec3::new(-371., -55., 0.),
    },
];

fn design(id: &str) -> Option<(&'static Design, bool)> {
    DESIGNS
        .iter()
        .find(|d| d.id == id || d.packed == id)
        .map(|d| (d, d.packed == id))
}

pub(crate) fn is_custom(id: &WeaponId) -> bool {
    assets::path(&id.0).is_some()
}

/// Camera-space socket pose that puts both sight marks on the optical axis.
/// The mechanism remains free to move about its own pivots after aiming.
pub(crate) fn sight_pose(id: &WeaponId) -> Option<Transform> {
    assets::path(&id.0)?;
    Some(design(&id.0)?.0.aim_pose())
}

impl Design {
    fn aim_pose(&self) -> Transform {
        let [rear, _, height, relief] = self.sight;
        let aim = Vec3::new(rear - relief, height, 0.);
        let orientation = crate::presentation::viewmodel_basis();
        Transform::from_translation(orientation * ((self.grip - aim) * 0.001))
            .with_rotation(orientation)
    }
}

pub(crate) fn available(id: &str) -> bool {
    matches!(
        id,
        RELAY | NINE_LIVES | SIREN | LAST_BROADCAST | UNDERTOW | MAELSTROM
    ) || assets::path(id).is_some()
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
    /// Current support-hand contact in the action's millimetre frame.
    pub(crate) support: Option<Vec3>,
}

#[derive(Component)]
pub(crate) struct Assembly {
    #[cfg(feature = "dev-tools")]
    draws: usize,
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use crate::rendering::native_model::NativeModelSurface;
    use serde_json::json;
    let eye = world
        .query_filtered::<&GlobalTransform, With<crate::rendering::GameCamera>>()
        .single(world)
        .ok()
        .map(|pose| pose.to_matrix().inverse());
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
        let mut visible_draws = 0;
        let mut position = None;
        let mut sights = None;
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
            if shown
                && world.get::<Mesh3d>(e).is_some()
                && world.get::<MeshMaterial3d<Surface>>(e).is_some()
                && world
                    .get::<ChildOf>(e)
                    .is_some_and(|p| world.get::<Group>(p.parent()).is_some())
            {
                visible_draws += 1;
            }
            if world
                .get::<Name>(e)
                .is_some_and(|n| n.as_str() == "tag_flash")
            {
                position = world
                    .get::<GlobalTransform>(e)
                    .map(|p| p.translation().to_array());
            }
            if let (Some(eye), Some(action), Some(pose)) = (
                eye,
                world.get::<ActionRoot>(e),
                world.get::<GlobalTransform>(e),
            ) && let Some((blueprint, _)) = design(&action.weapon.0)
            {
                let [rear, front, height, _] = blueprint.sight;
                let model_to_eye = eye * pose.to_matrix();
                sights = Some([rear, front].map(|x| {
                    model_to_eye
                        .transform_point3(Vec3::new(x, height, 0.))
                        .to_array()
                }));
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
            "glb":weapon.and_then(|id|assets::path(&id.0)),
            "draws":world.get::<Assembly>(entity).map(|a|a.draws),
            "visible_draws":visible_draws,
            "groups":groups,"hands":hands,"sights_in_camera":sights,"native_surfaces":native,
            "visible_native_surfaces":visible_native}),
        );
    }
    json!(rows)
}

fn ring(radius: f32, wire: f32) -> Mesh {
    Torus::new(radius - wire, radius + wire)
        .mesh()
        .minor_resolution(6)
        .major_resolution(24)
        .build()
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
fn both_sight_marks_meet_the_camera_axis_at_full_aim() {
    for blueprint in &DESIGNS {
        let [rear, front, height, relief] = blueprint.sight;
        assert!(front > rear && relief > 100.);
        for name in [blueprint.id, blueprint.packed] {
            let aim = blueprint.aim_pose();
            for x in [rear, front] {
                let local = Vec3::new(x, height, 0.) - blueprint.grip;
                let mark = aim.transform_point(local * 0.001);
                assert!(
                    mark.xy().length() < 0.0001 && mark.z < -0.1,
                    "{name} {mark:?}"
                );
            }
        }
    }
}

#[test]
fn socket_scene_has_no_models_or_motion() {
    let scene: serde_json::Value =
        serde_json::from_str(include_str!("models/socket.gltf")).unwrap();
    assert!(scene.get("meshes").is_none() && scene.get("animations").is_none());
}
