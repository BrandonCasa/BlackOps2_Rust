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

pub(crate) fn bind(game: &mut GameDefinition, root: &Path) {
    let source: SourceAudio = super::read(&root.join("audio.json"));
    game.audio = source.audio;
    game.content.sounds = source.sounds;
    let indices: HashMap<_, _> = game
        .content
        .sounds
        .iter()
        .enumerate()
        .map(|(i, sound)| (&sound.id, i))
        .collect();
    for alias in game.audio.aliases.values_mut() {
        for layer in &mut alias.native {
            layer.sound_index = layer.sound.as_ref().map(|id| indices[id]);
        }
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
                if let Some(next) = self.content.weapons.iter().find(|w| w.id == *id) {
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
            let Some(alias) =
                crate::audio::resolve_alias(self, name).and_then(|key| self.audio.aliases.get(key))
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
