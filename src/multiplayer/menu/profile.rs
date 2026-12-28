use super::{
    arsenal::Loadout,
    network::{MAX_NAME, valid_name},
    rules::{Profile, default_streaks, valid_streaks},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

pub(super) const MAX_CLASS_NAME: usize = 18;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct PlayerFile {
    pub name: String,
    pub profile: Profile,
    pub classes: [Loadout; Loadout::CLASS_COUNT],
    pub class_names: [String; Loadout::CLASS_COUNT],
    pub selected: usize,
    pub streaks: [String; 3],
    pub fov: f32,
}

impl Default for PlayerFile {
    fn default() -> Self {
        Self {
            name: "Player".into(),
            profile: Profile::default(),
            class_names: std::array::from_fn(|i| format!("Custom {}", i + 1)),
            classes: Loadout::presets(),
            selected: 0,
            streaks: default_streaks(),
            fov: 90.,
        }
    }
}

impl PlayerFile {
    pub fn current(&self) -> &Loadout {
        &self.classes[self.selected]
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("Cannot read multiplayer profile: {e}")),
        };
        let file: Self = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Invalid multiplayer profile: {e}"))?;
        if file.selected >= file.classes.len()
            || file
                .class_names
                .iter()
                .any(|name| !valid_name(name, MAX_CLASS_NAME))
            || !valid_streaks(&file.streaks)
            || !(65.0..=120.0).contains(&file.fov)
            || !valid_name(&file.name, MAX_NAME)
        {
            return Err("Invalid multiplayer profile settings".into());
        }
        for class in &file.classes {
            class.validate()?;
        }
        Ok(file)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        crate::input::settings::write_json(path, self)
            .map_err(|e| format!("Cannot save multiplayer profile: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplayer_save_round_trips_classes_and_rejects_invalid_selection() {
        let path = std::env::temp_dir().join(format!("mp-profile-{}.json", std::process::id()));
        let mut file = PlayerFile {
            selected: 2,
            name: "Guest 2".into(),
            ..PlayerFile::default()
        };
        file.save(&path).unwrap();
        let saved = PlayerFile::read(&path).unwrap();
        assert_eq!(saved.name, "Guest 2");
        assert_eq!(saved.selected, 2);
        assert_eq!(saved.current(), file.current());
        assert_eq!(saved.streaks, file.streaks);
        let mut previous = serde_json::to_value(&file).unwrap();
        previous.as_object_mut().unwrap().remove("class_names");
        fs::write(&path, serde_json::to_vec(&previous).unwrap()).unwrap();
        let upgraded = PlayerFile::read(&path).unwrap();
        assert_eq!(upgraded.class_names[2], "Custom 3");
        assert_eq!(upgraded.current(), saved.current());
        previous["classes"].as_array_mut().unwrap().pop();
        fs::write(&path, serde_json::to_vec(&previous).unwrap()).unwrap();
        assert!(PlayerFile::read(&path).is_err());
        file.selected = file.classes.len();
        file.save(&path).unwrap();
        assert!(PlayerFile::read(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
