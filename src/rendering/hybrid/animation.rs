use super::materials::MaterialKey;
use crate::rendering::{
    animated_models::{AnimatedDraws, AnimatedModel, ModelLod},
    native::NativeWorldPass,
    native_model::NativeModelMaterial,
    skinning::{self, PreparedAnimatedModel, PreparedSkin, SkinLod},
};
use bevy::{
    camera::visibility::RenderLayers,
    core_pipeline::schedule::camera_driver,
    platform::collections::HashMap,
    prelude::*,
    render::{
        Extract, ExtractSchedule, RenderApp,
        render_asset::RenderAssets,
        render_resource::*,
        renderer::{RenderContext, RenderGraph},
        sync_world::RenderEntity,
    },
};
use std::sync::Arc;

pub(super) struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<AnimatedBlas>()
            .add_systems(ExtractSchedule, extract.run_if(super::enabled))
            .add_systems(
                RenderGraph,
                build
                    .after(skinning::skin)
                    .before(camera_driver)
                    .run_if(super::enabled),
            );
    }
}

struct Part {
    surface: usize,
    first_index: u32,
    size: BlasTriangleGeometrySizeDescriptor,
}

impl Part {
    fn first_vertex(&self, lod: &SkinLod) -> u32 {
        (lod.surface_offsets[self.surface] / 32) as u32
    }
}

fn participates(model: &AnimatedModel, file: &str) -> bool {
    let definition = &model.materials[file];
    definition.has_camera_pass() && definition.world_pass() != NativeWorldPass::Translucent
}

pub(in crate::rendering) fn lod_uvs(model: &AnimatedModel, lod: &ModelLod) -> Arc<[Vec<u32>]> {
    lod.surfaces
        .iter()
        .filter(|surface| {
            surface.tri_count != 0
                && surface.vertex_count != 0
                && participates(model, &surface.material_file)
        })
        .map(|surface| {
            super::scene::packed_model_uvs(
                &model.vertices,
                &model.indices,
                surface.vertex_byte_offset,
                surface.first_index,
                surface.tri_count * 3,
                model.materials[&surface.material_file].technique_set(),
            )
        })
        .collect()
}

pub(in crate::rendering) struct SkinGeometry {
    rigid: bool,
    parts: Vec<Part>,
    materials: Arc<[MaterialKey]>,
}

impl SkinGeometry {
    pub(in crate::rendering) fn new(
        model: &AnimatedModel,
        lod: usize,
        rigid: bool,
        material: impl Fn(&str) -> (AssetId<NativeModelMaterial>, u8),
    ) -> Option<Arc<Self>> {
        if !super::enabled() {
            return None;
        }
        Self::from_lod(&model.definition.lods[lod], rigid, |file| {
            participates(model, file).then(|| material(file))
        })
    }

    fn from_lod(
        lod: &ModelLod,
        rigid: bool,
        material: impl Fn(&str) -> Option<(AssetId<NativeModelMaterial>, u8)>,
    ) -> Option<Arc<Self>> {
        let mut parts = Vec::new();
        let mut materials = Vec::new();
        for (surface, source) in lod.surfaces.iter().enumerate() {
            if source.tri_count == 0 || source.vertex_count == 0 {
                continue;
            }
            let Some((material, alpha_test)) = material(&source.material_file) else {
                continue;
            };
            parts.push(Part {
                surface,
                first_index: source.first_index,
                size: BlasTriangleGeometrySizeDescriptor {
                    vertex_format: VertexFormat::Float32x3,
                    vertex_count: source.vertex_count,
                    index_format: Some(IndexFormat::Uint16),
                    index_count: Some(source.tri_count * 3),
                    flags: if alpha_test != 0 {
                        AccelerationStructureGeometryFlags::empty()
                    } else {
                        AccelerationStructureGeometryFlags::OPAQUE
                    },
                },
            });
            materials.push(MaterialKey::Model(material, alpha_test));
        }
        (!parts.is_empty()).then(|| {
            Arc::new(Self {
                rigid,
                parts,
                materials: materials.into(),
            })
        })
    }
}

