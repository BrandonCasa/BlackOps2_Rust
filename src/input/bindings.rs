use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// Keep the array indices, menu order, labels, and default bindings in sync.
macro_rules! actions {
    ($($action:ident => $label:literal, [$($binding:expr),+];)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Action { $($action),+ }

        impl Action {
            pub const ALL: [Self; [$(stringify!($action)),+].len()] = [$(Self::$action),+];

            pub fn label(self) -> &'static str {
                match self { $(Self::$action => $label),+ }
            }

            pub(super) fn defaults() -> BTreeMap<Self, Vec<Binding>> {
                BTreeMap::from([$( (Self::$action, vec![$($binding),+]) ),+])
            }
        }
    };
}

actions! {
    Forward => "Move forward", [Binding::Key(KeyCode::KeyW)];
    Backward => "Move backward", [Binding::Key(KeyCode::KeyS)];
    Left => "Move left", [Binding::Key(KeyCode::KeyA)];
    Right => "Move right", [Binding::Key(KeyCode::KeyD)];
    Sprint => "Sprint", [Binding::Key(KeyCode::ShiftLeft)];
    Crouch => "Crouch", [Binding::Key(KeyCode::KeyC)];
    Prone => "Prone / dive", [Binding::Key(KeyCode::ControlLeft)];
    Jump => "Jump", [Binding::Key(KeyCode::Space)];
    Fire => "Fire", [Binding::Mouse(MouseButton::Left)];
    Aim => "Aim down sights", [Binding::Mouse(MouseButton::Right)];
    Melee => "Melee", [Binding::Key(KeyCode::KeyV)];
    Reload => "Reload", [Binding::Key(KeyCode::KeyR)];
    Interact => "Interact", [Binding::Key(KeyCode::KeyF)];
    CycleWeapon => "Cycle weapon", [Binding::Key(KeyCode::KeyQ), Binding::WheelUp, Binding::WheelDown];
    WeaponOne => "Weapon slot 1", [Binding::Key(KeyCode::Digit1)];
    WeaponTwo => "Weapon slot 2", [Binding::Key(KeyCode::Digit2)];
    WeaponThree => "Weapon slot 3", [Binding::Key(KeyCode::Digit3)];
    Lethal => "Lethal equipment", [Binding::Key(KeyCode::KeyG)];
    Tactical => "Tactical equipment", [Binding::Key(KeyCode::KeyT)];
    Mine => "Claymore", [Binding::Key(KeyCode::Digit4)];
    Scoreboard => "Scoreboard", [Binding::Key(KeyCode::Tab)];
    Pause => "Pause", [Binding::Key(KeyCode::Escape)];
    Restart => "Restart after game over", [Binding::Key(KeyCode::KeyR)];
    Buildable => "Buildable equipment", [Binding::Key(KeyCode::Digit5)];
    StaffSecondary => "Staff secondary mode", [Binding::Key(KeyCode::KeyX)];
    Drone => "Maxis Drone", [Binding::Key(KeyCode::Digit6)];
}

