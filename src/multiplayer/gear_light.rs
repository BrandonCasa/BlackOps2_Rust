//! Lighting for skinned multiplayer gear in the native color pass.
//! Hands and attachments share one eye sample. Third-person equipment uses
//! the nearest actor sample so a player in shade doesn't inherit the sun.
use super::{
    combat::{LocalPlayer, Soldier},
    network::MAX_PLAYERS,
};
use crate::{
    assets::SOURCE_UNIT_METERS,
    native_fx::lighting::Source,
    rendering::{
        material, model_lighting::ModelLightingSource, native::NativeWorldScene,
        reflection::ReflectionWorld,
    },
};
use bevy::{
    prelude::*,
    render::{
        render_resource::{Buffer, BufferDescriptor, BufferUsages, ShaderType, encase},
        renderer::{RenderDevice, RenderQueue},
    },
};

const SAMPLES: usize = MAX_PLAYERS as usize + 1;

#[derive(Clone, Copy, Default, PartialEq, ShaderType)]
struct Sample {
    position: Vec4,
    direction: Vec4,
    direct: Vec4,
    ambient: [Vec4; 9],
}

#[derive(Clone, Default, PartialEq, ShaderType)]
struct Frame {
    parameters: Vec4,
    probe: [Vec4; 3],
    samples: [Sample; SAMPLES],
}

#[derive(Resource)]
pub(super) struct Lighting {
    pub buffer: Buffer,
    pub reflection: Option<Handle<Image>>,
    uploaded: Option<(usize, Frame)>,
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &World) -> Option<serde_json::Value> {
    let (index, frame) = world.get_resource::<Lighting>()?.uploaded.as_ref()?;
    let eye = frame.samples[0];
    Some(serde_json::json!({
        "reflection_probe": index,
        "exposure": frame.parameters.x,
        "actors": frame.parameters.y as usize - 1,
        "ads": frame.parameters.z,
        "eye": eye.position.truncate(),
        "light_direction": eye.direction.truncate(),
        "direct": eye.direct.truncate(),
        "visibility": eye.direct.w,
        "ambient": eye.ambient.map(|v| v.truncate()),
    }))
}

pub(super) fn install(app: &mut App) {
    bevy::shader::load_shader_library!(app, "gear_light.wesl");
    app.add_systems(Startup, setup).add_systems(Last, update);
}

fn setup(mut commands: Commands, device: Res<RenderDevice>) {
    commands.insert_resource(Lighting {
        buffer: device.create_buffer(&BufferDescriptor {
            label: Some("Multiplayer model light grid"),
            size: Frame::min_size().get(),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
        reflection: None,
        uploaded: None,
    });
}

fn sample(
    grid: &ModelLightingSource,
    scene: &NativeWorldScene,
    lights: &Source,
    origin: Vec3,
) -> Sample {
    let cell = grid.grid.sample(origin);
    let (direction, radiance) = lights.direct(
        origin,
        cell.primary_light,
        scene.sun_position.truncate(),
        scene.sun_diffuse.truncate(),
    );
    Sample {
        position: (Vec3::new(origin.x, origin.z, -origin.y) * SOURCE_UNIT_METERS).extend(1.),
        direction: direction.extend(0.),
        direct: (radiance * cell.visibility).extend(cell.visibility),
        ambient: grid
            .coefficients
            .harmonics(&cell.coefficients[..cell.count])
            .map(|v| v.extend(0.)),
    }
}

fn update(
    grid: Option<Res<ModelLightingSource>>,
    lights: Option<Res<Source>>,
    probes: Option<Res<ReflectionWorld>>,
    camera: Query<&NativeWorldScene>,
    local: Query<&crate::weapons::WeaponInventory, With<LocalPlayer>>,
    actors: Query<&GlobalTransform, (With<Soldier>, Without<LocalPlayer>)>,
    mut lighting: ResMut<Lighting>,
    mut bytes: Local<Vec<u8>>,
    server: Res<AssetServer>,
    queue: Res<RenderQueue>,
) {
    let (Some(grid), Some(lights), Some(probes), Ok(scene)) =
        (grid, lights, probes, camera.single())
    else {
        return;
    };
    let index = probes.select(scene.camera_origin);
    let probe = &probes.probes[index];
    if lighting
        .uploaded
        .as_ref()
        .is_none_or(|(last, _)| *last != index)
        || probes.is_changed()
    {
        lighting.reflection = Some(material::image(&server, &probe.reflection_image));
    }
    let mut frame = Frame {
        probe: std::array::from_fn(|i| Vec4::from_slice(&probe.lighting_sh[i * 4..i * 4 + 4])),
        ..default()
    };
    frame.samples[0] = sample(&grid, scene, &lights, scene.camera_origin);
    let mut count = 1;
    for (slot, transform) in frame.samples[1..].iter_mut().zip(actors.iter()) {
        let p = transform.translation();
        let origin = Vec3::new(p.x, -p.z, p.y) / SOURCE_UNIT_METERS;
        *slot = sample(&grid, scene, &lights, origin);
        count += 1;
    }
    let ads = local.single().map_or(0., |gun| gun.ads);
    frame.parameters = Vec4::new(scene.hdr_control0.x, count as f32, ads, 0.);
    if lighting
        .uploaded
        .as_ref()
        .is_some_and(|(last, prev)| *last == index && *prev == frame)
    {
        return;
    }
    bytes.clear();
    encase::StorageBuffer::new(&mut *bytes)
        .write(&frame)
        .expect("equipment lighting layout");
    queue.write_buffer(&lighting.buffer, 0, &bytes);
    // Materials only need a rebind when the reflection handle changes.
    lighting.bypass_change_detection().uploaded = Some((index, frame));
}

#[cfg(test)]
#[test]
fn equipment_lighting_storage_holds_camera_and_every_player() {
    let frame = Frame::default();
    let mut bytes = encase::StorageBuffer::new(Vec::<u8>::new());
    bytes.write(&frame).unwrap();
    let size = bytes.into_inner().len();
    assert_eq!(size, (4 + 12 * SAMPLES) * 16);
    assert_eq!(size as u64, Frame::min_size().get());
}
