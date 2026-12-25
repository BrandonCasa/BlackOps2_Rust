use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandAction {
    Crafting,
    Station,
    Portal,
    Flourish(&'static str),
}

#[derive(Component)]
pub struct HandReservation {
    pub action: HandAction,
    pub(crate) timing: Option<(f32, f32)>,
}

impl HandReservation {
    pub fn held(action: HandAction) -> Self {
        Self {
            action,
            timing: None,
        }
    }

    pub fn timed(action: HandAction, seconds: f32) -> Self {
        Self {
            action,
            timing: Some((seconds, seconds)),
        }
    }
}

#[derive(Message, Clone, Copy)]
pub(crate) struct Rumble {
    pub origin: Vec3,
    pub radius: f32,
    pub seconds: f32,
    pub strength: f32,
}
impl Rumble {
    pub(crate) fn player(origin: Vec3, level: usize) -> Self {
        Self {
            origin,
            radius: 100. * crate::assets::SOURCE_UNIT_METERS,
            seconds: if level == 1 { 1. } else { 1.5 },
            strength: [0., 0.1, 0.3, 0.6][level],
        }
    }

    pub(crate) fn explosion(
        commands: &mut Commands,
        origin: Vec3,
        [strength, seconds, radius]: [f32; 3],
    ) {
        if strength > 0. && seconds > 0. {
            commands.write_message(Self {
                origin,
                radius,
                seconds,
                strength,
            });
        }
    }

    pub(crate) fn shield(commands: &mut Commands, origin: Vec3, broken: bool) {
        commands.write_message(Self {
            origin,
            radius: 100. * crate::assets::SOURCE_UNIT_METERS,
            strength: if broken { 1. } else { 0.5 },
            seconds: if broken { 0.75 } else { 0.5 },
        });
    }

    fn amplitude(self, eye: Vec3, age: f32) -> (f32, f32) {
        let scale = self.strength * (1. - age / self.seconds);
        if scale <= 0. {
            return (0., 0.);
        }
        let distance = if self.radius > 0. {
            1. - eye.distance(self.origin) / self.radius
        } else {
            1.
        };
        (
            if distance < 0. {
                distance / scale
            } else {
                distance * scale
            },
            scale,
        )
    }
}

#[derive(Component)]
pub(crate) struct ShellShock {
    start: f64,
    duration: u32,
}

impl ShellShock {
    pub(crate) fn explosion(time: &Time<Fixed>, duration: u32) -> Self {
        Self {
            start: time.elapsed_secs_f64(),
            duration,
        }
    }

    pub(crate) fn rotation(&self, time: &Time<Fixed>) -> Quat {
        let elapsed = (time.elapsed_secs_f64() - self.start + time.overstep().as_secs_f64()) as f32;
        let remaining = self.duration as f32 - elapsed * 1000.;
        if remaining <= 0. {
            return Quat::IDENTITY;
        }
        let fade = (remaining / 3000.).min(1.);
        let phase = elapsed / 0.75;
        let t = phase.fract();
        let index = self.duration * 61 + phase as u32;
        let [a, b, c, d] = [0, 1, 2, 3].map(|offset| {
            let seed = u64::from((index + offset) & 127) * 2;
            Vec2::from_angle(crate::weapons::sample(seed) * std::f32::consts::TAU)
                * crate::weapons::sample(seed + 1).sqrt()
        });
        let delta = d - c + b - a;
        let point = (((a - b - delta + delta * t) * t + c - a) * t + b)
            * (0.05 * (3. - 2. * fade) * fade * fade);
        Transform::IDENTITY
            .looking_to(Vec3::new(-point.x, point.y, -1.), Vec3::Y)
            .rotation
    }
}

#[derive(Component, Default)]
pub(crate) struct CameraShake {
    active: [Option<(Rumble, f64)>; 4],
    phase: f32,
}

impl CameraShake {
    pub(crate) fn sample(
        &mut self,
        eye: Vec3,
        now: f64,
        events: &mut MessageReader<Rumble>,
    ) -> Vec3 {
        for slot in &mut self.active {
            if slot.is_some_and(|(event, start)| now - start >= event.seconds as f64) {
                *slot = None;
            }
        }
        for &event in events.read() {
            if event.seconds <= 0. || event.strength <= 0. {
                continue;
            }
            let mut weakest = 0.;
            let mut index = None;
            for (i, slot) in self.active.iter().enumerate() {
                let Some((current, start)) = *slot else {
                    index = Some(i);
                    break;
                };
                let (amplitude, _) = current.amplitude(eye, (now - start) as f32);
                if amplitude < weakest {
                    weakest = amplitude;
                    index = Some(i);
                }
            }
            if let Some(i) = index {
                self.active[i] = Some((event, now));
            }
        }
        let mut strongest = 0.;
        let mut scale = 0.;
        for &(event, start) in self.active.iter().flatten() {
            let (amplitude, current) = event.amplitude(eye, (now - start) as f32);
            if amplitude > strongest {
                strongest = amplitude;
                scale = current;
            }
        }
        if strongest > 0. {
            let time = (now % 1.2) as f32 * std::f32::consts::PI / 0.6;
            let phase = Vec3::new(8., 15., 12.) * time + Vec3::splat(self.phase);
            phase.map(f32::sin) * Vec3::new(18., 16., 10.) * (strongest.min(1.) * scale)
        } else {
            self.phase = (crate::weapons::sample(now.to_bits()) * 2. - 1.) * std::f32::consts::PI;
            Vec3::ZERO
        }
    }
}

pub struct ActionPlugin;

impl Plugin for ActionPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Rumble>().add_systems(
            FixedUpdate,
            tick.before(crate::gameplay::GameStep::Movement)
                .run_if(in_state(crate::GameState::Playing)),
        );
    }
}

fn tick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut reservations: Query<(Entity, &crate::life::Vitality, &mut HandReservation)>,
) {
    for (entity, health, mut reservation) in &mut reservations {
        let expired = reservation.timing.as_mut().is_some_and(|(_, remaining)| {
            *remaining -= time.delta_secs();
            *remaining <= 0.
        });
        if expired || health.state() != crate::life::LifeState::Standing {
            commands.entity(entity).remove::<HandReservation>();
        }
    }
}
