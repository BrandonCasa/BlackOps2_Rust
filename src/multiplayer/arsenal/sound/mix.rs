//! Gain for each weapon layer. PlaybackSettings is read once by Bevy when the
//! audio device starts a voice. Subsequent changes must go to the live sink.
use super::{ControlSettings, Library, Variation};
use crate::audio::{Alias, SoundCurve};
use bevy::{audio::Volume, prelude::*};
use std::{collections::HashMap, sync::Arc};

pub(super) type Curves = Arc<[SoundCurve; 2]>;

// The compact arsenal manifest carries distance bounds but omits the native
// curves. These three aliases in the optional shared catalog cover its normal,
// close-report and distant-report profiles. Only the curves are shared.
pub(super) const PROFILES: [&str; 3] = [
    "wpn_generic_dryfire_npc",
    "wpn_870mcs_fire_npc",
    "wpn_870mcs_npc_dist",
];

#[derive(Clone, Copy, PartialEq)]
enum Band {
    Normal,
    Close,
    Distant,
}

impl Band {
    fn for_layer(alias: &str, [near, far]: [f32; 2]) -> Self {
        if near > 0. && near == far {
            Self::Close
        } else if near > 0. && alias.split('_').any(|part| part == "dist") {
            Self::Distant
        } else {
            Self::Normal
        }
    }
}

pub(super) fn bind_profiles(library: &mut Library, aliases: &mut HashMap<String, Alias>) {
    let profiles = PROFILES.map(|name| {
        let layer = aliases
            .remove(name)?
            .native
            .into_iter()
            .find(|l| l.spatial)?;
        Some(Arc::new(layer.curves))
    });
    for (name, rows) in &mut library.sounds {
        for row in rows {
            row.curves = profiles[Band::for_layer(name, row.distance) as usize].clone();
        }
    }
}

// A standalone MP installation has no shared bank. Preserve both ends of
// each range and crossfade the close and distant reports at the near boundary.
fn fallback(distance: f32, [near, far]: [f32; 2], band: Band) -> f32 {
    if band != Band::Normal && distance <= near {
        let blend = ((distance / near - 0.3) / 0.7).clamp(0., 1.);
        return if band == Band::Close {
            1. - blend
        } else {
            blend
        };
    }
    if distance <= near {
        return 1.;
    }
    if distance >= far {
        return 0.;
    }
    (1. - (distance - near) / (far - near)) / (1. + (distance - near) * 0.07)
}

#[derive(Clone, Copy)]
pub(super) enum Emitter {
    Local,
    // Reports, tails and footsteps stay where they were produced.
    Position(Vec3),
    // Sustained fire follows the same pawn for the life of the loop.
    Follow(Entity),
}

#[derive(Clone)]
pub(super) struct Voice {
    pub emitter: Emitter,
    pub gain: f32,
    pub range: [f32; 2],
    curves: Option<Curves>,
    band: Band,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "dev-tools", derive(serde::Serialize))]
pub(super) struct Sample {
    #[cfg(feature = "dev-tools")]
    pub distance: Option<f32>,
    #[cfg(feature = "dev-tools")]
    pub attenuation: f32,
    #[cfg(feature = "dev-tools")]
    pub effects: f32,
    pub master: f32,
    pub gain: f32,
}

impl Voice {
    pub fn new(name: &str, layer: &Variation, emitter: Emitter) -> Self {
        Self {
            emitter,
            gain: layer.gain,
            range: layer.distance,
            curves: layer.curves.clone(),
            band: Band::for_layer(name, layer.distance),
        }
    }

    pub fn sample(
        &self,
        listener: Option<Vec3>,
        position: impl Fn(Entity) -> Option<Vec3>,
        controls: Option<&ControlSettings>,
    ) -> Sample {
        let distance = match self.emitter {
            Emitter::Local => Some(0.),
            Emitter::Position(origin) => listener.map(|p| p.distance(origin)),
            Emitter::Follow(owner) => listener.zip(position(owner)).map(|(a, b)| a.distance(b)),
        }
        .filter(|d| d.is_finite());
        let [near, far] = self.range;
        let attenuation = match distance {
            None => 0.,
            Some(_) if matches!(self.emitter, Emitter::Local) || far <= 0. => 1.,
            Some(d) if d >= far => 0.,
            Some(d) => match &self.curves {
                Some(curves) => SoundCurve::falloff(curves, d, near, far),
                None => fallback(d, self.range, self.band),
            },
        };
        let effects = controls.map_or(1., |c| c.audio.effects);
        let master = controls.map_or(1., |c| c.audio.master);
        Sample {
            #[cfg(feature = "dev-tools")]
            distance,
            #[cfg(feature = "dev-tools")]
            attenuation,
            #[cfg(feature = "dev-tools")]
            effects,
            master,
            gain: self.gain * effects * attenuation,
        }
    }
}

