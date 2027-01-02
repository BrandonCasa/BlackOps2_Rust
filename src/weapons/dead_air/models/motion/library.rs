//! Dense takes from art/dead_air/actions/viewhands.blend. Each block is one
//! action with eight weapon tracks in Mechanism order. There are 47 signed
//! little-endian channels per sample. Positions are in 1/32 mm, angles in
//! 1/128 degrees and normalized control values in 1/16384 of one stroke.
use super::{Frame, Mechanism};
use bevy::prelude::*;

const ARMS: usize = 8;
const STRIDE: usize = 47 * 2;
const SAMPLES: usize = 1600;
const DATA: &[u8; SAMPLES * ARMS * STRIDE] = include_bytes!("viewhands.pose");

#[derive(Clone, Copy)]
pub(super) enum Take {
    Stand,
    Walk,
    Fire,
    Stow,
    Sight,
    Bash,
    Load,
    Cycle,
    Insert,
    Sprint,
    Dry,
}

impl Take {
    // Start index and number of intervals (last sample is inclusive).
    fn block(self) -> (usize, usize) {
        use Take::*;
        match self {
            Stand => (0, 180),
            Walk => (181, 68),
            Fire => (250, 144),
            Stow => (395, 62),
            Sight => (458, 44),
            Bash => (503, 165),
            Load => (669, 480),
            Cycle => (1150, 144),
            Insert => (1295, 144),
            Sprint => (1440, 116),
            Dry => (1557, 42),
        }
    }

    pub(super) fn sample(self, gun: Mechanism, phase: f32) -> Pose {
        let (start, count) = self.block();
        let frame = phase.clamp(0., 1.) * count as f32;
        let index = (frame as usize).min(count - 1);
        let frac = frame - index as f32;
        let track = start * ARMS + (count + 1) * gun as usize;
        let row = &DATA[(track + index) * STRIDE..][..2 * STRIDE];
        let channel = |n: usize, scale: f32| {
            let here = n * 2;
            let next = here + STRIDE;
            let a = i16::from_le_bytes([row[here], row[here + 1]]) as f32;
            let b = i16::from_le_bytes([row[next], row[next + 1]]) as f32;
            (a + (b - a) * frac) / scale
        };
        let vector = |n: usize, scale| {
            Vec3::new(
                channel(n, scale),
                channel(n + 1, scale),
                channel(n + 2, scale),
            )
        };
        Pose {
            travel: vector(0, 32.),
            angles: vector(3, 128.),
            feed: vector(6, 32.),
            tilt: vector(9, 128.),
            palms: [vector(15, 32.), vector(12, 32.)],
            wrists: [
                Vec3::new(channel(19, 128.), channel(45, 128.), channel(46, 128.)),
                Vec3::new(channel(18, 128.), channel(43, 128.), channel(44, 128.)),
            ],
            elbows: [vector(20, 32.), vector(23, 32.)],
            digits: std::array::from_fn(|i| channel(26 + i, 128.)),
            actuator: vector(36, 16384.),
            latch: vector(39, 16384.),
            pull: channel(42, 16384.),
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Pose {
    pub travel: Vec3,
    pub angles: Vec3,
    pub feed: Vec3,
    pub tilt: Vec3,
    pub palms: [Vec3; 2],
    pub wrists: [Vec3; 2],
    pub elbows: [Vec3; 2],
    pub digits: [f32; 10],
    pub actuator: Vec3,
    pub latch: Vec3,
    pub pull: f32,
}

impl Pose {
    // Layer the shooter's movement with the current action. The receiver,
    // elbow poles, wrist pronation and individual finger curls stay in phase.
    pub fn layer(&mut self, take: Self, weight: f32) {
        self.travel += take.travel * weight;
        self.angles += take.angles * weight;
        for i in 0..2 {
            self.palms[i] += take.palms[i] * weight;
            self.wrists[i] += take.wrists[i] * weight;
            self.elbows[i] += take.elbows[i] * weight;
        }
        for (joint, angle) in self.digits.iter_mut().zip(take.digits) {
            *joint += angle * weight;
        }
        self.pull = self.pull.max(take.pull);
    }

    pub fn body(gun: Mechanism, frame: Frame, recoil_phase: f32) -> Self {
        use Take::*;
        let aim = frame.ads.clamp(0., 1.);
        let idle = (1. - 0.935 * aim) * (1. - frame.lowered) * (1. - frame.load.open);
        let mut pose = Self::default();
        let mut add = |take: Take, phase, weight| {
            if weight > 0. {
                pose.layer(take.sample(gun, phase), weight);
            }
        };
        add(Stand, (frame.clock / 3.94).fract(), idle);
        add(
            Walk,
            (frame.clock / 0.718).fract(),
            idle * frame.speed * (1. - frame.sprint),
        );
        add(Sprint, (frame.clock / 0.601).fract(), idle * frame.sprint);
        add(
            Stow,
            frame.lowered,
            if frame.lowered > 0. { 1. } else { 0. },
        );
        add(Sight, aim, if aim > 0. { 1. } else { 0. });
        add(Bash, frame.strike, if frame.strike > 0. { 1. } else { 0. });
        add(Dry, 1. - frame.dry, if frame.dry > 0. { 1. } else { 0. });
        if recoil_phase < 1. {
            let mut shot = Fire.sample(gun, recoil_phase);
            let strength = (if frame.packed { 1.1 } else { 1. }) * (1. - 0.36 * aim);
            shot.travel *= strength;
            shot.angles *= strength;
            shot.angles.z *= 1. - 0.35 * aim;
            pose.layer(shot, 1.);
        }
        pose
    }
}
