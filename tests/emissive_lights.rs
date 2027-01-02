//! Live Vulkan ray-query regression. Uses two triangles, no map or game window.
#![cfg(feature = "game")]

use bevy::tasks::block_on;
use wgpu::{util::DeviceExt, *};

// All luminous patches share one texture and material tag. The left cell
// contains an occluder, the center cell three active patches and one switched
// off, and the right cell two patches sharing the budget with a primary lamp.
fn lights() -> Vec<u8> {
    let mut offsets = vec![0u32; 4097];
    let center = 32 * 64 + 32;
    offsets[center] = 1;
    offsets[center + 1] = 5;
    offsets[center + 2..].fill(8);
    // Align the index vectors to 16 bytes. The left cell references light 4.
    let mut bytes: Vec<_> = offsets
        .into_iter()
        .chain([0; 3])
        .chain([4, 0, 1, 2, 3, 5, 6, 7])
        .flat_map(u32::to_le_bytes)
        .collect();
    for (id, x) in [0., 1.2, 2.4, -1.2, -8., 8., 9.2, 8.]
        .into_iter()
        .enumerate()
    {
        let lamp = id == 7;
        let slot = if id == 3 { 1. } else { 0. };
        let mut light = [0f32; 20];
        light[..4].copy_from_slice(&[x, 0., 2., 10.]);
        if lamp {
            light[5] = 0.8;
        } else {
            light[7] = slot;
            light[11] = -2.;
            light[12] = 123.;
            light[19] = 0.65;
        }
        light[16] = 0.004;
        bytes.extend(light.into_iter().flat_map(f32::to_le_bytes));
    }
    bytes
}

