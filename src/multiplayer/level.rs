use super::{
    MatchConfig,
    rules::{MatchRules, Mode, Site},
};
use crate::assets::{WorldCollider, WorldContents, world_collision_layers};
use avian3d::prelude::{Collider, RigidBody};
use bevy::prelude::*;
use serde::Deserialize;
use std::{collections::BTreeMap, fs};

#[derive(Deserialize, Clone, Debug)]
pub struct Spawn {
    pub kind: String,
    pub position: Vec3,
    pub yaw: f32,
}

#[derive(Resource, Deserialize)]
pub struct Level {
    pub map: String,
    pub spawns: Vec<Spawn>,
    pub objectives: Vec<Site>,
    #[serde(default)]
    pub minimap: Option<[[f32; 2]; 2]>,
    #[serde(default)]
    collision_modes: BTreeMap<usize, Vec<String>>,
    #[serde(default)]
    collision_surface_flags: BTreeMap<usize, u32>,
}

#[derive(Resource)]
pub struct LevelReady;

impl Level {
    pub(super) fn install(
        app: &mut App,
        config: &MatchConfig,
        headless: bool,
    ) -> Result<(), String> {
        let root = config.level_root();
        let file = |name: &str| {
            fs::read(root.join(name)).map_err(|error| {
                format!(
                    "Read {}: {error}. Export {} with tools/export_assets.ps1 first",
                    root.join(name).display(),
                    config.map
                )
            })
        };
        let level: Self = serde_json::from_slice(&file("match.json")?)
            .map_err(|err| format!("Invalid match data for {}: {err}", config.map))?;
        if level.map != config.map || level.spawns.is_empty() {
            return Err(format!(
                "Missing or incorrect spawn data for {}",
                config.map
            ));
        }
        MatchRules::validate_sites(config.mode, &level.objectives)?;
        let collision = level.collision(&file("collision.bin")?, config.mode)?;
        for (contents, flags, collider) in collision {
            app.world_mut().spawn((
                RigidBody::Static,
                Transform::IDENTITY,
                WorldCollider,
                WorldContents(contents),
                world_collision_layers(contents),
                crate::movement::physics::SurfaceFlags(flags),
                collider,
            ));
        }
        app.insert_resource(MatchRules::with_settings(
            config.mode,
            config.settings,
            &level.objectives,
        ))
        .insert_resource(level);
        if headless {
            app.insert_resource(LevelReady);
        } else {
            super::scene::install(app, config)?;
        }
        Ok(())
    }

    fn collision(&self, mut data: &[u8], mode: Mode) -> Result<Vec<(u32, u32, Collider)>, String> {
        fn word(data: &mut &[u8]) -> Result<u32, String> {
            let (head, rest) = data
                .split_first_chunk::<4>()
                .ok_or("Truncated map collision")?;
            *data = rest;
            Ok(u32::from_le_bytes(*head))
        }
        if word(&mut data)?.to_le_bytes() != *b"MPC1" {
            return Err("Unsupported map collision format".into());
        }
        let groups = word(&mut data)? as usize;
        let mut shapes = Vec::new();
        for group in 0..groups {
            let contents = word(&mut data)?;
            let vertices = word(&mut data)? as usize;
            let triangles = word(&mut data)? as usize;
            let size = (vertices + triangles) * 12;
            if vertices < 3 || triangles == 0 || size > data.len() {
                return Err(format!("Invalid collision group {group}"));
            }
            if self
                .collision_modes
                .get(&group)
                .is_some_and(|modes| !modes.iter().any(|id| id == mode.id()))
            {
                data = &data[size..];
                continue;
            }
            let mut points = Vec::with_capacity(vertices);
            for _ in 0..vertices {
                let point = Vec3::new(
                    f32::from_bits(word(&mut data)?),
                    f32::from_bits(word(&mut data)?),
                    f32::from_bits(word(&mut data)?),
                );
                if !point.is_finite() {
                    return Err(format!("Invalid collision vertex in group {group}"));
                }
                points.push(point);
            }
            let mut indices = Vec::with_capacity(triangles);
            for _ in 0..triangles {
                let face = [word(&mut data)?, word(&mut data)?, word(&mut data)?];
                if face.iter().any(|&index| index as usize >= vertices) {
                    return Err(format!("Missing collision vertex in group {group}"));
                }
                indices.push(face);
            }
            let flags = self
                .collision_surface_flags
                .get(&group)
                .copied()
                .unwrap_or(0);
            shapes.push((contents, flags, Collider::trimesh(points, indices)));
        }
        if !data.is_empty()
            || shapes.is_empty()
            || self.collision_modes.keys().any(|&i| i >= groups)
        {
            return Err("Mismatch between map collision and match data".into());
        }
        Ok(shapes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level() -> Level {
        Level {
            map: "mp_raid".into(),
            spawns: Vec::new(),
            objectives: Vec::new(),
            minimap: None,
            collision_modes: BTreeMap::from([(1, vec!["sd".into()])]),
            collision_surface_flags: BTreeMap::from([(0, 7 << 20)]),
        }
    }

    fn mesh() -> Vec<u8> {
        let mut bytes = b"MPC1".to_vec();
        bytes.extend(2u32.to_le_bytes());
        for contents in [1u32, 0x10000] {
            for value in [contents, 3, 1] {
                bytes.extend(value.to_le_bytes());
            }
            for vertex in [Vec3::ZERO, Vec3::Z, Vec3::X] {
                for value in vertex.to_array() {
                    bytes.extend(value.to_le_bytes());
                }
            }
            for index in 0u32..3 {
                bytes.extend(index.to_le_bytes());
            }
        }
        bytes
    }

    #[test]
    fn objective_collision_only_exists_in_the_owning_mode() {
        let level = level();
        let mesh = mesh();
        let all = level.collision(&mesh, Mode::SearchAndDestroy).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].0, 0x10000);
        let tdm = level.collision(&mesh, Mode::TeamDeathmatch).unwrap();
        assert_eq!(tdm.len(), 1);
        assert_eq!(tdm[0].0, 1);
        assert_eq!(tdm[0].1, 7 << 20);
    }

    #[test]
    fn corrupt_geometry_never_reaches_the_spatial_query() {
        let level = level();
        let mut mesh = mesh();
        for end in [0, 4, 8, 17, mesh.len() - 1] {
            assert!(
                level
                    .collision(&mesh[..end], Mode::SearchAndDestroy)
                    .is_err()
            );
        }
        let last = mesh.len() - 4;
        mesh[last..].copy_from_slice(&3u32.to_le_bytes());
        assert!(level.collision(&mesh, Mode::SearchAndDestroy).is_err());
        mesh[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(level.collision(&mesh, Mode::TeamDeathmatch).is_err());
    }
}
