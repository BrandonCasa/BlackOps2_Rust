use super::{Action, Choice, ControlSettings, Field, Menu, Page, Row};
use crate::input::PressMode;

pub(super) fn action_name(action: Action) -> &'static str {
    match action {
        Action::Mine => "Scorestreak 1",
        Action::Buildable => "Scorestreak 2",
        Action::Drone => "Scorestreak 3",
        _ => action.label(),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Setting {
    Fov,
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

impl Menu {
    pub fn options_rows(&self, controls: &ControlSettings) -> Vec<Row> {
        use Setting::*;
        let option = |name: &str, setting| Row::new(name, Choice::Setting(setting));
        let volume = |name, setting, amount: f32| {
            option(name, setting).value(format!("{:.0}%", amount * 100.))
        };
        let yes = |enabled| if enabled { "On" } else { "Off" };
        let mode = |mode: PressMode| match mode {
            PressMode::Hold => "Hold",
            PressMode::Toggle => "Toggle",
        };
        match self.page {
            Page::Options => {
                let mut rows = vec![
                    Row::open(Page::Controls, "Mouse sensitivity and control preferences."),
                    Row::open(
                        Page::Bindings,
                        "Choose an action and press a key or mouse button.",
                    ),
                    Row::open(Page::Audio, "Adjust volume and subtitle preferences."),
                    option("Multiplayer field of view", Fov)
                        .value(format!("{:.0}°", self.player.fov))
                        .hint(
                            "Adjust the horizontal field of view in multiplayer from 65° to 120°.",
                        ),
                ];
                if !self.in_match {
                    rows.push(
                        Row::new("Player name", Choice::Edit(Field::Name))
                            .value(&self.player.name)
                            .hint("Choose the name other players see in multiplayer matches."),
                    );
                }
                rows
            }
            Page::Controls => vec![
                option("Mouse sensitivity", Sensitivity)
                    .value(format!("{:.2}", controls.sensitivity))
                    .hint("Adjust how fast you turn when moving the mouse."),
                option("Aim sensitivity", AimSensitivity)
                    .value(format!("{:.2}", controls.ads_sensitivity))
                    .hint("Adjust how fast you turn while aiming down sights."),
                option("Invert mouse Y", Invert)
                    .value(yes(controls.invert_mouse_y))
                    .hint("When enabled, moving the mouse up looks down."),
                option("Aim down sights", Aim)
                    .value(mode(controls.aim_mode))
                    .hint("Hold to aim or press once to toggle your sights."),
                option("Sprint", Sprint)
                    .value(mode(controls.sprint_mode))
                    .hint("Hold to sprint or press once to start sprinting."),
                option("Crouch", Crouch)
                    .value(mode(controls.crouch_mode))
                    .hint("Hold to crouch or press once to toggle your stance."),
            ],
            Page::Bindings => Action::ALL
                .into_iter()
                .filter(|action| {
                    !matches!(
                        action,
                        Action::StaffSecondary | Action::WeaponThree | Action::Restart
                    )
                })
                .map(|action| {
                    Row::new(action_name(action), Choice::Rebind(action))
                        .value(controls.label(action))
                        .hint("Select to rebind. Delete clears a binding. Escape cancels.")
                })
                .collect(),
            Page::Audio => vec![
                volume("Master volume", Master, controls.audio.master)
                    .hint("Set the overall volume for all game audio."),
                volume("Sound effects", Effects, controls.audio.effects)
                    .hint("Adjust weapon, movement and environmental sounds."),
                volume("Music", Music, controls.audio.music)
                    .hint("Adjust music volume where available."),
                volume("Dialogue", Dialogue, controls.audio.dialogue)
                    .hint("Adjust spoken dialogue where available."),
                option("Subtitles", Subtitles)
                    .value(yes(controls.audio.subtitles))
                    .hint("Show subtitles for supported dialogue."),
            ],
            _ => unreachable!(),
        }
    }

    pub fn change_setting(
        &mut self,
        setting: Setting,
        step: i32,
        controls: &mut ControlSettings,
    ) -> Result<(), String> {
        use Setting::*;
        let direction = if step < 0 { -1. } else { 1. };
        let amount = |value: f32, min: f32, max: f32| {
            (((value * 20.).round() + direction) / 20.).clamp(min, max)
        };
        let volume = |value: f32| amount(value, 0., 1.);
        let next = |value| match value {
            PressMode::Toggle => PressMode::Hold,
            PressMode::Hold => PressMode::Toggle,
        };
        match setting {
            Fov => {
                self.player.fov = (self.player.fov + 5. * direction).clamp(65., 120.);
                self.save_player();
            }
            Sensitivity => controls.sensitivity = amount(controls.sensitivity, 0.05, 10.),
            AimSensitivity => {
                controls.ads_sensitivity = amount(controls.ads_sensitivity, 0.05, 10.)
            }
            Invert => controls.invert_mouse_y = !controls.invert_mouse_y,
            Aim => controls.aim_mode = next(controls.aim_mode),
            Sprint => controls.sprint_mode = next(controls.sprint_mode),
            Crouch => controls.crouch_mode = next(controls.crouch_mode),
            Master => controls.audio.master = volume(controls.audio.master),
            Effects => controls.audio.effects = volume(controls.audio.effects),
            Music => controls.audio.music = volume(controls.audio.music),
            Dialogue => controls.audio.dialogue = volume(controls.audio.dialogue),
            Subtitles => controls.audio.subtitles = !controls.audio.subtitles,
        }
        Ok(())
    }
}
