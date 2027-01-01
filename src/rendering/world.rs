use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::Arc,
};

use crate::environment::{EnvironmentDefinition, brushes::BrushDefinition};
use bevy::{camera::primitives::Aabb, prelude::*};
use serde::Deserialize;

use super::native_water::{
    LightDefinition, NativeWaterLights, NativeWaterMaterial, NativeWaterSurface,
    PrimaryLightDefinition, SunLightDefinition, WaterTechniqueDefinition,
};
use super::{
    material::MaterialDefinition, models::ReflectionProbe, native::*,
    native_model::ModelSourceObject,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorldDrawDefinition {
    sky: super::native_sky::SkyDefinition,
    vertex_data_file0: String,
    vertex_data_file1: String,
    index_file: String,
    index_count: usize,
    surfaces: Vec<Surface>,
    models: Vec<BrushModel>,
    lightmaps: Vec<Lightmap>,
    #[serde(flatten)]
    reflection: super::reflection::ReflectionWorld,
    outdoor_image: String,
    outdoor_lookup_matrix: [[f32; 4]; 4],
    primary_lights: Vec<PrimaryLightDefinition>,
    sun_primary_light_index: u32,
    light_definitions: BTreeMap<String, LightDefinition>,
    water_techniques: Vec<WaterTechniqueDefinition>,
    shadow_geometry: Vec<ShadowGeometry>,
    static_model_count: usize,
    #[serde(flatten)]
    shadow_volumes: super::shadow::ShadowWorld,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShadowGeometry {
    surface_indices: Vec<u16>,
    static_model_indices: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Surface {
    material: String,
    material_file: String,
    base_index: u32,
    tri_count: u32,
    vertex_data_offset0: u64,
    vertex_data_offset1: u64,
    lightmap_index: usize,
    reflection_probe_index: usize,
    primary_light_index: u8,
    flags: u8,
    source_surface_index: u32,
    material_draw_surf: u64,
    bounds: [[f32; 3]; 2],
    #[serde(skip)]
    vertex_reach: u64,
}

impl Surface {
    fn binding_key(&self) -> (&str, usize, usize) {
        (
            &self.material_file,
            self.lightmap_index,
            self.reflection_probe_index,
        )
    }
}

enum BoundMaterial {
    World(Handle<NativeWorldMaterial>, NativeWorldState, Option<u64>),
    Water(Handle<NativeWaterMaterial>, NativeWorldState),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrushModel {
    start_surf_index: i32,
    surface_count: usize,
}

#[derive(Deserialize)]
struct Lightmap {
    secondary: String,
}

pub(crate) struct LoadedWorld {
    lighting: super::model_lighting::ModelLightingSource,
    definition: WorldDrawDefinition,
    projectors: super::projectors::Masks,
    sky: super::native_sky::LoadedSky,
    geometry: NativeWorldGeometry,
    materials: BTreeMap<String, MaterialDefinition>,
    visibility: super::culling::VisibilityWorld,
}

/// The procedural deck only needs the inputs consumed by the native
/// character, viewmodel and particle shaders. No BSP draws or PVS.
pub(crate) struct ActorLighting {
    grid: super::model_lighting::ModelLightingSource,
    reflection: super::reflection::ReflectionWorld,
    fog: super::fog::WorldFogDefinition,
    lights: crate::native_fx::lighting::Source,
    outdoor: String,
    lookup: [Vec4; 4],
}

impl ActorLighting {
    pub(crate) fn install(self, commands: &mut Commands, server: &AssetServer) {
        commands.insert_resource(self.grid);
        commands.insert_resource(self.reflection);
        commands.insert_resource(self.fog);
        commands.insert_resource(self.lights);
        commands.insert_resource(super::native_effect::NativeOutdoorMap {
            image: super::material::image(server, &self.outdoor),
            lookup_rows: self.lookup,
            sampler: super::material::code_sampler(
                bevy::render::render_resource::MipmapFilterMode::Nearest,
            ),
        });
    }
}

impl WorldDrawDefinition {
    pub(crate) fn actor_lighting(
        mut self,
        fog: super::fog::WorldFogDefinition,
        (sky, terms): (Handle<Image>, [Vec3; 9]),
        direct: Vec3,
    ) -> Result<ActorLighting, String> {
        fog.validate()?;
        self.reflection.validate()?;
        self.reflection.actor_sky = Some((sky, super::lighting::pack_irradiance(&terms)));
        // The standalone probe stores linear stage radiance. The atlas and
        // particles use pre-exposure native light units. Leave the probe SH
        // in its own units so the model shader's grid/probe ratio also
        // corrects the reflected term. Reserve two stops for direct light.
        let ambient = terms.map(|v| v * (0.25 * fog.sky_exposure()));
        Ok(ActorLighting {
            grid: super::model_lighting::ModelLightingSource {
                grid: super::light_grid::LightGrid::OpenSky.into(),
                coefficients: super::lighting::LightingCoefficients::sky(&ambient).into(),
            },
            reflection: self.reflection,
            lights: crate::native_fx::lighting::Source {
                primary: vec![],
                sun: direct,
                sun_index: 255,
            },
            fog,
            outdoor: self.outdoor_image,
            lookup: self.outdoor_lookup_matrix.map(Vec4::from_array),
        })
    }

    pub(crate) fn reflection_probes(&self) -> &[ReflectionProbe] {
        &self.reflection.probes
    }

    pub(crate) fn placement_count(&self) -> usize {
        self.static_model_count
    }

    pub(crate) fn load(
        mut self,
        root: &Path,
        grid: super::light_grid::GridDefinition,
    ) -> Result<LoadedWorld, String> {
        let lighting = grid.load(
            root,
            self.primary_lights.len(),
            self.sun_primary_light_index,
        )?;
        self.reflection.validate()?;
        let visibility = super::culling::VisibilityWorld::load(
            root,
            self.surfaces.len(),
            self.static_model_count,
            self.reflection.cell_count(),
        )?;
        let read = |path: &str| crate::origins::read_bytes(&root.join(path));
        let geometry = NativeWorldGeometry {
            primary: read(&self.vertex_data_file0)?.into(),
            auxiliary: read(&self.vertex_data_file1)?,
            indices: read(&self.index_file)?.into(),
            vertex_stride: 36,
        };
        require_export!(
            self.index_count.checked_mul(2) == Some(geometry.indices.len()),
            "Original world index count"
        );
        let mut materials = BTreeMap::new();
        for (index, surface) in self.surfaces.iter_mut().enumerate() {
            require_export!(
                surface.source_surface_index as usize == index,
                "Original shadow lists address source surface order"
            );
            MaterialDefinition::cache(&mut materials, root, &surface.material_file)?;
            surface.vertex_reach = u64::from(
                super::geometry::vertex_reach(
                    &geometry.indices,
                    surface.base_index,
                    surface.tri_count,
                )
                .ok_or_else(|| format!("Invalid world surface {index} index range"))?,
            );
            require_export!(
                surface.vertex_reach == 0
                    || surface
                        .vertex_data_offset0
                        .saturating_add(surface.vertex_reach * 36)
                        <= geometry.primary.len() as u64,
                "Original world primary vertex range"
            );
            require_export!(
                super::culling::valid_bounds(&surface.bounds),
                "Original world surface bounds"
            );
            require_export!(
                surface.reflection_probe_index < self.reflection.probes.len(),
                "Invalid reflection probe on surface {index}"
            );
        }
        let mut owned = vec![false; self.surfaces.len()];
        for model in &self.models {
            if model.surface_count == 0 {
                continue;
            }
            let first = usize::try_from(model.start_surf_index)
                .map_err(|_| "Original world model surface start")?;
            let range = owned
                .get_mut(first..first.saturating_add(model.surface_count))
                .ok_or("Original world model surface range")?;
            require_export!(
                range.iter().all(|owned| !*owned),
                "Overlapping world models"
            );
            range.fill(true);
        }
        require_export!(
            owned.into_iter().all(|owned| owned),
            "Unowned world surfaces"
        );
        require_export!(
            self.shadow_geometry.len() == self.primary_lights.len(),
            "Original primary-light shadow geometry count"
        );
        for geometry in &self.shadow_geometry {
            require_export!(
                geometry
                    .surface_indices
                    .iter()
                    .all(|&index| usize::from(index) < self.surfaces.len()),
                "Original primary-light shadow surface range"
            );
            require_export!(
                geometry
                    .static_model_indices
                    .iter()
                    .all(|&index| usize::from(index) < self.static_model_count),
                "Original primary-light shadow static-model range"
            );
        }
        self.shadow_volumes.validate()?;
        let shadow_only = self
            .surfaces
            .iter()
            .filter(|surface| surface.flags & 8 != 0)
            .count();
        let sun_casters = self
            .surfaces
            .iter()
            .filter(|surface| {
                surface.flags & 1 != 0 && materials[&surface.material_file].casts_shadow()
            })
            .count();
        info!(
            shadow_only,
            sun_casters, "Validated original world shadow inputs"
        );
        let sky = self.sky.load(root)?;
        let projectors =
            super::projectors::Masks::load(root, &self.primary_lights, &self.light_definitions)?;
        Ok(LoadedWorld {
            lighting,
            definition: self,
            projectors,
            sky,
            geometry,
            materials,
            visibility,
        })
    }
}

#[derive(Component)]
pub(crate) struct RefractiveSurfaces(Vec<(AssetId<NativeWorldMaterial>, usize)>);

pub(crate) fn bind_resolved_scene(
    mut commands: Commands,
    surfaces: Query<(Entity, &RefractiveSurfaces)>,
    cameras: Query<(Entity, &super::frame::NativeSceneImage)>,
    images: Res<Assets<Image>>,
    mut materials: ResMut<Assets<NativeWorldMaterial>>,
    mut bound: Local<Option<(Entity, Entity, AssetId<Image>, UVec2)>>,
) {
    let (Ok((root, surfaces)), Ok((camera, scene))) = (surfaces.single(), cameras.single()) else {
        return;
    };
    let Some(image) = images.get(&scene.0) else {
        return;
    };
    let key = (root, camera, scene.0.id(), image.size());
    if *bound == Some(key) {
        return;
    }
    // Resize replaces the GPU view even though the image handle is stable.
    for &(id, slot) in &surfaces.0 {
        if let Some(NativeWorldMaterial::Map(material)) = materials.get_mut(id).as_deref_mut() {
            material.textures[slot].0 = scene.0.clone();
        }
    }
    commands
        .entity(camera)
        .insert(super::frame::RefractiveCamera);
    *bound = Some(key);
}

#[derive(Component)]
pub(crate) struct NativeWorldRoot {
    images: Vec<Handle<Image>>,
}

impl NativeWorldRoot {
    pub(crate) fn images_ready(&self, server: &AssetServer) -> bool {
        self.images
            .iter()
            .all(|image| server.is_loaded_with_dependencies(image.id()))
    }
}

#[derive(Component, Clone, Copy)]
pub(crate) struct WorldSurfaceLighting(pub(crate) [Vec4; 3]);

#[derive(Component)]
pub(crate) struct WorldSurfaceColor(pub(crate) Vec4);

/// A prop or BSP surface whose placement no longer matches the source map.
/// Keep this on the render entity only while an authored override is applied.
#[derive(Component, Clone, Copy)]
pub(crate) struct EditedPlacement;

/// Native draws live under an identity root, separate from the authored
/// hierarchy. Non-uniform scaling above a rotated mesh can introduce shear,
/// which a single local Transform cannot represent.
#[cfg(feature = "renzora")]
#[derive(Component)]
pub(crate) struct ScaledParent(pub(crate) GlobalTransform);

/// Apply the exact parent matrix after Bevy propagates the ordinary local
/// transforms. A BSP or water surface is its own draw. A prop owns one level
/// of material surfaces, each with its own source coordinate frame.
#[cfg(feature = "renzora")]
pub(crate) fn apply_scaled_parents(
    mut owners: Query<
        (
            &ScaledParent,
            &Transform,
            &mut GlobalTransform,
            Option<&Children>,
        ),
        Or<(Changed<ScaledParent>, Changed<GlobalTransform>)>,
    >,
    mut surfaces: Query<
        (&Transform, &mut GlobalTransform),
        (With<WorldSurfaceLighting>, Without<ScaledParent>),
    >,
) {
    for (parent, local, mut global, children) in &mut owners {
        let pose = parent.0 * *local;
        global.set_if_neq(pose);
        if let Some(children) = children {
            for child in children.iter() {
                if let Ok((frame, mut surface)) = surfaces.get_mut(child) {
                    surface.set_if_neq(pose * *frame);
                }
            }
        }
    }
}

/// An extra visual instance. Copies do not participate in source indexing
/// or drive the gameplay systems attached to an original map prop.
#[derive(Component)]
pub(crate) struct NativeCopy;

#[cfg(feature = "renzora")]
pub(super) fn copy_draw_layers(world: &mut World, source: Entity, target: Entity) {
    use bevy::camera::visibility::RenderLayers;
    use renzora_scene_api::{EditorLocked, HideInHierarchy};

    let layers = world.get::<RenderLayers>(source).cloned();
    let mut target = world.entity_mut(target);
    target.insert((HideInHierarchy, EditorLocked));
    if let Some(layers) = layers {
        target.insert(layers);
    }
}

/// Reserve a draw immediately so the caller can queue its transform and
/// visibility in the same command buffer. Only copy rendering data: the
/// authored proxy owns identity, hierarchy, physics and serialization.
#[cfg(feature = "renzora")]
pub(crate) fn duplicate_draw(commands: &mut Commands, source: Entity) -> Entity {
    use super::hybrid::scene::{BspRaySurface, RayGeometry};
    use super::models::StaticModelInstance;

    let copy = commands.spawn((NativeCopy, EditedPlacement)).id();
    commands.queue(move |world: &mut World| {
        let Some(parent) = world.get::<ChildOf>(source).map(ChildOf::parent) else {
            // The level was unloaded before the queued copy could run.
            world.entity_mut(copy).despawn();
            return;
        };
        let pose = *world
            .get::<Transform>(source)
            .expect("native draw transform");
        world
            .entity_mut(copy)
            .insert((ChildOf(parent), pose, Visibility::Inherited));
        copy_draw_layers(world, source, copy);
        if let Some(mut instance) = world.get::<StaticModelInstance>(source).cloned() {
            instance.duplicate_surfaces(world, copy);
            world.entity_mut(copy).insert(instance);
            if let Some(ray) = world.get::<RayGeometry>(source).cloned() {
                world.entity_mut(copy).insert(ray);
            }
        } else {
            let bounds = *world.get::<Aabb>(source).expect("BSP surface bounds");
            let lighting = *world
                .get::<WorldSurfaceLighting>(source)
                .expect("BSP lighting");
            world.entity_mut(copy).insert((bounds, lighting));
            if let Some(draw) = world.get::<NativeWorldSurface>(source).cloned() {
                world.entity_mut(copy).insert(draw);
            } else {
                let water = world
                    .get::<NativeWaterSurface>(source)
                    .expect("water surface")
                    .clone();
                world.entity_mut(copy).insert(water);
            }
            if let Some(ray) = world.get::<BspRaySurface>(source).copied() {
                world.entity_mut(copy).insert(ray);
            }
        }
    });
    copy
}

#[derive(Resource)]
pub(crate) struct WorldWaterLighting(pub(crate) Arc<NativeWaterLights>);

/// Native coordinates are Z-up inches. Bevy uses Y-up metres.
pub(crate) fn source_frame() -> Mat4 {
    Mat4::from_cols(Vec4::X, -Vec4::Z, Vec4::Y, Vec4::W)
        * Mat4::from_scale(Vec3::splat(crate::assets::SOURCE_UNIT_METERS))
}

// BSP model zero is fixed terrain. Removed brushes still account for a model,
// but only active owners get an entity. Preserve the export's entity order.
fn brush_bindings<'a>(
    models: &[BrushModel],
    sources: &'a [BrushDefinition],
) -> Result<Vec<(usize, &'a BrushDefinition)>, String> {
    let mut covered = vec![false; models.len()];
    let mut active = vec![false; models.len()];
    let mut bindings = Vec::with_capacity(sources.len());
    for source in sources {
        let removed = source
            .initial_state
            .as_ref()
            .is_some_and(|state| state.removed);
        let index = source
            .source
            .get("model")
            .and_then(|part| part.strip_prefix('*'))
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|&index| index < models.len());
        let Some(index) = index else {
            if removed {
                continue;
            }
            return Err(format!(
                "Original brush {} has no valid source model",
                source.id
            ));
        };
        covered[index] = true;
        if !removed {
            require_export!(!active[index], "Duplicate original brush owner *{index}");
            active[index] = true;
            bindings.push((index, source));
        }
    }
    for (index, model) in models.iter().enumerate().skip(1) {
        require_export!(
            model.surface_count == 0 || covered[index],
            "Original world brush *{index} has no gameplay owner"
        );
    }
    Ok(bindings)
}

impl LoadedWorld {
    pub(crate) fn spawn(
        self,
        commands: &mut Commands,
        server: &AssetServer,
        geometries: &mut Assets<NativeWorldGeometry>,
        materials: &mut Assets<NativeWorldMaterial>,
        water_materials: &mut Assets<NativeWaterMaterial>,
        sun: &SunLightDefinition,
        environment: &EnvironmentDefinition,
    ) -> Result<(), String> {
        let world = self.definition;
        let bindings = brush_bindings(&world.models, &environment.brush_entities)?;
        for &(index, _) in &bindings {
            let brush = &world.models[index];
            if index == 0 || brush.surface_count == 0 {
                continue;
            }
            let first = brush.start_surf_index as usize;
            for surface in &world.surfaces[first..first + brush.surface_count] {
                let source = &self.materials[&surface.material_file];
                require_export!(
                    surface.flags & 8 == 0 || !source.world_shadow_only(),
                    "Shadow-only brush *{index} requires its transform owner"
                );
                require_export!(
                    !matches!(
                        source.technique_set(),
                        "wpc_sw4_3d_unlit_1layer_8691j77q"
                            | "wpc_sw4_3d_unlit_3layer_normal_script_q1z1f6w1"
                    ),
                    "Parallax entity *{index} requires its original scriptVector0 override owner"
                );
            }
        }
        let lightmaps: Vec<_> = world
            .lightmaps
            .iter()
            .map(|map| super::material::image(server, &map.secondary))
            .collect();
        let probes: Vec<_> = world
            .reflection
            .probes
            .iter()
            .map(|probe| super::material::image(server, &probe.reflection_image))
            .collect();
        let mut bound = HashMap::new();
        let mut pipelines = HashSet::new();
        let mut refraction = Vec::new();
        let mut missing = BTreeMap::new();
        let mut images = HashMap::new();
        let mut water_indices = Vec::new();
        let mut bind =
            |surface: &Surface, source: &MaterialDefinition| -> Result<BoundMaterial, String> {
                let probe = probes[surface.reflection_probe_index].clone();
                let lightmap = lightmaps.get(surface.lightmap_index).cloned();
                if source.technique_set() == "wpc_cod7water_we876z2f" {
                    let lightmap =
                        lightmap.ok_or("Original water requires its directional lightmap")?;
                    let (material, state) = source.water(server, lightmap, probe)?;
                    for (image, _) in &material.textures {
                        images.entry(image.id()).or_insert_with(|| image.clone());
                    }
                    return Ok(BoundMaterial::Water(water_materials.add(material), state));
                }
                let (material, state) = source.world(server, lightmap, probe)?;
                let resolved = match &material {
                    NativeWorldMaterial::Map(map) => map.resolved_slot,
                    _ => None,
                };
                for (index, image) in material.images().enumerate() {
                    if Some(index) != resolved {
                        images.entry(image.id()).or_insert_with(|| image.clone());
                    }
                }
                let stride = material.auxiliary_stride();
                pipelines.insert(material.pipeline_key(
                    state,
                    source.bsp_pass(),
                    self.geometry.vertex_stride,
                ));
                let handle = materials.add(material);
                if let Some(slot) = resolved {
                    refraction.push((handle.id(), slot));
                }
                Ok(BoundMaterial::World(handle, state, stride))
            };
        for surface in &world.surfaces {
            use std::collections::hash_map::Entry;
            let source = &self.materials[&surface.material_file];
            if source.world_debug_only() || surface.flags & 8 != 0 && source.world_shadow_only() {
                continue;
            }
            let material = match bound.entry(surface.binding_key()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    if missing.contains_key(&surface.material_file) {
                        continue;
                    }
                    match bind(surface, source) {
                        Ok(material) => entry.insert(material),
                        Err(error) => {
                            missing.insert(surface.material_file.clone(), error);
                            continue;
                        }
                    }
                }
            };
            match material {
                BoundMaterial::Water(..) => water_indices.push(surface.primary_light_index),
                BoundMaterial::World(_, _, Some(stride)) => {
                    require_export!(
                        surface
                            .vertex_data_offset1
                            .saturating_add(surface.vertex_reach * *stride)
                            <= self.geometry.auxiliary.len() as u64,
                        "Original auxiliary vertex range for {}",
                        surface.material
                    );
                }
                _ => {}
            }
        }
        super::material::check_bindings("world", missing)?;
        let water_lights = NativeWaterLights::from_source(
            &world.primary_lights,
            world.sun_primary_light_index,
            sun,
            &world.light_definitions,
            &world.water_techniques,
            water_indices,
            server,
        )
        .map_err(|error| format!("Original water lighting: {error}"))?;

        let sky_image = self.sky.install(commands, server, geometries);
        images.insert(sky_image.id(), sky_image);
        commands.insert_resource(self.lighting);
        commands.insert_resource(self.projectors);
        commands.insert_resource(crate::native_fx::lighting::Source {
            primary: world.primary_lights,
            sun: sun.diffuse_color.truncate(),
            sun_index: world.sun_primary_light_index,
        });
        for image in water_lights.images() {
            images.entry(image.id()).or_insert_with(|| image.clone());
        }
        commands.insert_resource(WorldWaterLighting(water_lights));
        let outdoor = super::material::image(server, &world.outdoor_image);
        images
            .entry(outdoor.id())
            .or_insert_with(|| outdoor.clone());
        commands.insert_resource(super::native_effect::NativeOutdoorMap {
            image: outdoor,
            lookup_rows: world.outdoor_lookup_matrix.map(Vec4::from_array),
            sampler: super::material::code_sampler(
                bevy::render::render_resource::MipmapFilterMode::Nearest,
            ),
        });
        let images = images.into_values().collect();
        let root = commands
            .spawn((
                NativeWorldRoot { images },
                WorldPipelines(pipelines.into_iter().collect()),
                Transform::IDENTITY,
                Visibility::Hidden,
                Name::new("Origins original world"),
            ))
            .id();
        if !refraction.is_empty() {
            commands.entity(root).insert(RefractiveSurfaces(refraction));
        }
        // A moving brush dirties its entire transform root. Keep fixed BSP
        // draws out of both that traversal and Avian's collider hierarchy.
        // The loader reveals all world roots together once all images are ready.
        let brushes = commands
            .spawn((
                NativeWorldRoot { images: Vec::new() },
                Transform::IDENTITY,
                Visibility::Hidden,
                Name::new("Origins original brushes"),
            ))
            .id();
        let mut decal_world = crate::native_fx::decal::World {
            primary: self.geometry.primary.clone(),
            indices: self.geometry.indices.clone(),
            receivers: Vec::new(),
        };
        let geometry = geometries.add(self.geometry);
        let frame = Transform::from_matrix(source_frame());
        let mut brush_owners = vec![None; world.models.len()];
        let mut ownership = HashMap::with_capacity(environment.ownership.len());
        for item in &environment.ownership {
            ownership.entry(item.id.as_str()).or_insert(item);
        }
        for (index, source) in bindings {
            let owner = commands
                .spawn((
                    ChildOf(brushes),
                    source.transform(),
                    Visibility::Inherited,
                    Name::new(source.id.clone()),
                ))
                .id();
            crate::environment::brushes::bind(
                commands,
                owner,
                source,
                source.visual_meshes,
                ownership.get(source.id.as_str()).copied(),
            );
            brush_owners[index] = Some(owner);
        }
        let mut shadow_rays =
            super::hybrid::enabled().then(|| super::hybrid::scene::Mesh::new(geometry.id()));
        for (index, model) in world.models.iter().enumerate() {
            if model.surface_count == 0 {
                continue;
            }
            let owner = if index == 0 {
                root
            } else if let Some(owner) = brush_owners[index] {
                owner
            } else {
                continue;
            };
            let first = model.start_surf_index as usize;
            let mut decal_receivers = Vec::new();
            let mut rays =
                super::hybrid::enabled().then(|| super::hybrid::scene::Mesh::new(geometry.id()));
            for surface in &world.surfaces[first..first + model.surface_count] {
                let source = &self.materials[&surface.material_file];
                if surface.flags & 8 != 0 && source.world_shadow_only() {
                    if surface.flags & 1 != 0
                        && let Some(rays) = &mut shadow_rays
                    {
                        rays.world_surface(
                            &decal_world.primary,
                            &decal_world.indices,
                            surface.vertex_data_offset0,
                            surface.base_index,
                            surface.tri_count * 3,
                            None,
                        );
                    }
                    continue;
                }
                if source.world_debug_only() {
                    continue;
                }
                let binding = &bound[&surface.binding_key()];
                let sh = &world.reflection.probes[surface.reflection_probe_index].lighting_sh;
                let mut entity = commands.spawn((
                    ChildOf(owner),
                    frame,
                    Visibility::Inherited,
                    Aabb::from_min_max(
                        Vec3::from_array(surface.bounds[0]),
                        Vec3::from_array(surface.bounds[1]),
                    ),
                    WorldSurfaceLighting(std::array::from_fn(|i| {
                        Vec4::from_slice(&sh[i * 4..i * 4 + 4])
                    })),
                    Name::new(surface.material.clone()),
                ));
                if index == 0 {
                    entity.insert(super::culling::BspSurface::World(
                        surface.source_surface_index,
                    ));
                }
                let pass = source.bsp_pass();
                if let Some(rays) = &mut rays
                    && (pass != NativeWorldPass::Translucent
                        || matches!(binding, BoundMaterial::Water(..)))
                {
                    use super::hybrid::materials::MaterialKey;
                    let material = match binding {
                        BoundMaterial::Water(material, state) => {
                            (MaterialKey::Water(material.id()), state.alpha_cutoff)
                        }
                        BoundMaterial::World(material, state, _) => (
                            MaterialKey::World(material.id(), state.alpha_cutoff),
                            state.alpha_cutoff,
                        ),
                    };
                    if index == 0 && surface.tri_count != 0 {
                        entity.insert(rays.next_bsp_surface(owner));
                    }
                    rays.world_surface(
                        &decal_world.primary,
                        &decal_world.indices,
                        surface.vertex_data_offset0,
                        surface.base_index,
                        surface.tri_count * 3,
                        Some(material),
                    );
                }
                match binding {
                    BoundMaterial::Water(material, state) => {
                        entity.insert(NativeWaterSurface {
                            geometry: geometry.clone(),
                            material: material.clone(),
                            state: *state,
                            primary_light_index: surface.primary_light_index,
                            primary_byte_offset: surface.vertex_data_offset0,
                            first_index: surface.base_index,
                            index_count: surface.tri_count * 3,
                            sort_key: (u64::from(surface.primary_light_index) << 44)
                                | u64::from(surface.source_surface_index),
                        });
                    }
                    BoundMaterial::World(material, state, _) => {
                        entity.insert(NativeWorldSurface {
                            pass,
                            sort_key: (surface.material_draw_surf & 0xfff0_0fff_fe00_ffff)
                                | (u64::from(surface.primary_light_index) << 44),
                            source_surface_index: surface.source_surface_index,
                            geometry: geometry.clone(),
                            material: material.clone(),
                            state: *state,
                            primary_byte_offset: surface.vertex_data_offset0,
                            auxiliary_byte_offset: surface.vertex_data_offset1,
                            first_index: surface.base_index,
                            index_count: surface.tri_count * 3,
                        });
                    }
                }
                if source.receives_marks() {
                    decal_receivers.push(crate::native_fx::decal::Receiver {
                        entity: entity.id(),
                        bounds: surface.bounds.map(Vec3::from_array),
                        vertex_offset: surface.vertex_data_offset0 as usize,
                        first_index: surface.base_index as usize,
                        index_count: surface.tri_count as usize * 3,
                        surface_type_bits: source.surface_type_bits,
                        lightmap_index: surface.lightmap_index,
                        probe_index: surface.reflection_probe_index,
                        primary_light_index: surface.primary_light_index,
                        lightmap: lightmaps.get(surface.lightmap_index).cloned(),
                        probe: probes[surface.reflection_probe_index].clone(),
                        lighting: std::array::from_fn(|i| Vec4::from_slice(&sh[i * 4..i * 4 + 4])),
                    });
                }
            }
            if !decal_receivers.is_empty() {
                decal_world.receivers.push(decal_receivers);
            }
            if let Some(mesh) = rays.and_then(super::hybrid::scene::Mesh::finish) {
                commands.entity(owner).insert(mesh);
            }
        }
        if let Some(mesh) = shadow_rays.and_then(super::hybrid::scene::Mesh::finish) {
            commands.spawn((
                ChildOf(root),
                Transform::IDENTITY,
                Visibility::Inherited,
                mesh,
            ));
        }
        commands.insert_resource(world.reflection);
        commands.insert_resource(self.visibility);
        commands.insert_resource(decal_world);
        Ok(())
    }
}

fn surface_primary(
    source: &crate::native_fx::lighting::Source,
    key: u64,
    eye: Vec3,
    bsp_scene: Option<&NativeWorldScene>,
) -> [Vec4; 4] {
    // Bits 44..52 select the authored primary light. BSP and model shaders
    // share this layout, but model shaders already evaluate their own sun.
    let index = ((key >> 44) & 255) as usize;
    if index != 0
        && index == source.sun_index as usize
        && let Some(scene) = bsp_scene
    {
        // A negative radius denotes the direction towards the sun, in the
        // same Z-up basis as the material normal. No eye translation applies.
        return [
            scene.sun_position.with_w(-1.),
            scene.sun_diffuse,
            Vec4::ZERO,
            Vec4::ZERO,
        ];
    }
    source.primary.get(index).map_or([Vec4::ZERO; 4], |light| {
        super::native_light::primary_rows(index, light, eye)
    })
}

pub(crate) fn object_constants(
    lights: Option<Res<crate::native_fx::lighting::Source>>,
    camera: Query<
        (
            &GlobalTransform,
            &bevy::camera::visibility::VisibleEntities,
            Option<&NativeWorldScene>,
        ),
        With<super::GameCamera>,
    >,
    mut surfaces: Query<(
        &GlobalTransform,
        &WorldSurfaceLighting,
        Option<&WorldSurfaceColor>,
        Option<&mut NativeWorldObject>,
        Option<&mut ModelSourceObject>,
        Option<&NativeWorldSurface>,
        Option<&super::native_model::NativeModelSurface>,
    )>,
    mut commands: Commands,
) {
    let Ok((camera, visible, scene)) = camera.single() else {
        return;
    };
    let scene = scene.filter(|_| crate::rendering::RenderFeature::BspSun.enabled());
    let inverse_frame = source_frame().inverse();
    let eye = inverse_frame.transform_point3(camera.translation());
    let to_eye = Mat4::from_translation(-eye) * inverse_frame;
    let primary = lights.as_deref();
    let model_class = std::any::TypeId::of::<super::native_model::NativeModelSurface>();
    for (class, &entity) in [
        std::any::TypeId::of::<NativeWorldSurface>(),
        model_class,
        std::any::TypeId::of::<NativeWaterSurface>(),
    ]
    .into_iter()
    .flat_map(|class| visible.iter(class).map(move |entity| (class, entity)))
    {
        let Ok((transform, lighting, color, object, model, bsp, placement)) =
            surfaces.get_mut(entity)
        else {
            continue;
        };
        let matrix = to_eye * transform.to_matrix();
        // Water binds its own projected light.
        let primary = match (primary, bsp, placement) {
            (Some(source), Some(surface), _) => {
                surface_primary(source, surface.sort_key, eye, scene)
            }
            (Some(source), _, Some(model)) => surface_primary(source, model.sort_key.0, eye, None),
            _ => [Vec4::ZERO; 4],
        };
        let constants = NativeWorldObject {
            world_rows: std::array::from_fn(|i| matrix.row(i)),
            reflection_lighting_sh0: lighting.0[0],
            reflection_lighting_sh1: lighting.0[1],
            reflection_lighting_sh2: lighting.0[2],
            color: color.map_or(Vec4::ONE, |color| color.0),
            primary,
        };
        if let Some(mut object) = object {
            object.set_if_neq(constants);
        } else if let Some(mut model) = model {
            model.set_if_neq(ModelSourceObject(constants));
        } else if class == model_class {
            commands.entity(entity).insert(ModelSourceObject(constants));
        } else {
            commands.entity(entity).insert(constants);
        }
    }
}

#[test]
fn bsp_sun_is_directional_and_only_applies_to_its_authored_surfaces() {
    let source = crate::native_fx::lighting::Source {
        primary: Vec::new(),
        sun: Vec3::ONE,
        sun_index: 1,
    };
    let sun = SunLightDefinition::from_world_sun(Vec3::new(-30., 90., 0.), Vec4::ONE);
    let mut scene = NativeWorldScene {
        sun_position: sun.dir.extend(0.),
        sun_diffuse: Vec4::new(14., 12., 8., 1.),
        ..default()
    };
    let key = (1_u64 << 44) | 0x9000_02;
    let rows = surface_primary(&source, key, Vec3::ZERO, Some(&scene));
    assert!(rows[0].abs_diff_eq(Vec4::new(0., 0.8660254, 0.5, -1.), 1e-5));
    assert_eq!(rows[1], scene.sun_diffuse);
    assert_eq!(
        surface_primary(&source, key, Vec3::splat(400.), Some(&scene)),
        rows
    );
    scene.sun_diffuse *= 0.4;
    assert_eq!(
        surface_primary(&source, key, Vec3::ZERO, Some(&scene))[1],
        scene.sun_diffuse
    );
    // No model, inactive primary, or unrelated light may take the BSP sun path.
    assert_eq!(
        surface_primary(&source, key, Vec3::ZERO, None),
        [Vec4::ZERO; 4]
    );
    for other in [0, 2, 255] {
        assert_eq!(
            surface_primary(&source, other << 44, Vec3::ZERO, Some(&scene)),
            [Vec4::ZERO; 4]
        );
    }
}

#[cfg(test)]
#[test]
fn model_draws_keep_camera_inputs_without_a_world_uniform() {
    use bevy::camera::visibility::VisibleEntities;
    use std::any::TypeId;

    let mut app = App::new();
    app.add_systems(Update, object_constants);
    let mut visible = VisibleEntities::default();
    let [world, water, model] = [
        TypeId::of::<NativeWorldSurface>(),
        TypeId::of::<NativeWaterSurface>(),
        TypeId::of::<super::native_model::NativeModelSurface>(),
    ]
    .map(|class| {
        let draw = app
            .world_mut()
            .spawn((
                GlobalTransform::from_translation(Vec3::Y),
                WorldSurfaceLighting([Vec4::X, Vec4::Y, Vec4::Z]),
            ))
            .id();
        visible.push(draw, class);
        draw
    });
    let camera = app
        .world_mut()
        .spawn((super::GameCamera, GlobalTransform::IDENTITY, visible))
        .id();
    let mut previous = None;
    for position in [Vec3::ZERO, Vec3::X] {
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(position));
        app.update();
        let draws = app.world();
        let constants = *draws.get::<NativeWorldObject>(world).unwrap();
        assert!(draws.get::<NativeWorldObject>(water) == Some(&constants));
        assert!(draws.get::<NativeWorldObject>(model).is_none());
        assert!(draws.get::<ModelSourceObject>(model).unwrap().0 == constants);
        assert!(previous != Some(constants));
        previous = Some(constants);
    }
}

