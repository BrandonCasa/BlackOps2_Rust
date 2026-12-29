//! A single desktop audio stream serves the current room. Device lifetime
//! is independent of sound completion, which also controls dialogue and quests.
use super::reverb::RoomBus;
use crate::input::ControlSettings;
use bevy::{
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
};
use rodio::{DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink, Player};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

struct Device {
    sink: MixerDeviceSink,
    lost: Arc<AtomicBool>,
}

impl Device {
    fn open() -> Result<Self, DeviceSinkError> {
        let lost = Arc::new(AtomicBool::new(false));
        let signal = lost.clone();
        let mut sink = DeviceSinkBuilder::from_default_device()?
            .with_error_callback(move |error| {
                if !signal.swap(true, Ordering::Relaxed) {
                    warn!("Audio output interrupted ({error}), reconnecting");
                }
            })
            .open_sink_or_fallback()?;
        sink.log_on_drop(false);
        Ok(Self { sink, lost })
    }
}

#[derive(Default)]
pub(super) struct Output {
    device: Option<Device>,
    opening: Option<Task<Result<Device, DeviceSinkError>>>,
    retry: f32,
    unavailable: bool,
}

#[derive(Component)]
pub(super) struct RoomOutput {
    bus: RoomBus,
    player: Option<Player>,
    blocks: f32,
}

impl RoomOutput {
    pub(super) fn new(bus: RoomBus) -> Self {
        Self {
            bus,
            player: None,
            blocks: 0.,
        }
    }
}

pub(super) fn submit(
    mut output: Local<Output>,
    time: Res<Time<Real>>,
    settings: Res<ControlSettings>,
    mut rooms: Query<&mut RoomOutput>,
) {
    let elapsed = time.delta_secs();
    if output
        .device
        .as_ref()
        .is_some_and(|d| d.lost.load(Ordering::Relaxed))
    {
        for mut room in &mut rooms {
            room.player = None;
        }
        output.device = None;
    }
    if let Some(result) = output.opening.as_mut().and_then(check_ready) {
        output.opening = None;
        match result {
            Ok(device) => {
                if output.unavailable {
                    info!("Audio output restored");
                }
                output.unavailable = false;
                output.device = Some(device);
            }
            Err(error) => {
                if !output.unavailable {
                    warn!("Could not open the default audio device ({error})");
                    output.unavailable = true;
                }
                output.retry = 2.;
            }
        }
    }
    if output.device.is_none() && output.opening.is_none() {
        output.retry -= elapsed;
        if output.retry <= 0. {
            output.opening = Some(IoTaskPool::get().spawn(async { Device::open() }));
        }
    }
    for room in &mut rooms {
        let room = room.into_inner();
        if let Some(device) = &output.device {
            let player = room.player.get_or_insert_with(|| {
                let player = Player::connect_new(device.sink.mixer());
                player.set_volume(settings.audio.master);
                player.append(room.bus.decoder());
                player
            });
            if settings.is_changed() {
                player.set_volume(settings.audio.master);
            }
        } else {
            // Mix whole 256-frame blocks, keeping fractional time between updates.
            room.blocks += elapsed.min(0.1) * (48_000. / 256.);
            room.bus.advance_silently(room.blocks as usize);
            room.blocks = room.blocks.fract();
        }
    }
}
