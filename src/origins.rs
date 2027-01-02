use bevy::prelude::*;
use serde::Deserialize;
use std::path::Path;
pub(crate) mod actors;
pub(crate) mod audio;
mod barriers;
pub mod content;
pub(crate) mod navigation;
pub(crate) mod weapons;
pub(crate) mod zones;
pub use content::*;
#[derive(Resource, Deserialize, Clone)]
pub struct GameDefinition {
    #[serde(skip)]
    pub map: crate::maps::MapId,
    #[serde(skip)]
    pub(crate) sites: std::sync::Arc<crate::maps::Sites>,
    #[serde(skip)]
    pub(crate) walk_surfaces: std::collections::BTreeMap<u32, Vec<(usize, zones::Brush)>>,
    #[serde(skip)]
    pub(crate) mover_shapes: crate::maps::MoverShapes,
    pub version: u32,
    #[serde(skip)]
    pub(crate) stations: Option<crate::stations::StationLayout>,
    #[serde(skip)]
    pub(crate) scene_models: std::collections::BTreeMap<String, actors::SceneModel>,
    #[serde(skip)]
    pub tank_collision: Option<avian3d::prelude::Collider>,
    #[serde(skip)]
    pub(crate) robot_paths: Option<Box<crate::robots::WarningPaths>>,
    #[serde(skip)]
    pub(crate) leg_pieces: Option<[EnemyGibPiece; 2]>,
    pub scene: String,
    #[serde(default)]
    pub additional_scenes: Vec<String>,
    pub collision_scene: String,
    pub collision_metadata: String,
    pub world_metadata: String,
    #[serde(default)]
    pub navigation_metadata: Option<String>,
    #[serde(default)]
    pub entity_metadata: Option<String>,
    #[serde(default)]
    pub brush_hulls: Option<String>,
    #[serde(default)]
    pub navigation_zones: std::collections::BTreeMap<u16, ZoneId>,
    #[serde(default)]
    pub camos: std::collections::BTreeMap<String, String>,
    pub spawn: [f32; 3],
    pub yaw: f32,
    pub spawn_points: Vec<[f32; 3]>,
    #[serde(default)]
    pub waypoints: Vec<[f32; 3]>,
    #[serde(default)]
    pub survey_views: Vec<[f32; 3]>,
    pub content: ContentCatalog,
    pub player_health: crate::player_health::HealthProfile,
    pub rounds: crate::rounds::RoundProfile,
    pub solo_revive: crate::solo_revive::SoloReviveProfile,
    #[serde(default)]
    pub generator_crystals: Option<crate::generators::CrystalProfile>,
    #[serde(default)]
    pub environment: crate::environment::EnvironmentDefinition,
    #[serde(default)]
    pub access: crate::access::AccessDefinition,
    #[serde(default)]
    pub audio: crate::audio::AudioDefinition,
    #[serde(default, deserialize_with = "read_tuning")]
    pub tuning: Tuning,
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Tuning {
    pub physics: crate::movement::physics::PhysicsTuning,
    pub mobility: crate::movement::MobilityTuning,
    pub walk_speed: f32,
    pub sprint_speed: f32,
    pub sprint_seconds: f32,
    pub sprint_minimum: f32,
    pub sprint_recovery_rate: f32,
    pub sprint_recovery_delay: f32,
    pub crouch_speed: f32,
    pub gravity: f32,
    pub jump_speed: f32,
    pub step_height: f32,
    pub radius: f32,
    pub standing_height: f32,
    pub crouch_height: f32,
    pub crouch_eye: f32,
    pub eye_height: f32,
    pub use_radius: f32,
    pub mouse_sensitivity: f32,
    pub pistol_damage: u32,
    pub melee_damage: u32,
    pub combat_points: [u32; 5],
    pub combat_neck_points: u32,
    pub global_hit_multipliers: [f32; 21],
    pub magazine: u32,
    pub reserve: u32,
    pub fire_interval: f32,
    pub reload_seconds: f32,
    pub zombie_damage: u32,
    pub zombie_speed: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            physics: default(),
            mobility: default(),
            walk_speed: 190. * 0.0254,
            sprint_speed: 190. * 1.5 * 0.0254,
            sprint_seconds: 4.,
            sprint_minimum: 1.,
            sprint_recovery_rate: 1.,
            sprint_recovery_delay: 0.,
            crouch_speed: 190. * 0.65 * 0.0254,
            gravity: 800. * 0.0254,
            jump_speed: (2_f32 * 39. * 0.0254 * 800. * 0.0254).sqrt(),
            step_height: 18. * 0.0254,
            radius: 0.35,
            standing_height: 1.8,
            crouch_height: 1.15,
            crouch_eye: 40. * 0.0254,
            eye_height: 1.62,
            use_radius: 72. * 0.0254,
            mouse_sensitivity: 0.002,
            pistol_damage: 50,
            melee_damage: 150,
            combat_points: [10, 50, 50, 10, 80],
            combat_neck_points: 20,
            global_hit_multipliers: [
                1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 0., 1.,
            ],
            magazine: 8,
            reserve: 32,
            fire_interval: 0.2,
            reload_seconds: 1.5,
            zombie_damage: 50,
            zombie_speed: 1.15,
        }
    }
}

