//! Secondary-hit colors indexed by TLAS custom index + BLAS geometry index.
//! Native images are render-only. Reduce their authored UNORM mips directly
//! on the GPU, retaining no CPU texture copies or camera-dependent history.
use super::super::{
    native::{NativeUnlitProgram, NativeWorldMaterial, PreparedNativeMaterial},
    native_model::{NativeModelMaterial, PreparedModelMaterial, SourceCharacterProgram},
    native_water::{NativeWaterMaterial, PreparedWaterMaterial},
};
use super::scene::{self, RayScene};
use bevy::{
    core_pipeline::schedule::camera_driver,
    platform::collections::HashMap,
    prelude::*,
    render::{
        RenderStartup,
        render_asset::RenderAssets,
        render_resource::{binding_types::*, *},
        renderer::{RenderContext, RenderDevice, RenderGraph, RenderQueue},
        texture::GpuImage,
    },
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(in crate::rendering) enum MaterialKey {
    World(AssetId<NativeWorldMaterial>, u8),
    Model(AssetId<NativeModelMaterial>, u8),
    Water(AssetId<NativeWaterMaterial>),
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(crate) struct HitTexture {
    color: AssetId<Image>,
    emission: Option<Emission>,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Emission {
    map: AssetId<Image>,
    scale_bits: u32,
    mask_alpha: bool,
}

impl Emission {
    fn new(map: AssetId<Image>, scale: f32, mask_alpha: bool) -> Self {
        Self {
            map,
            scale_bits: scale.to_bits(),
            mask_alpha,
        }
    }
}

impl HitTexture {
    pub(crate) fn world(source: &NativeWorldMaterial) -> Self {
        use NativeWorldMaterial::*;
        let color = source.images().next().expect("world base color").id();
        let emission = match source {
            Ember { ember_map, .. } => Some(Emission::new(ember_map.id(), 6.0, false)),
            Lava { .. } => Some(Emission::new(color, 1.0, false)),
            Unlit {
                program: NativeUnlitProgram::Add,
                scale_rgb,
                ..
            } => Some(Emission::new(
                color,
                scale_rgb.map_or(1.0, |s| s.x.sqrt()),
                false,
            )),
            _ => None,
        };
        Self { color, emission }
    }

    pub(crate) fn model(source: &NativeModelMaterial) -> Option<Self> {
        use NativeModelMaterial::*;
        // Character, Phong and scripted model shaders bind a normal map at
        // slot zero. Their color texture is not the first material image.
        let color = match source {
            SourceCharacter { base, .. }
            | PhongEmissive { base, .. }
            | Flicker { base, .. }
            | ClanTag { base, .. }
            | ClothReveal { base, .. }
            | Character { base, .. }
            | TransparentPhong { base, .. } => base.color_map.id(),
            Cornea { mask, .. } => mask.0.id(),
            Effect { textures, .. } => textures.first()?.0.id(),
            TileBlend { textures, .. } => textures[4].0.id(),
            Staff3Layer { textures, .. }
            | Crystal3Layer { textures, .. }
            | Camo3Layer { textures, .. } => textures.layer1_map.id(),
            _ => source.images().next()?.id(),
        };
        let emission = match source {
            PhongEmissive {
                glow_map,
                constants,
                ..
            } => Some(Emission::new(glow_map.id(), constants.controls.z, true)),
            Flicker {
                emissive_map,
                constants,
                ..
            } => Some(Emission::new(emissive_map.id(), constants.controls.x, true)),
            SourceCharacter {
                emission: Some((map, _)),
                program,
                constants,
                ..
            } => {
                let (scale, mask) = match program {
                    SourceCharacterProgram::ClothEmissive
                    | SourceCharacterProgram::SkinEmissive => (constants.source[0].w, true),
                    SourceCharacterProgram::RevealEmissive { .. } => (constants.source[0].x, false),
                    _ => (1.0, false),
                };
                Some(Emission::new(map.id(), scale, mask))
            }
            ZombieEyes(_) | Crystal3Layer { .. } => Some(Emission::new(color, 1.0, false)),
            _ => None,
        };
        Some(Self { color, emission })
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum TileKey {
    Color(AssetId<Image>),
    Emission(Emission),
}

#[derive(ShaderType)]
struct Upload {
    record: u32,
    emission_tile: u32,
    color_origin: UVec2,
    write_color: u32,
    write_emission: u32,
    mask_alpha: u32,
    scale: f32,
    cutoff: u32,
}

// Each live material slot holds one reference to its color and optional glow.
// Reuse released coordinates before growing the texture (at most 64 MiB).
#[derive(Default)]
struct Tiles {
    live: HashMap<TileKey, (u32, usize)>,
    free: Vec<u32>,
}

impl Tiles {
    fn reserve(&mut self, key: TileKey) -> Option<(u32, bool)> {
        if let Some((index, refs)) = self.live.get_mut(&key) {
            *refs += 1;
            return Some((*index, false));
        }
        let index = self.free.pop().unwrap_or(self.live.len() as u32);
        if index >= TILES_PER_ROW * TILES_PER_ROW {
            warn_once!("Ray material atlas is full");
            return None;
        }
        self.live.insert(key, (index, 1));
        Some((index, true))
    }

    fn release(&mut self, key: TileKey) {
        let (index, refs) = self.live.get_mut(&key).unwrap();
        *refs -= 1;
        if *refs == 0 {
            self.free.push(*index);
            self.live.remove(&key);
        }
    }
}

#[derive(Resource)]
struct Integrator {
    pipeline: ComputePipeline,
    layout: BindGroupLayout,
}

#[derive(Resource, Default)]
pub(in crate::rendering) struct HitMaterials {
    pub buffer: Option<Buffer>,
    pub atlas: Option<TextureView>,
    tiles: Tiles,
    slots: Vec<Option<(MaterialKey, Option<HitTexture>)>>,
    ready_rigid: Option<(u32, usize)>,
}

const TILE_SIZE: u32 = 64;
const TILES_PER_ROW: u32 = 64;
const RECORD_SIZE: u64 = size_of::<[Vec4; 2]>() as u64;

fn tile_origin(index: u32) -> UVec2 {
    UVec2::new(index % TILES_PER_ROW, index / TILES_PER_ROW) * TILE_SIZE
}

// Grow vertically, retaining all previous tile coordinates and contents.
fn ensure_atlas(
    atlas: &mut Option<TextureView>,
    tile_count: u32,
    device: &RenderDevice,
    ctx: &mut RenderContext,
) {
    let height = tile_count
        .max(1)
        .div_ceil(TILES_PER_ROW)
        .next_power_of_two()
        * TILE_SIZE;
    if atlas
        .as_ref()
        .is_some_and(|view| view.texture().height() >= height)
    {
        return;
    }
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("Origins secondary color + cutout atlas"),
        size: Extent3d {
            width: TILES_PER_ROW * TILE_SIZE,
            height,
            depth_or_array_layers: 1,
        },
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        mip_level_count: 1,
        sample_count: 1,
        usage: TextureUsages::STORAGE_BINDING
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC
            | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    if let Some(old) = atlas {
        let src = old.texture();
        ctx.command_encoder().copy_texture_to_texture(
            src.as_image_copy(),
            texture.as_image_copy(),
            src.size(),
        );
    }
    *atlas = Some(texture.create_view(&default()));
}

pub(super) fn install(render: &mut SubApp) {
    render
        .init_resource::<HitMaterials>()
        .add_systems(RenderStartup, init.run_if(super::enabled))
        .add_systems(
            RenderGraph,
            update
                .after(scene::build)
                .before(camera_driver)
                .run_if(super::enabled),
        );
}

fn init(device: Res<RenderDevice>, mut commands: Commands) {
    let label = "Origins secondary material integration";
    let layout = device.create_bind_group_layout(
        label,
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_2d(TextureSampleType::Float { filterable: false }),
                uniform_buffer::<Upload>(true),
                storage_buffer::<Vec<[Vec4; 2]>>(false),
                texture_storage_2d(TextureFormat::Rgba8Unorm, StorageTextureAccess::WriteOnly),
            ),
        ),
    );
    let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(include_str!("materials.wgsl").into()),
    });
    let pipeline = device.create_compute_pipeline(&RawComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&device.create_pipeline_layout(&PipelineLayoutDescriptor {
            bind_group_layouts: &[Some(layout.value())],
            ..default()
        })),
        module: &module,
        entry_point: Some("integrate"),
        compilation_options: default(),
        cache: None,
    });
    commands.insert_resource(Integrator { pipeline, layout });
}

