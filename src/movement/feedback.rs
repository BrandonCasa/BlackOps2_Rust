use super::{Landing, Mobility, SprintState};
use crate::{
    assets::SOURCE_UNIT_METERS as U,
    origins::content::{WeaponDefinition, WeaponViewMotion},
    player::Player,
    weapons::WeaponInventory,
};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

#[derive(Clone, Copy, Default)]
struct Pose {
    camera: Vec3,
    offset: Vec2,
    model: Transform,
    drop: f32,
}

#[derive(Default, Component)]
pub struct MotionFeedback {
    old: Pose,
    new: Pose,
    through: bool,
    phase: u8,
    heading: Option<Vec2>,
    turn: Vec2,
    shift: Vec2,
    idle: u32,
    breath: f32,
    position: Vec3,
    angles: Vec3,
    step: f32,
    step_time: f32,
    impact: f32,
    flight: f32,
    hit: Vec2,
    age: f32,
    view: Vec3,
    view_rate: Vec3,
    kick: Vec2,
    kick_rate: Vec2,
}

fn orient(yaw: f32, pitch: f32, a: Vec3) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        yaw + a.y.to_radians(),
        pitch - a.x.to_radians(),
        -a.z.to_radians(),
    )
}

fn wave(x: f32, scale: Vec2) -> Vec2 {
    let y = (2. * x).sin() + 0.2 * (4. * x + FRAC_PI_2).sin();
    scale.min(Vec2::splat(8.)) * Vec2::new(x.sin(), 0.75 * y)
}

fn pain(t: f32) -> f32 {
    if t >= 0.1 {
        return (2.5 * (0.5 - t)).max(0.).powi(2);
    }
    let x = 10. * t;
    x * (2. - x)
}

