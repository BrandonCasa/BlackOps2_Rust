use super::{Action, Choice, ControlSettings, Field, Menu, Page, Row};
use crate::input::{Setting, SettingsMenu::Multiplayer};

pub(super) fn action_name(action: Action) -> &'static str {
    match action {
        Action::Mine => "Scorestreak 1",
        Action::Buildable => "Scorestreak 2",
        Action::Drone => "Scorestreak 3",
        Action::StaffSecondary => "Fire mode / zoom",
        _ => action.label(),
    }
}

impl Menu {
    pub fn options_rows(&self, controls: &ControlSettings) -> Vec<Row> {
        use Setting::*;
        let option = |name: &str, setting| {
            Row::new(name, Choice::Setting(setting)).value(Multiplayer.value(setting, controls))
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
                    Row::new("Multiplayer field of view", Choice::Fov)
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
                    .hint("Adjust how fast you turn when moving the mouse."),
                option("Aim sensitivity", AimSensitivity)
                    .hint("Adjust how fast you turn while aiming down sights."),
                option("Invert mouse Y", Invert)
                    .hint("When enabled, moving the mouse up looks down."),
                option("Aim down sights", Aim)
                    .hint("Hold to aim or press once to toggle your sights."),
                option("Sprint", Sprint).hint("Hold to sprint or press once to start sprinting."),
                option("Crouch", Crouch)
                    .hint("Hold to crouch or press once to toggle your stance."),
            ],
            Page::Bindings => Action::ALL
                .into_iter()
                .filter(|action| !matches!(action, Action::WeaponThree | Action::Restart))
                .map(|action| {
                    Row::new(action_name(action), Choice::Rebind(action))
                        .value(controls.label(action))
                        .hint("Select to rebind. Delete clears a binding. Escape cancels.")
                })
                .collect(),
            Page::Audio => vec![
                option("Master volume", Master).hint("Set the overall volume for all game audio."),
                option("Sound effects", Effects)
                    .hint("Adjust weapon, movement and environmental sounds."),
                option("Music", Music).hint("Adjust music volume where available."),
                option("Dialogue", Dialogue).hint("Adjust spoken dialogue where available."),
                option("Subtitles", Subtitles).hint("Show subtitles for supported dialogue."),
            ],
            _ => unreachable!(),
        }
    }
}
