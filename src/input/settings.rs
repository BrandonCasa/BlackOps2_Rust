use super::ControlSettings;
use bevy::prelude::*;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Profile {
    settings: ControlSettings,
    migration: Option<Value>,
}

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
        let (profile, error) = match result {
            Ok(profile) => (profile.unwrap_or_default(), None),
            Err(error) => (Profile::default(), Some(error)),
        };
        let Profile {
            settings,
            migration,
        } = profile;
        let mut store = Self {
            // Keep a file we could not read intact, even if the user changes
            // a setting while playing with the fallback controls.
            path: path.filter(|_| error.is_none()),
            error,
            loaded,
            force_save: false,
            last: settings.clone(),
        };
        // The editor reads the player's profile for preview only. Standalone
        // launches commit the reset even if the options menu is never opened.
        if !cfg!(feature = "renzora")
            && let (Some(path), Some(document)) = (&store.path, migration)
        {
            store.error = crate::persistence::write(path, &document)
                .err()
                .map(|e| format!("Cannot save graphics defaults: {e}"));
        }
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
    Ok(load_existing(path)?.unwrap_or_default().settings)
}

fn load_existing(path: &Path) -> Result<Option<Profile>, String> {
    let Some(mut document) = crate::persistence::read::<Value>(path)
        .map_err(|e| format!("Cannot read settings: {e}"))?
    else {
        return Ok(None);
    };
    let mut settings = ControlSettings::deserialize(&document)
        .map_err(|e| format!("Cannot read settings: {e}"))?;
    if [settings.sensitivity, settings.ads_sensitivity]
        .iter()
        .any(|value| !value.is_normal() || *value <= 0.)
    {
        return Err("Invalid mouse sensitivity".into());
    }
    let migration = if settings.graphics.graphics_defaults_revision == 0 {
        settings.graphics = default();
        // Replace only the flattened graphics fields and their marker. Keep
        // unrelated keys exactly as saved, including any unknown to this build.
        let Value::Object(defaults) = serde_json::to_value(settings.graphics)
            .map_err(|e| format!("Cannot prepare graphics defaults: {e}"))?
        else {
            return Err("Graphics settings must be an object".into());
        };
        document
            .as_object_mut()
            .ok_or("Settings must be an object")?
            .extend(defaults);
        Some(document)
    } else {
        None
    };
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
        return Ok(Some(Profile {
            settings,
            migration,
        }));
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
    Ok(Some(Profile {
        settings,
        migration,
    }))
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
        br#"{"graphics_defaults_revision":1,"renderer":"original","dlss":"off","ray_reconstruction":false,"neural_intensity":0.42}"#,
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
#[cfg(not(feature = "renzora"))]
fn legacy_graphics_reset_once_without_rewriting_other_preferences() {
    use super::{Action, DlssMode, GraphicsSettings, PressMode};
    use crate::rendering::hybrid::Mode;

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.json");
    let mut custom = ControlSettings {
        sensitivity: 1.25,
        ads_sensitivity: 0.625,
        invert_mouse_y: true,
        aim_mode: PressMode::Toggle,
        graphics: GraphicsSettings {
            renderer: Mode::Original,
            dlss: DlssMode::Off,
            ray_reconstruction: false,
            contact_shadows: false,
            emissive_lights: false,
            bloom_strength: 0,
            lighting_stability: 50,
            neural_preset: 3,
            neural_style: 0,
            neural_intensity: 0.64,
            ..default()
        },
        ..default()
    };
    custom.bindings.insert(Action::Jump, vec![]);
    custom.audio.master = 0.5;
    custom.audio.music = 0.75;
    custom.audio.subtitles = false;
    let mut legacy = serde_json::to_value(&custom).unwrap();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("graphics_defaults_revision");
    legacy["unrelated"] = serde_json::json!({"keep": true});
    crate::persistence::write(&path, &legacy).unwrap();

    let (reset, mut store) = SettingsStore::load(Some(path.clone()));
    assert!(store.loaded && store.error.is_none());
    let mut expected = custom.clone();
    expected.graphics = default();
    assert_eq!(reset, expected);
    let migrated = crate::persistence::read::<Value>(&path).unwrap().unwrap();
    assert_eq!(migrated["graphics_defaults_revision"], 1);
    let mut expected_file = serde_json::to_value(expected).unwrap();
    expected_file["unrelated"] = legacy["unrelated"].clone();
    assert_eq!(migrated, expected_file);

    assert_eq!(store.save_changes(&custom), None);
    // A subsequent launch must respect the user's choices and do no write.
    let saved = serde_json::to_vec(&custom).unwrap();
    assert_eq!(read(&path).unwrap(), custom);
    std::fs::write(&path, &saved).unwrap();
    assert_eq!(SettingsStore::load(Some(path.clone())).0, custom);
    assert_eq!(std::fs::read(path).unwrap(), saved);
}

#[test]
#[cfg(all(windows, not(feature = "renzora")))]
fn read_only_legacy_profile_survives_a_failed_graphics_reset_save() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.json");
    let legacy = br#"{"renderer":"original","ads_sensitivity":0.7}"#;
    std::fs::write(&path, legacy).unwrap();
    let original = std::fs::metadata(&path).unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&path, read_only).unwrap();
    let (settings, store) = SettingsStore::load(Some(path.clone()));
    std::fs::set_permissions(&path, original).unwrap();
    assert!(store.loaded && store.error.is_some());
    assert_eq!(settings.ads_sensitivity, 0.7);
    assert_eq!(settings.graphics, ControlSettings::default().graphics);
    assert_eq!(std::fs::read(path).unwrap(), legacy);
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
