pub use crate::origins::{GameDefinition, Tuning};
use crate::{
    GameState,
    maps::MapId,
    rendering::{fog, model_lighting, models, native, native_model, native_water, world},
};
use avian3d::prelude::{Collider, CollisionLayers, LayerMask, RigidBody};
use bevy::{
    mesh::{MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    world_serialization::{
        WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceReady, WorldInstanceSpawner,
    },
};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsString,
    path::PathBuf,
};

pub(crate) const SOURCE_UNIT_METERS: f32 = 0.0254;
pub const ATTRIBUTE_SURFACE: MeshVertexAttribute = MeshVertexAttribute::new(
    "Surface",
    0x4f52494753555246,
    bevy::render::render_resource::VertexFormat::Float32,
);
#[derive(Default, Resource)]
pub struct LaunchOptions {
    pub asset_root: PathBuf,
}

impl LaunchOptions {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Self {
        let (mut selected, mut folder) = (None, None);
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--map") => {
                    let raw = args.next().expect("--map requires a map name");
                    selected = Some(
                        MapId::parse(&raw.to_string_lossy())
                            .expect("--map must be origins, tranzit, dierise or buried"),
                    );
                }
                Some("--asset-root") => {
                    folder = Some(PathBuf::from(
                        args.next().expect("--asset-root requires a directory"),
                    ))
                }
                _ => (),
            }
        }
        let mut path = folder.unwrap_or_else(|| {
            let binary = std::env::current_exe().expect("Game executable path");
            for dir in binary.parent().unwrap().ancestors() {
                let base = dir.join("assets");
                if selected
                    .unwrap_or_default()
                    .root(&base)
                    .join("game.json")
                    .is_file()
                {
                    return base;
                }
            }
            panic!("Place the assets directory beside the executable or its profile directory")
        });
        if let Some(map) = selected {
            if MapId::at(&path) != map {
                path = map.root(&path)
            }
            if !path.join("world.json").is_file() || MapId::at(&path) != map {
                panic!(
                    "Missing {} export at {}. Run pwsh -File tools/export_assets.ps1 -Map {}",
                    map.title(),
                    path.display(),
                    map.key()
                )
            }
        }
        Self { asset_root: path }
    }
}
pub(crate) fn native_scene<'a>(game: &'a GameDefinition, model: &str) -> Option<&'a String> {
    let key = format!("actor.{model}");
    for item in &game.content.presentations {
        if key.eq_ignore_ascii_case(&item.id.0) {
            return item.scene.as_ref();
        }
    }
    None
}

#[derive(Component)]
pub(crate) struct StaticPropRoot;
#[derive(Component)]
pub(crate) struct MapRoot;
#[derive(Component)]
pub struct WorldCollider;
#[derive(Component, Copy, Clone)]
pub(crate) struct WorldContents(pub u32);
#[derive(Component)]
pub(crate) struct WorldTerrain;
pub(crate) const RAGDOLL_WORLD_LAYER: u32 = 256;
pub(crate) const DYNENT_WORLD_LAYER: u32 = 512;
pub(crate) fn world_collision_layers(contents: u32) -> CollisionLayers {
    use crate::environment::{MONSTER_CLIP_LAYER, PLAYER_INGRESS_LAYER};
    let mut mask = contents & 1;
    for (bits, layer) in [
        (0x10000, PLAYER_INGRESS_LAYER),
        (0x20000, MONSTER_CLIP_LAYER),
        (0x281ee93, RAGDOLL_WORLD_LAYER),
        (0x280ec93, DYNENT_WORLD_LAYER),
    ] {
        if contents & bits != 0 {
            mask |= layer
        }
    }
    CollisionLayers::new(mask, LayerMask::ALL)
}

