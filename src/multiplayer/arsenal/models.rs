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
}

#[derive(Resource, Deserialize)]
pub(super) struct Actors {
    pub teams: BTreeMap<String, [String; 2]>,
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
        }
        Err(error) => {
            error!(
                "Failed to load the multiplayer arsenal at {}: {error}",
                path.display()
            );
        }
    }
}
