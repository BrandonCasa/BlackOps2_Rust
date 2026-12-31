use super::{Landing, Mobility, SprintState};
use crate::{
    assets::SOURCE_UNIT_METERS as UNIT,
    origins::content::{WeaponDefinition, WeaponViewMotion},
    player::Player,
    weapons::WeaponInventory,
};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

fn bob(phase: f32, amplitude: Vec2) -> Vec2 {
    Vec2::new(
        phase.sin(),
        ((phase * 2.).sin() + (phase * 4. + FRAC_PI_2).sin() * 0.2) * 0.75,
    ) * amplitude.min(Vec2::splat(8.))
}

fn rotate(angles: Vec3) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        angles.y.to_radians(),
        -angles.x.to_radians(),
        -angles.z.to_radians(),
    )
}

#[derive(Default, Clone, Copy)]
struct Frame {
    bob: Vec2,
    view: Vec3,
    dive_view: Vec3,
    weapon: Transform,
    landing: f32,
}

#[derive(Clone, Copy)]
struct Gait<'a> {
    player: &'a Player,
    stance: usize,
    sprinting: bool,
    diving: bool,
    speed: f32,
}

#[derive(Component, Default)]
pub struct MotionFeedback {
    previous: Frame,
    current: Frame,
    cycle: u8,
    look: Option<Vec2>,
    sway: Vec2,
    sway_position: Vec2,
    idle_ms: u32,
    idle_factor: f32,
    offset: Vec3,
    angles: Vec3,
    step: f32,
    step_age: f32,
    landing: f32,
    landing_age: f32,
    dive_impact: Option<f32>,
    damage: Vec2,
    damage_age: f32,
    recoil: Recoil,
    aim_through_weapon: bool,
}

impl MotionFeedback {
    pub(crate) fn land(&mut self, event: &Landing) {
        if event.diving {
            self.dive_impact = Some(0.);
        }
        let height = if event.damage_percent == 0 {
            event.impact_height / UNIT
        } else {
            128. + 172. * event.damage_percent as f32 * 0.01
        };
        if height >= 12. {
            self.landing = if height > 12. {
                -(((height - 12.) / 26. + 1.) * 4.).trunc().min(24.) * UNIT
            } else {
                0.
            };
            self.landing_age = 0.;
        }
    }

    pub(crate) fn damage(&mut self, angles: Vec2) {
        self.damage = angles;
        self.damage_age = 0.;
    }

    pub(crate) fn fire(
        &mut self,
        weapon: &WeaponDefinition,
        inventory: &WeaponInventory,
        seed: u32,
    ) {
        self.recoil
            .fire(&weapon.mechanics.view_motion, inventory, seed);
    }

    pub(crate) fn aim_rotation(&self, player: &Player) -> Quat {
        let view = Self::rotation(player, self.current.view);
        if self.aim_through_weapon {
            view * self.current.weapon.rotation
        } else {
            view
        }
    }

    pub(crate) fn rotation(player: &Player, angles: Vec3) -> Quat {
        Quat::from_euler(
            EulerRot::YXZ,
            player.yaw + angles.y.to_radians(),
            player.pitch - angles.x.to_radians(),
            -angles.z.to_radians(),
        )
    }

    pub(crate) fn camera(&self, player: &Player, fraction: f32) -> (Vec3, Vec3) {
        let bob = self.previous.bob.lerp(self.current.bob, fraction);
        // The shoulder roll and impact are camera feedback only. They must
        // never rotate movement commands, stored aim, or the simulated shot.
        let angles = (self.previous.view + self.previous.dive_view)
            .lerp(self.current.view + self.current.dive_view, fraction);
        let rotation = Self::rotation(player, angles);
        let offset = rotation * Vec3::X * bob.x + Vec3::Y * bob.y;
        (offset, angles)
    }