struct Instance {
    entity: Entity,
    model: AssetId<AnimatedModel>,
    lod: usize,
    transform: Mat4,
    geometry: Arc<SkinGeometry>,
}

struct CachedPose {
    blas: Blas,
    revision: Option<u32>,
    used: bool,
}

pub(super) struct RayInstance {
    pub(super) blas: Blas,
    pub(super) transform: Mat4,
    pub(super) materials: Arc<[MaterialKey]>,
    pub(super) uvs: Arc<[Vec<u32>]>,
}

#[derive(Resource, Default)]
pub(super) struct AnimatedBlas {
    inputs: Vec<Instance>,
    poses: HashMap<(BufferId, usize), CachedPose>,
    pub(super) instances: Vec<RayInstance>,
    pub(super) changed: bool,
    // Pose updates rebuild the TLAS, but leave these two streams alone.
    pub(super) material_revision: u64,
    pub(super) uv_revision: u64,
    #[cfg(feature = "dev-tools")]
    pub(super) skinned_count: usize,
    #[cfg(feature = "dev-tools")]
    pub(super) viewmodels: usize,
    #[cfg(feature = "dev-tools")]
    pub(super) hidden: usize,
}

#[cfg(feature = "dev-tools")]
impl AnimatedBlas {
    pub(super) fn blas_count(&self) -> usize {
        self.poses.len()
    }

    pub(super) fn pending(&self) -> usize {
        self.inputs.len() - self.instances.len()
    }
}

fn extract(
    mut scene: ResMut<AnimatedBlas>,
    draws: Extract<Query<(RenderEntity, &AnimatedDraws, &InheritedVisibility)>>,
    surfaces: Extract<
        Query<(
            &GlobalTransform,
            &InheritedVisibility,
            Option<&RenderLayers>,
        )>,
    >,
) {
    scene.inputs.clear();
    #[cfg(feature = "dev-tools")]
    {
        scene.hidden = 0;
        scene.viewmodels = 0;
    }
    let viewmodel = RenderLayers::layer(1);
    for (entity, draw, visible) in &draws {
        let Some(geometry) = &draw.ray_geometry else {
            continue;
        };
        let Some((transform, visibility, layers)) =
            draw.surfaces.first().and_then(|&e| surfaces.get(e).ok())
        else {
            continue;
        };
        if !visible.get() || !visibility.get() || transform.affine().matrix3.determinant() == 0.0 {
            #[cfg(feature = "dev-tools")]
            {
                scene.hidden += 1;
            }
            continue;
        }
        // The first-person projection is camera-relative. Its visible pixels
        // receive traced light, but its mesh is not a physical world occluder.
        if layers.is_some_and(|layers| layers.intersects(&viewmodel)) {
            #[cfg(feature = "dev-tools")]
            {
                scene.viewmodels += 1;
            }
            continue;
        }
        scene.inputs.push(Instance {
            entity: entity.into(),
            model: draw.model,
            lod: draw.lod,
            transform: transform.to_matrix(),
            geometry: geometry.clone(),
        });
    }
}

