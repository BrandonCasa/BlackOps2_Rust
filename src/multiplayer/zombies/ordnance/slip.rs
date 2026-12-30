//! Carry the victim's approach velocity through a single slip and recovery.
//! A survivor can kite the same walker across another patch after it leaves.
use super::*;
use crate::multiplayer::zombies::Walker;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::multiplayer::zombies) enum SlidePose {
    Walk,
    Run,
    Sprint,
    Recover,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(in crate::multiplayer::zombies) struct Slide {
    pose: SlidePose,
    remaining: f32,
    velocity: Vec3,
}

impl Slide {
    pub(in crate::multiplayer::zombies) fn valid(self) -> bool {
        self.velocity.is_finite() && (0. ..=4.).contains(&self.remaining)
    }

    pub(in crate::multiplayer::zombies) fn phase(self) -> Option<SlidePose> {
        (self.remaining > 0.).then_some(self.pose)
    }

    #[cfg(feature = "dev-tools")]
    pub(in crate::multiplayer::zombies) fn label(self) -> Option<&'static str> {
        self.phase().map(|p| {
            if p == SlidePose::Recover {
                "recover"
            } else {
                "slide"
            }
        })
    }

    pub(in crate::multiplayer::zombies) fn step(
        walker: &mut Walker,
        heading: Vec3,
        wet: bool,
        game: &GameDefinition,
        dt: f32,
    ) -> Option<Vec3> {
        if walker.slide.is_none() && wet {
            // Frame counts from Die Rise's 30 Hz movement tracks. The
            // dedicated simulation does not load graphical clip assets.
            let pace = walker.speed / game.tuning.zombie_speed.max(0.01);
            let (pose, frames) = if pace > 2.75 {
                (SlidePose::Sprint, 75.)
            } else if pace > 1.5 {
                (SlidePose::Run, 91.)
            } else {
                (SlidePose::Walk, 98.)
            };
            let speed = if walker.attack > 0. { 0. } else { walker.speed };
            walker.attack = 0.;
            walker.slide = Some(Self {
                pose,
                remaining: frames / 30.,
                velocity: heading * speed,
            });
        }
        let slide = walker.slide.as_mut()?;
        slide.remaining = (slide.remaining - dt).max(0.);
        if slide.remaining == 0. {
            if slide.pose == SlidePose::Recover {
                if !wet {
                    walker.slide = None;
                }
                return None;
            }
            slide.pose = SlidePose::Recover;
            slide.remaining = 23. / 30.;
            slide.velocity = Vec3::ZERO;
        }
        let velocity = slide.velocity;
        slide.velocity = game.tuning.physics.velocity(
            velocity,
            Vec3::ZERO,
            Some(Vec3::Y),
            false,
            false,
            true,
            false,
            dt,
        );
        Some(velocity)
    }
}
