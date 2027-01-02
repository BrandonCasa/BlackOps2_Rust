use std::{
    borrow::Cow,
    ffi::OsString,
    path::{Path, PathBuf},
};

use avian3d::prelude::*;
use bevy::{
    prelude::*,
    world_serialization::{
        WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceReady, WorldInstanceSpawner,
    },
};

use crate::GameState;
use crate::maps::MapId;

pub(crate) const SOURCE_UNIT_METERS: f32 = 0.0254;

pub const ATTRIBUTE_SURFACE: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Surface",
    0x4f52_4947_5355_5246,
    bevy::render::render_resource::VertexFormat::Float32,
);

pub(crate) const ENGINE_SURFACES: [&str; 33] = [
    "default",
    "bark",
    "brick",
    "carpet",
    "cloth",
    "concrete",
    "dirt",
    "flesh",
    "foliage",
    "glass",
    "grass",
    "gravel",
    "ice",
    "metal",
    "mud",
    "paper",
    "plaster",
    "rock",
    "sand",
    "snow",
    "water",
    "wood",
    "asphalt",
    "ceramic",
    "plastic",
    "rubber",
    "cushion",
    "fruit",
    "paintedmetal",
    "riotshield",
    "slush",
    "player",
    "tallgrass",
];

#[derive(Resource, Default)]
pub struct LaunchOptions {
    pub asset_root: PathBuf,
}

pub(crate) fn installed_assets(accept: impl Fn(&Path) -> bool) -> Result<PathBuf, String> {
    std::env::current_exe()
        .map_err(|err| err.to_string())?
        .ancestors()
        .skip(1)
        .map(|parent| parent.join("assets"))
        .find(|path| accept(path))
        .ok_or_else(|| {
            "Place the assets directory beside the executable or its profile directory".to_owned()
        })
}

