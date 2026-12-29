//! Source light cookies shared by the raster material and ray lighting passes.
use super::native_water::{LightDefinition, PrimaryLightDefinition};
use bevy::{
    image::{CompressedImageFormats, ImageType},
    prelude::*,
    render::{
        Extract, ExtractSchedule, RenderApp,
        render_resource::{
            binding_types::{sampler, texture_2d_array, uniform_buffer},
            *,
        },
        renderer::{RenderDevice, RenderQueue},
    },
};
use std::{collections::BTreeMap, path::Path};

// The primary light index in both draw keys is eight bits. A signed slot
// below -0.5 distinguishes a cookie from a plain roll/roundness control.
type Table = [[Vec4; 2]; 256];

struct Projection {
    index: usize,
    layer: usize,
    scale: Vec2,
}

#[derive(Resource, Default)]
pub(super) struct Masks {
    layers: Vec<Image>,
    lights: Vec<Projection>,
    animated: bool,
    side: u32,
}

impl Masks {
    pub(super) fn load(
        root: &Path,
        primary: &[PrimaryLightDefinition],
        definitions: &BTreeMap<String, LightDefinition>,
    ) -> Result<Self, String> {
        let mut masks = Self::default();
        let mut layers = BTreeMap::new();
        for (index, light) in primary.iter().enumerate() {
            if light.kind != 2 || light.use_cookie == 0 {
                continue;
            }
            require_export!(
                index <= u8::MAX as usize,
                "Projected light {index} exceeds the primary light table"
            );
            let name = light
                .def_name
                .as_deref()
                .ok_or("Missing projected light definition")?;
            let image = definitions
                .get(name)
                .and_then(|light| light.attenuation_image.as_deref())
                .ok_or_else(|| format!("Missing attenuation texture for {name}"))?;
            let layer = if let Some(&layer) = layers.get(image) {
                layer
            } else {
                let path = root.join("images").join(format!("{image}.ktx2"));
                let data = crate::origins::read_bytes(&path)?;
                let texture = Image::from_buffer(
                    &data,
                    ImageType::Extension("ktx2"),
                    CompressedImageFormats::BC,
                    false,
                    default(),
                    default(),
                )
                .map_err(|e| format!("Projector {}: {e}", path.display()))?;
                let extent = texture.size();
                let desc = &texture.texture_descriptor;
                require_export!(
                    desc.format == TextureFormat::Bc1RgbaUnorm
                        && desc.dimension == TextureDimension::D2
                        && desc.size.depth_or_array_layers == 1
                        && extent.x.is_power_of_two()
                        && extent.y.is_power_of_two()
                        && desc.mip_level_count == extent.max_element().ilog2() + 1,
                    "Expected 2D BC1 projector {image} with a complete mip chain"
                );
                let layer = masks.layers.len();
                layers.insert(image, layer);
                masks.side = masks.side.max(extent.max_element());
                masks.layers.push(texture);
                layer
            };
            masks.animated |=
                light.cookie_control1.zw() != Vec2::ZERO || light.cookie_control2.w != 0.;
            masks.lights.push(Projection {
                index,
                layer,
                scale: masks.layers[layer].size().as_vec2(),
            });
        }
        for entry in &mut masks.lights {
            entry.scale /= masks.side as f32;
        }
        Ok(masks)
    }