fn read_tuning<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Tuning, D::Error> {
    use serde::de::Error;
    let tuning = Tuning::deserialize(input)?;
    let m = &tuning.mobility;
    for (name, value) in [
        ("walk_speed", tuning.walk_speed),
        ("gravity", tuning.gravity),
        ("dive_slide", m.dive_slide),
    ] {
        if !value.is_finite() || value <= 0. {
            return Err(D::Error::custom(format!("{name} must be positive")));
        }
    }
    if m.fall_fatal <= m.fall_minimum || m.dive_fall_fatal <= m.dive_fall_minimum {
        return Err(D::Error::custom(
            "Fatal fall height must exceed the damage threshold",
        ));
    }
    m.stance.validate().map_err(D::Error::custom)?;
    Ok(tuning)
}

#[cfg(test)]
#[test]
fn invalid_motion_profiles_fail_before_spawning_a_player() {
    use serde_json::json;
    assert!(read_tuning(json!({})).is_ok());
    for profile in [
        json!({"gravity":0}),
        json!({"walk_speed":0}),
        json!({"mobility":{"dive_slide":0}}),
        json!({"mobility":{"fall_minimum":10,"fall_fatal":10}}),
    ] {
        assert!(read_tuning(profile).is_err());
    }
}

pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("Read {}: {error}", path.display()))
}

pub(crate) fn try_read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = read_bytes(path)?;
    serde_json::from_slice(&bytes).map_err(|error| format!("Decode {}: {error}", path.display()))
}

#[cfg(test)]
pub(crate) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> T {
    try_read(path).unwrap_or_else(|error| panic!("{error}"))
}

impl GameDefinition {
    /// Some(None) is an exported bind pose with no animated channels.
    pub(crate) fn scene_clip(&self, scene: &str, name: &str) -> Option<Option<&str>> {
        let scene = scene.split('#').next()?;
        Some(self.scene_models.get(scene)?.clips.get(name)?.as_deref())
    }

    fn load_level(root: &Path, with_visuals: bool) -> Result<Self, String> {
        let mut definition: Self = try_read(&root.join("game.json"))?;
        definition.map = crate::maps::MapId::try_at(root)?;
        match (&definition.entity_metadata, &definition.brush_hulls) {
            (Some(entities), Some(hulls)) => {
                let entities: zones::Metadata = try_read(&root.join(entities))?;
                if with_visuals && definition.map == crate::maps::MapId::Origins {
                    definition.robot_paths =
                        Some(Box::new(crate::robots::warning_paths(&entities.entities)?));
                }
                let hulls = read_bytes(&root.join(hulls))?;
                let collision = read_bytes(&root.join(&definition.collision_metadata))?;
                zones::bind(&mut definition, entities, &collision, &hulls)
                    .map_err(|error| format!("Zone bindings: {error}"))?;
            }
            (None, None) => {}
            _ => return Err("Zone binding requires both entity_metadata and brush_hulls".into()),
        }
        Ok(definition)
    }