pub(crate) fn argument(
    flag: &str,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, String> {
    args.next()
        .filter(|value| !value.is_empty() && !value.as_encoded_bytes().starts_with(b"--"))
        .ok_or_else(|| format!("{flag} requires a value"))
}

pub(crate) fn asset_directory(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<PathBuf, String> {
    let path = argument("--asset-root", args)?;
    std::path::absolute(path).map_err(|err| format!("Invalid --asset-root: {err}"))
}

impl LaunchOptions {
    pub fn parse(args: impl Iterator<Item = OsString>) -> Self {
        Self::try_parse(args)
            .unwrap_or_else(|error| panic!("{error}"))
            .0
    }

    pub fn try_parse(mut args: impl Iterator<Item = OsString>) -> Result<(Self, MapId), String> {
        let mut root = None;
        let mut map = None;
        while let Some(arg) = args.next() {
            if arg == "--asset-root" {
                root = Some(asset_directory(&mut args)?);
            } else if arg == "--map" {
                let name = argument("--map", &mut args)?;
                map = Some(
                    MapId::parse(&name.to_string_lossy())
                        .ok_or("--map must be origins, tranzit, dierise, buried or deadair")?,
                );
            }
        }
        let root = match root {
            Some(path) => path,
            None => installed_assets(|path| {
                map.unwrap_or_default()
                    .root(path)
                    .join("game.json")
                    .is_file()
            })?,
        };
        Self::resolve(root, map)
    }

    pub(crate) fn resolve(
        mut root: PathBuf,
        requested: Option<MapId>,
    ) -> Result<(Self, MapId), String> {
        let mut current = MapId::try_at(&root)?;
        if let Some(id) = requested
            && current != id.assets()
        {
            root = id.root(&root);
            current = MapId::try_at(&root)?;
        }
        let id = requested.unwrap_or(current);
        if current != id.assets() || !root.join("world.json").is_file() {
            return Err(format!(
                "Missing {} export at {}. Run pwsh -File tools/export_assets.ps1 -Map {}",
                id.assets().title(),
                root.display(),
                id.assets().key()
            ));
        }
        Ok((Self { asset_root: root }, id))
    }
}

pub use crate::origins::{GameDefinition, Tuning};
#[derive(Component)]
pub(crate) struct MapRoot;
#[derive(Component)]
pub struct WorldCollider;
#[derive(Component, Clone, Copy)]
pub(crate) struct WorldContents(pub u32);
#[derive(Component)]
pub(crate) struct WorldTerrain;
pub(crate) const RAGDOLL_WORLD_LAYER: u32 = 256;
pub(crate) const DYNENT_WORLD_LAYER: u32 = 512;
pub(crate) fn world_collision_layers(contents: u32) -> CollisionLayers {
    let membership = if contents & 1 != 0 { 1 } else { 0 }
        | if contents & 0x10000 != 0 {
            crate::environment::PLAYER_INGRESS_LAYER
        } else {
            0
        }
        | if contents & 0x20000 != 0 {
            crate::environment::MONSTER_CLIP_LAYER
        } else {
            0
        }
        | if contents & 0x0281ee93 != 0 {
            RAGDOLL_WORLD_LAYER
        } else {
            0
        }
        | if contents & 0x0280ec93 != 0 {
            DYNENT_WORLD_LAYER
        } else {
            0
        };
    CollisionLayers::new(membership, LayerMask::ALL)
}
// The exporter's riotshield and slush entries shift the T6 player and tallgrass IDs.
fn native_surface_type(surface: usize) -> Result<u32, String> {
    match surface {
        0..=28 => Ok(surface as u32),
        29 => Ok(31),
        31 => Ok(29),
        32 => Ok(30),
        30 => Err("Exported slush surface has no native T6 surface type".into()),
        _ => Err("Invalid exported surface type".into()),
    }
}

fn collision_bits(value: &serde_json::Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|bits| u32::try_from(bits).ok())
        .or_else(|| u32::from_str_radix(value.as_str()?.trim_start_matches("0x"), 16).ok())
}

pub(crate) fn collision_contents(metadata: &serde_json::Value) -> Option<u32> {
    collision_bits(&metadata["contents"]).or_else(|| (metadata["group"] == "soup").then_some(1))
}

fn collision_flags(metadata: &serde_json::Value) -> Option<u32> {
    metadata
        .get("surface_flags")
        .map_or(Some(0), collision_bits)
}

#[derive(Bundle)]
pub(crate) struct SurfaceCollider {
    body: RigidBody,
    collider: Collider,
    world: WorldCollider,
    pub contents: WorldContents,
    layers: CollisionLayers,
    pub flags: crate::movement::physics::SurfaceFlags,
}

impl SurfaceCollider {
    pub fn new(
        contents: u32,
        flags: u32,
        vertices: Vec<Vec3>,
        triangles: Vec<[u32; 3]>,
    ) -> Result<Self, String> {
        let collider = Collider::try_trimesh(vertices, triangles)
            .map_err(|error| format!("Invalid collision geometry: {error:?}"))?;
        Ok(Self {
            body: RigidBody::Static,
            collider,
            world: WorldCollider,
            contents: WorldContents(contents),
            layers: world_collision_layers(contents),
            flags: crate::movement::physics::SurfaceFlags(flags),
        })
    }
}

fn mesh_surface_colliders(
    mesh: &Mesh,
    game: &GameDefinition,
    contents: u32,
    metadata: &serde_json::Value,
) -> Result<Vec<(usize, SurfaceCollider)>, String> {
    use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
        return Err("Required collision mesh is not a triangle list".into());
    }
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return Err("Required collision mesh has no Float32x3 positions".into());
    };
    let Some(VertexAttributeValues::Float32(surfaces)) = mesh.attribute(ATTRIBUTE_SURFACE) else {
        return Err("Required collision mesh has no Float32 _SURFACE attribute".into());
    };
    let indices: Cow<'_, [u32]> = match mesh.indices() {
        Some(Indices::U32(values)) => Cow::Borrowed(values),
        Some(Indices::U16(values)) => Cow::Owned(values.iter().copied().map(u32::from).collect()),
        None => {
            let len =
                u32::try_from(positions.len()).map_err(|_| "Collision vertex count exceeds u32")?;
            Cow::Owned((0..len).collect())
        }
    };
    world_surface_colliders(positions, surfaces, &indices, game, contents, metadata)
}

