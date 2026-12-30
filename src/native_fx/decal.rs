use crate::rendering::{
    material::MaterialDefinition,
    native::*,
    world::{WorldSurfaceColor, WorldSurfaceLighting},
};
use bevy::{camera::primitives::Aabb, prelude::*};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Default)]
struct ClipVertex {
    position: Vec3,
    weights: Vec3,
}

#[derive(Clone, Copy, Default)]
struct Vertex {
    position: Vec3,
    lightmap: Vec2,
    normal: Vec3,
}

#[derive(Default)]
struct Polygon {
    vertices: [Vertex; 14],
    count: usize,
}

struct Projection {
    origin: Vec3,
    axes: [Vec3; 3],
    radius: f32,
}

impl Projection {
    fn clip(&self, triangle: [Vertex; 3]) -> Polygon {
        // Source triangles wind clockwise.
        let cross = (triangle[0].position - triangle[1].position)
            .cross(triangle[2].position - triangle[1].position);
        let facing = self.axes[0].dot(cross);
        if facing < 0. || facing * facing < cross.length_squared() * 0.25 {
            return Polygon::default();
        }
        let mut polygon = &mut [ClipVertex::default(); 14];
        let mut scratch = &mut [ClipVertex::default(); 14];
        for i in 0..3 {
            polygon[i] = ClipVertex {
                position: triangle[i].position,
                weights: Vec3::AXES[i],
            };
        }
        let mut count = 3;
        for axis in self.axes {
            for normal in [axis, -axis] {
                let Some(clipped) = clip_plane(
                    &polygon[..count],
                    scratch,
                    normal,
                    normal.dot(self.origin) - self.radius,
                ) else {
                    continue;
                };
                if clipped == 0 {
                    return Polygon::default();
                }
                count = clipped;
                std::mem::swap(&mut polygon, &mut scratch);
            }
        }
        let mut output = Polygon { count, ..default() };
        for (vertex, v) in output.vertices.iter_mut().zip(&polygon[..count]) {
            *vertex = Vertex {
                position: v.position,
                lightmap: triangle[0].lightmap * v.weights.x
                    + triangle[1].lightmap * v.weights.y
                    + triangle[2].lightmap * v.weights.z,
                normal: triangle[0].normal * v.weights.x
                    + triangle[1].normal * v.weights.y
                    + triangle[2].normal * v.weights.z,
            };
        }
        output
    }

    fn vertex(&self, vertex: Vertex, bytes: &mut Vec<u8>) {
        let delta = vertex.position - self.origin;
        let tangent = self.axes[2];
        let uv = Vec2::new(tangent.dot(delta), tangent.cross(vertex.normal).dot(delta))
            * (0.5 / self.radius)
            + Vec2::splat(0.5);
        for value in [vertex.position.x, vertex.position.y, vertex.position.z, -1.] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&[255; 4]);
        for value in uv.to_array() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&super::geometry::pack_normal(vertex.normal).to_le_bytes());
        bytes.extend_from_slice(&super::geometry::pack_normal(tangent).to_le_bytes());
        for value in vertex.lightmap.to_array() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
}

// None keeps the input polygon in place. Only a cut needs the second buffer.
fn clip_plane(
    input: &[ClipVertex],
    output: &mut [ClipVertex; 14],
    normal: Vec3,
    distance: f32,
) -> Option<usize> {
    let mut distances = [0.; 14];
    let mut sides = [0; 14];
    let mut counts = [0; 3];
    for (i, v) in input.iter().enumerate() {
        let d = normal.dot(v.position) - distance;
        distances[i] = d;
        sides[i] = if d > 0.5 {
            0
        } else if d < -0.5 {
            1
        } else {
            2
        };
        counts[sides[i]] += 1;
    }
    if counts[0] == 0 {
        return Some(0);
    }
    if counts[1] == 0 {
        return None;
    }
    let mut count = 0;
    for i in 0..input.len() {
        let j = (i + 1) % input.len();
        if sides[i] != 1 {
            output[count] = input[i];
            count += 1;
        }
        if sides[i] != 2 && sides[j] != 2 && sides[i] != sides[j] {
            let t = distances[i] / (distances[i] - distances[j]);
            output[count] = ClipVertex {
                position: input[i].position + (input[j].position - input[i].position) * t,
                weights: input[i].weights + (input[j].weights - input[i].weights) * t,
            };
            count += 1;
        }
    }
    Some(count)
}

pub(crate) struct Receiver {
    pub entity: Entity,
    pub bounds: [Vec3; 2],
    pub vertex_offset: usize,
    pub first_index: usize,
    pub index_count: usize,
    pub surface_type_bits: u32,
    pub lightmap_index: usize,
    pub probe_index: usize,
    pub primary_light_index: u8,
    pub lightmap: Option<Handle<Image>>,
    pub probe: Handle<Image>,
    pub lighting: [Vec4; 3],
}

#[derive(Resource)]
pub(crate) struct World {
    pub primary: Arc<[u8]>,
    pub indices: Arc<[u8]>,
    pub receivers: Vec<Vec<Receiver>>,
}

