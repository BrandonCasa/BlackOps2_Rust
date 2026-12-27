use bevy::{
    audio::{ChannelCount, Decodable, Sample, SampleRate, Source},
    prelude::*,
};
use std::{
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

#[derive(Clone, Copy)]
pub(super) struct Preset([f32; 16], f32);
impl Default for Preset {
    fn default() -> Self {
        Self(
            [
                0.5, 0.8, 0.8, 1., 1., 1., 0., 0., 0., 0., 0.5, 0., 1., 1., 0.5, 1.,
            ],
            1.,
        )
    }
}
impl Preset {
    fn clamped(self) -> Self {
        Self(
            std::array::from_fn(|index| match index {
                3..=5 => self.0[index].clamp(0., 4.),
                12 | 13 => self.0[index].clamp(0.1, 16.),
                15 => self.0[index].clamp(0.01, 1.),
                _ => self.0[index].clamp(0., 1.),
            }),
            self.1,
        )
    }
}
#[derive(Resource)]
pub(crate) struct ListenerRoom {
    state: Arc<RwLock<Preset>>,
    room: String,
    from: f32,
    elapsed: f32,
    mixer: Arc<Mutex<WetMixer>>,
    pub(super) started: bool,
}
impl Default for ListenerRoom {
    fn default() -> Self {
        let state = Arc::new(RwLock::new(Preset::default()));
        Self {
            state: state.clone(),
            room: String::new(),
            from: 1.,
            elapsed: 2.,
            mixer: Arc::new(Mutex::new(WetMixer {
                network: Network::new(48000),
                room: state,
                voices: Vec::new(),
                gain: 1.,
                master: None,
                silent: false,
            })),
            started: false,
        }
    }
}
pub(super) fn update(
    time: Res<Time>,
    weather: Res<crate::environment::weather::Weather>,
    game: Option<Res<crate::origins::GameDefinition>>,
    mut room: ResMut<ListenerRoom>,
) {
    let Some(game) = game else {
        return;
    };
    if room.room != weather.ambient_room || room.room.is_empty() {
        let Some(profile) = game
            .audio
            .rooms
            .get(&weather.ambient_room)
            .or_else(|| game.audio.rooms.get("tomb_outdoor"))
        else {
            return;
        };
        let previous = room
            .state
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .1;
        room.from = previous;
        room.state
            .write()
            .unwrap_or_else(|error| error.into_inner())
            .0 = profile.parameters;
        room.room = weather.ambient_room.clone();
        room.elapsed = 0.;
    }
    room.elapsed = (room.elapsed + time.delta_secs()).min(2.);
    room.state
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .1 = room.from + (0.75 - room.from) * room.elapsed / 2.;
}
struct Network {
    parameters: Preset,
    ring: [Vec<f32>; 4],
    early_delay: [usize; 16],
    late_delay: [usize; 16],
    early_matrix: [[f32; 4]; 4],
    late_matrix: [[f32; 4]; 4],
    input: [f32; 4],
    early: [f32; 4],
    late: [f32; 4],
    damped: [f32; 4],
    highpass: [[f32; 4]; 2],
    cursor: usize,
    rate: f32,
}
impl Network {
    fn new(rate: u32) -> Self {
        let size = ((32768. * rate as f32 / 48000.).ceil() as usize).next_power_of_two();
        let mut network = Self {
            parameters: Preset::default(),
            ring: std::array::from_fn(|_| vec![0.; size]),
            early_delay: [0; 16],
            late_delay: [0; 16],
            early_matrix: [[0.; 4]; 4],
            late_matrix: [[0.; 4]; 4],
            input: [0.; 4],
            early: [0.; 4],
            late: [0.; 4],
            damped: [0.; 4],
            highpass: [[0.; 4]; 2],
            cursor: 0,
            rate: rate as f32,
        };
        network.update(Preset::default());
        network
    }
    fn update(&mut self, target: Preset) {
        let target = target.clamped();
        let fraction = (1. - target.0[0]) * 256. / (self.rate * 0.1);
        for index in 1..16 {
            self.parameters.0[index] =
                target.0[index] * fraction + self.parameters.0[index] * (1. - fraction);
        }
        let reflect = self.parameters.0[10];
        let near = std::f32::consts::FRAC_1_SQRT_2;
        let side = ((reflect - 1.) * 0.35355338 + near).max(0.);
        let opposite = ((reflect - 1.) * near + near).max(0.);
        let rear = ((reflect - 1.) * 1.0606601 + near).max(0.);
        self.early_matrix = [
            [near, rear, opposite, side],
            [rear, near, side, opposite],
            [opposite, side, near, rear],
            [side, opposite, rear, near],
        ];
        let (sin, cos) = (self.parameters.0[14] * std::f32::consts::FRAC_PI_2).sin_cos();
        self.late_matrix = [
            [cos, sin, 0., 0.],
            [sin, -cos, 0., 0.],
            [0., 0., -cos, sin],
            [0., 0., sin, cos],
        ];
        let early = [
            941., 149., 673., 277., 211., 797., 421., 577., 751., 349., 1009., 173., 499., 613.,
            239., 877.,
        ];
        let late = [
            1103., 1283., 0., 0., 1439., 1619., 0., 0., 0., 0., 1759., 1949., 0., 0., 751., 941.,
        ];
        for index in 0..16 {
            self.early_delay[index] =
                (early[index] * target.0[12] * self.rate / 48000.).round_ties_even() as usize;
            self.late_delay[index] =
                (late[index] * target.0[13] * self.rate / 48000.).round_ties_even() as usize;
        }
    }
    fn sample(&mut self, input: [f32; 4]) -> [f32; 4] {
        // Feedback can leave the room processing subnormal values for the
        // entire pause menu. Flush inaudible filter tails before that point.
        let decay = |value: f32| if value.abs() < 1e-20 { 0. } else { value };
        let parameters = self.parameters.0;
        let mask = self.ring[0].len() - 1;
        for output in 0..4 {
            let mut early = 0.;
            let mut late = 0.;
            for channel in 0..4 {
                let index = output * 4 + channel;
                early += self.ring[channel]
                    [self.cursor.wrapping_sub(self.early_delay[index]) & mask]
                    * self.early_matrix[output][channel];
                late += self.ring[channel][self.cursor.wrapping_sub(self.late_delay[index]) & mask]
                    * self.late_matrix[output][channel];
            }
            self.early[output] = decay(
                self.early[output] * parameters[6] + early * (1. - parameters[6]) * parameters[1],
            );
            self.late[output] = decay(
                self.late[output] * parameters[9] + late * (1. - parameters[9]) * parameters[2],
            );
        }
        let mix = std::f32::consts::FRAC_1_SQRT_2;
        let mixed = [
            (self.late[3] + self.late[2]) * mix,
            (-self.late[2] + self.late[3]) * mix,
            (-self.late[1] + self.late[0]) * mix,
            (self.late[1] + self.late[0]) * mix,
        ];
        let highpass = parameters[15].powi(2);
        let mut output = [0.; 4];
        for channel in 0..4 {
            self.input[channel] =
                decay(input[channel] * (1. - parameters[8]) + self.input[channel] * parameters[8]);
            self.damped[channel] =
                decay(mixed[channel] * (1. - parameters[7]) + self.damped[channel] * parameters[7]);
            self.highpass[0][channel] = decay(
                (self.input[channel] * parameters[11]
                    + self.damped[channel]
                    + self.early[channel] * parameters[3])
                    * parameters[5]
                    * 3.
                    * (highpass - 1.)
                    - self.highpass[0][channel] * highpass,
            );
            self.highpass[1][channel] = decay(
                self.highpass[0][channel] * (highpass - 1.) - self.highpass[1][channel] * highpass,
            );
            self.ring[channel][self.cursor] = decay(mixed[channel] + self.input[channel]);
            output[channel] = self.highpass[1][channel];
        }
        self.cursor = (self.cursor + 1) & mask;
        output
    }
}
#[test]
fn silent_output_advances_the_mixer_without_emitting_reverb() {
    for silent in [false, true] {
        let mut room = ListenerRoom::default();
        // Start with a nonzero reverb tail in both channels.
        room.mixer.lock().unwrap().network.highpass[1] = [0.5; 4];
        let bus = room.start_bus(None, silent);
        let samples: Vec<_> = bus.decoder().take(1024).collect();
        assert_eq!(samples.iter().all(|&sample| sample == 0.), silent);
        assert_eq!(room.mixer.lock().unwrap().network.cursor, 512);
        #[cfg(not(feature = "renzora"))]
        {
            bus.advance_silently(3);
            assert_eq!(room.mixer.lock().unwrap().network.cursor, 1280);
            bus.decoder().next();
            assert_eq!(room.mixer.lock().unwrap().network.cursor, 1536);
        }
    }
}

#[test]
fn silent_room_stops_recirculating_inaudible_filter_residue() {
    let mut room = Network::new(48000);
    room.parameters.0[15] = 0.1;
    room.parameters.0[8] = 0.5;
    room.highpass = [[1e-28; 4]; 2];
    room.input = [1e-30; 4];
    room.early = [1e-29; 4];
    room.late = [1e-28; 4];
    assert_eq!(room.sample([0.; 4]), [0.; 4]);
    assert_eq!(room.input, [0.; 4]);
    assert!(room.ring.iter().all(|channel| channel[0] == 0.));
    room.sample([1., 0., 0., 0.]);
    assert_eq!(room.ring[0][1], 0.5);
}

pub(super) struct VoiceControl {
    pub(super) wet: AtomicU32,
    pub(super) filter: AtomicU32,
    pub(super) speed: AtomicU32,
    pub(super) paused: AtomicBool,
    pub(super) stopped: AtomicBool,
    #[cfg(feature = "dev-tools")]
    pub(super) peak: AtomicU32,
    pub(super) dry: AtomicU32,
    pub(super) spatial: [AtomicU32; 2],
    pub(super) done: AtomicBool,
    pub(super) positioned: bool,
    pan: [[f32; 2]; 2],
}
impl VoiceControl {
    pub(super) fn new(native: &super::NativeSound) -> Self {
        Self {
            wet: AtomicU32::new(0),
            filter: AtomicU32::new(1_f32.to_bits()),
            speed: AtomicU32::new(1_f32.to_bits()),
            paused: AtomicBool::new(true),
            stopped: AtomicBool::new(false),
            #[cfg(feature = "dev-tools")]
            peak: AtomicU32::new(0),
            dry: AtomicU32::new(0),
            spatial: std::array::from_fn(|_| AtomicU32::new(1_f32.to_bits())),
            done: AtomicBool::new(false),
            positioned: native.spatial && native.panning,
            pan: if native.panning {
                [[1.; 2]; 2]
            } else {
                native.pan
            },
        }
    }
}
struct Reader {
    source: Box<dyn Source<Item = Sample> + Send>,
    channels: usize,
    rate: u32,
    current: Option<[f32; 2]>,
    next: Option<[f32; 2]>,
    fraction: u32,
    previous: [f32; 2],
    control: Arc<VoiceControl>,
}
impl Reader {
    fn new(input: &AudioSource, looping: bool, control: Arc<VoiceControl>) -> Self {
        let source: Box<dyn Source<Item = Sample> + Send> = if looping {
            let cursor = std::io::Cursor::new(input.clone());
            Box::new(
                <AudioSource as Decodable>::Decoder::new_looped(cursor)
                    .expect("native looping audio must contain a supported encoded source"),
            )
        } else {
            Box::new(input.decoder())
        };
        let channels = source.channels().get() as usize;
        let rate = source.sample_rate().get();
        let mut reader = Self {
            source,
            channels,
            rate,
            current: None,
            next: None,
            fraction: 0,
            previous: [0.; 2],
            control,
        };
        reader.current = reader.read();
        reader.next = reader.read();
        reader
    }
    fn read(&mut self) -> Option<[f32; 2]> {
        let left = self.source.next()?;
        let mut right = left;
        for channel in 1..self.channels {
            let sample = self.source.next()?;
            if channel == 1 {
                right = sample;
            }
        }
        Some([left, right])
    }
    fn sample(&mut self, step: u32, coefficients: [f32; 2]) -> Option<[f32; 2]> {
        let current = self.current?;
        let next = self.next.unwrap_or([0.; 2]);
        let fraction = self.fraction as f32 * 3.051851e-05;
        let mut sample = std::array::from_fn(|channel| {
            current[channel] * (1. - fraction) + next[channel] * fraction
        });
        self.fraction += step;
        while self.fraction >= 32768 {
            self.fraction -= 32768;
            self.current = self.next;
            self.next = self.read();
        }
        if coefficients != [1., 0.] {
            for channel in 0..2 {
                sample[channel] =
                    sample[channel] * coefficients[0] - self.previous[channel] * coefficients[1];
                self.previous[channel] = sample[channel];
            }
        }
        for channel in 0..2 {
            sample[channel] *= self.control.pan[usize::from(self.channels > 1)][channel];
        }
        Some(sample)
    }
    fn mix(&mut self, dry: &mut [f32; 512], wet: &mut [[f32; 4]; 256], send: f32) -> bool {
        if self.control.stopped.load(Ordering::Acquire) {
            return false;
        }
        if self.control.paused.load(Ordering::Acquire) {
            return true;
        }
        let read = |value: &AtomicU32| f32::from_bits(value.load(Ordering::Relaxed));
        let gain = read(&self.control.dry);
        let spatial = self.control.spatial.each_ref().map(read);
        let wet_gain = (read(&self.control.wet) * send).clamp(0., 1.);
        let coefficients = low_pass(read(&self.control.filter), 48000.);
        let step = (read(&self.control.speed) * self.rate as f32 / 48000. * 32768.)
            .round_ties_even() as u32;
        #[cfg(feature = "dev-tools")]
        let mut peak = 0_f32;
        for (output, input) in dry.chunks_exact_mut(2).zip(wet) {
            let Some(sample) = self.sample(step, coefficients) else {
                break;
            };
            for channel in 0..2 {
                let value = if self.control.positioned {
                    (sample[0] + sample[1]) * 0.5 * spatial[channel]
                } else {
                    sample[channel]
                } * gain;
                output[channel] += value;
                input[channel * 2] += sample[channel] * wet_gain;
                #[cfg(feature = "dev-tools")]
                {
                    peak = peak.max(value.abs());
                }
            }
        }
        #[cfg(feature = "dev-tools")]
        self.control
            .peak
            .fetch_max(peak.to_bits(), Ordering::Relaxed);
        self.current.is_some()
    }
}
struct WetMixer {
    network: Network,
    room: Arc<RwLock<Preset>>,
    voices: Vec<Reader>,
    gain: f32,
    master: Option<super::master::Master>,
    silent: bool,
}
impl WetMixer {
    fn render(&mut self, output: &mut [f32; 512]) {
        let preset = *self.room.read().unwrap_or_else(|error| error.into_inner());
        self.network.update(preset);
        output.fill(0.);
        let mut sends = [[0.; 4]; 256];
        self.voices.retain_mut(|voice| {
            let active = voice.mix(output, &mut sends, preset.1);
            if !active {
                voice.control.done.store(true, Ordering::Release);
            }
            active
        });
        for (output, input) in output.chunks_exact_mut(2).zip(sends) {
            let wet = self.network.sample(input);
            let mixed = [
                output[0] + wet[0] * self.gain,
                output[1] + wet[2] * self.gain,
            ];
            output.copy_from_slice(
                &self
                    .master
                    .as_mut()
                    .map_or(mixed, |master| master.sample(mixed)),
            );
        }
        // Keep voice clocks and validator peaks live, including the first audio callback.
        if self.silent {
            output.fill(0.);
        }
    }
}
impl ListenerRoom {
    pub(super) fn enqueue(&self, input: &AudioSource, looping: bool, control: Arc<VoiceControl>) {
        let reader = Reader::new(input, looping, control);
        self.mixer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .voices
            .push(reader);
    }
    pub(super) fn start_bus(
        &mut self,
        master: Option<&super::MasterDefinition>,
        silent: bool,
    ) -> RoomBus {
        let mut mixer = self.mixer.lock().unwrap_or_else(|error| error.into_inner());
        mixer.silent = silent;
        mixer.master = master.map(super::master::Master::new);
        mixer.gain = master.map_or(1., |master| master.buses[0]);
        self.started = true;
        RoomBus(self.mixer.clone())
    }
}
#[derive(Asset, TypePath)]
pub(crate) struct RoomBus(Arc<Mutex<WetMixer>>);
#[cfg(not(feature = "renzora"))]
impl RoomBus {
    pub(super) fn advance_silently(&self, blocks: usize) {
        if blocks == 0 {
            return;
        }
        let mut mixer = self.0.lock().unwrap_or_else(|error| error.into_inner());
        for _ in 0..blocks {
            mixer.render(&mut [0.; 512]);
        }
    }
}
impl Decodable for RoomBus {
    type Decoder = BusSamples;
    fn decoder(&self) -> BusSamples {
        BusSamples {
            mixer: self.0.clone(),
            pending: [0.; 512],
            next: 512,
        }
    }
}
pub(crate) struct BusSamples {
    mixer: Arc<Mutex<WetMixer>>,
    pending: [f32; 512],
    next: usize,
}
impl Iterator for BusSamples {
    type Item = Sample;
    fn next(&mut self) -> Option<Sample> {
        if self.next == self.pending.len() {
            self.mixer
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .render(&mut self.pending);
            self.next = 0;
        }
        let value = self.pending[self.next];
        self.next += 1;
        Some(value)
    }
}
impl Source for BusSamples {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(48000).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
fn low_pass(filter: f32, rate: f32) -> [f32; 2] {
    let gain = (-(1. - filter) * 35.).clamp(-80., 0.);
    if gain >= -1e-6 {
        return [1., 0.];
    }
    let shape = 0.25;
    let power = 10_f64.powf(((1. - shape) * gain * 0.1) as f64) as f32;
    let cosine = (31415.928 / rate).cos();
    // Rationalize the numerator. Near bypass the two terms would cancel,
    // amplifying rounding error as power approaches one.
    let root = ((1. - cosine) * power * 2. - (1. - cosine * cosine) * power * power).sqrt();
    let pole = (1. - power) / (1. - cosine * power + root);
    let feed = 10_f64.powf((shape * gain * 0.05) as f64) as f32 * (1. - pole);
    [feed, -pole]
}

#[test]
fn low_pass_approaches_bypass_without_a_tone_jump() {
    let mut previous = 0.;
    for step in 1..=128 {
        let filter = f32::from_bits(1_f32.to_bits() - step);
        let [feed, feedback] = low_pass(filter, 48000.);
        assert!((feed - 1.).abs() < 0.001);
        assert!(-feedback >= previous && -feedback < 0.001);
        previous = -feedback;
    }
}