pub(crate) fn world_surface_colliders(
    positions: &[[f32; 3]],
    surfaces: &[f32],
    indices: &[u32],
    game: &GameDefinition,
    contents: u32,
    metadata: &serde_json::Value,
) -> Result<Vec<(usize, SurfaceCollider)>, String> {
    let source_flags = collision_flags(metadata).ok_or("Invalid collision surface_flags")?;
    if surfaces.len() != positions.len() {
        return Err("Required collision mesh contains invalid _SURFACE IDs or vertex count".into());
    }
    let (triangles, remainder) = indices.as_chunks::<3>();
    if triangles.is_empty() || !remainder.is_empty() {
        return Err("Required collision mesh contains no complete triangles".into());
    }
    let mut triangles = Cow::Borrowed(triangles);
    if game.map == MapId::DieRise
        && contents == 0x0802_0000
        && let Some(starts) = metadata["brushStarts"].as_array()
    {
        // An AI-only box hangs across the approach to the lobby drop. Keep the
        // surrounding walls and floor clips, including the rest of this mesh.
        let drops: Vec<_> = game
            .content
            .navigation_links
            .iter()
            .filter(|link| link.source_animation.as_deref() == Some("zm_jump_down_190"))
            .filter_map(|link| link.negotiation.as_ref())
            .map(|link| Vec3::from_array(link.start.position))
            .collect();
        let mut end = triangles.len();
        for start in starts.iter().rev() {
            let start = start
                .as_u64()
                .filter(|&i| i < end as u64)
                .ok_or("Invalid collision brush boundaries")? as usize;
            if end - start == 12 {
                let mut min = Vec3::splat(f32::INFINITY);
                let mut max = Vec3::splat(f32::NEG_INFINITY);
                for &i in triangles[start..end].as_flattened() {
                    let p =
                        Vec3::from_array(*positions.get(i as usize).ok_or("Missing brush vertex")?);
                    min = min.min(p);
                    max = max.max(p);
                }
                if drops.iter().any(|p| {
                    p.xz().cmpgt(min.xz()).all()
                        && p.xz().cmplt(max.xz()).all()
                        && p.y < min.y
                        && max.y <= p.y + 72. * SOURCE_UNIT_METERS
                }) {
                    triangles.to_mut().drain(start..end);
                }
            }
            end = start;
        }
    }
    let mut walk = Vec::new();
    if let Some(brushes) = game.walk_surfaces.get(&contents)
        && let Some(starts) = metadata["brushStarts"].as_array()
    {
        walk.resize(triangles.len(), 0);
        for (slot, brush) in brushes {
            let first = starts
                .get(*slot)
                .and_then(|v| v.as_u64())
                .ok_or("Missing clip brush")? as usize;
            let end = starts
                .get(*slot + 1)
                .and_then(|v| v.as_u64())
                .map_or(walk.len(), |v| v as usize);
            let range = triangles
                .get(first..end)
                .ok_or("Invalid clip brush range")?;
            for (flag, &[a, b, c]) in walk[first..end].iter_mut().zip(range) {
                let point = |i: u32| {
                    positions
                        .get(i as usize)
                        .copied()
                        .map(Vec3::from_array)
                        .ok_or("Missing clip vertex")
                };
                let a = point(a)?;
                // Exported convex brushes wind inward. Use the source face's outward normal.
                *flag = brush.walk_flags((point(c)? - a).cross(point(b)? - a));
            }
        }
    }
    let mut groups = std::collections::BTreeMap::new();
    for (index, triangle) in triangles.iter().enumerate() {
        let surface = *surfaces
            .get(triangle[0] as usize)
            .ok_or("Collision triangle references a missing vertex")?;
        if surface < 0. || surface.fract() != 0. {
            return Err("Collision triangle has an invalid _SURFACE ID".into());
        }
        if triangle[1..]
            .iter()
            .any(|&i| surfaces.get(i as usize) != Some(&surface))
        {
            return Err("Collision triangle has inconsistent source _SURFACE IDs".into());
        }
        groups
            .entry((surface as usize, walk.get(index).copied().unwrap_or(0)))
            .or_insert_with(Vec::new)
            .push(*triangle);
    }
    groups
        .into_iter()
        .map(|((surface, walk), mut triangles)| {
            let native = native_surface_type(surface)?;
            let mut remap = std::collections::HashMap::new();
            let mut vertices = Vec::new();
            for index in triangles.as_flattened_mut() {
                let original = *index;
                *index = *remap.entry(original).or_insert_with(|| {
                    let index = vertices.len() as u32;
                    vertices.push(Vec3::from_array(positions[original as usize]));
                    index
                });
            }
            let flags = walk | (source_flags & !(0x3f << 20)) | (native << 20);
            Ok((
                surface,
                SurfaceCollider::new(contents, flags, vertices, triangles)?,
            ))
        })
        .collect()
}

#[derive(Component)]
pub(crate) struct StaticPropRoot;

#[derive(serde::Deserialize)]
struct WorldMetadata {
    #[serde(rename = "baseName")]
    zone: String,
    #[serde(flatten)]
    models: crate::rendering::models::StaticModelDefinition,
    #[serde(flatten)]
    fog: crate::rendering::fog::WorldFogDefinition,
    #[serde(flatten)]
    draws: crate::rendering::world::WorldDrawDefinition,
    #[serde(rename = "lightGrid")]
    light_grid: crate::rendering::light_grid::GridDefinition,
}
pub struct GameAssetsPlugin;
impl Plugin for GameAssetsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Loading), begin_load)
            .add_observer(scene_ready)
            .add_systems(Update, asset_failures)
            .add_systems(
                Update,
                (poll_definition, finish_load)
                    .chain()
                    .run_if(in_state(GameState::Loading)),
            );
    }
}

