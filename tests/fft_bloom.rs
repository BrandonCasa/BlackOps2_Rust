//! Run with `cargo test --test fft_bloom -- --ignored`. No map or window required.
#![cfg(feature = "game")]

use bevy::tasks::block_on;
use wgpu::{util::DeviceExt, *};

// RGB core, RGB skirt, luminance core and luminance skirt. The green
// channel has unit gain for a green-only impulse away from the border.
const GAINS: [[f32; 4]; 4] = [
    [1.3125, 0.375, 0.5, 0.],
    [0.1875, 0.625, 1.5, 0.],
    [0.03125, 1.25, 0.625, 0.],
    [0.625, 0.125, 0.03125, 0.],
];
type Point = (usize, usize, usize); // x, y, unit input plane (R, G, B, Y)

// Evaluate in signed image coordinates, with no FFT, periodic wrap, or
// renormalization at image boundaries. Use the angle directly for diffraction.
fn direct(w: usize, h: usize, points: &[Point]) -> Vec<[f64; 3]> {
    let smooth = |lo: f64, hi: f64, x: f64| {
        let u = ((x - lo) / (hi - lo)).clamp(0., 1.);
        u * u * (3. - 2. * u)
    };
    let r = (h / 6).max(1) as isize;
    let mut taps = Vec::new();
    let (mut core_sum, mut skirt_sum) = (0., 0.);
    for dy in -r..=r {
        for dx in -r..=r {
            let t = (dx * dx + dy * dy) as f64 / (r * r) as f64;
            if t >= 1. {
                continue;
            }
            let angle = (dy as f64).atan2(dx as f64);
            let rays = (3. * angle).cos().powi(12) * smooth(0.002, 0.047, t);
            let window = 1. - smooth(0.48, 1., t);
            let core = window / (1. + 300. * t).powf(1.9);
            let skirt = (1. + 0.32 * rays) * window / (1. + 23. * t).powf(1.55);
            core_sum += core;
            skirt_sum += skirt;
            taps.push((dx, dy, core, skirt));
        }
    }
    let mut out = vec![[0.; 3]; w * h];
    for &(px, py, plane) in points {
        for &(dx, dy, core, skirt) in &taps {
            let x = px.wrapping_add_signed(dx);
            let y = py.wrapping_add_signed(dy);
            if x >= w || y >= h {
                continue;
            }
            for (c, value) in out[y * w + x].iter_mut().enumerate() {
                if plane == c || plane == 3 {
                    let offset = if plane == 3 { 2 } else { 0 };
                    *value += core / core_sum * f64::from(GAINS[offset][c])
                        + skirt / skirt_sum * f64::from(GAINS[offset + 1][c]);
                }
            }
        }
    }
    out
}

fn half(bytes: &[u8]) -> f64 {
    let bits = u16::from_le_bytes([bytes[0], bytes[1]]);
    let e = i32::from((bits >> 10) & 31);
    assert_ne!(e, 31, "non-finite bloom output");
    let mantissa = (bits & 1023) + if e == 0 { 0 } else { 1024 };
    let sign = if bits >> 15 == 0 { 1. } else { -1. };
    sign * f64::from(mantissa) * 2f64.powi(e.max(1) - 25)
}