pub(super) fn build(
    mut context: RenderContext,
    mut scene: ResMut<AnimatedBlas>,
    models: Res<RenderAssets<PreparedAnimatedModel>>,
    skins: Query<&PreparedSkin>,
) {
    let AnimatedBlas {
        inputs,
        poses,
        instances,
        changed,
        material_revision,
        uv_revision,
        #[cfg(feature = "dev-tools")]
        skinned_count,
        ..
    } = &mut *scene;
    *changed = false;
    let previous_count = instances.len();
    #[cfg(feature = "dev-tools")]
    {
        *skinned_count = 0;
    }
    let limits = context.render_device().limits();
    let mut count = 0;
    let mut pending = Vec::new();
    for input in inputs.iter() {
        let (Some(model), Ok(skin)) = (models.get(input.model), skins.get(input.entity)) else {
            continue;
        };
        if !skin.ready || !skin.matches(model, input.lod) {
            continue;
        }
        let geometry = &input.geometry;
        if geometry.parts.len() > limits.max_blas_geometry_count as usize
            || geometry
                .parts
                .iter()
                .map(|p| u64::from(p.size.index_count.unwrap_or(0) / 3))
                .sum::<u64>()
                > u64::from(limits.max_blas_primitive_count)
        {
            warn_once!("Animated geometry exceeds the GPU BLAS limits");
            continue;
        }
        let (key, revision, preference) = if geometry.rigid {
            (
                model.vertices.id(),
                0,
                AccelerationStructureFlags::PREFER_FAST_TRACE,
            )
        } else {
            #[cfg(feature = "dev-tools")]
            {
                *skinned_count += 1;
            }
            (
                skin.vertices.id(),
                skin.pose_revision,
                AccelerationStructureFlags::PREFER_FAST_BUILD,
            )
        };
        let pose = poses.entry((key, input.lod)).or_insert_with(|| CachedPose {
            blas: context.render_device().wgpu_device().create_blas(
                &CreateBlasDescriptor {
                    label: Some("Origins native model BLAS"),
                    flags: preference | AccelerationStructureFlags::ALLOW_RAY_HIT_VERTEX_RETURN,
                    update_mode: AccelerationStructureUpdateMode::Build,
                },
                BlasGeometrySizeDescriptors::Triangles {
                    descriptors: geometry.parts.iter().map(|p| p.size.clone()).collect(),
                },
            ),
            revision: None,
            used: false,
        });
        pose.used = true;
        if pose.revision != Some(revision) {
            pending.push((count, input, model, skin));
            pose.revision = Some(revision);
        }
        let uvs = &model.ray_uvs[input.lod];
        debug_assert_eq!(uvs.len(), geometry.materials.len());
        if let Some(current) = instances.get_mut(count) {
            if current.blas != pose.blas {
                current.blas = pose.blas.clone();
                *changed = true;
            }
            if current.transform != input.transform {
                current.transform = input.transform;
                *changed = true;
            }
            if !Arc::ptr_eq(&current.materials, &geometry.materials) {
                current.materials = geometry.materials.clone();
                *material_revision += 1;
                *changed = true;
            }
            if !Arc::ptr_eq(&current.uvs, uvs) {
                current.uvs = uvs.clone();
                *uv_revision += 1;
                *changed = true;
            }
        } else {
            instances.push(RayInstance {
                blas: pose.blas.clone(),
                transform: input.transform,
                materials: geometry.materials.clone(),
                uvs: uvs.clone(),
            });
        }
        count += 1;
    }
    if count != previous_count {
        *material_revision += 1;
        *uv_revision += 1;
        *changed = true;
    }
    *changed |= !pending.is_empty();
    instances.truncate(count);
    poses.retain(|_, pose| std::mem::take(&mut pose.used));
    if pending.is_empty() {
        return;
    }
    let builds: Vec<_> = pending
        .into_iter()
        .map(|(index, input, model, skin)| {
            let lod = &model.lods[input.lod];
            let triangles = input
                .geometry
                .parts
                .iter()
                .map(|part| BlasTriangleGeometry {
                    size: &part.size,
                    vertex_buffer: &skin.vertices,
                    first_vertex: part.first_vertex(lod),
                    vertex_stride: 32,
                    index_buffer: Some(&model.indices),
                    first_index: Some(part.first_index),
                    transform_buffer: None,
                    transform_buffer_offset: None,
                })
                .collect();
            BlasBuildEntry {
                blas: &instances[index].blas,
                geometry: BlasGeometries::TriangleGeometries(triangles),
            }
        })
        .collect();
    context
        .command_encoder()
        .build_acceleration_structures(&builds, []);
}
