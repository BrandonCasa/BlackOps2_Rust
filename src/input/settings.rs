use super::ControlSettings;
use bevy::prelude::*;
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Resource)]
pub struct SettingsStore {
    pub path: Option<PathBuf>,
    pub error: Option<String>,
    pub loaded: bool,
    pub(crate) force_save: bool,
    saved: ControlSettings,
}
impl SettingsStore {
    pub fn load(path: Option<PathBuf>) -> (ControlSettings, Self) {
        let existed = path.as_deref().is_some_and(Path::is_file);
        let result = path.as_deref().map(read).transpose();
        let (settings, loaded, error) = match result {
            Ok(Some(settings)) => (settings, existed, None),
            Ok(None) => (
                ControlSettings::default(),
                false,
                Some("Local settings directory is unavailable.".into()),
            ),
            Err(error) => (ControlSettings::default(), false, Some(error)),
        };
        let store = Self {
            path,
            error,
            loaded,
            force_save: false,
            saved: settings.clone(),
        };
        (settings, store)
    }
}
pub fn local_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|root| root.join("Origins/settings.json"))
}
pub fn read(path: &Path) -> Result<ControlSettings, String> {
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ControlSettings::default()),
        Err(e) => return Err(format!("Cannot read settings: {e}")),
        _ => {}
    }
    let mut settings: ControlSettings = serde_json::from_slice(
        &std::fs::read(path).map_err(|e| format!("Cannot read settings: {e}"))?,
    )
    .map_err(|e| format!("Invalid settings: {e}"))?;
    let defaults = ControlSettings::default();
    if settings.version < 2 {
        // Upgrade only the old stock movement layout; user remaps keep their meaning.
        use super::{Action, Binding, PressMode};
        if settings.bindings.get(&Action::Crouch) == Some(&vec![Binding::Key(KeyCode::ControlLeft)])
            && settings.bindings.get(&Action::Prone) == Some(&vec![Binding::Key(KeyCode::KeyZ)])
            && !settings
                .bindings
                .values()
                .any(|bindings| bindings.contains(&Binding::Key(KeyCode::KeyC)))
        {
            for action in [Action::Crouch, Action::Prone] {
                settings
                    .bindings
                    .insert(action, defaults.bindings[&action].clone());
            }
            if settings.sprint_mode == PressMode::Hold {
                settings.sprint_mode = PressMode::Toggle;
            }
            if settings.crouch_mode == PressMode::Hold {
                settings.crouch_mode = PressMode::Toggle;
            }
        }
        settings.version = 2;
    }
    // A supplied bindings map replaces the entire serde default. Keep explicit
    // empty lists, but make every action safe to look up after migration.
    for (action, mut bindings) in defaults.bindings {
        if settings.bindings.contains_key(&action) {
            continue;
        }
        bindings.retain(|binding| {
            action == super::Action::Restart
                || !settings.bindings.iter().any(|(other, owned)| {
                    *other != super::Action::Restart && owned.contains(binding)
                })
        });
        settings.bindings.insert(action, bindings);
    }
    Ok(settings)
}
pub fn write(path: &Path, settings: &ControlSettings) -> Result<(), String> {
    let parent = path.parent().ok_or("Settings path has no parent.")?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Cannot create settings directory: {e}"))?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(&serde_json::to_vec_pretty(settings)?)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(|e| format!("Cannot save settings: {e}"))
}
pub(super) fn save(settings: Res<ControlSettings>, mut store: ResMut<SettingsStore>) {
    if !store.force_save && (!settings.is_changed() || *settings == store.saved) {
        return;
    }
    store.force_save = false;
    let Some(path) = &store.path else {
        return;
    };
    match write(path, &settings) {
        Ok(()) => {
            store.saved = settings.clone();
            store.error = None;
        }
        Err(error) => {
            warn!("{error}");
            store.error = Some(error);
        }
    }
}

pub(super) fn apply_audio(
    settings: Res<ControlSettings>,
    mut audio: ResMut<crate::audio::AudioSettings>,
) {
    *audio = settings.audio.clone();
}
pub(super) fn capture_audio(
    audio: Res<crate::audio::AudioSettings>,
    mut settings: ResMut<ControlSettings>,
) {
    if audio.is_changed() && *audio != settings.audio {
        settings.audio = audio.clone();
    }
}

#[test]
fn partial_bindings_preserve_custom_keys_and_explicit_unbinds() {
    use super::{Action, Binding};
    let path = std::env::temp_dir().join(format!("origins-partial-{}.json", std::process::id()));
    let mut settings = ControlSettings::default();
    settings.bindings.clear();
    settings
        .rebind(Action::Fire, Some(Binding::Key(KeyCode::KeyW)))
        .unwrap();
    settings.rebind(Action::Jump, None).unwrap();
    write(&path, &settings).unwrap();
    let loaded = read(&path).unwrap();
    std::fs::remove_file(path).unwrap();

    assert_eq!(loaded.bindings.len(), Action::ALL.len());
    assert_eq!(
        loaded.bindings[&Action::Fire],
        settings.bindings[&Action::Fire]
    );
    assert!(loaded.bindings[&Action::Forward].is_empty());
    assert!(loaded.bindings[&Action::Jump].is_empty());
    for action in [Action::Pause, Action::Restart, Action::Reload] {
        assert_eq!(
            loaded.bindings[&action],
            ControlSettings::default().bindings[&action]
        );
    }
}
