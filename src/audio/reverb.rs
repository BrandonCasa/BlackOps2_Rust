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
    let audio = &game.audio;
    let Some((name, profile)) = audio
        .rooms
        .get_key_value(&weather.ambient_room)
        .or_else(|| audio.rooms.get_key_value(audio.fallback_room()))
    else {
        return;
    };
    // Compare the resolved room. An empty or unknown sensor must not restart
    // the transition to the map's default reverb every frame.
    if room.room == *name && room.elapsed >= 2. {
        return;
    }
    let room = &mut *room;
    let mut target = room
        .state
        .write()
        .unwrap_or_else(|error| error.into_inner());
    if room.room != *name {
        room.from = target.1;
        target.0 = profile.parameters;
        room.room.clone_from(name);
        room.elapsed = 0.;
    }
    room.elapsed = (room.elapsed + time.delta_secs()).min(2.);
    target.1 = room.from + (0.75 - room.from) * room.elapsed / 2.;
}
struct Network {
    parameters: Preset,
    ring: Vec<[f32; 4]>,
    early_delay: [[usize; 4]; 4],
    late_delay: [[usize; 2]; 4],
    early_matrix: [[f32; 4]; 4],
    late_matrix: [[f32; 2]; 4],
    input: Vec4,
    early: Vec4,
    late: Vec4,
    damped: Vec4,
    highpass: [Vec4; 2],
    cursor: usize,
    rate: f32,
}
impl Network {
    fn new(rate: u32) -> Self {
        let size = ((32768. * rate as f32 / 48000.).ceil() as usize).next_power_of_two();
        let mut network = Self {
            parameters: Preset::default(),
            ring: vec![[0.; 4]; size],
            early_delay: [[0; 4]; 4],
            late_delay: [[0; 2]; 4],
            early_matrix: [[0.; 4]; 4],
            late_matrix: [[0.; 2]; 4],
            input: Vec4::ZERO,
            early: Vec4::ZERO,
            late: Vec4::ZERO,
            damped: Vec4::ZERO,
            highpass: [Vec4::ZERO; 2],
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
        self.late_matrix = [[cos, sin], [sin, -cos], [-cos, sin], [sin, cos]];
        let early = [
            [941., 149., 673., 277.],
            [211., 797., 421., 577.],
            [751., 349., 1009., 173.],
            [499., 613., 239., 877.],
        ];
        let delay = |samples: f32, scale: f32| {
            (samples * scale * self.rate / 48000.).round_ties_even() as usize
        };
        self.early_delay = early.map(|row| row.map(|v| delay(v, target.0[12])));
        self.late_delay = [[1103., 1283.], [1439., 1619.], [1759., 1949.], [751., 941.]]
            .map(|row| row.map(|v| delay(v, target.0[13])));
    }
    fn sample(&mut self, input: [f32; 4]) -> [f32; 4] {
        // Subnormal filter tails can keep the mixer busy for an entire pause.
        let decay = |v: Vec4| Vec4::select(v.abs().cmplt(Vec4::splat(1e-20)), Vec4::ZERO, v);
        let p = &self.parameters.0;
        let mask = self.ring.len() - 1;
        let read =
            |channel: usize, delay| self.ring[self.cursor.wrapping_sub(delay) & mask][channel];
        let early = Vec4::from_array(std::array::from_fn(|out| {
            let mut value = 0.;
            for channel in 0..4 {
                value +=
                    read(channel, self.early_delay[out][channel]) * self.early_matrix[out][channel];
            }
            value
        }));
        // The late matrix is block diagonal. Each output only samples its own pair.
        let late = Vec4::from_array(std::array::from_fn(|out| {
            let start = (out / 2) * 2;
            let [left, right] = self.late_delay[out];
            let [a, b] = self.late_matrix[out];
            read(start, left) * a + read(start + 1, right) * b
        }));
        self.early = decay(self.early * p[6] + early * (1. - p[6]) * p[1]);
        self.late = decay(self.late * p[9] + late * (1. - p[9]) * p[2]);
        let [a, b, c, d] = self.late.to_array();
        let mixed = Vec4::new(d + c, -c + d, -b + a, a + b) * std::f32::consts::FRAC_1_SQRT_2;
        self.input = decay(Vec4::from_array(input) * (1. - p[8]) + self.input * p[8]);
        self.damped = decay(mixed * (1. - p[7]) + self.damped * p[7]);
        let highpass = p[15].powi(2);
        let send = (self.input * p[11] + self.damped + self.early * p[3]) * p[5] * 3.;
        self.highpass[0] = decay(send * (highpass - 1.) - self.highpass[0] * highpass);
        self.highpass[1] = decay(self.highpass[0] * (highpass - 1.) - self.highpass[1] * highpass);
        self.ring[self.cursor] = decay(mixed + self.input).to_array();
        self.cursor = (self.cursor + 1) & mask;
        self.highpass[1].to_array()
    }
}
#[test]
fn room_impulse_keeps_the_first_reflection_across_ring_wrap() {
    let mut network = Network::new(48000);
    network.cursor = network.ring.len() - 100;
    network.parameters.0[15] = 0.5;
    assert_eq!(network.sample([1., 0., 0., 0.]), [0.; 4]);
    for _ in 1..211 {
        assert_eq!(network.sample([0.; 4]), [0.; 4]);
    }
    // Channel zero reaches the second output through the 211-sample rear tap.
    let [a, b, c, d] = network.sample([0.; 4]);
    assert_eq!([a, c, d], [0.; 3]);
    assert!((b - 0.23864853).abs() < 1e-6);
}

#[test]
fn silent_output_advances_the_mixer_without_emitting_reverb() {
    for silent in [false, true] {
        let mut room = ListenerRoom::default();
        // Start with a nonzero reverb tail in both channels.
        room.mixer.lock().unwrap().network.highpass[1] = Vec4::splat(0.5);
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
    room.highpass = [Vec4::splat(1e-28); 2];
    room.input = Vec4::splat(1e-30);
    room.early = Vec4::splat(1e-29);
    room.late = Vec4::splat(1e-28);
    assert_eq!(room.sample([0.; 4]), [0.; 4]);
    assert_eq!(room.input, Vec4::ZERO);
    assert_eq!(room.ring[0], [0.; 4]);
    room.sample([1., 0., 0., 0.]);
    assert_eq!(room.ring[1][0], 0.5);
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
}
impl VoiceControl {
    fn new(native: &super::NativeSound) -> Self {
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
        }
    }
}
struct Reader {
    source: Box<dyn Source<Item = Sample> + Send>,
    channels: usize,
    pan: [f32; 2],
    rate: u32,
    current: Option<[f32; 2]>,
    next: Option<[f32; 2]>,
    fraction: u32,
    previous: [f32; 2],
    control: Arc<VoiceControl>,
}
impl Reader {
    fn new(
        input: &AudioSource,
        looping: bool,
        native: &super::NativeSound,
    ) -> Result<Self, String> {
        // Bevy's AudioLoader accepts raw bytes. Decodable::decoder unwraps the
        // format probe, so report a decoder error at the individual voice instead.
        let decoder = <AudioSource as Decodable>::Decoder::builder()
            .with_data(std::io::Cursor::new(input.clone()));
        let source: Box<dyn Source<Item = Sample> + Send> = if looping {
            Box::new(decoder.build_looped().map_err(|e| e.to_string())?)
        } else {
            Box::new(
                decoder
                    .with_byte_len(input.bytes.len() as u64)
                    .build()
                    .map_err(|e| e.to_string())?,
            )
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
            pan: if native.panning {
                [1.; 2]
            } else {
                native.pan[usize::from(channels > 1)]
            },
            control: Arc::new(VoiceControl::new(native)),
        };
        reader.current = reader.read();
        if reader.current.is_none() {
            return Err("Missing first audio frame".to_owned());
        }
        reader.next = reader.read();
        Ok(reader)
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
            for (value, previous) in sample.iter_mut().zip(&mut self.previous) {
                *value = *value * coefficients[0] - *previous * coefficients[1];
                *previous = *value;
            }
        }
        for (value, pan) in sample.iter_mut().zip(self.pan) {
            *value *= pan;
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
    pub(super) fn enqueue(
        &self,
        input: &AudioSource,
        looping: bool,
        native: &super::NativeSound,
    ) -> Result<Arc<VoiceControl>, String> {
        let reader = Reader::new(input, looping, native)?;
        let control = reader.control.clone();
        self.mixer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .voices
            .push(reader);
        Ok(control)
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

#[cfg(test)]
fn test_sound() -> &'static super::NativeSound {
    crate::test_support::AUDIO
        .audio
        .aliases
        .values()
        .flat_map(|a| &a.native)
        .next()
        .unwrap()
}

#[test]
fn stereo_source_ends_or_repeats_after_the_last_complete_frame() {
    // Two signed 16-bit stereo frames at 48 kHz, decoded by the game backend.
    let mut wav = b"RIFF".to_vec();
    wav.extend(44u32.to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1u16, 2].map(u16::to_le_bytes).as_flattened());
    wav.extend([48000u32, 192000].map(u32::to_le_bytes).as_flattened());
    wav.extend([4u16, 16].map(u16::to_le_bytes).as_flattened());
    wav.extend(b"data");
    wav.extend(8u32.to_le_bytes());
    wav.extend(
        [16384i16, -16384, 8192, 0]
            .map(i16::to_le_bytes)
            .as_flattened(),
    );
    let input = AudioSource { bytes: wav.into() };
    let mut native = test_sound().clone();
    native.panning = false;
    native.pan = [[1.; 2], [0.5, 1.]];
    for looping in [false, true] {
        let mut reader = Reader::new(&input, looping, &native).unwrap();
        let mut next = || reader.sample(32768, [1., 0.]);
        let first = Some([0.25, -0.5]);
        assert_eq!(next(), first);
        assert_eq!(next(), Some([0.125, 0.]));
        assert_eq!(next(), if looping { first } else { None });
    }
}

#[test]
fn invalid_audio_never_enters_the_room_mixer() {
    let room = ListenerRoom::default();
    let native = test_sound();
    let input = AudioSource {
        bytes: Arc::from(b"broken audio".as_slice()),
    };
    for looping in [false, true] {
        assert!(room.enqueue(&input, looping, native).is_err());
        assert!(room.mixer.lock().unwrap().voices.is_empty());
    }
}

#[test]
fn missing_room_uses_map_default_and_completes_the_transition() {
    use bevy::ecs::system::RunSystemOnce;
    let mut game = crate::test_support::GAME.clone();
    game.audio.default_room = "courtyard".into();
    let mut parameters = Preset::default().0;
    parameters[3] = 0.314;
    game.audio
        .rooms
        .insert("courtyard".into(), super::RoomDefinition { parameters });
    let mut clock = Time::<()>::default();
    clock.advance_by(Duration::from_millis(500));
    let mut world = World::new();
    world.insert_resource(game);
    world.insert_resource(clock);
    world.init_resource::<ListenerRoom>();
    world.init_resource::<crate::environment::weather::Weather>();
    for _ in 0..4 {
        world.run_system_once(update).unwrap();
    }
    let room = world.resource::<ListenerRoom>();
    let preset = room.state.read().unwrap();
    assert_eq!(preset.0, parameters);
    assert_eq!(preset.1, 0.75);
}
