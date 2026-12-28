use super::{
    arsenal::Loadout,
    network::MAX_NAME,
    rules::{Profile, default_streaks, valid_streaks},
};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path};

pub(super) const MAX_CLASS_NAME: usize = 18;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct PlayerFile {
    pub name: String,
    pub profile: Profile,
    pub classes: Vec<Loadout>,
    pub class_names: Vec<String>,
    pub selected: usize,
    pub streaks: [String; 3],
    pub fov: f32,
}

impl Default for PlayerFile {
    fn default() -> Self {
        let classes = Loadout::presets();
        Self {
            name: "Player".into(),
            profile: Profile::default(),
            class_names: (1..=classes.len()).map(|i| format!("Custom {i}")).collect(),
            classes,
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
            || file.classes.len() != Loadout::presets().len()
            || file.class_names.len() != file.classes.len()
            || file.class_names.iter().any(|name| {
                name.trim().is_empty()
                    || name.chars().count() > MAX_CLASS_NAME
                    || name.chars().any(char::is_control)
            })
            || !valid_streaks(&file.streaks)
            || !(65.0..=120.0).contains(&file.fov)
            || file.name.trim().is_empty()
            || file.name.chars().count() > MAX_NAME
            || file.name.chars().any(char::is_control)
        {
            return Err("Invalid multiplayer profile settings".into());
        }
        for class in &file.classes {
            class.validate()?;
        }
        Ok(file)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().ok_or("Missing multiplayer save directory")?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| -> std::io::Result<()> {
            fs::create_dir_all(parent)?;
            let mut file = fs::File::create(&temporary)?;
            serde_json::to_writer_pretty(&mut file, self)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result.map_err(|e| format!("Cannot save multiplayer profile: {e}"))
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
        file.selected = file.classes.len();
        file.save(&path).unwrap();
        assert!(PlayerFile::read(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