#[cfg(feature = "renzora")]
pub(crate) fn install_preview(app: &mut App) {
    // Simulate and path validation share the same hidden terrain as Play.
    app.add_observer(scene_ready).add_systems(
        Update,
        (
            begin_load.run_if(resource_added::<LaunchOptions>),
            poll_definition,
            // A failed load is logged in the editor, which keeps running.
            // Never start preview effects without their required inputs.
            finish_load
                .run_if(resource_exists::<crate::native_fx::Catalog>)
                .run_if(resource_exists::<crate::rendering::native_vision::NativeVision>),
        )
            .chain()
            .run_if(resource_exists::<LaunchOptions>)
            .run_if(in_state(GameState::Loading)),
    );
}

#[derive(Resource)]
struct DefinitionTask(bevy::tasks::Task<Result<(GameDefinition, LevelGraphics), String>>);

enum LevelGraphics {
    Exported(Box<WorldGraphics>),
    Platform(Box<crate::rendering::world::ActorLighting>),
}

pub(crate) struct WorldGraphics {
    models: crate::rendering::models::LoadedModels,
    fog: crate::rendering::fog::WorldFogDefinition,
    draws: crate::rendering::world::LoadedWorld,
}

/// Keep native fog and effect bindings without placing the donor level's
/// geometry, local lamps or baked lighting volumes under the deck.
pub(crate) fn platform_lighting(
    root: &Path,
    game: &GameDefinition,
) -> Result<crate::rendering::world::ActorLighting, String> {
    let data: WorldMetadata = crate::origins::try_read(&root.join(&game.world_metadata))?;
    if data.zone != game.map.assets().zone() {
        return Err("Dead Air requires the Origins export".into());
    }
    data.draws.actor_lighting(
        data.fog,
        crate::maps::dead_air::stage::actor_sky(),
        crate::maps::dead_air::stage::ACTOR_FILL,
    )
}

impl WorldGraphics {
    pub(crate) fn load(root: &Path, file: &str, zone: &str) -> Result<Self, String> {
        let metadata: WorldMetadata = crate::origins::try_read(&root.join(file))?;
        if metadata.zone != zone {
            return Err(format!(
                "World and gameplay exports disagree at {}",
                root.display()
            ));
        }
        metadata.fog.validate()?;
        let models = metadata.models.load(
            root,
            metadata.draws.reflection_probes(),
            metadata.draws.placement_count(),
        )?;
        Ok(Self {
            models,
            fog: metadata.fog,
            draws: metadata.draws.load(root, metadata.light_grid)?,
        })
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct WorldAssets<'w> {
    pub(crate) server: Res<'w, AssetServer>,
    geometries: ResMut<'w, Assets<crate::rendering::native::NativeWorldGeometry>>,
    materials: ResMut<'w, Assets<crate::rendering::native::NativeWorldMaterial>>,
    model_materials: ResMut<'w, Assets<crate::rendering::native_model::NativeModelMaterial>>,
    model_vertex_lighting: ResMut<'w, Assets<crate::rendering::native_model::ModelVertexLighting>>,
    water_materials: ResMut<'w, Assets<crate::rendering::native_water::NativeWaterMaterial>>,
}

impl WorldAssets<'_> {
    pub(crate) fn spawn(
        &mut self,
        commands: &mut Commands,
        graphics: WorldGraphics,
        environment: &crate::environment::EnvironmentDefinition,
    ) -> Result<(), String> {
        let models = graphics.models.prepare(
            &self.server,
            &mut self.geometries,
            &mut self.model_materials,
            &mut self.model_vertex_lighting,
        )?;
        graphics.draws.spawn(
            commands,
            &self.server,
            &mut self.geometries,
            &mut self.materials,
            &mut self.water_materials,
            &graphics.fog.initial_sun_light(),
            environment,
        )?;
        commands.insert_resource(graphics.fog);
        models.spawn(commands);
        Ok(())
    }
}

/// Drop map-owned buffers and in-flight work even when the next tab is empty.
pub(crate) fn release_world(commands: &mut Commands) {
    commands.remove_resource::<crate::rendering::reflection::ReflectionWorld>();
    commands.remove_resource::<crate::rendering::fog::WorldFogDefinition>();
    commands.remove_resource::<crate::rendering::model_lighting::ModelLightingSource>();
    commands.remove_resource::<crate::rendering::world::WorldWaterLighting>();
    commands.remove_resource::<crate::rendering::native_effect::NativeOutdoorMap>();
    commands.remove_resource::<DefinitionTask>();
    commands.remove_resource::<crate::rendering::culling::VisibilityWorld>();
    commands.remove_resource::<crate::native_fx::decal::World>();
    commands.remove_resource::<crate::native_fx::lighting::Source>();
}

