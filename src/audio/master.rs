use super::{DynamicsDefinition, EqualizerDefinition, MasterDefinition};

struct Equalizer {
    coefficients: [f32; 5],
    memory: [[f32; 4]; 2],
}
impl Equalizer {
    fn new(definition: &EqualizerDefinition, band: usize) -> Self {
        let mut coefficients = [1., 0., 0., 0., 0.];
        if definition.enabled {
            let amplitude = 10_f64.powf((definition.gain * 0.025) as f64) as f32;
            let angle = (definition.frequency / 48000. * 2.).max(1e-6) * std::f32::consts::PI;
            let (sin, cos) = angle.sin_cos();
            let alpha = sin / (definition.quality * 2.);
            coefficients = if matches!(band, 1 | 2) {
                let inverse = 1. / (1. + alpha / amplitude);
                [
                    inverse * (1. + alpha * amplitude),
                    inverse * -2. * cos,
                    inverse * (1. - alpha * amplitude),
                    inverse * -2. * cos,
                    inverse * (1. - alpha / amplitude),
                ]
            } else {
                let sum = amplitude + 1.;
                let difference = amplitude - 1.;
                let beta = amplitude.sqrt() * 2. * alpha;
                if band == 0 {
                    let numerator = sum - difference * cos;
                    let denominator = sum + difference * cos;
                    let inverse = 1. / (denominator + beta);
                    [
                        inverse * (numerator + beta) * amplitude,
                        inverse * (difference - sum * cos) * amplitude * 2.,
                        inverse * (numerator - beta) * amplitude,
                        inverse * (sum * cos + difference) * -2.,
                        inverse * (denominator - beta),
                    ]
                } else {
                    let numerator = sum + difference * cos;
                    let denominator = sum - difference * cos;
                    let inverse = 1. / (denominator + beta);
                    [
                        inverse * (numerator + beta) * amplitude,
                        inverse * (sum * cos + difference) * amplitude * -2.,
                        inverse * (numerator - beta) * amplitude,
                        inverse * (difference - sum * cos) * 2.,
                        inverse * (denominator - beta),
                    ]
                }
            };
        }
        Self {
            coefficients,
            memory: [[0.; 4]; 2],
        }
    }
    fn sample(&mut self, input: f32, channel: usize) -> f32 {
        let [b0, b1, b2, a1, a2] = self.coefficients;
        let [x1, x2, y1, y2] = self.memory[channel];
        let output = flush(b0 * input + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2);
        self.memory[channel] = [input, x1, output, y1];
        output
    }
}

// Flush inaudible filter tails before they enter the subnormal range, where
// floating-point operations can become much slower during silence.
fn flush(value: f32) -> f32 {
    if value.abs() < 1e-20 { 0. } else { value }
}

struct Dynamics {
    definition: DynamicsDefinition,
    attack: f32,
    release: f32,
    exponent: f32,
    makeup: f32,
    detector: f32,
    gain: f32,
    highpass: [[f32; 2]; 2],
}

impl Dynamics {
    fn new(definition: &DynamicsDefinition) -> Self {
        let coefficient = |seconds: f32| {
            let samples = seconds.max(1e-6) * 48000.;
            let squared = samples * samples;
            (((squared as f64 * 4. + 1.).sqrt() - 1.) / (squared as f64 * 2.)) as f32
        };
        let exponent = if definition.enabled {
            1. / definition.ratio - 1.
        } else {
            0.
        };
        Self {
            definition: definition.clone(),
            attack: coefficient(definition.attack),
            release: coefficient(definition.release),
            exponent,
            makeup: definition.threshold.max(1.52879e-05).powf(exponent),
            detector: 0.,
            gain: 1.,
            highpass: [[0.; 2]; 2],
        }
    }

    fn sample(&mut self, mut input: [f32; 2]) -> [f32; 2] {
        let definition = &self.definition;
        if !definition.enabled {
            return input;
        }
        for (sample, history) in input.iter_mut().zip(&mut self.highpass) {
            let level = *sample * definition.pre_gain;
            *sample = flush(level - history[0] + history[1] * 0.995);
            *history = [level, *sample];
        }
        // Link the detectors so loud sounds stay on the side they came from.
        let peak = input[0].abs().max(input[1].abs());
        self.detector += (peak - self.detector).max(0.) * self.attack
            - self.detector * self.release
            + 2.3283064e-10;
        self.gain = if self.detector <= definition.threshold {
            self.makeup
        } else {
            self.detector.powf(self.exponent)
        } * definition.post_gain
            * 0.5;
        input.map(|sample| sample * self.gain)
    }
}

