//! The room mixer produces stereo at 48 kHz. Renzora's feed expects stereo at
//! the output device's rate, including after a device change.
use super::reverb::BusSamples;
use crate::input::ControlSettings;
use bevy::{ecs::system::SystemParam, prelude::*};
use renzora_audio_api::{audio::AudioLink, audio_backend::Caps};
use std::time::Duration;

const MIX_RATE: u32 = 48_000;
// Alpha8's feed holds 24,000 interleaved stereo samples per bus.
const MAX_FEED_FRAMES: usize = 12_000;

// The feed and its controls must advance together. On a long stall discard
// the same excess time from both, without accumulating work for later frames.
fn mix_elapsed(elapsed: Duration) -> Duration {
    elapsed.min(Duration::from_millis(100))
}

#[derive(SystemParam)]
pub(super) struct MixTime<'w> {
    real: Res<'w, Time<Real>>,
}

impl MixTime<'_> {
    pub(super) fn delta_secs(&self) -> f32 {
        mix_elapsed(self.real.delta()).as_secs_f32()
    }
}

#[derive(Component)]
pub(crate) struct RoomOutput {
    source: BusSamples,
    clock: FrameClock,
    converter: StereoConverter,
    samples: Vec<f32>,
}

impl RoomOutput {
    pub(super) fn new(source: BusSamples) -> Self {
        Self {
            source,
            clock: default(),
            converter: default(),
            samples: Vec::new(),
        }
    }

    fn render(&mut self, elapsed: Duration, master: f32, link: Option<&mut AudioLink>) {
        let device = link.and_then(|link| {
            let rate = link.info()?.sample_rate;
            (link.is_active() && link.supports(Caps::FEEDS) && rate > 0).then_some((link, rate))
        });
        // Even with no device, drain the mixer so finite voices can complete
        // and release their gameplay reservations.
        let rate = device.as_ref().map_or(MIX_RATE, |(_, rate)| *rate);
        let frames = self.clock.advance(elapsed, rate);
        if frames == 0 {
            return;
        }
        self.samples.clear();
        self.samples.reserve(frames.min(MAX_FEED_FRAMES) * 2);
        self.converter
            .mix(&mut self.source, frames, rate, master, &mut self.samples);
        if let Some((link, _)) = device {
            link.push_frames("Master", &self.samples);
        }
    }
}

// Voice controls apply their individual pause rules in PostUpdate. The
// physical device keeps playing menu sounds while virtual time is paused.
pub(super) fn submit(
    mut output: Single<&mut RoomOutput>,
    time: Res<Time<Real>>,
    settings: Res<ControlSettings>,
    mut link: Option<ResMut<AudioLink>>,
) {
    output.render(time.delta(), settings.audio.master, link.as_deref_mut());
}

#[derive(Default)]
struct FrameClock {
    remainder: u64,
}

impl FrameClock {
    fn advance(&mut self, elapsed: Duration, rate: u32) -> usize {
        let ns = mix_elapsed(elapsed).as_nanos() as u64;
        let scaled = ns * u64::from(rate) + self.remainder;
        self.remainder = scaled % 1_000_000_000;
        (scaled / 1_000_000_000) as usize
    }
}

#[derive(Default)]
struct StereoConverter {
    pair: Option<[[f32; 2]; 2]>,
    position: f64,
}