pub(crate) fn begin_load(
    mut commands: Commands,
    map: Res<MapId>,
    options: Res<LaunchOptions>,
    roots: Query<
        Entity,
        (
            Without<ChildOf>,
            Or<(
                With<MapRoot>,
                With<crate::rendering::models::NativeModelsRoot>,
                With<crate::rendering::world::NativeWorldRoot>,
            )>,
        ),
    >,
) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    release_world(&mut commands);
    let root = options.asset_root.clone();
    let map = *map;
    let task = bevy::tasks::IoTaskPool::get().spawn(async move {
        info!("Zombies asset root: {}", root.display());
        if map == MapId::DeadAir {
            let game = GameDefinition::load_dead_air(&root)?;
            let lighting = platform_lighting(&root, &game)?;
            return Ok((game, LevelGraphics::Platform(Box::new(lighting))));
        }
        let definition = GameDefinition::try_load_from_root(&root)?;
        let graphics =
            WorldGraphics::load(&root, &definition.world_metadata, definition.map.zone())?;
        Ok((definition, LevelGraphics::Exported(Box::new(graphics))))
    });
    commands.insert_resource(DefinitionTask(task));
}

fn poll_definition(
    mut commands: Commands,
    pending: Option<ResMut<DefinitionTask>>,
    mut assets: WorldAssets,
) {
    let Some(mut pending) = pending else {
        return;
    };
    let Some(definition) = bevy::tasks::futures::check_ready(&mut pending.0) else {
        return;
    };
    commands.remove_resource::<DefinitionTask>();
    let (definition, graphics) = match definition {
        Ok(loaded) => loaded,
        Err(reason) => return commands.queue(LoadFailure(reason)),
    };
    match graphics {
        LevelGraphics::Exported(graphics) => {
            if let Err(reason) = assets.spawn(&mut commands, *graphics, &definition.environment) {
                return commands.queue(LoadFailure(reason));
            }
            spawn_collision(&mut commands, &assets.server, &definition);
        }
        LevelGraphics::Platform(lighting) => {
            lighting.install(&mut commands, &assets.server);
            crate::maps::dead_air::collision(&mut commands);
        }
    }
    commands.insert_resource(definition);
}

/// Our rigs play separately exported animation clips. Keep the same loader settings
/// for the glTF and its labeled scene, whichever the asset server sees first.
#[derive(Clone, Copy)]
pub(crate) enum ModelLoad {
    RetainMaterials,
    RenderOnly,
}

impl ModelLoad {
    fn builder(self, server: &AssetServer) -> bevy::asset::LoadBuilder<'_> {
        server
            .load_builder()
            .with_settings(move |settings: &mut bevy::gltf::GltfLoaderSettings| {
                settings.load_animations = false;
                if matches!(self, Self::RenderOnly) {
                    settings.load_materials = bevy::asset::RenderAssetUsages::RENDER_WORLD;
                }
            })
    }

    pub(crate) fn root(self, server: &AssetServer, path: &str) -> WorldAssetRoot {
        WorldAssetRoot(
            self.builder(server)
                .load(bevy::asset::AssetPath::parse(path)),
        )
    }

    pub(crate) fn source(self, server: &AssetServer, path: &str) -> Handle<Gltf> {
        self.builder(server)
            .load(bevy::asset::AssetPath::parse(path).without_label())
    }
}

pub(crate) fn native_scene<'a>(game: &'a GameDefinition, model: &str) -> Option<&'a String> {
    let actor = format!("actor.{model}");
    game.content
        .presentations
        .iter()
        .find(|presentation| presentation.id.0.eq_ignore_ascii_case(&actor))
        .and_then(|presentation| presentation.scene.as_ref())
}

fn spawn_collision(commands: &mut Commands, server: &AssetServer, definition: &GameDefinition) {
    let handle: Handle<WorldAsset> = server
        .load_builder()
        .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
            settings.load_animations = false;
            settings.load_meshes = bevy::asset::RenderAssetUsages::MAIN_WORLD;
            settings.load_materials = bevy::asset::RenderAssetUsages::empty();
        })
        .load(definition.collision_scene.clone());
    commands.spawn((
        Name::new(format!("{} map collision", definition.map.title())),
        WorldAssetRoot(handle),
        MapRoot,
        Visibility::Hidden,
    ));
}

