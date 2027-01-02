//! Dead Air's set, built once per session. Opaque meshes share the multiplayer
//! equipment pass convention so they depth-test against the native actors.
mod evacuation;
pub(crate) mod exports;
mod horizon;
mod pbr;
pub(crate) use pbr::actor_sky;
mod quay;
pub(crate) mod rig;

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
use bevy_light::{
    CascadeShadowConfigBuilder, DirectionalLight, GlobalAmbientLight, NotShadowCaster, PointLight,
};
use bevy_pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
    MaterialPlugin, MeshMaterial3d, StandardMaterial,
};

// World-space direction to the corona in storm.wesl and its linear light tint.
const ECLIPSE: Vec3 = Vec3::new(0.43, 0.23, -1.);
const ECLIPSE_TINT: Vec3 = Vec3::new(1., 0.565, 0.30);
pub(crate) const SKY_FILL: Vec3 = Vec3::new(-0.64, 1., 0.62);
/// Native actors and particles share this blue-grey diffuse sky key.
pub(crate) const ACTOR_FILL: Vec3 = Vec3::new(2.25, 3.36, 4.72);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Finish {
    Metal,
    Horizon,
    Asset,
    HeldAsset,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(Finish)]
pub(crate) struct Storm {
    finish: Finish,
    #[uniform(100)]
    broadcast: Vec2,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    finishes: Handle<Image>,
    #[texture(103, dimension = "cube")]
    #[sampler(104)]
    probe: Handle<Image>,
    #[uniform(105)]
    diffuse_sky: [Vec4; 9],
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
            finishes: pbr::MAPS,
            probe: pbr::PROBE,
            diffuse_sky: pbr::actor_sky().1.map(|term| term.extend(0.)),
        },
    }
}

/// glTF materials already carry the authored base, normal, AO, emission and
/// metallic/roughness textures. Preserve their UV sets, transforms and factors.
pub(crate) fn asset_surface(mut base: StandardMaterial, held: bool) -> Surface {
    let mut material = surface(Color::WHITE);
    base.depth_bias = material.base.depth_bias;
    material.base = base;
    material.extension.finish = if held {
        Finish::HeldAsset
    } else {
        Finish::Asset
    };
    material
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
        if let Some(depth) = &mut descriptor.depth_stencil {
            // Apply the sort bias above only to draw order, never to geometry.
            depth.bias.constant = 0;
        }
        // Bevy also specializes this material for its depth-only shadow pass.
        // Only the forward pass uses the native colour and stencil targets.
        let Some(fragment) = &mut descriptor.fragment else {
            return Ok(());
        };
        let Some(Some(target)) = fragment.targets.first_mut() else {
            return Ok(());
        };
        target.format = crate::rendering::frame::NATIVE_COLOR_FORMAT;
        target.blend = None;
        match key.bind_group_data {
            Finish::Horizon => fragment.shader_defs.push("DA_HORIZON".into()),
            Finish::Asset => fragment.shader_defs.push("DA_ASSET".into()),
            Finish::HeldAsset => {
                fragment.shader_defs.push("DA_ASSET".into());
                // Remap weapon depth before rasterization. Changing fragment
                // depth cannot recover faces clipped by the world near plane.
                descriptor.vertex.shader = fragment.shader.clone();
                descriptor.vertex.shader_defs.push("DA_VIEWMODEL".into());
            }
            Finish::Metal => {}
        }
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.format = crate::rendering::frame::NATIVE_DEPTH_FORMAT;
            depth.depth_write_enabled = Some(true);
        }
        Ok(())
    }
}

pub(super) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_none() {
        return;
    }
    app.add_systems(
        Update,
        exports::fit_props.run_if(in_state(GameState::Playing)),
    );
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
    pbr::install(app);
    app.add_plugins(MaterialPlugin::<Surface>::default())
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb_u8(155, 190, 227),
            brightness: 465.,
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

pub(super) fn assemble(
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
        NotShadowCaster,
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
    // The low key casts down the deck from the eclipse in storm.wesl. Spend
    // the shadow resolution on the playable decks before the mist takes over.
    commands.spawn((
        SessionEntity,
        DirectionalLight {
            color: Color::linear_rgb(ECLIPSE_TINT.x, ECLIPSE_TINT.y, ECLIPSE_TINT.z),
            illuminance: 2260.,
            shadow_maps_enabled: true,
            shadow_depth_bias: 0.008,
            shadow_normal_bias: 1.4,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 3,
            first_cascade_far_bound: 8.,
            maximum_distance: 68.,
            ..default()
        }
        .build(),
        Transform::default().looking_to(-ECLIPSE, Vec3::Y),
    ));
    commands.spawn((
        SessionEntity,
        DirectionalLight {
            color: Color::srgb_u8(161, 206, 255),
            illuminance: 650.,
            ..default()
        },
        Transform::default().looking_to(-SKY_FILL, Vec3::Y),
    ));
    let mut lamp = |point: Vec3, color: Color, intensity: f32, range: f32, radius: f32| {
        commands.spawn((
            SessionEntity,
            PointLight {
                color,
                intensity,
                range,
                radius,
                ..default()
            },
            Transform::from_translation(point),
        ));
    };
    for &center in &super::BUILDINGS {
        // Spill from the weapon rack and paired cage lamps on each awning.
        lamp(
            center + Vec3::new(-center.x.signum() * 3.48, 1.9, 0.),
            rig::zone_color(center),
            4300.,
            3.45,
            0.46,
        );
        for sign in [-1., 1.] {
            for x in [-2.33, 2.33] {
                lamp(
                    center + Vec3::new(x, 2.76, sign * 3.06),
                    Color::srgb_u8(255, 189, 125),
                    12_900.,
                    4.35,
                    0.21,
                );
            }
        }
    }
    // Keep the centre aisles legible while the wings identify themselves
    // from the deck through distinct pools of light at their entrances.
    for (x, z, rgb) in [
        (-37.5, -5.25, 0xffac69),
        (-37.5, 5.25, 0xffc389),
        (-46.5, -5.25, 0xff6053),
        (-46.5, 5.25, 0xff7450),
        (-42., 0., 0xffd195),
        (-31., 0., 0xff8355),
        (37.5, -5.25, 0xff5079),
        (37.5, 5.25, 0x89ffc9),
        (46.5, -5.25, 0x7ed6ff),
        (46.5, 5.25, 0xffbc79),
        (42., 0., 0xb6f6ff),
        (31., 0., 0x6cf4e1),
    ] {
        lamp(
            Vec3::new(x, 3.7 + super::wings::floor(x), z),
            Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
            49_000.,
            8.,
            0.45,
        );
    }
    for x in [-2.8, 2.8] {
        for z in [-2.8, 2.8] {
            lamp(
                Vec3::new(x, 2.68, z),
                Color::srgb_u8(255, 72, 43),
                26_000.,
                6.5,
                0.32,
            );
        }
    }
    lamp(
        Vec3::Y * 8.8,
        Color::srgb_u8(86, 252, 255),
        62_000.,
        7.5,
        1.2,
    );
}
