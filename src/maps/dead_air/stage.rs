//! Dead Air's set, built once per session. Opaque meshes share the multiplayer
//! equipment pass convention so they depth-test against the native actors.
mod evacuation;
mod horizon;
mod quay;
pub(super) mod rig;

use super::broadcast::Signal;

use crate::{GameState, gameplay::SessionEntity, session::SessionSetup};
#[cfg(feature = "renzora")]
use bevy::{light as bevy_light, pbr as bevy_pbr};
use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::{
        RenderApp,
        render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError},
    },
};
use bevy_light::{DirectionalLight, GlobalAmbientLight, PointLight};
use bevy_pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
    MaterialPlugin, MeshMaterial3d, StandardMaterial,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Finish {
    Metal,
    ViewModel,
    Horizon,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Finish)]
pub(crate) struct Storm {
    finish: Finish,
    #[uniform(100)]
    broadcast: Vec2,
}

impl From<&Storm> for Finish {
    fn from(storm: &Storm) -> Self {
        storm.finish
    }
}

pub(crate) type Surface = ExtendedMaterial<StandardMaterial, Storm>;

pub(crate) fn surface(color: Color) -> Surface {
    Surface {
        base: StandardMaterial {
            base_color: color,
            // Place solids before native smoke/tracers in the shared forward
            // phase, even when an effect lies beyond a batched mesh's centre.
            depth_bias: -256.,
            metallic: 0.24,
            perceptual_roughness: 0.44,
            ..default()
        },
        extension: Storm {
            finish: Finish::Metal,
            broadcast: Vec2::ZERO,
        },
    }
}

pub(crate) fn weapon_surface(color: Color) -> Surface {
    let mut weapon = surface(color);
    weapon.extension.finish = Finish::ViewModel;
    weapon
}

impl MaterialExtension for Storm {
    fn alpha_mode() -> Option<AlphaMode> {
        Some(AlphaMode::Blend)
    }

    fn fragment_shader() -> bevy::shader::ShaderRef {
        concat!(
            "embedded://",
            env!("CARGO_PKG_NAME"),
            "/maps/dead_air/stage/storm.wesl"
        )
        .into()
    }

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(fragment) = &mut descriptor.fragment {
            match key.bind_group_data {
                Finish::ViewModel => fragment.shader_defs.push("DA_VIEWMODEL".into()),
                Finish::Horizon => fragment.shader_defs.push("DA_HORIZON".into()),
                Finish::Metal => {}
            }
            if let Some(Some(target)) = fragment.targets.first_mut() {
                target.format = crate::rendering::frame::NATIVE_COLOR_FORMAT;
                target.blend = None;
            }
        }
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.format = crate::rendering::frame::NATIVE_DEPTH_FORMAT;
            depth.depth_write_enabled = Some(true);
            // Apply the sort bias above only to draw order, never to geometry.
            depth.bias.constant = 0;
        }
        Ok(())
    }
}

pub(super) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_none() {
        return;
    }
    if !app.is_plugin_added::<bevy_light::LightPlugin>() {
        app.add_plugins(bevy_light::LightPlugin);
    }
    if !app.is_plugin_added::<bevy_pbr::PbrPlugin>() {
        app.add_plugins(bevy_pbr::PbrPlugin {
            // glTF rigs only drive bones. The native pipeline owns their draw.
            gltf_enable_standard_materials: false,
            use_gpu_instance_buffer_builder: false,
            prepass_enabled: false,
            ..default()
        });
    }
    bevy::asset::embedded_asset!(app, "stage/storm.wesl");
    app.add_plugins(MaterialPlugin::<Surface>::default())
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb_u8(159, 195, 218),
            brightness: 420.,
            ..default()
        })
        .add_systems(
            OnEnter(GameState::StartingSession),
            assemble.in_set(SessionSetup::World),
        )
        .add_systems(
            Update,
            (sweep, tune_sky.run_if(resource_changed::<Signal>))
                .run_if(in_state(GameState::Playing)),
        );
}

#[derive(Component)]
struct Horizon;

// Carry only the phase and its start time. Kill counts and shield recharges
// never restart a pulse or trigger another material upload.
fn tune_sky(
    signal: Res<Signal>,
    time: Res<Time>,
    sky: Single<&MeshMaterial3d<Surface>, With<Horizon>>,
    mut surfaces: ResMut<Assets<Surface>>,
) {
    let phase = match *signal {
        Signal::Live(_) => 1.,
        Signal::Shield(_) => 2.,
        _ => 0.,
    };
    if surfaces.get(&sky.0).unwrap().extension.broadcast.x != phase {
        surfaces.get_mut(&sky.0).unwrap().extension.broadcast =
            Vec2::new(phase, time.elapsed_secs_wrapped());
    }
}