fn scene_ready(
    event: On<WorldInstanceReady>,
    game: Option<Res<GameDefinition>>,
    roots: Query<(), With<MapRoot>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    mesh_entities: Query<&Mesh3d>,
    extras: Query<&bevy::gltf::GltfExtras>,
    meshes: Res<Assets<Mesh>>,
    mut commands: Commands,
) {
    let (Some(game), Ok(())) = (game, roots.get(event.entity)) else {
        return;
    };
    // A single WorldCollider signals readiness. Stage all meshes so a failed
    // scene cannot leave a half-built map eligible for StartingSession.
    let mut pending = Vec::new();
    for entity in children.iter_descendants(event.entity) {
        let Ok(mesh) = mesh_entities.get(entity) else {
            continue;
        };
        let mut ancestor = entity;
        let metadata = loop {
            if let Ok(extra) = extras.get(ancestor) {
                match serde_json::from_str::<serde_json::Value>(&extra.value) {
                    Ok(value) if value.get("group").is_some() => break Some(value),
                    Err(error) => {
                        return commands.queue(LoadFailure(format!(
                            "Invalid collision extras on {ancestor:?}: {error}"
                        )));
                    }
                    _ => {}
                }
            }
            let Ok(parent) = parents.get(ancestor) else {
                break None;
            };
            ancestor = parent.parent();
            if ancestor == event.entity {
                break None;
            }
        };
        let Some(metadata) = metadata else {
            return commands.queue(LoadFailure(format!(
                "Collision mesh {entity:?} has no exported group metadata"
            )));
        };
        if metadata.get("part").is_some() {
            continue;
        }
        let Some(contents) = collision_contents(&metadata) else {
            return commands.queue(LoadFailure(format!(
                "Collision group {:?} has no source contents",
                metadata["group"]
            )));
        };
        let groups = match meshes
            .get(&mesh.0)
            .ok_or_else(|| "Required collision mesh asset is missing".to_owned())
            .and_then(|mesh| mesh_surface_colliders(mesh, &game, contents, &metadata))
        {
            Ok(groups) => groups,
            Err(error) => {
                return commands.queue(LoadFailure(format!(
                    "Collision mesh {:?}: {error}",
                    mesh.0.path()
                )));
            }
        };
        pending.push((entity, metadata["group"] == "soup", groups));
    }
    if pending.iter().all(|(_, _, groups)| groups.is_empty()) {
        return commands.queue(LoadFailure(
            "Required collision scene contains no usable collision meshes".into(),
        ));
    }
    for (entity, terrain, groups) in pending {
        commands.entity(entity).remove::<(
            Collider,
            RigidBody,
            WorldCollider,
            WorldContents,
            WorldTerrain,
            CollisionLayers,
        )>();
        for (surface, collider) in groups {
            let mut child = commands.spawn((
                ChildOf(entity),
                Transform::default(),
                Visibility::default(),
                Name::new(format!("Collision surface {}", ENGINE_SURFACES[surface])),
                collider,
                crate::audio::SurfaceSound(ENGINE_SURFACES[surface].to_owned()),
            ));
            if terrain {
                child.insert(WorldTerrain);
            }
        }
    }
}

/// Preview failures stay in the editor. The standalone host can hand a
/// failed menu session back to the launcher or fail a direct command.
pub(crate) struct LoadFailure(pub String);

impl Command for LoadFailure {
    type Out = ();
    fn apply(self, _world: &mut World) {
        error!("Cannot load level: {}", self.0);
        #[cfg(not(feature = "renzora"))]
        crate::multiplayer::load_failed(_world, self.0);
    }
}

/// Commit a complete set of source data, or leave the resource absent.
pub(crate) fn install_loaded<T: Resource>(
    In(result): In<Result<T, String>>,
    mut commands: Commands,
) {
    match result {
        Ok(resource) => commands.insert_resource(resource),
        Err(reason) => commands.queue(LoadFailure(reason)),
    }
}

pub(crate) fn asset_failures(
    mut commands: Commands,
    mut failures: MessageReader<bevy::asset::UntypedAssetLoadFailedEvent>,
) {
    if let Some(failure) = failures.read().next() {
        commands.queue(LoadFailure(format!(
            "Required asset {}: {}",
            failure.path, failure.error
        )));
    }
}