#[derive(Default)]
struct Partition {
    indices: HashMap<usize, u32>,
    points: Vec<Vec3>,
    faces: Vec<[u32; 3]>,
}
pub(crate) fn world_surface_colliders(mesh: &Mesh) -> Result<Vec<(usize, Collider)>, String> {
    if !matches!(mesh.primitive_topology(), PrimitiveTopology::TriangleList) {
        return Err("Required collision mesh is not a triangle list".into());
    }
    let xyz = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(v)) => v,
        _ => return Err("Required collision mesh has no Float32x3 positions".into()),
    };
    let labels = match mesh.attribute(ATTRIBUTE_SURFACE) {
        Some(VertexAttributeValues::Float32(v)) => v,
        _ => return Err("Required collision mesh has no Float32 _SURFACE attribute".into()),
    };
    if xyz.len() != labels.len() {
        return Err("Required collision mesh contains invalid _SURFACE IDs or vertex count".into());
    }
    let count = match mesh.indices() {
        Some(buffer) => buffer.len(),
        None => {
            u32::try_from(xyz.len()).map_err(|_| "Collision vertex count exceeds u32")? as usize
        }
    };
    if count == 0 || count % 3 != 0 {
        return Err("Required collision mesh contains no complete triangles".into());
    }
    let mut parts = BTreeMap::<usize, Partition>::new();
    let mut input = mesh.indices().map(|b| b.iter());
    for start in (0..count).step_by(3) {
        let mut face = [start, start + 1, start + 2];
        if let Some(it) = &mut input {
            for i in &mut face {
                *i = it.next().unwrap()
            }
        }
        let [a, b, c] = face.map(|i| labels.get(i));
        let (Some(&id), Some(&second), Some(&third)) = (a, b, c) else {
            return Err("Collision triangle references a missing vertex".into());
        };
        if second != id || third != id {
            return Err("Collision triangle has inconsistent source _SURFACE IDs".into());
        }
        let part = parts.entry(id as usize).or_default();
        let mut local = [0; 3];
        for k in 0..3 {
            let i = face[k];
            local[k] = match part.indices.entry(i) {
                std::collections::hash_map::Entry::Occupied(slot) => *slot.get(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    part.points.push(xyz[i].into());
                    *slot.insert((part.points.len() - 1) as u32)
                }
            }
        }
        part.faces.push(local)
    }
    Ok(parts
        .into_iter()
        .map(|(id, p)| (id, Collider::trimesh(p.points, p.faces)))
        .collect())
}

