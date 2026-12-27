use super::{Player, VolumeDefinition};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const BRUSH_LAYER: u32 = 16;
#[derive(Deserialize, Clone)]
pub struct BrushDefinition {
    pub id: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub bounds: [[f32; 3]; 2],
    pub source: BTreeMap<String, String>,
    pub visual_meshes: usize,
    pub volumes: Vec<VolumeDefinition>,
    #[serde(default)]
    pub triangle_shapes: Vec<TriangleShape>,
    pub initial_state: Option<InitialBrushState>,
}

#[derive(Deserialize, Clone)]
pub struct InitialBrushState {
    pub visible: bool,
    pub solid: bool,
    pub removed: bool,
}

#[derive(Deserialize, Clone)]
pub struct TriangleShape {
    pub id: String,
    pub contents: u32,
    pub surface_flags: u32,
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<[u32; 3]>,
}

#[derive(Component)]
pub struct MapBrush {
    pub id: String,
    pub visual_meshes: usize,
}
pub type BrushSites<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MapBrush,
        &'static GlobalTransform,
        Option<&'static Collider>,
    ),
    Without<Player>,
>;

fn assemble(
    volumes: &[VolumeDefinition],
    meshes: &[TriangleShape],
    group: Option<u32>,
) -> Option<Collider> {
    let mut parts = Vec::new();
    for v in volumes {
        if group.is_none_or(|id| id == v.contents) {
            parts.push((Vec3::from(v.position), Quat::IDENTITY, v.hull()?));
        }
    }
    for mesh in meshes {
        if group.is_some_and(|id| id != mesh.contents) {
            continue;
        }
        for face in &mesh.indices {
            let mut points = [Vec3::ZERO; 3];
            for i in 0..3 {
                points[i] = Vec3::from(*mesh.vertices.get(face[i] as usize)?);
                if !points[i].is_finite() {
                    return None;
                }
            }
            let [a, b, c] = points;
            if (b - a).cross(c - a).length_squared() == 0. {
                return None;
            }
            parts.push((Vec3::ZERO, Quat::IDENTITY, Collider::triangle(a, b, c)));
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(Collider::compound(parts))
}
pub(crate) fn compound(
    volumes: &[VolumeDefinition],
    triangles: &[TriangleShape],
) -> Option<Collider> {
    assemble(volumes, triangles, None)
}

impl BrushDefinition {
    pub fn collider(&self) -> Option<Collider> {
        compound(&self.volumes, &self.triangle_shapes)
    }
    pub fn transform(&self) -> Transform {
        Transform::from_rotation(Quat::from_array(self.rotation))
            .with_translation(self.position.into())
    }
}
pub(crate) fn bind(
    commands: &mut Commands,
    entity: Entity,
    source: &BrushDefinition,
    visual_meshes: usize,
    ownership: Option<&super::support::OwnershipDefinition>,
) {
    let mut parent = commands.entity(entity);
    let state = source.initial_state.as_ref();
    if state.is_some_and(|s| s.removed) {
        parent.despawn();
        return;
    }
    parent.insert(MapBrush {
        visual_meshes,
        id: source.id.clone(),
    });
    if let Some(info) = ownership {
        parent.insert(info.owner);
        if info.shootable {
            parent.insert(super::support::ShootableEnvironment);
        }
    }
    if let Some(sensor) = source.collider() {
        parent.insert((
            Sensor,
            sensor,
            CollisionLayers::new(BRUSH_LAYER, LayerMask::NONE),
        ));
    }
    let Some(state) = state else { return };
    if !state.visible {
        parent.insert(Visibility::Hidden);
    }
    if !state.solid {
        return;
    }
    let groups: BTreeSet<_> = source
        .volumes
        .iter()
        .map(|v| v.contents)
        .chain(source.triangle_shapes.iter().map(|m| m.contents))
        .filter(|v| v & 0x30001 != 0)
        .collect();
    for id in groups {
        if let Some(col) = assemble(&source.volumes, &source.triangle_shapes, Some(id)) {
            commands.spawn((
                ChildOf(entity),
                RigidBody::Static,
                Transform::IDENTITY,
                col,
                crate::assets::world_collision_layers(id),
                crate::assets::WorldContents(id),
            ));
        }
    }
}