fn finish_load(
    mut commands: Commands,
    map: Res<MapId>,
    roots: Query<(&WorldAssetRoot, Option<&WorldInstance>), With<MapRoot>>,
    solids: Query<(), With<WorldCollider>>,
    spawner: Res<WorldInstanceSpawner>,
    server: Res<AssetServer>,
    native_worlds: Query<(Entity, &crate::rendering::world::NativeWorldRoot)>,
    native_models: Query<(Entity, &crate::rendering::models::NativeModelsRoot)>,
    mut next: ResMut<NextState<GameState>>,
) {
    if *map == MapId::DeadAir {
        if !solids.is_empty() {
            next.set(GameState::StartingSession);
        }
        return;
    }
    if roots.is_empty()
        || solids.is_empty()
        || native_worlds.is_empty()
        || native_models.is_empty()
        || native_worlds
            .iter()
            .any(|(_, world)| !world.images_ready(&server))
        || native_models
            .iter()
            .any(|(_, models)| !models.images_ready(&server))
        || roots.iter().any(|(scene, instance)| {
            !instance.is_some_and(|instance| spawner.instance_is_ready(**instance))
                || !server.is_loaded_with_dependencies(scene.0.id())
        })
    {
        return;
    }
    for (entity, _) in &native_worlds {
        commands.entity(entity).insert(Visibility::Inherited);
    }
    for (entity, _) in &native_models {
        commands.entity(entity).insert(Visibility::Inherited);
    }
    next.set(GameState::StartingSession);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zombie_launch_accepts_the_library_or_an_individual_export() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().to_owned();
        for id in MapId::ALL {
            let root = id.root(&library);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("world.json"), "{}").unwrap();
            if id.assets() != MapId::Origins {
                std::fs::write(root.join("map.json"), serde_json::to_vec(&id).unwrap()).unwrap();
            }
            for input in [&library, &root] {
                for name in [id.key(), id.zone(), id.title()] {
                    let args = [
                        "--asset-root".into(),
                        input.as_os_str().to_owned(),
                        "--map".into(),
                        name.into(),
                    ];
                    assert_eq!(LaunchOptions::parse(args.into_iter()).asset_root, root);
                }
            }
        }
    }

    #[test]
    fn invalid_solo_arguments_and_manifests_return_errors_before_window_startup() {
        for args in [
            "--map",
            "--asset-root",
            "--map missing",
            "--asset-root --map origins",
        ] {
            assert!(LaunchOptions::try_parse(args.split_whitespace().map(Into::into)).is_err());
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        assert!(LaunchOptions::resolve(root.clone(), None).is_err());
        std::fs::write(root.join("world.json"), "{}").unwrap();
        assert!(LaunchOptions::resolve(root.clone(), Some(MapId::Buried)).is_err());
        std::fs::write(root.join("map.json"), "{").unwrap();
        assert!(
            matches!(LaunchOptions::resolve(root, None), Err(message) if message.contains("map.json"))
        );
    }

    #[test]
    fn world_collision_keeps_player_and_monster_clips_separate() {
        let solid = world_collision_layers(1);
        let player = world_collision_layers(0x10000);
        let monster = world_collision_layers(0x20000);
        for (layers, expected) in [(solid, 1), (player, 4), (monster, 64)] {
            assert_eq!(layers.memberships.0 & (1 | 4 | 64), expected);
        }
    }

    #[test]
    fn collision_metadata_accepts_numeric_hex_and_terrain_groups() {
        for contents in [serde_json::json!("0x00000001"), serde_json::json!(1)] {
            let value = serde_json::json!({"contents": contents, "surface_flags": "0x100404"});
            assert_eq!(collision_contents(&value), Some(1));
            assert_eq!(collision_flags(&value), Some(0x100404));
        }
        let soup = serde_json::json!({"group":"soup"});
        assert_eq!(collision_contents(&soup), Some(1));
        assert_eq!(collision_flags(&soup), Some(0));
        let bad = serde_json::json!({"contents": -1, "surface_flags": "bad value"});
        assert_eq!(collision_contents(&bad), None);
        assert_eq!(collision_flags(&bad), None);
    }

    #[test]
    fn solo_and_dedicated_collision_agree_on_winding_surface_flags_and_layers() {
        use bevy::asset::RenderAssetUsages;
        use bevy::mesh::{Indices, PrimitiveTopology};

        let game = &*crate::test_support::GAME;
        let positions = [
            [0., 0., 0.],
            [0., 0., 1.],
            [1., 0., 0.],
            [1., 0., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
        ];
        let surfaces = [31., 31., 31., 29., 29., 29.];
        let metadata = serde_json::json!({"surface_flags": "0x700404"});
        let raw = world_surface_colliders(
            &positions,
            &surfaces,
            &[0, 1, 2, 3, 4, 5],
            game,
            1,
            &metadata,
        )
        .unwrap();
        assert_eq!(raw.len(), 2);
        for ((surface, shape), (id, native, first)) in raw.iter().zip([(29, 31, 3), (31, 29, 0)]) {
            assert_eq!(*surface, id);
            assert_eq!(shape.flags.0, (native << 20) | 0x404);
            assert_eq!(shape.layers, world_collision_layers(1));
            let mesh = shape.collider.shape().as_trimesh().unwrap();
            assert_eq!(mesh.indices(), &[[0, 1, 2]]);
            let vertices: Vec<_> = mesh.vertices().iter().map(|p| p.to_array()).collect();
            assert_eq!(vertices, positions[first..first + 3]);
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.to_vec())
        .with_inserted_attribute(ATTRIBUTE_SURFACE, surfaces.to_vec());
        for index in [
            None,
            Some(Indices::U16((0..6).collect())),
            Some(Indices::U32((0..6).collect())),
        ] {
            if let Some(index) = index {
                mesh.insert_indices(index);
            }
            let groups = mesh_surface_colliders(&mesh, game, 1, &metadata).unwrap();
            assert_eq!(groups.len(), raw.len());
            for ((id, body), (surface, source)) in groups.iter().zip(&raw) {
                assert_eq!(id, surface);
                assert_eq!(body.flags.0, source.flags.0);
                let actual = body.collider.shape().as_trimesh().unwrap();
                let expected = source.collider.shape().as_trimesh().unwrap();
                assert_eq!(actual.vertices(), expected.vertices());
                assert_eq!(actual.indices(), expected.indices());
            }
        }
    }

    #[test]
    fn a_bad_mesh_cannot_activate_a_partial_collision_scene() {
        use bevy::{asset::RenderAssetUsages, gltf::GltfExtras, mesh::PrimitiveTopology};
        let mut app = App::new();
        app.insert_resource(crate::test_support::GAME.clone())
            .add_observer(scene_ready);
        let world = app.world_mut();
        let mut meshes = Assets::default();
        let triangle = meshes.add(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::MAIN_WORLD,
            )
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]],
            )
            .with_inserted_attribute(ATTRIBUTE_SURFACE, vec![31.0_f32; 3]),
        );
        world.insert_resource(meshes);
        let entity = world.spawn(MapRoot).id();
        let group = world
            .spawn((
                ChildOf(entity),
                GltfExtras {
                    value: r#"{"group":"soup"}"#.into(),
                },
            ))
            .id();
        world.spawn((ChildOf(group), Mesh3d(triangle.clone())));
        let bad = world.spawn((ChildOf(entity), Mesh3d(triangle))).id();
        let event = WorldInstanceReady {
            entity,
            instance_id: WorldInstanceSpawner::default().spawn(Handle::<WorldAsset>::default()),
        };
        world.trigger(event);
        world.flush();
        assert_eq!(world.query::<&WorldCollider>().iter(world).count(), 0);
        #[cfg(not(feature = "renzora"))]
        assert_eq!(world.resource::<Messages<AppExit>>().len(), 1);
        world.despawn(bad);
        world.trigger(event);
        world.flush();
        assert_eq!(world.query::<&WorldTerrain>().iter(world).count(), 1);
    }

    #[test]
    fn invalid_collision_surfaces_are_rejected_before_spawning() {
        let game = &*crate::test_support::GAME;
        let positions = [[0., 0., 0.], [0., 0., 1.], [1., 0., 0.]];
        for surfaces in [
            [-1.; 3],
            [0.5; 3],
            [30.; 3],
            [33.; 3],
            [0., 0., 1.],
            [f32::NAN; 3],
        ] {
            assert!(
                world_surface_colliders(
                    &positions,
                    &surfaces,
                    &[0, 1, 2],
                    game,
                    1,
                    &serde_json::Value::Null
                )
                .is_err()
            );
        }
    }

    #[test]
    fn source_axes_and_units_match_physics() {
        let frame = crate::rendering::world::source_frame();
        for (source, axis) in [
            (Vec3::X, Vec3::X),
            (Vec3::Y, Vec3::NEG_Z),
            (Vec3::Z, Vec3::Y),
        ] {
            assert!(
                frame
                    .transform_vector3(source * 100.)
                    .abs_diff_eq(axis * 2.54, 1e-5)
            );
        }
    }
}

