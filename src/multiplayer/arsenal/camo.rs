use super::models::Library;
use bevy::{
    asset::embedded_asset, camera::visibility::RenderLayers, gltf::GltfMaterialName, prelude::*,
    render::render_resource::AsBindGroup, shader::ShaderRef,
};
use bevy_light::DirectionalLight;
use bevy_pbr::{
    ExtendedMaterial, MaterialExtension, MaterialPlugin, MeshMaterial3d, StandardMaterial,
};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Component)]
pub(super) struct Apply(pub String);

#[derive(Deserialize)]
pub(super) struct Palette {
    bindings: BTreeMap<String, BTreeMap<String, Binding>>,
    finishes: Vec<Finish>,
}

#[derive(Deserialize)]
struct Binding {
    finish: usize,
    uv: [f32; 4],
}

#[derive(Deserialize)]
struct Finish {
    effect: Effect,
    textures: Vec<String>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Effect {
    Paint,
    Metal,
    Diamond,
    Glow,
    Ember,
    Toxic,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Camouflage {
    #[uniform(100)]
    scale_offset: Vec4,
    #[uniform(100)]
    response: Vec4,
    #[texture(101)]
    #[sampler(102)]
    pattern: Handle<Image>,
    #[texture(103)]
    secondary: Option<Handle<Image>>,
    #[texture(104)]
    reveal: Option<Handle<Image>>,
    #[texture(105)]
    distortion: Option<Handle<Image>>,
}

impl MaterialExtension for Camouflage {
    fn fragment_shader() -> ShaderRef {
        concat!(
            "embedded://",
            env!("CARGO_PKG_NAME"),
            "/multiplayer/arsenal/camo.wesl"
        )
        .into()
    }
}

type Coating = ExtendedMaterial<StandardMaterial, Camouflage>;
type MaterialCache = HashMap<(AssetId<StandardMaterial>, String), Handle<Coating>>;

pub(super) fn install(app: &mut App) {
    embedded_asset!(app, "camo.wesl");
    app.add_plugins(MaterialPlugin::<Coating>::default())
        .add_systems(Startup, kit_light)
        .add_systems(Update, customize.run_if(resource_exists::<Library>));
}

fn kit_light(mut commands: Commands) {
    for (direction, lux) in [
        (Vec3::new(0.55, -0.85, 0.36), 10_000.),
        (Vec3::new(-0.65, -0.2, -0.8), 3_200.),
    ] {
        commands.spawn((
            DirectionalLight {
                illuminance: lux,
                ..default()
            },
            RenderLayers::from_layers(&[0, 1]),
            Transform::default().looking_to(direction, Vec3::Y),
        ));
    }
}

fn customize(
    mut commands: Commands,
    pending: Query<(
        Entity,
        &Apply,
        Option<&GltfMaterialName>,
        Option<&MeshMaterial3d<StandardMaterial>>,
    )>,
    library: Res<Library>,
    server: Res<AssetServer>,
    base: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<Coating>>,
    mut cache: Local<MaterialCache>,
) {
    for (child, camo, name, source) in &pending {
        let Some(binding) = name
            .and_then(|name| library.camos.bindings.get(&name.0))
            .and_then(|bindings| bindings.get(&camo.0))
        else {
            commands.entity(child).remove::<Apply>();
            continue;
        };
        let Some(source) = source else { continue };
        let Some(material) = base.get(&source.0) else {
            continue;
        };
        let coated = cache
            .entry((source.0.id(), camo.0.clone()))
            .or_insert_with(|| {
                let finish = &library.camos.finishes[binding.finish];
                let texture =
                    |file: &String| server.load(format!("library://multiplayer/arsenal/{file}"));
                let mut base = material.clone();
                let (metallic, roughness) = match finish.effect {
                    Effect::Metal => (0.73, 0.31),
                    Effect::Diamond => (0.65, 0.16),
                    Effect::Paint => (0.13, 0.56),
                    _ => (0.29, 0.38),
                };
                base.metallic = metallic;
                base.perceptual_roughness = roughness;
                let extension = Camouflage {
                    scale_offset: Vec4::from_array(binding.uv),
                    response: Vec4::new(finish.effect as u32 as f32, 0., 0., 0.),
                    pattern: texture(&finish.textures[0]),
                    secondary: finish.textures.get(1).map(texture),
                    reveal: finish.textures.get(2).map(texture),
                    distortion: finish.textures.get(3).map(texture),
                };
                materials.add(ExtendedMaterial { base, extension })
            });
        commands
            .entity(child)
            .remove::<(Apply, MeshMaterial3d<StandardMaterial>)>()
            .insert(MeshMaterial3d(coated.clone()));
    }
}