    fn dive_view(&mut self, mobility: &Mobility, dt: f32) -> Vec3 {
        // Local camera tuning in degrees. Follow the real flight and contact
        // events, so a short dive into a wall and a drop land at the right time.
        let mut target = Vec3::ZERO;
        if let Some(dive) = mobility.dive.filter(|d| d.slide_remaining.is_none()) {
            let t = (dive.elapsed / 0.4).clamp(0., 1.);
            let tip = t * t * (3. - 2. * t);
            target = Vec3::new((-2.4_f32).lerp(2.1, tip), 0., 2.5 - 1.4 * tip);
        }
        if let Some(age) = self.dive_impact {
            // A short compression and a smaller rebound, damped through the slide.
            let phase = age * TAU / 0.18;
            let decay = (-age * 15.).exp();
            target += Vec3::new(7.5 * phase.cos(), 0.7 * phase.sin(), -4. * phase.cos()) * decay;
            self.dive_impact = (age + dt < 0.30).then_some(age + dt);
        }
        if target == Vec3::ZERO && self.previous.dive_view.length_squared() < 1e-6 {
            return Vec3::ZERO;
        }
        self.previous.dive_view.lerp(target, 1. - (-dt * 32.).exp())
    }

    pub(crate) fn weapon_pose(&self, fraction: f32, camera: Quat) -> Transform {
        let a = self.previous.weapon;
        let b = self.current.weapon;
        let landing = self.previous.landing.lerp(self.current.landing, fraction);
        Transform {
            translation: a.translation.lerp(b.translation, fraction)
                + camera.inverse() * Vec3::Y * landing,
            rotation: a.rotation.slerp(b.rotation, fraction),
            ..default()
        }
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
        self.previous = self.current;
        let weapon = &definition.mechanics.view_motion;
        let stance = if player.prone {
            2
        } else {
            usize::from(player.crouched)
        };
        let gait = Gait {
            player,
            stance,
            sprinting: sprint.sprinting,
            diving: mobility.dive.is_some(),
            speed: player.velocity.xz().length() / UNIT,
        };
        let (view_bob, oscillation, footstep) = self.update_bob(gait, weapon, ads, dt);
        let scoped = if inventory.ads_overlay(definition).is_some() {
            ads
        } else {
            0.
        };
        self.recoil
            .advance(weapon, ads, stance, inventory.attachment(), dt);
        self.update_sway(player, weapon, ads, scoped, dt);
        let factor = if stance == 0 || gait.diving {
            1.
        } else {
            weapon.idle_stance[stance - 1]
        };
        self.idle_factor += (factor - self.idle_factor).clamp(-dt * 0.5, dt * 0.5);
        let idle_speed = weapon.idle_speed[0].lerp(weapon.idle_speed[1], ads);
        self.idle_ms = self.idle_ms.wrapping_add((dt * 1000. * idle_speed) as u32);
        let idle = (Vec3::new(0.001, 0.0007, 0.0005) * self.idle_ms as f32).map(f32::sin)
            * (weapon.idle_amount[0].lerp(weapon.idle_amount[1], ads) * self.idle_factor * 0.01);

        self.update_position(gait, weapon, walk_speed, ads, dt);
        let weight = (1. - ads * 2.).max(0.);
        let shift = self.offset * weight;
        let mut position = Vec3::new(
            shift.y + self.sway_position.y,
            shift.z + self.sway_position.x,
            -shift.x,
        );
        let mut weapon_angles = self.angles * weight - self.sway.extend(0.)
            + self.recoil.gun.extend(0.)
            + (idle + oscillation) * (1. - scoped);
        let mut view = self.recoil.view + (idle.with_z(0.) + oscillation) * scoped
            - Vec3::new(view_bob.y, view_bob.x, 0.) * (ads * weapon.ads_view_bob);

        if let Some(climb) = mobility.mantle {
            // Dip the muzzle during the pull and bring it back before landing.
            let pull = (climb.progress() * std::f32::consts::PI).sin();
            position.y -= 6. * pull;
            weapon_angles.x += 24. * pull;
            weapon_angles.z -= 9. * pull;
        }

        if self.damage_age < 0.5 {
            let scale = (1. - ads * 0.5) * (1. + scoped * 0.5);
            view += Vec3::new(self.damage.x, 0., self.damage.y)
                * (damage_curve(self.damage_age) * scale);
            let duration = (1. + ads) * 0.5;
            let factor = damage_curve(self.damage_age / duration) * duration * (1. - 0.75 * scoped);
            weapon_angles +=
                Vec3::new(self.damage.x * 0.5, -self.damage.y, self.damage.y * 0.5) * factor;
            self.damage_age += dt;
        }
        let landing = self.landing
            * (self.landing_age / 0.15)
                .min((0.45 - self.landing_age) / 0.3)
                .max(0.);
        self.landing_age = (self.landing_age + dt).min(0.45);
        self.step_age = (self.step_age + dt).min(0.1);
        if mobility.step_adjustment.abs() >= UNIT {
            self.step = (self.step * (1. - self.step_age * 10.) + mobility.step_adjustment)
                .clamp(-16. * UNIT, 16. * UNIT);
            self.step_age = 0.;
        }
        let mut displacement = view_bob * UNIT;
        displacement.y += landing - self.step * (1. - self.step_age * 10.);
        displacement.y = displacement.y.max(8. * UNIT - player.eye_height);
        let rotation = rotate(weapon_angles);
        self.aim_through_weapon = ads > 0. && scoped == 0.;
        self.current = Frame {
            view,
            dive_view: self.dive_view(mobility, dt),
            bob: displacement,
            landing: landing
                * if inventory.attachment() == "rangefinder" {
                    0.25_f32.lerp(0.02, ads)
                } else {
                    0.25
                },
            weapon: Transform::from_translation(rotate(oscillation) * position * UNIT)
                .with_rotation(rotation),
        };
        footstep && player.grounded && !player.prone && !mobility.busy()
    }