struct Definition {
    source: MaterialDefinition,
    bound: BTreeMap<(usize, usize), (Handle<NativeWorldMaterial>, NativeWorldState)>,
}

#[derive(Resource)]
pub(super) struct Materials(BTreeMap<String, Definition>);

impl Materials {
    pub(super) fn load(root: &std::path::Path, catalog: &super::Catalog) -> Result<Self, String> {
        let names: std::collections::BTreeSet<_> = catalog
            .effects
            .values()
            .flat_map(|effect| &effect.elements)
            .filter(|element| element.kind == 11)
            .flat_map(|element| &element.visuals)
            .flatten()
            .filter_map(|visual| visual.decal_materials.as_ref())
            .map(|pair| pair[1].trim_start_matches(','))
            .collect();
        let mut definitions = BTreeMap::new();
        for name in names {
            let source = MaterialDefinition::read(&root.join(format!("materials/{name}.json")))?;
            definitions.insert(
                name.to_owned(),
                Definition {
                    source,
                    bound: BTreeMap::new(),
                },
            );
        }
        Ok(Self(definitions))
    }
}

#[derive(Component)]
#[relationship(relationship_target = Draws)]
pub(super) struct Owner(Entity);

#[derive(Component, Default)]
#[relationship_target(relationship = Owner, linked_spawn)]
pub(super) struct Draws(Vec<Entity>);

#[derive(Component)]
pub(super) struct Color {
    value: [u8; 4],
    fade_seconds: f32,
}

impl Color {
    fn at(&self, age: f32, life: f32) -> Vec4 {
        let mut value = self.value;
        let fade_start = life - self.fade_seconds;
        if self.fade_seconds > 0. && age > fade_start {
            let fade = 1. - ((age - fade_start) / self.fade_seconds).clamp(0., 1.);
            value[3] = (f32::from(value[3]) * fade) as u8;
        }
        Vec4::from_array(value.map(|v| f32::from(v) / 255.))
    }
}

fn source_vertex(bytes: &[u8], offset: usize) -> Vertex {
    let f = |at| f32::from_le_bytes(bytes[offset + at..offset + at + 4].try_into().unwrap());
    let normal = u32::from_le_bytes(bytes[offset + 24..offset + 28].try_into().unwrap());
    let signed = |shift: u32| {
        (((normal >> shift) & 1023u32) as i32
            - if normal & (512u32 << shift) != 0 {
                1024
            } else {
                0
            }) as f32
            / 511.
    };
    let uv = |at| {
        f32::from(u16::from_le_bytes(
            bytes[offset + at..offset + at + 2].try_into().unwrap(),
        )) / 65535.
    };
    Vertex {
        position: Vec3::new(f(0), f(4), f(8)),
        normal: Vec3::new(signed(0), signed(10), signed(20)),
        lightmap: Vec2::new(uv(32), uv(34)),
    }
}

