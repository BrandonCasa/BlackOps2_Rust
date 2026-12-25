//! Opt-in Vulkan timestamps for the native scene, including camera passes.
//! The CPU never waits for readback. A busy ring skips a sample instead.
use bevy::{
    core_pipeline::schedule::camera_driver,
    prelude::*,
    render::{
        RenderStartup,
        renderer::{RenderContext, RenderDevice, RenderGraph, RenderQueue},
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use wgpu::{Buffer, BufferDescriptor, BufferUsages, CommandEncoder, Features, MapMode, QuerySet};

const QUERIES: u32 = 5;
const BYTES: u64 = QUERIES as u64 * 8;

struct Sample {
    readback: Buffer,
    busy: Arc<AtomicBool>,
}

#[derive(Resource)]
pub(in crate::rendering) struct GpuTimings {
    queries: QuerySet,
    resolve: Buffer,
    samples: [Sample; 8],
    slot: Option<usize>,
    trace: bool,
}

pub(super) fn install(render: &mut SubApp) {
    if std::env::var("ORIGINS_GPU_TIMINGS").as_deref() != Ok("1") {
        return;
    }
    render.add_systems(RenderStartup, init).add_systems(
        RenderGraph,
        (
            begin.before(crate::rendering::skinning::skin),
            geometry
                .after(crate::rendering::skinning::skin)
                .after(super::scene::build)
                .before(camera_driver),
            end.after(camera_driver),
        )
            .chain(),
    );
}

fn init(device: Res<RenderDevice>, mut commands: Commands) {
    if !device
        .features()
        .contains(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS | Features::TIMESTAMP_QUERY)
    {
        warn!("Device does not support timestamp queries in command encoders");
        return;
    }
    let device = device.wgpu_device();
    let buffer = |usage| {
        device.create_buffer(&BufferDescriptor {
            label: Some("Origins GPU times"),
            size: BYTES,
            usage,
            mapped_at_creation: false,
        })
    };
    commands.insert_resource(GpuTimings {
        queries: device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("Origins GPU timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: QUERIES,
        }),
        resolve: buffer(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC),
        samples: std::array::from_fn(|_| Sample {
            readback: buffer(BufferUsages::MAP_READ | BufferUsages::COPY_DST),
            busy: default(),
        }),
        slot: None,
        trace: false,
    });
}

fn begin(timer: Option<ResMut<GpuTimings>>, mut ctx: RenderContext) {
    let Some(mut timer) = timer else { return };
    timer.trace = false;
    timer.slot = timer
        .samples
        .iter()
        .position(|s| !s.busy.swap(true, Ordering::AcqRel));
    if timer.slot.is_some() {
        ctx.command_encoder().write_timestamp(&timer.queries, 0);
    }
}

fn geometry(timer: Option<Res<GpuTimings>>, mut ctx: RenderContext) {
    if let Some(timer) = timer
        && timer.slot.is_some()
    {
        ctx.command_encoder().write_timestamp(&timer.queries, 1);
    }
}

impl GpuTimings {
    pub(super) fn begin_trace(&self, encoder: &mut CommandEncoder) {
        if self.slot.is_some() {
            encoder.write_timestamp(&self.queries, 3);
        }
    }

    pub(super) fn end_trace(&mut self, encoder: &mut CommandEncoder) {
        if self.slot.is_some() {
            encoder.write_timestamp(&self.queries, 4);
            self.trace = true;
        }
    }
}

fn end(
    timer: Option<ResMut<GpuTimings>>,
    mut ctx: RenderContext,
    queue: Res<RenderQueue>,
    frame: Res<bevy::diagnostic::FrameCount>,
) {
    let Some(mut timer) = timer else { return };
    let Some(index) = timer.slot.take() else {
        return;
    };
    let frame = frame.0;
    let traced = timer.trace;
    let count = if traced { QUERIES } else { 3 };
    let bytes = u64::from(count) * 8;
    let period_ms = f64::from(queue.get_timestamp_period()) / 1e6;
    let encoder = ctx.command_encoder();
    encoder.write_timestamp(&timer.queries, 2);
    encoder.resolve_query_set(&timer.queries, 0..count, &timer.resolve, 0);
    let sample = &timer.samples[index];
    encoder.copy_buffer_to_buffer(&timer.resolve, 0, &sample.readback, 0, bytes);
    let busy = sample.busy.clone();
    let readback = sample.readback.clone();
    encoder.map_buffer_on_submit(&sample.readback, MapMode::Read, ..bytes, move |result| {
        if result.is_ok() {
            let data = readback
                .slice(..bytes)
                .get_mapped_range()
                .expect("mapped timestamp range");
            let timestamp =
                |i: usize| u64::from_le_bytes(data[i * 8..i * 8 + 8].try_into().unwrap());
            let duration = |a, b| timestamp(b).saturating_sub(timestamp(a)) as f64 * period_ms;
            let trace = if traced { duration(3, 4) } else { 0. };
            info!(
                "Origins GPU frame={frame} scene_ms={:.3} trace_ms={trace:.3} geometry_ms={:.3}",
                duration(0, 2),
                duration(0, 1)
            );
            drop(data);
            readback.unmap();
        }
        busy.store(false, Ordering::Release);
    });
}
