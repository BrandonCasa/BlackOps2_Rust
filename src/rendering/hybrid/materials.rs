use super::super::{
    native::{NativeUnlitProgram, NativeWorldMaterial, PreparedNativeMaterial},
    native_map::MapMaterial,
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
    fn map(material: &MapMaterial) -> Option<Self> {
        // Probe cubes and the resolved scene are not 2D material albedo.
        if material.layout.textures <= u8::from(material.layout.material_cube)
            || material.resolved_slot == Some(0)
        {
            return None;
        }
        Some(Self {
            color: material.textures.first()?.0.id(),
            emission: None,
        })
    }

    pub(crate) fn world(source: &NativeWorldMaterial) -> Option<Self> {
        use NativeWorldMaterial::*;
        if let Map(material) = source {
            return Self::map(material);
        }
        let color = source.images().next()?.id();
        let emission = match source {
            Ember { ember_map, .. } => Some(Emission::new(ember_map.0.id(), 6.0, false)),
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
        Some(Self { color, emission })
    }

    pub(crate) fn model(source: &NativeModelMaterial) -> Option<Self> {
        use NativeModelMaterial::*;
        // Character, Phong and scripted models bind normals at slot zero.
        let color = match source {
            Map(material) => return Self::map(material),
            SourceCharacter { base, .. }
            | PhongEmissive { base, .. }
            | Flicker { base, .. }
            | ClanTag { base, .. }
            | ClothReveal { base, .. }
            | Cloth { base, .. }
            | TransparentPhong { base, .. } => base.color_map.0.id(),
            Cornea { mask, .. } => mask.0.id(),
            Effect { textures, .. } => textures.first()?.0.id(),
            TileBlend { textures, .. } => textures[4].0.id(),
            Staff3Layer { textures, .. }
            | Crystal3Layer { textures, .. }
            | Camo3Layer { textures, .. } => textures.layers[0].0.id(),
            _ => source.images().next()?.id(),
        };
        let emission = match source {
            PhongEmissive {
                glow_map,
                constants,
                ..
            } => Some(Emission::new(glow_map.0.id(), constants.controls.z, true)),
            Flicker {
                emissive_map,
                constants,
                ..
            } => Some(Emission::new(
                emissive_map.0.id(),
                constants.controls.x,
                true,
            )),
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
            Crystal3Layer {
                textures,
                constants,
                ..
            } => Some(Emission::new(
                textures.layers[2].0.id(),
                constants.source[9].z,
                false,
            )),
            ZombieEyes(_) => Some(Emission::new(color, 1.0, false)),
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
    color_origin: UVec2,
    emission_tile: u32,
    write_color: u32,
    write_emission: u32,
    mask_alpha: u32,
    scale: f32,
}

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
    records: Vec<[[u8; 4]; 2]>,
    slots: Vec<Option<(MaterialKey, Option<HitTexture>)>>,
    ready_rigid: Option<u32>,
    ready_animated: Option<u64>,
}

const TILE_SIZE: u32 = 64;
const TILES_PER_ROW: u32 = 64;
pub(super) const RECORD_SIZE: u64 = size_of::<[u32; 2]>() as u64;
// The high half stores 0 (pending/untextured), 1 (color only), or glow index + 2.
// Keep both tile indices exact, including the last tile in a full atlas.
const _: () = assert!(TILES_PER_ROW * TILES_PER_ROW + 1 <= u16::MAX as u32);

fn tile_origin(index: u32) -> UVec2 {
    UVec2::new(index % TILES_PER_ROW, index / TILES_PER_ROW) * TILE_SIZE
}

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
        #[cfg(feature = "renzora")]
        texture_binding_view_dimension: None,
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

impl HitMaterials {
    // A ready material can deliberately have no planar texture. A missing
    // material or image stays pending until the render asset becomes ready.
    fn refresh(
        &mut self,
        scene: &RayScene,
        mut resolve: impl FnMut(MaterialKey) -> Option<(Option<HitTexture>, u8)>,
        mut upload: impl FnMut(HitTexture, Upload),
    ) -> Option<usize> {
        let count = scene.materials.len();
        // Keep polling incomplete material loads, including late texture arrivals.
        let first = if self.ready_rigid == Some(scene.rigid_revision) {
            if self.ready_animated == scene.animated_revision {
                return None;
            }
            scene.rigid_material_count
        } else {
            0
        };
        let mut changed = count > self.slots.len();
        for (index, slot) in self.slots.iter_mut().enumerate().skip(first) {
            if let Some((key, texture)) = *slot
                && scene.materials.get(index) != Some(&key)
            {
                if let Some(texture) = texture {
                    self.tiles.release(TileKey::Color(texture.color));
                    if let Some(glow) = texture.emission {
                        self.tiles.release(TileKey::Emission(glow));
                    }
                }
                *slot = None;
                self.records[index] = default();
                changed = true;
            }
        }
        self.records.resize(count, default());
        self.slots.resize(count, None);
        self.ready_rigid = Some(scene.rigid_revision);
        self.ready_animated = scene.animated_revision;
        let mut defer = |index| {
            if index < scene.rigid_material_count {
                self.ready_rigid = None;
            } else {
                self.ready_animated = None;
            }
        };
        for (index, (&key, slot)) in scene
            .materials
            .iter()
            .zip(&mut self.slots)
            .enumerate()
            .skip(first)
        {
            if slot.is_some() {
                continue;
            }
            let (texture, cutoff) = match resolve(key) {
                Some((None, _)) => {
                    let water = matches!(key, MaterialKey::Water(_));
                    self.records[index] = [0, u32::from(water)].map(u32::to_le_bytes);
                    changed = true;
                    *slot = Some((key, None));
                    continue;
                }
                Some((Some(texture), cutoff)) => (texture, cutoff),
                _ => {
                    defer(index);
                    continue;
                }
            };
            let Some((tile, color)) = self.tiles.reserve(TileKey::Color(texture.color)) else {
                defer(index);
                continue;
            };
            let emission = texture
                .emission
                .and_then(|e| self.tiles.reserve(TileKey::Emission(e)));
            let (emission_tile, glow) =
                emission.map_or((1, false), |(index, upload)| (index + 2, upload));
            self.records[index] = [
                tile | (emission_tile << 16),
                u32::from(cutoff)
                    | if emission_tile >= 2 {
                        super::emission::tag(key) << 8
                    } else {
                        0
                    },
            ]
            .map(u32::to_le_bytes);
            changed = true;
            if color || glow {
                upload(
                    texture,
                    Upload {
                        emission_tile,
                        color_origin: tile_origin(tile),
                        write_color: color as u32,
                        write_emission: glow as u32,
                        mask_alpha: texture.emission.is_some_and(|e| e.mask_alpha) as u32,
                        scale: texture
                            .emission
                            .map_or(0.0, |e| f32::from_bits(e.scale_bits)),
                    },
                );
            }
            *slot = Some((
                key,
                Some(HitTexture {
                    color: texture.color,
                    emission: texture.emission.filter(|_| emission.is_some()),
                }),
            ));
        }
        changed.then_some(first)
    }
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
    mut dispatches: Local<Vec<(HitTexture, u32)>>,
    mut ctx: RenderContext,
) {
    let table = &mut *table;
    let count = scene.materials.len();
    if count == 0 || scene.tlas.is_none() {
        if table.buffer.is_some() {
            *table = default();
        }
        return;
    }
    uniforms.clear();
    dispatches.clear();
    let Some(first) = table.refresh(
        &scene,
        |key| {
            let (texture, cutoff) = match key {
                MaterialKey::World(id, cutoff) => world.get(id).map(|m| (m.hit_texture, cutoff)),
                MaterialKey::Model(id, cutoff) => models.get(id).map(|m| (m.hit_texture, cutoff)),
                MaterialKey::Water(id) => water.get(id).map(|_| (None, 0)),
            }?;
            if let Some(texture) = texture {
                images.get(texture.color)?;
                if let Some(e) = texture.emission {
                    images.get(e.map)?;
                }
            }
            Some((texture, cutoff))
        },
        |texture, upload| dispatches.push((texture, uniforms.push(&upload))),
    ) else {
        return;
    };
    let bytes = count as u64 * RECORD_SIZE;
    let recreate = table
        .buffer
        .as_ref()
        .is_none_or(|buffer| buffer.size() < bytes);
    if recreate {
        table.buffer = Some(
            device.create_buffer(&BufferDescriptor {
                label: Some("Origins ray-hit material tiles"),
                size: bytes
                    .next_power_of_two()
                    .min(super::storage_limit(&device.limits()) & !(RECORD_SIZE - 1)),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        );
    }
    let start = if recreate { 0 } else { first };
    if start < count {
        queue.write_buffer(
            table.buffer.as_ref().unwrap(),
            start as u64 * RECORD_SIZE,
            table.records[start..].as_flattened().as_flattened(),
        );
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
    let mut pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("Origins ray-hit material updates"),
            ..default()
        });
    pass.set_pipeline(&integrator.pipeline);
    for &(texture, offset) in dispatches.iter() {
        let color = &images.get(texture.color).unwrap().texture_view;
        let emission = texture
            .emission
            .map_or(color, |e| &images.get(e.map).unwrap().texture_view);
        let group = device.create_bind_group(
            "Origins ray-hit material inputs",
            &integrator.layout,
            &BindGroupEntries::sequential((
                color,
                emission,
                uniforms.binding().unwrap(),
                table.atlas.as_ref().unwrap(),
            )),
        );
        pass.set_bind_group(0, &group, &[offset]);
        let groups = TILE_SIZE / 8;
        pass.dispatch_workgroups(groups, groups, 1);
    }
}

#[test]
fn only_material_images_can_feed_the_planar_ray_atlas() {
    let mut map = MapMaterial {
        emission: None,
        layout: default(),
        shader: default(),
        textures: Vec::new(),
        constants: default(),
        resolved_slot: None,
    };
    assert!(HitTexture::map(&map).is_none());
    map.textures.push(default());
    map.layout.probe = true;
    assert!(HitTexture::map(&map).is_none());
    map.layout.probe = false;
    map.layout.textures = 1;
    map.layout.material_cube = true;
    assert!(HitTexture::map(&map).is_none());
    map.layout.material_cube = false;
    map.resolved_slot = Some(0);
    assert!(HitTexture::map(&map).is_none());
    map.resolved_slot = None;
    assert_eq!(HitTexture::map(&map).unwrap().color, map.textures[0].0.id());
}

#[test]
fn ray_material_updates_distinguish_motion_rebinding_and_late_images() {
    let mut scene = RayScene::default();
    let wall = MaterialKey::World(default(), 0);
    let lamp = MaterialKey::Model(default(), 90);
    let water = MaterialKey::Water(default());
    scene.materials = vec![wall, lamp];
    scene.rigid_material_count = 1;
    scene.animated_revision = Some(1);
    let mut table = HitMaterials::default();
    let texture = HitTexture {
        color: default(),
        emission: Some(Emission::new(default(), 3., true)),
    };

    // The actor's image is still loading. Its shared albedo must be
    // referenced twice, but uploaded once.
    assert_eq!(
        table.refresh(
            &scene,
            |key| {
                (key == wall).then_some((
                    Some(HitTexture {
                        emission: None,
                        ..texture
                    }),
                    0,
                ))
            },
            |_, upload| {
                assert_eq!((upload.write_color, upload.write_emission), (1, 0));
            }
        ),
        Some(0)
    );
    assert!(table.slots[1].is_none());
    assert_eq!(
        table.refresh(
            &scene,
            |key| {
                assert!(key == lamp);
                Some((Some(texture), 90))
            },
            |_, upload| {
                assert_eq!((upload.write_color, upload.write_emission), (0, 1));
                assert_eq!(upload.scale, 3.);
            }
        ),
        Some(1)
    );
    assert_eq!(table.tiles.live[&TileKey::Color(texture.color)].1, 2);
    assert_eq!(table.records[0].map(u32::from_le_bytes), [1 << 16, 0]);
    assert_eq!(u32::from_le_bytes(table.records[1][0]), 3 << 16);
    let flags = u32::from_le_bytes(table.records[1][1]);
    assert_eq!(flags & 255, 90);
    assert_eq!(flags >> 8, super::emission::tag(lamp));
    assert_eq!(
        table.refresh(&scene, |_| unreachable!(), |_, _| unreachable!()),
        None
    );

    // The actor leaves. Retire only its glow tile, keeping the wall.
    scene.materials.pop();
    scene.animated_revision = Some(2);
    assert_eq!(
        table.refresh(&scene, |_| unreachable!(), |_, _| unreachable!()),
        Some(1)
    );
    assert_eq!(table.tiles.live.len(), 1);
    assert_eq!(table.tiles.live[&TileKey::Color(texture.color)].1, 1);

    // The new rigid geometry has the same number of slots.
    scene.rigid_revision += 1;
    scene.materials[0] = water;
    assert_eq!(
        table.refresh(&scene, |_| Some((None, 0)), |_, _| unreachable!()),
        Some(0)
    );
    assert_eq!(table.records[0].map(u32::from_le_bytes), [0, 1]);
    assert!(table.tiles.live.is_empty());
    assert_eq!(table.tiles.free.len(), 2);
}