    // The native cookie sampler repeats. Tile each layer's authored BC1
    // blocks at every mip so non-square and small masks keep their exact UV
    // density and wrap across texture edges without neighbouring-light bleed.
    fn texture(&self, device: &RenderDevice, queue: &RenderQueue) -> TextureView {
        let side = self.side.max(4);
        let levels = if self.layers.is_empty() {
            1
        } else {
            side.ilog2() + 1
        };
        let mut bytes = Vec::new();
        for image in &self.layers {
            let data = image.data.as_deref().expect("loaded cookie pixels");
            let mut start = 0;
            for mip in 0..levels {
                let blocks = (side >> mip).max(4) / 4;
                let size = image.size();
                let w = (size.x >> mip).max(4) / 4;
                let h = (size.y >> mip).max(4) / 4;
                for y in 0..blocks {
                    let row = start + ((y % h) * w * 8) as usize;
                    for _ in 0..blocks / w {
                        bytes.extend_from_slice(&data[row..row + (w * 8) as usize]);
                    }
                }
                if mip + 1 < image.texture_descriptor.mip_level_count {
                    start += (w * h * 8) as usize;
                }
            }
        }
        if bytes.is_empty() {
            bytes.extend_from_slice(&[255, 255, 255, 255, 0, 0, 0, 0]);
        }
        let texture = device.create_texture_with_data(
            queue,
            &TextureDescriptor {
                label: Some("T6 projected light masks"),
                size: Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: self.layers.len().max(1) as u32,
                },
                dimension: TextureDimension::D2,
                format: TextureFormat::Bc1RgbaUnorm,
                mip_level_count: levels,
                sample_count: 1,
                usage: TextureUsages::TEXTURE_BINDING,
                #[cfg(feature = "renzora")]
                texture_binding_view_dimension: None,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &bytes,
        );
        texture.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..default()
        })
    }

    fn update(&self, table: &mut Table, source: &crate::native_fx::lighting::Source, seconds: f32) {
        for entry in &self.lights {
            let light = &source.primary[entry.index];
            let [u, v] = light.cookie_rows(seconds);
            table[entry.index] = [
                (u * entry.scale.x).with_w(entry.layer as f32),
                (v * entry.scale.y).with_w(super::native_light::projector_control(light)),
            ];
        }
    }
}

#[derive(Resource)]
pub(super) struct Prepared {
    pub view: TextureView,
    pub sampler: Sampler,
    pub table: UniformBuffer<Table>,
    active: bool,
}

pub(super) fn layout(
    label: &'static str,
    scene: &[BindGroupLayoutEntry],
) -> BindGroupLayoutDescriptor {
    let masks = BindGroupLayoutEntries::with_indices(
        ShaderStages::FRAGMENT,
        (
            (
                16,
                texture_2d_array(TextureSampleType::Float { filterable: true }),
            ),
            (17, sampler(SamplerBindingType::Filtering)),
            (18, uniform_buffer::<Table>(false)),
        ),
    );
    let mut entries = scene.to_vec();
    entries.extend_from_slice(&masks);
    BindGroupLayoutDescriptor::new(label, &entries)
}

pub(super) fn install(app: &mut App) {
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(ExtractSchedule, extract);
    }
}

fn extract(
    mut commands: Commands,
    masks: Extract<Option<Res<Masks>>>,
    lights: Extract<Option<Res<crate::native_fx::lighting::Source>>>,
    clock: Extract<Option<Res<crate::session::SessionClock>>>,
    time: Extract<Res<Time<Virtual>>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut prepared: Option<ResMut<Prepared>>,
) {
    let seconds = clock
        .as_deref()
        .map_or(0., |clock| clock.milliseconds(&time) as f32 * 0.001);
    if let Some(gpu) = prepared.as_mut()
        && gpu.active == masks.is_some()
        && masks.as_ref().is_none_or(|m| !m.is_changed())
    {
        if let (Some(masks), Some(lights)) = (masks.as_deref(), lights.as_deref())
            && masks.animated
        {
            let table = &mut gpu.bypass_change_detection().table;
            masks.update(table.get_mut(), lights, seconds);
            table.write_buffer(&device, &queue);
        }
        return;
    }
    let fallback = Masks::default();
    let source = masks.as_deref().unwrap_or(&fallback);
    let mut rows = [[Vec4::ZERO; 2]; 256];
    if let Some(lights) = lights.as_deref() {
        source.update(&mut rows, lights, seconds);
    }
    let mut table = UniformBuffer::from(rows);
    table.write_buffer(&device, &queue);
    commands.insert_resource(Prepared {
        view: source.texture(&device, &queue),
        sampler: device.create_sampler(&super::native_water::source_cookie_sampler()),
        table,
        active: masks.is_some(),
    });
}