    fn bind_navigation(&mut self, root: &Path) -> Result<(), String> {
        if let Some(path) = &self.navigation_metadata {
            let bytes = read_bytes(&root.join(path))?;
            navigation::bind(self, &bytes).map_err(|error| format!("Navigation graph: {error}"))?;
        }
        Ok(())
    }

    pub(crate) fn load_headless_survival(root: &Path, host: bool) -> Result<Self, String> {
        let mut definition = Self::load_level(root, false)?;
        if host {
            definition.bind_navigation(root)?;
            // Native links are gated by the actor's traversal aliases. Co-op
            // uses the same walker routes as solo, without rendering the cast.
            if definition
                .content
                .navigation_links
                .iter()
                .any(|link| link.negotiation.is_some())
            {
                #[derive(Deserialize)]
                struct Actors {
                    enemies: Vec<EnemyDefinition>,
                }
                let actors: Actors = try_read(&root.join("enemies.json"))?;
                definition.content.enemies = actors.enemies;
            }
        }
        definition.content.weapons = weapons::survival(&definition, root)
            .map_err(|error| format!("Weapon bindings: {error}"))?;
        Ok(definition)
    }

    pub fn load_from_root(root: &Path) -> Self {
        Self::try_load_from_root(root).unwrap_or_else(|error| panic!("{error}"))
    }

    pub(crate) fn try_load_from_root(root: &Path) -> Result<Self, String> {
        let mut definition = Self::load_level(root, true)?;
        if definition.map == crate::maps::MapId::Origins {
            definition.tank_collision = Some(crate::maps::MoverShapes::tank(root)?);
        } else {
            definition.stations = Some(try_read(&root.join("stations.json"))?);
            definition.mover_shapes = crate::maps::MoverShapes::load(root)?;
        }
        Self::bind_actors(root, definition)
    }

    pub(crate) fn load_dead_air(root: &Path) -> Result<Self, String> {
        // Bind the exported cast in its original namespace. No BSP, movers,
        // entity metadata or navigation from the donor map is needed.
        let mut definition: Self = try_read(&root.join("game.json"))?;
        definition.navigation_metadata = None;
        let mut game = Self::bind_actors(root, definition)?;
        crate::maps::dead_air::configure(&mut game);
        Ok(game)
    }

    fn bind_actors(root: &Path, mut definition: Self) -> Result<Self, String> {
        crate::perks::bind_machines(&mut definition, root)?;
        audio::bind(&mut definition, root).map_err(|error| format!("Audio bindings: {error}"))?;
        weapons::bind(&mut definition, root)
            .map_err(|error| format!("Weapon bindings: {error}"))?;
        actors::bind(&mut definition, root).map_err(|error| format!("Actor bindings: {error}"))?;
        definition.bind_navigation(root)?;
        let mut scenes =
            std::collections::HashMap::with_capacity(definition.content.presentations.len());
        for presentation in &definition.content.presentations {
            scenes
                .entry(&presentation.id)
                .or_insert(presentation.scene.as_deref());
        }
        for animation in &mut definition.content.animations {
            let Some(&Some(scene)) = scenes.get(&animation.skeleton) else {
                continue;
            };
            let scene = scene.split('#').next().unwrap();
            let name = animation
                .id
                .0
                .rsplit('.')
                .next()
                .unwrap()
                .to_ascii_lowercase();
            if let Some(Some(path)) = definition
                .scene_models
                .get(scene)
                .and_then(|model| model.clips.get(&name))
            {
                animation.path.clone_from(path);
            }
        }
        Ok(definition)
    }
}