fn render(device: &Device, queue: &Queue, w: u32, h: u32, points: &[Point]) -> Vec<[f64; 3]> {
    let pad = 2 * (h / 6).max(1);
    let (pw, ph) = ((w + pad).next_power_of_two(), (h + pad).next_power_of_two());
    let mut uniform = vec![0; 6 * 16]; // Six vec4 controls used by other passes.
    uniform.extend(GAINS.into_iter().flatten().flat_map(f32::to_le_bytes));
    uniform.extend([w, h, pw, ph].into_iter().flat_map(u32::to_le_bytes));
    let controls = device.create_buffer_init(&util::BufferInitDescriptor {
        label: None,
        contents: &uniform,
        usage: BufferUsages::UNIFORM,
    });
    let size = Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let texture = |usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage,
            view_formats: &[],
        })
    };
    let input = texture(TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST);
    let output = texture(TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC);
    let mut data = vec![0; (w * h * 8) as usize];
    for &(x, y, plane) in points {
        let i = (y * w as usize + x) * 8 + plane * 2;
        data[i..i + 2].copy_from_slice(&0x3c00u16.to_le_bytes()); // binary16 1.0
    }
    let layout = |pitch| TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(pitch),
        rows_per_image: None,
    };
    queue.write_texture(input.as_image_copy(), &data, layout(w * 8), size);
    let source = input.create_view(&Default::default());
    let target = output.create_view(&Default::default());
    let buffer = |size, usage| {
        device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let [scratch, kernel, spectrum] =
        std::array::from_fn(|_| buffer(u64::from(pw * ph) * 16, BufferUsages::STORAGE));
    let pitch = (w * 8).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = buffer(
        u64::from(pitch * h),
        BufferUsages::COPY_DST | BufferUsages::MAP_READ,
    );
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: None,
        source: ShaderSource::Wgsl(
            include_str!("../src/rendering/native_film/convolution.wgsl").into(),
        ),
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        let mut dispatch = |name: &str, groups, resources: &[(u32, BindingResource)]| {
            let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(name),
                layout: None,
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            });
            let mut entries = vec![BindGroupEntry {
                binding: 0,
                resource: controls.as_entire_binding(),
            }];
            entries.extend(resources.iter().map(|(binding, resource)| BindGroupEntry {
                binding: *binding,
                resource: resource.clone(),
            }));
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(groups, 1, 1);
        };
        let read = || (2, scratch.as_entire_binding());
        let write = || (3, scratch.as_entire_binding());
        dispatch("kernel_rows", ph, &[write()]);
        dispatch("columns", pw, &[read(), (3, kernel.as_entire_binding())]);
        dispatch(
            "image_rows",
            ph,
            &[(1, BindingResource::TextureView(&source)), write()],
        );
        dispatch("columns", pw, &[read(), (3, spectrum.as_entire_binding())]);
        dispatch(
            "convolve",
            pw,
            &[
                (2, spectrum.as_entire_binding()),
                write(),
                (4, kernel.as_entire_binding()),
            ],
        );
        dispatch(
            "resolve",
            h,
            &[read(), (5, BindingResource::TextureView(&target))],
        );
    }
    encoder.copy_texture_to_buffer(
        output.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &readback,
            layout: layout(pitch),
        },
        size,
    );
    queue.submit([encoder.finish()]);
    readback
        .slice(..)
        .map_async(MapMode::Read, |result| result.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    readback
        .slice(..)
        .get_mapped_range()
        .unwrap()
        .chunks_exact(pitch as usize)
        .flat_map(|row| row[..(w * 8) as usize].chunks_exact(8))
        .map(|pixel| std::array::from_fn(|c| half(&pixel[c * 2..])))
        .collect()
}

#[test]
#[ignore = "requires a Vulkan compute adapter"]
fn fft_matches_direct_lens_convolution() {
    let instance = Instance::new(InstanceDescriptor {
        backends: Backends::VULKAN,
        ..InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = block_on(adapter.request_device(&Default::default())).unwrap();
    let check = |w: usize, h: usize, points: &[Point]| {
        let pixels = render(&device, &queue, w as u32, h as u32, points);
        let expected = direct(w, h, points);
        assert_eq!(pixels.len(), expected.len());
        for (i, (actual, reference)) in pixels.iter().zip(expected).enumerate() {
            for (c, (&gpu, cpu)) in actual.iter().zip(reference).enumerate() {
                // One output binary16 step and fp32 roundoff for up to 38 FFT stages.
                let step = 2f64.powi((cpu.log2().floor() as i32).max(-14) - 10);
                let limit = step + 38. * f64::from(f32::EPSILON);
                assert!(
                    (gpu - cpu).abs() <= limit,
                    "{w}x{h} at ({},{}) channel {c}: GPU {gpu}, direct {cpu}",
                    i % w,
                    i / w
                );
            }
        }
        pixels
    };
    // Cropped corners, overlapping colors and a displaced white luminance source.
    check(
        37,
        63,
        &[
            (0, 0, 2),
            (36, 62, 0),
            (16, 29, 0),
            (19, 28, 1),
            (18, 31, 2),
            (15, 33, 3),
        ],
    );
    // 1920x1080 scene, 683x384 lens image and a 1024x512 padded transform.
    let impulse = check(683, 384, &[(351, 178, 1)]);
    let peak = impulse
        .iter()
        .enumerate()
        .max_by(|a, b| a.1[1].total_cmp(&b.1[1]))
        .unwrap()
        .0;
    assert_eq!(peak, 178 * 683 + 351);
    let gain: f64 = impulse.iter().map(|p| p[1]).sum();
    assert!((gain - 1.).abs() < 0.002, "unit impulse gain {gain}");
}
