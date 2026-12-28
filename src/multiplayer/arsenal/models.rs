use crate::multiplayer::AssetRoot;
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;

type Scenes = BTreeMap<String, String>;

/// Public references to the same models used by held weapons and avatars.
#[derive(Resource, Deserialize)]
pub struct Models {
    world: Scenes,
    projectile: Scenes,
    streak: Scenes,
    objective: Scenes,
    #[serde(skip)]
    teams: BTreeMap<String, [String; 2]>,
}

pub(super) fn scene_path(name: &str) -> String {
    format!("library://multiplayer/arsenal/models/{name}.glb#Scene0")
}

impl Models {
    fn resolve(&mut self, factions: &BTreeMap<String, [String; 2]>) {
        for table in [
            &mut self.world,
            &mut self.projectile,
            &mut self.streak,
            &mut self.objective,
        ] {
            for path in table.values_mut() {
                *path = scene_path(path);
            }
        }
        self.teams = factions
            .iter()
            .map(|(map, pair)| {
                let sides = pair.each_ref().map(|id| {
                    match id.split('_').next().unwrap_or(id) {
                        "seal6" => "seals",
                        "cordis" => "cd",
                        other => other,
                    }
                    .to_owned()
                });
                (map.clone(), sides)
            })
            .collect();
    }

    pub fn world(&self, id: &str) -> Option<&str> {
        self.world
            .get(id.trim_start_matches("weapon."))
            .map(String::as_str)
    }

    pub fn projectile(&self, id: &str) -> Option<&str> {
        self.projectile
            .get(id.trim_start_matches("weapon."))
            .map(String::as_str)
            .or_else(|| self.world(id))
    }

    pub fn streak(&self, id: &str) -> Option<&str> {
        self.streak.get(id).map(String::as_str)
    }

    pub fn objective(&self, id: &str) -> Option<&str> {
        self.objective.get(id).map(String::as_str)
    }

    pub fn factions(&self, map: &str) -> [&str; 2] {
        self.teams
            .get(map)
            .or_else(|| self.teams.get("default"))
            .map_or(["seals", "pmc"], |pair| pair.each_ref().map(String::as_str))
    }
}

#[derive(Deserialize)]
struct Manifest {
    objects: Models,
    actors: Actors,
    #[serde(flatten)]
    library: Library,
}

#[derive(Resource, Deserialize)]
pub(super) struct Actors {
    pub teams: BTreeMap<String, [String; 2]>,
    groups: BTreeMap<String, BTreeMap<String, Uniform>>,
}

#[derive(Deserialize)]
pub(super) struct Uniform {
    pub hands: String,
    pub body: String,
}

impl Actors {
    pub fn uniform(&self, map: &str, side: u8, weapon: &str) -> &Uniform {
        let team = &self.teams.get(map).unwrap_or(&self.teams["default"])[side as usize % 2];
        let role = match super::catalog().weapon(weapon).map(|w| w.category.as_str()) {
            Some("Submachine Guns") => "smg",
            Some("Light Machine Guns") => "lmg",
            Some("Sniper Rifles") => "sniper",
            Some("Shotguns") => "shotgun",
            _ => "assault",
        };
        &self.groups[team][role]
    }
}

#[derive(Deserialize)]
pub(super) struct Root {
    pub name: String,
    pub rotation: [f32; 4],
}

#[derive(Clone, Deserialize)]
pub(super) struct Piece {
    pub model: String,
    pub tag: String,
    pub offset: [f32; 3],
    pub angles: [f32; 3],
}

#[derive(Deserialize)]
struct Slot {
    index: u8,
    view: Option<Piece>,
    world: Option<Piece>,
}

