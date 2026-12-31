//! Frequency-domain convolution of the authored highlight and luminance channels.
//! Cache the optical transfer functions until the screen footprint changes.
use super::{BloomConstants, texture};
use bevy::{
    prelude::*,
    render::{
        render_resource::*,
        renderer::{RenderContext, RenderDevice},
    },
};

pub(super) fn grid(scene: UVec2) -> UVec4 {
    // Reserve a full kernel of black padding so the halo of a point at the
    // edge never wraps. The longest FFT row occupies 16 KiB of shared memory.
    let scale = (384.0 / scene.y as f32).min(896.0 / scene.x as f32).min(1.);
    let extent = (scene.as_vec2() * scale).round().as_uvec2().max(UVec2::ONE);
    let radius = (extent.y / 6).max(1);
    let padded = extent + UVec2::splat(2 * radius);
    UVec4::new(
        extent.x,
        extent.y,
        padded.x.next_power_of_two(),
        padded.y.next_power_of_two(),
    )
}

#[cfg(feature = "dev-tools")]
mod diagnostics {
    use super::*;
    use std::sync::Mutex;
    static LAST: Mutex<(u64, UVec4)> = Mutex::new((0, UVec4::ZERO));

    pub(super) fn completed(grid: UVec4) {
        let mut last = LAST.lock().unwrap();
        last.0 += 1;
        last.1 = grid;
    }

    pub(crate) fn inspect() -> serde_json::Value {
        let (frames, grid) = *LAST.lock().unwrap();
        let strength = super::super::effective_bloom_strength();
        serde_json::json!({
            "enabled": strength > 0.,
            "strength": strength,
            "frames": frames,
            "kernel_size": if frames > 0 { (grid.y / 6).max(1) * 2 + 1 } else { 0 },
            "extent": [grid.x, grid.y],
            "fft_size": [grid.z, grid.w],
        })
    }
}
#[cfg(feature = "dev-tools")]
pub(crate) use diagnostics::inspect;

pub(super) struct Pipeline {
    programs: [ComputePipeline; 5],
    layouts: [BindGroupLayout; 5],
}

impl Pipeline {
    pub(super) fn new(device: &RenderDevice) -> Self {
        let source = crate::rendering::qa_shader_source("native_film/convolution.wgsl")
            .map_or_else(|| include_str!("convolution.wgsl").into(), Into::into);
        let module = device.create_and_validate_shader_module(ShaderModuleDescriptor {
            label: Some("Convolution bloom"),
            source: ShaderSource::Wgsl(source),
        });
        let programs = [
            "kernel_rows",
            "image_rows",
            "columns",
            "convolve",
            "resolve",
        ]
        .map(|entry| {
            device.create_compute_pipeline(&RawComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: default(),
                cache: None,
            })
        });
        let layouts = programs
            .each_ref()
            .map(|p| p.get_bind_group_layout(0).into());
        Self { programs, layouts }
    }
}

pub(super) struct Bloom {
    grid: UVec4,
    pub(super) highlights: TextureView,
    pub(super) output: TextureView,
    groups: [BindGroup; 6],
    needs_kernel: bool,
}

impl Bloom {
    pub(super) fn new(
        device: &RenderDevice,
        pipeline: &Pipeline,
        controls: &UniformBuffer<BloomConstants>,
    ) -> Self {
        let grid = controls.get().grid;
        let highlights = texture(
            device,
            grid.xy(),
            TextureFormat::Rgba16Float,
            "Lens highlights",
        );
        let output = device
            .create_texture(&TextureDescriptor {
                label: Some("Convolved lens scatter"),
                size: Extent3d {
                    width: grid.x,
                    height: grid.y,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba16Float,
                usage: TextureUsages::STORAGE_BINDING
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::RENDER_ATTACHMENT,
                #[cfg(feature = "renzora")]
                texture_binding_view_dimension: None,
                view_formats: &[],
            })
            .create_view(&TextureViewDescriptor::default());
        let buffer = |name| {
            device.create_buffer(&BufferDescriptor {
                label: Some(name),
                size: u64::from(grid.z) * u64::from(grid.w) * 16,
                usage: BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let kernel = buffer("Lens transfer functions");
        let spectrum = buffer("Bloom frequency channels");
        let scratch = buffer("Transposed bloom rows");
        let params = || controls.binding().unwrap();
        let group = |name, index: usize, entries: &[BindGroupEntry]| {
            device.create_bind_group(name, &pipeline.layouts[index], entries)
        };
        let columns = |dest: &Buffer| {
            group(
                "Bloom columns",
                2,
                &BindGroupEntries::with_indices((
                    (0, params()),
                    (2, scratch.as_entire_binding()),
                    (3, dest.as_entire_binding()),
                )),
            )
        };
        let groups = [
            group(
                "Kernel rows",
                0,
                &BindGroupEntries::with_indices(((0, params()), (3, scratch.as_entire_binding()))),
            ),
            columns(&kernel),
            group(
                "Image rows",
                1,
                &BindGroupEntries::with_indices((
                    (0, params()),
                    (1, &highlights),
                    (3, scratch.as_entire_binding()),
                )),
            ),
            columns(&spectrum),
            group(
                "Lens convolution",
                3,
                &BindGroupEntries::with_indices((
                    (0, params()),
                    (2, spectrum.as_entire_binding()),
                    (3, scratch.as_entire_binding()),
                    (4, kernel.as_entire_binding()),
                )),
            ),
            group(
                "Lens resolve",
                4,
                &BindGroupEntries::with_indices((
                    (0, params()),
                    (2, scratch.as_entire_binding()),
                    (5, &output),
                )),
            ),
        ];
        Self {
            grid,
            highlights,
            output,
            groups,
            needs_kernel: true,
        }
    }

    pub(super) fn render(&mut self, context: &mut RenderContext, pipeline: &Pipeline) {
        let g = self.grid;
        let stages = [
            (0, g.w),
            (2, g.z), // Cache the kernel spectrum once per size.
            (1, g.w),
            (2, g.z), // Forward transform.
            (3, g.z),
            (4, g.y), // Scatter, inverse transform and crop.
        ];
        let mut pass = context
            .command_encoder()
            .begin_compute_pass(&ComputePassDescriptor {
                label: Some("Convolution bloom"),
                timestamp_writes: None,
            });
        for ((program, count), group) in stages
            .into_iter()
            .zip(&self.groups)
            .skip(if self.needs_kernel { 0 } else { 2 })
        {
            pass.set_pipeline(&pipeline.programs[program]);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(count, 1, 1);
        }
        self.needs_kernel = false;
        #[cfg(feature = "dev-tools")]
        pass.on_submitted_work_done(move || diagnostics::completed(g));
    }
}

#[test]
fn bloom_padding_prevents_wrap_and_fits_a_single_fft_workgroup() {
    assert_eq!(
        grid(UVec2::new(1920, 1080)),
        UVec4::new(683, 384, 1024, 512)
    );
    for w in [1, 35, 512, 803, 1920, 2560, 3840, 7680, 16384] {
        for h in [1, 32, 275, 383, 516, 1080, 2160, 4320, 16384] {
            let g = grid(UVec2::new(w, h));
            let pad = 2 * (g.y / 6).max(1);
            assert!(g.x >= 1 && g.x <= w && g.y >= 1 && g.y <= h);
            assert!(g.z >= g.x + pad && g.w >= g.y + pad);
            assert!(g.z.is_power_of_two() && g.w.is_power_of_two());
            assert!(g.z <= 1024 && g.w <= 1024);
        }
    }
}
