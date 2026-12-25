//! Run on a ray-query capable Vulkan adapter with
//! cargo test --test hybrid_tracing -- --ignored --nocapture
#![cfg(feature = "game")]

use bevy::tasks::block_on;
use wgpu::{util::DeviceExt, *};

// The camera looks along -Z. Supply one G-buffer pixel with its normal
// halfway between +X and +Z. Translating the same triangle from
// x=-2 to x=2 must block the red sun and green point light and reflect the
// blue emitter. Transparent coverage must restore the direct light and
// remove the reflection. Only the offscreen surface has a blue texture.
#[test]
#[ignore = "requires Vulkan hardware ray queries and triangle position fetch"]
fn offscreen_occlusion_and_specular_hit() {
    let instance = Instance::new(InstanceDescriptor {
        backends: Backends::VULKAN,
        ..InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .unwrap();
    eprintln!("Testing {}", adapter.get_info().name);
    let (device, queue) = block_on(adapter.request_device(&DeviceDescriptor {
        required_features: Features::EXPERIMENTAL_RAY_QUERY
            | Features::EXPERIMENTAL_RAY_HIT_VERTEX_RETURN,
        required_limits: adapter.limits(),
        // Same experimental API as the rendering device, confined to this test.
        experimental_features: unsafe { ExperimentalFeatures::enabled() },
        ..Default::default()
    }))
    .unwrap();
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: None,
        source: ShaderSource::Wgsl(include_str!("../src/rendering/hybrid/trace.wgsl").into()),
    });
    let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("trace"),
        compilation_options: Default::default(),
        cache: None,
    });

    let buffer = |size, usage| {
        device.create_buffer(&BufferDescriptor {
            size,
            usage,
            label: None,
            mapped_at_creation: false,
        })
    };
    let floats = |values: &[f32], usage| {
        device.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: &values
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>(),
            usage,
        })
    };
    let vertices = floats(
        &[0., -8., -8., 0., 8., -8., 0., 0., 8.],
        BufferUsages::BLAS_INPUT,
    );
    let shape = BlasTriangleGeometrySizeDescriptor {
        vertex_format: VertexFormat::Float32x3,
        vertex_count: 3,
        index_format: None,
        index_count: None,
        flags: AccelerationStructureGeometryFlags::empty(),
    };
    let flags = AccelerationStructureFlags::ALLOW_RAY_HIT_VERTEX_RETURN;
    let update_mode = AccelerationStructureUpdateMode::Build;
    let blas = device.create_blas(
        &CreateBlasDescriptor {
            label: None,
            flags,
            update_mode,
        },
        BlasGeometrySizeDescriptors::Triangles {
            descriptors: vec![shape.clone()],
        },
    );
    let geometry = BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
        size: &shape,
        vertex_buffer: &vertices,
        first_vertex: 0,
        vertex_stride: 12,
        index_buffer: None,
        first_index: None,
        transform_buffer: None,
        transform_buffer_offset: None,
    }]);
    let mut tlas = device.create_tlas(&CreateTlasDescriptor {
        label: None,
        flags,
        update_mode,
        max_instances: 1,
    });

    let size = Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = |size, format, usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let input = |format, pixel: [u8; 4]| {
        let tex = texture(
            size,
            format,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        );
        queue.write_texture(tex.as_image_copy(), &pixel, Default::default(), size);
        tex.create_view(&Default::default())
    };
    let native = input(TextureFormat::Rgba8Unorm, [0; 4]);
    let normal = input(TextureFormat::Rgba8Snorm, [90, 0, 90, 11]);
    let albedo = input(TextureFormat::Rgba8Unorm, [255, 255, 255, 0]);
    let depth = texture(
        size,
        TextureFormat::Depth32Float,
        TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default());
    let output = texture(
        size,
        TextureFormat::Rgba16Float,
        TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC,
    );
    let hdr = output.create_view(&Default::default());
    let uints = |values: &[u32]| {
        device.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: &values
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>(),
            usage: BufferUsages::STORAGE,
        })
    };
    // Every UV references its tile's origin. Tile 0 contains HDR blue
    // emission (255/128)^2. Tile 1 is black with variable coverage.
    let atlas_texture = texture(
        Extent3d {
            width: 128,
            height: 64,
            depth_or_array_layers: 1,
        },
        TextureFormat::Rgba8Unorm,
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
    );
    let atlas = atlas_texture.create_view(&Default::default());
    queue.write_texture(
        atlas_texture.as_image_copy(),
        &[0, 0, 255, 128],
        Default::default(),
        size,
    );
    let materials = uints(&[0, 0, 0, 0, 64, 0, 2, 128]);
    let triangles = uints(&[1, 0, 0, 0]);
    let history = [0, 1].map(|_| buffer(32, BufferUsages::STORAGE | BufferUsages::COPY_SRC));
    let cache = buffer(256, BufferUsages::STORAGE | BufferUsages::COPY_SRC);
    let readback = buffer(296, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.build_acceleration_structures(
        [&BlasBuildEntry {
            blas: &blas,
            geometry,
        }],
        [],
    );
    encoder.begin_render_pass(&RenderPassDescriptor {
        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
            view: &depth,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(0.5),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    });
    queue.submit([encoder.finish()]);

    for (frame, x) in [-2., 2., 2.].into_iter().enumerate() {
        let alpha = if frame == 2 { 0 } else { 255 };
        let mut tile = atlas_texture.as_image_copy();
        tile.origin.x = 64;
        queue.write_texture(tile, &[0, 0, 0, alpha], Default::default(), size);
        let index = frame % 2;
        tlas[0] = Some(TlasInstance::new(
            &blas,
            [1., 0., 0., x, 0., 1., 0., 0., 0., 0., 1., 0.],
            0,
            0xff,
        ));
        let mut view = [[0f32; 4]; 77];
        for i in 0..8 {
            view[i][i % 4] = 1.; // world_from_clip, previous_clip_from_world
        }
        view[8] = [0., 0., 1.5, frame as f32];
        view[9] = [1., 0., 0., 1.];
        view[10] = [1., 0., 0., f32::from(frame > 0)];
        view[12] = [2., 1., 0., 1.];
        view[13] = [4., 0., 0.5, 8.];
        view[14] = [0., 1., 0., 0.];
        let uniforms = floats(view.as_flattened(), BufferUsages::UNIFORM);
        let resources = [
            tlas.as_binding(),
            uniforms.as_entire_binding(),
            BindingResource::TextureView(&depth),
            BindingResource::TextureView(&native),
            BindingResource::TextureView(&normal),
            BindingResource::TextureView(&albedo),
            BindingResource::TextureView(&hdr),
            history[index ^ 1].as_entire_binding(),
            history[index].as_entire_binding(),
            cache.as_entire_binding(),
            materials.as_entire_binding(),
            BindingResource::TextureView(&atlas),
            triangles.as_entire_binding(),
        ];
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &resources
                .into_iter()
                .enumerate()
                .map(|(i, resource)| BindGroupEntry {
                    binding: i as u32,
                    resource,
                })
                .collect::<Vec<_>>(),
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.build_acceleration_structures([], [&tlas]);
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_texture_to_buffer(
            output.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &readback,
                layout: Default::default(),
            },
            size,
        );
        encoder.copy_buffer_to_buffer(&history[index], 0, &readback, 8, 32);
        encoder.copy_buffer_to_buffer(&cache, 0, &readback, 40, 256);
        queue.submit([encoder.finish()]);
        readback.map_async(MapMode::Read, .., |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let data = readback.get_mapped_range(..).unwrap();
        let [r, g, b, distance] =
            std::array::from_fn(|i| u16::from_le_bytes(data[2 * i..2 * i + 2].try_into().unwrap()));
        let m = data[8 + 21];
        let age = data[8 + 22];
        eprintln!("x={x} RGBA16F {r:04x} {g:04x} {b:04x} {distance:04x}, M={m}, age={age}");
        if frame != 1 {
            assert!(r > 0 && g > 0 && r < 0x7c00 && g < 0x7c00);
            assert_eq!(distance, 0);
            assert_eq!(age, frame as u8 + 1);
            if frame == 0 {
                assert_eq!(m, 1);
            } else {
                assert_eq!(b, 0, "transparent triangles must not emit light");
            }
        } else {
            assert_eq!((r, g), (0, 0), "both light sources must be occluded");
            // With this deterministic seed the cosine ray hits the emitter
            // too. Gloss alone at the measured angle cannot exceed 1.0.
            assert!(
                b > 0x3c00 && b < 0x7c00,
                "missing diffuse transport from the blue emitter"
            );
            assert!(
                (0x3e00..0x4100).contains(&distance),
                "hit must be 1.5-2.5 m away"
            );
            assert!(
                m > 1 && age == 2,
                "the light reservoir must survive reprojection"
            );
            assert!(
                data[40..].iter().any(|&v| v != 0),
                "no radiance cache writes"
            );
        }
        drop(data);
        readback.unmap();
    }
}