impl StereoConverter {
    fn mix(
        &mut self,
        source: &mut impl Iterator<Item = f32>,
        frames: usize,
        rate: u32,
        gain: f32,
        samples: &mut Vec<f32>,
    ) {
        let skipped = frames.saturating_sub(MAX_FEED_FRAMES);
        let frames = frames - skipped;
        if rate == MIX_RATE && self.pair.is_none() && skipped == 0 {
            samples.extend(source.take(frames * 2).map(|sample| sample * gain));
            return;
        }
        let mut read = || std::array::from_fn(|_| source.next().expect("continuous room bus"));
        let [a, b] = self.pair.get_or_insert_with(|| [read(), read()]);
        let step = f64::from(MIX_RATE) / f64::from(rate);
        // At 192 kHz even a 75 ms frame exceeds the feed capacity. Advance
        // the room, dynamics and voice completion over the omitted prefix,
        // retaining the most recent audio instead of slowing the whole mix.
        self.position += skipped as f64 * step;
        for _ in 0..frames {
            while self.position >= 1.0 {
                *a = *b;
                *b = read();
                self.position -= 1.0;
            }
            for channel in 0..2 {
                let sample = a[channel] + (b[channel] - a[channel]) * self.position as f32;
                samples.push(sample * gain);
            }
            self.position += step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::reverb::ListenerRoom;
    use renzora_audio_api::audio_backend::{
        Backend, BackendInfo, ClipInfo, PlayRequest, UpdateReply, UpdateRequest,
    };
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<(String, usize)>>>);

    impl Backend for Capture {
        fn name(&self) -> &str {
            "test capture"
        }

        fn init(&mut self) -> Result<BackendInfo, String> {
            unreachable!("adopted already open")
        }

        fn load_clip(&mut self, _: u64, _: &str, _: &[u8]) -> Result<ClipInfo, String> {
            unreachable!("room output never loads a clip")
        }

        fn play(&mut self, _: &PlayRequest) -> Result<(), String> {
            unreachable!("room output never creates a second voice")
        }

        fn update(&mut self, _: &UpdateRequest) -> UpdateReply {
            default()
        }

        fn push_frames(&mut self, bus: &str, samples: &[f32]) {
            self.0.lock().unwrap().push((bus.into(), samples.len()));
        }
    }

    #[test]
    fn feeds_the_negotiated_stereo_rate_and_keeps_mixing_when_disconnected() {
        let mut app = App::new();
        let mut real = Time::<Real>::default();
        real.advance_by(Duration::from_millis(10));
        let mut game = Time::<Virtual>::default();
        game.pause();
        app.insert_resource(real)
            .insert_resource(game)
            .init_resource::<ControlSettings>()
            .add_systems(Last, submit);
        let output = app
            .world_mut()
            .spawn(RoomOutput::new(
                ListenerRoom::default().start_bus(None, false).decoder(),
            ))
            .id();
        let capture = Capture::default();
        app.update();
        assert_eq!(
            app.world().get::<RoomOutput>(output).unwrap().samples.len(),
            480 * 2
        );
        app.init_resource::<AudioLink>();
        app.update();
        for (sample_rate, caps) in [(48_000, Caps::default()), (44_100, Caps::FEEDS)] {
            app.world_mut().resource_mut::<AudioLink>().adopt_opened(
                Mutex::new(Box::new(capture.clone())),
                BackendInfo {
                    device: String::new(),
                    caps,
                    sample_rate,
                },
            );
            app.update();
        }
        app.world_mut().despawn(output);
        app.update();
        assert_eq!(*capture.0.lock().unwrap(), [("Master".to_owned(), 441 * 2)]);
    }

    #[test]
    fn stalled_subtitles_and_room_output_advance_by_the_same_bounded_time() {
        use crate::{
            GameState,
            audio::{Subtitle, subtitles},
        };

        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<ControlSettings>()
            .insert_resource(State::new(GameState::Playing))
            .insert_resource(Subtitle {
                text: "test".into(),
                owner: None,
                remaining: 0.5,
                pauseable: true,
            })
            .add_systems(PostUpdate, subtitles)
            .add_systems(Last, submit);
        let output = app
            .world_mut()
            .spawn(RoomOutput::new(
                ListenerRoom::default().start_bus(None, false).decoder(),
            ))
            .id();
        for (elapsed_ms, expected_frames) in [(5_000, 4_800), (10, 480)] {
            let before = app.world().resource::<Subtitle>().remaining;
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(Duration::from_millis(elapsed_ms));
            app.update();
            let frames = app.world().get::<RoomOutput>(output).unwrap().samples.len() / 2;
            assert_eq!(frames, expected_frames);
            let elapsed = before - app.world().resource::<Subtitle>().remaining;
            assert!((elapsed - frames as f32 / MIX_RATE as f32).abs() < 1e-6);
        }
    }

    #[test]
    fn fractional_frames_survive_small_updates_without_replaying_stalls() {
        let mut clock = FrameClock::default();
        let frames: usize = (0..1_000)
            .map(|_| clock.advance(Duration::from_millis(1), 44_100))
            .sum();
        assert_eq!(frames, 44_100);
        assert_eq!(clock.advance(Duration::from_secs(5), 48_000), 4_800);
        assert_eq!(clock.advance(Duration::ZERO, 48_000), 0);
        assert_eq!(clock.advance(Duration::from_secs(5), 192_000), 19_200);
    }

    #[test]
    fn high_rate_stalls_keep_the_latest_audio_and_the_source_clock() {
        let mut source = (0..).flat_map(|x| [x as f32, -(x as f32)]);
        let mut converter = StereoConverter::default();
        let mut out = Vec::new();
        converter.mix(&mut source, 19_200, 192_000, 1., &mut out);
        assert_eq!(out.len(), MAX_FEED_FRAMES * 2);
        assert_eq!(&out[..2], &[1800., -1800.]);
        out.clear();
        converter.mix(&mut source, 1, 192_000, 1., &mut out);
        assert_eq!(out, [4800., -4800.]);
    }

    #[test]
    fn user_volume_follows_the_authored_master_and_stereo_peak_guard() {
        use crate::audio::{
            DynamicsDefinition, EqualizerDefinition, MasterDefinition, master::Master,
        };

        let bypass = DynamicsDefinition {
            enabled: false,
            pre_gain: 1.,
            post_gain: 1.,
            threshold: 1.,
            ratio: 1.,
            attack: 0.,
            release: 0.,
        };
        let mut master = Master::new(&MasterDefinition {
            buses: [1.; 9],
            gain: 2.,
            equalizers: std::array::from_fn(|_| EqualizerDefinition {
                enabled: false,
                gain: 0.,
                frequency: 1000.,
                quality: 1.,
            }),
            compressor: bypass.clone(),
            limiter: bypass,
        });
        let mut source = [[0.125, -0.25], [1., -0.5]]
            .into_iter()
            .flat_map(|frame| master.sample(frame));
        let mut out = Vec::new();
        StereoConverter::default().mix(&mut source, 2, MIX_RATE, 0.5, &mut out);
        assert_eq!(&out[..2], &[0.125, -0.25]);
        let ceiling = 10_f32.powf(-1. / 20.) * 0.5;
        assert!((out[2] - ceiling).abs() < 1e-6);
        assert!((out[3] + ceiling * 0.5).abs() < 1e-6);
    }

    #[test]
    fn device_changes_preserve_stereo_history_and_master_gain() {
        let mut source = (0..).flat_map(|x| [x as f32, -(x as f32)]);
        let mut converter = StereoConverter::default();
        let mut out = Vec::new();
        converter.mix(&mut source, 1, 48_000, 1., &mut out);
        converter.mix(&mut source, 3, 96_000, 0.5, &mut out);
        converter.mix(&mut source, 1, 96_000, 0.5, &mut out);
        converter.mix(&mut source, 2, 24_000, 1., &mut out);
        assert_eq!(
            out,
            [
                0., 0., 0.5, -0.5, 0.75, -0.75, 1., -1., 1.25, -1.25, 3., -3., 5., -5.
            ]
        );
    }
}