impl MotionFeedback {
    pub(crate) fn land(&mut self, event: &Landing) {
        let h = match event.damage_percent {
            0 => event.impact_height / U,
            n => 128. + 172. * n as f32 * 0.01,
        };
        if h >= 12. {
            self.flight = 0.;
            self.impact = if h == 12. {
                0.
            } else {
                -U * (4. * (1. + (h - 12.) / 26.)).trunc().min(24.)
            }
        }
    }
    pub(crate) fn damage(&mut self, angles: Vec2) {
        self.age = 0.;
        self.hit = angles
    }
    pub(crate) fn rotation(player: &Player, angles: Vec3) -> Quat {
        orient(player.yaw, player.pitch, angles)
    }
    pub(crate) fn aim_rotation(&self, player: &Player) -> Quat {
        let q = Self::rotation(player, self.new.camera);
        if !self.through {
            return q;
        }
        q * self.new.model.rotation
    }
    pub(crate) fn camera(&self, player: &Player, fraction: f32) -> (Vec3, Vec3) {
        let a = self.old.camera.lerp(self.new.camera, fraction);
        let d = self.old.offset.lerp(self.new.offset, fraction);
        (Self::rotation(player, a) * Vec3::X * d.x + Vec3::Y * d.y, a)
    }
    pub(crate) fn weapon_pose(&self, fraction: f32, camera: Quat) -> Transform {
        let (a, b) = (self.old.model, self.new.model);
        let drop = camera.inverse() * Vec3::Y * self.old.drop.lerp(self.new.drop, fraction);
        Transform::from_translation(a.translation.lerp(b.translation, fraction) + drop)
            .with_rotation(a.rotation.slerp(b.rotation, fraction))
    }
    pub(crate) fn fire(
        &mut self,
        weapon: &WeaponDefinition,
        inventory: &WeaponInventory,
        mut seed: u32,
    ) {
        let profiles = &weapon.mechanics.view_motion.kick;
        let eye = &profiles[(inventory.ads == 1.) as usize];
        let gun = &profiles[(inventory.ads > 0.) as usize];
        let gain = if eye.reduced_shots == 0 || inventory.shots_in_run > eye.reduced_shots {
            1.
        } else {
            eye.reduced_scale
        };
        let mut roll = |range: [f32; 2]| {
            seed = seed.wrapping_mul(214013).wrapping_add(2531011);
            range[0].lerp(range[1], (seed >> 17) as f32 / 32768.)
        };
        let mut v = Vec2::new(roll(eye.view_pitch), roll(eye.view_yaw));
        let size = v.length();
        if size > 0. && size < eye.minimum {
            v *= eye.minimum / size
        }
        self.view_rate = gain * Vec3::new(-v.x.abs(), v.y, -v.y * 0.5);
        self.kick_rate += gain * Vec2::new(roll(gun.gun_pitch), roll(gun.gun_yaw))
    }
    fn settle(&mut self, w: &WeaponViewMotion, ads: f32, stance: usize, part: &str, mut time: f32) {
        let [a, b] = &w.kick;
        let mut center = a.center;
        if ads > 0.5 {
            center = b.center
                * match part {
                    "grip" | "acog" => 1.02,
                    "silencer" => 0.98,
                    _ => 1.,
                };
            if stance > 0 {
                center *= w.center_stance[stance - 1]
            }
        }
        let force = a.acceleration.lerp(b.acceleration, ads);
        let limit = a.speed_limit.lerp(b.speed_limit, ads).max(0.);
        let decay = a.speed_decay.lerp(b.speed_decay, ads);
        let drag = a.static_decay.lerp(b.static_decay, ads);
        while time > 0. {
            let dt = time.min(0.005);
            time -= dt;
            for i in 0..3 {
                let x = self.view[i];
                let mut v = self.view_rate[i];
                if x != 0. {
                    v -= x.signum() * center * dt
                }
                let dx = v * dt;
                let y = x + if x * dx < 0. { dx * 0.06 } else { dx };
                if y.abs() > 10. || y == 0. || x * y < 0. {
                    self.view_rate[i] = 0.;
                    self.view[i] = if y.abs() > 10. { 10. * y.signum() } else { 0. }
                } else {
                    self.view[i] = y;
                    self.view_rate[i] = v
                }
            }
            for i in 0..2 {
                let mut x = self.kick[i];
                let mut v = self.kick_rate[i];
                if x.abs() < 0.25 && v.abs() < 1. {
                    self.kick[i] = 0.;
                    self.kick_rate[i] = 0.;
                    continue;
                }
                x += v * dt;
                let bound = w.gun_limit[i].max(0.);
                if x.abs() > bound {
                    x = x.signum() * bound;
                    if x * v > 0. {
                        v = 0.
                    }
                }
                if x != 0. {
                    v -= x.signum() * force * dt
                }
                v -= v * decay * dt;
                self.kick[i] = x;
                self.kick_rate[i] = v.signum() * (v.abs() - drag * dt).clamp(0., limit)
            }
        }
    }
    fn drift(
        &mut self,
        p: &Player,
        w: &WeaponViewMotion,
        ads: f32,
        scope: f32,
        dt: f32,
        dive: bool,
    ) -> Vec3 {
        let now = Vec2::new(-p.pitch.to_degrees(), p.yaw.to_degrees());
        match self.heading.replace(now) {
            None => self.breath = 1.,
            Some(prev) if scope <= 0. => {
                let [cap, rate, x, y, z, h]: [f32; 6] =
                    std::array::from_fn(|i| w.sway[i].lerp(w.ads_sway[i], ads));
                let bound = Vec2::splat(cap);
                let delta = ((now - prev).map(|a| (a + 180.).rem_euclid(360.) - 180.) / (60. * dt))
                    .clamp(-bound, bound);
                let t = (rate * dt).min(1.);
                self.turn = self.turn.lerp(delta * Vec2::new(x, y), t);
                self.shift = self.shift.lerp(delta * Vec2::new(h, z), t)
            }
            _ => (),
        }
        let factor = if dive {
            1.
        } else if p.prone {
            w.idle_stance[1]
        } else if p.crouched {
            w.idle_stance[0]
        } else {
            1.
        };
        let speed = w.idle_speed[0].lerp(w.idle_speed[1], ads);
        self.idle = self.idle.wrapping_add((dt * 1000. * speed) as u32);
        self.breath += (factor - self.breath).clamp(-0.5 * dt, 0.5 * dt);
        let strength = w.idle_amount[0].lerp(w.idle_amount[1], ads) * self.breath * 0.01;
        (Vec3::new(0.001, 0.0007, 0.0005) * self.idle as f32).map(f32::sin) * strength
    }
    pub(crate) fn advance(
        &mut self,
        player: &Player,
        sprint: &SprintState,
        mobility: &Mobility,
        inventory: &WeaponInventory,
        definition: &WeaponDefinition,
        ads: f32,
        walk_speed: f32,
        dt: f32,
    ) -> bool {
        self.old = self.new;
        let p = player;
        let w = &definition.mechanics.view_motion;
        let dive = mobility.dive.is_some();
        let run = sprint.sprinting;
        let speed = p.velocity.xz().length() / U;
        let k = if p.prone { 2 } else { p.crouched as usize };
        let prev = self.phase;
        if speed >= 2. && (dive || p.grounded) {
            let rate = match k {
                _ if dive => 0.24 * w.dive_cycle,
                _ if run && speed >= 185. => 0.5 * w.sprint_cycle,
                2 => 0.25,
                1 => 0.34,
                _ => 0.335,
            };
            self.phase = prev.wrapping_add((dt * 1000. * rate) as u8)
        }
        let phase = self.phase as f32 * TAU / 255.;
        let (a, b) = match k {
            _ if dive => {
                let a = Vec2::splat(0.002);
                (a, a * Vec2::from_array(w.dive_bob))
            }
            2 => (Vec2::new(0.08, 0.04), Vec2::new(0.02, 0.005)),
            1 => (Vec2::splat(0.0075), Vec2::new(0.045, 0.025) * (1. - ads)),
            _ if run => {
                let a = Vec2::new(0.02, 0.014);
                (a, a * Vec2::from_array(w.sprint_bob))
            }
            _ => (Vec2::splat(0.007), Vec2::new(0.055, 0.025) * (1. - ads)),
        };
        let bob = wave(phase, a * speed);
        let amp = b * (speed * 0.16);
        let angle = phase + FRAC_PI_4;
        let gun = wave(angle, amp);
        let roll = ((angle - 0.47123894).sin() * (amp.x * 1.5).min(8.)).min(0.);
        let swing = Vec3::new(-gun.y, -gun.x, roll) * 1f32.lerp(w.ads_bob, ads);
        let scope = if inventory.ads_overlay(definition).is_some() {
            ads
        } else {
            0.
        };
        self.settle(w, ads, k, inventory.attachment(), dt);
        let idle = self.drift(p, w, ads, scope, dt, dive);
        let motion = &w.movement[k];
        let mut target = if k > 0 {
            Vec3::from_array(w.stance_offset[k - 1])
        } else {
            Vec3::ZERO
        };
        let mut rotation = Vec3::ZERO;
        let min = motion.minimum_speed;
        if speed > 0. && speed > min && walk_speed > min {
            let ratio = ((speed - min) / (walk_speed - min)).min(1.);
            let side = p.velocity.dot(Quat::from_rotation_y(p.yaw) * Vec3::X) / (speed * U);
            target += (Vec3::from_array(motion.offset) + Vec3::from_array(w.strafe.offset) * side)
                * ratio;
            rotation += (Vec3::from_array(motion.angles)
                + Vec3::from_array(w.strafe.angles) * side)
                * (ratio * (1. - ads));
        }
        if dive || run {
            let mode = if dive { &w.dive } else { &w.sprint };
            target += Vec3::from_array(mode.offset);
            rotation += Vec3::from_array(mode.angles)
        }
        let j = p.prone as usize;
        self.position = self.position.lerp(target, (dt * w.move_rate[j]).min(1.));
        self.angles = self.angles.lerp(rotation, (dt * w.rotate_rate[j]).min(1.));
        let blend = (1. - 2. * ads).max(0.);
        let d = self.position * blend;
        let local = Vec3::new(d.y + self.shift.y, d.z + self.shift.x, -d.x);
        let mut model = self.angles * blend - self.turn.extend(0.)
            + self.kick.extend(0.)
            + (idle + swing) * (1. - scope);
        let mut camera = self.view + (idle.with_z(0.) + swing) * scope
            - Vec3::new(bob.y, bob.x, 0.) * (ads * w.ads_view_bob);
        if self.age < 0.5 {
            let Vec2 { x, y } = self.hit;
            let gain = (1. - ads * 0.5) * (1. + scope * 0.5);
            camera += Vec3::new(x, 0., y) * (pain(self.age) * gain);
            let span = (1. + ads) * 0.5;
            model += Vec3::new(x * 0.5, -y, y * 0.5)
                * (pain(self.age / span) * span * (1. - 0.75 * scope));
            self.age += dt
        }
        let drop = self.impact * (self.flight / 0.15).min((0.45 - self.flight) / 0.3).max(0.);
        self.flight = (self.flight + dt).min(0.45);
        self.step_time = (self.step_time + dt).min(0.1);
        if mobility.step_adjustment.abs() >= U {
            self.step = (self.step * (1. - 10. * self.step_time) + mobility.step_adjustment)
                .clamp(-16. * U, 16. * U);
            self.step_time = 0.
        }
        let mut offset = bob * U;
        offset.y += drop - self.step * (1. - 10. * self.step_time);
        offset.y = offset.y.max(8. * U - p.eye_height);
        let share = if inventory.attachment() == "rangefinder" {
            0.25f32.lerp(0.02, ads)
        } else {
            0.25
        };
        self.through = ads > 0. && scope == 0.;
        self.new = Pose {
            offset,
            camera,
            drop: drop * share,
            model: Transform::from_translation(orient(0., 0., swing) * local * U)
                .with_rotation(orient(0., 0., model)),
        };
        speed >= 10.
            && p.grounded
            && !p.prone
            && !mobility.busy()
            && self.phase >> 6 != prev >> 6
            && self.phase & 64 != 0
    }
}