impl Sample {
    pub fn apply(&self, settings: &mut PlaybackSettings, sink: Option<&mut AudioSink>) {
        if let Some(sink) = sink {
            // GlobalVolume is applied only when Bevy creates the sink.
            let volume = self.gain * self.master;
            if sink.volume().to_linear() != volume {
                sink.set_volume(Volume::Linear(volume));
            }
        } else if settings.volume.to_linear() != self.gain {
            settings.volume = Volume::Linear(self.gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(name: &str, range: [f32; 2], emitter: Emitter) -> Voice {
        Voice {
            emitter,
            gain: 1.,
            range,
            band: Band::for_layer(name, range),
            curves: None,
        }
    }

    #[test]
    fn distance_gain_respects_the_source_range() {
        let v = voice("fx", [5., 15.], Emitter::Position(Vec3::ZERO));
        let level = |d: f32| v.sample(Some(Vec3::X * d), |_| None, None).gain;
        assert_eq!(level(5.), 1.);
        assert_eq!(level(15.), 0.);
        assert_eq!(level(30.), 0.);
        assert!(level(6.) > level(12.));
        assert_eq!(level(f32::NAN), 0.);
        assert_eq!(v.sample(None, |_| None, None).gain, 0.);
    }

    #[test]
    fn close_reports_cut_off_while_their_distant_layer_rises_and_falls() {
        let origin = Emitter::Position(Vec3::ZERO);
        let close = voice("wpn_fire_npc", [10., 10.], origin);
        let distant = voice("wpn_fire_dist_npc", [10., 30.], origin);
        let level =
            |d: f32| [&close, &distant].map(|v| v.sample(Some(Vec3::X * d), |_| None, None).gain);
        assert_eq!(level(0.), [1., 0.]);
        assert_eq!(level(2.), [1., 0.]);
        assert!(level(5.)[0] > level(8.)[0]);
        assert!(level(5.)[1] < level(8.)[1]);
        assert_eq!(level(10.), [0., 1.]);
        assert!(level(20.)[1] < 1.);
        assert_eq!(level(30.), [0., 0.]);
    }

    #[test]
    fn available_native_profile_takes_priority_over_standalone_fallback() {
        let mut v = voice("test", [10., 20.], Emitter::Position(Vec3::ZERO));
        let curve = |value| SoundCurve([[0., value]; 8]);
        v.curves = Some(Arc::new([curve(0.3), curve(0.7)]));
        assert_eq!(v.sample(Some(Vec3::X * 5.), |_| None, None).gain, 0.7);
        assert_eq!(v.sample(Some(Vec3::X * 15.), |_| None, None).gain, 0.3);
        assert_eq!(v.sample(Some(Vec3::X * 20.), |_| None, None).gain, 0.);
    }

    #[test]
    fn pending_gain_and_live_sink_apply_master_exactly_once_across_mute() {
        let mut controls = ControlSettings::default();
        controls.audio.master = 0.25;
        controls.audio.effects = 0.5;
        let mut v = voice("local", [0., 10.], Emitter::Local);
        v.gain = 0.5;
        let mut settings = PlaybackSettings::LOOP;
        v.sample(None, |_| None, Some(&controls))
            .apply(&mut settings, None);
        assert_eq!(settings.volume.to_linear(), 0.25);
        // Rodio's detached queue uses the real player without opening a device.
        let (player, _queue) = rodio::Player::new();
        let mut sink = AudioSink::new(player);
        for (master, effects, expected) in [
            (0.25, 0.5, 0.0625),
            (0., 0.5, 0.),
            (0.5, 0., 0.),
            (0.5, 1., 0.25),
            (1., 1., 0.5),
        ] {
            controls.audio.master = master;
            controls.audio.effects = effects;
            let level = v.sample(None, |_| None, Some(&controls));
            level.apply(&mut settings, Some(&mut sink));
            assert_eq!(sink.volume().to_linear(), expected);
        }
    }

    #[test]
    fn sustained_fire_tracks_both_endpoints_but_a_tail_stays_at_the_shot() {
        let owner = Entity::PLACEHOLDER;
        let looped = voice("report", [2., 10.], Emitter::Follow(owner));
        let tail = voice("tail", [2., 10.], Emitter::Position(Vec3::ZERO));
        let (player, _queue) = rodio::Player::new();
        let mut sink = AudioSink::new(player);
        let mut settings = PlaybackSettings::LOOP;
        for (listener, actor, expected, tail_gain) in [
            (0., Some(15.), 0., 1.),
            (0., Some(1.), 1., 1.),
            (12., Some(1.), 0., 0.),
            (12., Some(13.), 1., 0.),
            (12., None, 0., 0.),
        ] {
            let position = |entity| {
                assert_eq!(entity, owner);
                actor.map(|x: f32| Vec3::X * x)
            };
            let camera = Some(Vec3::X * listener);
            let sample = looped.sample(camera, position, None);
            sample.apply(&mut settings, Some(&mut sink));
            assert_eq!(sink.volume().to_linear(), expected);
            assert_eq!(tail.sample(camera, position, None).gain, tail_gain);
        }
    }
}
