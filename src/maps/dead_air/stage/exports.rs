//! Native Blender GLBs. Mesh handles and texture assets are shared across all
//! placements. The artist applies modifiers during export and keeps the
//! editable originals in art/dead_air. Rigid objects are scene roots and
//! skinned character objects share the original scene's armature.
#[cfg(feature = "renzora")]
use bevy::pbr as bevy_pbr;
use bevy::{
    camera::primitives::{Aabb, MeshAabb},
    ecs::system::SystemParam,
    gltf::{GltfMaterial, GltfMesh, GltfNode, GltfSkin},
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    prelude::*,
};
use bevy_pbr::StandardMaterial;

/// Prevent the native renderer from mistaking a second, artist-authored
/// palette for the original mesh and applying native surface indices to it.
#[derive(Component)]
pub(crate) struct Garment;

pub(crate) struct Draw {
    pub name: String,
    pub mesh: Mesh3d,
    pub bounds: Aabb,
    pub transform: Transform,
    pub material: StandardMaterial,
    pub source: Handle<GltfMaterial>,
    pub skin: Vec<String>,
}

impl Draw {
    /// Blender can regenerate the armature's roll and joint order on import.
    /// Use the artist's vertex weights and indices, but recover each joint's
    /// bind basis from the animated host. Both rigs use source-space inches.
    pub(crate) fn bind(
        &self,
        original: &SkinnedMesh,
        names: &Query<&Name>,
        inverse: &mut Assets<SkinnedMeshInverseBindposes>,
    ) -> Option<SkinnedMesh> {
        let order = self
            .skin
            .iter()
            .map(|name| {
                original
                    .joints
                    .iter()
                    .position(|&joint| names.get(joint).is_ok_and(|n| n.as_str() == name))
            })
            .collect::<Option<Vec<_>>>()?;
        remap(original, inverse, &order)
    }
}

fn remap(
    original: &SkinnedMesh,
    inverse: &mut Assets<SkinnedMeshInverseBindposes>,
    order: &[usize],
) -> Option<SkinnedMesh> {
    if order.is_empty() {
        return None;
    }
    let rest = inverse.get(&original.inverse_bindposes)?;
    let mut joints = Vec::with_capacity(order.len());
    let mut basis = Vec::with_capacity(order.len());
    for &i in order {
        joints.push(*original.joints.get(i)?);
        basis.push(*rest.get(i)?);
    }
    Some(SkinnedMesh {
        inverse_bindposes: inverse.add(SkinnedMeshInverseBindposes::from(basis)),
        joints,
    })
}

#[derive(SystemParam)]
pub(crate) struct Models<'w> {
    files: Res<'w, Assets<Gltf>>,
    nodes: Res<'w, Assets<GltfNode>>,
    skins: Res<'w, Assets<GltfSkin>>,
    parts: Res<'w, Assets<GltfMesh>>,
    materials: Res<'w, Assets<GltfMaterial>>,
    meshes: Res<'w, Assets<Mesh>>,
}

impl Models<'_> {
    /// Call after a regular AssetServer load of the GLB (without #Scene0).
    /// Wait for every primitive and its assigned material before revealing
    /// the model. Our native renderer disables Bevy's default material pass.
    pub(crate) fn read(&self, handle: &Handle<Gltf>) -> Option<Vec<Draw>> {
        let file = self.files.get(handle)?;
        let mut draws = Vec::new();
        for id in &file.nodes {
            let node = self.nodes.get(id)?;
            let Some(part) = node.mesh.as_ref() else {
                continue;
            };
            let mut skin = Vec::new();
            if let Some(handle) = &node.skin {
                for joint in &self.skins.get(handle)?.joints {
                    skin.push(self.nodes.get(joint)?.name.clone());
                }
            }
            for primitive in &self.parts.get(part)?.primitives {
                let mesh = self.meshes.get(&primitive.mesh)?;
                let source = primitive.material.as_ref()?;
                let material = self.materials.get(source)?;
                draws.push(Draw {
                    skin: skin.clone(),
                    name: node.name.clone(),
                    mesh: Mesh3d(primitive.mesh.clone()),
                    bounds: mesh.get_aabb()?,
                    transform: node.transform,
                    material: bevy_pbr::gltf::standard_material_from_gltf_material(material),
                    source: source.clone(),
                });
            }
        }
        (!draws.is_empty()).then_some(draws)
    }
}

#[test]
fn joint_reordering_preserves_the_native_bind_basis_and_filters_extra_skins() {
    let mut world = World::new();
    let arm = world.spawn_empty().id();
    let elbow = world.spawn_empty().id();
    let mut inverse = Assets::<SkinnedMeshInverseBindposes>::default();
    let bend = Mat4::from_rotation_z(0.72);
    let skin = SkinnedMesh {
        inverse_bindposes: inverse.add(SkinnedMeshInverseBindposes::from(vec![
            Mat4::IDENTITY,
            bend,
        ])),
        joints: vec![arm, elbow],
    };
    let garment = remap(&skin, &mut inverse, &[1, 0]).unwrap();
    assert_eq!(garment.joints, [elbow, arm]);
    assert_eq!(inverse.get(&garment.inverse_bindposes).unwrap()[0], bend);
    assert!(remap(&skin, &mut inverse, &[2]).is_none());
    world.spawn((Garment, garment));
    world.spawn(skin);
    let mut native = world.query_filtered::<&SkinnedMesh, Without<Garment>>();
    assert_eq!(native.single(&world).unwrap().joints, [arm, elbow]);
}

/// A rigid station prop waiting for its complete material set.
#[derive(Component)]
pub(crate) struct RigidProp(pub Handle<Gltf>);

#[derive(Component)]
pub(crate) struct FittedProp;

// Use the map's opaque forward pass so the imported PBR maps receive
// the same room reflection probe and atmospheric lighting as the deck.
pub(super) fn fit_props(
    mut commands: Commands,
    pending: Query<(Entity, &RigidProp)>,
    models: Models,
    mut materials: ResMut<Assets<super::Surface>>,
) {
    for (entity, file) in &pending {
        let Some(draws) = models.read(&file.0) else {
            continue;
        };
        let mut paints = std::collections::HashMap::new();
        for part in draws {
            let paint = paints
                .entry(part.source.id())
                .or_insert_with(|| materials.add(super::asset_surface(part.material, false)));
            commands.spawn((
                ChildOf(entity),
                Name::new(part.name),
                part.mesh,
                bevy_pbr::MeshMaterial3d(paint.clone()),
                part.bounds,
                part.transform,
            ));
        }
        commands
            .entity(entity)
            .remove::<RigidProp>()
            .insert(FittedProp);
    }
}
