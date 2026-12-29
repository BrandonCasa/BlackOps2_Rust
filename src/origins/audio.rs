use super::{GameDefinition, SoundDefinition, WeaponDefinition};
use crate::audio::AudioDefinition;
use bevy::prelude::{AssetServer, AudioSource, Handle};
use serde::Deserialize;
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

#[derive(Deserialize)]
struct SourceAudio {
    audio: AudioDefinition,
    sounds: Vec<SoundDefinition>,
}

pub(crate) fn bind(game: &mut GameDefinition, root: &Path) -> Result<(), String> {
    let mut source: SourceAudio = super::try_read(&root.join("audio.json"))?;
    source.bind_layers()?;
    game.audio = source.audio;
    game.content.sounds = source.sounds;
    Ok(())
}

impl SourceAudio {
    fn bind_layers(&mut self) -> Result<(), String> {
        let mut indices = HashMap::with_capacity(self.sounds.len());
        for (index, sound) in self.sounds.iter().enumerate() {
            if indices.insert(&sound.id, index).is_some() {
                return Err(format!("Duplicate sound {}", sound.id.0));
            }
        }
        for (name, alias) in &mut self.audio.aliases {
            for layer in &mut alias.native {
                layer.sound_index = layer
                    .sound
                    .as_ref()
                    .map(|id| {
                        indices
                            .get(id)
                            .copied()
                            .ok_or_else(|| format!("{name} references missing sound {}", id.0))
                    })
                    .transpose()?;
                if let Some(profile) = layer.duck
                    && !self.audio.ducks.contains_key(&profile)
                {
                    return Err(format!("{name} references missing duck profile {profile}"));
                }
                if layer.duck_group >= 32
                    || self
                        .audio
                        .master
                        .as_ref()
                        .is_some_and(|m| layer.bus as usize >= m.buses.len())
                {
                    return Err(format!(
                        "{name} has invalid duck group {} or bus {}",
                        layer.duck_group, layer.bus
                    ));
                }
            }
        }
        self.audio.check_secondary_layers()
    }
}

impl AudioDefinition {
    /// Secondaries enqueue more sounds in the same frame. Check the whole graph
    /// before playback with an explicit stack, even for very deep alias chains.
    fn check_secondary_layers(&self) -> Result<(), String> {
        let mut finished = HashMap::with_capacity(self.aliases.len());
        let mut pending = Vec::new();
        for name in self.aliases.keys() {
            pending.push((name.as_str(), false));
            while let Some((name, leaving)) = pending.pop() {
                if leaving {
                    finished.insert(name, true);
                    continue;
                }
                match finished.get(name) {
                    Some(true) => continue,
                    Some(false) => return Err(format!("Secondary sound cycle at {name}")),
                    None => {}
                }
                let Some(alias) = self.aliases.get(name) else {
                    continue;
                };
                finished.insert(name, false);
                pending.push((name, true));
                for secondary in alias
                    .native
                    .iter()
                    .filter_map(|layer| layer.secondary.as_deref())
                {
                    pending.push((self.resolve_alias(secondary).unwrap_or(secondary), false));
                }
            }
        }
        Ok(())
    }
}

impl GameDefinition {
    pub(crate) fn load_weapon_audio(
        &self,
        weapon: &WeaponDefinition,
        server: &AssetServer,
    ) -> Vec<Handle<AudioSource>> {
        let mut weapons = vec![weapon];
        let mut visited = BTreeSet::new();
        let mut aliases = Vec::new();
        while let Some(weapon) = weapons.pop() {
            if !visited.insert(&weapon.id) {
                continue;
            }
            for event in [
                "shot",
                "last_shot",
                "start_fire",
                "dry_fire",
                "equip",
                "first_equip",
                "unequip",
            ] {
                if let Some(alias) = self.audio.bindings.get(&format!("{}.{event}", weapon.id.0)) {
                    aliases.push(alias.as_str());
                }
            }
            for (action, clip) in &weapon.animation_actions {
                if action.equip_event().is_some()
                    && let Some(notes) = self.audio.timelines.get(&clip.0)
                {
                    aliases.extend(notes.iter().map(|note| note.alias.as_str()));
                }
            }
            for id in weapon.dual_weapon.iter().chain(&weapon.mechanics.alternate) {
                if let Some(next) = self.content.weapon(id) {
                    weapons.push(next);
                }
            }
        }
        let mut seen = BTreeSet::new();
        let mut sounds = BTreeSet::new();
        while let Some(name) = aliases.pop() {
            if !seen.insert(name) {
                continue;
            }
            let Some(alias) = self
                .audio
                .resolve_alias(name)
                .and_then(|key| self.audio.aliases.get(key))
            else {
                continue;
            };
            for layer in &alias.native {
                sounds.extend(layer.sound_index);
                aliases.extend(layer.secondary.as_deref());
            }
        }
        sounds
            .into_iter()
            .map(|index| server.load(self.content.sounds[index].path.clone()))
            .collect()
    }
}

#[test]
fn authored_audio_binds_each_layer_to_its_own_sound() {
    let game = &*crate::test_support::AUDIO;
    for layer in game.audio.aliases.values().flat_map(|a| &a.native) {
        assert_eq!(
            layer.sound_index.map(|i| &game.content.sounds[i].id),
            layer.sound.as_ref()
        );
    }
}

#[test]
fn secondary_aliases_resolve_bindings_and_case_without_unbounded_recursion() {
    let mut source = SourceAudio {
        audio: AudioDefinition::default(),
        sounds: Vec::new(),
    };
    let audio = &mut source.audio;
    let mut sample = crate::test_support::AUDIO
        .audio
        .aliases
        .values()
        .next()
        .unwrap()
        .native[0]
        .clone();
    sample.secondary = None;
    sample.duck = None;
    sample.sound = None;
    sample.sound_index = None;
    let chain = |next: &str| crate::audio::Alias {
        native: vec![crate::audio::NativeSound {
            secondary: Some(next.into()),
            ..sample.clone()
        }],
    };
    audio.aliases = [
        ("a".to_string(), chain("b")),
        ("b".to_string(), chain("C")),
        (
            "c".to_string(),
            crate::audio::Alias {
                native: vec![sample.clone()],
            },
        ),
        ("d".to_string(), chain("c")),
    ]
    .into();
    audio.check_secondary_layers().unwrap();
    audio.bindings.insert("back".into(), "a".into());
    audio.aliases.insert("c".into(), chain("back"));
    assert!(
        audio
            .check_secondary_layers()
            .unwrap_err()
            .contains("cycle")
    );
    audio.aliases.insert("c".into(), chain("c"));
    assert!(
        audio
            .check_secondary_layers()
            .unwrap_err()
            .contains("cycle")
    );
    audio.aliases.clear();
    for i in 0..4096 {
        audio
            .aliases
            .insert(format!("link{i:04}"), chain(&format!("link{:04}", i + 1)));
    }
    audio.aliases.insert(
        "link4096".into(),
        crate::audio::Alias {
            native: vec![sample],
        },
    );
    audio.check_secondary_layers().unwrap();
    let terminal = source.audio.aliases.get_mut("link4096").unwrap();
    terminal.native[0].sound = Some(crate::origins::ContentId("unbound".into()));
    let error = source.bind_layers().unwrap_err();
    assert!(error.contains("link4096") && error.contains("unbound"));
}