#[derive(Deserialize)]
struct Variant {
    requires: Vec<String>,
    hide: Vec<String>,
    replace_optic: bool,
    replace_mag: bool,
    view: Option<Piece>,
    world: Option<Piece>,
    actions: BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub(super) struct Weapon {
    view: String,
    world: String,
    slots: Vec<Slot>,
    hide: Vec<String>,
    variants: Vec<Variant>,
    actions: BTreeMap<String, String>,
}

pub(super) struct Assembly {
    pub body: String,
    pub parts: Vec<Piece>,
    pub hidden: Vec<String>,
    pub actions: BTreeMap<String, String>,
}

impl Weapon {
    pub fn assemble(&self, local: bool, attachments: &[String]) -> Assembly {
        let mut assembly = Assembly {
            body: if local {
                self.view.clone()
            } else {
                self.world.clone()
            },
            parts: Vec::new(),
            hidden: self.hide.clone(),
            actions: self.actions.clone(),
        };
        let mut optic = true;
        let mut mag = true;
        for variant in &self.variants {
            if !variant.requires.iter().all(|key| attachments.contains(key)) {
                continue;
            }
            optic &= !variant.replace_optic;
            mag &= !variant.replace_mag;
            // A single attachment supplies its own complete hide list. A second
            // attachment must not hide a base mesh that the first one exposed.
            if variant.requires.len() == 1 {
                assembly
                    .hidden
                    .retain(|tag| !self.hide.contains(tag) || variant.hide.contains(tag));
                for tag in &variant.hide {
                    if !self.hide.contains(tag) && !assembly.hidden.contains(tag) {
                        assembly.hidden.push(tag.clone());
                    }
                }
            }
            assembly.actions.extend(variant.actions.clone());
            let piece = if local { &variant.view } else { &variant.world };
            assembly.parts.extend(piece.iter().cloned());
        }
        for slot in &self.slots {
            if slot.index == 1 && !optic || slot.index == 7 && !mag {
                continue;
            }
            let piece = if local { &slot.view } else { &slot.world };
            assembly.parts.extend(piece.iter().cloned());
        }
        assembly
    }
}

#[derive(Deserialize)]
pub(super) struct Clip {
    pub path: String,
    pub seconds: f32,
    pub notes: Vec<(f32, String)>,
}

#[derive(Resource, Deserialize)]
pub(super) struct Library {
    pub camos: super::camo::Palette,
    pub roots: BTreeMap<String, Root>,
    pub weapons: BTreeMap<String, Weapon>,
    pub clips: BTreeMap<String, Clip>,
    pub sounds: BTreeMap<String, Vec<super::sound::Variation>>,
}

pub(super) fn load(mut commands: Commands, root: Res<AssetRoot>) {
    let path = root.0.join("multiplayer/arsenal/manifest.json");
    let parsed = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).map_err(|e| e.to_string()));
    match parsed {
        Ok(mut manifest) => {
            manifest.objects.resolve(&manifest.actors.teams);
            commands.insert_resource(manifest.objects);
            commands.insert_resource(manifest.actors);
            commands.insert_resource(manifest.library);
        }
        Err(error) => {
            error!(
                "Failed to load the multiplayer arsenal at {}: {error}",
                path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optic_and_grip_switch_their_own_meshes_without_hiding_both_versions() {
        let variant = |requires: &[&str], hide: &[&str]| Variant {
            requires: requires.iter().map(|s| s.to_string()).collect(),
            hide: hide.iter().map(|s| s.to_string()).collect(),
            replace_optic: false,
            replace_mag: false,
            view: None,
            world: None,
            actions: BTreeMap::new(),
        };
        let gun = Weapon {
            view: "view".into(),
            world: "world".into(),
            slots: vec![],
            hide: vec!["tag_grip_on".into(), "tag_sights_off".into()],
            variants: vec![
                variant(&["grip"], &["tag_grip_off", "tag_sights_off"]),
                variant(&["reflex"], &["tag_grip_on", "tag_sights_on"]),
                variant(&["grip", "reflex"], &[]),
            ],
            actions: BTreeMap::new(),
        };
        assert_eq!(gun.assemble(true, &[]).hidden, gun.hide);
        for local in [true, false] {
            let mounted = gun.assemble(local, &["grip".into(), "reflex".into()]);
            assert_eq!(mounted.hidden, ["tag_grip_off", "tag_sights_on"]);
        }
    }
}