#[test]
#[ignore = "requires Vulkan ray queries with vertex return"]
fn direct_lighting_replaces_only_the_sampled_visible_emitter() {
    let instance = Instance::new(InstanceDescriptor {
        backends: Backends::VULKAN,
        ..InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&RequestAdapterOptions::default())).unwrap();
    let (device, queue) = block_on(adapter.request_device(&DeviceDescriptor {
        required_features: Features::EXPERIMENTAL_RAY_QUERY
            | Features::EXPERIMENTAL_RAY_HIT_VERTEX_RETURN,
        required_limits: adapter.limits(),
        experimental_features: unsafe { ExperimentalFeatures::enabled() },
        ..Default::default()
    }))
    .unwrap();

    let shader = concat!(
        include_str!("../src/rendering/hybrid/trace.wgsl"),
        include_str!("../src/rendering/native_brdf.wesl"),
        include_str!("../src/rendering/native_projector.wesl"),
        r#"
        @compute @workgroup_size(8,8)
        fn check_roughness(@builtin(global_invocation_id) gid: vec3u, @builtin(local_invocation_index) lane: u32) {
            let size = vec2u(259,9);
            let value = f32((gid.x + gid.y * size.x) & 255u) / 255.0;
            store_roughness(gid.xy, lane, size, select(0.0, value, all(gid.xy < size)));
        }
        @group(0) @binding(20) var<storage, read_write> measured: array<vec4f>;
        @compute @workgroup_size(1) fn check_emitters(@builtin(global_invocation_id) thread: vec3u) {
            let i = thread.x;
            if i >= 16u {
                // The same triangle covers the center of the disk from
                // afar and its entire extent when viewed from up close.
                let count = array(5u,9u,17u)[i - 16u];
                let n = vec3f(0.,0.,1.);
                let near = vec3f(-8.,0.,0.96);
                let far = vec3f(-8.,0.,0.);
                let light = lamps_at(far,n,1u).first;
                measured[i] = vec4f(disk_visibility(far,light,count),
                    disk_visibility(near,lamps_at(near,n,1u).first,count),
                    disk_visibility(vec3f(0),lamps_at(vec3f(0),n,1u).first,count),
                    f32(unblocked(far,light,vec2f(0))));
                return;
            }
            if i >= 8u {
                // Run the full-resolution gather without history or authored
                // light. Each one-thread workgroup owns a fresh 7x7 tile.
                let n = vec3f(0,0,1);
                let rough = select(0.7, 0.08, i == 11u);
                let background = select(0., 0.6, i == 9u);
                var tap = GatherTap(vec4f(n, rough), vec4f(4096,1024,2048,-1), vec4f(0));
                if i == 10u {
                    tap.diffuse_depth = vec4f(8,2,4,-1);
                    incident_tile[25] = tap;
                    incident_tile[31] = tap;
                } else if i == 11u {
                    tap.diffuse_depth = vec4f(0,0,0,-1);
                    tap.spec_distance = vec4f(0.0005,0,0,1);
                } else if i == 12u {
                    // A weak normal match must not validate another large hit.
                    incident_tile[25] = GatherTap(vec4f(0.8,0,0.600001,rough),
                                                vec4f(4,1,2,-1),vec4f(0));
                } else if i == 13u {
                    tap.diffuse_depth.w = 1.;
                } else if i == 14u {
                    tap.diffuse_depth = vec4f(0.0001,0,0,-1.0198);
                } else if i == 15u {
                    tap.diffuse_depth = vec4f(0,0,0,-1);
                    tap.spec_distance = vec4f(4096,1024,2048,1);
                }
                incident_tile[24] = tap;
                let result = gather(vec2u(6),vec2u(14),-1.,n,rough,vec3f(1),false,vec2i(0),vec3f(background));
                measured[i] = vec4f(result.radiance,f32(result.valid));
                return;
            }
            let x = array(0.,1.2,2.4,-1.2,4.,-7.5,8.,9.2)[i];
            let origin = vec3f(select(select(0.,8.,i>=6u),-8.,i==5u),0.,0.);
            let n = vec3f(0.,0.,1.);
            let hit = vec3f(x,0.,2.);
            let path = indirect_ray(origin, normalize(hit - origin), n, vec2u(0));
            let source = emitter_at(origin, hit, 123u);
            measured[i] = vec4f(path.radiance.r, path.reflected_emission.r, f32(source),
                               f32(direct_emitter(origin,n,source,vec2f(0),true)));
        }"#
    );
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: None,
        source: ShaderSource::Wgsl(shader.into()),
    });
    let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("check_emitters"),
        compilation_options: Default::default(),
        cache: None,
    });
    let buffer = |bytes: &[u8], usage| {
        device.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage,
        })
    };
    // The blocker hides the proxy center at x = -8 while the real ray to
    // x = -7.5 can still see the luminous triangle behind it.
    let vertices: Vec<_> = [
        -32f32, -8., 2., 32., -8., 2., 0., 8., 2., -8.1, -1., 1., -7.9, -1., 1., -8., 1., 1.,
    ]
    .into_iter()
    .flat_map(f32::to_le_bytes)
    .collect();
    let positions = buffer(&vertices, BufferUsages::BLAS_INPUT);
    let geometry = BlasTriangleGeometrySizeDescriptor {
        vertex_format: VertexFormat::Float32x3,
        vertex_count: 6,
        index_format: None,
        index_count: None,
        flags: AccelerationStructureGeometryFlags::OPAQUE,
    };
    let flags = AccelerationStructureFlags::PREFER_FAST_TRACE
        | AccelerationStructureFlags::ALLOW_RAY_HIT_VERTEX_RETURN;
    let blas = device.create_blas(
        &CreateBlasDescriptor {
            label: None,
            flags,
            update_mode: AccelerationStructureUpdateMode::Build,
        },
        BlasGeometrySizeDescriptors::Triangles {
            descriptors: vec![geometry.clone()],
        },
    );
    let build = BlasBuildEntry {
        blas: &blas,
        geometry: BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
            size: &geometry,
            vertex_buffer: &positions,
            first_vertex: 0,
            vertex_stride: 12,
            index_buffer: None,
            first_index: None,
            transform_buffer: None,
            transform_buffer_offset: None,
        }]),
    };
    let mut scene = device.create_tlas(&CreateTlasDescriptor {
        label: None,
        max_instances: 1,
        flags,
        update_mode: AccelerationStructureUpdateMode::Build,
    });
    scene[0] = Some(TlasInstance::new(
        &blas,
        [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
        0,
        255,
    ));
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.build_acceleration_structures([&build], [&scene]);

    let texture = |width, height, layers, pixels: &[u8]| {
        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        };
        let image = device.create_texture(&TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        queue.write_texture(
            image.as_image_copy(),
            pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            size,
        );
        image.create_view(&Default::default())
    };
    // Unit red radiance, zero albedo. No unrelated lighting can enter the
    // measured path through a diffuse bounce.
    let atlas = texture(
        128,
        64,
        1,
        &[[255, 0, 0, 255].repeat(64), [0, 0, 0, 255].repeat(64)]
            .concat()
            .repeat(64),
    );
    let proxies = texture(2, 1, 1, &[255, 0, 0, 255, 0, 0, 0, 255]);
    let masks = texture(1, 1, 2, &[0; 8]);
    let sampler = device.create_sampler(&Default::default());
    let grid = buffer(&lights(), BufferUsages::STORAGE);
    let mut view = [0; 8192];
    view[156..160].copy_from_slice(&1f32.to_le_bytes()); // TraceView.sun_direction.w exposure
    let uniform = buffer(&view, BufferUsages::UNIFORM);
    let cache = buffer(&[0; 4096], BufferUsages::STORAGE);
    let triangles = buffer(&[0; 64], BufferUsages::STORAGE);
    let material = buffer(
        &[1u32 | (2 << 16), 123 << 8]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
        BufferUsages::STORAGE,
    );
    const CASES: usize = 19;
    let result = buffer(
        &[0; CASES * 16],
        BufferUsages::STORAGE | BufferUsages::COPY_SRC,
    );
    let readback = buffer(
        &[0; CASES * 16],
        BufferUsages::MAP_READ | BufferUsages::COPY_DST,
    );
    let entries = [
        (0, scene.as_binding()),
        (1, uniform.as_entire_binding()),
        (9, cache.as_entire_binding()),
        (10, material.as_entire_binding()),
        (11, BindingResource::TextureView(&atlas)),
        (12, triangles.as_entire_binding()),
        (13, grid.as_entire_binding()),
        (16, BindingResource::TextureView(&masks)),
        (17, BindingResource::Sampler(&sampler)),
        (18, uniform.as_entire_binding()),
        (19, BindingResource::TextureView(&proxies)),
        (20, result.as_entire_binding()),
    ]
    .map(|(binding, resource)| BindGroupEntry { binding, resource });
    let group = device.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(CASES as u32, 1, 1);
    }
    // Exercise all byte codes and the partial workgroups at both edges.
    let guide_pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("check_roughness"),
        compilation_options: Default::default(),
        cache: None,
    });
    const ROW: usize = 260;
    let guides = buffer(
        &[0xaa; ROW * 9 + 4],
        BufferUsages::STORAGE | BufferUsages::COPY_SRC,
    );
    let guides_read = buffer(
        &[0; ROW * 9 + 4],
        BufferUsages::COPY_DST | BufferUsages::MAP_READ,
    );
    let guide_group = device.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &guide_pipeline.get_bind_group_layout(0),
        entries: &[BindGroupEntry {
            binding: 8,
            resource: guides.as_entire_binding(),
        }],
    });
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&guide_pipeline);
        pass.set_bind_group(0, &guide_group, &[]);
        pass.dispatch_workgroups(33, 2, 1);
    }
    encoder.copy_buffer_to_buffer(&guides, 0, &guides_read, 0, (ROW * 9 + 4) as u64);
    encoder.copy_buffer_to_buffer(&result, 0, &readback, 0, (CASES * 16) as u64);
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(MapMode::Read, |r| r.unwrap());
    guides_read
        .slice(..)
        .map_async(MapMode::Read, |r| r.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    let guide_bytes = guides_read.slice(..).get_mapped_range().unwrap();
    for y in 0..9 {
        for x in 0..ROW {
            assert_eq!(
                guide_bytes[y * ROW + x],
                if x == 259 { 0 } else { (y * 259 + x) as u8 },
                "roughness ({x},{y})"
            );
        }
    }
    assert_eq!(&guide_bytes[9 * ROW..], &[0xaa; 4]);

    let bytes = readback.slice(..).get_mapped_range().unwrap();
    // Balanced diffuse hit, additional reflection, proxy ID, full-quality direct hit.
    let expected = [
        [0., 1., 1., 1.], // brightest
        [1., 0., 2., 1.], // only full quality samples a second emitter
        [1., 0., 3., 0.], // outside both budgets
        [0., 0., 4., 0.], // off
        [1., 0., 0., 0.], // unrepresented
        [0., 1., 5., 1.], // proxy center blocked, part of disk still visible
        [0., 1., 6., 1.], // sampled alongside an authored lamp
        [1., 0., 7., 0.], // second area outside the mixed-light budget
    ];
    for (index, row) in bytes.chunks_exact(16).enumerate() {
        let measured: [f32; 4] =
            std::array::from_fn(|i| f32::from_le_bytes(row[4 * i..4 * i + 4].try_into().unwrap()));
        match index {
            16..=18 => {
                assert!(
                    measured[0] > 0. && measured[0] < 1.,
                    "partial disk {measured:?}"
                );
                assert_eq!(&measured[1..], &[0., 1., 0.], "occluded, clear and center");
            }
            0..=7 => assert_eq!(measured, expected[index], "emitter case {index}"),
            10 => assert!(
                measured
                    .into_iter()
                    .zip([8., 2., 4., 1.])
                    .all(|(a, b)| (a - b).abs() < 1e-5),
                "corroborated HDR cluster {measured:?}"
            ),
            11 => assert!((measured[0] - 0.0005).abs() < 1e-7, "small glossy hit"),
            13 => assert_eq!(measured, [0.; 4], "world light leaked onto weapon"),
            14 => assert!(measured[3] == 1. && measured[0] > 0. && measured[0] < 0.0001),
            _ => {
                let base = if index == 9 { 0.6 } else { 0.0 };
                let delta = ((base * base + measured[0]).sqrt() - base) * 255.;
                assert!(
                    (2.9..3.5).contains(&delta),
                    "case {index} added {delta} codes"
                );
                assert_eq!(measured[3], 1.);
                assert_eq!(measured[1] * 4., measured[0], "green hue");
                assert_eq!(measured[2] * 2., measured[0], "blue hue");
            }
        }
    }
}
