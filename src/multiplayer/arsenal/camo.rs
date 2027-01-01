use super::models::Library;
use crate::multiplayer::{
    AssetRoot,
    scene::{BaseGear, Gear, GearSurface, equipment_culling, mirrored_mesh, specialize_equipment},
};
use bevy::{
    asset::{AssetPath, RenderAssetUsages, embedded_asset},
    gltf::GltfMaterialName,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use bevy_pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
    MaterialPlugin, MeshMaterial3d, StandardMaterial,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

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

impl Binding {
    fn parameters(&self, effect: Effect) -> Vec4 {
        let [x, y, z, w] = self.uv;
        // Weapon detail scales about the UV center. For replacement
        // materials Z and W are the weapon gloss and camo normal weights.
        if effect == Effect::Paint {
            Vec4::new(x, y, z + (1. - x) * 0.5, w + (1. - y) * 0.5)
        } else {
            Vec4::from_array(self.uv)
        }
    }
}

#[derive(Deserialize)]
struct Finish {
    effect: Effect,
    material: Option<String>,
    textures: Vec<String>,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[repr(u32)]
enum Effect {
    Paint,
    Metal,
    Diamond,
    Glow,
    Ember,
    Toxic,
    #[serde(skip)]
    Replacement,
}

impl Finish {
    // The manifest groups simple replacement materials and pattern sets
    // under "paint". Only the latter use the weapon's existing alpha mask.
    fn effect(&self, option: &str) -> Effect {
        if self.effect == Effect::Paint
            && (self.material.is_some()
                || matches!(option, "carbon" | "bacon" | "toxic" | "mystic"))
        {
            Effect::Replacement
        } else {
            self.effect
        }
    }

    fn material_name(&self) -> Option<String> {
        if let Some(name) = &self.material {
            return Some(name.clone());
        }
        // Older manifests retained just the texture names.
        let stem = Path::new(&self.textures[0]).file_stem()?.to_str()?;
        let suffix = match stem {
            "diamond_noise" => "diamond",
            "~-gt6_camo_dayofdead_col" => "muertos",
            "~-gt6_camo_ghost_col" => "ghost",
            _ => stem.strip_prefix("~-gcamo_")?.strip_suffix("_col")?,
        };
        Some(format!("mc/mtl_weapon_camo_{suffix}"))
    }
}

pub(in crate::multiplayer) fn texture(
    server: &AssetServer,
    path: PathBuf,
    address: ImageAddressMode,
) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            // Native materials filter encoded color before squaring it.
            // Reveal, distortion, gloss and normal channels are data.
            settings.is_srgb = false;
            settings.asset_usage = RenderAssetUsages::RENDER_WORLD;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                anisotropy_clamp: 4,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(AssetPath::from(path).with_source("equipment"))
}

// glTF only carries the base color and normal. Read the native MP surface
// first, using shared records for older exports with the same base image.
#[derive(Deserialize)]
struct Surface {
    #[serde(default, rename = "techniqueSet")]
    technique: String,
    #[serde(default, rename = "cameraRegion")]
    region: String,
    #[serde(default, rename = "stateBits")]
    passes: Vec<SurfacePass>,
    #[serde(default, rename = "stateBitsEntry")]
    pass_indices: Vec<i32>,
    textures: Vec<Slot>,
    #[serde(default)]
    constants: Vec<Constant>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SurfacePass {
    #[serde(rename = "cullFace")]
    cull: String,
    src_blend_rgb: String,
    dst_blend_rgb: String,
    blend_op_rgb: String,
    alpha_test: String,
    depth_write: Option<bool>,
    polygon_offset: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Constant {
    name: Option<String>,
    name_hash: Option<u32>,
    literal: [f32; 4],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slot {
    name: Option<String>,
    name_hash: Option<u32>,
    image: String,
}

#[derive(Clone, Default)]
pub(in crate::multiplayer) struct Maps {
    color: Option<Handle<Image>>,
    pub(in crate::multiplayer) specular: Option<Handle<Image>>,
    pub(in crate::multiplayer) occlusion: Option<Handle<Image>>,
    pub(in crate::multiplayer) normal: Option<Handle<Image>>,
    pub(in crate::multiplayer) detail: Option<Handle<Image>>,
    pub(in crate::multiplayer) cull_back: bool,
    pub(in crate::multiplayer) pass: Option<GearSurface>,
    unattenuated_reflection: bool,
    controls: Vec3,
    emission: Option<f32>,
    constants: Vec<Constant>,
}

// Share successful lookups and misses between plain and painted materials.
// A gun may appear on several rigs with distinct glTF material handles.
#[derive(Default, Resource)]
pub(in crate::multiplayer) struct MapCache(HashMap<(String, String), Maps>);

fn weapon_surface(name: &str) -> bool {
    name.starts_with("mc/mtl_")
        && ["_wpn_", "_attach_", "_weapon_"]
            .iter()
            .any(|s| name.contains(s))
}

impl MapCache {
    pub(in crate::multiplayer) fn weapon(
        &mut self,
        server: &AssetServer,
        root: &Path,
        name: &str,
        base: &mut StandardMaterial,
    ) -> Maps {
        if !weapon_surface(name) {
            return Maps::default();
        }
        let mut maps = base
            .base_color_texture
            .as_ref()
            .and_then(Handle::path)
            .map(|path| Surface::companions(self, server, root, name, path.path()))
            .unwrap_or_default();
        // Keep glTF coverage and normals until the native pass is complete.
        if base.alpha_mode != AlphaMode::Opaque && maps.pass.is_none() {
            return Maps::default();
        }
        maps.apply(base);
        maps
    }
}

impl Maps {
    fn apply(&mut self, base: &mut StandardMaterial) {
        if let Some(pass) = self.pass {
            base.base_color = base.base_color.with_alpha(1.);
            base.alpha_mode = match pass {
                GearSurface::Masked => AlphaMode::Mask(128. / 255.),
                _ => AlphaMode::Blend,
            };
        }
        if let Some(color) = &self.color {
            // Sample the encoded image with the material's anisotropic
            // sampler. Both shaders square it only after filtering.
            base.base_color_texture = Some(color.clone());
        }
        // Even an MP-only installation carries the original slope map in
        // the glTF. Bypass Bevy's unit-vector decode for this texture.
        self.normal = self.normal.take().or(base.normal_map_texture.take());
    }

    pub(in crate::multiplayer) fn channels(&self) -> UVec4 {
        UVec4::new(
            u32::from(self.color.is_some()) | (u32::from(self.unattenuated_reflection) << 1),
            u32::from(self.normal.is_some()),
            u32::from(self.specular.is_some()),
            u32::from(self.occlusion.is_some()),
        )
    }

    pub(in crate::multiplayer) fn detail_and_emission(&self) -> Vec4 {
        self.controls.extend(
            self.emission
                .filter(|_| self.color.is_some())
                .unwrap_or(-1.),
        )
    }

    fn lighting(&self) -> Vec4 {
        let mut amounts = Vec4::ONE;
        for c in &self.constants {
            match c.name.as_deref() {
                Some("ReflectionAmount" | "Reflection_Amount") => amounts.x = c.literal[0],
                Some("SpecularAmount" | "Gloss_Amount") => amounts.y = c.literal[0],
                Some("Emissive_Amount_Off") => amounts.z = c.literal[0],
                Some("NormalHeight") => amounts.w = c.literal[0],
                _ => {}
            }
        }
        amounts
    }

    // Keep the three packed vectors in sync with Finish in camo.wesl. The
    // base multiplayer install may lack shared material metadata entirely.
    fn controls(&self, effect: Effect) -> [Vec4; 3] {
        let value = |name: &str, default: Vec4| {
            // The source stores these names as numeric material slot IDs.
            let hash = match name {
                "Heat_Direction" => Some(2542495778),
                "Ember_Direction" => Some(4131458919),
                "Heat_Intensity" => Some(209960776),
                "Ember_Intensity" => Some(523600589),
                _ => None,
            };
            self.constants
                .iter()
                .find(|c| {
                    c.name.as_deref() == Some(name) || (hash.is_some() && hash == c.name_hash)
                })
                .map_or(default, |c| Vec4::from_array(c.literal))
        };
        let scalar = |name, default| value(name, Vec4::splat(default)).x;
        match effect {
            // All three Toxic layers have stationary UVs and different
            // parallax depths. The rear layer has its own coverage in alpha.
            Effect::Toxic => [
                (
                    value("Layer1Scale", Vec4::ONE).xy(),
                    value("Layer2Scale", Vec4::ONE).xy(),
                )
                    .into(),
                (
                    value("Layer3Scale", Vec4::ONE).xy(),
                    scalar("Layer1Alpha", 1.),
                    scalar("Layer2Alpha", 1.),
                )
                    .into(),
                Vec4::new(
                    scalar("Layer1Depth", 0.),
                    scalar("Layer2Depth", 0.),
                    scalar("Layer3Depth", 0.),
                    0.,
                ),
            ],
            Effect::Glow => [
                Vec4::splat(scalar("Glow_Amount", 1.)),
                Vec4::ZERO,
                Vec4::ZERO,
            ],
            Effect::Ember => {
                let heat = value("Heat_Direction", Vec4::new(0.043, 0.071, 0., 0.));
                let ember = value("Ember_Direction", -heat);
                [
                    Vec4::new(
                        scalar("Heat_Scale", 1.),
                        scalar("Ember_Scale", 1.),
                        scalar("Seed_Value", 0.),
                        0.,
                    ),
                    Vec4::new(
                        scalar("Flicker_Min", 0.5),
                        scalar("Flicker_Max", 1.),
                        scalar("Heat_Intensity", 6.),
                        scalar("Ember_Intensity", 6.),
                    ),
                    Vec4::new(heat.x, heat.y, ember.x, ember.y),
                ]
            }
            Effect::Diamond => {
                let scale = value("SparkleScale", Vec4::ONE);
                [
                    Vec4::new(
                        scale.x,
                        scale.y,
                        scalar("SparklePower", 256.),
                        scalar("SparkleDensity", 1.),
                    ),
                    Vec4::new(
                        scalar("SparkleBrightness", 1.),
                        scalar("SparkleWash", 0.4),
                        scalar("SparkleSpecAmount", 0.01),
                        scalar("SparkleProbeAmount", 0.2),
                    ),
                    value("ColorBias", Vec4::splat(0.4)),
                ]
            }
            _ => [Vec4::ZERO; 3],
        }
    }
}

impl Surface {
    fn scalar(&self, name: &str, key: u32) -> Option<f32> {
        self.constants
            .iter()
            .find(|c| c.name.as_deref() == Some(name) || c.name_hash == Some(key))
            .map(|c| c.literal[0])
    }

    fn reflection_controls(&self) -> Option<Vec2> {
        Some(Vec2::new(
            self.scalar("Reflection_Amount", 211931156)?,
            self.scalar("Specular_Amount", 1307013020)?,
        ))
    }

    fn lens_controls(&self) -> Option<Vec3> {
        if self.technique != "mc_sw4_3d_optic_lens_4w47028j" || self.region != "litTrans" {
            return None;
        }
        Some(
            self.reflection_controls()?
                .extend(self.scalar("Specular_Decay_Threshold", 994574754)?),
        )
    }

    fn matches(&self, color: &str) -> bool {
        self.textures.iter().any(|slot| {
            (matches!(
                slot.name.as_deref(),
                Some("colorMap" | "Color_Map" | "SparkleMap" | "Layer1Map")
            ) || slot.name_hash == Some(3053961470))
                && slot.image == color
        })
    }

    fn maps(self, mut load: impl FnMut(&str) -> Option<Handle<Image>>) -> Maps {
        let unlit_alpha = match self.technique.as_str() {
            "mc_sw4_3d_viewmodel_unlit_8216051u" => 0.5,
            "mc_sw4_3d_viewmodel_unlit_alpha_85z6j5w5" => 1.,
            _ => 0.,
        };
        let unlit = self.technique == "mc_sw4_3d_viewmodel_unlit_j299w86e" || unlit_alpha > 0.;
        let lens = self.lens_controls();
        let glass = if self.technique == "mc_sw4_3d_viewmodel_transparent_z9z0z75f"
            && self.region == "litTrans"
        {
            self.reflection_controls()
        } else {
            None
        };
        let scripted = unlit || lens.is_some() || glass.is_some();
        let pass = |entry: usize| {
            self.pass_indices
                .get(entry)
                .and_then(|&i| self.passes.get(usize::try_from(i).ok()?))
        };
        // The tritium mark has an opaque texture, but the emissive pass
        // screens its RGB over the metal underneath (black adds nothing).
        let screen_glow = unlit
            && self.region == "emissiveTrans"
            && pass(3).is_some_and(|p| {
                p.src_blend_rgb == "invdestcolor"
                    && p.dst_blend_rgb == "one"
                    && p.blend_op_rgb == "add"
                    && p.depth_write == Some(false)
                    && p.polygon_offset == "offset1"
            });
        // The active lit pass is entry 4. Inactive passes can specify
        // backface culling even on a two-sided holographic sight.
        let additive = self.technique == "mc_unlit_add_ww82zw88"
            && pass(3).is_some_and(|p| {
                p.src_blend_rgb == "one"
                    && p.dst_blend_rgb == "one"
                    && p.blend_op_rgb == "add"
                    && p.depth_write == Some(false)
            });
        let world_glass = self.region == "litTrans"
            && self.technique.starts_with("mc_lit_sm_")
            && pass(4).is_some_and(|p| {
                p.src_blend_rgb == "one"
                    && p.dst_blend_rgb == "invsrcalpha"
                    && p.blend_op_rgb == "add"
                    && p.depth_write == Some(false)
            });
        let cutout = pass(4).is_some_and(|p| p.alpha_test == "ge128");
        let cull_back = if scripted || additive || world_glass {
            pass(if unlit || additive { 3 } else { 4 }).is_some_and(|p| p.cull == "back")
        } else {
            self.region == "litOpaque"
                && !self.passes.is_empty()
                && self.passes.iter().all(|pass| pass.cull == "back")
        };
        let mut maps = Maps {
            cull_back,
            emission: if unlit {
                self.scalar("Emissive_Amount", 2875883048)
            } else if additive {
                self.constants
                    .iter()
                    .find(|c| c.name.as_deref() == Some("scaleRGB"))
                    .map(|c| c.literal[0])
            } else {
                None
            },
            constants: self.constants,
            ..default()
        };
        for slot in self.textures {
            let target = match slot.name.as_deref() {
                Some("colorMap") if additive || self.technique.starts_with("mc_lit_sm_") => {
                    &mut maps.color
                }
                Some("Color_Map") if scripted => &mut maps.color,
                _ if scripted && slot.name_hash == Some(3053961470) => &mut maps.color,
                _ if lens.is_some() && slot.name_hash == Some(2940931118) => &mut maps.specular,
                // Lenses have a separate gloss image in place of surface detail.
                _ if lens.is_some() && slot.name_hash == Some(3548237271) => &mut maps.detail,
                Some("SpecularAndGloss" | "specularMap" | "Specular_Color_Map") => {
                    &mut maps.specular
                }
                Some("occlusionMap") => &mut maps.occlusion,
                Some("normalMap" | "Normal_Map" | "Camo_Detail_Map") => &mut maps.normal,
                Some("detailMap" | "Specular_Gloss_Map") => &mut maps.detail,
                _ if matches!(slot.name_hash, Some(2485960688 | 132570893)) => &mut maps.normal,
                _ => continue,
            };
            *target = load(&slot.image);
        }
        if maps.color.is_none() {
            return maps;
        }
        if let Some(controls) = lens
            .filter(|_| maps.detail.is_some())
            .or_else(|| glass.map(|v| v.extend(0.)))
            && maps.normal.is_some()
            && maps.specular.is_some()
        {
            maps.pass = Some(GearSurface::Lens);
            maps.controls = controls;
        } else if maps.emission.is_some() {
            maps.controls.x = unlit_alpha;
            maps.pass = if additive {
                Some(GearSurface::AdditiveGlow)
            } else if screen_glow {
                Some(GearSurface::ScreenGlow)
            } else if unlit_alpha > 0. {
                Some(GearSurface::Glass)
            } else {
                None
            };
        } else {
            if world_glass {
                maps.pass = Some(GearSurface::WorldGlass);
                maps.unattenuated_reflection = self.technique
                    == crate::rendering::material::MaterialDefinition::UNATTENUATED_GLASS;
            }
            if cutout {
                maps.pass = Some(GearSurface::Masked);
            }
            if maps.detail.is_some()
                && let Some(c) = maps
                    .constants
                    .iter()
                    .find(|c| c.name.as_deref() == Some("detailScale"))
            {
                maps.controls = Vec4::from_array(c.literal).truncate();
            }
        }
        maps
    }

    fn companions(
        cache: &mut MapCache,
        server: &AssetServer,
        root: &Path,
        material: &str,
        color: &Path,
    ) -> Maps {
        let Some(stem) = color.file_stem().and_then(|s| s.to_str()) else {
            return Maps::default();
        };
        cache
            .0
            .entry((material.to_owned(), stem.to_owned()))
            .or_insert_with(|| {
                let relative = format!("materials/{material}.json");
                for directory in [
                    "multiplayer/arsenal",
                    "",
                    "levels/tranzit",
                    "levels/dierise",
                    "levels/buried",
                ] {
                    let extension = if directory == "multiplayer/arsenal" {
                        "dds"
                    } else {
                        "ktx2"
                    };
                    let directory = Path::new(directory);
                    let Ok(bytes) = std::fs::read(root.join(directory).join(&relative)) else {
                        continue;
                    };
                    let Ok(surface) = serde_json::from_slice::<Surface>(&bytes) else {
                        continue;
                    };
                    if !surface.matches(stem) {
                        continue;
                    }
                    return surface.maps(|image| {
                        let path = directory
                            .join(format!("images/{}.{extension}", image.replace('*', "_")));
                        root.join(&path)
                            .is_file()
                            .then(|| texture(server, path, ImageAddressMode::Repeat))
                    });
                }
                Maps::default()
            })
            .clone()
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Camouflage {
    #[uniform(100)]
    parameters: Vec4,
    #[uniform(100)]
    channels: UVec4,
    #[uniform(100)]
    shape: Vec4,
    #[uniform(100)]
    intensity: Vec4,
    #[uniform(100)]
    movement_or_tint: Vec4,
    #[uniform(100)]
    detail_scale: Vec4,
    #[uniform(100)]
    lighting: Vec4,
    #[texture(101)]
    #[sampler(102)]
    pattern: Handle<Image>,
    #[texture(103)]
    secondary: Option<Handle<Image>>,
    #[texture(104)]
    reveal: Option<Handle<Image>>,
    #[texture(105)]
    distortion: Option<Handle<Image>>,
    #[texture(106)]
    weapon_specular: Option<Handle<Image>>,
    #[texture(107)]
    weapon_occlusion: Option<Handle<Image>>,
    #[texture(108)]
    finish_specular: Option<Handle<Image>>,
    #[texture(109)]
    finish_normal: Option<Handle<Image>>,
    #[storage(110, read_only, buffer)]
    lights: bevy::render::render_resource::Buffer,
    #[texture(111, dimension = "cube")]
    #[sampler(112)]
    reflection: Option<Handle<Image>>,
    #[texture(113)]
    weapon_normal: Option<Handle<Image>>,
    #[texture(114)]
    weapon_detail: Option<Handle<Image>>,
}

impl MaterialExtension for Camouflage {
    fn vertex_shader() -> ShaderRef {
        crate::multiplayer::scene::equipment_vertex_shader()
    }

    fn alpha_mode() -> Option<AlphaMode> {
        Some(AlphaMode::Blend)
    }

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        specialize_equipment(descriptor);
        Ok(())
    }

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

#[cfg(feature = "dev-tools")]
pub(super) fn applied(world: &World, mesh: Entity) -> bool {
    world.get::<MeshMaterial3d<Coating>>(mesh).is_some()
}

/// Count the textures actually assigned to weapon meshes, excluding sleeves,
/// gloves and player emblems. No disk lookups or per-frame rendering work.
#[cfg(feature = "dev-tools")]
#[derive(Default, serde::Serialize)]
pub(super) struct ChannelCounts {
    meshes: usize,
    color: usize,
    encoded_color: usize,
    slopes: usize,
    specular_gloss: usize,
    occlusion: usize,
    detail: usize,
    unlit: usize,
    lenses: usize,
    finish_layers: usize,
    finish_specular: usize,
    finish_normal: usize,
    pending: usize,
}

#[cfg(feature = "dev-tools")]
impl ChannelCounts {
    pub(super) fn observe(&mut self, world: &World, mesh: Entity) {
        if !world
            .get::<GltfMaterialName>(mesh)
            .is_some_and(|name| weapon_surface(&name.0))
        {
            return;
        }
        self.meshes += 1;
        let server = world.resource::<AssetServer>();
        let mut count = |image: Option<&Handle<Image>>| {
            let Some(image) = image else { return 0 };
            if !server.is_loaded(image.id()) {
                self.pending += 1;
                return 0;
            }
            1
        };
        if let Some(handle) = world.get::<MeshMaterial3d<Coating>>(mesh)
            && let Some(material) = world.resource::<Assets<Coating>>().get(&handle.0)
        {
            let ext = &material.extension;
            let color = count(material.base.base_color_texture.as_ref());
            self.color += color;
            self.encoded_color += color * usize::from(ext.channels.w & 4 != 0);
            self.slopes += count(ext.weapon_normal.as_ref());
            self.specular_gloss += count(ext.weapon_specular.as_ref());
            self.occlusion += count(ext.weapon_occlusion.as_ref());
            self.detail += count(ext.weapon_detail.as_ref());
            self.finish_layers += count(Some(&ext.pattern))
                + count(ext.secondary.as_ref())
                + count(ext.reveal.as_ref())
                + count(ext.distortion.as_ref());
            self.finish_specular += count(ext.finish_specular.as_ref());
            self.finish_normal += count(ext.finish_normal.as_ref());
        } else if let Some(handle) = world.get::<MeshMaterial3d<Gear>>(mesh)
            && let Some(material) = world.resource::<Assets<Gear>>().get(&handle.0)
        {
            let ext = &material.extension;
            let color = count(material.base.base_color_texture.as_ref());
            self.color += color;
            self.encoded_color += color * usize::from(ext.channels.x != 0);
            self.slopes += count(ext.weapon_normal.as_ref());
            self.specular_gloss += count(ext.weapon_specular.as_ref());
            self.occlusion += count(ext.weapon_occlusion.as_ref());
            if ext.surface == GearSurface::Lens {
                self.lenses += count(ext.weapon_detail.as_ref());
            } else {
                self.detail += count(ext.weapon_detail.as_ref());
            }
            self.unlit += color * usize::from(ext.detail_and_emission.w >= 0.);
        } else {
            self.pending += 1;
        }
    }
}

type MaterialCache = HashMap<(AssetId<StandardMaterial>, String, bool), Handle<Coating>>;

pub(super) fn install(app: &mut App) {
    embedded_asset!(app, "camo.wesl");
    app.init_resource::<MapCache>()
        .add_plugins(MaterialPlugin::<Coating>::default())
        .add_systems(Update, customize.run_if(resource_exists::<Library>));
}

fn customize(
    mut commands: Commands,
    lighting: Res<crate::multiplayer::gear_light::Lighting>,
    pending: Query<(
        Entity,
        &Apply,
        Option<&GltfMaterialName>,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&BaseGear>,
    )>,
    library: Res<Library>,
    root: Res<AssetRoot>,
    server: Res<AssetServer>,
    base: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<Coating>>,
    mut cache: Local<MaterialCache>,
    mut maps: ResMut<MapCache>,
    transforms: bevy::transform::helper::TransformHelper,
) {
    if lighting.is_changed() {
        for (_, material) in materials.iter_mut() {
            material
                .extension
                .reflection
                .clone_from(&lighting.reflection);
        }
    }
    for (child, camo, name, standard, gear) in &pending {
        let Some((name, binding)) = name
            .and_then(|name| Some((&name.0, library.camos.bindings.get(&name.0)?.get(&camo.0)?)))
        else {
            commands.entity(child).remove::<Apply>();
            continue;
        };
        let Some(source) = standard.map(|s| &s.0).or_else(|| gear.map(|g| &g.0)) else {
            continue;
        };
        let Some(material) = base.get(source) else {
            continue;
        };
        let mirrored = material.cull_mode.is_none() && mirrored_mesh(&transforms, child);
        let coated = cache
            .entry((source.id(), camo.0.clone(), mirrored))
            .or_insert_with(|| {
                let finish = &library.camos.finishes[binding.finish];
                let effect = finish.effect(&camo.0);
                let mut base = material.clone();
                let weapon = maps.weapon(&server, &root.0, name, &mut base);
                let coating = finish
                    .material_name()
                    .map(|name| {
                        Surface::companions(
                            &mut maps,
                            &server,
                            &root.0,
                            &name,
                            Path::new(&finish.textures[0]),
                        )
                    })
                    .unwrap_or_default();
                equipment_culling(
                    &mut base,
                    name,
                    weapon.cull_back || coating.cull_back,
                    mirrored,
                );
                let image = |file: &String| {
                    texture(
                        &server,
                        Path::new("multiplayer/arsenal").join(file),
                        ImageAddressMode::Repeat,
                    )
                };
                let [shape, intensity, movement_or_tint] = coating.controls(effect);
                let extension = Camouflage {
                    lights: lighting.buffer.clone(),
                    reflection: lighting.reflection.clone(),
                    parameters: binding.parameters(effect),
                    shape,
                    intensity,
                    movement_or_tint,
                    detail_scale: weapon.detail_and_emission(),
                    lighting: coating.lighting(),
                    channels: UVec4::new(
                        effect as u32,
                        u32::from(weapon.specular.is_some()),
                        u32::from(weapon.occlusion.is_some()),
                        u32::from(coating.specular.is_some())
                            | (u32::from(coating.normal.is_some()) << 1)
                            | (u32::from(weapon.color.is_some()) << 2)
                            | (u32::from(weapon.normal.is_some()) << 3),
                    ),
                    pattern: image(&finish.textures[0]),
                    secondary: finish.textures.get(1).map(image),
                    reveal: finish.textures.get(2).map(image),
                    distortion: finish.textures.get(3).map(image),
                    weapon_specular: weapon.specular,
                    weapon_occlusion: weapon.occlusion,
                    weapon_normal: weapon.normal,
                    weapon_detail: weapon.detail,
                    finish_specular: coating.specular,
                    finish_normal: coating.normal,
                };
                materials.add(ExtendedMaterial { base, extension })
            });
        commands
            .entity(child)
            .remove::<(
                Apply,
                BaseGear,
                MeshMaterial3d<StandardMaterial>,
                MeshMaterial3d<Gear>,
            )>()
            .insert(MeshMaterial3d(coated.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shield_glass_keeps_the_full_reflection_through_transparency() {
        for (technique, color_flags) in [
            ("mc_lit_sm_b0c0n0s0_21fz2e61", 3), // shield
            ("mc_lit_sm_b0c0n0s0_91j5z9q9", 1), // EMP grenade
        ] {
            let surface: Surface = serde_json::from_value(serde_json::json!({
                "techniqueSet": technique, "cameraRegion": "litTrans",
                "stateBitsEntry": [-1,-1,-1,-1,0],
                "stateBits": [{"srcBlendRgb":"one","dstBlendRgb":"invsrcalpha",
                    "blendOpRgb":"add","depthWrite":false,"alphaTest":"gt0"}],
                "textures": [{"name":"colorMap","image":"glass"},
                    {"name":"specularMap","image":"reflection"}]
            }))
            .unwrap();
            let maps = surface.maps(|_| Some(Handle::default()));
            assert_eq!(maps.pass, Some(GearSurface::WorldGlass));
            assert_eq!(maps.channels(), UVec4::new(color_flags, 0, 1, 0));
        }
    }

    #[test]
    fn multiplayer_glass_uses_named_controls_and_packed_gloss() {
        let surface: Surface = serde_json::from_value(serde_json::json!({
            "techniqueSet":"mc_sw4_3d_viewmodel_transparent_z9z0z75f",
            "cameraRegion":"litTrans",
            "textures":[{"name":"Color_Map","image":"glass"},
                {"name":"Normal_Map","image":"slope"},
                {"name":"SpecularAndGloss","image":"spec"}],
            "constants":[{"name":"Reflection_Amount","literal":[0.2,0,0,1]},
                {"name":"Specular_Amount","literal":[1,0,0,1]}]
        }))
        .unwrap();
        assert!(surface.matches("glass"));
        let mut maps = surface.maps(|_| Some(Handle::default()));
        assert_eq!(maps.channels(), UVec4::new(1, 1, 1, 0));
        assert_eq!(maps.pass, Some(GearSurface::Lens));
        assert_eq!(maps.detail_and_emission(), Vec4::new(0.2, 1., 0., -1.));
        let mut base = StandardMaterial {
            alpha_mode: AlphaMode::Mask(0.45),
            ..default()
        };
        maps.apply(&mut base);
        assert_eq!(base.alpha_mode, AlphaMode::Blend);
    }

    #[test]
    fn three_layer_finish_preserves_independent_scales_depths_and_light() {
        let surface: Surface = serde_json::from_value(serde_json::json!({
            "textures":[{"name":"Layer1Map","image":"front"}],
            "constants":[{"name":"Layer2Scale","literal":[1.5,1.2,0,1]},
                {"name":"Layer3Scale","literal":[1.5,0.75,0,1]},
                {"name":"Layer1Depth","literal":[0.07,0,0,1]},
                {"name":"Layer2Depth","literal":[0.1,0,0,1]},
                {"name":"Layer3Depth","literal":[0.02,0,0,1]},
                {"name":"Layer1Alpha","literal":[1.1,0,0,1]},
                {"name":"Layer2Alpha","literal":[4,0,0,1]},
                {"name":"Reflection_Amount","literal":[0.5,0,0,1]},
                {"name":"Emissive_Amount_Off","literal":[3.5,0,0,1]},
                {"name":"NormalHeight","literal":[0.5,0,0,1]}]
        }))
        .unwrap();
        assert!(surface.matches("front"));
        let maps = surface.maps(|_| None);
        assert_eq!(maps.lighting(), Vec4::new(0.5, 1., 3.5, 0.5));
        assert_eq!(
            maps.controls(Effect::Toxic),
            [
                Vec4::new(1., 1., 1.5, 1.2),
                Vec4::new(1.5, 0.75, 1.1, 4.),
                Vec4::new(0.07, 0.1, 0.02, 0.),
            ]
        );
    }

    #[test]
    fn tritium_reads_active_emissive_state_and_requires_a_complete_glow() {
        let surface = |active| {
            serde_json::from_value::<Surface>(serde_json::json!({
                "techniqueSet":"mc_sw4_3d_viewmodel_unlit_j299w86e",
                "cameraRegion":"emissiveTrans",
                "stateBitsEntry":[-1,-1,-1,active],
                "stateBits":[{"cullFace":"none"},
                    {"cullFace":"back","srcBlendRgb":"invdestcolor","dstBlendRgb":"one",
                     "blendOpRgb":"add","depthWrite":false,"polygonOffset":"offset1"}],
                "textures":[{"nameHash":3053961470u32,"image":"tritium"}],
                "constants":[{"nameHash":2875883048u32,"literal":[1,0,0,1]}]
            }))
            .unwrap()
        };
        let load = |_: &str| Some(Handle::default());
        let glow = surface(1).maps(load);
        assert_eq!(glow.pass, Some(GearSurface::ScreenGlow));
        assert!(glow.cull_back);
        assert_eq!(glow.detail_and_emission().w, 1.);
        assert_eq!(surface(0).maps(load).pass, None);
        assert_eq!(surface(1).maps(|_| None).pass, None);
        let mut solid = surface(1);
        solid.passes[1].depth_write = Some(true);
        assert_eq!(solid.maps(load).pass, None);
        let mut missing = surface(1);
        missing.constants.clear();
        assert_eq!(missing.maps(load).pass, None);
    }

    #[test]
    fn optical_glass_needs_complete_slots_and_uses_the_active_lit_pass() {
        let surface = |lit: i32| {
            serde_json::from_value::<Surface>(serde_json::json!({
                "techniqueSet":"mc_sw4_3d_optic_lens_4w47028j",
                "cameraRegion":"litTrans",
                "stateBitsEntry":[-1,-1,0,-1,lit],
                "stateBits":[{"cullFace":"none"},{"cullFace":"back"}],
                "textures":[
                    {"nameHash":3053961470u32,"image":"glass"},
                    {"nameHash":2485960688u32,"image":"slopes"},
                    {"nameHash":2940931118u32,"image":"specular"},
                    {"nameHash":3548237271u32,"image":"gloss"}
                ],
                "constants":[
                    {"nameHash":211931156,"literal":[3,0,0,1]},
                    {"nameHash":994574754,"literal":[0.2,0,0,1]},
                    {"nameHash":1307013020,"literal":[0.5,0,0,1]}
                ]
            }))
            .unwrap()
        };
        for lit in [0, 1] {
            let mut maps = surface(lit).maps(|_| Some(Handle::default()));
            assert_eq!(maps.cull_back, lit == 1);
            assert_eq!(maps.pass, Some(GearSurface::Lens));
            let mut base = StandardMaterial {
                alpha_mode: AlphaMode::Blend,
                base_color: Color::srgba(1., 1., 1., 0.2),
                ..default()
            };
            maps.apply(&mut base);
            assert_eq!(base.base_color.alpha(), 1.);
            assert_eq!(base.alpha_mode, AlphaMode::Blend);
            assert_eq!(maps.detail_and_emission(), Vec4::new(3., 0.5, 0.2, -1.));
        }
        for missing in ["glass", "slopes", "specular", "gloss"] {
            let maps = surface(1).maps(|slot| (slot != missing).then(Handle::default));
            assert_eq!(maps.pass, None);
        }
        let mut sniper = surface(1);
        sniper.technique = "mc_sw4_3d_viewmodel_transparent_z9z0z75f".into();
        assert!(sniper.lens_controls().is_none());
    }

    #[test]
    fn pattern_scale_preserves_center_and_only_paint_uses_an_offset() {
        let binding = Binding {
            finish: 0,
            uv: [3.06, 1.5, 0.25, 0.75],
        };
        let p = binding.parameters(Effect::Paint);
        let center = p.xy() * 0.5 + p.zw();
        assert!(center.abs_diff_eq(Vec2::new(0.75, 1.25), 1e-6));
        for effect in [
            Effect::Metal,
            Effect::Diamond,
            Effect::Glow,
            Effect::Ember,
            Effect::Toxic,
            Effect::Replacement,
        ] {
            assert_eq!(binding.parameters(effect).to_array(), binding.uv);
        }
    }

    #[test]
    fn replacement_materials_with_plain_color_maps_bypass_weapon_paint_mask() {
        let finish = Finish {
            effect: Effect::Paint,
            material: None,
            textures: vec![],
        };
        for option in ["carbon", "bacon", "mystic", "toxic"] {
            assert_eq!(finish.effect(option), Effect::Replacement);
        }
        assert_eq!(finish.effect("tiger_blue"), Effect::Paint);
        let animated = Finish {
            effect: Effect::Toxic,
            material: None,
            textures: vec![],
        };
        assert_eq!(animated.effect("toxic"), Effect::Toxic);
    }

    #[test]
    fn companion_maps_require_the_matching_color_or_sparkle_slot() {
        let surface: Surface = serde_json::from_str(
            r#"{"textures":[
            {"nameHash":132570893, "image":"normal"},
            {"name":"SpecularAndGloss","image":"specular"},
            {"name":"colorMap","image":"gold"},
            {"name":"SparkleMap","image":"facets"}
        ]}"#,
        )
        .unwrap();
        assert!(surface.matches("gold"));
        assert!(surface.matches("facets"));
        assert!(!surface.matches("normal"));
        assert!(!surface.matches("specular"));
        assert!(!surface.matches("gold_alt"));
    }

    #[test]
    fn backface_culling_requires_unanimous_opaque_pass_metadata() {
        for (region, passes, expected) in [
            ("litOpaque", vec!["back", "back"], true),
            ("litOpaque", vec!["back", "none"], false),
            ("litOpaque", vec!["front"], false),
            ("litOpaque", vec![], false),
            ("litTrans", vec!["back"], false),
        ] {
            let surface: Surface = serde_json::from_value(serde_json::json!({
                "cameraRegion": region,
                "stateBits": passes.iter().map(|cull| serde_json::json!({"cullFace": cull})).collect::<Vec<_>>(),
                "textures": []
            }))
            .unwrap();
            assert_eq!(surface.maps(|_| None).cull_back, expected);
        }
    }

    #[test]
    fn plain_weapon_uses_separate_native_color_slope_gloss_and_occlusion_maps() {
        let surface: Surface = serde_json::from_str(
            r#"{"techniqueSet":"mc_lit_sm_r0c0d0n0s0o0_9561jwz8","textures":[
                {"name":"colorMap","image":"albedo"},
                {"name":"normalMap","image":"slopes"},
                {"name":"specularMap","image":"gloss"},
                {"name":"occlusionMap","image":"ao"},
                {"name":"detailMap","image":"detail"},
                {"name":"colorDetailMap","image":"camo_off_pattern"}
            ],"constants":[{"name":"detailScale","literal":[12,12,1,0]}]}"#,
        )
        .unwrap();
        let mut images = Assets::<Image>::default();
        let slots: HashMap<_, _> = ["albedo", "slopes", "gloss", "ao", "detail"]
            .map(|name| (name, images.add(Image::default())))
            .into_iter()
            .collect();
        let mut maps = surface.maps(|name| Some(slots[name].clone()));
        let mut base = StandardMaterial {
            normal_map_texture: Some(images.add(Image::default())),
            ..default()
        };
        maps.apply(&mut base);
        assert_eq!(maps.channels(), UVec4::ONE);
        assert_eq!(maps.detail_and_emission(), Vec4::new(12., 12., 1., -1.));
        assert_eq!(base.base_color_texture.as_ref(), slots.get("albedo"));
        assert!(base.normal_map_texture.is_none());
        assert_eq!(maps.normal.as_ref(), slots.get("slopes"));
        assert_eq!(maps.specular.as_ref(), slots.get("gloss"));
        assert_eq!(maps.occlusion.as_ref(), slots.get("ao"));
        assert_eq!(maps.detail.as_ref(), slots.get("detail"));
    }

    #[test]
    fn missing_companions_keep_the_gltf_color_and_original_slope_bytes() {
        let mut images = Assets::<Image>::default();
        let color = images.add(Image::default());
        let slope = images.add(Image::default());
        let mut base = StandardMaterial {
            base_color_texture: Some(color.clone()),
            normal_map_texture: Some(slope.clone()),
            metallic: 0.25,
            perceptual_roughness: 0.54,
            ..default()
        };
        let mut maps = Maps::default();
        maps.apply(&mut base);
        assert_eq!(maps.channels(), UVec4::new(0, 1, 0, 0));
        assert_eq!(base.base_color_texture, Some(color));
        assert_eq!(maps.normal, Some(slope));
        assert!(base.normal_map_texture.is_none());
        assert_eq!((base.metallic, base.perceptual_roughness), (0.25, 0.54));
    }

    #[test]
    fn only_a_matched_opaque_unlit_sight_uses_its_emission_scale() {
        let surface: Surface = serde_json::from_str(
            r#"{"techniqueSet":"mc_sw4_3d_viewmodel_unlit_j299w86e",
                "textures":[{"nameHash":3053961470,"image":"red_dot"},
                    {"name":"radiantDiffuseMap","image":"placeholder"}],
                "constants":[{"nameHash":2875883048,"literal":[1.5,0,0,1]}]}"#,
        )
        .unwrap();
        assert!(surface.matches("red_dot"));
        assert!(!surface.matches("placeholder"));
        let mut maps = surface.maps(|_| Some(Handle::default()));
        assert_eq!(maps.detail_and_emission().w, 1.5);
        maps.color = None;
        assert_eq!(maps.detail_and_emission().w, -1.);
    }

    #[test]
    fn finish_reflection_and_sun_highlight_have_independent_controls() {
        let surface: Surface = serde_json::from_str(
            r#"{"textures":[],"constants":[
                {"name":"ReflectionAmount","literal":[0.5,0,0,1]},
                {"name":"SpecularAmount","literal":[2,0,0,1]}]}"#,
        )
        .unwrap();
        let maps = surface.maps(|_| None);
        assert_eq!(maps.lighting(), Vec4::new(0.5, 2., 1., 1.));
        assert_eq!(Maps::default().lighting(), Vec4::ONE);
    }

    #[test]
    fn ember_controls_keep_each_layers_direction_and_intensity_separate() {
        let constants: Vec<Constant> = serde_json::from_str(
            r#"[
                {"name":"Heat_Scale","literal":[3,0,0,1]},
                {"name":"Ember_Scale","literal":[1,0,0,1]},
                {"name":"Seed_Value","literal":[2,0,0,1]},
                {"name":"Flicker_Min","literal":[0.25,0,0,1]},
                {"name":"Flicker_Max","literal":[0.5,0,0,1]},
                {"nameHash":2542495778,"literal":[0.2,-0.1,0,1]},
                {"nameHash":4131458919,"literal":[-0.1,0.1,0,1]},
                {"nameHash":209960776,"literal":[9,0,0,1]},
                {"nameHash":523600589,"literal":[7,0,0,1]}
            ]"#,
        )
        .unwrap();
        let maps = Maps {
            constants,
            ..default()
        };
        assert_eq!(
            maps.controls(Effect::Ember),
            [
                Vec4::new(3., 1., 2., 0.),
                Vec4::new(0.25, 0.5, 9., 7.),
                Vec4::new(0.2, -0.1, -0.1, 0.1)
            ]
        );
        assert_eq!(maps.controls(Effect::Paint), [Vec4::ZERO; 3]);
    }

    #[test]
    fn shared_material_selection_keeps_the_diamond_trim_distinct() {
        let material = |file: &str| {
            Finish {
                effect: Effect::Metal,
                material: None,
                textures: vec![format!("images/{file}.dds")],
            }
            .material_name()
        };
        assert_eq!(
            material("diamond_noise").as_deref(),
            Some("mc/mtl_weapon_camo_diamond")
        );
        assert_eq!(
            material("~-gcamo_diamond_alt_col").as_deref(),
            Some("mc/mtl_weapon_camo_diamond_alt")
        );
        assert_eq!(
            material("~-gt6_camo_dayofdead_col").as_deref(),
            Some("mc/mtl_weapon_camo_muertos")
        );
        assert!(material("t6_camo_tiger_blue_pattern").is_none());
    }
}