    fn update_bob(
        &mut self,
        gait: Gait,
        weapon: &WeaponViewMotion,
        ads: f32,
        dt: f32,
    ) -> (Vec2, Vec3, bool) {
        let Gait {
            player,
            sprinting,
            diving,
            speed,
            ..
        } = gait;
        let moving = speed >= 2. && (player.grounded || diving);
        let previous = self.cycle;
        if moving {
            let rate = if diving {
                0.24 * weapon.dive_cycle
            } else if sprinting && speed >= 185. {
                0.5 * weapon.sprint_cycle
            } else if player.prone {
                0.25
            } else if player.crouched {
                0.34
            } else {
                0.335
            };
            self.cycle = self.cycle.wrapping_add((dt * 1000. * rate) as u8);
        }
        let phase = self.cycle as f32 * TAU / 255.;
        let (view_amplitude, gun_amplitude) = if diving {
            (
                Vec2::splat(0.002),
                Vec2::splat(0.002) * Vec2::from_array(weapon.dive_bob),
            )
        } else if player.prone {
            (Vec2::new(0.08, 0.04), Vec2::new(0.02, 0.005))
        } else if player.crouched {
            (Vec2::splat(0.0075), Vec2::new(0.045, 0.025) * (1. - ads))
        } else if sprinting {
            let amplitude = Vec2::new(0.02, 0.014);
            (amplitude, amplitude * Vec2::from_array(weapon.sprint_bob))
        } else {
            (Vec2::splat(0.007), Vec2::new(0.055, 0.025) * (1. - ads))
        };
        let view_bob = bob(phase, view_amplitude * speed);
        let gun_phase = phase + FRAC_PI_4;
        let amplitude = gun_amplitude * (speed * 0.16);
        let gun_bob = bob(gun_phase, amplitude);
        let roll = ((gun_phase - 0.47123894).sin() * (amplitude.x * 1.5).min(8.)).min(0.);
        let oscillation = Vec3::new(-gun_bob.y, -gun_bob.x, roll) * 1_f32.lerp(weapon.ads_bob, ads);

        let footstep =
            moving && (self.cycle ^ previous) & 0xc0 != 0 && self.cycle & 0x7f > 63 && speed >= 10.;
        (view_bob, oscillation, footstep)
    }

    fn update_position(
        &mut self,
        gait: Gait,
        weapon: &WeaponViewMotion,
        walk_speed: f32,
        ads: f32,
        dt: f32,
    ) {
        let Gait {
            player,
            stance,
            sprinting,
            diving,
            speed,
        } = gait;
        let movement = &weapon.movement[stance];
        let mut offset = if stance == 0 {
            Vec3::ZERO
        } else {
            Vec3::from_array(weapon.stance_offset[stance - 1])
        };
        let mut angles = Vec3::ZERO;
        let minimum = movement.minimum_speed;
        if speed > 0. && speed > minimum && walk_speed > minimum {
            let fraction = ((speed - minimum) / (walk_speed - minimum)).min(1.);
            let right = Quat::from_rotation_y(player.yaw) * Vec3::X;
            let strafe = player.velocity.dot(right) / (speed * UNIT);
            offset += (Vec3::from_array(movement.offset)
                + Vec3::from_array(weapon.strafe.offset) * strafe)
                * fraction;
            angles += (Vec3::from_array(movement.angles)
                + Vec3::from_array(weapon.strafe.angles) * strafe)
                * (fraction * (1. - ads));
        }
        let action = if diving {
            Some(&weapon.dive)
        } else if sprinting {
            Some(&weapon.sprint)
        } else {
            None
        };
        if let Some(action) = action {
            offset += Vec3::from_array(action.offset);
            angles += Vec3::from_array(action.angles);
        }
        let rate = usize::from(player.prone);
        self.offset = self
            .offset
            .lerp(offset, (dt * weapon.move_rate[rate]).min(1.));
        self.angles = self
            .angles
            .lerp(angles, (dt * weapon.rotate_rate[rate]).min(1.));
    }