pub(super) fn spawn_world(
    commands: &mut Commands,
    owner: Entity,
    pose: Transform,
    radius: f32,
    rotation: f32,
    color: [f32; 4],
    fade_seconds: f32,
    name: &str,
    world: &World,
    definitions: &mut Materials,
    server: &AssetServer,
    materials: &mut Assets<NativeWorldMaterial>,
    geometries: &mut Assets<NativeWorldGeometry>,
    transforms: &Query<&GlobalTransform>,
) {
    if radius < 0.1 {
        return;
    }
    let definition = definitions
        .0
        .get_mut(name.trim_start_matches(','))
        .expect("Loaded source world mark material");
    let lighting = definition.source.mark_lighting();
    let world_normal = pose.rotation * Vec3::X;
    let world_tangent =
        Quat::from_axis_angle(world_normal, rotation) * (pose.rotation * Vec3::NEG_Z);
    // A fan of N vertices adds N - 2 triangles. This cap also bounds the
    // vertex count at 765, even when every polygon is a separate triangle.
    const MAX_TRIANGLES: usize = 255;
    let mut total_triangles = 0;
    let mut truncated = false;
    commands.entity(owner).insert(Color {
        value: color.map(|value| value.clamp(0., 255.) as u8),
        fade_seconds,
    });
    for receivers in &world.receivers {
        let Ok(transform) = transforms.get(receivers[0].entity) else {
            continue;
        };
        let inverse = transform.to_matrix().inverse();
        let origin = inverse.transform_point3(pose.translation);
        let normal = inverse.transform_vector3(world_normal).normalize();
        let tangent = inverse.transform_vector3(world_tangent).normalize();
        let projection = Projection {
            origin,
            axes: [normal, tangent.cross(normal), tangent],
            radius,
        };
        let extent =
            (projection.axes[0].abs() + projection.axes[1].abs() + projection.axes[2].abs())
                * radius;
        for receiver in receivers {
            if lighting != (receiver.lightmap_index != 31, receiver.probe_index != 0)
                || receiver.surface_type_bits & definition.source.surface_type_bits
                    != definition.source.surface_type_bits
            {
                continue;
            }
            if (origin + extent).cmplt(receiver.bounds[0]).any()
                || (origin - extent).cmpgt(receiver.bounds[1]).any()
            {
                continue;
            }
            let mut vertices = Vec::new();
            let mut indices = Vec::new();
            let mut minimum = Vec3::splat(f32::INFINITY);
            let mut maximum = Vec3::splat(f32::NEG_INFINITY);
            for triangle in crate::rendering::geometry::triangle_offsets(
                &world.indices,
                receiver.first_index,
                receiver.index_count,
                receiver.vertex_offset,
                36,
            ) {
                let source = triangle.map(|offset| source_vertex(&world.primary, offset));
                let clipped = projection.clip(source);
                let polygon = &clipped.vertices[..clipped.count];
                if polygon.len() < 3 {
                    continue;
                }
                if total_triangles + polygon.len() - 2 > MAX_TRIANGLES {
                    if !truncated {
                        warn!("World decal fragment capacity reached for {name}");
                        truncated = true;
                    }
                    break;
                }
                let base = (vertices.len() / 44) as u16;
                for i in 2..polygon.len() {
                    for index in [base + i as u16 - 1, base + i as u16, base] {
                        indices.extend_from_slice(&index.to_le_bytes());
                    }
                }
                total_triangles += polygon.len() - 2;
                for &vertex in polygon {
                    minimum = minimum.min(vertex.position);
                    maximum = maximum.max(vertex.position);
                    projection.vertex(vertex, &mut vertices);
                }
                if total_triangles == MAX_TRIANGLES {
                    break;
                }
            }
            if indices.is_empty() {
                continue;
            }
            let (material, state) = definition
                .bound
                .entry((receiver.lightmap_index, receiver.probe_index))
                .or_insert_with(|| {
                    let (material, state) = definition
                        .source
                        .world(server, receiver.lightmap.clone(), receiver.probe.clone())
                        .unwrap_or_else(|error| panic!("World decal {name}: {error}"));
                    (materials.add(material), state)
                });
            let count = (indices.len() / 2) as u32;
            let geometry = geometries.add(NativeWorldGeometry {
                primary: vertices.into(),
                auxiliary: Vec::new(),
                indices: indices.into(),
                vertex_stride: 44,
            });
            commands.spawn((
                Owner(owner),
                ChildOf(receiver.entity),
                Transform::IDENTITY,
                Visibility::Inherited,
                Aabb::from_min_max(minimum, maximum),
                WorldSurfaceLighting(receiver.lighting),
                WorldSurfaceColor(Vec4::ONE),
                NativeWorldSurface {
                    pass: NativeWorldPass::Translucent,
                    sort_key: (u64::from(definition.source.sort_key) << 58)
                        | (u64::from(receiver.primary_light_index) << 44)
                        | ((receiver.probe_index as u64) << 25),
                    source_surface_index: owner.index_u32(),
                    geometry,
                    material: material.clone(),
                    state: *state,
                    primary_byte_offset: 0,
                    auxiliary_byte_offset: 0,
                    first_index: 0,
                    index_count: count,
                },
                Name::new(name.to_owned()),
            ));
            if total_triangles == MAX_TRIANGLES {
                return;
            }
        }
    }
}

pub(super) fn fade(
    marks: Query<(&super::Particle, Ref<Color>, &Draws)>,
    mut colors: Query<&mut WorldSurfaceColor>,
) {
    for (particle, color, draws) in &marks {
        if !color.is_added() && particle.age <= particle.life - color.fade_seconds {
            continue;
        }
        let value = color.at(particle.age, particle.life);
        for draw in &draws.0 {
            if let Ok(mut target) = colors.get_mut(*draw)
                && target.0 != value
            {
                target.0 = value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_keeps_interpolated_attributes_through_successive_planes() {
        let projection = Projection {
            origin: Vec3::ZERO,
            axes: Vec3::AXES,
            radius: 2.,
        };
        let triangle = |size| {
            [Vec2::ZERO, Vec2::Y * size, Vec2::X * size].map(|uv| Vertex {
                position: Vec3::new(0., uv.x, uv.y),
                lightmap: uv,
                normal: Vec3::X,
            })
        };
        let small = projection.clip(triangle(1.));
        assert_eq!(small.count, 3);
        let clipped = projection.clip(triangle(6.));
        assert_eq!(clipped.count, 4);
        for vertex in &clipped.vertices[..clipped.count] {
            assert!(vertex.lightmap.abs_diff_eq(vertex.position.yz(), 1e-5));
            assert!(vertex.normal.abs_diff_eq(Vec3::X, 1e-5));
        }
        for corner in [Vec2::ZERO, Vec2::X * 2., Vec2::Y * 2., Vec2::splat(2.)] {
            assert!(
                clipped.vertices[..clipped.count]
                    .iter()
                    .any(|v| v.lightmap.abs_diff_eq(corner, 1e-5))
            );
        }
        let mut outside = triangle(1.);
        for v in &mut outside {
            v.position.x = 5.;
        }
        assert_eq!(projection.clip(outside).count, 0);
    }
}