// The authored limiter has a slow attack. Catch peaks it leaves above -1 dBFS
// without buffering the mix or boosting quiet passages.
struct PeakGuard {
    max_gain: f32,
    hold: u16,
}

impl PeakGuard {
    const CEILING: f32 = 0.89125094;

    fn new() -> Self {
        Self {
            max_gain: f32::INFINITY,
            hold: 0,
        }
    }

    fn sample(&mut self, input: [f32; 2], gain: f32) -> [f32; 2] {
        let peak = input[0].abs().max(input[1].abs());
        if peak > Self::CEILING {
            self.max_gain = self.max_gain.min(gain * Self::CEILING / peak);
            self.hold = 1200; // One half-cycle at 20 Hz.
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            // 0.5 dB per ms at 48 kHz.
            self.max_gain *= 1.0012;
        }
        // Cap the combined dynamics gain so we don't apply a second reduction
        // on top of the compressor when it catches up to the transient.
        if gain > self.max_gain {
            input.map(|sample| sample * (self.max_gain / gain))
        } else {
            input
        }
    }
}

pub(super) struct Master {
    gain: f32,
    equalizers: [Equalizer; 4],
    compressor: Dynamics,
    limiter: Dynamics,
    guard: PeakGuard,
}

impl Master {
    pub(super) fn new(definition: &MasterDefinition) -> Self {
        Self {
            gain: definition.gain,
            equalizers: std::array::from_fn(|band| {
                Equalizer::new(&definition.equalizers[band], band)
            }),
            compressor: Dynamics::new(&definition.compressor),
            limiter: Dynamics::new(&definition.limiter),
            guard: PeakGuard::new(),
        }
    }

    pub(super) fn sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        let mut mix = self.compressor.sample(input);
        for (channel, sample) in mix.iter_mut().enumerate() {
            *sample *= self.gain;
            for equalizer in &mut self.equalizers {
                *sample = equalizer.sample(*sample, channel);
            }
        }
        let output = self.limiter.sample(mix);
        self.guard
            .sample(output, self.compressor.gain * self.limiter.gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamics_keep_direction_and_treat_both_waveform_halves_equally() {
        let profile = DynamicsDefinition {
            enabled: true,
            pre_gain: 1.,
            post_gain: 1.,
            threshold: 0.015,
            ratio: 20.,
            attack: 0.01,
            release: 0.2,
        };
        let mut regular = Dynamics::new(&profile);
        let mut inverted = Dynamics::new(&profile);
        for i in 0..2048 {
            let x = if i % 256 < 4 { -2. } else { 0.05 };
            let [left, right] = regular.sample([x, x * 0.25]);
            let [other, opposite] = inverted.sample([-x * 0.25, -x]);
            assert_eq!(left, -opposite);
            assert_eq!(right, -other);
            assert!((left - right * 4.).abs() < 1e-5);
        }
    }

    #[test]
    fn peak_guard_catches_both_channels_without_compressing_twice() {
        let mut guard = PeakGuard::new();
        assert_eq!(guard.sample([0.2, -0.3], 8.), [0.2, -0.3]);
        let [left, right] = guard.sample([1., -4.], 8.);
        assert!((right + PeakGuard::CEILING).abs() < 1e-6);
        assert_eq!(left * 4., -right);
        // Once the authored compressor catches up its own gain wins.
        assert_eq!(guard.sample([0.125, -0.5], 1.), [0.125, -0.5]);
    }

    #[test]
    fn sustained_bass_does_not_modulate_the_guard_at_each_zero_crossing() {
        let mut guard = PeakGuard::new();
        for index in 0..4800 {
            let x = (std::f32::consts::TAU * index as f32 / 960.).sin();
            let [sample, muted] = guard.sample([x * 2., 0.], 1.);
            assert!(sample.abs() <= PeakGuard::CEILING + 1e-6);
            assert_eq!(muted, 0.);
            if index >= 240 {
                assert!((sample - x * PeakGuard::CEILING).abs() < 1e-6);
            }
        }
        let mut previous = 0.;
        for _ in 0..2400 {
            let [sample, _] = guard.sample([0.5, 0.], 1.);
            assert!((previous..=0.5).contains(&sample));
            previous = sample;
        }
        assert_eq!(previous, 0.5);
    }
}