    fn update_sway(
        &mut self,
        player: &Player,
        weapon: &WeaponViewMotion,
        ads: f32,
        scoped: f32,
        dt: f32,
    ) {
        let look = Vec2::new(-player.pitch.to_degrees(), player.yaw.to_degrees());
        let Some(previous) = self.look.replace(look) else {
            self.idle_factor = 1.;
            return;
        };
        if scoped >= 1. {
            // The overlay hides the viewmodel. A turn made before aiming
            // must not reappear when the weapon comes back into view.
            self.sway = Vec2::ZERO;
            self.sway_position = Vec2::ZERO;
            return;
        }
        let sway: [f32; 6] = std::array::from_fn(|i| weapon.sway[i].lerp(weapon.ads_sway[i], ads));
        let delta = if scoped > 0. {
            Vec2::ZERO
        } else {
            ((look - previous).map(wrap) / (dt * 60.))
                .clamp(Vec2::splat(-sway[0]), Vec2::splat(sway[0]))
        };
        let blend = (sway[1] * dt).min(1.);
        self.sway = self.sway.lerp(delta * Vec2::new(sway[2], sway[3]), blend);
        self.sway_position = self
            .sway_position
            .lerp(delta * Vec2::new(sway[5], sway[4]), blend);
    }
}

#[test]
fn a_scope_clears_old_sway_without_replaying_turns_made_behind_the_overlay() {
    let sway = [5., 30., 1., 1., 1., 1.];
    let weapon = WeaponViewMotion {
        sway,
        ads_sway: sway,
        ..default()
    };
    let mut player = crate::test_support::standing_player(1.8, 1.62);
    let mut motion = MotionFeedback::default();
    let dt = 1. / 60.;
    motion.update_sway(&player, &weapon, 0., 0., dt);
    player.yaw = 0.5;
    motion.update_sway(&player, &weapon, 0., 0., dt);
    let hip = motion.sway;
    assert_ne!(hip, Vec2::ZERO);
    assert_ne!(motion.sway_position, Vec2::ZERO);
    motion.update_sway(&player, &weapon, 0.5, 0.5, dt);
    assert!(motion.sway.length_squared() < hip.length_squared());
    player.yaw = 1.;
    motion.update_sway(&player, &weapon, 1., 1., dt);
    motion.update_sway(&player, &weapon, 0., 0., dt);
    assert_eq!(motion.sway, Vec2::ZERO);
    assert_eq!(motion.sway_position, Vec2::ZERO);
    player.yaw = 1.5;
    motion.update_sway(&player, &weapon, 1., 0., dt);
    assert_ne!(motion.sway, Vec2::ZERO);
}

fn damage_curve(age: f32) -> f32 {
    if age < 0.1 {
        let t = age * 10.;
        t * (2. - t)
    } else {
        ((0.5 - age) * 2.5).max(0.).powi(2)
    }
}

fn wrap(degrees: f32) -> f32 {
    (degrees + 180.).rem_euclid(360.) - 180.
}