#[derive(Component)]
enum Motion {
    Spin(Vec3),
    Adrift,
    Breach(f32),
    Suspended,
}

fn sweep(time: Res<Time>, mut moving: Query<(&Motion, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (motion, mut pose) in &mut moving {
        match *motion {
            Motion::Spin(speed) => pose.rotate(Quat::from_scaled_axis(speed * time.delta_secs())),
            Motion::Breach(phase) => {
                let wave = t * 0.55 + phase;
                pose.translation.y = -8.6 + 2.8 * wave.sin();
                pose.rotation = Quat::from_euler(
                    EulerRot::XYZ,
                    0.32 * wave.cos(),
                    0.15 * phase.sin(),
                    0.16 * (wave * 1.3).cos(),
                );
            }
            Motion::Adrift => {
                pose.translation.y = -1.23 + (t * 1.2).sin() * 0.33;
                pose.rotation = Quat::from_euler(
                    EulerRot::YZX,
                    -0.23,
                    -0.21 + 0.038 * (t * 0.81).cos(),
                    0.072 + 0.04 * t.sin(),
                );
            }
            Motion::Suspended => {
                pose.rotation = Quat::from_euler(
                    EulerRot::XYZ,
                    0.068 * (t * 0.86).sin(),
                    0.16 * (t * 0.43).cos(),
                    0.095 * (t * 0.89).sin(),
                );
            }
        }
    }
}

fn assemble(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
) {
    let mut sky = surface(Color::WHITE);
    sky.extension.finish = Finish::Horizon;
    sky.base.cull_mode = Some(bevy::render::render_resource::Face::Front);
    commands.spawn((
        SessionEntity,
        Horizon,
        Name::new("The eye of the storm"),
        // The lower face coincides with the projected sea (-5 m) so wrecks
        // enter and leave the water as they pitch.
        Mesh3d(meshes.add(Cuboid::new(190., 100., 190.))),
        Transform::from_xyz(0., 45., 0.),
        MeshMaterial3d(surfaces.add(sky)),
    ));
    let finish = surfaces.add(surface(Color::WHITE));
    let mut place =
        |name: &'static str, mesh: Handle<Mesh>, position: Vec3, motion: Option<Motion>| {
            let mut entity = commands.spawn((
                SessionEntity,
                Name::new(name),
                Mesh3d(mesh),
                MeshMaterial3d(finish.clone()),
                Transform::from_translation(position),
            ));
            if let Some(motion) = motion {
                entity.insert(motion);
            }
        };
    place(
        "Relay platform",
        meshes.add(rig::deck().build()),
        Vec3::ZERO,
        None,
    );
    place(
        "Broadcast tower",
        meshes.add(rig::mast().build()),
        Vec3::ZERO,
        None,
    );
    place(
        "Resonator",
        meshes.add(rig::coil().build()),
        Vec3::Y * 9.,
        Some(Motion::Spin(Vec3::NEG_Y * 0.7)),
    );
    let fan = meshes.add(rig::fan().build());
    for &center in &super::BUILDINGS {
        place(
            "Station",
            meshes.add(rig::station(center).build()),
            center,
            None,
        );
        for side in [-1., 1.] {
            place(
                "Ventilator",
                fan.clone(),
                center + Vec3::new(center.x.signum() * 3.135, 1.33, side * 1.03),
                Some(Motion::Spin(Vec3::X * (side * 2.35))),
            );
        }
        if center.z < 0. && center.x < 0. {
            place(
                "Turbine",
                meshes.add(rig::turbine().build()),
                center + rig::ROTOR,
                Some(Motion::Spin(Vec3::NEG_Z * 0.86)),
            );
        } else if center.z < 0. {
            place(
                "Receiver",
                meshes.add(rig::dish().build()),
                center + Vec3::Y * 5.3,
                Some(Motion::Spin(Vec3::Y * 0.38)),
            );
        }
    }
    let cargo = meshes.add(rig::cargo().build());
    for &center in &super::CARGO {
        place("Freight", cargo.clone(), center, None);
    }
    for side in [-1., 1.] {
        place(
            if side < 0. {
                "Orpheum"
            } else {
                "Isolation ward"
            },
            meshes.add(super::wings::hall(side).build()),
            Vec3::ZERO,
            None,
        );
        place(
            "Sloping approach",
            meshes.add(super::wings::apron(side).build()),
            Vec3::ZERO,
            None,
        );
        for end in [-1., 1.] {
            place(
                "Service pier",
                meshes.add(quay::dock(side, end).build()),
                Vec3::ZERO,
                None,
            );
        }
        place(
            "Evacuation line",
            meshes.add(evacuation::line(side).build()),
            Vec3::ZERO,
            None,
        );
    }
    let port = Vec3::new(32., 0., -30.);
    place("Derrick 09", meshes.add(rig::crane().build()), port, None);
    place(
        "Slung container",
        meshes.add(rig::sling().build()),
        port + rig::BOOM,
        Some(Motion::Suspended),
    );
    place(
        "Last supply ship",
        meshes.add(rig::wreck().build()),
        Vec3::new(-4., -1.23, 37.),
        Some(Motion::Adrift),
    );
    let rock = Vec3::new(-70., 0., -3.);
    place(
        "Fog station",
        meshes.add(horizon::headland().build()),
        rock,
        None,
    );
    place(
        "Fresnel light",
        meshes.add(horizon::fresnel().build()),
        rock + Vec3::Y * 17.3,
        Some(Motion::Spin(Vec3::Y * 0.84)),
    );
    let arm = meshes.add(horizon::arm().build());
    for (x, z, phase) in [
        (64., -14., 0.),
        (61., -3., 1.7),
        (66., 6., 2.4),
        (62., 17., 0.7),
    ] {
        place(
            "Breach",
            arm.clone(),
            Vec3::new(x, -8., z),
            Some(Motion::Breach(phase)),
        );
    }
    let repeater = meshes.add(rig::repeater().build());
    for (x, z, yaw) in [
        (-35., -53., 0.4),
        (74., 17., 1.2),
        (-54., 31., 2.1),
        (18., 52., 2.7),
    ] {
        commands.spawn((
            SessionEntity,
            Name::new("Offshore repeater"),
            Mesh3d(repeater.clone()),
            MeshMaterial3d(finish.clone()),
            Transform::from_xyz(x, 0., z).with_rotation(Quat::from_rotation_y(yaw)),
        ));
    }
    for (color, lux, direction) in [
        (
            Color::srgb_u8(161, 206, 255),
            3800.,
            Vec3::new(0.4, -0.83, 0.6),
        ),
        (
            Color::srgb_u8(241, 146, 96),
            1750.,
            Vec3::new(-0.9, -0.28, -0.42),
        ),
    ] {
        commands.spawn((
            SessionEntity,
            DirectionalLight {
                color,
                illuminance: lux,
                ..default()
            },
            Transform::default().looking_to(direction, Vec3::Y),
        ));
    }
    let mut lamp = |point: Vec3, color: Color| {
        commands.spawn((
            SessionEntity,
            PointLight {
                color,
                intensity: 52_000.,
                range: 8.,
                radius: 0.4,
                ..default()
            },
            Transform::from_translation(point),
        ));
    };
    for &center in &super::BUILDINGS {
        for sign in [-1., 1.] {
            lamp(
                center + Vec3::new(0., 2.9, sign * 3.4),
                rig::zone_color(center),
            );
        }
    }
    // Keep the centre aisles legible while the wings identify themselves
    // from the deck through distinct pools of light at their entrances.
    for (x, z, rgb) in [
        (-37.5, -5.25, 0xff9349),
        (-37.5, 5.25, 0xff9e42),
        (-45., -5.25, 0xfa3643),
        (-45., 5.25, 0xff4e46),
        (-42., 0., 0xffbf58),
        (-31., 0., 0xff6647),
        (37.5, -5.25, 0xff295e),
        (37.5, 5.25, 0x50ffae),
        (46.5, -5.25, 0x39caea),
        (46.5, 5.25, 0xffab55),
        (42., 0., 0x82fcff),
        (31., 0., 0x30eed4),
    ] {
        lamp(
            Vec3::new(x, 3.7 + super::wings::floor(x), z),
            Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
        );
    }
    for x in [-2.8, 2.8] {
        for z in [-2.8, 2.8] {
            lamp(Vec3::new(x, 2.4, z), Color::srgb_u8(255, 64, 30));
        }
    }
}