const SURFACES: [&str; 33] = [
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

fn bits(value: &serde_json::Value) -> Option<u32> {
    match value.as_str() {
        Some(hex) => u32::from_str_radix(hex.trim_start_matches("0x"), 16).ok(),
        None => value.as_u64()?.try_into().ok(),
    }
}

fn collision_ready(
    ready: On<WorldInstanceReady>,
    maps: Query<(), With<MapRoot>>,
    tree: Query<&Children>,
    parents: Query<&ChildOf>,
    geometry: Query<&Mesh3d>,
    tags: Query<&bevy::gltf::GltfExtras>,
    store: Res<Assets<Mesh>>,
    mut cmd: Commands,
) {
    let root = ready.entity;
    if !maps.contains(root) {
        return;
    }
    let mut built = false;
    for node in tree.iter_descendants(root) {
        let Ok(handle) = geometry.get(node) else {
            continue;
        };
        let data = std::iter::once(node)
            .chain(parents.iter_ancestors(node))
            .take_while(|&e| e != root)
            .filter_map(|e| {
                let raw = &tags.get(e).ok()?.value;
                Some(
                    serde_json::from_str::<serde_json::Value>(raw)
                        .unwrap_or_else(|err| panic!("Invalid collision extras on {e:?}: {err}")),
                )
            })
            .find(|v| v.get("group").is_some())
            .unwrap_or_else(|| panic!("Collision mesh {node:?} has no exported group metadata"));
        if data.get("part").is_some() {
            continue;
        }
        let terrain = data["group"] == "soup";
        let content = bits(&data["contents"])
            .or(terrain.then_some(1))
            .unwrap_or_else(|| {
                panic!("Collision group {:?} has no source contents", data["group"])
            });
        let path = handle.0.path();
        let mesh = store.get(&handle.0).unwrap_or_else(|| {
            panic!("Collision mesh {path:?}: Required collision mesh asset is missing")
        });
        let pieces = world_surface_colliders(mesh)
            .unwrap_or_else(|err| panic!("Collision mesh {path:?}: {err}"));
        let flags = data.get("surface_flags").map_or(0, |v| {
            bits(v).unwrap_or_else(|| {
                panic!("Collision mesh {path:?} has invalid exported surface_flags")
            })
        });
        let mut validated = Vec::with_capacity(pieces.len());
        for (id, shape) in pieces {
            let code = match id {
                29 => 31,
                31 | 32 => id - 2,
                0..=28 => id,
                30 => panic!("Exported slush surface has no native T6 surface type"),
                _ => panic!("Invalid exported surface type"),
            };
            validated.push((
                SURFACES[id],
                shape,
                (flags & !0x03f00000) | ((code as u32) << 20),
            ));
        }
        cmd.entity(node).remove::<(
            WorldTerrain,
            WorldContents,
            WorldCollider,
            CollisionLayers,
            RigidBody,
            Collider,
        )>();
        for (name, shape, mask) in validated {
            let mut object = cmd.spawn((
                Name::new(format!("Collision surface {name}")),
                ChildOf(node),
                Visibility::Inherited,
                Transform::IDENTITY,
                shape,
                RigidBody::Static,
                WorldCollider,
                world_collision_layers(content),
                WorldContents(content),
                crate::movement::physics::SurfaceFlags(mask),
                crate::audio::SurfaceSound(name.into()),
            ));
            if terrain {
                object.insert(WorldTerrain);
            }
            built = true;
        }
    }
    assert!(
        built,
        "Required collision scene contains no usable collision meshes"
    );
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    base_name: String,
    light_grid: crate::rendering::light_grid::GridDefinition,
    #[serde(flatten)]
    props: models::StaticModelDefinition,
    #[serde(flatten)]
    atmosphere: fog::WorldFogDefinition,
    #[serde(flatten)]
    geometry: world::WorldDrawDefinition,
}
struct Loaded {
    game: GameDefinition,
    props: models::LoadedModels,
    sky: fog::WorldFogDefinition,
    level: world::LoadedWorld,
    light: model_lighting::ModelLightingSource,
}

impl Loaded {
    fn read(dir: PathBuf) -> Self {
        info!("Zombies asset root: {}", dir.display());
        let game = GameDefinition::load_from_root(&dir);
        let export: Export = crate::origins::read(&dir.join(&game.world_metadata));
        assert_eq!(
            export.base_name,
            game.map.zone(),
            "World and gameplay exports disagree at {}",
            dir.display()
        );
        export.atmosphere.validate();
        let grid = export.light_grid;
        let file = dir.join(&grid.coefficients_file);
        let bytes = std::fs::read(&file)
            .unwrap_or_else(|e| panic!("Read original model lighting {}: {e}", file.display()));
        assert_eq!(
            bytes.len(),
            54 * grid.coeff_count,
            "Original model-lighting coefficient count"
        );
        let light = model_lighting::ModelLightingSource {
            coefficients: std::sync::Arc::new(
                crate::rendering::lighting::LightingCoefficients::from_bytes(&bytes),
            ),
            grid: std::sync::Arc::new(grid.load(&dir)),
        };
        Self {
            game,
            light,
            sky: export.atmosphere,
            props: export.props.load(&dir, export.geometry.reflection_probes()),
            level: export.geometry.load(&dir),
        }
    }
}

#[derive(Resource)]
struct Pending(bevy::tasks::Task<Loaded>);
pub(crate) fn release_world(commands: &mut Commands) {
    use crate::{native_fx, rendering};
    commands.remove_resource::<rendering::reflection::ReflectionWorld>();
    commands.remove_resource::<fog::WorldFogDefinition>();
    commands.remove_resource::<model_lighting::ModelLightingSource>();
    commands.remove_resource::<world::WorldWaterLighting>();
    commands.remove_resource::<rendering::native_effect::NativeOutdoorMap>();
    commands.remove_resource::<Pending>();
    commands.remove_resource::<rendering::culling::VisibilityWorld>();
    commands.remove_resource::<native_fx::decal::World>();
    commands.remove_resource::<native_fx::lighting::Source>();
}
type SceneRoots = (
    Without<ChildOf>,
    Or<(
        With<MapRoot>,
        With<models::NativeModelsRoot>,
        With<world::NativeWorldRoot>,
    )>,
);
pub(crate) fn begin_load(
    mut cmd: Commands,
    opts: Res<LaunchOptions>,
    old: Query<Entity, SceneRoots>,
) {
    for id in &old {
        cmd.entity(id).despawn();
    }
    release_world(&mut cmd);
    let dir = opts.asset_root.clone();
    cmd.insert_resource(Pending(
        bevy::tasks::IoTaskPool::get().spawn(async move { Loaded::read(dir) }),
    ));
}

fn install(
    mut cmd: Commands,
    job: Option<ResMut<Pending>>,
    server: Res<AssetServer>,
    mut geo: ResMut<Assets<native::NativeWorldGeometry>>,
    mut surfaces: ResMut<Assets<native::NativeWorldMaterial>>,
    mut mats: ResMut<Assets<native_model::NativeModelMaterial>>,
    mut vertex: ResMut<Assets<native_model::ModelVertexLighting>>,
    mut water: ResMut<Assets<native_water::NativeWaterMaterial>>,
) {
    let Some(Loaded {
        game,
        props,
        level,
        sky,
        light,
    }) = job.and_then(|mut j| bevy::tasks::futures::check_ready(&mut j.0))
    else {
        return;
    };
    cmd.remove_resource::<Pending>();
    let sun = sky.initial_sun_light();
    cmd.insert_resource(sky);
    cmd.insert_resource(light);
    level.spawn(
        &mut cmd,
        &server,
        &mut geo,
        &mut surfaces,
        &mut water,
        &sun,
        &game,
    );
    use bevy::asset::RenderAssetUsages;
    let scene: Handle<WorldAsset> = server
        .load_builder()
        .with_settings(|cfg: &mut bevy::gltf::GltfLoaderSettings| {
            cfg.load_materials = RenderAssetUsages::empty();
            cfg.load_meshes = RenderAssetUsages::MAIN_WORLD;
            cfg.load_animations = false;
        })
        .load(game.collision_scene.clone());
    cmd.spawn((
        MapRoot,
        Visibility::Hidden,
        WorldAssetRoot(scene),
        Name::new(format!("{} map collision", game.map.title())),
    ));
    props.spawn(&mut cmd, &server, &mut geo, &mut mats, &mut vertex);
    cmd.insert_resource(game);
}

fn reveal(
    mut cmd: Commands,
    collision: Query<(&WorldAssetRoot, Option<&WorldInstance>), With<MapRoot>>,
    bodies: Query<(), With<WorldCollider>>,
    instances: Res<WorldInstanceSpawner>,
    server: Res<AssetServer>,
    worlds: Query<(Entity, &world::NativeWorldRoot)>,
    props: Query<(Entity, &models::NativeModelsRoot)>,
    mut state: ResMut<NextState<GameState>>,
) {
    if collision.is_empty() || bodies.is_empty() || worlds.is_empty() || props.is_empty() {
        return;
    }
    for (_, item) in &worlds {
        if !item.images_ready(&server) {
            return;
        }
    }
    for (_, item) in &props {
        if !item.images_ready(&server) {
            return;
        }
    }
    for (asset, instance) in &collision {
        let Some(id) = instance else { return };
        if !instances.instance_is_ready(**id) || !server.is_loaded_with_dependencies(asset.0.id()) {
            return;
        }
    }
    for entity in worlds.iter().map(|w| w.0).chain(props.iter().map(|p| p.0)) {
        cmd.entity(entity).insert(Visibility::Inherited);
    }
    state.set(GameState::StartingSession)
}

fn report(mut errors: MessageReader<bevy::asset::UntypedAssetLoadFailedEvent>) {
    if let Some(e) = errors.read().next() {
        panic!("Required asset {}: {}", e.path, e.error)
    }
}
pub struct GameAssetsPlugin;
impl Plugin for GameAssetsPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(collision_ready)
            .add_systems(OnEnter(GameState::Loading), begin_load)
            .add_systems(Update, report)
            .add_systems(
                Update,
                (install, reveal)
                    .chain()
                    .run_if(in_state(GameState::Loading)),
            );
    }
}
#[cfg(feature = "renzora")]
pub(crate) fn install_preview(app: &mut App) {
    let load = (
        begin_load.run_if(resource_added::<LaunchOptions>),
        install,
        reveal,
    )
        .chain();
    app.add_observer(collision_ready).add_systems(
        Update,
        load.run_if(resource_exists::<LaunchOptions>)
            .run_if(in_state(GameState::Loading)),
    );
}