#[test]
fn dive_roll_tracks_flight_and_landing_without_rotating_simulated_aim() {
    let player = Player::standing(&default(), 0.);
    let mut mobility = Mobility::default();
    let mut feedback = MotionFeedback::default();
    let dt = 1. / 60.;
    mobility.launch_dive(0.);
    let step = |feedback: &mut MotionFeedback, mobility: &Mobility| {
        feedback.previous = feedback.current;
        feedback.current.dive_view = feedback.dive_view(mobility, dt);
        assert_eq!(feedback.aim_rotation(&player), Quat::IDENTITY);
        feedback.camera(&player, 1.).1
    };
    let mut air = Vec3::ZERO;
    for i in 0..12 {
        mobility.dive.as_mut().unwrap().elapsed = i as f32 * dt;
        air = step(&mut feedback, &mobility);
    }
    assert!(air.z > 1.5 && air.x < 0.);
    mobility.dive = None;
    feedback.dive_impact = Some(0.);
    let impact = step(&mut feedback, &mobility);
    assert!(impact.x > 2. && impact.z < 0.);
    for _ in 0..30 {
        step(&mut feedback, &mobility);
    }
    assert_eq!(feedback.camera(&player, 1.).1, Vec3::ZERO);
}

#[derive(Default)]
struct Recoil {
    view: Vec3,
    velocity: Vec3,
    gun: Vec2,
    gun_velocity: Vec2,
}

impl Recoil {
    fn fire(&mut self, weapon: &WeaponViewMotion, inventory: &WeaponInventory, seed: u32) {
        let mut random = crate::gameplay::random::NativeRandom(seed);
        let mut sample = |[low, high]: [f32; 2]| low.lerp(high, random.high() as f32 / 32768.);
        let view = &weapon.kick[usize::from(inventory.ads == 1.)];
        let scale = if inventory.shots_in_run <= view.reduced_shots && view.reduced_shots != 0 {
            view.reduced_scale
        } else {
            1.
        };
        let mut impulse = Vec2::new(sample(view.view_pitch), sample(view.view_yaw));
        let magnitude = impulse.length();
        if magnitude > 0. && magnitude < view.minimum {
            impulse *= view.minimum / magnitude;
        }
        self.velocity = Vec3::new(-impulse.x.abs(), impulse.y, -0.5 * impulse.y) * scale;
        let gun = &weapon.kick[usize::from(inventory.ads > 0.)];
        self.gun_velocity += Vec2::new(sample(gun.gun_pitch), sample(gun.gun_yaw)) * scale;
    }

    fn advance(
        &mut self,
        weapon: &WeaponViewMotion,
        ads: f32,
        stance: usize,
        attachment: &str,
        dt: f32,
    ) {
        let [hip, aimed] = &weapon.kick;
        let mut center = hip.center;
        if ads > 0.5 {
            center = aimed.center
                * match attachment {
                    "grip" | "acog" => 1.02,
                    "silencer" => 0.98,
                    _ => 1.,
                };
            if stance != 0 {
                center *= weapon.center_stance[stance - 1];
            }
        }
        let acceleration = hip.acceleration.lerp(aimed.acceleration, ads);
        let speed_limit = hip.speed_limit.lerp(aimed.speed_limit, ads).max(0.);
        let decay = hip.speed_decay.lerp(aimed.speed_decay, ads);
        let drag = hip.static_decay.lerp(aimed.static_decay, ads);
        let mut remaining = dt;
        while remaining > 0. {
            let step = remaining.min(0.005);
            remaining -= step;
            for axis in 0..3 {
                let angle = &mut self.view[axis];
                let velocity = &mut self.velocity[axis];
                if *angle != 0. {
                    *velocity -= angle.signum() * center * step;
                }
                let mut delta = *velocity * step;
                if *angle * delta < 0. {
                    delta *= 0.06;
                }
                let next = *angle + delta;
                if next == 0. || *angle * next < 0. || next.abs() > 10. {
                    *angle = if next.abs() > 10. {
                        next.signum() * 10.
                    } else {
                        0.
                    };
                    *velocity = 0.;
                } else {
                    *angle = next;
                }
            }
            for axis in 0..2 {
                let angle = &mut self.gun[axis];
                let velocity = &mut self.gun_velocity[axis];
                if angle.abs() < 0.25 && velocity.abs() < 1. {
                    *angle = 0.;
                    *velocity = 0.;
                    continue;
                }
                let limit = weapon.gun_limit[axis].max(0.);
                *angle += *velocity * step;
                if angle.abs() > limit {
                    *angle = angle.signum() * limit;
                    if *angle * *velocity > 0. {
                        *velocity = 0.;
                    }
                }
                if *angle != 0. {
                    *velocity -= angle.signum() * acceleration * step;
                }
                *velocity -= *velocity * decay * step;
                *velocity =
                    velocity.signum() * (velocity.abs() - drag * step).clamp(0., speed_limit);
            }
        }
    }
}
