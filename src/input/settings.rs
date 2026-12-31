use super::ControlSettings;
use bevy::prelude::*;
use std::path::{Path, PathBuf};

#[derive(Resource)]
pub struct SettingsStore {
    pub path: Option<PathBuf>,
    pub error: Option<String>,
    pub loaded: bool,
    pub(crate) force_save: bool,
    last: ControlSettings,
}
impl SettingsStore {
    pub fn load(path: Option<PathBuf>) -> (ControlSettings, Self) {
        let result = path
            .as_deref()
            .ok_or_else(|| "Local settings directory is unavailable.".to_owned())
            .and_then(load_existing);
        let loaded = matches!(result, Ok(Some(_)));
        let (settings, error) = match result {
            Ok(settings) => (settings.unwrap_or_default(), None),
            Err(error) => (ControlSettings::default(), Some(error)),
        };
        let store = Self {
            // Keep a file we could not read intact, even if the user changes
            // a setting while playing with the fallback controls.
            path: path.filter(|_| error.is_none()),
            error,
            loaded,
            force_save: false,
            last: settings.clone(),
        };
        (settings, store)
    }

    pub(crate) fn save_changes(&mut self, settings: &ControlSettings) -> Option<String> {
        if !std::mem::take(&mut self.force_save) && *settings == self.last {
            return None;
        }
        self.last.clone_from(settings);
        if let Some(path) = &self.path {
            self.error = write(path, settings).err();
        }
        self.error.clone()
    }
}

pub(crate) fn install(app: &mut App, path: Option<PathBuf>) {
    let world = app.world_mut();
    if world.contains_resource::<ControlSettings>() && world.contains_resource::<SettingsStore>() {
        return;
    }
    let (settings, store) = SettingsStore::load(path);
    if let Some(error) = &store.error {
        warn!("{error}");
    }
    world.get_resource_or_insert_with(|| settings);
    world.get_resource_or_insert_with(|| store);
}

pub fn local_path() -> Option<PathBuf> {
    crate::persistence::local_path("settings.json")
}

pub fn read(path: &Path) -> Result<ControlSettings, String> {
    Ok(load_existing(path)?.unwrap_or_default())
}