impl Action {
    pub fn accepts_wheel(self) -> bool {
        matches!(
            self,
            Self::Jump
                | Self::Prone
                | Self::Melee
                | Self::Reload
                | Self::CycleWeapon
                | Self::WeaponOne
                | Self::WeaponTwo
                | Self::WeaponThree
        )
    }
    pub fn gameplay(self) -> bool {
        self != Self::Restart
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Binding {
    Key(KeyCode),
    Mouse(MouseButton),
    WheelUp,
    WheelDown,
}
impl Binding {
    pub fn label(self) -> String {
        match self {
            Self::Key(key) => match key {
                KeyCode::ShiftLeft => "Left Shift".into(),
                KeyCode::ShiftRight => "Right Shift".into(),
                KeyCode::ControlLeft => "Left Ctrl".into(),
                KeyCode::ControlRight => "Right Ctrl".into(),
                KeyCode::AltLeft => "Left Alt".into(),
                KeyCode::AltRight => "Right Alt".into(),
                _ => format!("{key:?}")
                    .trim_start_matches("Key")
                    .trim_start_matches("Digit")
                    .to_owned(),
            },
            Self::Mouse(button) => match button {
                MouseButton::Left => "Left mouse".into(),
                MouseButton::Right => "Right mouse".into(),
                MouseButton::Middle => "Middle mouse".into(),
                MouseButton::Back => "Mouse back".into(),
                MouseButton::Forward => "Mouse forward".into(),
                MouseButton::Other(n) => format!("Mouse {n}"),
            },
            Self::WheelUp => "Wheel up".into(),
            Self::WheelDown => "Wheel down".into(),
        }
    }
    pub fn held(self, keys: &ButtonInput<KeyCode>, mouse: &ButtonInput<MouseButton>) -> bool {
        match self {
            Self::Key(key) => keys.pressed(key),
            Self::Mouse(button) => mouse.pressed(button),
            _ => false,
        }
    }
    pub fn just_pressed(
        self,
        keys: &ButtonInput<KeyCode>,
        mouse: &ButtonInput<MouseButton>,
    ) -> bool {
        match self {
            Self::Key(key) => keys.just_pressed(key),
            Self::Mouse(button) => mouse.just_pressed(button),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressMode {
    #[default]
    Hold,
    Toggle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DlssMode {
    #[default]
    Default,
    Off,
    Dlaa,
    Quality,
    Balanced,
    Performance,
    UltraPerformance,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct GraphicsSettings {
    // A missing marker identifies profiles from before the lighting update.
    // Keep this independent of the application version and build.
    #[serde(default)]
    pub(super) graphics_defaults_revision: u32,
    pub renderer: crate::rendering::hybrid::Mode,
    pub dlss: DlssMode,
    pub ray_reconstruction: bool,
    #[serde(deserialize_with = "graphics_toggle")]
    pub contact_shadows: bool,
    #[serde(deserialize_with = "graphics_toggle")]
    pub emissive_lights: bool,
    #[serde(deserialize_with = "bloom_strength")]
    pub bloom_strength: u32,
    #[serde(deserialize_with = "lighting_stability")]
    pub lighting_stability: u32,
    pub neural_preset: u32,
    pub neural_style: u32,
    pub neural_intensity: f32,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            graphics_defaults_revision: 1,
            renderer: crate::rendering::hybrid::Mode::Quality,
            dlss: default(),
            ray_reconstruction: true,
            contact_shadows: true,
            emissive_lights: true,
            bloom_strength: 100,
            lighting_stability: 100,
            neural_preset: 0,
            neural_style: 2,
            neural_intensity: 0.,
        }
    }
}

impl GraphicsSettings {
    pub(super) const BLOOM_STRENGTHS: [u32; 4] = [0, 50, 100, 150];
    pub(super) const LIGHTING_STABILITIES: [u32; 3] = [50, 100, 150];
}

// A bad graphics preference should not discard the player's other settings.
fn graphics_toggle<'de, D: serde::Deserializer<'de>>(input: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(input)?
        .as_bool()
        .unwrap_or(true))
}

fn percentage<'de, D: serde::Deserializer<'de>>(
    input: D,
    options: &[u32],
) -> Result<u32, D::Error> {
    Ok(serde_json::Value::deserialize(input)?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| options.contains(n))
        .unwrap_or(100))
}

fn bloom_strength<'de, D: serde::Deserializer<'de>>(input: D) -> Result<u32, D::Error> {
    percentage(input, &GraphicsSettings::BLOOM_STRENGTHS)
}

fn lighting_stability<'de, D: serde::Deserializer<'de>>(input: D) -> Result<u32, D::Error> {
    percentage(input, &GraphicsSettings::LIGHTING_STABILITIES)
}

#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlSettings {
    pub version: u32,
    pub bindings: BTreeMap<Action, Vec<Binding>>,
    pub sensitivity: f32,
    pub ads_sensitivity: f32,
    pub invert_mouse_y: bool,
    pub aim_mode: PressMode,
    pub crouch_mode: PressMode,
    pub sprint_mode: PressMode,
    pub audio: crate::audio::AudioSettings,
    #[serde(flatten)]
    pub(crate) graphics: GraphicsSettings,
}
impl Default for ControlSettings {
    fn default() -> Self {
        Self {
            version: 2,
            bindings: Action::defaults(),
            sensitivity: 1.,
            ads_sensitivity: 1.,
            invert_mouse_y: false,
            aim_mode: PressMode::Hold,
            crouch_mode: PressMode::Toggle,
            sprint_mode: PressMode::Toggle,
            audio: crate::audio::AudioSettings::default(),
            graphics: default(),
        }
    }
}
impl ControlSettings {
    fn binding_allowed(&self, action: Action, binding: Binding) -> bool {
        match binding {
            Binding::WheelUp | Binding::WheelDown => action.accepts_wheel(),
            Binding::Key(KeyCode::Escape) => action == Action::Pause,
            Binding::Key(
                KeyCode::F1
                | KeyCode::F2
                | KeyCode::F3
                | KeyCode::F4
                | KeyCode::F6
                | KeyCode::F7
                | KeyCode::F8
                | KeyCode::F9
                | KeyCode::F10
                | KeyCode::F11
                | KeyCode::F12
                | KeyCode::Unidentified(_),
            ) => false,
            _ => true,
        }
    }
    pub fn rebind(&mut self, action: Action, binding: Option<Binding>) -> Result<(), String> {
        if let Some(binding) = binding {
            if !self.binding_allowed(action, binding) {
                return Err("That input is reserved or needs a held button.".into());
            }
            if action.gameplay()
                && let Some((other, _)) = self.bindings.iter().find(|(other, bs)| {
                    **other != action && other.gameplay() && bs.contains(&binding)
                })
            {
                return Err(format!(
                    "{} is already assigned to {}.",
                    binding.label(),
                    other.label()
                ));
            }
        }
        self.bindings.insert(action, binding.into_iter().collect());
        Ok(())
    }
    pub fn label(&self, action: Action) -> String {
        let labels = self.bindings[&action]
            .iter()
            .map(|b| b.label())
            .collect::<Vec<_>>();
        if labels.is_empty() {
            "Unbound".into()
        } else {
            labels.join(" / ")
        }
    }
    pub fn just_pressed(
        &self,
        action: Action,
        keys: &ButtonInput<KeyCode>,
        mouse: &ButtonInput<MouseButton>,
    ) -> bool {
        self.bindings[&action]
            .iter()
            .any(|b| b.just_pressed(keys, mouse))
    }
    pub fn mode(&self, action: Action) -> PressMode {
        match action {
            Action::Aim => self.aim_mode,
            Action::Crouch => self.crouch_mode,
            Action::Sprint => self.sprint_mode,
            _ => PressMode::Hold,
        }
    }
}