#[test]
fn world_readiness_tracks_only_loaded_image_dependencies() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>();
    let handle = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::default());
    let server = app.world().resource::<AssetServer>();
    let mut world = NativeWorldRoot { images: Vec::new() };
    assert!(world.images_ready(server));
    world.images.push(handle);
    assert!(!world.images_ready(server));
}

#[test]
fn brush_owners_must_cover_visible_models_once_in_export_order() {
    let models: [_; 4] = std::array::from_fn(|_| BrushModel {
        start_surf_index: 0,
        surface_count: 1,
    });
    let brush = |part: &str, removed: bool| {
        serde_json::from_value::<BrushDefinition>(serde_json::json!({
            "id":part,"position":[0,0,0],"rotation":[0,0,0,1],"bounds":[[0,0,0],[1,1,1]],
            "source":{"model":part},"volumes":[],"visual_meshes":1,
            "initial_state":{"removed":removed,"visible":true,"solid":true}
        }))
        .unwrap()
    };
    let mut sources = vec![brush("*3", false), brush("*2", true), brush("*1", false)];
    let active = brush_bindings(&models, &sources).unwrap();
    assert_eq!(active.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [3, 1]);
    assert!(brush_bindings(&models, &sources[..2]).is_err());
    for invalid in ["*1", "*4", "bad"] {
        sources.push(brush(invalid, false));
        assert!(brush_bindings(&models, &sources).is_err());
        sources.pop();
    }
}