fn update(
    scene: Res<RayScene>,
    mut table: ResMut<HitMaterials>,
    world: Res<RenderAssets<PreparedNativeMaterial>>,
    models: Res<RenderAssets<PreparedModelMaterial>>,
    water: Res<RenderAssets<PreparedWaterMaterial>>,
    images: Res<RenderAssets<GpuImage>>,
    integrator: Res<Integrator>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut uniforms: Local<DynamicUniformBuffer<Upload>>,
    mut dispatches: Local<Vec<(HitTexture, u32, bool)>>,
    mut ctx: RenderContext,
) {
    let table = &mut *table;
    let count = scene.materials.len();
    if count == 0 || scene.tlas.is_none() {
        table.buffer = None;
        table.atlas = None;
        table.tiles = default();
        table.slots.clear();
        table.ready_rigid = None;
        return;
    }
    let bytes = count as u64 * RECORD_SIZE;
    if table
        .buffer
        .as_ref()
        .is_none_or(|buffer| buffer.size() < bytes)
    {
        table.buffer = Some(
            device.create_buffer(&BufferDescriptor {
                label: Some("Origins ray-hit material colors"),
                size: bytes
                    .next_power_of_two()
                    .min(super::storage_limit(&device.limits()) & !31),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        );
        table.slots.clear();
        table.tiles = default();
        table.ready_rigid = None;
    }
    let buffer = table.buffer.as_ref().unwrap();

    uniforms.clear();
    dispatches.clear();
    // The rigid prefix is immutable until BLAS topology changes. Retry it
    // while any native material is waiting for uploads.
    let revision = (scene.rigid_revision, scene.rigid_material_count);
    let first = if table.ready_rigid == Some(revision) {
        scene.rigid_material_count
    } else {
        0
    };
    // Retire all replaced and despawned slots before assigning new tiles.
    for (index, slot) in table.slots.iter_mut().enumerate().skip(first) {
        if let Some((key, texture)) = *slot
            && scene.materials.get(index) != Some(&key)
        {
            if let Some(texture) = texture {
                table.tiles.release(TileKey::Color(texture.color));
                if let Some(glow) = texture.emission {
                    table.tiles.release(TileKey::Emission(glow));
                }
            }
            *slot = None;
            queue.write_buffer(
                buffer,
                index as u64 * RECORD_SIZE,
                &[0; RECORD_SIZE as usize],
            );
        }
    }
    table.slots.resize(count, None);
    table.ready_rigid = Some(revision);
    for (index, (&key, slot)) in scene
        .materials
        .iter()
        .zip(&mut table.slots)
        .enumerate()
        .skip(first)
    {
        if slot.is_some() {
            continue;
        }
        let (texture, cutoff) = match key {
            MaterialKey::World(id, cutoff) => (world.get(id).and_then(|m| m.hit_texture), cutoff),
            MaterialKey::Model(id, cutoff) => (models.get(id).and_then(|m| m.hit_texture), cutoff),
            MaterialKey::Water(id) => {
                if let Some(water) = water.get(id) {
                    let mut record = [0.0f32; 8];
                    record[..4].copy_from_slice(&water.hit_color.to_array());
                    let bytes = record.map(f32::to_le_bytes);
                    queue.write_buffer(buffer, index as u64 * RECORD_SIZE, bytes.as_flattened());
                    *slot = Some((key, None));
                    continue;
                }
                (None, 0)
            }
        };
        let Some(texture) = texture.filter(|t| {
            images.get(t.color).is_some() && t.emission.is_none_or(|e| images.get(e.map).is_some())
        }) else {
            if index < scene.rigid_material_count {
                table.ready_rigid = None;
            }
            continue;
        };
        let Some((tile, color)) = table.tiles.reserve(TileKey::Color(texture.color)) else {
            // Unassigned records are already zero from allocation or retirement.
            // Animated slots retry every frame without rescanning rigid materials.
            if index < scene.rigid_material_count {
                table.ready_rigid = None;
            }
            continue;
        };
        let emission = texture
            .emission
            .and_then(|e| table.tiles.reserve(TileKey::Emission(e)));
        let (emission_tile, glow) =
            emission.map_or((1, false), |(index, upload)| (index + 2, upload));
        let offset = uniforms.push(&Upload {
            record: index as u32,
            cutoff: u32::from(cutoff),
            emission_tile,
            color_origin: tile_origin(tile),
            write_color: color as u32,
            write_emission: glow as u32,
            mask_alpha: texture.emission.is_some_and(|e| e.mask_alpha) as u32,
            scale: texture
                .emission
                .map_or(0.0, |e| f32::from_bits(e.scale_bits)),
        });
        dispatches.push((texture, offset, color || glow));
        *slot = Some((
            key,
            Some(HitTexture {
                color: texture.color,
                emission: texture.emission.filter(|_| emission.is_some()),
            }),
        ));
    }
    ensure_atlas(
        &mut table.atlas,
        (table.tiles.live.len() + table.tiles.free.len()) as u32,
        &device,
        &mut ctx,
    );
    if dispatches.is_empty() {
        return;
    }
    uniforms.write_buffer(&device, &queue);
    let mut groups = HashMap::<HitTexture, BindGroup>::default();
    let mut pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("Origins ray-hit material updates"),
            ..default()
        });
    pass.set_pipeline(&integrator.pipeline);
    for &(texture, offset, upload) in dispatches.iter() {
        let group = groups.entry(texture).or_insert_with(|| {
            let color = &images.get(texture.color).unwrap().texture_view;
            let emission = texture
                .emission
                .map_or(color, |e| &images.get(e.map).unwrap().texture_view);
            device.create_bind_group(
                "Origins ray-hit material inputs",
                &integrator.layout,
                &BindGroupEntries::sequential((
                    color,
                    emission,
                    uniforms.binding().unwrap(),
                    buffer.as_entire_binding(),
                    table.atlas.as_ref().unwrap(),
                )),
            )
        });
        pass.set_bind_group(0, &*group, &[offset]);
        let groups = if upload { TILE_SIZE / 8 } else { 1 };
        pass.dispatch_workgroups(groups, groups, 1);
    }
}