fn load_existing(path: &Path) -> Result<Option<ControlSettings>, String> {
    let Some(mut settings) = crate::persistence::read::<ControlSettings>(path)
        .map_err(|e| format!("Cannot read settings: {e}"))?
    else {
        return Ok(None);
    };
    if [settings.sensitivity, settings.ads_sensitivity]
        .iter()
        .any(|value| !value.is_normal() || *value <= 0.)
    {
        return Err("Invalid mouse sensitivity".into());
    }
    // The user master is applied after the mixer's peak guard.
    let audio = &mut settings.audio;
    for gain in [
        &mut audio.master,
        &mut audio.effects,
        &mut audio.music,
        &mut audio.dialogue,
    ] {
        *gain = gain.clamp(0., 1.);
    }
    if settings.version >= 2 && settings.bindings.len() == super::Action::ALL.len() {
        return Ok(Some(settings));
    }
    let defaults = super::Action::defaults();
    if settings.version < 2 {
        use super::{Action, Binding, PressMode};
        if settings.bindings.get(&Action::Crouch) == Some(&vec![Binding::Key(KeyCode::ControlLeft)])
            && settings.bindings.get(&Action::Prone) == Some(&vec![Binding::Key(KeyCode::KeyZ)])
            && !settings
                .bindings
                .values()
                .any(|bindings| bindings.contains(&Binding::Key(KeyCode::KeyC)))
        {
            for action in [Action::Crouch, Action::Prone] {
                settings.bindings.insert(action, defaults[&action].clone());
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
    // An explicit empty list means the user unbound the action.
    for (action, mut bindings) in defaults {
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
    Ok(Some(settings))
}
pub fn write(path: &Path, settings: &ControlSettings) -> Result<(), String> {
    crate::persistence::write(path, settings).map_err(|e| format!("Cannot save settings: {e}"))
}

pub(super) fn save(settings: Res<ControlSettings>, mut store: ResMut<SettingsStore>) {
    if (store.force_save || settings.is_changed())
        && let Some(error) = store.save_changes(&settings)
    {
        warn!("{error}");
    }
}

#[test]
fn graphics_defaults_preserve_saved_renderer_and_round_trip_live_controls() {
    use crate::rendering::hybrid::Mode;

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.json");
    let fresh = read(&path).unwrap().graphics;
    assert_eq!(fresh.renderer, Mode::Quality);
    assert_eq!(Mode::default(), Mode::Original);
    assert_eq!(fresh.dlss, super::DlssMode::Default);
    assert!(fresh.ray_reconstruction && fresh.contact_shadows && fresh.emissive_lights);
    assert_eq!((fresh.bloom_strength, fresh.lighting_stability), (100, 100));

    std::fs::write(
        &path,
        br#"{"renderer":"original","dlss":"off","ray_reconstruction":false,"neural_intensity":0.42}"#,
    )
    .unwrap();
    let mut saved = read(&path).unwrap();
    assert_eq!(saved.graphics.renderer, Mode::Original);
    assert_eq!(saved.graphics.dlss, super::DlssMode::Off);
    assert!(!saved.graphics.ray_reconstruction);
    assert_eq!(saved.graphics.neural_intensity, 0.42);
    assert!(saved.graphics.contact_shadows && saved.graphics.emissive_lights);
    assert_eq!(saved.graphics.bloom_strength, 100);
    assert_eq!(saved.graphics.lighting_stability, 100);
    saved.graphics.contact_shadows = false;
    saved.graphics.emissive_lights = false;
    saved.graphics.bloom_strength = 0;
    saved.graphics.lighting_stability = 150;
    write(&path, &saved).unwrap();
    assert_eq!(read(&path).unwrap(), saved);
}

#[test]
fn invalid_lighting_values_recover_individually() {
    for invalid in [
        r#"{"bloom_strength":-1,"lighting_stability":0,"emissive_lights":false}"#,
        r#"{"bloom_strength":151,"lighting_stability":75,"emissive_lights":false}"#,
        r#"{"bloom_strength":"off","lighting_stability":null,"contact_shadows":0,"emissive_lights":false}"#,
    ] {
        let graphics = serde_json::from_str::<ControlSettings>(invalid)
            .unwrap()
            .graphics;
        assert_eq!(graphics.bloom_strength, 100);
        assert_eq!(graphics.lighting_stability, 100);
        assert!(graphics.contact_shadows && !graphics.emissive_lights);
    }
}

#[test]
fn saved_gains_stay_in_the_menu_range_before_playback() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.json");
    std::fs::write(
        &path,
        br#"{"audio":{"master":10,"music":0.42,"effects":-2,"dialogue":1.5}}"#,
    )
    .unwrap();
    let result = read(&path);
    let audio = result.unwrap().audio;
    assert_eq!(
        [audio.master, audio.music, audio.effects, audio.dialogue],
        [1., 0.42, 0., 1.]
    );
}

#[test]
fn upgrading_partial_bindings_preserves_custom_keys_and_explicit_unbinds() {
    use super::{Action, Binding, PressMode};
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("controls.json");
    assert!(!SettingsStore::load(Some(path.clone())).1.loaded);
    let mut old = ControlSettings {
        version: 1,
        sprint_mode: PressMode::Hold,
        crouch_mode: PressMode::Hold,
        bindings: [
            (Action::Crouch, vec![Binding::Key(KeyCode::ControlLeft)]),
            (Action::Prone, vec![Binding::Key(KeyCode::KeyZ)]),
            (Action::Fire, vec![]),
            (Action::Jump, vec![Binding::Key(KeyCode::KeyW)]),
        ]
        .into(),
        ..default()
    };
    write(&path, &old).unwrap();
    let upgraded = read(&path).unwrap();
    assert_eq!(upgraded.version, 2);
    assert_eq!(upgraded.crouch_mode, PressMode::Toggle);
    assert_eq!(upgraded.sprint_mode, PressMode::Toggle);
    assert_eq!(upgraded.bindings.len(), Action::ALL.len());
    assert!(upgraded.bindings[&Action::Fire].is_empty());
    assert!(upgraded.bindings[&Action::Forward].is_empty());
    assert_eq!(
        upgraded.bindings[&Action::Jump],
        old.bindings[&Action::Jump]
    );
    old.bindings
        .insert(Action::Aim, vec![Binding::Key(KeyCode::KeyC)]);
    write(&path, &old).unwrap();
    let custom = read(&path).unwrap();
    assert_eq!(
        custom.bindings[&Action::Crouch],
        old.bindings[&Action::Crouch]
    );
    assert_eq!(custom.crouch_mode, PressMode::Hold);
}

#[test]
fn a_failed_settings_load_disables_auto_save_and_reset_without_blocking_play() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let corrupt = b"{";
    std::fs::write(&path, corrupt).unwrap();
    let mut app = App::new();
    install(&mut app, Some(path.clone()));
    app.add_systems(Last, save);
    assert!(app.world().resource::<SettingsStore>().error.is_some());
    app.world_mut()
        .resource_mut::<ControlSettings>()
        .invert_mouse_y = true;
    app.update();
    app.world_mut().resource_mut::<SettingsStore>().force_save = true;
    app.update();
    assert_eq!(std::fs::read(path).unwrap(), corrupt);
}

#[test]
fn unusable_sensitivity_cannot_disable_or_poison_mouse_look() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    for invalid in [
        r#"{"sensitivity":0}"#,
        r#"{"ads_sensitivity":-1}"#,
        r#"{"sensitivity":1e-45}"#,
    ] {
        std::fs::write(&path, invalid).unwrap();
        let (settings, store) = SettingsStore::load(Some(path.clone()));
        assert!(store.error.is_some(), "{invalid}");
        assert_eq!(settings, ControlSettings::default());
        assert!(store.path.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
    }
}
