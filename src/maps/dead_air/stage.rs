//! Dead Air's set, built once per session. Opaque meshes share the multiplayer
//! equipment pass convention so they depth-test against the native actors.
mod rig;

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
struct Rotor(f32);

fn sweep(time: Res<Time>, mut rotors: Query<(&Rotor, &mut Transform)>) {
    for (rpm, mut pose) in &mut rotors {
        pose.rotate_y(rpm.0 * time.delta_secs());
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
        Mesh3d(meshes.add(Cuboid::new(190., 190., 190.))),
        MeshMaterial3d(surfaces.add(sky)),
    ));
    let finish = surfaces.add(surface(Color::WHITE));
    let mut place = |name: &'static str, mesh: Handle<Mesh>, position: Vec3, speed: f32| {
        let mut entity = commands.spawn((
            SessionEntity,
            Name::new(name),
            Mesh3d(mesh),
            MeshMaterial3d(finish.clone()),
            Transform::from_translation(position),
        ));
        if speed != 0. {
            entity.insert(Rotor(speed));
        }
    };
    place(
        "Relay platform",
        meshes.add(rig::deck().build()),
        Vec3::ZERO,
        0.,
    );
    place(
        "Broadcast tower",
        meshes.add(rig::mast().build()),
        Vec3::ZERO,
        0.,
    );
    place(
        "Resonator",
        meshes.add(rig::coil().build()),
        Vec3::Y * 9.,
        -0.7,
    );
    let dish = meshes.add(rig::dish().build());
    for &center in &super::BUILDINGS {
        place(
            "Station",
            meshes.add(rig::station(center).build()),
            center,
            0.,
        );
        if center.z < 0. {
            place(
                "Receiver",
                dish.clone(),
                center + Vec3::Y * 5.3,
                center.x.signum() * 0.38,
            );
        }
    }
    let cargo = meshes.add(rig::cargo().build());
    for &center in &super::CARGO {
        place("Freight", cargo.clone(), center, 0.);
    }
    let repeater = meshes.add(rig::repeater().build());
    for (x, z, yaw) in [
        (-35., -53., 0.4),
        (62., 12., 1.2),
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
    for x in [-2.8, 2.8] {
        for z in [-2.8, 2.8] {
            lamp(Vec3::new(x, 2.4, z), Color::srgb_u8(255, 64, 30));
        }
    }
}
