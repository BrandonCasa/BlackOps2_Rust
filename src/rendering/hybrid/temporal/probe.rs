//! BRP-only paired measurements. Sample the input and output of the same
//! resolve, before exposure, bloom, UI or another frame of ray noise.
use super::*;
use std::path::PathBuf;

pub(super) struct Probe {
    path: PathBuf,
    regions: Vec<UVec4>,
    tick: u32,
}

impl Probe {
    pub(super) fn new(extent: UVec2) -> Option<Self> {
        let boxes = std::env::var("ORIGINS_VALIDATOR_LIGHT_PAIRS").ok()?;
        let path = PathBuf::from(std::env::var_os("ORIGINS_VALIDATOR_REPORT")?);
        let regions: Vec<UVec4> = serde_json::from_str::<Vec<[u32; 4]>>(&boxes)
            .expect("Invalid paired lighting rectangles")
            .into_iter()
            .map(UVec4::from_array)
            .collect();
        if !regions
            .iter()
            .all(|r| r.xy().cmplt(r.zw()).all() && r.zw().cmple(extent).all())
        {
            warn!("Lighting samples outside the rendered view {extent:?}");
            return None;
        }
        Some(Self {
            path,
            regions,
            tick: 0,
        })
    }

    pub(super) fn record(
        &mut self,
        device: &RenderDevice,
        encoder: &mut CommandEncoder,
        frame: u32,
        input: &TextureView,
        output: &TextureView,
    ) {
        // Let both temporal filters settle. The caller holds the identical
        // pose throughout this run of uninterrupted display frames.
        self.tick += 1;
        if !(33..=56).contains(&self.tick) {
            return;
        }
        let pitch = |w: u32| (w * 8).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let bytes: u64 = self
            .regions
            .iter()
            .map(|r| u64::from(pitch(r.z - r.x)) * u64::from(r.w - r.y))
            .sum();
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Lighting input and filtered samples"),
            size: 2 * bytes,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut offset = 0;
        for view in [input, output] {
            let texture = view.texture();
            debug_assert_eq!(texture.format(), TextureFormat::Rgba16Float);
            for r in &self.regions {
                let size = r.zw() - r.xy();
                let stride = pitch(size.x);
                let mut image = texture.as_image_copy();
                image.origin = Origin3d {
                    x: r.x,
                    y: r.y,
                    z: 0,
                };
                encoder.copy_texture_to_buffer(
                    image,
                    TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: TexelCopyBufferLayout {
                            offset,
                            bytes_per_row: Some(stride),
                            rows_per_image: None,
                        },
                    },
                    size.to_extents(),
                );
                offset += u64::from(stride) * u64::from(size.y);
            }
        }
        let path = self.path.join(format!("lighting-{frame:010}.rgba16f"));
        let read = buffer.clone();
        encoder.map_buffer_on_submit(&buffer, MapMode::Read, .., move |result| {
            let save = || -> std::io::Result<()> {
                result.map_err(std::io::Error::other)?;
                let data = read
                    .slice(..)
                    .get_mapped_range()
                    .map_err(std::io::Error::other)?;
                std::fs::write(&path, &*data)
            };
            match save() {
                Ok(()) => super::super::TRACES.lock().unwrap().temporal_lighting.pairs += 1,
                Err(e) => warn!("Lighting sample {}: {e}", path.display()),
            }
        });
    }
}