#[test]
#[ignore = "needs all local multiplayer exports"]
fn load_each_multiplayer_world_with_its_materials_and_models() {
    let levels = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/assets/levels");
    let mut errors = Vec::new();
    for map in crate::multiplayer::maps() {
        if let Err(error) = WorldGraphics::load(&levels.join(map.id), "world.json", map.id) {
            errors.push(format!("{}: {error}", map.id));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
#[ignore = "needs the four local Zombies exports"]
fn load_each_zombie_world_with_its_own_lighting_and_brushes() {
    use bevy::ecs::system::RunSystemOnce;
    let library = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/assets");
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    for map in MapId::ALL {
        let world = app.world_mut();
        world.insert_resource(LaunchOptions {
            asset_root: map.root(&library),
        });
        world.insert_resource(map);
        world.run_system_once(begin_load).unwrap();
        let task = world.remove_resource::<DefinitionTask>().unwrap();
        let (definition, graphics) = bevy::tasks::block_on(task.0).unwrap();
        assert_eq!(definition.map, map);
        match graphics {
            LevelGraphics::Exported(graphics) => {
                assert!(!definition.environment.brush_entities.is_empty());
                graphics.fog.validate().unwrap();
            }
            LevelGraphics::Platform(_) => {
                assert_eq!(map, MapId::DeadAir);
                assert!(definition.environment.brush_entities.is_empty());
            }
        }
    }
}
