//! Short, directional gas plumes. The shared mesh starts at the bore and
//! extends along local +Y, the same axis used by the tracer.
use super::{EffectMaterial, EffectPass, Palette};
use bevy::{
    asset::RenderAssetUsages,
    mesh::PrimitiveTopology,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use bevy_pbr::{MeshMaterial3d, StandardMaterial};
use std::{f32::consts::PI, time::Duration};

const LIFE: Duration = Duration::from_millis(18);
const OPACITY: [f32; 4] = [0.95, 0.58, 0.24, 0.06];

pub(super) struct Plume {
    mesh: Handle<Mesh>,
    stages: [Handle<EffectMaterial>; OPACITY.len()],
}

#[derive(Component)]
pub(super) struct Flash(Duration);

// Two intersecting axial sheets and uneven side jets keep the flame legible
// from directly behind the barrel without a disk facing the camera.
fn ribbons() -> Mesh {
    let mut positions = Vec::new();
    let mut uv = Vec::new();
    let mut colors = Vec::<[f32; 4]>::new();
    const STEPS: usize = 8;
    for (angle, reach, spread, width, strength) in [
        (0.0_f32, 1., 0., 0.079, 0.92),
        (1.57, 0.88, 0., 0.064, 0.80),
        (0.32, 0.67, 0.23, 0.070, 0.61),
        (1.24, 0.49, 0.33, 0.061, 0.51),
        (2.75, 0.50, 0.21, 0.044, 0.53),
        (3.31, 0.78, 0.31, 0.076, 0.68),
        (4.13, 0.43, 0.19, 0.050, 0.48),
        (5.40, 0.61, 0.30, 0.063, 0.58),
    ] {
        let radial = Vec3::new(angle.cos(), 0., angle.sin());
        let across = radial.cross(Vec3::Y);
        let mut vertex = |i: usize, side: f32| {
            let t = i as f32 / STEPS as f32;
            let radius = width * 6.75 * t * (1. - t).powi(2);
            let center = Vec3::Y * (reach * t) + radial * (spread * t * (0.85 + 0.15 * t));
            positions.push((center + across * (side * radius)).to_array());
            uv.push([
                if i == 0 || i == STEPS {
                    0.5
                } else {
                    0.5 + side * 0.5
                },
                t,
            ]);
            colors.push([1., 1., 1., strength]);
        };
        for i in 0..STEPS {
            if i != 0 {
                vertex(i, -1.);
                vertex(i, 1.);
                vertex(i + 1, -1.);
            }
            if i + 1 != STEPS {
                vertex(i, 1.);
                vertex(i + 1, 1.);
                vertex(i + 1, -1.);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.compute_flat_normals();
    mesh
}

fn flame(x: f32, t: f32) -> [u8; 4] {
    let edge = (x + 0.11 * (t * 19.).sin() * (1. - x.abs())).abs();
    let curl = 0.86 + 0.14 * (t * 33. + x * 5. + (x * 10. - t * 24.).sin()).cos();
    let density = (1. - edge * edge).powi(2) * (1. - t * t) * (t * 9.).min(1.) * curl;
    let hot = (-edge * edge * 5.).exp() * (1. - t).sqrt();
    [
        255,
        (71. + 184. * hot) as u8,
        (10. + 189. * hot * hot) as u8,
        (255. * density) as u8,
    ]
}

pub(super) fn prepare(
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
    materials: &mut Assets<EffectMaterial>,
) -> Plume {
    const SIZE: u32 = 64;
    let mut data = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            data.extend(flame(
                2. * x as f32 / (SIZE - 1) as f32 - 1.,
                y as f32 / (SIZE - 1) as f32,
            ));
        }
    }
    let texture = images.add(Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let stages = OPACITY.map(|opacity| {
        materials.add(EffectMaterial {
            base: StandardMaterial {
                base_color: Color::linear_rgba(2.6, 1.5, 0.95, opacity),
                base_color_texture: Some(texture.clone()),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                cull_mode: None,
                ..default()
            },
            extension: EffectPass {},
        })
    });
    Plume {
        mesh: meshes.add(ribbons()),
        stages,
    }
}

pub(super) fn pose(start: Vec3, end: Vec3, class: Option<&str>, variation: f32) -> Transform {
    let length = match class {
        Some("pistol" | "pistol spread") => 0.14,
        Some("smg") => 0.18,
        Some("spread" | "mg") => 0.29,
        _ => 0.24,
    } * (1. + variation * 0.1);
    let ray = end - start;
    Transform {
        translation: start,
        rotation: Quat::from_rotation_arc(Vec3::Y, ray.normalize())
            * Quat::from_rotation_y(variation * PI),
        scale: Vec3::splat(length.min(ray.length())),
    }
}

pub(super) fn spawn(commands: &mut Commands, plume: &Plume, born: Duration, pose: Transform) {
    commands.spawn((
        Flash(born),
        Mesh3d(plume.mesh.clone()),
        MeshMaterial3d(plume.stages[0].clone()),
        pose,
    ));
}

fn stage(age: Duration) -> Option<usize> {
    (age < LIFE).then(|| (age.as_nanos() * OPACITY.len() as u128 / LIFE.as_nanos()) as usize)
}

pub(super) fn advance(
    mut commands: Commands,
    clock: Res<Time>,
    palette: Res<Palette>,
    mut active: Query<(Entity, &Flash, &mut MeshMaterial3d<EffectMaterial>)>,
) {
    for (entity, flash, mut material) in &mut active {
        if let Some(index) = stage(clock.elapsed().saturating_sub(flash.0)) {
            let next = &palette.muzzle.stages[index];
            if material.0 != *next {
                material.0 = next.clone();
            }
        } else {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World) -> serde_json::Value {
    let active = world
        .query_filtered::<(&Transform, &MeshMaterial3d<EffectMaterial>), With<Flash>>()
        .iter(world)
        .map(|(pose, material)| {
            let opacity = world
                .resource::<Assets<EffectMaterial>>()
                .get(&material.0)
                .map(|m| m.base.base_color.alpha());
            serde_json::json!({"start":pose.translation, "tip":pose.transform_point(Vec3::Y),
                "length":pose.scale.y, "opacity":opacity})
        })
        .collect();
    serde_json::Value::Array(active)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plume_has_one_root_and_never_extends_behind_the_bore() {
        let mesh = ribbons();
        let points = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        assert!(points.contains(&Vec3::ZERO.to_array()) && points.contains(&Vec3::Y.to_array()));
        assert!(
            points
                .iter()
                .all(|&[x, y, z]| (0. < y && y <= 1.) || [x, y, z] == [0.; 3])
        );
        assert!(points.iter().any(|&[x, _, z]| x.hypot(z) > 0.30));
        for tri in points.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(Vec3::from_array);
            assert!((b - a).cross(c - a).length_squared() > 0.);
        }
    }

    #[test]
    fn bore_axis_and_near_hit_limit_are_independent_of_roll() {
        let start = Vec3::new(-0.13, -0.07, -0.8);
        let end = start + Vec3::new(0.1, 0.3, -5.);
        let direction = (end - start).normalize();
        for variation in [-1., -0.3, 0., 0.7, 1.] {
            let pistol = pose(start, end, Some("pistol"), variation);
            let rifle = pose(start, end, Some("rifle"), variation);
            assert!(pistol.scale.y < rifle.scale.y);
            assert_eq!(rifle.translation, start);
            assert!((rifle.rotation * Vec3::Y).distance(direction) < 1e-5);
            let near = start + direction * 0.13;
            assert!(
                pose(start, near, Some("mg"), variation)
                    .transform_point(Vec3::Y)
                    .distance(near)
                    < 1e-5
            );
        }
    }

    #[test]
    fn core_is_hotter_than_edges_and_fades_after_one_sixtieth() {
        for (x, t) in [(-1., 0.3), (1., 0.5), (0., 0.), (0., 1.)] {
            assert_eq!(flame(x, t)[3], 0);
        }
        let core = flame(0., 0.15);
        let fringe = flame(0.54, 0.15);
        assert!(core[1] > 220 && core[2] > 140 && core[3] > 160);
        assert!(fringe[1] < core[1] && fringe[2] < core[2] && fringe[3] < core[3]);
        assert_eq!(stage(Duration::ZERO), Some(0));
        assert!(OPACITY.windows(2).all(|pair| pair[0] > pair[1]));
        assert!(OPACITY[stage(Duration::from_secs_f32(1. / 60.)).unwrap()] < 0.1);
        assert_eq!(stage(Duration::from_millis(18)), None);
    }
}
