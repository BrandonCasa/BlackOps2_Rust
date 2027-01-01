//! Options shared by the Zombies pause menu and multiplayer front end.
use super::{ControlSettings, PressMode};
use crate::{assets::Tuning, weapons::SightZoom};
use bevy::prelude::*;

impl ControlSettings {
    // Scripted aiming inverts this exact scale to produce mouse deltas.
    pub(crate) fn mouse_scale(&self, tuning: &Tuning, zoom: SightZoom) -> Vec2 {
        let hip = tuning.mouse_sensitivity * self.sensitivity;
        // MP 004714f0 / ZM 006993e0 divide the current half-angle tangent
        // by the configured hip tangent, including during the zoom window.
        let gain = 1_f32.lerp(self.ads_sensitivity, zoom.progress);
        let scale = (hip * zoom.tangent_ratio * gain).max(f32::MIN_POSITIVE);
        Vec2::new(scale, if self.invert_mouse_y { -scale } else { scale })
    }

    pub(crate) fn turn(
        &self,
        tuning: &Tuning,
        zoom: SightZoom,
        (mouse, stick): (Vec2, &mut super::gamepad::StickLook),
        yaw: f32,
        pitch: f32,
    ) -> (f32, f32) {
        let sensitivity = self.sensitivity * 1_f32.lerp(self.ads_sensitivity, zoom.ads);
        let mut pad = stick.delta(zoom, sensitivity);
        if self.invert_mouse_y {
            pad.y = -pad.y;
        }
        let next = Vec2::new(yaw, pitch) - mouse * self.mouse_scale(tuning, zoom) - pad;
        let limit = 85_f32.to_radians();
        if next.is_finite() {
            (next.x, next.y.clamp(-limit, limit))
        } else {
            (yaw, pitch)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    Sensitivity,
    AimSensitivity,
    Invert,
    Aim,
    Sprint,
    Crouch,
    Master,
    Effects,
    Music,
    Dialogue,
    Subtitles,
}

// Keep each menu's existing mouse increments, formatting and gain rounding.
#[derive(Clone, Copy)]
pub(crate) enum SettingsMenu {
    Pause,
    Multiplayer,
}

impl SettingsMenu {
    pub(crate) fn value(self, setting: Setting, controls: &ControlSettings) -> String {
        use Setting::*;
        let sensitivity = |value: f32| match self {
            Self::Pause => format!("{value:.1}x"),
            Self::Multiplayer => format!("{value:.2}"),
        };
        let gain = |v: f32| format!("{:.0}%", v * 100.);
        let mode = |m| {
            if m == PressMode::Hold {
                "Hold"
            } else {
                "Toggle"
            }
        };
        let toggle = |on| if on { "On" } else { "Off" };
        match setting {
            Sensitivity => sensitivity(controls.sensitivity),
            AimSensitivity => sensitivity(controls.ads_sensitivity),
            Invert => toggle(controls.invert_mouse_y).into(),
            Aim => mode(controls.aim_mode).into(),
            Sprint => mode(controls.sprint_mode).into(),
            Crouch => mode(controls.crouch_mode).into(),
            Master => gain(controls.audio.master),
            Effects => gain(controls.audio.effects),
            Music => gain(controls.audio.music),
            Dialogue => gain(controls.audio.dialogue),
            Subtitles => toggle(controls.audio.subtitles).into(),
        }
    }

    pub(crate) fn adjust(self, setting: Setting, controls: &mut ControlSettings, direction: f32) {
        use Setting::*;
        let sensitivity = |value: &mut f32| {
            let steps = match self {
                Self::Pause => 10.,
                Self::Multiplayer => 20.,
            };
            *value = ((*value * steps).round() + direction).clamp(1., steps * 10.) / steps;
        };
        let volume = |gain: &mut f32| {
            *gain = match self {
                Self::Pause => *gain + direction * 0.05,
                Self::Multiplayer => ((*gain * 20.).round() + direction) / 20.,
            }
            .clamp(0., 1.);
        };
        let toggle = |mode: &mut PressMode| {
            *mode = match *mode {
                PressMode::Hold => PressMode::Toggle,
                PressMode::Toggle => PressMode::Hold,
            };
        };
        match setting {
            Sensitivity => sensitivity(&mut controls.sensitivity),
            AimSensitivity => sensitivity(&mut controls.ads_sensitivity),
            Invert => controls.invert_mouse_y = !controls.invert_mouse_y,
            Aim => toggle(&mut controls.aim_mode),
            Sprint => toggle(&mut controls.sprint_mode),
            Crouch => toggle(&mut controls.crouch_mode),
            Master => volume(&mut controls.audio.master),
            Effects => volume(&mut controls.audio.effects),
            Music => volume(&mut controls.audio.music),
            Dialogue => volume(&mut controls.audio.dialogue),
            Subtitles => controls.audio.subtitles = !controls.audio.subtitles,
        }
    }
}

#[test]
fn mouse_and_scripted_turns_agree_through_aim_and_inversion() {
    let tuning = Tuning::default();
    for invert_mouse_y in [false, true] {
        let controls = ControlSettings {
            sensitivity: 1.37,
            ads_sensitivity: 0.05,
            invert_mouse_y,
            ..default()
        };
        let mut pad = default();
        for i in 0..=60 {
            let ads = i as f32 / 60.;
            let zoom = SightZoom {
                progress: ads,
                tangent_ratio: 1_f32.lerp(0.15, ads),
                ..SightZoom::hip(55.)
            };
            let scale = controls.mouse_scale(&tuning, zoom);
            assert_eq!(scale.y.is_sign_negative(), invert_mouse_y);
            assert!(scale.x > 0.);
            let desired = Vec2::new(0.025, -0.01);
            let (yaw, pitch) = controls.turn(&tuning, zoom, (-desired / scale, &mut pad), 0., 0.);
            assert!(Vec2::new(yaw, pitch).abs_diff_eq(desired, 1e-7));
        }
        let hip = SightZoom::hip(55.);
        let (_, pitch) = controls.turn(&tuning, hip, (Vec2::splat(50000.), &mut pad), 0., 0.);
        assert_eq!(pitch.abs(), 85_f32.to_radians());
        assert_eq!(
            controls.turn(&tuning, hip, (Vec2::NAN, &mut pad), 1., -0.5),
            (1., -0.5)
        );
    }
}

#[test]
fn menus_preserve_distinct_mouse_steps_and_exact_volume_bounds() {
    for (menu, expected) in [
        (SettingsMenu::Pause, "1.1x"),
        (SettingsMenu::Multiplayer, "1.05"),
    ] {
        let mut controls = ControlSettings::default();
        menu.adjust(Setting::Sensitivity, &mut controls, 1.);
        assert_eq!(menu.value(Setting::Sensitivity, &controls), expected);
        for _ in 0..25 {
            menu.adjust(Setting::Effects, &mut controls, -1.);
        }
        assert_eq!(controls.audio.effects, 0.);
        assert_eq!(controls.audio.master, 1.);
        menu.adjust(Setting::Sprint, &mut controls, -1.);
        assert_eq!(controls.sprint_mode, PressMode::Hold);
    }
}
